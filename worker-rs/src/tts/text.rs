//! The text side of `tts()` (row L): the per-item text check with the token cap and `split_pauses` from `worker/main.py`, and VieNeu's
//! chunker `normalize_to_chunks_v3_with_gaps` (`vieneu_utils/phonemize_text.py`, `core_utils.py`), ported statement by statement.
//!
//! Python's `re` patterns keep their shape; their `\s`, `\d`, `\w` and case-insensitive letters become explicit classes built from
//! Python's own tables ([`super::pyuni`]). Lengths and indices count code points, as Python's `str` does.

use super::pyuni::{self, is_space};
use super::spoken::{self, spoken};
use crate::error::{Result, WorkerError};
use regex::{Captures, Regex};
use sea_g2p_rs::lang::vi::resources::{BRAND_NAMES_VI, CURRENCY_KEY, MEASUREMENT_KEY_VI};
use sea_g2p_rs::lang::vi::Normalizer;
use sea_g2p_rs::punc::apply_punc_norm;
use std::borrow::Cow;
use std::sync::OnceLock;

/// `MAX_TOKEN_CHARS`: the longest run without whitespace a text may hold.
pub const MAX_TOKEN_CHARS: usize = 600;

/// The per-item check of `tts()`: `text` is `None` when the item has no string `text`.
pub fn check_text(text: Option<&str>) -> Result<()> {
    match text {
        Some(t) if !pyuni::strip(t).is_empty() && pyuni::len(t) <= 100_000 => {}
        _ => {
            return Err(WorkerError::new(
                "INVALID_TEXT",
                "Supply non-empty text, at most 100,000 characters per segment.",
            ))
        }
    }
    if pyuni::split(text.unwrap_or_default()).any(|token| pyuni::len(token) > MAX_TOKEN_CHARS) {
        return Err(WorkerError::new(
            "INVALID_TEXT",
            format!("Có một chuỗi liền dài hơn {MAX_TOKEN_CHARS} ký tự mà không có dấu cách. Hãy thêm dấu cách để chia nhỏ."),
        ));
    }
    Ok(())
}

pub(super) fn class_body(ranges: impl Iterator<Item = (u32, u32)>) -> String {
    ranges.map(|(a, b)| if a == b { format!("\\x{{{a:x}}}") } else { format!("\\x{{{a:x}}}-\\x{{{b:x}}}") }).collect()
}

/// `\s` as a class body.
pub(super) fn py_s() -> String {
    class_body(pyuni::space_ranges())
}

/// `\d` as a class body.
fn py_d() -> String {
    class_body(pyuni::decimal_ranges())
}

/// A pattern word matched as `re.IGNORECASE` matches it.
pub(super) fn folded(word: &str) -> String {
    word.chars().map(|l| format!("[{}]", class_body(pyuni::fold_set(l).iter().map(|&c| (c, c))))).collect()
}

/// `PAUSE_MARK` (`main.py:79`). `(?!\w)[^\]]*\]` is written `(?:[^\]\w][^\]]*)?\]`, which matches the same spans, so the linear-time
/// `regex` crate runs it: a backtracking engine is quadratic on long whitespace runs, and fancy-regex then stops at its backtrack limit.
pub(super) fn pause_mark_pattern() -> String {
    let (s, d, w) = (py_s(), py_d(), class_body(pyuni::word_ranges()));
    format!(
        r"\[[{s}]*(?:(?:{}|{})(?:[^\]{w}][^\]]*)?|{}[{s}]*(?:[{d}][^\]]*)?)\]",
        folded("nghỉ"),
        folded("pause"),
        folded("nghi")
    )
}

struct Patterns {
    mark: Regex,
    run: Regex,
    value: Regex,
    emotion_split: Regex,
    emotion_token: Regex,
    frame_markup: Regex,
    newline: Regex,
    minor_punct: Regex,
    token_keep_en: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| {
        let (s, d, mark) = (py_s(), py_d(), pause_mark_pattern());
        let unit = ["ms", "second", "sec", "s", "giây", "giay"].map(folded);
        Patterns {
            run: Regex::new(&format!("[{s}]*(?:{mark}[{s}]*)+")).unwrap(),
            mark: Regex::new(&mark).unwrap(),
            // PAUSE_VALUE (`main.py:80`), as `fullmatch`.
            value: Regex::new(&format!(
                r"\A\[[{s}]*(?:{}|{}|{})[{s}]*(?:([{d}]+(?:[.,][{d}]+)?)[{s}]*({}|{}{}?|{}|{}|{}|{})?[{s}]*)?\]\z",
                folded("nghỉ"),
                folded("nghi"),
                folded("pause"),
                unit[0],
                unit[1],
                folded("s"),
                unit[2],
                unit[3],
                unit[4],
                unit[5]
            ))
            .unwrap(),
            emotion_split: Regex::new(&format!(r"(\[[^\]]+\]|<\|emotion_[{d}]+\|>)")).unwrap(),
            emotion_token: Regex::new(&format!(r"<\|emotion_[{d}]+\|>")).unwrap(),
            frame_markup: Regex::new(&format!(r"<\|emotion_[{d}]+\|>|</?en>")).unwrap(),
            newline: Regex::new(r"[\r\n]+").unwrap(),
            // `(?<=[,;:\-–—])\s+` as the group of `[,;:\-–—](\s+)`: the punctuation is never whitespace, so the spans are the same.
            minor_punct: Regex::new(&format!(r"[,;:\-–—]([{s}]+)")).unwrap(),
            // `<en>.*?</en>|\S+` with IGNORECASE | DOTALL; `e` and `n` fold only to their ASCII capitals.
            token_keep_en: Regex::new(&format!(r"(?s)<[eE][nN]>.*?</[eE][nN]>|[^{s}]+")).unwrap(),
        }
    })
}

/// `pause_seconds(mark)`: seconds of a pause mark (bare = 1 s, no unit = seconds), or `None` when it does not parse.
fn pause_seconds(mark: &str) -> Option<f64> {
    let m = patterns().value.captures(mark)?;
    let Some(number) = m.get(1) else { return Some(1.0) };
    // float() reads every Unicode decimal digit; the comma is the decimal separator.
    let ascii: String = number
        .as_str()
        .chars()
        .map(|c| if c == ',' { '.' } else { pyuni::decimal(c).map_or(c, |v| char::from(b'0' + v as u8)) })
        .collect();
    let value: f64 = ascii.parse().ok()?;
    let ms = m.get(2).map_or("s".to_string(), |u| u.as_str().to_lowercase()) == "ms";
    Some(if ms { value / 1000.0 } else { value })
}

/// `split_pauses(text)`: each spoken part with the silence before it, and the trailing silence.
pub fn split_pauses(text: &str) -> Result<(Vec<(String, f64)>, f64)> {
    let p = patterns();
    let mut replaced = String::with_capacity(text.len());
    let mut last = 0;
    for run in p.run.find_iter(text) {
        replaced.push_str(&text[last..run.start()]);
        let kept: String = p
            .mark
            .find_iter(run.as_str())
            .filter(|m| pause_seconds(m.as_str()).is_some())
            .map(|m| m.as_str())
            .collect();
        if !kept.is_empty() {
            replaced.push_str(&kept);
        } else if !(run.start() == 0
            || run.end() == text.len()
            || text[run.end()..].starts_with([',', '.', ';', ':', '!', '?', '…']))
        {
            replaced.push(' ');
        }
        last = run.end();
    }
    replaced.push_str(&text[last..]);
    let text = replaced;
    let (mut parts, mut pause, mut pos) = (Vec::new(), 0.0f64, 0);
    for m in p.mark.find_iter(&text) {
        let chunk = pyuni::strip(&text[pos..m.start()]);
        if !chunk.is_empty() {
            parts.push((chunk.to_string(), pause));
            pause = 0.0;
        }
        let Some(seconds) = pause_seconds(m.as_str()) else {
            return Err(WorkerError::py("TypeError", "'<=' not supported between instances of 'float' and 'NoneType'"));
        };
        if !(0.05..=10.0).contains(&seconds) {
            return Err(WorkerError::new("INVALID_TEXT", "Khoảng nghỉ phải từ 0,05 đến 10 giây."));
        }
        pause += seconds;
        pos = m.end();
    }
    let chunk = pyuni::strip(&text[pos..]);
    if !chunk.is_empty() {
        parts.push((chunk.to_string(), pause));
        pause = 0.0;
    }
    if parts.is_empty() {
        return Err(WorkerError::new("INVALID_TEXT", "Đoạn chỉ có khoảng nghỉ, chưa có lời để đọc."));
    }
    Ok((parts, pause))
}

// ---- the VieNeu chunker ----

const OPENERS: &[char] = &['(', '[', '{', '“', '‘', '«', '‹', '「', '『'];
const CLOSERS: &[char] = &[')', ']', '}', '”', '’', '»', '›', '」', '』'];
const SENT_END: &[char] = &['.', '!', '?', '…'];
const CONN_WORDS: &[&str] = &["và", "nhưng", "hoặc", "song", "rồi", "nên", "vì", "nếu", "khi", "để", "do", "bởi"];
const CONN_PAIRS: &[(&str, &str)] = &[
    ("sau", "khi"),
    ("trước", "khi"),
    ("trong", "khi"),
    ("mỗi", "khi"),
    ("đến", "khi"),
    ("tới", "khi"),
    ("cho", "nên"),
    ("cho", "đến"),
    ("bởi", "vì"),
    ("nếu", "như"),
    ("tuy", "nhiên"),
    ("thế", "nhưng"),
    ("vì", "vậy"),
    ("vì", "thế"),
    ("do", "đó"),
    ("sau", "đó"),
];
const CONN_STRIP: &[char] = &['"', '\'', '“', '”', '‘', '’', '(', ')', '[', ']', '«', '»', '…'];
const NUMBER_WORDS: &[&str] = &[
    "không", "một", "mốt", "hai", "ba", "bốn", "tư", "năm", "lăm", "sáu", "bảy", "tám", "chín", "mười", "mươi", "trăm",
    "nghìn", "ngàn", "triệu", "tỷ", "tỉ", "linh", "lẻ", "phẩy", "chấm",
];
const CHUNK_TAIL_SLACK: usize = 15;

fn trailing_close(c: char) -> bool {
    CLOSERS.contains(&c) || ['"', '\'', '’', '”'].contains(&c)
}

/// `_scan_sentences(text, quote_aware)`: `(sentences, balanced)`.
fn scan_sentences(text: &[char], quote_aware: bool) -> (Vec<String>, bool) {
    let n = text.len();
    let (mut sentences, mut start, mut i, mut depth, mut in_quote) = (Vec::new(), 0, 0, 0usize, false);
    while i < n {
        let ch = text[i];
        if quote_aware && ch == '"' {
            in_quote = !in_quote;
        } else if quote_aware && OPENERS.contains(&ch) {
            depth += 1;
        } else if quote_aware && CLOSERS.contains(&ch) {
            depth = depth.saturating_sub(1);
        } else if SENT_END.contains(&ch) && depth == 0 && !in_quote {
            let mut j = i + 1;
            while j < n && SENT_END.contains(&text[j]) {
                j += 1;
            }
            while j < n && trailing_close(text[j]) {
                j += 1;
            }
            if j >= n || is_space(text[j]) {
                sentences.push(text[start..j].iter().collect::<String>());
                start = j;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    if start < n {
        sentences.push(text[start..].iter().collect());
    }
    let kept = sentences.iter().map(|s| pyuni::strip(s)).filter(|s| !s.is_empty()).map(str::to_string).collect();
    (kept, depth == 0 && !in_quote)
}

/// `split_into_sentences(text)`.
pub(super) fn split_into_sentences(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (sentences, balanced) = scan_sentences(&chars, true);
    if balanced {
        sentences
    } else {
        scan_sentences(&chars, false).0
    }
}

/// `_emotion_tag_token(tag)`.
pub fn emotion_tag_token(tag: &str) -> Option<String> {
    let t = pyuni::strip(tag);
    if t.starts_with("<|") {
        return Some(t.to_string());
    }
    let chars: Vec<char> = t.chars().collect();
    let inner: String = chars.get(1..chars.len().saturating_sub(1)).unwrap_or_default().iter().collect();
    let k = match pyuni::strip(&inner).to_lowercase().as_str() {
        "chuckle" | "cười" | "cuoi" => 1,
        "sigh" | "thở dài" | "tho dai" => 2,
        "clear throat" | "hắng giọng" | "hang giong" => 3,
        _ => return None,
    };
    Some(format!("<|emotion_{k}|>"))
}

/// `_EMOTION_SPLIT_RE.split(text)`: text and tags alternate, text first and last (the tags at odd indices).
pub fn emotion_split(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut pos = 0;
    for m in patterns().emotion_split.find_iter(text) {
        parts.push(&text[pos..m.start()]);
        parts.push(m.as_str());
        pos = m.end();
    }
    parts.push(&text[pos..]);
    parts
}

/// The normaliser on a text as the app sent it, with the readings of sea-g2p 0.10 that newer versions make worse.
pub(super) fn normalize(text: &str, norm: &Normalizer, punc_norm: bool) -> String {
    let longest = if text.split_whitespace().any(|word| word.len() > LONGEST_WORD) { 200 } else { LONGEST };
    if text.len() > longest {
        let pieces = pieces(text, longest).into_iter().map(|piece| normalize(piece, norm, punc_norm));
        return pieces.filter(|piece| !piece.is_empty()).collect::<Vec<_>>().join(" ");
    }
    // The normaliser's name of the letter P is "phê"; people say "pê". The word itself ("phê duyệt") waits as "phể", which is no word.
    let text = spoken(text);
    let text = words().replace_all(&text, |c: &Captures| match &c[0] {
        "phê" => "phể".to_string(),
        "Phê" => "Phể".to_string(),
        "PHÊ" => "PHỂ".to_string(),
        word => word.to_string(),
    });
    let text = keep_emphasis(&keep_signs(&text)).into_owned();
    let read = spoken::in_vietnamese(&text, |text| keep_english(text, normalize_capitals(text, norm, punc_norm)));
    words()
        .replace_all(&read, |c: &Captures| match &c[0] {
            "phê" => "pê".to_string(),
            "phể" => "phê".to_string(),
            "nghành" => "ngành".to_string(),
            word => word.to_string(),
        })
        .into_owned()
}

/// Runs of letters: "phê" alone, not in "phểu", "phên" or "Phêrô", but in "cà_phê".
fn words() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| Regex::new(r"\p{L}+").unwrap())
}

/// Bytes of a text the normaliser takes at once: its patterns reach their backtrack limit, which is a panic, in a row of numbers of some
/// 12,000 bytes and in a sentence of some 80,000, and the app sends up to 100,000 characters.
const LONGEST: usize = 6_000;

/// Without a space they reach it, or take minutes, from some 2,000 bytes on. No word or address is that long.
const LONGEST_WORD: usize = 1_000;

/// The text cut into pieces of at most `longest` bytes: behind the last sentence of the second half, else a comma, else a space, else anywhere.
fn pieces(mut text: &str, longest: usize) -> Vec<&str> {
    let mut out = Vec::new();
    while text.len() > longest {
        let end = (0..=longest).rev().find(|at| text.is_char_boundary(*at)).unwrap();
        let head = &text[..end];
        let behind = |marks: &[&str]| {
            marks.iter().filter_map(|m| head.rfind(m)).max().map(|at| at + 1).filter(|at| *at > longest / 2)
        };
        let cut = behind(&[". ", "! ", "? ", "\n"])
            .or(behind(&[", "]))
            .or(head.rfind(' '))
            .filter(|at| *at > 0)
            .unwrap_or(head.len());
        // Not inside <en> tags.
        let open = head[..cut].rfind("<en>").filter(|at| *at > 0 && !head[*at..cut].contains("</en>"));
        out.push(&text[..open.unwrap_or(cut)]);
        text = &text[open.unwrap_or(cut)..];
    }
    out.push(text);
    out
}

/// The sentences as the normaliser parts them to tell a line in capitals; a quote or a bracket may hold several.
fn sentence_rule() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| Regex::new(r"(?s).+?(?:[.!?…][^\p{L}\p{N}\s]*(?:\s+|$)|\n+|$)").unwrap())
}

/// Since 0.13 the "_" of an emphasis is stripped, and its words count like any other: one in capitals is spelled out ("_SALE_ 50%"), and one
/// without an accent can make the line an English one, numbers included ("_Hotline_: 1900 1234 mua ngay"). One "_" more in front keeps the
/// pair from being stripped, so the text is read as in 0.10; all of them are dropped at the end. Where that one would be spoken, "ʼ" stands in
/// for it: a letter without a sound.
fn keep_emphasis(text: &str) -> Cow<'_, str> {
    static P: OnceLock<Regex> = OnceLock::new();
    let rule = P.get_or_init(|| {
        Regex::new(concat!(
            r"(?is)<en>.*?</en>|\b(_{1,3})[^\s_](?:[^_\n]*?[^\s_])?(_{1,3})\b",
            r"(\.(?:txt|log|tar|gz|zip|sh|py|js|cpp|h|json|xml|yaml|yml|md|csv|pdf|docx|xlsx|exe|dll|so|config)\b)?",
        ))
        .unwrap()
    });
    rule.replace_all(text, |c: &regex::Captures| {
        let (before, after) = (&text[..c.get(0).unwrap().start()], &text[c.get(0).unwrap().end()..]);
        let pair = c.get(1).is_some_and(|open| open.as_str() == &c[2]);
        let address = before.rsplit(char::is_whitespace).next().is_some_and(|word| word.contains(['/', '@']));
        let joined = after.strip_prefix('.').is_some_and(|rest| rest.starts_with(char::is_alphanumeric)); // "_SALE_.mua ngay"
        let more = match pair {
            true if address => "ʼ",           // in an address the "_" are read
            true if c.get(3).is_some() => "", // the name of a file: "__init__.py"
            true if joined => "ʼ",
            true => "_",
            false => "",
        };
        format!("{more}{}", &c[0])
    })
}

/// Since 0.13 a brand waits in a lower-case placeholder, so a line in capitals that names one is no longer taken for prose and its foreign
/// words are spelled out ("HIGHLANDS COFFEE", "FLASH SALE ZALOPAY"). Such a sentence is read with a capital token instead, which then gets
/// the brand's reading. Where the token is spelled out too ("SALE 50% ZALOPAY"), 0.10 did the same to the other words.
fn normalize_capitals(text: &str, norm: &Normalizer, punc_norm: bool) -> String {
    static P: OnceLock<[Regex; 2]> = OnceLock::new();
    let plain = norm.normalize(text, punc_norm);
    let [brands, token] = P.get_or_init(|| {
        let mut names: Vec<_> = BRAND_NAMES_VI.keys().map(|k| regex::escape(&k.to_uppercase())).collect();
        names.sort_by_key(|k| std::cmp::Reverse(k.len())); // "ZALO PAY" before "ZALO"
        [
            &format!(r"(\b|_)({})(\b|_)", names.join("|")), // "_": "__SALE ZALOPAY__"
            "qzq|qui dét qui",
        ]
        .map(|rule| Regex::new(rule).unwrap())
    });
    let mut readings = Vec::new();
    let hidden = sentence_rule().replace_all(text, |s: &regex::Captures| {
        if s[0].contains(char::is_lowercase) {
            return s[0].to_string();
        }
        let hide = |c: &regex::Captures| {
            readings.push(BRAND_NAMES_VI[&c[2].to_lowercase()].as_str());
            format!("{}QZQ{}", &c[1], &c[3])
        };
        brands.replace_all(&s[0], hide).into_owned()
    });
    if readings.is_empty() || !readings.iter().all(|r| plain.contains(r)) {
        return plain; // no brand, or one in an address ("ZALO.ME/SHOP")
    }
    let line = norm.normalize(&hidden, punc_norm);
    if token.find_iter(&line).count() != readings.len() {
        return plain;
    }
    let mut next = readings.iter();
    token.replace_all(&line, |_: &regex::Captures| next.next().unwrap().to_string()).into_owned()
}

/// Brands that stay English. A sentence in English keeps them as written, but the chunker joins it to Vietnamese ones and the text is normalised
/// once more before it is read, so they are marked here. And "the" before a brand in a Vietnamese line ("Dịch câu: I use the Zalo app") is the
/// article where 0.10 read the brand in English; beside the Vietnamese reading the engine would take it for a Vietnamese word.
fn keep_english(text: &str, line: String) -> String {
    static P: OnceLock<[Regex; 3]> = OnceLock::new();
    let [written, read, spelled] = P.get_or_init(|| {
        let any = |names: Vec<&String>| names.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|");
        let mut names: Vec<_> = BRAND_NAMES_VI.keys().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.len())); // "zalo pay" before "zalo"
        let changed = names.iter().copied().filter(|n| BRAND_NAMES_VI[*n] != **n && *n != "vietcombank").collect();
        [
            &format!(r"(?is)<en>.*?</en>|(?:\b|_)(the)\s+({})(?:\b|_)", any(names)),
            &format!(r"(?is)<en>.*?</en>|\bthe ({})\b|\b({})\b", any(BRAND_NAMES_VI.values().collect()), any(changed)),
            r"^(?:MoMo|GoMo|VinMoMo|Vietcombank|(?i:co\.opmart)|\p{Lu}{2}.*\p{Ll}.*)$", // 0.10 cut these up, or spelled them in Vietnamese
        ]
        .map(|rule| Regex::new(rule).unwrap())
    });
    let english = text.contains(char::is_lowercase) && !text.contains(|c: char| c.is_alphabetic() && !c.is_ascii());
    let capitals = |word: &str| !word.contains(char::is_lowercase);
    let articles: Vec<_> = written
        .captures_iter(text)
        .filter_map(|c| Some((c.get(1)?.as_str(), c.get(2)?.as_str())))
        .map(|(the, name)| !spelled.is_match(name) && (!capitals(name) || capitals(the)))
        .collect();
    let known = read.captures_iter(&line).filter(|c| c.get(1).is_some()).count() == articles.len();
    let mut articles = articles.into_iter();
    let mark = |c: &regex::Captures| match (c.get(1), c.get(2)) {
        (Some(reading), _) if known && articles.next() == Some(true) => format!("<en>the</en> {}", reading.as_str()),
        (_, Some(name)) if english => {
            name.as_str().split(' ').map(|w| format!("<en>{w}</en>")).collect::<Vec<_>>().join(" ")
        }
        _ => c[0].to_string(),
    };
    read.replace_all(&line, mark).into_owned()
}

/// Keeps the readings of sea-g2p 0.10 that the app's own text rules are built on (`SIGN` in `src/domain.ts`), where newer versions read
/// worse. What stands between `<en>` tags goes to the English engine as written.
fn keep_signs(text: &str) -> String {
    static TAGGED: OnceLock<Regex> = OnceLock::new();
    let tagged = TAGGED.get_or_init(|| Regex::new(r"(?is)<en>.*?</en>").unwrap());
    let kept = keep_slashes(&keep_dashes(&keep_marks(text))).into_owned();
    let mut spans = tagged.find_iter(text);
    tagged.replace_all(&kept, |_: &regex::Captures| spans.next().map_or("", |m| m.as_str())).into_owned()
}

/// Since 0.13 "Đ/c" is always an address (a person's is "đồng chí" by now: `spoken`), and the "P/S:" of a postscript is read as a unit.
fn keep_slashes(text: &str) -> Cow<'_, str> {
    static P: OnceLock<Regex> = OnceLock::new();
    let rule = P.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?:(\dk?)|\b)(đ/c)(?:(\s*[:\d]|\s+(?:(?:số|đại lộ|ngõ|ngách|hẻm|phường|xã|",
            r"thị trấn|thị xã|thôn|ấp|xóm|khu|tòa|toà|tầng|quận|huyện|thành phố|chung cư|tp|kcn|kđt|kdc)\b|(?:lô|kiệt|km|ql)\s*\p{L}{0,2}\d|",
            r"(?:đường|phố|tỉnh)\s+(?:số|(?-i:[\p{Lu}\d]))))|\b)|\bp/s(\s*:)|(?-i:_đ/c(?:\b|_|\d)|đ/c_)",
        ))
        .unwrap()
    });
    rule.replace_all(text, |c: &regex::Captures| {
        let Some(address) = c.get(2) else {
            return match c.get(4) {
                Some(colon) => format!("PS{}", colon.as_str()),
                None => c[0].replace("đ/c", "địa chỉ"), // 0.13 reads it only without a "_" beside it
            };
        };
        let rest = &c[0][address.end() - c.get(0).unwrap().start()..];
        match (c.get(1), c.get(3)) {
            (Some(digit), _) => format!("{} đồng/c{rest}", digit.as_str()),
            (_, Some(address)) if &c[2] == "đ/c" => format!("đ/c {}", address.as_str().trim_start()), // "đ/c5"
            _ => c[0].to_string(),
        }
    })
}

/// Since 0.13 the normaliser strips Markdown, and with it signs that are read: "+", "#" or "*" before a number at the start of a line
/// ("+ 5 điểm"), "-" before a percentage, ">" before a small letter, and the stars of a dial code ("*100*mã thẻ#"), a masked number
/// ("9704 **** **** 1234"), a formula ("(a+b)*(c+d)*e") or a file pattern ("*.mp3, *.wav"). No such mark starts behind a "_", which is not
/// read, so one goes before them. List marks before a word ("+ Phòng ngủ"), quotes (">Trích dẫn") and "**chữ**" are still stripped, but not
/// the mark of a line in capitals, where the normaliser would then read its abbreviations otherwise ("+ CTKM THÁNG 5"); the app has already removed the emphasis that ends before a space or a mark.
fn keep_marks(text: &str) -> Cow<'_, str> {
    static P: OnceLock<[Regex; 4]> = OnceLock::new();
    if !text.contains(['+', '#', '*', '-', '\u{2212}', '>']) {
        return Cow::Borrowed(text);
    }
    let [start, star, read, folders] = P.get_or_init(|| {
        [
            r"^(\s*)((?:[+#*]\s+)+[^\p{L}\p{N}]*(?:(?:âm|VND|VNĐ|USD|US\$|EUR|GBP|JPY|CNY|NDT|KRW|THB|en>)[^\p{L}\p{N}]*)?\p{N}|(?:[+#*]\s+|>)\P{Ll}*$|[-\x{2212}]\s+\d[\d.,]*\s*%|>\s*\p{Ll})",
            r"(^|[^\p{L}\p{N}*_~])\*",
            r"^(?:\*?#?\d|\*\B|[^*\s])", // what follows a star that is not emphasis
            r"([/\\])\*\*([^\p{L}\p{N}*#]|$)", // "src/**/*.ts"
        ]
        .map(|rule| Regex::new(rule).unwrap())
    });
    let text = start.replace(text, "${1}_$2");
    // In an address ("https://a.vn/*.html", "?q=*") nothing is added.
    let address = |text: &str| text.rsplit(is_space).next().is_some_and(|w| w.contains("://"));
    let text = folders.replace_all(&text, |c: &regex::Captures| {
        if address(&text[..c.get(0).unwrap().start()]) {
            c[0].to_string()
        } else {
            format!("{}* * {}", &c[1], &c[2])
        }
    });
    // A "_" would hide from the normaliser that "S = (c-d)*a" is a formula, whose dash is a minus. Emphasis does not start before a space either.
    let formula = text.contains('=') && text.contains(['-', '–', '\u{2212}']);
    let lone = text.matches('*').count() == 1;
    let code = |rest: &str| rest.starts_with(|c: char| "*#".contains(c) || c.is_ascii_digit()); // "*100#/*101#"
    let shield = |c: &regex::Captures| {
        let rest = &text[c.get(0).unwrap().end()..];
        match &c[1] {
            _ if !read.is_match(rest) => c[0].to_string(),
            _ if address(&text[..c.get(1).unwrap().end()]) => c[0].to_string(),
            // In a path ("D:\\Data\\*.xlsx") the "_" would be read.
            "=" if !code(rest) => c[0].to_string(),
            "/" | "\\" if lone && !code(rest) => c[0].to_string(), // emphasis needs a second star
            "/" if !code(rest) => "/* ".to_string(),
            "\\" => "\\* ".to_string(),
            ")" if formula => ")* ".to_string(),
            before => format!("{before}_*"),
        }
    };
    Cow::Owned(star.replace_all(&text, shield).into_owned())
}

/// Since 0.12 the normaliser reads a dash before an amount as a minus. The app writes a real minus as "âm" and leaves every other dash,
/// because 0.10 passed over it. Dropped here: the dash of a label before a unit or currency ("Thẻ nhớ -64GB", "Cáp sạc -2m"), one glued to
/// a closing mark ("(98?-55 TCN)", "3'-5'", "0,9%-10 chai"), and one before a ratio ("Màn hình -16:9") or a span of anything but degrees
/// ("-5 - 10 kg"). A plain number after a space stays a minus ("xuống -5"), and "1-5 tuần này" stays a day and a month, unless a word before
/// it asks for a length of time ("trong 2-3 tuần này"). A list mark written as U+2212 ("− 50 (thường 18-25)", "Lịch: − 5-7 người") is no
/// minus either, and would make a fraction of every span behind it.
fn keep_dashes(text: &str) -> Cow<'_, str> {
    static P: OnceLock<(Regex, Regex, Regex, Regex)> = OnceLock::new();
    if !text.contains(['-', '\u{2212}']) {
        return Cow::Borrowed(text);
    }
    let (amount, span, week, list) = P.get_or_init(|| {
        (
            Regex::new(
                r"^(?:([$€¥£₩₫])\s?\d|\d(['’])(?:\D|$)|\d[\d.,]*\s*(?:(?:nghìn|ngàn|triệu|tỷ|tỉ)\s+)?([\p{L}µ]+|[$€¥£₩₫%°])|\d)",
            )
            .unwrap(),
            // A ratio or a span. The group: degrees, or no span at all ("-5 - 10m", "-5 - 10/12", "-5 - 10 = -15").
            Regex::new(r"^\d[\d.,]*(?::\d|(?:\s+[-–—]\s+|[–—])\d[\d.,]*(\s*(?:[°º℃℉%=]|độ\b)|[A-Za-z/]|-\d)?)").unwrap(),
            Regex::new(
                r"(?i)(\b(?:từ|khoảng|trong|vòng|tầm|chừng|gần|hơn|suốt|cả|mất|thêm|những)\s+|^[-–—]?|[^\w.,/–-])(\d{1,2})-((0?[1-9]|1[0-2])\s+tuần\s+này\b)",
            )
            .unwrap(),
            Regex::new(r"(^[\s(\[]*|[(\[,:;]\s*)\x{2212}(\s)").unwrap(),
        )
    });
    let text = list.replace_all(text, "$1$2");
    let text = week.replace_all(&text, |c: &regex::Captures| {
        let date = !c[1].starts_with(char::is_alphabetic) && c[2].parse::<u8>().ok() < c[4].parse().ok();
        format!("{}{}{}{}", &c[1], &c[2], if date { "/" } else { "-" }, &c[3])
    });
    let (mut out, mut at) = (String::new(), 0);
    for (i, dash) in text.match_indices(['-', '\u{2212}']) {
        let before = text[..i].chars().next_back();
        // Part of a word, a number, a formula or a loose range ("5 -10 kg", but not "Sale 10/10 -$5" or "7:30 -5 USD"): not read as a sign.
        let word = text[..i].trim_end().rsplit(' ').next().unwrap_or("");
        let spaced = before == Some(' ')
            && word.ends_with(|c: char| "=≠≥≤±".contains(c) || c.is_ascii_digit() && !word.contains(['/', ':']));
        if spaced || before.is_some_and(|c| c.is_alphanumeric() || "_.,/^=≠≥≤±-–—".contains(c)) {
            continue;
        }
        let rest = &text[i + dash.len()..];
        let Some(found) = amount.captures(rest) else { continue };
        let unit = (1..4).find_map(|g| found.get(g)).map_or("", |u| u.as_str());
        let drop = match unit {
            "$" | "€" | "¥" | "£" | "₩" | "₫" => true,
            "'" | "’" => true,        // "-5'"; 0.10 reads the sign of "-45'" and "-5'30"
            _ if dash != "-" => true, // 0.10 read U+2212 nowhere
            _ if span.captures(rest).is_some_and(|s| s.get(1).is_none()) => true,
            "%" | "°" => false, // both read its sign
            _ if before.is_some_and(|c| "?!'’”%$€£¥₩₫".contains(c)) => true,
            // One capital is a code or a magnitude ("-5M"), but for watts.
            u if u.len() == 1 && u != "W" && u.to_lowercase() != u => false,
            u => MEASUREMENT_KEY_VI.contains_key(&*u.to_lowercase()) || CURRENCY_KEY.contains_key(&*u.to_lowercase()),
        };
        if drop {
            out.push_str(&text[at..i]);
            out.push('–'); // an en dash before a number is passed over
            at = i + dash.len();
        }
    }
    out.push_str(&text[at..]);
    Cow::Owned(out)
}

/// `_normalize_sentence_keep_cues(sentence, normalizer)`.
fn normalize_sentence_keep_cues(sentence: &str, norm: &Normalizer) -> String {
    if !sentence.contains('[') && !sentence.contains("<|emotion_") {
        return normalize(sentence, norm, false);
    }
    let (mut parts, mut inside) = (Vec::new(), false);
    for (i, part) in emotion_split(sentence).into_iter().enumerate() {
        if i % 2 == 1 {
            let cue = emotion_tag_token(part);
            inside |= cue.is_none();
            parts.push(cue.unwrap_or_else(|| part.to_string()));
        } else if !pyuni::strip(part).is_empty() {
            // Inside a line no mark starts a list or a quote ("[A] + [B]").
            let text = pyuni::strip(part);
            let sign = text.starts_with('>')
                || ["+ ", "* ", "# "].iter().any(|m| text.starts_with(m))
                || ["+", "*"].contains(&text);
            parts.push(if inside && sign {
                normalize(&format!("_{text}"), norm, false)
            } else {
                normalize(part, norm, false)
            });
            inside = true;
        }
    }
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `_normalized_sentences_by_para(text, keep_cues=keep_cues)`.
pub(super) fn normalized_sentences_by_para(text: &str, keep_cues: bool, norm: &Normalizer) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for para in patterns().newline.split(text).filter(|p| !pyuni::strip(p).is_empty()) {
        let sentences = split_into_sentences(&spoken(para));
        if sentences.is_empty() {
            continue;
        }
        out.push(if keep_cues {
            sentences.iter().map(|s| normalize_sentence_keep_cues(s, norm)).collect()
        } else {
            // normalize_batch: the same normalize per sentence (sea-g2p `normalize_all`).
            sentences.iter().map(|s| normalize(s, norm, false)).collect()
        });
    }
    out
}

fn tail_slack(max_chars: usize) -> usize {
    CHUNK_TAIL_SLACK.min(max_chars / 8)
}

/// `_fits(cur_len, add_len, max_chars)`.
fn fits(cur_len: usize, add_len: usize, max_chars: usize) -> bool {
    let total = if cur_len > 0 { cur_len + 1 + add_len } else { add_len };
    let slack = tail_slack(max_chars);
    total <= max_chars || (add_len <= slack && total <= max_chars + slack)
}

/// `_conn_key(token)`.
fn conn_key(token: &str) -> String {
    token.trim_matches(CONN_STRIP).to_lowercase()
}

fn is_conn_pair(a: &str, b: &str) -> bool {
    CONN_PAIRS.iter().any(|&(x, y)| x == a && y == b)
}

/// `_is_number_word(token)`.
fn is_number_word(token: &str) -> bool {
    let key = conn_key(token);
    NUMBER_WORDS.contains(&key.as_str()) || (!key.is_empty() && key.chars().all(pyuni::is_digit))
}

/// `_span_len(words, start, end)`.
fn span_len(lens: &[usize], start: usize, end: usize) -> usize {
    if end <= start {
        0
    } else {
        lens[start..end].iter().sum::<usize>() + (end - start - 1)
    }
}

/// `_balanced_cut(words, start, target, max_chars, min_left)`.
fn balanced_cut(words: &[&str], lens: &[usize], start: usize, target: f64, max_chars: usize, min_left: usize) -> usize {
    let mut best_nat: Option<(f64, usize)> = None;
    let mut best_plain: Option<(f64, usize)> = None;
    let mut end_cap = start + 1;
    for j in start + 1..words.len() {
        let left = span_len(lens, start, j);
        if left > max_chars {
            break;
        }
        end_cap = j;
        let (key, prev) = (conn_key(words[j]), conn_key(words[j - 1]));
        let nxt = if j + 1 < words.len() { conn_key(words[j + 1]) } else { String::new() };
        let d = (left as f64 - target).abs();
        let inside_pair = is_conn_pair(&prev, &key);
        let natural =
            (CONN_WORDS.contains(&key.as_str()) || is_conn_pair(&key, &nxt)) && !CONN_WORDS.contains(&prev.as_str());
        if natural && !inside_pair && left >= min_left && best_nat.map_or(true, |b| d < b.0) {
            best_nat = Some((d, j));
        }
        let plain_ok = !inside_pair && !(is_number_word(words[j - 1]) && is_number_word(words[j]));
        if plain_ok && best_plain.map_or(true, |b| d < b.0) {
            best_plain = Some((d, j));
        }
    }
    if let Some((_, j)) = best_nat.or(best_plain) {
        return j;
    }
    let mut end = end_cap;
    while end > start + 1 && end < words.len() && is_conn_pair(&conn_key(words[end - 1]), &conn_key(words[end])) {
        end -= 1;
    }
    end
}

/// `_split_long_part(part, max_chars)`.
fn split_long_part(part: &str, max_chars: usize) -> Vec<String> {
    let words: Vec<&str> = patterns().token_keep_en.find_iter(part).map(|m| m.as_str()).collect();
    let lens: Vec<usize> = words.iter().map(|w| pyuni::len(w)).collect();
    let min_left = max_chars / 3;
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let rest = span_len(&lens, start, words.len());
        if rest <= max_chars {
            pieces.push(words[start..].join(" "));
            break;
        }
        let mut full = start + 1;
        while full < words.len() && span_len(&lens, start, full + 1) <= max_chars {
            full += 1;
        }
        if fits(span_len(&lens, start, full), span_len(&lens, full, words.len()), max_chars) {
            pieces.push(words[start..].join(" "));
            break;
        }
        let n_pieces = rest.div_ceil(max_chars);
        let end = balanced_cut(&words, &lens, start, rest as f64 / n_pieces as f64, max_chars, min_left);
        pieces.push(words[start..end].join(" "));
        start = end;
    }
    pieces
}

/// `RE_MINOR_PUNCT.split(sentence)`.
fn minor_punct_split(sentence: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut pos = 0;
    for c in patterns().minor_punct.captures_iter(sentence) {
        let m = c.get(1).unwrap();
        parts.push(&sentence[pos..m.start()]);
        pos = m.end();
    }
    parts.push(&sentence[pos..]);
    parts
}

/// `pack_sentences_into_chunks(sentences, max_chars)`; `seam` is the space put between two sentences.
fn pack_sentences_into_chunks(sentences: &[String], max_chars: usize, seam: char) -> Vec<String> {
    let mut final_chunks: Vec<String> = Vec::new();
    let mut buffer = String::new();
    for sentence in sentences {
        let sentence = pyuni::strip(sentence);
        if sentence.is_empty() {
            continue;
        }
        if pyuni::len(sentence) > max_chars {
            if !buffer.is_empty() {
                final_chunks.push(std::mem::take(&mut buffer));
            }
            for part in minor_punct_split(sentence) {
                let part = pyuni::strip(part);
                if part.is_empty() {
                    continue;
                }
                if fits(pyuni::len(&buffer), pyuni::len(part), max_chars) {
                    buffer = if buffer.is_empty() { part.to_string() } else { format!("{buffer} {part}") };
                } else {
                    if !buffer.is_empty() {
                        final_chunks.push(std::mem::take(&mut buffer));
                    }
                    buffer = part.to_string();
                    if pyuni::len(&buffer) > max_chars {
                        let mut pieces = split_long_part(&buffer, max_chars);
                        buffer = pieces.pop().unwrap_or_default();
                        final_chunks.extend(pieces);
                    }
                }
            }
        } else if !buffer.is_empty() && !fits(pyuni::len(&buffer), pyuni::len(sentence), max_chars) {
            final_chunks.push(std::mem::replace(&mut buffer, sentence.to_string()));
        } else {
            buffer = if buffer.is_empty() { sentence.to_string() } else { format!("{buffer}{seam}{sentence}") };
        }
    }
    if !buffer.is_empty() {
        final_chunks.push(buffer);
    }
    final_chunks.iter().map(|c| pyuni::strip(c)).filter(|c| !c.is_empty()).map(str::to_string).collect()
}

/// `_classify_gap(chunk)`.
fn classify_gap(chunk: &str) -> &'static str {
    match pyuni::rstrip(chunk).chars().last() {
        Some('.' | '!' | '?') => "sentence",
        _ => "minor",
    }
}

/// `_FRAME_MARKUP_RE.sub("", s)` (`core_utils.py:97`): without emotion tokens and `<en>`/`</en>` tags.
pub fn strip_frame_markup(s: &str) -> String {
    patterns().frame_markup.replace_all(s, "").into_owned()
}

/// `s` without emotion tokens.
pub fn strip_emotions(s: &str) -> String {
    patterns().emotion_token.replace_all(s, "").into_owned()
}

/// `_effective_len(chunk)`.
fn effective_len(chunk: &str) -> usize {
    pyuni::len(pyuni::strip(&strip_emotions(chunk)))
}

/// `_merge_short_chunks(chunks, gaps, min_chars)`.
fn merge_short_chunks(
    mut chunks: Vec<String>,
    mut gaps: Vec<&'static str>,
    min_chars: usize,
) -> (Vec<String>, Vec<&'static str>) {
    while chunks.len() > 1 {
        let short: Vec<usize> = (0..chunks.len()).filter(|&i| effective_len(&chunks[i]) < min_chars).collect();
        // min() keeps the first of equal keys
        let Some(&i) = short.iter().min_by_key(|&&k| effective_len(&chunks[k])) else { break };
        // max() over (key, side) keeps the first of equal keys: "R" is listed first
        let mut sides: Vec<((bool, i64), char)> = Vec::new();
        if i < chunks.len() - 1 {
            sides.push(((gaps[i] != "para", -(pyuni::len(&chunks[i + 1]) as i64)), 'R'));
        }
        if i > 0 {
            sides.push(((gaps[i - 1] != "para", -(pyuni::len(&chunks[i - 1]) as i64)), 'L'));
        }
        let side = sides.iter().fold(None::<&((bool, i64), char)>, |best, s| match best {
            Some(b) if b.0 >= s.0 => Some(b),
            _ => Some(s),
        });
        if side.map(|s| s.1) == Some('R') {
            let next = chunks.remove(i + 1);
            chunks[i] = format!("{} {next}", chunks[i]);
            gaps.remove(i);
        } else {
            let this = chunks.remove(i);
            chunks[i - 1] = format!("{} {this}", chunks[i - 1]);
            gaps.remove(i - 1);
        }
    }
    (chunks, gaps)
}

/// The space between two sentences of a chunk that is to be taken apart again. It is white space to the rules for punctuation.
const SEAM: char = '\u{2029}';

/// The sentences of a finished chunk, each on its own when it is long enough, so that every sentence gets the best of its own readings.
/// The chunk is only cut, so the voice gets the same words and marks as in a quick reading.
fn sentences_alone(chunk: &str) -> Vec<String> {
    // The front end applies the rules for punctuation once more, which would change the marks of some sentences that stand alone.
    let holds = |s: &str| effective_len(s) >= 20 && classify_gap(s) == "sentence" && apply_punc_norm(s) == s;
    let mut alone: Vec<String> = Vec::new();
    for s in chunk.split(SEAM) {
        let words = s.split(' ').filter(|w| w.contains(char::is_alphanumeric)).count();
        match alone.last_mut() {
            // A full stop after one or two words becomes a comma where a text begins with them.
            Some(last) if !holds(last) || (words < 3 && s.ends_with('.')) => *last = format!("{last} {s}"),
            _ => alone.push(s.to_string()),
        }
    }
    while alone.len() > 1 && !alone.last().is_some_and(|s| holds(s)) {
        let end = alone.pop().unwrap_or_default();
        alone.last_mut().unwrap().push_str(&format!(" {end}"));
    }
    alone
}

/// `normalize_to_chunks_v3_with_gaps(text, max_chars=256, min_chunk_chars=20)`: the chunks the engine reads and the boundary kind after
/// each (`para`, `sentence`, `minor`). `alone`: a chunk for every sentence that is long enough.
pub fn chunks_with_gaps(text: &str, norm: &Normalizer, alone: bool) -> (Vec<String>, Vec<&'static str>) {
    if text.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let keep_cues = text.contains('[') || text.contains("<|emotion_");
    let (mut chunks, mut gaps): (Vec<String>, Vec<&'static str>) = (Vec::new(), Vec::new());
    for sentences in normalized_sentences_by_para(text, keep_cues, norm) {
        let para_chunks = pack_sentences_into_chunks(&sentences, 256, if alone { SEAM } else { ' ' });
        if para_chunks.is_empty() {
            continue;
        }
        if !chunks.is_empty() {
            gaps.push("para");
        }
        for (j, ch) in para_chunks.into_iter().enumerate() {
            if j > 0 {
                gaps.push("sentence");
            }
            chunks.push(ch);
        }
    }
    let chunks: Vec<String> = chunks.iter().map(|c| apply_punc_norm(c)).collect();
    let gaps = gaps.iter().enumerate().map(|(i, &g)| if g == "para" { g } else { classify_gap(&chunks[i]) }).collect();
    let (chunks, gaps) = merge_short_chunks(chunks, gaps, 20);
    if !alone {
        return (chunks, gaps);
    }
    let (mut cut, mut between) = (Vec::new(), Vec::new());
    for (i, chunk) in chunks.iter().enumerate() {
        let whole = chunk.replace(SEAM, " ");
        let sentences = Some(sentences_alone(chunk))
            // How a lone letter or digit is read hangs on the words around it: such a chunk is read as in a quick reading.
            .filter(|s| {
                s.iter().map(|s| normalize(s, norm, true)).collect::<Vec<_>>().join(" ")
                    == normalize(&whole, norm, true)
            })
            .unwrap_or(vec![whole]);
        between.extend(vec!["sentence"; sentences.len() - 1]);
        between.extend(gaps.get(i));
        cut.extend(sentences);
    }
    (cut, between)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm() -> Normalizer {
        Normalizer::new("vi", None)
    }

    #[test]
    fn what_a_listener_writes_in_letters_or_digits_is_compared_as_it_is_read() {
        let norm = norm();
        let speak = |t: &str| normalize(t, &norm, false);
        let missed = |heard: &str, speak: Option<&dyn Fn(&str) -> String>| {
            crate::tts::check::missed_words("bản pê đê ép này dài mười lăm trang.", heard, &Default::default(), speak)
                .words
        };
        assert!(missed("Bản PDF này dài 15 trang.", Some(&speak)).is_empty());
        assert!(!missed("Bản PDF này dài 15 trang.", None).is_empty(), "as written they differ");
        assert_eq!(missed("Bản PDF này dài 15 bang.", Some(&speak)), ["trang"]);
    }

    #[test]
    fn a_short_form_before_a_name_does_not_end_the_sentence() {
        let norm = norm();
        let alone = |t: &str| chunks_with_gaps(t, &norm, true).0;
        for (text, read) in [
            ("Tôi sống ở TP. HCM từ nhỏ.", "tôi sống ở thành phố hồ chí minh từ nhỏ."),
            ("Chị Lan sống ở Tp. Thủ Đức.", "chị lan sống ở thành phố thủ đức."),
            ("Gặp TS. Nguyễn Văn An ở phòng bên.", "gặp tiến sĩ nguyễn văn an ở phòng bên."),
            ("PGS. TS. Lê Văn Bình dạy lớp này.", "phó giáo sư tiến sĩ lê văn bình dạy lớp này."),
            ("PGS.TS. Lê Văn Bình dạy lớp này.", "phó giáo sư tiến sĩ lê văn bình dạy lớp này."),
            ("Mời ThS. Hoa và BS. Minh vào phòng họp.", "mời thạc sĩ hoa và bác sĩ minh vào phòng họp."),
            ("Nhà tôi ở P. 5, Q. 1 từ lâu rồi.", "nhà tôi ở phường năm, quận một từ lâu rồi."),
            ("Nhà tôi ở Q. Bình Thạnh từ lâu rồi.", "nhà tôi ở quận bình thạnh từ lâu rồi."),
        ] {
            assert_eq!(alone(text), [read], "{text}");
        }
        // Initials and the end of a sentence stay what they are.
        assert_eq!(alone("Hôm đó tôi đã gặp bà P. Sau đó tôi đi về nhà ngay.").len(), 2);
        assert_eq!(alone("Năm ngoái anh ấy nhận bằng TS. Hôm sau anh về quê thăm mẹ.").len(), 2);
        assert_eq!(alone("Tôi sống ở TP. Năm ngoái tôi mới về quê.").len(), 2);
        assert_eq!(alone("Năm ngoái anh ấy đã là TS. rồi.").len(), 1);
        assert_eq!(alone("Cô ấy vừa nhận bằng ThS.\nChúng tôi đến chúc mừng cô ấy.").len(), 2);
    }

    #[test]
    fn sentences_read_alone_keep_the_words_and_marks_of_a_quick_reading() {
        let norm = norm();
        let alone = |t: &str| chunks_with_gaps(t, &norm, true);
        let (two, gaps) = alone("Hôm nay trời rất đẹp. Chúng ta đi chơi nhé!");
        assert_eq!(
            (two, gaps),
            (vec!["hôm nay trời rất đẹp.".into(), "chúng ta đi chơi nhé!".into()], vec!["sentence"])
        );
        assert_eq!(alone("Sao? Anh không biết chuyện đó à?").0, ["sao? anh không biết chuyện đó à?"]);
        for text in [
            "Sao? Anh không biết chuyện đó à?",
            "Trời ơi! Con làm vỡ cái bình của bà rồi.",
            "Anh đi đâu đấy? Em đang tìm anh",
            "Mẹ về rồi! Các con ra mở cửa",
            "Cô ngẩng lên, rồi cười. Em ăn cơm chưa? Tôi lắc đầu, chẳng biết nói gì.",
            "– Thật không?\n– Thật mà! Em nói dối anh làm gì...\n– Thôi… Anh tin em.",
            "Chuyện nghiêm trọng thế? Vậy mà không ai nói gì với tôi cả. Ừ. Thôi, về.",
            "1. Mở hộp ra. 2. Lắp pin vào… Xong!",
            "Chúng ta bắt đầu ngay bây giờ nhé! Thôi. Vâng ạ! Anh đi đâu đấy? Em đây. Con chào bà ạ!",
            "Ca khúc thứ hai là bài này. ... Sau đó tới phần của chị ấy.",
            "Chúng ta bắt đầu ngay bây giờ nhé! Segment S went with the take.",
            &format!("{}. Xong chưa? Xong rồi!", ["một hai ba"; 60].join(", ")),
        ] {
            // What the front end makes of the chunks: it normalises each once more, with its own rules for the marks.
            let said = |c: &[String]| c.iter().map(|c| normalize(c, &norm, true)).collect::<Vec<_>>().join(" ");
            let (quick, careful) = (chunks_with_gaps(text, &norm, false), alone(text));
            assert_eq!(said(&careful.0), said(&quick.0), "{text}");
            assert_eq!(careful.0.len(), careful.1.len() + 1);
        }
    }

    #[test]
    fn token_cap_counts_code_points_between_python_whitespace() {
        assert!(check_text(Some(&"Việt".repeat(150))).is_ok());
        assert_eq!(check_text(Some(&format!("{}x", "Việt".repeat(150)))).unwrap_err().code, "INVALID_TEXT");
        assert!(check_text(Some(&format!("a\u{3000}{}", "b".repeat(600)))).is_ok());
        assert!(check_text(Some(&format!("a\u{1c}{}", "b".repeat(600)))).is_ok());
        for bad in [None, Some(""), Some(" \u{85} ")] {
            assert_eq!(
                check_text(bad).unwrap_err().message,
                "Supply non-empty text, at most 100,000 characters per segment."
            );
        }
    }

    /// A line in capitals that names a brand reads its other words as it did with sea-g2p 0.10, and "Đ/c" is an address only where one
    /// follows.
    #[test]
    fn brands_in_capitals_and_addresses_read_no_worse() {
        let sp = crate::tts::site_packages().join("sea_g2p").join("sea_g2p.bin");
        if !sp.is_file() {
            return; // the normaliser needs the runtime's dictionary (parity.yml runs this)
        }
        let norm = Normalizer::new("vi", sp.to_str());
        for (text, want) in [
            ("HIGHLANDS COFFEE", "highlands coffee"),
            ("FLASH SALE ZALOPAY", "flash sale da lô pay"),
            ("MUA NGAY TRÊN ZALO SHOP", "mua ngay trên da lô shop"),
            ("INBOX ZALO ĐỂ NHẬN VOUCHER", "inbox da lô để nhận voucher"),
            (
                "Mua ngay. FLASH SALE ZALO PAY + MOMO! Nhanh tay lên.",
                "mua ngay. flash sale da lô pay cộng mô mô! nhanh tay lên",
            ),
            ("\"FLASH SALE ZALOPAY! Mua ngay hôm nay.\"", "flash sale da lô pay! mua ngay hôm nay"),
            ("(HIGHLANDS COFFEE. Chi nhánh Quận 1.)", "highlands coffee. chi nhánh quận một"),
            (
                "\"SALE 50% ZALOPAY! MUA HIGHLANDS COFFEE NGAY!\"",
                "sale năm mươi phần trăm da lô pay! mua highlands coffee ngay!",
            ),
            ("__SALE ZALOPAY__", "sale zalopay"),
            ("VNPAY QR", "vê en pay qr"),
            ("ATM TPBANK", "atm tê pê bank"),
            ("Phê duyệt file PDF, cà phê phin, cái phễu", "phê duyệt file pê đê ép, cà phê phin, cái phễu"),
            ("CÀ PHÊ VÀ PV PHÊRÔ", "cà phê và pv phêrô"),
            ("\"FLASH SALE ZALOPAY… Mua ngay hôm nay.\"", "flash sale da lô pay. mua ngay hôm nay"),
            ("_SALE_ mua ngay", "sale mua ngay"),
            ("__CTKM THÁNG 5__ mua ngay", "ctkm tháng năm mua ngay"),
            ("P/S: nhớ nhé", "pê ét, nhớ nhé"),
            ("Cái phểu, họ Phểu, rau phên", "cái phểu, họ phểu, rau phên"),
            ("cà_phê", "cà phê"),
            ("Máy in HP và kem P/S", "máy in hát pê và kem pê ét"),
            // an emphasis neither spells a word out nor makes the numbers English
            ("_SALE_ 50% mua ngay", "sale năm mươi phần trăm mua ngay"),
            ("_ÁO SƠMI_ giảm 50%", "áo sơmi giảm năm mươi phần trăm"),
            ("_Combo 2_ - 99 nghìn", "combo hai, chín mươi chín nghìn"),
            ("IPHONE 15 _TPHCM_", "iphone mười lăm tphcm"),
            ("_Flash sale_ 50% mua ngay", "flash sale năm mươi phần trăm mua ngay"),
            ("_BEST-SELLER_ 50% mua ngay", "best seller năm mươi phần trăm mua ngay"),
            ("_Zalo_ 50% mua ngay", "zalo năm mươi phần trăm mua ngay"),
            ("Khuyến mãi _ZALOPAY_ mua ngay", "khuyến mãi zalopay mua ngay"),
            ("IPHONE 15 _256 GB_ GIÁ TỐT", "iphone mười lăm hai trăm năm mươi sáu gb giá tốt"),
            ("_Nguồn: bao.vn/the-thao_", "nguồn, bao chấm vê nờ gạch chéo the gạch nối thao gạch dưới"),
            ("_đ/c: 12 Lê Lợi_", "địa chỉ, mười hai lê lợi"),
            ("_The Viettel Way_ rất hay", "<en>the</en> việt theo way rất hay"),
            ("instagram.com/_shop_", "instagram chấm com gạch chéo ʼ gạch dưới shop gạch dưới"),
            (
                "Theo dõi tiktok.com/@_linh_.official nhé",
                "theo dõi tiktok chấm com gạch chéo a còng ʼ gạch dưới linh gạch dưới chấm official nhé",
            ),
            (
                "Theo dõi instagram.com/mai._linh_ nhé",
                "theo dõi instagram chấm com gạch chéo mai chấm ʼ gạch dưới linh gạch dưới nhé",
            ),
            ("Shop ở _đ/c12 Nguyễn Huệ_ nhé", "shop ở địa chỉ mười hai nguyễn huệ nhé"),
            ("_SALE_.mua ngay hôm nay", "sale. mua ngay hôm nay"),
            ("__init__.py là tệp đầu tiên", "init chấm pê y là tệp đầu tiên"),
            ("THE VIETTEL APP IS FAST", "<en>the</en> việt theo app is fast"),
            ("Dịch câu: I use the Zalo app", "dịch câu, i use <en>the</en> da lô app"),
            ("Làm the TPBank miễn phí", "làm the tê pê bank miễn phí"),
            ("Nghe <en>over the highlands</en> nhé", "nghe <en>over the highlands</en> nhé"),
            ("Open the Zalo Pay app on my phone", "open the <en>zalo</en> <en>pay</en> app on my phone"),
            ("CSKH ZALO", "cskh da lô"),
            ("ZALOPAY TP.HCM", "da lô pay thành phố hồ chí minh"),
            ("SALE 50% ZALOPAY", "sale năm mươi phần trăm da lô pay"),
            ("ZALO.ME/SHOP", "<en>z a l o</en> chấm <en>m e</en> gạch <en>s h o p</en>"),
            ("FLASH SALE SHOPEE", "flash sale shopee"),
            ("Flash sale ZaloPay", "flash sale <en>zalo</en> <en>pay</en>"),
            ("Đ/c Nguyễn Văn A - Bí thư", "đồng chí nguyễn văn a, bí thư"),
            ("Đ/c Bí thư", "đồng chí bí thư"),
            ("Đ/c Huyện ủy viên", "đồng chí huyện ủy viên"),
            ("Đ/c Tỉnh phát biểu", "đồng chí tỉnh phát biểu"),
            ("Tổ 5 Đ/c Nam", "tổ năm đồng chí nam"),
            ("gặp đ/c Nam", "gặp đồng chí nam"),
            ("Đ/c: 5 Lê Lợi", "địa chỉ, năm lê lợi"),
            ("Đ/c số 5 Lê Lợi", "địa chỉ số năm lê lợi"),
            ("Đ/C TỈNH LONG AN", "địa chỉ tỉnh long an"),
            ("đ/c5 Lê Lợi", "địa chỉ năm lê lợi"),
            ("Áo 25.000đ/c", "áo hai mươi lăm nghìn đồng một chiếc"),
        ] {
            let read = normalized_sentences_by_para(text, true, &norm).concat().join(" ");
            assert_eq!(read.trim_end_matches('.'), want, "{text}");
        }
    }

    /// The dashes the app leaves in a text on purpose (`keeps` in `src/domain.test.ts`), the ones it writes as a minus, and stars that are
    /// not emphasis.
    #[test]
    fn signs_the_app_relies_on_keep_their_reading() {
        let sp = crate::tts::site_packages().join("sea_g2p").join("sea_g2p.bin");
        if !sp.is_file() {
            return; // the normaliser needs the runtime's dictionary (parity.yml runs this)
        }
        let norm = Normalizer::new("vi", sp.to_str());
        let read = |t: &str| normalized_sentences_by_para(t, true, &norm).concat().join(" ");
        for (text, want) in [
            ("Nước mắm -500ml", "nước mắm năm trăm mi li lít"),
            ("Thẻ nhớ -64GB giá rẻ.", "thẻ nhớ sáu mươi bốn gigabyte giá rẻ."),
            ("Phụ kiện gồm: -5m cáp mạng, -2m dây loa", "phụ kiện gồm, năm mét cáp mạng, hai mét dây loa"),
            ("Áo sơ mi -15 USD", "áo sơ mi mười lăm <en>u s d</en>"),
            ("Màn hình -16:9", "màn hình mười sáu trên chín"),
            ("Lịch: \u{2212} 5-7 người", "lịch, năm đến bảy người"),
            ("Nghỉ -5' rồi chạy", "nghỉ năm phút rồi chạy"),
            ("Nghỉ -45' rồi chạy", "nghỉ bốn mươi lăm phút rồi chạy"),
            ("Kinh độ -45' tây", "kinh độ âm bốn mươi lăm phút tây"),
            ("Sale 10/10 -$5", "sale mười trên mười năm <en>u s d</en>"),
            ("Mở bán -5—10 kg", "mở bán, năm đến mười ki lô gam"),
            ("Lucretius (98?-55 TCN)", "lucretius, chín mươi tám? năm mươi lăm trước công nguyên"),
            ("Nước muối 0,9%-10 chai", "nước muối không phẩy chín phần trăm mười chai"),
            ("lịch 1-5 tuần này", "lịch ngày một tháng năm tuần này"),
            ("xuống -5", "xuống âm năm"),
            ("tăng -5% so với", "tăng âm năm phần trăm so với"),
            ("Bấm *100*mã thẻ# rồi gọi", "bấm sao một trăm sao mã thẻ thăng rồi gọi"),
            ("*101*1#", "sao một trăm lẻ một sao một thăng"),
            ("**21*1#", "sao sao hai mươi mốt sao một thăng"),
            ("*#06# hoặc *102*2#", "sao thăng không sáu thăng hoặc sao một trăm lẻ hai sao hai thăng"),
            (
                "Gọi **21*số máy# hoặc *100#/*101#",
                "gọi sao sao hai mươi mốt sao số máy thăng hoặc sao một trăm thăng trên sao một trăm lẻ một thăng",
            ),
            ("(a+b)*(c+d)*e", "a cộng bê, sao, xê cộng đê, sao e"),
            ("lãi = [n]*giá*3", "lãi bằng [n] sao giá sao ba"),
            ("S = (c-d)*b m2", "ét bằng, xê trừ đê, sao bê mờ hai"),
            ("*#*#4636#*#*", "sao thăng sao bốn sáu ba sáu thăng sao thăng sao"),
            ("**Bảo**đi", "bảo đi"),
            ("+ 10% thuế", "cộng mười phần trăm thuế"),
            ("+ 5 điểm cho đội nhà", "cộng năm điểm cho đội nhà"),
            ("+ USD 50 phí ship", "cộng <en>u s d</en> năm mươi phí ship"),
            ("+ ½ cốc sữa", "cộng một phần hai cốc sữa"),
            ("+ 3 phòng ngủ", "cộng ba phòng ngủ"),
            ("+ ~5 kg", "cộng khoảng năm ki lô gam"),
            ("+ âm 5 điểm", "cộng âm năm điểm"),
            ("+ Phòng ngủ 5", "phòng ngủ năm"),
            ("- 50% khách", "âm năm mươi phần trăm khách"),
            ("- 5 khách", "năm khách"),
            (">a", "lớn hơn a"),
            ("* 5 cái", "sao năm cái"),
            ("Xem thêm. # 5", "xem thêm. thăng năm"),
            ("Tệp *.mp3 và *.wav", "tệp sao. mp ba và sao. wav"),
            (">18+", "lớn hơn mười tám cộng"),
            (">Trích dẫn", "trích dẫn"),
            (">= 5 sao", "lớn hơn bằng năm sao"),
            ("≤ 5", "nhỏ hơn hoặc bằng năm"),
            ("\u{2212} 5-10 người", "năm đến mười người"),
            ("\u{2212} 50 (thường 18-25)", "năm mươi, thường mười tám đến hai mươi lăm"),
            ("\u{2212} 50% khách", "âm năm mươi phần trăm khách"),
            ("-5 - 10 kg", "năm đến mười ki lô gam"),
            ("Nhiệt độ -5 - 10 độ C", "nhiệt độ âm năm đến mười độ xê"),
            ("x -5 - 10m", "ích âm năm trừ mười mét"),
            ("Gọi *100 hoặc *101#", "gọi sao một trăm hoặc sao một trăm lẻ một thăng"),
            ("1-5 tuần này", "ngày một tháng năm tuần này"),
            ("Hẹn 1-5 tuần này nhé", "hẹn ngày một tháng năm tuần này nhé"),
            ("trong 2-3 tuần này", "trong hai đến ba tuần này"),
            ("từ 1-5 tuần", "từ một đến năm tuần"),
            (
                "9704 **** **** 1234",
                "chín nghìn bảy trăm lẻ bốn sao sao sao sao sao sao sao sao một nghìn hai trăm ba mươi bốn",
            ),
            ("***123", "sao sao sao một trăm hai mươi ba"),
            ("=SUM(A1*B1)*(C1*D1)", "bằng sum, a một sao bê một, sao, xê một sao đê một"),
            ("=SUM(A1:A5)*2", "bằng sum, a một, a năm, sao hai"),
            ("S = (5-3)*2", "ét bằng, năm trừ ba, sao hai"),
            ("Tính (5-3)*2", "tính, năm đến ba, sao hai"),
            ("Khách (5-10)*85.000đ", "khách, năm đến mười, sao tám mươi lăm nghìn đồng"),
            (r"Mở D:\Data\*.xlsx", "mở đê hai chấm gạch chéo data sao. xlsx"),
            (r"Mở D:\Hình\*.jpg và *.png", "mở đê, hình sao. jpg và sao. png"),
            ("Xoá /tmp/** ngay", "xoá gạch chéo tê mờ pê trên sao sao ngay"),
            ("Xem src/**/*.ts nhé", "xem src trên sao sao trên sao. ts nhé"),
            ("Xem /tmp/*.log, *.txt", "xem slash tmp trên sao. log, sao. txt"),
            ("Xem (/var/log/*.log) ở trang 5-7", "xem, gạch chéo var gạch chéo log trên sao. log, ở trang năm đến bảy"),
            ("Tổng [A] + [B]", "tổng [A] cộng [B]"),
            ("+ <en>5 points</en>", "cộng <en>5 points</en>"),
            ("Gõ <en>*args</en> và <en>-64GB</en>", "gõ <en>*args</en> và <en>-64GB</en>"),
            ("[cười] + Phòng ngủ", "<|emotion_1|> phòng ngủ"),
            ("[cười] -5 cm vải", "<|emotion_1|> năm xen ti mét vải"),
        ] {
            assert_eq!(read(text).trim_end_matches(['.', ',']), want.trim_end_matches('.'), "{text}");
        }
        for same in [
            "Hà Nội - Huế",
            "F-16",
            "mã A5-10",
            "5 -10 kg",
            "x = -5",
            "x ≥ -5 cm",
            "khoảng 3-4 tuần này",
            "11-5 tuần này",
            "từ 1-5 tuần này",
            "1-5 tuần",
            "+ Phòng ngủ",
            "khách sạn 5*",
        ] {
            assert_eq!(keep_signs(same), same);
        }
    }

    #[test]
    fn pause_marks_as_python_reads_them() {
        let (parts, trailing) = split_pauses("Xin chào. [nghỉ 0,5s] Tạm biệt [NGHỈ 250ms][nghỉ 1 giây]").unwrap();
        assert_eq!(parts, [("Xin chào.".to_string(), 0.0), ("Tạm biệt".to_string(), 0.5)]);
        assert!((trailing - 1.25).abs() < 1e-12);
        assert_eq!(pause_seconds("[nghı 2]"), Some(2.0)); // dotless i folds to i in Python's re
        assert_eq!(pause_seconds("[pauſe \u{663}]"), Some(3.0));
        assert_eq!(pause_seconds("[nghỉ 300mſ]"), Some(300.0)); // 'mſ'.lower() is not 'ms'
        assert_eq!(pause_seconds("[nghỉ 2 secs]"), None);
        // a combining mark is not \w, so this is a mark; it does not parse, so it is dropped
        assert_eq!(split_pauses("A [pause\u{301}] B").unwrap().0, [("A B".to_string(), 0.0)]);
        assert_eq!(split_pauses("Hôm nay [nghỉ abc], trời").unwrap().0, [("Hôm nay, trời".to_string(), 0.0)]);
        assert_eq!(split_pauses("[nghỉ 1s]").unwrap_err().message, "Đoạn chỉ có khoảng nghỉ, chưa có lời để đọc.");
        assert_eq!(split_pauses("A [nghỉ 0] B").unwrap_err().message, "Khoảng nghỉ phải từ 0,05 đến 10 giây.");
    }

    /// The normaliser panics in a sentence of some 80,000 characters, and from 20,000 on without a space.
    #[test]
    fn a_very_long_sentence_is_read_in_pieces() {
        let text = format!("một hai, {}", "ba bốn ".repeat(5));
        for longest in 8..text.len() + 1 {
            assert_eq!(pieces(&text, longest).concat(), text);
            assert!(pieces(&text, longest).iter().all(|p| !p.is_empty() && p.len() <= longest));
        }
        assert_eq!(pieces("một hai, ba bốn năm", 14), ["một hai,", " ba bốn năm"]);
        assert_eq!(pieces("một hai. ba, bốn năm", 19), ["một hai.", " ba, bốn năm"]);
        assert_eq!(pieces("aaaa <en>bb cc</en> d", 14), ["aaaa ", "<en>bb", " cc</en> d"]);
        let sp = crate::tts::site_packages().join("sea_g2p").join("sea_g2p.bin");
        if !sp.is_file() {
            return; // the normaliser needs the runtime's dictionary (parity.yml runs this)
        }
        let norm = Normalizer::new("vi", sp.to_str());
        // v2.7.0 panicked in each.
        let words = normalize(&"12 ".repeat(5_000), &norm, false);
        assert_eq!(words.matches("mười hai").count(), 5_000);
        for unit in ["a-b", "1.", "1,", "/", "ab."] {
            normalize(&unit.repeat(4_500 / unit.len()), &norm, false);
        }
    }

    /// Long runs that a backtracking engine retries at every position (CI row P1 found `a` + spaces + `bê`); answers from Python.
    #[test]
    fn long_runs_match_like_python() {
        let spaces = " ".repeat(5000);
        let ws = format!("a{spaces}bê");
        assert_eq!(split_pauses(&ws).unwrap(), (vec![(ws.clone(), 0.0)], 0.0));
        let marked = format!("a{spaces}[nghỉ 1s]{spaces}b");
        assert_eq!(split_pauses(&marked).unwrap(), (vec![("a".to_string(), 0.0), ("b".to_string(), 1.0)], 0.0));
        let open = format!("x [pause{}", " y".repeat(3000));
        assert_eq!(split_pauses(&open).unwrap().0, [(open.clone(), 0.0)]);
        assert_eq!(split_pauses(&format!("a {}b", "[nghi 3x] ".repeat(200))).unwrap().0, [("a b".to_string(), 0.0)]);
        let long = format!("a,{}b;-  c —\td", " ".repeat(4000));
        assert_eq!(minor_punct_split(&long).iter().map(|p| pyuni::len(p)).collect::<Vec<_>>(), [2, 3, 3, 1]);
        assert_eq!(minor_punct_split("a, b;c -  d — e,f"), ["a,", "b;c -", "d —", "e,f"]);
    }

    #[test]
    fn chunker_helpers() {
        assert_eq!(
            split_into_sentences("Có phải \"Rồi sao? Thôi.\", đúng không? Vâng. 3.5 triệu"),
            ["Có phải \"Rồi sao? Thôi.\", đúng không?", "Vâng.", "3.5 triệu"]
        );
        assert_eq!(minor_punct_split("a, b;c -  d"), ["a,", "b;c -", "d"]);
        assert_eq!(classify_gap("xin chào. "), "sentence");
        assert_eq!(effective_len(" <|emotion_1|> ab "), 2);
        assert_eq!(emotion_tag_token("[ Cười ]").as_deref(), Some("<|emotion_1|>"));
        assert!(is_number_word("“hai”") && is_number_word("²") && !is_number_word(""));
    }
}
