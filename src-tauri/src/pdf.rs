//! Plain-text reader for PDF files that hold text (no OCR): hayro-interpret runs the pages and hands over every glyph with
//! its place, and the lines, paragraphs and chapters are put together again here.
use crate::{cover, docx::{with_chapters, Heading, MAX_TEXT}, oldfont::{self, Font, Stretch}, runtime::Job, script::nfc, Document};
use hayro_interpret::{
    font::{Glyph, GlyphRun},
    hayro_cmap::BfString,
    hayro_syntax::{object::{Dict, Name, String as PdfString}, LoadPdfError, Pdf, PdfData},
    interpret_page,
    kurbo::{Affine, BezPath, Point, Rect},
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use serde_json::{json, Value};
use std::{collections::HashMap, io::Read, panic::{catch_unwind, AssertUnwindSafe}, path::Path, process::{Command, Stdio}, sync::Arc, time::{Duration, Instant}};

const INVALID: &str = "INVALID_PDF";
const NO_TEXT: &str = "PDF_NO_TEXT";
const TOO_HEAVY: &str = "PDF_TOO_HEAVY";
/// What reading one file may take. The reader has no limits of its own, and a small broken or hostile file can ask for any
/// amount of memory, which ends a process; so another process does it, `vang-cli read-pdf`, inside these.
const MEMORY: usize = 1 << 30;
const TIME: Duration = Duration::from_secs(90);

/// The text of a PDF file, whether text in an old Vietnamese font was converted, and its author.
pub fn read(path: &Path) -> Result<Document, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("vang-cli.exe"));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    run(command.arg("read-pdf").arg(path), MEMORY, TIME)
}

fn run(command: &mut Command, memory: usize, time: Duration) -> Result<Document, String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("RUNTIME_MISSING: vang-cli: {e}"))?;
    let job = Job::new(memory);
    job.adopt(&child);
    // JSON writes a control character as six bytes, and nothing longer
    let out = child.stdout.take().map(|out| std::thread::spawn(move || { let mut b = Vec::new(); out.take(6 * (MAX_TEXT + cover::MAX_AUTHOR) as u64 + 1000).read_to_end(&mut b).map(|_| b) }));
    let start = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if start.elapsed() > time {
            job.kill();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // a reader that was stopped, or ran out of memory, leaves nothing or half an answer
    let answer: Value = out.and_then(|o| o.join().ok()?.ok()).and_then(|b| serde_json::from_slice(&b).ok()).ok_or(TOO_HEAVY)?;
    match (answer["text"].as_str(), answer["error"].as_str()) {
        (Some(text), _) => Ok(Document { text: text.into(), old_font: answer["old_font"] == true, author: answer["author"].as_str().map(str::to_string), ..Document::default() }),
        (_, error) => Err(error.unwrap_or(INVALID).into()),
    }
}

/// `vang-cli read-pdf FILE`: the other side of `run`.
pub fn answer(path: &str) -> Value {
    std::panic::set_hook(Box::new(|_| {}));
    match std::fs::read(path).map(Arc::new) {
        Ok(data) => answer_of(|| pdf_text(data.clone()), || pdf_author(data.clone())),
        Err(e) => json!({"error": e.to_string()}),
    }
}

/// What the two readers say. Each fails alone: a broken author leaves the text.
fn answer_of(text: impl FnOnce() -> Result<(String, bool), String>, author: impl FnOnce() -> Option<String>) -> Value {
    match catch_unwind(AssertUnwindSafe(text)).unwrap_or_else(|_| Err(INVALID.into())) {
        Ok((text, old)) => json!({"text": text, "old_font": old, "author": catch_unwind(AssertUnwindSafe(author)).ok().flatten()}),
        Err(e) => json!({"error": e}),
    }
}

/// A stretch of one line without a wide gap in it. Places are in points from the top left corner of the page.
#[derive(Clone, Debug, Default)]
struct Line {
    pieces: Vec<(String, Option<Font>)>,
    text: String,
    left: f64,
    right: f64,
    /// Where its first word ends.
    word: Option<f64>,
    y: f64,
    size: f64,
    /// It has spaces of its own, not only gaps.
    spaced: bool,
    /// Text over the picture of a page, as a scanner's text recognition puts it.
    hidden: bool,
}

/// One page as it is drawn.
struct Reader {
    width: f64,
    height: f64,
    lines: Vec<Line>,
    line: Line,
    /// A space that was drawn, and where; it counts once something follows it.
    space: Option<f64>,
    /// Whether each open marked content is a running header or footer, and the text it says it stands for.
    marks: Vec<(bool, Option<String>)>,
    last: (String, f64, f64),
    fonts: HashMap<String, Option<Font>>,
    hidden: bool,
    images: usize,
    glyphs: usize,
    unknown: usize,
    bytes: usize,
}

impl Reader {
    fn end_line(&mut self) {
        self.space = None;
        if !self.line.pieces.is_empty() {
            self.lines.push(std::mem::take(&mut self.line));
        }
    }

    fn glyph(&mut self, text: &str, font: Option<Font>, place: Affine, advance: f64) {
        let c = place.as_coeffs();
        let at = place * Point::ZERO;
        let (x, y, size) = (at.x, at.y, c[2].hypot(c[3]) * 1000.0);
        // text that is not level is a watermark or stands in the margin
        if !(x.is_finite() && y.is_finite() && (0.5..5000.0).contains(&size)) || c[0] <= 0.0 || c[1].abs() > 0.1 * c[0] {
            return;
        }
        if x < -1.0 || y < -1.0 || x > self.width + 1.0 || y > self.height + 1.0 {
            return;
        }
        // bold letters are sometimes one letter drawn twice
        if self.last.0 == text && (self.last.1 - x).abs() < 0.08 * size && (self.last.2 - y).abs() < 0.08 * size {
            return;
        }
        self.last = (text.into(), x, y);
        let line = &self.line;
        let gap = x - line.right;
        if !line.pieces.is_empty() && ((line.y - y).abs() > 0.5 * line.size.max(size) || line.size.max(size) > 1.8 * line.size.min(size) || gap > 3.0 * size || gap < -1.5 * size) {
            self.end_line();
        }
        if text.trim().is_empty() {
            self.space = self.space.or(Some(x));
            return;
        }
        let line = &mut self.line;
        if line.pieces.is_empty() {
            *line = Line { left: x, right: x, y, size, hidden: self.hidden, ..Line::default() };
        } else if match self.space {
            // the place of a soft hyphen is a space without a width
            Some(from) => x - from > 0.05 * size,
            // a file without spaces only leaves gaps
            None => gap > if line.spaced { 0.3 } else { 0.17 } * size,
        } {
            line.word.get_or_insert(line.right);
            line.spaced |= self.space.is_some();
            line.text.push(' ');
            if let Some(p) = line.pieces.last_mut() {
                p.0.push(' ');
            }
        }
        self.space = None;
        line.right = line.right.max(x + advance);
        // the letters of a line decide, not a raised number
        if size > line.size {
            (line.size, line.y) = (size, y);
        }
        line.text.push_str(text);
        self.bytes += text.len() + 1;
        match line.pieces.last_mut() {
            Some(p) if p.1 == font => p.0.push_str(text),
            _ => line.pieces.push((text.into(), font)),
        }
    }
}

impl<'a> Device<'a> for Reader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        self.hidden = matches!(mode, DrawMode::Invisible);
        if self.marks.iter().any(|m| m.0) || self.bytes > MAX_TEXT {
            return;
        }
        for g in run.glyphs() {
            let place = props.transform * g.transform();
            let (advance, name) = match &**g {
                Glyph::Outline(o) => (o.advance_width(), o.font_data().and_then(|d| d.postscript_name)),
                Glyph::Type3(t) => (t.advance_width(), None),
            };
            let font = name.and_then(|n| *self.fonts.entry(n).or_insert_with_key(|n| oldfont::font(n)));
            let mut text = match g.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => String::new(),
            };
            // the one code at which the standard encoding of PDF is not Windows-1252
            if font.is_some() && g.char_code() == 0xAD && text == "-" {
                text = "\u{ad}".into();
            }
            // text a mark stands for is said once, at its first glyph
            if let Some(said) = self.marks.iter_mut().find_map(|m| m.1.as_mut()) {
                text = std::mem::take(said);
                if text.is_empty() {
                    self.line.right = self.line.right.max((place * Point::ZERO).x + advance.unwrap_or(0.0) as f64 * place.as_coeffs()[0]);
                    continue;
                }
            }
            text.retain(|c| !c.is_control() || c.is_whitespace());
            self.glyphs += 1;
            if text.is_empty() || text.contains('\u{fffd}') {
                self.unknown += 1;
                continue;
            }
            self.glyph(&text, font, place, advance.unwrap_or(500.0) as f64 * place.as_coeffs()[0]);
        }
    }

    fn begin_marked_content(&mut self, tag: &[u8], properties: Option<&Dict<'_>>) {
        let name = |key: &[u8]| properties.and_then(|p| p.get::<Name<'_>>(key)).map(|n| n.as_str().to_string());
        let running = tag == b"Artifact" && (name(b"Type").as_deref() == Some("Pagination") || matches!(name(b"Subtype").as_deref(), Some("Header" | "Footer")));
        let said = properties.and_then(|p| p.get::<PdfString<'_>>(&b"ActualText"[..])).map(|s| pdf_string(s.as_bytes()));
        self.marks.push((running, said));
    }

    fn end_marked_content(&mut self) {
        self.marks.pop();
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.images += 1;
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// A text string outside the page contents: UTF-16 or UTF-8 with a byte order mark, else close to Latin-1.
fn pdf_string(b: &[u8]) -> String {
    match b {
        [0xFE, 0xFF, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks().0.iter().map(|p| u16::from_be_bytes(*p)).collect::<Vec<_>>()),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => b.iter().map(|&b| b as char).collect(),
    }
}

/// Who the document information of a PDF names as its author.
pub fn pdf_author(data: impl Into<PdfData>) -> Option<String> {
    cover::credited(&nfc(&pdf_string(Pdf::new(data).ok()?.metadata().author.as_deref()?)))
}

/// The text of a PDF: one line per paragraph, a heading that opens a chapter as `# Title`, and whether text in an old
/// Vietnamese font was converted.
pub fn pdf_text(data: impl Into<PdfData>) -> Result<(String, bool), String> {
    let pdf = Pdf::new(data).map_err(|e| if matches!(e, LoadPdfError::Decryption(_)) { "PDF_LOCKED" } else { INVALID })?;
    let cache = InterpreterCache::new();
    let mut reader = Reader {
        width: 0.0, height: 0.0, lines: Vec::new(), line: Line::default(), space: None, marks: Vec::new(), last: (String::new(), 0.0, 0.0),
        fonts: HashMap::new(), hidden: false, images: 0, glyphs: 0, unknown: 0, bytes: 0,
    };
    let (mut pages, mut pictures) = (Vec::new(), Vec::new());
    for page in pdf.pages().iter() {
        let (width, height) = page.render_dimensions();
        (reader.width, reader.height, reader.images) = (width as f64, height as f64, 0);
        reader.marks.clear();
        let top_left = Affine::new(page.initial_transform(true).as_coeffs());
        let mut context = Context::new(top_left, Rect::new(0.0, 0.0, reader.width, reader.height), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut context, &mut reader);
        reader.end_line();
        let lines = in_order(std::mem::take(&mut reader.lines), reader.width);
        let words: String = lines.iter().flat_map(|l| l.text.chars()).filter(|c| c.is_alphabetic()).collect();
        if reader.images > 0 && words.len() < 80 {
            pictures.push(words);
        }
        pages.push((reader.width, lines));
    }
    if reader.bytes > MAX_TEXT {
        return Err("TEXT_FILE_TOO_LARGE".into());
    }
    if pages.is_empty() {
        return Err(INVALID.into());
    }
    // pictures of pages, perhaps with the name of the scanner app on each (a picture book says something else on every page),
    // or letters that say nothing of what they are
    let scans = pictures.iter().filter(|words| words.is_empty() || pictures.iter().filter(|other| other == words).count() > 1).count();
    if scans * 3 > pages.len() * 2 || reader.unknown * 3 > reader.glyphs {
        return Err(NO_TEXT.into());
    }
    let mut stretch = Stretch::default();
    for line in pages.iter_mut().flat_map(|p| &mut p.1) {
        let mut text = String::new();
        for (piece, font) in &line.pieces {
            stretch.push(&mut text, piece, *font);
        }
        stretch.end(&mut text);
        line.text = nfc(text.trim());
    }
    // a font that is not in the file has no name here
    let mut old = stretch.changed;
    if !old {
        let all = pages.iter().flat_map(|p| &p.1).map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        if let Some(all) = oldfont::plain(&all) {
            old = true;
            pages.iter_mut().flat_map(|p| &mut p.1).zip(all.split('\n')).for_each(|(l, text)| l.text = text.into());
        }
    }
    let body = body_size(&pages);
    drop_running(&mut pages, body);
    let text = join(&pages, body)?.replace('\u{ad}', "");
    if text.contains(char::is_alphanumeric) { Ok((text, old)) } else { Err(NO_TEXT.into()) }
}

/// The lines of a page in reading order. Nearly all files draw them that way; one that keeps going back up without starting
/// a column to the right gets them by their places.
fn in_order(mut lines: Vec<Line>, width: f64) -> Vec<Line> {
    // text recognition measures each line anew, so near sizes are one size
    let mut sizes: Vec<f64> = lines.iter().filter(|l| l.hidden).map(|l| l.size).collect();
    sizes.sort_by(f64::total_cmp);
    if let Some(&size) = sizes.get(sizes.len() / 2) {
        lines.iter_mut().filter(|l| l.hidden && (l.size / size - 1.0).abs() < 0.35).for_each(|l| l.size = size);
    }
    let back = lines.windows(2).filter(|w| w[1].y < w[0].y - w[0].size && w[1].left < w[0].right).count();
    if back > 2 && back * 8 > lines.len() {
        lines = by_place(lines, width, 0);
    }
    // the parts of one line: words the tabs keep apart, the cells of a table row
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    for line in lines {
        match out.last_mut() {
            Some(l) if (l.y - line.y).abs() < 0.3 * l.size.min(line.size) && line.left >= l.right && line.left - l.right < 0.3 * width => {
                l.word.get_or_insert(l.right);
                l.right = line.right;
                l.size = l.size.max(line.size);
                l.text = format!("{} {}", l.text, line.text);
                if let Some(p) = l.pieces.last_mut() {
                    p.0.push(' ');
                }
                l.pieces.extend(line.pieces);
            }
            _ => out.push(line),
        }
    }
    out
}

/// Lines from top to bottom, columns that an empty band divides one after the other.
fn by_place(mut lines: Vec<Line>, width: f64, depth: usize) -> Vec<Line> {
    if depth < 4 && lines.len() > 5 {
        lines.sort_by(|a, b| a.left.total_cmp(&b.left));
        let mut right = f64::MIN;
        for i in 0..lines.len() {
            let height = |l: &[Line]| l.iter().map(|l| l.y).fold(f64::MIN, f64::max) - l.iter().map(|l| l.y).fold(f64::MAX, f64::min);
            if i > 2 && lines.len() - i > 2 && lines[i].left - right > 0.015 * width && height(&lines[..i]).min(height(&lines[i..])) > 3.0 * lines[i].size {
                let rest = lines.split_off(i);
                let mut out = by_place(lines, width, depth + 1);
                out.extend(by_place(rest, width, depth + 1));
                return out;
            }
            right = right.max(lines[i].right);
        }
        // a title over the columns, or a line below them, hides the band
        lines.sort_by(|a, b| a.y.total_cmp(&b.y));
        if let Some(i) = lines.iter().position(|l| l.right - l.left > 0.6 * width) {
            let mut rest = lines.split_off(i);
            let below = rest.split_off(1);
            let mut out = by_place(lines, width, depth + 1);
            out.extend(rest);
            out.extend(by_place(below, width, depth + 1));
            return out;
        }
    }
    // one row's parts may stand a hair apart
    lines.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut row = 0;
    for i in 1..=lines.len() {
        if i == lines.len() || lines[i].y - lines[row].y > 0.3 * lines[row].size {
            lines[row..i].sort_by(|a, b| a.left.total_cmp(&b.left));
            row = i;
        }
    }
    lines
}

/// Takes out running headers, footers and page numbers: one of up to three lines that stand apart at the top or bottom of a
/// page and are on three pages at the same height, with the same words or with a number that counts the pages. Bare numbers
/// need two pages. No heading is one: lessons of a page each count the pages too.
fn drop_running(pages: &mut [(f64, Vec<Line>)], body: f64) {
    let mut seen: HashMap<(bool, i64, String), Vec<(usize, usize)>> = HashMap::new();
    for (p, (_, lines)) in pages.iter().enumerate() {
        let mut order: Vec<usize> = (0..lines.len()).collect();
        order.sort_by(|&a, &b| lines[a].y.total_cmp(&lines[b].y));
        for top in [true, false] {
            if !top {
                order.reverse();
            }
            let apart = |w: &[usize]| (lines[w[0]].y - lines[w[1]].y).abs() > 1.7 * lines[w[0]].size.max(lines[w[1]].size);
            let edge = if order.len() == 1 { 1 } else { order.windows(2).take(3).position(apart).map_or(0, |n| n + 1) };
            for &i in &order[..edge] {
                let line = &lines[i];
                if line.size > 1.12 * body {
                    continue;
                }
                let mut keys = vec![line.text.clone()];
                // the place of a number in the line, and how far it is ahead of the page
                let numbers: Vec<&str> = line.text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty() && n.len() < 7).collect();
                let words = line.text.replace(|c: char| c.is_ascii_digit(), "");
                let counts = !top || line.size < 0.95 * body || matches!(words.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str(), "" | "trang" | "page");
                for (n, number) in numbers.iter().enumerate().filter(|_| counts) {
                    keys.push(format!("{words}\u{0}{n} {}", number.parse::<i64>().unwrap_or(0) - p as i64));
                }
                for key in keys {
                    // heights are compared in steps of 4 points, in both ways to cut them
                    for step in [0.0, 2.0] {
                        seen.entry((top, ((line.y + step) / 4.0).floor() as i64 * 2 + (step > 0.0) as i64, key.clone())).or_default().push((p, i));
                    }
                }
            }
        }
    }
    let mut gone: Vec<(usize, usize)> = Vec::new();
    let total = pages.len();
    for (p, (_, lines)) in pages.iter().enumerate() {
        // "Trang 2/9", which is certain on a page of its own
        gone.extend(lines.iter().enumerate().filter(|(_, l)| {
            let l = l.text.to_lowercase();
            let numbers = l.trim_start_matches(['t', 'r', 'a', 'n', 'g', 'p', 'e', ' ']);
            [format!("{}/{total}", p + 1), format!("{} / {total}", p + 1)].iter().any(|n| n == numbers) && (numbers == l || l.starts_with("trang ") || l.starts_with("page "))
        }).map(|(i, _)| (p, i)));
    }
    for ((_, _, key), at) in seen {
        let mut on: Vec<usize> = at.iter().map(|a| a.0).collect();
        on.dedup();
        let bare = key.split_once('\u{0}').is_some_and(|(words, _)| !words.contains(char::is_alphanumeric));
        if on.len() >= if bare { 2 } else { 3 } {
            gone.extend(at);
        }
    }
    gone.sort_unstable();
    gone.dedup();
    for (p, i) in gone.into_iter().rev() {
        pages[p].1.remove(i);
    }
}

/// Whether the line after `a`, on the same page and in the same column, starts a new paragraph.
fn starts(a: &Line, b: &Line, column: &Column, leading: f64) -> bool {
    let size = a.size;
    let word = b.word.unwrap_or(b.right) - b.left + 0.35 * size;
    if b.y - a.y < 1.35 * leading.max(size) && ((a.left + a.right) - (b.left + b.right)).abs() < size && (a.left - b.left).abs() > 0.8 * size {
        return a.right - a.left + word < column.right - column.left; // centred
    }
    let cut = a.text.strip_suffix('-').is_some_and(|t| t.ends_with(char::is_alphanumeric));
    if column.list && !cut && !b.text.starts_with(char::is_lowercase) {
        return true;
    }
    b.text.starts_with(['•', '▪', '●', '○', '■', '–', '—', '-', '*', '+', '\u{f0b7}'])
        || b.y - a.y > 1.35 * leading.max(size)
        || b.left - a.left > 0.8 * size && b.left - a.left < 8.0 * size
        // its first word would have fitted on the line before
        || a.right + word < column.right && !cut
}

/// What stands above and below a line: its edges, and whether it is a list, a poem or a small table instead of running text.
struct Column {
    left: f64,
    right: f64,
    list: bool,
}

impl Column {
    fn of(line: &Line, lines: &[Line], width: f64, body: f64) -> Column {
        // a heading is as wide as the text under it
        let near = || lines.iter().filter(|o| ((o.size - line.size).abs() < 0.6 || line.size > 1.12 * body) && o.left < line.right && o.right > line.left);
        let mut ends: Vec<f64> = near().map(|o| o.right).collect();
        ends.sort_by(f64::total_cmp);
        // one line in ten may stand out, as text recognition has it
        let (left, right) = (near().map(|o| o.left).fold(line.left, f64::min), ends.get((ends.len() * 9).div_ceil(10).max(1) - 1).copied().unwrap_or(line.right));
        let full = near().filter(|o| right - o.right < 0.15 * (right - left)).count();
        let (count, wide) = (near().count(), (right - left) / width);
        Column { left, right, list: wide < 0.5 && (count < if wide < 0.3 { 8 } else { 4 } || full * 10 < count * 6) }
    }
}

/// Two lines of one paragraph.
fn add(text: &mut String, next: &str) {
    if let Some(before) = text.strip_suffix(['-', '\u{2010}', '\u{ad}']).filter(|b| b.ends_with(char::is_alphanumeric)) {
        let word = before.rsplit(|c: char| !c.is_alphabetic()).next().unwrap_or("");
        let rest = next.split(|c: char| !c.is_alphabetic()).next().unwrap_or("");
        // a word cut in two by the end of the line, but not two syllables or names with a hyphen
        if text.ends_with('\u{ad}') || !word.is_empty() && rest.starts_with(char::is_lowercase) && !(oldfont::syllable(word) && oldfont::syllable(rest)) {
            let to = before.len();
            text.truncate(to);
        }
    } else {
        text.push(' ');
    }
    text.push_str(next);
}

/// The size most letters have.
fn body_size(pages: &[(f64, Vec<Line>)]) -> f64 {
    let mut letters: HashMap<i64, usize> = HashMap::new();
    for l in pages.iter().flat_map(|p| &p.1) {
        *letters.entry((l.size * 2.0).round() as i64).or_default() += l.text.chars().count();
    }
    letters.iter().max_by_key(|(size, n)| (**n, **size)).map_or(0.0, |(size, _)| *size as f64 / 2.0)
}

/// The paragraphs of all pages, one line each, with the larger ones as headings.
fn join(pages: &[(f64, Vec<Line>)], body: f64) -> Result<String, String> {
    let mut gaps: Vec<f64> = Vec::new();
    for (_, lines) in pages {
        gaps.extend(lines.windows(2).map(|w| (w[1].y - w[0].y) / w[0].size).filter(|g| (0.8..3.0).contains(g)));
    }
    gaps.sort_by(f64::total_cmp);
    let leading = gaps.get(gaps.len() / 2).copied().unwrap_or(1.2);

    let mut paragraphs: Vec<(String, f64)> = Vec::new();
    let mut before: Option<(&Line, Column)> = None;
    for (width, lines) in pages {
        for (i, line) in lines.iter().enumerate().filter(|l| !l.1.text.is_empty()) {
            let column = Column::of(line, if lines.len() < 3000 { lines } else { &[] }, *width, body);
            let same = before.as_ref().is_some_and(|(a, _)| (a.size - line.size).abs() < 0.1 * a.size);
            let new = match &before {
                Some((a, _)) if a.size > 1.8 * line.size && a.text.chars().count() == 1 && a.text.contains(char::is_alphabetic) => {
                    // a large first letter over some lines
                    if let Some(p) = paragraphs.last_mut() {
                        p.0.push_str(&line.text);
                        p.1 = line.size;
                    }
                    before = Some((line, column));
                    continue;
                }
                Some((a, edge)) if same && line.y > a.y && line.y - a.y < 4.0 * a.size && line.left < a.right => starts(a, line, edge, leading * a.size),
                Some((a, _)) if i > 0 && line.y > a.y => true,
                // the next column or page goes on when the line before is full and ends inside a sentence
                Some((a, edge)) if same => {
                    let open = !a.text.trim_end_matches(['”', '"', '’', '\'', ')', '»']).ends_with(['.', '!', '?', '…', ':', ';']);
                    !(open && (a.right + (line.word.unwrap_or(line.right) - line.left) + 0.35 * a.size >= edge.right || line.text.starts_with(char::is_lowercase)))
                }
                _ => true,
            };
            before = Some((line, column));
            match paragraphs.last_mut() {
                Some(p) if !new => add(&mut p.0, &line.text),
                _ => paragraphs.push((line.text.clone(), line.size)),
            }
        }
    }

    // A size above the body's that some paragraphs share is a level of headings. One of a kind over them is the title.
    let heading = |p: &(String, f64)| p.1 > 1.12 * body && p.0.chars().count() < 200 && p.0.chars().filter(|c| c.is_alphabetic()).count() > 1;
    let mut sizes: Vec<i64> = paragraphs.iter().filter(|p| heading(p)).map(|p| (p.1 * 2.0).round() as i64).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    // Three in a row are a list or a cover, not chapters.
    let row = |i: usize| i < paragraphs.len() && heading(&paragraphs[i]);
    let single = |i: usize| {
        let same = |j: usize| row(j) && (paragraphs[j].1 - paragraphs[i].1).abs() < 0.3;
        (i..).take_while(|&j| same(j)).count() + (0..i).rev().take_while(|&j| same(j)).count() < 3
    };
    let (mut out, mut heads) = (String::new(), Vec::<Heading>::new());
    for (i, p) in paragraphs.iter().enumerate() {
        if !out.is_empty() {
            out.push('\n');
        }
        let start = out.len();
        out.push_str(&p.0);
        if let Some(level) = Some(p).filter(|p| heading(p) && single(i)).and_then(|p| sizes.iter().position(|s| *s == (p.1 * 2.0).round() as i64)) {
            heads.push((start, out.len(), level.min(8) as u8));
        }
        if out.len() > MAX_TEXT {
            return Err("TEXT_FILE_TOO_LARGE".into());
        }
    }
    with_chapters(out, &heads)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_author_leaves_the_text() {
        let text = || Ok(("Một.".to_string(), false));
        assert_eq!(answer_of(text, || panic!()), json!({"text": "Một.", "old_font": false, "author": null}));
        assert_eq!(answer_of(text, || Some("Tô Hoài".into()))["author"], "Tô Hoài");
        assert_eq!(answer_of(|| panic!(), || Some("Tô Hoài".into())), json!({"error": INVALID}));
    }

    #[test]
    fn a_reader_that_takes_too_long_is_stopped() {
        let start = Instant::now();
        assert_eq!(run(Command::new("ping").args(["-n", "60", "127.0.0.1"]), MEMORY, Duration::from_millis(200)), Err(TOO_HEAVY.into()));
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}
