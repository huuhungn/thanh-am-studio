//! Plain text of an EPUB book in reading order, one line per paragraph, each chapter opening with a `# Title` line
//! (the import turns those into chapters). The book's own table of contents says where chapters open; without one of
//! use, its headings do. Uses the zip reader of `docx`.
use crate::{cover::{author, credited}, docx::{joint, part, MAX_DOCUMENT_XML, MAX_TEXT}};
use quick_xml::{escape::{resolve_html5_entity, unescape}, events::{BytesStart, Event}, Reader};
use std::{borrow::Cow, collections::{HashMap, HashSet}};

const INVALID: &str = "INVALID_EPUB";
const TOO_LARGE: &str = "TEXT_FILE_TOO_LARGE";
/// Far above any real book. Finding a file walks the whole zip directory, so a made-up reading order must not repeat that without end.
const MAX_CHAPTERS: usize = 10_000;
/// Bytes of a file's path up to which its links are followed: each one is resolved against that path.
const MAX_BASE: usize = 300;
/// Levels of a table of contents told apart; deeper ones count as the last.
const MAX_DEPTH: usize = 8;
/// Entries read from a table of contents, far above any real one: each keeps its title and path.
const MAX_ENTRIES: usize = 50_000;
/// A contents with at most this many chapters ("Cover", "Start") gives way to headings that open five times as many.
const THIN: usize = 3;
/// Links in a row, each to a file of its own, that can be a printed contents.
const MIN_LIST: usize = 3;
/// What a printed contents page calls itself where its title is no heading.
const CONTENTS: &[&str] = &["contents", "table of contents", "mục lục", "nội dung"];
/// Elements that old HTML writes without an end, so they do not count as open.
const VOID: &[&str] = &["br", "hr", "img", "col"];
/// Bytes of text (some six minutes read aloud) that a nested entry holds on average to be a chapter, not a small section.
const MIN_CHAPTER: usize = 6_000;
/// Bytes from which a line is prose, never an entry of a printed contents page.
const PROSE: usize = 300;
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

/// The text that an event inside an element stands for.
fn chars<'a>(event: &'a Event) -> Option<Cow<'a, str>> {
    Some(match event {
        Event::Text(t) => Cow::Borrowed(&**t),
        Event::CData(t) => Cow::Borrowed(&**t),
        Event::GeneralRef(r) => match r.resolve_char_ref() {
            Ok(Some(c)) => c.to_string().into(),
            _ => resolve_html5_entity(r).unwrap_or(" ").into(),
        },
        _ => return None,
    })
}

/// `%XX` decoded.
fn decode(href: &str) -> String {
    let (mut bytes, mut i) = (Vec::new(), 0);
    while let Some(&b) = href.as_bytes().get(i) {
        let code = if b == b'%' { href.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None };
        bytes.push(code.unwrap_or(b));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The zip entry that `href` in the file `base` points to: fragment dropped, `%XX` decoded, `.` and `..` resolved.
fn resolve(base: &str, href: &str) -> String {
    let path = decode(href.split('#').next().unwrap_or(""));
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

/// The words of `text` alone, with a space around each, so that two titles compare whatever their case and punctuation.
fn words(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).fold(" ".into(), |all, w| all + &w.to_lowercase() + " ")
}

/// An entry of the book's own table of contents: how deep it is nested, its title, and the file and id it points to.
struct Entry {
    depth: usize,
    title: String,
    path: String,
    id: String,
}

/// The entries of an EPUB 3 `<nav epub:type="toc">` or an EPUB 2 `<navMap>` in the file `base`, and the pages that the
/// landmarks next to it call the printed contents. Broken markup ends the list.
fn contents(xml: &str, base: &str) -> (Vec<Entry>, Vec<String>) {
    let (mut entries, mut printed) = (Vec::new(), Vec::new());
    if base.len() > MAX_BASE {
        return (entries, printed);
    }
    let mut reader = lenient(xml);
    // the kind of `<nav>` around, the link being read, and whether text belongs to a title
    let (mut toc, mut landmarks, mut depth, mut title, mut link, mut titling) = (false, false, 0usize, String::new(), None::<String>, false);
    while let Ok(event) = reader.read_event() {
        let mut found = None;
        match &event {
            Event::Eof => break,
            Event::Start(e) => match &*e.local_name().as_ref().to_ascii_lowercase() {
                "nav" => {
                    let kind = attr(e, "epub:type").unwrap_or_default();
                    let is = |name| kind.split_whitespace().any(|k| k == name);
                    (toc, landmarks, depth) = (is("toc"), is("landmarks"), 0);
                }
                "ol" | "navpoint" => depth += 1,
                "a" if toc => (link, title, titling) = (attr(e, "href"), String::new(), true),
                "a" if landmarks && attr(e, "epub:type").is_some_and(|t| t.split_whitespace().any(|t| t == "toc")) => printed.extend(attr(e, "href").map(|h| resolve(base, &h))),
                "br" => title.push(' '),
                "navlabel" => (title, titling) = (String::new(), depth > 0),
                "content" if depth > 0 => found = attr(e, "src"),
                _ => {}
            },
            Event::End(e) => match &*e.local_name().as_ref().to_ascii_lowercase() {
                "nav" => (toc, landmarks) = (false, false),
                "ol" | "navpoint" => depth = depth.saturating_sub(1),
                "a" => (found, titling) = (link.take(), false),
                "navlabel" => titling = false,
                _ => {}
            },
            _ if titling => title.push_str(&chars(&event).unwrap_or_default()),
            _ => {}
        }
        if let Some(href) = found {
            let title = std::mem::take(&mut title).split_whitespace().collect::<Vec<_>>().join(" ");
            if title.contains(char::is_alphanumeric) && entries.len() < MAX_ENTRIES {
                entries.push(Entry { depth: depth.min(MAX_DEPTH), title, path: resolve(base, &href), id: decode(href.split_once('#').map_or("", |h| h.1)) });
            }
        }
    }
    (entries, printed)
}

/// Where an entry of the contents points: the line and the byte of the text, and whether its file starts there.
struct Place {
    line: usize,
    at: usize,
    first: bool,
    entry: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Mostly a link to another file of the reading order, or a link that has the name of a chapter.
    Link,
    Heading,
    /// The word for a contents, in a heading or not.
    Contents,
    Text,
    Prose,
}

/// A line of a page: its kind, whether the book's contents has an entry of that name, where it starts in the text (at the
/// line break before it) and how many files the page has linked to by its end.
struct Row {
    kind: Kind,
    named: bool,
    at: usize,
    targets: usize,
}

/// What a page is made of, to tell a printed table of contents from the book's text.
#[derive(Default)]
struct Page {
    rows: Vec<Row>,
    targets: HashSet<usize>,
}

impl Page {
    /// The first and the last-plus-one of the rows of a printed contents, with the word or heading above it. A list of
    /// links alone is none: it may be an index, notes, or a page that lets the reader choose how the story goes on. The book
    /// says that the page is its contents (`declared`), the word for one stands above, or most links have the names of
    /// chapters. In doubt it is text, as are two lines of text in a row on any page. A heading that names a chapter goes with
    /// the list only when that chapter will be opened by its entry (`entries`).
    fn list(&self, declared: bool, entries: bool) -> Option<(usize, usize)> {
        let (mut from, mut text) = (0, false);
        for block in self.rows.split_inclusive(|r| {
            let again = std::mem::replace(&mut text, r.kind == Kind::Text) && text;
            again || !declared && matches!(r.kind, Kind::Text | Kind::Prose)
        }) {
            let start = from;
            from += block.len();
            let (Some(first), Some(last)) = (block.iter().position(|r| r.kind == Kind::Link), block.iter().rposition(|r| r.kind == Kind::Link)) else { continue };
            let list = &block[first..=last];
            let links = list.iter().filter(|r| r.kind == Kind::Link).count();
            let (others, named) = (list.len() - links, list.iter().filter(|r| r.named && r.kind == Kind::Link).count());
            let targets = block[last].targets - (start + first).checked_sub(1).map_or(0, |i| self.rows[i].targets);
            let between = |r: &Row| r.kind == Kind::Heading || declared && r.kind == Kind::Text;
            let word = block[..first].iter().rposition(|r| !between(r)).filter(|&i| block[i].kind == Kind::Contents);
            let above = word.or(first.checked_sub(1).filter(|&i| block[i].kind == Kind::Heading && (declared || entries && block[i].named)));
            let sure = if declared {
                targets > 1 && others <= links && list.iter().all(|r| r.kind != Kind::Prose)
            } else {
                links >= MIN_LIST && targets >= MIN_LIST && (word.is_some() || named * 2 > links) && others <= 1 + links / 4
            };
            if sure {
                return Some((start + above.unwrap_or(first), start + last + 1));
            }
        }
        None
    }
}

#[derive(Default)]
struct Book<'a> {
    entries: &'a [Entry],
    /// The words of every title in the book's contents, sorted.
    names: &'a [String],
    out: String,
    /// The last line written is a chapter title.
    titled: bool,
    /// The contents says where chapters open, so a heading is a line like any other; for each line, whether it is one.
    heads: Option<Vec<bool>>,
    places: Vec<Place>,
    /// Entries of the contents that point to the next line written, and those that point into the line being read.
    next: Vec<usize>,
    inside: Vec<usize>,
    page: Page,
}

impl Book<'_> {
    /// Writes `line` with its spaces collapsed and empties it. Two titles in a row ("Chapter 1", "The storm") are one.
    /// `linked` letters of it are links to other files of the book; None when nothing in it links to a file of the book.
    fn end_line(&mut self, line: &mut String, title: bool, heading: bool, linked: Option<usize>) -> Result<(), String> {
        let text = std::mem::take(line).split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            self.next.append(&mut self.inside);
            return Ok(());
        }
        let named = text.len() < PROSE && self.names.binary_search(&words(&text)).is_ok();
        let kind = match () {
            _ if text.len() >= PROSE => Kind::Prose,
            _ if linked.is_none_or(|n| n == 0) && is_contents(&text) => Kind::Contents, // a link of that name leads back to it
            _ if linked.is_some_and(|n| named || n * 2 > letters(&text)) => Kind::Link,
            _ if heading => Kind::Heading,
            _ => Kind::Text,
        };
        self.page.rows.push(Row { kind, named, at: self.out.len(), targets: self.page.targets.len() });
        let title = title && self.heads.is_none();
        if self.out.len() + text.len() + 4 > MAX_TEXT {
            return Err(TOO_LARGE.into());
        }
        let last = self.out.rsplit('\n').next().unwrap_or("");
        if title && self.titled && last.len() < 200 {
            self.out.push_str(joint(last));
        } else {
            if !self.out.is_empty() {
                self.out.push('\n');
            }
            if title {
                self.out.push_str("# ");
            }
        }
        if let Some(heads) = &mut self.heads {
            self.places.extend(self.next.drain(..).map(|entry| Place { line: heads.len(), at: self.out.len(), first: self.page.rows.len() == 1, entry }));
            self.next.append(&mut self.inside);
            heads.push(heading);
        }
        self.out.push_str(if title { &text } else { text.trim_start_matches("# ") });
        self.titled = title;
        Ok(())
    }

    /// Reads the file `path`; `ids` are the entries of the contents that point into it, by id ("" for the file itself).
    /// `files` numbers the reading order.
    fn add(&mut self, xhtml: &str, path: &str, files: &HashMap<&str, usize>, mut ids: HashMap<&str, Vec<usize>>) -> Result<(), String> {
        self.page = Page::default();
        self.next.extend(ids.remove("").unwrap_or_default());
        let (line_before, placed_before, start) = (self.heads.as_ref().map_or(0, Vec::len), self.places.len(), self.out.len());
        let mut rest = xhtml.trim_start_matches('\u{feff}');
        let mut reader = lenient(rest);
        let (mut line, mut heading, mut titles) = (String::new(), None::<u8>, 0usize);
        // the element being left out, how deep it is nested in itself, and the text after its start tag
        let (mut skip, mut unclosed) = (None::<(String, usize, &str)>, Vec::<String>::new());
        // where the text of a link starts, and whether the book says that it is a note
        let (mut link, mut raised) = (None::<(usize, bool)>, 0usize);
        // where the text of a link to another file starts and how many blocks are open around it, and how many letters of the
        // line such links hold
        let (mut away, mut blocks, mut linked) = (None::<(usize, usize)>, 0usize, None::<usize>);
        loop {
            let event = reader.read_event().map_err(|_| INVALID)?;
            // A file's first heading of any level opens a chapter, and so does every later h1 or h2.
            macro_rules! end_line {
                () => {{
                    let title = heading.is_some_and(|h| h <= 2 || titles == 0 || self.titled);
                    if title && !line.is_empty() {
                        titles += 1;
                    }
                    if let Some((from, _)) = away.as_mut() {
                        linked = Some(linked.unwrap_or(0) + letters(line.get(*from..).unwrap_or("")));
                        *from = 0; // a link around whole paragraphs goes on
                    }
                    self.end_line(&mut line, title, heading.is_some(), linked)?;
                    (raised, linked) = (0, None);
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
                        let href = attr(&e, "href");
                        let target = href.as_deref().filter(|_| path.len() <= MAX_BASE).and_then(|h| files.get(&*resolve(path, h)).copied());
                        linked = linked.or(target.map(|_| 0));
                        let target = target.filter(|to| files.get(path) != Some(to));
                        self.page.targets.extend(target);
                        away = target.map(|_| (line.len(), blocks));
                        link = href.filter(|h| h.contains('#')).map(|_| (line.len(), note));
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
                        blocks += usize::from(!VOID.contains(&&*name));
                        if let [b'h', level @ b'1'..=b'6'] = name.as_bytes() {
                            heading = Some(level - b'0');
                        }
                    }
                    for name in if ids.is_empty() { &[][..] } else { &["id", "name"] } {
                        if let Some(entries) = attr(&e, name).and_then(|id| ids.remove(&*id)) {
                            // a mark after the text of a paragraph belongs to what follows it
                            if line.is_empty() || heading.is_some() { &mut self.next } else { &mut self.inside }.extend(entries);
                        }
                    }
                }
                Event::End(e) => {
                    let name = e.local_name().as_ref().to_ascii_lowercase();
                    if name == "a" {
                        if let Some((at, _)) = link.take().filter(|&(at, note)| line.get(at..).is_some_and(|text| is_note(&line[..at], text, note))) {
                            line.truncate(at);
                        }
                        if let Some((from, _)) = away.take() {
                            linked = Some(linked.unwrap_or(0) + letters(line.get(from..).unwrap_or("")));
                        }
                    } else if name == "sup" {
                        raised = raised.saturating_sub(1);
                    } else if !matches!(&*name, "td" | "th") && !INLINE.contains(&&*name) {
                        end_line!();
                        blocks = blocks.saturating_sub(usize::from(!VOID.contains(&&*name)));
                        away = away.filter(|a| a.1 <= blocks); // a link without an end tag ends with its paragraph
                        if matches!(name.as_bytes(), [b'h', b'1'..=b'6']) {
                            heading = None;
                        }
                    }
                }
                other => push(&mut line, &chars(&other).unwrap_or_default()),
            }
        }
        self.end_line(&mut line, false, false, linked)?;
        // an id the file lacks leaves the file itself, unless another entry has its start
        let lost = ids.into_values().flatten().min().filter(|_| !self.page.rows.is_empty() && !self.places[placed_before..].iter().any(|p| p.line == line_before));
        if let Some(entry) = lost {
            self.places.push(Place { line: line_before, at: start, first: true, entry });
        }
        Ok(())
    }

    /// Takes rows `from..to` of the page just read out again; the page's lines start at `line`, its places at `place`.
    fn cut(&mut self, (from, to): (usize, usize), line: usize, place: usize) {
        let (start, end) = (self.page.rows[from].at, self.page.rows.get(to).map_or(self.out.len(), |r| r.at));
        let opens = |at: usize| at == self.out.len() || at == 0 || self.out[at..].starts_with('\n');
        if !opens(start) || !opens(end) {
            return; // a title that goes on in the line of the one before
        }
        // the first line of the book has no line break before it
        let end = if start == 0 && end < self.out.len() { end + 1 } else { end };
        self.out.replace_range(start..end, "");
        self.titled &= to < self.page.rows.len();
        let Some(heads) = &mut self.heads else { return };
        heads.drain(line + from..line + to);
        let (rows, mut kept) = (self.page.rows.len(), Vec::new());
        for mut p in self.places.drain(place..) {
            if p.line >= line + to {
                (p.line, p.at) = (p.line - (to - from), p.at - (end - start));
            } else if p.line >= line + from {
                if is_contents(&self.entries[p.entry].title) {
                    continue;
                }
                if to == rows {
                    self.next.push(p.entry);
                    continue;
                }
                (p.line, p.at) = (line + from, if start == 0 { 0 } else { start + 1 });
            }
            kept.push(p);
        }
        self.places.append(&mut kept);
    }

    /// The text with a `# Title` line where each chapter of the contents opens, or None when it has fewer than two.
    /// Its top levels are chapters, and so is a deeper one that mostly starts files of its own or holds long texts:
    /// parts and chapters are, the small sections of a chapter are not.
    fn with_chapters(mut self) -> Result<Option<String>, String> {
        let (entries, heads) = (self.entries, self.heads.take().unwrap_or_default());
        let depth_of = |p: &Place| entries[p.entry].depth;
        self.places.sort_unstable_by_key(|p| (p.line, p.entry));
        let mut deepest = None;
        for depth in 0..=MAX_DEPTH {
            let (mut places, mut own, mut firsts, mut length) = (0, 0, 0, 0);
            let mut end = (usize::MAX, self.out.len(), self.out.len());
            for p in self.places.iter().rev().filter(|p| depth_of(p) <= depth) {
                if p.line != end.0 {
                    (places, end) = (places + 1, (p.line, p.at, end.1));
                }
                if depth_of(p) == depth {
                    (own, firsts, length) = (own + 1, firsts + usize::from(p.first), length + end.2 - p.at);
                }
            }
            if own == 0 {
                continue;
            }
            if deepest.is_some() && firsts * 2 <= own && length < own * MIN_CHAPTER {
                break;
            }
            if places > 1 {
                deepest = Some(depth);
            }
        }
        let Some(deepest) = deepest else { return Ok(None) };
        // the entries at one place: the last one, with the parts it is nested in
        let mut chapters: Vec<(usize, Vec<&Entry>)> = Vec::new();
        for p in self.places.iter().filter(|p| depth_of(p) <= deepest) {
            if chapters.last().is_none_or(|c| c.0 != p.line) {
                chapters.push((p.line, Vec::new()));
            }
            if let Some((_, titles)) = chapters.last_mut() {
                titles.retain(|e| e.depth < depth_of(p));
                titles.push(&entries[p.entry]);
            }
        }
        let lines: Vec<&str> = self.out.split('\n').collect();
        let (mut out, mut at) = (String::with_capacity(self.out.len()), 0);
        for (i, (line, titles)) in chapters.iter().enumerate() {
            let end = chapters.get(i + 1).map_or(lines.len(), |c| c.0);
            let title = titles.iter().fold(String::new(), |all, e| if all.is_empty() { e.title.clone() } else { format!("{all}{}{}", joint(&all), e.title) });
            let (title, printed) = opening(&title, &lines[*line..end], &heads[*line..end]);
            for text in lines[at..*line].iter().copied().chain([&*format!("# {title}")]) {
                if out.len() + text.len() + 1 > MAX_TEXT {
                    return Err(TOO_LARGE.into());
                }
                out.push_str(if out.is_empty() { "" } else { "\n" });
                out.push_str(text);
            }
            at = line + printed;
        }
        for text in &lines[at..] {
            out.push('\n');
            out.push_str(text);
        }
        if out.len() > MAX_TEXT { Err(TOO_LARGE.into()) } else { Ok(Some(out)) }
    }
}

fn is_contents(title: &str) -> bool {
    title.len() < 40 && CONTENTS.contains(&&*title.to_lowercase())
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// The title to read for a chapter that the contents calls `title`, and how many of its first `lines` print that title
/// and are left out. Headings that say more than the contents ("Chapter 1" over the name) are the title themselves.
fn opening(title: &str, lines: &[&str], heads: &[bool]) -> (String, usize) {
    let (wanted, mut said, mut part_of) = (words(title), String::from(" "), 0);
    let mut headings = true;
    for (i, line) in lines.iter().enumerate().take(4).take_while(|(_, l)| l.len() < PROSE) {
        let own = words(line);
        said.push_str(&own[1..]);
        headings &= heads[i];
        if said == wanted {
            return (title.into(), i + 1);
        }
        if own == wanted && said.len() < 200 || headings && said.contains(&wanted) {
            return (lines[..i].iter().rev().fold(line.to_string(), |all, l| format!("{l}{}{all}", joint(l))), i + 1);
        }
        if headings && said.len() > 1 && wanted.contains(&said) {
            part_of = i + 1;
        }
    }
    (title.into(), part_of)
}

/// The book's text, its chapters opening where `entries` say or, without any, at its headings. None when the entries
/// name fewer than two places in it. `printed` are the pages that the book calls its table of contents,
/// `names` the words of the titles in it, sorted.
fn read(pages: &[(String, String)], printed: &HashSet<String>, names: &[String], entries: &[Entry]) -> Result<Option<String>, String> {
    let files: HashMap<&str, usize> = pages.iter().enumerate().map(|(i, (path, _))| (&**path, i)).collect();
    let mut ids: Vec<HashMap<&str, Vec<usize>>> = vec![HashMap::new(); pages.len()];
    for (i, e) in entries.iter().enumerate() {
        if let Some(&file) = files.get(&*e.path) {
            ids[file].entry(&e.id).or_default().push(i);
        }
    }
    if !entries.is_empty() && ids.iter().map(HashMap::len).sum::<usize>() < 2 {
        return Ok(None);
    }
    let mut book = Book { entries, names, heads: (!entries.is_empty()).then(Vec::new), ..Book::default() };
    for ((path, xhtml), ids) in pages.iter().zip(ids) {
        let before = (book.out.len(), book.titled, book.heads.as_ref().map_or(0, Vec::len), book.places.len());
        book.add(xhtml, path, &files, ids)?;
        let Some(rows) = book.page.list(printed.contains(path), book.heads.is_some()) else { continue };
        if rows == (0, book.page.rows.len()) {
            book.out.truncate(before.0);
            book.titled = before.1;
            if let Some(heads) = &mut book.heads {
                heads.truncate(before.2);
            }
            // a part whose page only lists its chapters still gives its title to the first of them
            let left: Vec<usize> = book.places.drain(before.3..).map(|p| p.entry).filter(|&i| !is_contents(&entries[i].title)).collect();
            book.next.extend(left);
        } else {
            book.cut(rows, before.2, before.3);
        }
    }
    if entries.is_empty() { Ok(Some(book.out)) } else { book.with_chapters() }
}

/// Where the file is that lists what the book consists of.
fn package(zip: &[u8]) -> Result<String, String> {
    let mut package = None;
    elements(&file(zip, "META-INF/container.xml")?.ok_or(INVALID)?, |name, e| {
        if name == "rootfile" && package.is_none() {
            package = attr(e, "full-path");
        }
    })?;
    Ok(package.ok_or(INVALID)?)
}

/// The title and the author of a book and the picture of its cover, as far as it names them. The picture is as it is in the book, not checked.
pub fn epub_about(zip: &[u8]) -> (Option<String>, Option<String>, Option<Vec<u8>>) {
    let Some((xml, package)) = package(zip).ok().and_then(|p| Some((file(zip, &p).ok()??, p))) else { return (None, None, None) };
    let (mut people, mut name, mut named, mut cover, mut pictures) = (Vec::<(Option<String>, String)>::new(), None::<(Option<String>, String)>, None, None, HashMap::new());
    // the first title is the main one; a book may add its subtitle or its series as more of them
    let (mut title, mut heading) = (None, None::<String>);
    // EPUB 3 gives a role in an element of its own, which names the person by id: whether one of theirs is that of an author
    let (mut role, mut roles) = (None::<(String, String)>, HashMap::<String, bool>::new());
    let mut reader = lenient(&xml);
    while let Ok(event) = reader.read_event() {
        // a title that is never closed ends where the next thing about the book begins
        if matches!(&event, Event::End(e) if e.local_name().as_ref() == "title") || matches!(&event, Event::Start(e) if ["title", "creator", "meta"].contains(&e.local_name().as_ref())) {
            title = title.or(heading.take().and_then(|t| credited(&t)).filter(|t| t.chars().any(char::is_alphanumeric)));
        }
        match &event {
            Event::Eof => break,
            Event::Start(e) => match e.local_name().as_ref() {
                "title" if title.is_none() => heading = Some(String::new()),
                // EPUB 2 says here who else worked on the book: its translator, its illustrator
                "creator" if attr(e, "opf:role").is_none_or(|r| r.trim().eq_ignore_ascii_case("aut")) => name = Some((attr(e, "id"), String::new())),
                "meta" if attr(e, "property").as_deref() == Some("role") && attr(e, "scheme").is_none_or(|s| s == "marc:relators") => {
                    role = attr(e, "refines").and_then(|r| Some((r.strip_prefix('#')?.to_string(), String::new())));
                }
                "meta" if attr(e, "name").as_deref() == Some("cover") => named = named.or(attr(e, "content")),
                "item" if attr(e, "media-type").is_some_and(|t| t.starts_with("image/")) => {
                    if let (Some(id), Some(href)) = (attr(e, "id"), attr(e, "href")) {
                        if cover.is_none() && attr(e, "properties").is_some_and(|p| p.split_whitespace().any(|p| p == "cover-image")) {
                            cover = Some(href.clone());
                        }
                        pictures.insert(id, href);
                    }
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == "creator" => {
                if let Some((id, name)) = name.take().and_then(|(id, n)| Some((id, credited(&n)?))).filter(|_| people.len() < 100) {
                    people.push((id, name));
                }
            }
            Event::End(e) if e.local_name().as_ref() == "meta" => {
                if let Some((id, code)) = role.take() {
                    *roles.entry(id).or_default() |= code.trim().eq_ignore_ascii_case("aut");
                }
            }
            _ => {
                if let (Some(said), Some(text)) = (heading.as_mut().or(name.as_mut().map(|n| &mut n.1)).or(role.as_mut().map(|r| &mut r.1)), chars(&event)) {
                    said.push_str(&text);
                }
            }
        }
    }
    let picture = cover.or_else(|| pictures.remove(&named?)).and_then(|href| part(zip, &resolve(&package, &href)).ok()?);
    let mut authors = Vec::new();
    for (id, name) in people {
        if id.and_then(|id| roles.get(&id).copied()).unwrap_or(true) && !authors.contains(&name) && authors.len() < 20 {
            authors.push(name);
        }
    }
    (title, author(&authors.join(", ")), picture)
}

/// The text of an EPUB 2 or 3 book. `EPUB_LOCKED` when its text is encrypted (DRM), `INVALID_EPUB` when it is no EPUB.
pub fn epub_text(zip: &[u8]) -> Result<String, String> {
    let package = package(zip)?;
    let (mut items, mut spine, mut hrefs) = (HashMap::new(), Vec::new(), HashMap::new());
    // the tables of contents of EPUB 3 and EPUB 2, and the pages the book calls its printed one
    let (mut nav, mut ncx, mut toc, mut printed) = (None, None, None, HashSet::new());
    elements(&file(zip, &package)?.ok_or(INVALID)?, |name, e| match name {
        "item" => {
            let (id, href, kind) = (attr(e, "id"), attr(e, "href"), attr(e, "media-type").unwrap_or_default());
            let is_nav = attr(e, "properties").is_some_and(|p| p.split_whitespace().any(|p| p == "nav"));
            if is_nav && nav.is_none() {
                nav = href.clone();
            } else if kind == "application/x-dtbncx+xml" && ncx.is_none() {
                ncx = href.clone();
            }
            if let (Some(id), Some(href)) = (id, href) {
                if kind.contains("html") && !is_nav {
                    items.insert(id, href);
                } else {
                    hrefs.insert(id, href);
                }
            }
        }
        "spine" => toc = attr(e, "toc"),
        "itemref" if attr(e, "linear").as_deref() != Some("no") => spine.extend(attr(e, "idref")),
        "reference" if attr(e, "type").as_deref() == Some("toc") && package.len() <= MAX_BASE => printed.extend(attr(e, "href").map(|h| resolve(&package, &h))),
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
    let (mut pages, mut size, mut listed, mut seen) = (Vec::new(), 0, HashSet::new(), HashSet::new());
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
        size += xhtml.len();
        if size > MAX_DOCUMENT_XML {
            return Err(TOO_LARGE.into());
        }
        pages.push((path, xhtml));
    }
    // a contents that is missing, broken or of no use is no reason to refuse the book
    let ncx = toc.and_then(|id| hrefs.remove(&id)).or(ncx);
    let mut lists = Vec::new();
    for path in [nav, ncx].into_iter().flatten().map(|href| resolve(&package, &href)) {
        if let Ok(Some(xml)) = file(zip, &path) {
            let (entries, pages) = contents(&xml, &path);
            lists.push(entries);
            printed.extend(pages);
        }
    }
    let mut names: Vec<String> = lists.iter().flatten().map(|e| words(&e.title)).collect();
    names.sort_unstable();
    let chapters = |text: &str| text.lines().filter(|l| l.starts_with("# ")).count();
    let mut thin = None;
    for entries in lists.iter().filter(|l| !l.is_empty()) {
        if let Some(text) = read(&pages, &printed, &names, entries)? {
            if chapters(&text) > THIN {
                return Ok(text);
            }
            thin = thin.or(Some(text));
        }
    }
    let headings = read(&pages, &printed, &names, &[])?.unwrap_or_default();
    Ok(thin.filter(|text| chapters(&headings) < 5 * chapters(text)).unwrap_or(headings))
}
