//! Plain-text reader for Word (.docx) scripts: std zip walking plus miniz_oxide and quick-xml.
use crate::oldfont::{self, Font, Stretch};
use quick_xml::{events::{BytesStart, Event}, Reader};
use std::collections::HashMap;

/// Cap on the uncompressed size of each part read (`word/document.xml`, `word/styles.xml`), enforced while inflating (zip bomb guard).
pub const MAX_DOCUMENT_XML: usize = 64 * 1024 * 1024;
/// Same limit as TXT files in `read_text_file`.
pub const MAX_TEXT: usize = 10_000_000;
const INVALID: &str = "INVALID_DOCX";

fn u16_at(b: &[u8], i: usize) -> Result<usize, String> {
    b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize).ok_or(INVALID.into())
}

fn u32_at(b: &[u8], i: usize) -> Result<usize, String> {
    b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize).ok_or(INVALID.into())
}

/// Returns the uncompressed bytes of the part `want`, or None when the zip has no such entry.
pub(crate) fn part(zip: &[u8], want: &str) -> Result<Option<Vec<u8>>, String> {
    // End-of-central-directory record: 22 bytes plus a comment of up to 65535 bytes.
    let eocd = (0..=zip.len().saturating_sub(22))
        .rev()
        .take(22 + 65535)
        .find(|&i| zip.get(i..i + 4) == Some(b"PK\x05\x06") && u16_at(zip, i + 20).is_ok_and(|n| i + 22 + n == zip.len()))
        .ok_or(INVALID)?;
    if zip[eocd.saturating_sub(20)..].starts_with(b"PK\x06\x07") && eocd >= 20 {
        return Err(INVALID.into()); // zip64 locator
    }
    let (entries, cd_size, cd_offset) = (u16_at(zip, eocd + 10)?, u32_at(zip, eocd + 12)?, u32_at(zip, eocd + 16)?);
    if u16_at(zip, eocd + 4)? != 0 || u16_at(zip, eocd + 6)? != 0 || u16_at(zip, eocd + 8)? != entries || entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err(INVALID.into()); // multi-disk or zip64
    }
    if cd_offset.checked_add(cd_size).is_none_or(|end| end > eocd) {
        return Err(INVALID.into());
    }
    let mut at = cd_offset;
    for _ in 0..entries {
        if zip.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(INVALID.into());
        }
        let (flags, method, packed, size) = (u16_at(zip, at + 8)?, u16_at(zip, at + 10)?, u32_at(zip, at + 20)?, u32_at(zip, at + 24)?);
        let (name_len, extra_len, comment_len, local) = (u16_at(zip, at + 28)?, u16_at(zip, at + 30)?, u16_at(zip, at + 32)?, u32_at(zip, at + 42)?);
        let name = zip.get(at + 46..at + 46 + name_len).ok_or(INVALID)?;
        at += 46 + name_len + extra_len + comment_len;
        if name != want.as_bytes() {
            continue;
        }
        if flags & 0x41 != 0 || packed == 0xFFFF_FFFF || size == 0xFFFF_FFFF || local == 0xFFFF_FFFF {
            return Err(INVALID.into()); // encrypted or zip64
        }
        if size > MAX_DOCUMENT_XML {
            return Err("DOCX_TOO_LARGE".into());
        }
        if zip.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err(INVALID.into());
        }
        let start = local + 30 + u16_at(zip, local + 26)? + u16_at(zip, local + 28)?;
        let data = zip.get(start..start.checked_add(packed).ok_or(INVALID)?).ok_or(INVALID)?;
        let xml = match method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_DOCUMENT_XML).map_err(|e| {
                if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput { "DOCX_TOO_LARGE".to_string() } else { INVALID.to_string() }
            })?,
            _ => return Err(INVALID.into()),
        };
        return if xml.len() == size { Ok(Some(xml)) } else { Err(INVALID.into()) };
    }
    Ok(None)
}

/// A toggle property such as `w:vanish` is on unless its `w:val` is 0, false or off.
fn on(e: &BytesStart) -> bool {
    !e.try_get_attribute("w:val").ok().flatten().is_some_and(|a| matches!(a.value.trim(), "0" | "false" | "off"))
}

/// The level a `w:outlineLvl` sets.
fn level(e: &BytesStart) -> Option<u8> {
    val(e)?.trim().parse().ok().filter(|l| *l <= BODY)
}

fn val(e: &BytesStart) -> Option<String> {
    e.try_get_attribute("w:val").ok().flatten().map(|a| a.value.into_owned())
}

/// The font a `w:rFonts` gives to letters: the outer None when it leaves that to the styles, the inner one for any font
/// but the old Vietnamese ones, as all theme fonts are.
fn font(e: &BytesStart) -> Option<Option<Font>> {
    let attr = |name| e.try_get_attribute(name).ok().flatten().map(|a| oldfont::font(&a.value));
    // letters outside ASCII take `w:hAnsi`; `w:ascii` alone counts when it names an old font, whose text it then is
    attr("w:hAnsiTheme").map(|_| None).or_else(|| attr("w:hAnsi")).or_else(|| attr("w:ascii").filter(Option::is_some))
}

/// The outline level Word gives to body text; 0 to 8 are headings.
const BODY: u8 = 9;

/// The level of a built-in heading style, by its name ("heading 1", which Word never translates) or its id ("Heading1").
fn built_in(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase().strip_prefix("heading")?.trim_start().parse::<u8>().ok()?;
    (1..=9).contains(&n).then(|| n - 1)
}

/// Between two titles read as one.
pub(crate) fn joint(before: &str) -> &'static str {
    if before.ends_with(['.', ',', ':', ';', '!', '?', '…']) { " " } else { ". " }
}

/// One style of `word/styles.xml`; what it does not set itself is None.
struct Style {
    kind: String,
    based: Option<String>,
    vanish: Option<bool>,
    level: Option<u8>,
    font: Option<Option<Font>>,
}

/// Hidden text set in `word/styles.xml`, resolved the way Word 16 shows it (each rule checked case by case in Word):
/// a style without its own `w:vanish` takes its `w:basedOn` style's, the closest explicit value winning. The document
/// defaults are the starting value, and each of a run's table, paragraph and character styles whose value differs from
/// them flips it: two hidden styles cancel out, and under hidden defaults a `w:val="0"` style shows its text. A style id
/// of the wrong type counts as missing. The run's own `w:vanish` overrides all of that.
// shortcut: a table style's conditional formatting (`w:tblStylePr`, e.g. first row) is not applied; apply it if users hit that.
#[derive(Default)]
struct Styles {
    defaults: bool,
    font: Option<Font>,
    all: HashMap<String, Style>,
    para: Option<String>,
    table: Option<String>,
}

impl Styles {
    fn parse(xml: &str) -> Result<Self, String> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().expand_empty_elements = true;
        let (mut out, mut skip, mut style) = (Styles::default(), 0usize, None::<(String, Style)>);
        loop {
            match reader.read_event().map_err(|_| INVALID.to_string())? {
                Event::Eof => return Ok(out),
                Event::Start(e) => match e.name().as_ref() {
                    "w:tblStylePr" | "w:rPrChange" | "w:pPrChange" => skip += 1,
                    _ if skip > 0 => {}
                    "w:style" => {
                        let attr = |name| e.try_get_attribute(name).ok().flatten().map(|a| a.value.into_owned());
                        // a style without `w:type` is a paragraph style
                        let (id, kind) = (attr("w:styleId").unwrap_or_default(), attr("w:type").unwrap_or_else(|| "paragraph".into()));
                        if attr("w:default").is_some_and(|d| matches!(d.trim(), "1" | "true" | "on")) {
                            match kind.as_str() {
                                "paragraph" => out.para = Some(id.clone()),
                                "table" => out.table = Some(id.clone()),
                                _ => {}
                            }
                        }
                        style = Some((id, Style { kind, based: None, vanish: None, level: None, font: None }));
                    }
                    "w:basedOn" => {
                        if let Some(s) = style.as_mut() {
                            s.1.based = val(&e);
                        }
                    }
                    // the title of the document is no chapter; a level the style sets itself (it comes after the name) wins otherwise
                    "w:name" => {
                        if let Some(s) = style.as_mut() {
                            let name = val(&e).unwrap_or_default();
                            s.1.level = if name.trim().eq_ignore_ascii_case("title") { Some(BODY) } else { built_in(&name) };
                        }
                    }
                    "w:outlineLvl" => {
                        if let Some(s) = style.as_mut().filter(|s| s.1.level != Some(BODY)) {
                            s.1.level = level(&e).or(s.1.level);
                        }
                    }
                    // outside a style, the only run properties are the document defaults (`w:rPrDefault`)
                    "w:vanish" => match style.as_mut() {
                        Some(s) => s.1.vanish = Some(on(&e)),
                        None => out.defaults = on(&e),
                    },
                    "w:rFonts" => match style.as_mut() {
                        Some(s) => s.1.font = font(&e),
                        None => out.font = font(&e).flatten(),
                    },
                    _ => {}
                },
                Event::End(e) => match e.name().as_ref() {
                    "w:tblStylePr" | "w:rPrChange" | "w:pPrChange" => skip = skip.saturating_sub(1),
                    "w:style" if skip == 0 => {
                        out.all.extend(style.take());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// What style `id` of type `kind` sets itself or through its `w:basedOn` styles (inner None: none sets it), or None
    /// when no style of that type has that id.
    fn own<T>(&self, id: Option<&str>, kind: &str, pick: impl Fn(&Style) -> Option<T>) -> Option<Option<T>> {
        let get = |id: &str| self.all.get(id).filter(|s| s.kind == kind);
        let mut at = get(id?)?;
        // a broken file can loop its basedOn chain; 64 steps bound it
        for _ in 0..64 {
            if let Some(v) = pick(at) {
                return Some(Some(v));
            }
            match at.based.as_deref().and_then(get) {
                Some(next) => at = next,
                None => break,
            }
        }
        Some(None)
    }

    fn vanish(&self, id: Option<&str>, kind: &str) -> Option<Option<bool>> {
        self.own(id, kind, |s| s.vanish)
    }

    /// The font of a paragraph of style `id`, or None when there is no such style.
    // shortcut: a table style's font is not looked at; do that if users have tables whose style sets an old font.
    fn para_font(&self, id: Option<&str>) -> Option<Option<Font>> {
        self.own(id, "paragraph", |s| s.font).map(|f| f.unwrap_or(self.font))
    }

    /// The outline level of a paragraph of style `id`. An id the file does not describe may still be a built-in one.
    fn level(&self, id: Option<&str>) -> u8 {
        self.own(id, "paragraph", |s| s.level).unwrap_or_else(|| built_in(id?)).unwrap_or(BODY)
    }
}

/// A heading outside tables: where its line starts and ends in the text, and its outline level.
pub(crate) type Heading = (usize, usize, u8);

/// `text` with the headings that open chapters as `# Title` lines: levels 1 and 2 or, in a document without those, its
/// highest one. A lone top heading over two or more chapters, with no words of its own, is the document's title.
pub(crate) fn with_chapters(text: String, heads: &[Heading]) -> Result<String, String> {
    let deepest = |heads: &[Heading]| heads.iter().map(|h| h.2).min().unwrap_or(0).max(1);
    let (mut from, mut depth) = (0, deepest(heads));
    if let [first, rest @ ..] = heads {
        let below = deepest(rest);
        if rest.iter().all(|h| h.2 > first.2) && rest.iter().filter(|h| h.2 <= below).count() > 1 {
            depth = below;
            from = usize::from(text[first.1..rest[0].0].trim().is_empty());
        }
    }
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    for &(start, end, _) in heads[from..].iter().filter(|h| h.2 <= depth) {
        out.push_str(&text[at..start]);
        out.push_str("# ");
        let title = out.len();
        for line in text[start..end].lines().map(str::trim).filter(|l| !l.is_empty()) {
            if out.len() > title {
                out.push_str(joint(&out));
            }
            out.push_str(line);
        }
        at = end;
    }
    out.push_str(&text[at..]);
    if out.len() > MAX_TEXT { Err("TEXT_FILE_TOO_LARGE".into()) } else { Ok(out) }
}

/// Plain text of a .docx: one line per paragraph, a table row joined with ", " into one line, a heading that opens a
/// chapter as `# Title` (the import turns those into chapters).
/// Stops with `TEXT_FILE_TOO_LARGE` once the text passes `MAX_TEXT` (same limit as TXT files).
pub fn docx_text(zip: &[u8]) -> Result<String, String> {
    read(zip).map(|r| r.0)
}

/// `docx_text`, and whether text in an old Vietnamese font was converted.
pub fn read(zip: &[u8]) -> Result<(String, bool), String> {
    let utf8 = |b: Vec<u8>| String::from_utf8(b).map_err(|_| INVALID.to_string());
    let xml = utf8(part(zip, "word/document.xml")?.ok_or(INVALID)?)?;
    // shortcut: Word always names the styles part word/styles.xml; read document.xml.rels if another producer names it otherwise
    let styles = match part(zip, "word/styles.xml")? {
        Some(s) => Styles::parse(&utf8(s)?)?,
        None => Styles::default(),
    };
    let (para_style, table_style) = (styles.vanish(styles.para.as_deref(), "paragraph").flatten(), styles.vanish(styles.table.as_deref(), "table").flatten());
    let para_font = styles.para_font(styles.para.as_deref()).unwrap_or(styles.font);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().expand_empty_elements = true;
    let (mut out, mut lines, mut row, mut row_len, mut cell, mut para) = (String::new(), 0usize, Vec::<String>::new(), 0usize, String::new(), String::new());
    let (mut in_t, mut skip, mut deleted, mut runs, mut rows, mut cells) = (false, 0usize, 0usize, 0usize, 0usize, 0usize);
    // Hidden text is not shown by Word, so it is not read aloud: the run's own `w:vanish`, else its styles (see `Styles`).
    let flips = |v: Option<bool>| v.is_some_and(|v| v != styles.defaults);
    let (mut tables, mut pstyle, mut rstyle, mut direct) = (Vec::<Option<bool>>::new(), para_style, None::<bool>, None::<bool>);
    let (mut heads, mut heading, mut outline) = (Vec::<Heading>::new(), BODY, None::<u8>);
    let (mut pfont, mut rfont, mut own_font, mut old) = (para_font, None::<Option<Font>>, None::<Option<Font>>, Stretch::default());
    macro_rules! say {
        ($s:expr) => {
            old.push(&mut para, $s, own_font.or(rfont).unwrap_or(pfont))
        };
    }
    macro_rules! hidden {
        () => {
            direct.unwrap_or(styles.defaults ^ flips(tables.last().copied().flatten()) ^ flips(pstyle) ^ flips(rstyle))
        };
    }
    macro_rules! over {
        ($extra:expr) => {
            if out.len() + para.len() + old.len() + cell.len() + row_len + $extra > MAX_TEXT {
                return Err("TEXT_FILE_TOO_LARGE".into());
            }
        };
    }
    macro_rules! line {
        ($s:expr) => {{
            let s: &str = $s;
            if out.len() + s.len() + 1 > MAX_TEXT {
                return Err("TEXT_FILE_TOO_LARGE".into());
            }
            if lines > 0 {
                out.push('\n');
            }
            out.push_str(s);
            lines += 1;
        }};
    }
    loop {
        match reader.read_event().map_err(|_| INVALID.to_string())? {
            Event::Eof => break,
            Event::Start(e) => match e.name().as_ref() {
                // `w:rPrChange`, `w:pPrChange` and `w:tblPrChange` hold formatting before a tracked change (no text), so their
                // `w:vanish` and styles are not current
                "w:txbxContent" | "mc:Fallback" | "w:rPrChange" | "w:pPrChange" | "w:tblPrChange" => skip += 1,
                _ if skip > 0 => {}
                "w:del" | "w:moveFrom" => deleted += 1,
                "w:p" => {
                    para.clear();
                    (pstyle, pfont, heading, outline) = (para_style, para_font, BODY, None);
                }
                "w:pStyle" => {
                    let id = val(&e);
                    pstyle = styles.vanish(id.as_deref(), "paragraph").unwrap_or(para_style);
                    pfont = styles.para_font(id.as_deref()).unwrap_or(para_font);
                    heading = styles.level(id.as_deref());
                }
                "w:outlineLvl" => outline = level(&e),
                "w:tbl" => tables.push(table_style),
                "w:tblStyle" => {
                    if let Some(t) = tables.last_mut() {
                        *t = styles.vanish(val(&e).as_deref(), "table").unwrap_or(table_style);
                    }
                }
                "w:r" => {
                    runs += 1;
                    (rstyle, direct, rfont, own_font) = (None, None, None, None);
                }
                // a paragraph mark's own `w:rStyle` and `w:vanish` (in `w:pPr`, outside any run) only join lines in Word: its text stays
                "w:rStyle" if runs > 0 => {
                    let id = val(&e);
                    rstyle = styles.vanish(id.as_deref(), "character").flatten();
                    rfont = styles.own(id.as_deref(), "character", |s| s.font).flatten();
                }
                "w:rFonts" if runs > 0 => own_font = font(&e),
                "w:vanish" if runs > 0 => direct = Some(on(&e)),
                "w:t" => in_t = true,
                "w:tab" | "w:ptab" if runs > 0 && deleted == 0 && !hidden!() => say!(" "),
                "w:noBreakHyphen" if runs > 0 && deleted == 0 && !hidden!() => say!("-"),
                "w:br" | "w:cr" if runs > 0 && deleted == 0 && !hidden!() => say!(if cells > 0 { " " } else { "\n" }),
                "w:tr" => {
                    rows += 1;
                    if rows == 1 {
                        row.clear();
                        row_len = 0;
                    }
                }
                "w:tc" => {
                    cells += 1;
                    if cells == 1 {
                        cell.clear();
                    }
                }
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                "w:txbxContent" | "mc:Fallback" | "w:rPrChange" | "w:pPrChange" | "w:tblPrChange" => skip = skip.saturating_sub(1),
                _ if skip > 0 => {}
                "w:del" | "w:moveFrom" => deleted = deleted.saturating_sub(1),
                "w:r" => {
                    runs = runs.saturating_sub(1);
                    (rstyle, direct, rfont, own_font) = (None, None, None, None);
                }
                "w:tbl" => {
                    tables.pop();
                }
                "w:t" => in_t = false,
                "w:p" if cells > 0 => {
                    old.end(&mut para);
                    if !para.trim().is_empty() {
                        if !cell.is_empty() {
                            cell.push(' ');
                        }
                        cell.push_str(para.trim());
                    }
                }
                "w:p" => {
                    old.end(&mut para);
                    line!(&para);
                    let level = outline.unwrap_or(heading);
                    if level < BODY && para.contains(char::is_alphanumeric) {
                        heads.push((out.len() - para.len(), out.len(), level));
                    }
                    para.clear();
                }
                "w:tc" => {
                    cells = cells.saturating_sub(1);
                    if cells == 0 {
                        // empty and vertically merged cells would leave junk separators
                        if !cell.trim().is_empty() {
                            row_len += cell.len() + 2;
                            row.push(std::mem::take(&mut cell));
                        }
                        cell.clear();
                    }
                }
                "w:tr" => {
                    rows = rows.saturating_sub(1);
                    if rows == 0 && !row.is_empty() {
                        line!(&row.join(", "));
                        row.clear();
                        row_len = 0;
                    }
                }
                _ => {}
            },
            Event::Text(t) if in_t && skip == 0 && deleted == 0 && !hidden!() => {
                over!(t.len());
                say!(&t);
            }
            Event::GeneralRef(r) if in_t && skip == 0 && deleted == 0 && !hidden!() => {
                over!(4);
                match (r.resolve_char_ref().map_err(|_| INVALID.to_string())?, &*r) {
                    (Some(c), _) => say!(c.encode_utf8(&mut [0; 4])),
                    (None, "lt") => say!("<"),
                    (None, "gt") => say!(">"),
                    (None, "amp") => say!("&"),
                    (None, "quot") => say!("\""),
                    (None, "apos") => say!("'"),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Ok((with_chapters(out, &heads)?, old.changed))
}
