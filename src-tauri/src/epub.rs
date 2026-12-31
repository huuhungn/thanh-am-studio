//! Plain text of an EPUB book in reading order, one line per paragraph, each chapter opening with a `# Title` line
//! (the import turns those into chapters). Uses the zip reader of `docx`.
use crate::docx::{part, MAX_DOCUMENT_XML, MAX_TEXT};
use quick_xml::{escape::{resolve_html5_entity, unescape}, events::{BytesStart, Event}, Reader};
use std::collections::{HashMap, HashSet};

const INVALID: &str = "INVALID_EPUB";
const TOO_LARGE: &str = "TEXT_FILE_TOO_LARGE";
/// Far above any real book. Finding a file walks the whole zip directory, so a made-up reading order must not repeat that without end.
const MAX_CHAPTERS: usize = 10_000;
/// Elements inside a line of text; any other element ends the line.
const INLINE: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "big", "cite", "code", "data", "del", "dfn", "em", "font", "i", "img", "ins", "kbd", "label", "mark", "q", "rb", "ruby", "s", "samp", "small", "span", "strike", "strong", "sub", "sup", "time",
    "tt", "u", "var", "wbr",
];
/// So many kinds of elements that are left out may miss their end tag; each one has the rest of the chapter read again.
const MAX_UNCLOSED: usize = 8;
/// Elements whose content is not the book's text: a table of contents, code, drawings, ruby readings.
const SKIPPED: &[&str] = &["head", "nav", "rp", "rt", "script", "style", "svg"];

fn file(zip: &[u8], name: &str) -> Result<Option<String>, String> {
    let bytes = part(zip, name).map_err(|e| if e == "DOCX_TOO_LARGE" { TOO_LARGE } else { INVALID })?;
    bytes.map(|b| String::from_utf8(b).map_err(|_| INVALID.to_string())).transpose()
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    let value = e.try_get_attribute(name).ok().flatten()?.value.into_owned();
    Some(unescape(&value).map(|v| v.into_owned()).unwrap_or(value))
}

/// Real books are not always well-formed XML, so a missing end tag or a bare `&` is no reason to refuse one.
fn lenient(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}'));
    let c = reader.config_mut();
    (c.expand_empty_elements, c.check_end_names, c.allow_unmatched_ends, c.allow_dangling_amp) = (true, false, true, true);
    reader
}

/// Calls `f` with the local name of every element of `xml`.
fn elements(xml: &str, mut f: impl FnMut(&str, &BytesStart)) -> Result<(), String> {
    let mut reader = lenient(xml);
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Eof => return Ok(()),
            Event::Start(e) => f(e.local_name().as_ref(), &e),
            _ => {}
        }
    }
}

/// The zip entry that `href` in the file `base` points to: fragment dropped, `%XX` decoded, `.` and `..` resolved.
fn resolve(base: &str, href: &str) -> String {
    let (href, mut bytes, mut i) = (href.split('#').next().unwrap_or(""), Vec::new(), 0);
    while let Some(&b) = href.as_bytes().get(i) {
        let code = if b == b'%' { href.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None };
        bytes.push(code.unwrap_or(b));
        i += if code.is_some() { 3 } else { 1 };
    }
    let path = String::from_utf8_lossy(&bytes);
    let mut out: Vec<&str> = if path.starts_with('/') { Vec::new() } else { base.split('/').collect() };
    out.pop();
    for step in path.split('/') {
        match step {
            "" | "." => {}
            ".." => drop(out.pop()),
            _ => out.push(step),
        }
    }
    out.join("/")
}

/// Adds to a line that never starts with a space, so that asking whether it is empty costs nothing.
fn push(line: &mut String, text: &str) {
    line.push_str(if line.is_empty() { text.trim_start() } else { text });
}

/// Whether a link with this text, after `before` on its line, points to a footnote; read aloud its number or mark is noise.
/// A number alone may also be a chapter's title or a year, so it must be raised, marked as a note or glued to the word before it.
fn is_note(before: &str, text: &str, marked: bool) -> bool {
    let mark = text.trim();
    let mut back = before.chars().rev();
    let (last, previous) = (back.next().unwrap_or(' '), back.next().unwrap_or(' '));
    let glued = !text.starts_with(char::is_whitespace) && mark.len() < 6 && match last {
        '"' | '\'' => previous.is_alphanumeric() || ".,;:!?…)".contains(previous), // not an opening quote
        '.' | ',' | ':' => !previous.is_ascii_digit(), // not the second half of "3.2" or "3:16"
        c => c.is_alphanumeric() || ";!?”’…)".contains(c),
    };
    !mark.is_empty() && mark.chars().all(|c| c.is_ascii_digit() || "[]()*†‡".contains(c)) && (marked || glued || mark.contains(['[', '*', '†', '‡']))
}

#[derive(Default)]
struct Book {
    out: String,
    /// The last line written is a chapter title.
    titled: bool,
}

impl Book {
    /// Writes `line` with its spaces collapsed and empties it. Two titles in a row ("Chapter 1", "The storm") are one.
    fn end_line(&mut self, line: &mut String, title: bool) -> Result<(), String> {
        let text = std::mem::take(line).split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Ok(());
        }
        if self.out.len() + text.len() + 4 > MAX_TEXT {
            return Err(TOO_LARGE.into());
        }
        let last = self.out.rsplit('\n').next().unwrap_or("");
        if title && self.titled && last.len() < 200 {
            self.out.push_str(if last.ends_with(['.', ',', ':', ';', '!', '?', '…']) { " " } else { ". " });
        } else {
            if !self.out.is_empty() {
                self.out.push('\n');
            }
            if title {
                self.out.push_str("# ");
            }
        }
        self.out.push_str(if title { &text } else { text.trim_start_matches("# ") });
        self.titled = title;
        Ok(())
    }

    fn add(&mut self, xhtml: &str) -> Result<(), String> {
        let mut rest = xhtml.trim_start_matches('\u{feff}');
        let mut reader = lenient(rest);
        let (mut line, mut heading, mut titles) = (String::new(), None::<u8>, 0usize);
        // the element being left out, how deep it is nested in itself, and the text after its start tag
        let (mut skip, mut unclosed) = (None::<(String, usize, &str)>, Vec::<String>::new());
        // where the text of a link starts, and whether the book says that it is a note
        let (mut link, mut raised) = (None::<(usize, bool)>, 0usize);
        loop {
            let event = reader.read_event().map_err(|_| INVALID)?;
            // A file's first heading of any level opens a chapter, and so does every later h1 or h2.
            macro_rules! end_line {
                () => {{
                    let title = heading.is_some_and(|h| h <= 2 || titles == 0 || self.titled);
                    if title && !line.is_empty() {
                        titles += 1;
                    }
                    self.end_line(&mut line, title)?;
                    raised = 0;
                }};
            }
            if let Some((name, depth, after)) = skip.as_mut() {
                match &event {
                    // no end tag: what follows it is the book's text after all
                    Event::Eof if unclosed.len() < MAX_UNCLOSED => {
                        rest = after.trim_start_matches('\u{feff}'); // as `lenient` does, or the positions would be off
                        reader = lenient(rest);
                        unclosed.push(std::mem::take(name));
                        skip = None;
                    }
                    Event::Eof => return Err(INVALID.into()),
                    Event::Start(e) if e.local_name().as_ref() == name => *depth += 1,
                    Event::End(e) if e.local_name().as_ref() == name => {
                        *depth -= 1;
                        if *depth == 0 {
                            skip = None;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match event {
                Event::Eof => break,
                Event::Start(e) => {
                    let name = e.local_name().as_ref().to_ascii_lowercase();
                    let kind = attr(&e, "epub:type").unwrap_or_default();
                    if (SKIPPED.contains(&&*name) || kind.contains("pagebreak")) && !unclosed.iter().any(|u| u == e.local_name().as_ref()) {
                        let (tag, after) = rest.split_at(reader.buffer_position() as usize);
                        // code is no markup, a "<" in it opens nothing, so its end is looked for as text
                        let code = matches!(&*name, "script" | "style") && !tag.ends_with("/>");
                        match code.then(|| after.find(&format!("</{}", e.name().as_ref()))) {
                            Some(None) => unclosed.push(e.local_name().as_ref().to_string()),
                            end => {
                                skip = Some((e.local_name().as_ref().to_string(), 1, after));
                                if let Some(end) = end.flatten() {
                                    rest = &after[end..];
                                    reader = lenient(rest);
                                }
                            }
                        }
                    } else if name == "a" {
                        let note = raised > 0 || kind.contains("noteref") || attr(&e, "role").is_some_and(|r| r.contains("noteref"));
                        link = attr(&e, "href").filter(|h| h.contains('#')).map(|_| (line.len(), note));
                    } else if name == "sup" {
                        raised += 1;
                        if let Some((_, note)) = link.as_mut() {
                            *note = true;
                        }
                    } else if matches!(&*name, "td" | "th") {
                        if !line.is_empty() {
                            line.push_str(", ");
                        }
                    } else if !INLINE.contains(&&*name) {
                        end_line!();
                        if let [b'h', level @ b'1'..=b'6'] = name.as_bytes() {
                            heading = Some(level - b'0');
                        }
                    }
                }
                Event::End(e) => {
                    let name = e.local_name().as_ref().to_ascii_lowercase();
                    if name == "a" {
                        if let Some((at, _)) = link.take().filter(|&(at, note)| line.get(at..).is_some_and(|text| is_note(&line[..at], text, note))) {
                            line.truncate(at);
                        }
                    } else if name == "sup" {
                        raised = raised.saturating_sub(1);
                    } else if !matches!(&*name, "td" | "th") && !INLINE.contains(&&*name) {
                        end_line!();
                        if matches!(name.as_bytes(), [b'h', b'1'..=b'6']) {
                            heading = None;
                        }
                    }
                }
                Event::Text(t) => push(&mut line, &t),
                Event::CData(t) => push(&mut line, &t),
                Event::GeneralRef(r) => match r.resolve_char_ref() {
                    Ok(Some(c)) => push(&mut line, c.encode_utf8(&mut [0; 4])),
                    _ => push(&mut line, resolve_html5_entity(&r).unwrap_or(" ")),
                },
                _ => {}
            }
        }
        self.end_line(&mut line, false)
    }
}

/// The text of an EPUB 2 or 3 book. `EPUB_LOCKED` when its text is encrypted (DRM), `INVALID_EPUB` when it is no EPUB.
pub fn epub_text(zip: &[u8]) -> Result<String, String> {
    let mut package = None;
    elements(&file(zip, "META-INF/container.xml")?.ok_or(INVALID)?, |name, e| {
        if name == "rootfile" && package.is_none() {
            package = attr(e, "full-path");
        }
    })?;
    let package = package.ok_or(INVALID)?;
    let (mut items, mut spine) = (HashMap::new(), Vec::new());
    elements(&file(zip, &package)?.ok_or(INVALID)?, |name, e| match name {
        "item" => {
            let is_text = attr(e, "media-type").is_some_and(|t| t.contains("html")) && !attr(e, "properties").is_some_and(|p| p.split_whitespace().any(|p| p == "nav"));
            if let (true, Some(id), Some(href)) = (is_text, attr(e, "id"), attr(e, "href")) {
                items.insert(id, href);
            }
        }
        "itemref" if attr(e, "linear").as_deref() != Some("no") => spine.extend(attr(e, "idref")),
        _ => {}
    })?;
    // the same file also lists fonts that are only obfuscated, so it is the encrypted chapters that count
    let mut locked = HashSet::new();
    if let Some(xml) = file(zip, "META-INF/encryption.xml")? {
        elements(&xml, |name, e| {
            if name == "CipherReference" {
                locked.extend(attr(e, "URI").map(|uri| resolve("", &uri)));
            }
        })?;
    }
    let (mut book, mut read, mut listed, mut seen) = (Book::default(), 0, HashSet::new(), HashSet::new());
    for (id, href) in spine.iter().filter_map(|id| items.get_key_value(id)) {
        if !listed.insert(id) {
            continue;
        }
        if listed.len() > MAX_CHAPTERS {
            return Err(TOO_LARGE.into());
        }
        let path = resolve(&package, href);
        if locked.contains(&path) {
            return Err("EPUB_LOCKED".into());
        }
        if !seen.insert(path.clone()) {
            continue; // a book lists each file once
        }
        let xhtml = file(zip, &path)?.ok_or(INVALID)?;
        read += xhtml.len();
        if read > MAX_DOCUMENT_XML {
            return Err(TOO_LARGE.into());
        }
        book.add(&xhtml)?;
    }
    Ok(book.out)
}
