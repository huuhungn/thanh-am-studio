//! The picture of an `mp4` export: the words on a calm ground, each lit as it is said. The words become an ASS file that FFmpeg draws, so a
//! book of hours is one text file and a stream of frames, never a picture per frame.

use crate::error::{Result, WorkerError};
use crate::media::{run_process, run_watched, written_ms};
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;

/// A frame and where the words stand in it, in pixels.
pub struct Shape {
    name: &'static str,
    width: u32,
    height: u32,
    /// Free on the left and on the right: TikTok and Reels put their buttons on the right 12 %.
    margin: u32,
    size: u32,
    /// The middle of the words: on 9:16 the middle between the top 10 % and the bottom 20 %, which the apps cover.
    middle: u32,
    title_top: u32,
}
const SHAPES: [Shape; 3] = [
    Shape { name: "9:16", width: 1080, height: 1920, margin: 130, size: 104, middle: 864, title_top: 215 },
    Shape { name: "16:9", width: 1920, height: 1080, margin: 240, size: 104, middle: 540, title_top: 100 },
    Shape { name: "1:1", width: 1080, height: 1080, margin: 108, size: 96, middle: 540, title_top: 90 },
];
pub fn shape(name: &str) -> Result<&'static Shape> {
    SHAPES
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| WorkerError::new("INVALID_RECIPE", "A video is 9:16, 16:9 or 1:1."))
}

/// Ships with every Windows since 7 and has all of Vietnamese; the app's own font exists only as web font subsets.
const FONT: &str = "Segoe UI Semibold";
/// The em of that font in a line of the height ASS calls the font size (2048 of 2210 + 514 units).
const EM: f64 = 0.752;
const TITLE_SIZE: u32 = 50;
const LINES: usize = 3;
/// How long the last words of a clip stay when nothing follows, in ms.
const HOLD: i64 = 2000;
// The dark theme of the app (src/styles.css): --bg, and as ASS writes colours (blue first) --ink, --sound, the 62 % ink of the words to
// come, and --muted.
const GROUND: &str = "0x12110e";
const SAID: &str = "&HE6F1F5&";
const LIT: &str = "&H1AC8FF&";
const COMING: &str = "&H949C9F&";
const MUTED: &str = "&H94A2A8&";

/// A clip of the finished file: its words as `karaokeParts` of the app gives them, in ms of the take, and where the take went.
pub struct Clip<'a> {
    pub parts: &'a [Value],
    /// Where the speech ends in the take.
    pub speech_end: f64,
    /// Where the clip starts in the file, after any silence put before it.
    pub at: f64,
    pub trim: f64,
    /// How long the clip is before `rate`.
    pub length: f64,
    pub rate: f64,
}
impl Clip<'_> {
    /// The place in the file of a moment of the take; what was cut off falls on the cut.
    fn place(&self, ms: f64) -> i64 {
        (self.at + (ms - self.trim).clamp(0.0, self.length) / self.rate).round() as i64
    }
}

/// A word with the marks around it, and when it is lit; marks alone have no `start`. `end` is when the next word starts.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    text: String,
    start: Option<i64>,
    end: i64,
}
/// What stands between two spaces. `glued`: the rest of something too long for one line, so a line break stands before it, not a space.
#[derive(Clone, Debug, PartialEq, Default)]
struct Chunk {
    pieces: Vec<Piece>,
    glued: bool,
}
impl Chunk {
    fn chars(&self) -> impl DoubleEndedIterator<Item = char> + '_ {
        self.pieces.iter().flat_map(|p| p.text.chars())
    }
    fn ends_with(&self, marks: &str) -> bool {
        self.chars().rev().find(|c| !"\"'”’»)]".contains(*c)).is_some_and(|c| marks.contains(c))
    }
}

/// About how wide a letter is, in em, never much under the real width: enough to know what fits. FFmpeg breaks the lines by the real one.
fn wide(c: char) -> f64 {
    match c {
        '\u{300}'..='\u{36F}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' => 0.0,
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ';' | ':' | '!' | '\'' | '|' | ' ' => 0.3,
        'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '/' => 0.41,
        'M' | 'W' | 'm' | '@' | '—' | '%' => 0.97,
        '0'..='9' => 0.58,
        c if c as u32 >= 0x2E80 => 1.0,
        c if c.is_lowercase() => 0.62,
        _ => 0.77,
    }
}
fn width(text: impl Iterator<Item = char>) -> f64 {
    text.map(wide).sum()
}

fn chunks(clip: &Clip) -> Result<Vec<Chunk>> {
    let mut out: Vec<Chunk> = Vec::new();
    let mut open = false;
    for part in clip.parts {
        let text = part["text"]
            .as_str()
            .ok_or_else(|| WorkerError::new("INVALID_RECIPE", "The words of a video need a text."))?;
        let start = part["start_ms"].as_f64().map(|ms| clip.place(ms));
        for (i, run) in text.split(char::is_whitespace).enumerate() {
            open &= i == 0;
            if run.is_empty() {
                continue;
            }
            if !open {
                out.push(Chunk::default());
                open = true;
            }
            let pieces = &mut out.last_mut().unwrap().pieces;
            match pieces.last_mut() {
                // marks go with the word before them, or with the one after them when there is none
                Some(last) if start.is_none() || last.start.is_none() => {
                    last.text += run;
                    last.start = last.start.or(start);
                }
                _ => pieces.push(Piece { text: run.into(), start, end: 0 }),
            }
        }
    }
    let mut next = clip.place(clip.speech_end);
    for piece in out.iter_mut().rev().flat_map(|c| c.pieces.iter_mut().rev()) {
        piece.end = next.max(piece.start.unwrap_or(0));
        next = piece.start.unwrap_or(next);
    }
    // a word that was cut off with the ends of the take is not in the file
    let (from, to) = (clip.place(clip.trim), clip.place(clip.trim + clip.length));
    for chunk in &mut out {
        chunk.pieces.retain(|p| p.start.map_or(true, |start| start < to && p.end > from));
    }
    out.retain(|c| !c.pieces.is_empty());
    Ok(out)
}

/// Cuts what is wider than a line, after a mark where an address has one, else between two letters. The parts of one word share
/// its time: they may stand on several screens, and each of those needs some.
fn cut(chunk: Chunk, line: f64) -> Vec<Chunk> {
    if width(chunk.chars()) <= line {
        return vec![chunk];
    }
    let letters: Vec<(usize, char)> =
        chunk.pieces.iter().enumerate().flat_map(|(i, p)| p.text.chars().map(move |c| (i, c))).collect();
    let first = |i: usize| letters.partition_point(|l| l.0 < i);
    // when the letter `k` of a piece begins
    let moment = |piece: &Piece, k: usize| {
        let start = piece.start.unwrap_or(piece.end);
        start + (piece.end - start) * k as i64 / piece.text.chars().count() as i64
    };
    let (mut out, mut from) = (Vec::new(), 0);
    while from < letters.len() {
        let (mut to, mut used) = (from, 0.0);
        while to < letters.len() && (to == from || used + wide(letters[to].1) <= line) {
            used += wide(letters[to].1);
            to += 1;
        }
        if to < letters.len() {
            to = (from + 1..=to).rev().find(|&i| "/.-_?&=,;:".contains(letters[i - 1].1)).unwrap_or(to);
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for (k, &(i, c)) in letters[from..to].iter().enumerate() {
            if k == 0 || letters[from + k - 1].0 != i {
                let piece = &chunk.pieces[i];
                pieces.push(Piece {
                    text: String::new(),
                    start: piece.start.map(|_| moment(piece, from + k - first(i))),
                    end: moment(piece, to.min(first(i + 1)) - first(i)),
                });
            }
            pieces.last_mut().unwrap().text.push(c);
        }
        out.push(Chunk { pieces, glued: from > 0 });
        from = to;
    }
    out
}

/// How many of these stand on one screen.
fn fitting(chunks: &[Chunk], line: f64) -> usize {
    let (mut lines, mut used) = (1, 0.0);
    for (i, chunk) in chunks.iter().enumerate() {
        let w = width(chunk.chars());
        if i > 0 && (chunk.glued || used + wide(' ') + w > line) {
            lines += 1;
            used = w;
            if lines > LINES {
                return i;
            }
        } else {
            used += w + if i > 0 { wide(' ') } else { 0.0 };
        }
    }
    chunks.len()
}

/// The words cut into screens: what is left when it fits, else up to the end of a sentence, else up to a comma, else up to a word.
fn screens(chunks: Vec<Chunk>, line: f64) -> Vec<Vec<Chunk>> {
    let mut rest: &[Chunk] = &chunks.into_iter().flat_map(|c| cut(c, line)).collect::<Vec<_>>();
    let mut out = Vec::new();
    while !rest.is_empty() {
        let n = fitting(rest, line);
        let end = |marks: &str, from: usize| (from..=n).rev().find(|&k| rest[k - 1].ends_with(marks));
        let take = if n == rest.len() {
            n
        } else {
            end(".!?…", n.div_ceil(3))
                .or_else(|| end(",;:–—", n.div_ceil(2)))
                // no last screen of a word or two
                .unwrap_or(if n > 6 && rest.len() - n < 3 { n - 3 } else { n })
        };
        out.push(rest[..take].to_vec());
        rest = &rest[take..];
    }
    out
}

/// Text that ASS shows as it is: it can neither open an override block nor start an escape (a word joiner parts the backslash from what follows).
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\\' => out.push_str("\\\u{2060}"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn clock(cs: i64) -> String {
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}
/// One line of the ASS file, in ms; nothing when it would not be seen.
fn show(out: &mut String, style: &str, start: i64, end: i64, text: &str) {
    if end / 10 > start / 10 {
        let _ = writeln!(out, "Dialogue: 0,{},{},{style},,0,0,0,,{text}", clock(start / 10), clock(end / 10));
    }
}

/// A title on at most two lines, the rest cut off.
fn title_text(title: &str, line: f64) -> String {
    let mut out = String::new();
    for word in title.split_whitespace() {
        // a word may leave the end of the first line empty
        if width(out.chars()) + width(word.chars()) + 1.4 > line * 1.7 {
            let fits = word.chars().scan(0.0, |w, c| {
                *w += wide(c);
                Some((*w, c))
            });
            if out.is_empty() {
                out.extend(fits.take_while(|(w, _)| *w < line * 0.9).map(|(_, c)| c));
            }
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    plain(&out)
}

/// The ASS file: `titles` with the ms each starts at, the words of every clip, up to `total` ms.
pub fn script(shape: &Shape, titles: &[(i64, &str)], clips: &[Clip], total: i64) -> Result<String> {
    let line = |size: u32| (shape.width - 2 * shape.margin) as f64 / (size as f64 * EM);
    let (x, margin) = (shape.width / 2, shape.margin);
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 0\nYCbCr Matrix: TV.709\n\n[V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, \
         ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n",
        shape.width, shape.height
    );
    for (name, size, colour, align) in [("Words", shape.size, SAID, 5), ("Title", TITLE_SIZE, MUTED, 8)] {
        let _ = writeln!(
            out,
            "Style: {name},{FONT},{size},{colour},{colour},{colour},{colour},0,0,0,0,100,100,0,0,1,0,0,{align},{margin},{margin},0,1"
        );
    }
    out += "\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";
    for (i, (start, title)) in titles.iter().enumerate() {
        let end = titles.get(i + 1).map_or(total, |next| next.0);
        let text = format!("{{\\pos({x},{})}}{}", shape.title_top, title_text(title, line(TITLE_SIZE)));
        show(&mut out, "Title", *start, end, &text);
    }
    // (start, the latest end, the words) of every screen; one stays until the next one comes
    let mut all: Vec<(i64, i64, Vec<Chunk>)> = Vec::new();
    for clip in clips {
        let list = screens(chunks(clip)?, line(shape.size));
        let last = list.len();
        for (i, screen) in list.into_iter().enumerate() {
            let first = screen.iter().flat_map(|c| &c.pieces).find_map(|p| p.start);
            // a screen of marks only comes when the words before it are said
            let said = |all: &[(_, _, Vec<Chunk>)]| all.last()?.2.iter().flat_map(|c| &c.pieces).last().map(|p| p.end);
            let start = if i == 0 { clip.at.round() as i64 } else { first.or_else(|| said(&all)).unwrap_or(0) };
            all.push((start, if i + 1 == last { clip.place(clip.speech_end) + HOLD } else { i64::MAX }, screen));
        }
    }
    if !all.iter().any(|(.., screen)| screen.iter().flat_map(|c| &c.pieces).any(|p| p.start.is_some())) {
        return Err(WorkerError::new("NO_WORDS", "Không có chữ nào được đọc nên không có gì để hiện trên video."));
    }
    for (i, (start, latest, screen)) in all.iter().enumerate() {
        let end = all.get(i + 1).map_or(total, |next| next.0).min(*latest).min(total);
        let mut text = format!("{{\\pos({x},{})}}", shape.middle);
        for (k, chunk) in screen.iter().enumerate() {
            if k > 0 {
                text += if chunk.glued { "\\N" } else { " " };
            }
            for piece in &chunk.pieces {
                // Colours change at a moment of the line, which starts on a hundredth. `\t(0,0,…)` would mean the whole line.
                let when = |ms: i64| ms - start / 10 * 10;
                let turn = |text: &mut String, at: i64, colour: &str| {
                    let _ = write!(text, "\\t({at},{at},\\1c{colour})");
                };
                let lit = piece.start.map(when);
                text += "{\\1c";
                text += if lit.is_some_and(|at| at <= 0) { LIT } else { COMING };
                if let Some(at) = lit.filter(|at| *at > 0) {
                    turn(&mut text, at, LIT);
                }
                turn(&mut text, when(piece.end).max(1), SAID);
                text.push('}');
                text += &plain(&piece.text);
            }
        }
        show(&mut out, "Words", *start, end, &text);
    }
    Ok(out)
}

/// H.264 encoders in the order they are tried. Windows' own first: it is the faster one and its licence comes with Windows. The N
/// editions have none without the Media Feature Pack; OpenH264 is inside our FFmpeg. There is no x264 in it, which is GPL.
const ENCODERS: [&[&str]; 2] =
    [&["-c:v", "h264_mf", "-rate_control", "quality", "-quality", "70"], &["-c:v", "libopenh264", "-b:v", "2M"]];
/// The words are drawn 15 times a second and every frame is sent twice: drawing takes most of the time, and nothing else moves.
fn picture(shape: &Shape, words: &str) -> String {
    format!(
        "color=c={GROUND}:s={}x{}:r=15,format=yuv420p,setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709{words},fps=30",
        shape.width, shape.height
    )
}

/// The arguments of the first encoder that works on this computer, found with a few frames before the long work.
pub fn encoder(ffmpeg: &str, shape: &Shape) -> Result<&'static [&'static str]> {
    let works = |codec: &&&[&str]| {
        let source = picture(shape, "");
        let head = ["-nostdin", "-v", "error", "-f", "lavfi", "-i", &source, "-frames:v", "3"];
        let args = std::iter::once(ffmpeg).chain(head).chain(codec.iter().copied()).chain(["-f", "null", "-"]);
        run_process(&args.map(str::to_string).collect::<Vec<_>>()).is_ok()
    };
    ENCODERS.iter().find(works).copied().ok_or_else(|| {
        WorkerError::new(
            "VIDEO_ENCODER",
            "Máy này không có bộ mã hoá video H.264 nào chạy được. Hãy lưu dạng âm thanh, hoặc cài Media Feature Pack của Windows rồi thử lại.",
        )
    })
}

/// Draws `words.ass` of the folder `dir` under the sound `voice.m4a` of the same folder, `duration` ms long, into `out`. FFmpeg runs in
/// `dir`, since a filter argument cannot hold every Windows path.
pub fn encode(
    (ffmpeg, codec): (&str, &[&str]),
    dir: &Path,
    shape: &Shape,
    (title, duration): (Option<&str>, f64),
    out: &Path,
    progress: &dyn Fn(f64),
) -> Result<()> {
    let out = std::path::absolute(out).map_err(|e| WorkerError::py("OSError", e))?;
    let (source, frames) = (picture(shape, ",ass=words.ass"), ((duration * 0.03) as i64).max(1).to_string());
    let mut args: Vec<String> =
        [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"]
            .iter()
            .chain(&[
                "-f",
                "lavfi",
                "-i",
                &source,
                "-i",
                "voice.m4a",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-frames:v",
                &frames,
            ])
            .chain(codec)
            .chain(&["-g", "60", "-c:a", "copy", "-movflags", "+faststart", "-map_metadata", "-1"])
            .map(|s| s.to_string())
            .collect();
    if let Some(title) = title {
        args.extend(["-metadata".into(), format!("title={title}")]);
    }
    args.push(out.to_string_lossy().into_owned());
    run_watched(&args, dir, &mut |line| {
        if let Some(ms) = written_ms(line) {
            progress((ms / duration).clamp(0.0, 1.0));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Parts as the app cuts them, a word every `step` ms.
    fn parts(text: &str, step: usize) -> Vec<Value> {
        let (mut out, mut n): (Vec<Value>, usize) = (Vec::new(), 0);
        let mut word = String::new();
        for c in text.chars().chain(['\0']) {
            if c.is_alphanumeric() {
                word.push(c);
                continue;
            }
            if !word.is_empty() {
                out.push(json!({"text": std::mem::take(&mut word), "start_ms": n * step}));
                n += 1;
            }
            if c != '\0' {
                out.push(json!({"text": c.to_string()}));
            }
        }
        out
    }
    fn clip(parts: &[Value], at: f64) -> Clip<'_> {
        Clip { parts, speech_end: 1e6, at, trim: 0.0, length: 1e6, rate: 1.0 }
    }
    fn text_of(screen: &[Chunk]) -> String {
        let mut out = String::new();
        for (i, chunk) in screen.iter().enumerate() {
            out += if i == 0 {
                ""
            } else if chunk.glued {
                "|"
            } else {
                " "
            };
            out.extend(chunk.chars());
        }
        out
    }
    fn cut_up(text: &str, line: f64) -> Vec<String> {
        screens(chunks(&clip(&parts(text, 300), 0.0)).unwrap(), line).iter().map(|s| text_of(s)).collect()
    }
    /// The lines of the ASS file as (start ms, end ms, style, text).
    fn events(ass: &str) -> Vec<(i64, i64, String, String)> {
        let ms = |t: &str| {
            let n: Vec<i64> = t.split([':', '.']).map(|x| x.parse().unwrap()).collect();
            ((n[0] * 60 + n[1]) * 60 + n[2]) * 1000 + n[3] * 10
        };
        ass.lines()
            .filter_map(|l| l.strip_prefix("Dialogue: "))
            .map(|l| l.splitn(10, ',').collect::<Vec<_>>())
            .map(|f| (ms(f[1]), ms(f[2]), f[3].to_string(), f[9].to_string()))
            .collect()
    }
    /// When each word of a "Words" line is lit, in ms of the file.
    fn lit(events: &[(i64, i64, String, String)]) -> Vec<(String, i64)> {
        let mut out = Vec::new();
        for (start, _, _, text) in events.iter().filter(|e| e.2 == "Words") {
            for piece in text.split("{\\1c").skip(1) {
                let (tags, word) = piece.split_once('}').unwrap();
                let at = if tags.starts_with(LIT) {
                    Some(0)
                } else {
                    tags.find(LIT)
                        .map(|i| tags[..i].rsplit("\\t(").next().unwrap().split(',').next().unwrap().parse().unwrap())
                };
                out.extend(at.map(|at: i64| (word.trim().to_string(), start + at)));
            }
        }
        out
    }

    #[test]
    fn a_long_text_is_cut_at_a_sentence_then_a_comma_then_a_word() {
        let line = 10.0;
        assert_eq!(cut_up("Xin chào. Hẹn gặp lại!", line), ["Xin chào. Hẹn gặp lại!"], "what fits stays together");
        let long = "Ngày xưa có hai anh em. Người anh tham lam, người em hiền lành và chăm chỉ làm lụng suốt cả năm trời không nghỉ ngày nào";
        let cut = cut_up(long, line);
        assert_eq!(cut[0], "Ngày xưa có hai anh em.");
        assert!(cut[1].starts_with("Người anh tham lam,"), "{cut:?}");
        assert_eq!(cut.join(" "), long);
        assert!(cut.last().unwrap().split(' ').count() >= 3, "no lone last word: {cut:?}");
        let comma = cut_up("một hai ba bốn năm sáu bảy tám, chín mười một hai ba bốn năm sáu bảy tám chín mười", line);
        assert_eq!(comma[0], "một hai ba bốn năm sáu bảy tám,");
    }

    #[test]
    fn words_before_a_long_run_of_marks_are_shown() {
        for marks in ["-".repeat(60), "😀".repeat(30)] {
            let parts = parts(&format!("Xin chào các bạn {marks}"), 300);
            let clip = Clip { speech_end: 1200.0, ..clip(&parts, 0.0) };
            let shown = events(&script(shape("9:16").unwrap(), &[], &[clip], 5000).unwrap());
            assert_eq!(lit(&shown).iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" "), "Xin chào các bạn");
            assert_eq!((shown[0].0, shown[0].1), (0, 1200), "{shown:?}");
        }
    }

    #[test]
    fn every_part_of_a_word_longer_than_a_screen_is_shown() {
        for word in ["a".repeat(100), format!("bạn{}", "😀".repeat(40))] {
            let parts = [
                json!({"text": word, "start_ms": 1000}),
                json!({"text": " "}),
                json!({"text": "hết", "start_ms": 5000}),
            ];
            let clip = Clip { speech_end: 6000.0, ..clip(&parts, 0.0) };
            let shown = events(&script(shape("9:16").unwrap(), &[], &[clip], 7000).unwrap());
            let words = lit(&shown);
            assert_eq!(
                words.iter().map(|w| w.0.replace("\\N", "")).collect::<String>(),
                format!("{word}hết"),
                "{shown:?}"
            );
            assert_eq!((words[0].1, words.last().unwrap().1), (1000, 5000));
            assert!(shown.len() > 1 && shown.windows(2).all(|w| w[0].1 == w[1].0), "{shown:?}");
        }
    }

    #[test]
    fn words_that_were_cut_off_are_not_shown() {
        let parts = parts("Bỏ đi câu này. Giữ lại câu này. Bỏ nốt câu sau.", 500);
        let clip = Clip { speech_end: 6000.0, trim: 2000.0, length: 2000.0, ..clip(&parts, 1000.0) };
        let shown = events(&script(shape("9:16").unwrap(), &[], &[clip], 9000).unwrap());
        let words: Vec<_> = lit(&shown);
        assert_eq!(words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" "), "Giữ lại câu này.");
        assert_eq!((words[0].1, words[3].1), (1000, 2500));
        assert!(shown.iter().all(|e| !e.3.contains("Bỏ")), "{shown:?}");
    }

    #[test]
    fn nothing_is_wider_than_a_line_and_an_address_is_cut_after_a_mark() {
        let url = "https://vang.example.com/tai-ve/ban-moi-nhat?ngon_ngu=tieng-viet&nen=windows";
        let line = 12.0;
        for text in [url.to_string(), "W".repeat(300), format!("Mở {url} nhé")] {
            for screen in screens(chunks(&clip(&parts(&text, 300), 0.0)).unwrap(), line) {
                assert!(
                    fitting(&screen, line) == screen.len() && screen.iter().all(|c| width(c.chars()) <= line),
                    "{}",
                    text_of(&screen)
                );
            }
            assert_eq!(cut_up(&text, line).join(" ").replace(['|', ' '], ""), text.replace(' ', ""));
        }
        assert!(cut_up(url, line)[0]
            .split('|')
            .all(|l| l.ends_with(['/', '.', '-', '?', '=', '&', '_']) || l.ends_with("windows")));
    }

    #[test]
    fn text_can_neither_open_an_override_block_nor_start_an_escape() {
        let evil = "{\\pos(0,0)}a \\N{\\fs500} \\";
        let raw = [json!({"text": evil}), json!({"text": "b", "start_ms": 0})];
        let ass = script(shape("9:16").unwrap(), &[(0, evil)], &[clip(&raw, 0.0)], 5000).unwrap();
        for (.., text) in events(&ass) {
            // without the escaped braces every block left is one of ours
            let bare = text.replace("\\{", "").replace("\\}", "");
            let blocks: Vec<&str> = bare.split('{').skip(1).map(|b| b.split('}').next().unwrap()).collect();
            assert!(blocks.iter().all(|b| b.starts_with("\\pos(540,") || b.starts_with("\\1c&H")), "{text}");
            assert!(!text.contains("fs500}") && !text.contains("\\N{") && !text.contains("\\N\\{"), "{text}");
        }
        assert_eq!(plain("a\nb\\n\u{0}"), "a b\\\u{2060}n ");
        let lines = script(shape("1:1").unwrap(), &[(0, "Một\nDialogue: 0,x")], &[clip(&raw, 0.0)], 5000).unwrap();
        assert_eq!(events(&lines).len(), 2, "a line break in a title makes no line of its own");
    }

    #[test]
    fn a_word_is_lit_where_its_clip_went() {
        let one = parts("Một hai.", 400);
        let two = parts("Ba, bốn", 400);
        // the second clip starts at 1.5 s, loses its first 200 ms and is read 1.25 times as fast
        let clips = [
            Clip { speech_end: 800.0, length: 1000.0, ..clip(&one, 0.0) },
            Clip { speech_end: 1000.0, trim: 200.0, length: 1000.0, rate: 1.25, ..clip(&two, 1500.0) },
        ];
        let ass = script(shape("9:16").unwrap(), &[(0, "Đầu"), (1500, "Sau")], &clips, 9000).unwrap();
        let found = events(&ass);
        let word = |w: &str, at: i64| (w.to_string(), at);
        assert_eq!(lit(&found), [word("Một", 0), word("hai.", 400), word("Ba,", 1500), word("bốn", 1660)]);
        let spans = |style: &str| found.iter().filter(|e| e.2 == style).map(|e| (e.0, e.1)).collect::<Vec<_>>();
        assert_eq!(
            spans("Words"),
            [(0, 1500), (1500, 1500 + 640 + HOLD)],
            "words stay up to the next ones, or a while after the last"
        );
        assert_eq!(spans("Title"), [(0, 1500), (1500, 9000)]);
    }

    #[test]
    fn a_video_without_a_spoken_word_is_refused() {
        let marks = [json!({"text": "— …"})];
        for clips in [vec![], vec![clip(&[], 0.0)], vec![clip(&marks, 0.0)]] {
            assert_eq!(script(shape("1:1").unwrap(), &[], &clips, 1000).unwrap_err().code, "NO_WORDS");
        }
        assert!(shape("4:3").is_err());
    }

    #[test]
    fn a_long_title_ends_in_an_ellipsis() {
        assert_eq!(title_text("Dế Mèn phiêu lưu ký", 20.0), "Dế Mèn phiêu lưu ký");
        let long = title_text(&"Chương rất dài ".repeat(20), 20.0);
        assert!(long.ends_with('…') && width(long.chars()) < 40.0, "{long}");
        assert!(title_text(&"W".repeat(200), 20.0).chars().count() < 21);
    }
    /// Computers without the encoder of Windows get the one inside our FFmpeg, which the other tests never reach here.
    #[test]
    fn the_second_encoder_draws_the_same_video() {
        let Ok(ffmpeg) = crate::media::executable("ffmpeg", None) else {
            eprintln!("skipped: no FFmpeg");
            return;
        };
        let dir = std::env::temp_dir().join(format!("vang openh264 {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sound = dir.join("voice.m4a").to_string_lossy().into_owned();
        let tone = ["-v", "error", "-f", "lavfi", "-i", "sine=duration=1", "-c:a", "aac", &sound];
        run_process(&std::iter::once(ffmpeg.as_str()).chain(tone).map(str::to_string).collect::<Vec<_>>()).unwrap();
        let words = parts("Một hai", 400);
        let shape = shape("16:9").unwrap();
        let clips = [Clip { parts: &words, speech_end: 1000.0, at: 0.0, trim: 0.0, length: 1000.0, rate: 1.0 }];
        std::fs::write(dir.join("words.ass"), script(shape, &[], &clips, 1000).unwrap()).unwrap();
        let out = dir.join("out.mp4");
        let result = encode((&ffmpeg, ENCODERS[1]), &dir, shape, (None, 1000.0), &out, &|_| {});
        let size = std::fs::metadata(&out).map_or(0, |m| m.len());
        std::fs::remove_dir_all(&dir).unwrap();
        result.unwrap();
        assert!(size > 10_000, "{size}");
    }
}
