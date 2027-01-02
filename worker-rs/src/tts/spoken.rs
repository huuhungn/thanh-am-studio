//! What the normaliser turns into the wrong words in ordinary Vietnamese text, written so that it reads it right: Roman numerals, spans taken
//! for dates, fractions, the quote after a number, a large amount at the end of a sentence, abbreviations of an address. It runs on a whole
//! paragraph, before the sentences are parted ("II. NỘI DUNG", "Q. 3"), and its output comes out of a second run unchanged.
//!
//! The rules are general, and their word lists are closed classes (units, classifiers, words before a date). What two readers would read
//! differently stays as it is.

use regex::{Captures, Regex};
use sea_g2p_rs::lang::en::top_words::EN_TOP_WORDS;
use sea_g2p_rs::lang::vi::resources::ABBRS;
use std::borrow::Cow;
use std::sync::OnceLock;

/// A pattern compiled once.
macro_rules! rule {
    ($pattern:expr) => {{
        static RULE: OnceLock<Regex> = OnceLock::new();
        RULE.get_or_init(|| Regex::new($pattern).unwrap())
    }};
}

/// Replaces the matches `read` has an answer for; it also sees the text before and after the match.
fn swap(text: &mut String, rule: &Regex, read: impl Fn(&Captures, &str, &str) -> Option<String>) {
    let out = rule.replace_all(text, |c: &Captures| {
        let all = c.get(0).unwrap();
        read(c, &text[..all.start()], &text[all.end()..]).unwrap_or_else(|| c[0].to_string())
    });
    if let Cow::Owned(out) = out {
        *text = out;
    }
}

/// The match is no part of a longer word, number, code or address.
fn alone(before: &str, after: &str) -> bool {
    let inner = |c: char| c.is_alphanumeric() || "_/\\@#&=".contains(c);
    let mut next = after.chars();
    !before.ends_with(|c: char| inner(c) || ".,:'’".contains(c))
        && match next.next() {
            Some('.' | ',' | ':' | '-' | '–') => !next.next().is_some_and(|c| c.is_ascii_digit()),
            Some(c) => !inner(c),
            None => true,
        }
}

/// The word that ends `before`, in small letters and without marks.
fn last_word(before: &str) -> String {
    let word = before.split_whitespace().next_back().unwrap_or("");
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// The last characters of `before`, so that a long paragraph is not searched again for every match.
fn tail(before: &str) -> &str {
    let from = before.char_indices().rev().nth(59).map_or(0, |(i, _)| i);
    &before[from..]
}

fn shouted(text: &str) -> bool {
    !text.contains(char::is_lowercase)
}

/// 1 to 39, written the usual way.
fn roman(s: &str) -> Option<usize> {
    const ONES: [&str; 10] = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"];
    (1..40).find(|n| s == "X".repeat(n / 10) + ONES[n % 10])
}

/// What may follow a number that counts: a date is not followed by these. The first group also follows "ngày" ("ngày 2-3 lần").
const DOSES: &str = "lần|viên|ly|cốc|bữa|buổi|quả|trái|lít|thìa|muỗng|gói|tiếng|giờ|phút|giây|điếu|chai|lon|chén|bát|tách|miếng|ống|giọt|liều";
const COUNTED: &str = "cái|con|chiếc|người|học sinh|sinh viên|khách|bạn|trang|câu|bài|cuốn|quyển|bộ|tấm|lượt|đợt|cây|củ|tô|ổ|suất|phần|tầng|phòng|lớp|nhóm|chuyến|cuộc|căn|hộp|hạt|đồng|nghìn|ngàn|triệu|tỷ|tỉ|trăm|chục|điểm|độ|tuổi|bước|vòng|hiệp|mét|ki lô|cân|ký|kg|g|gam|ml|cm|mm|m|km|món|loại|kiểu|màu|vé|lá|que|tép|nhánh|lát|đĩa|tờ|dòng|từ|tiết|thành viên|nhân viên|cặp|đôi";

pub(super) fn spoken(text: &str) -> Cow<'_, str> {
    if !text.contains(|c: char| c.is_ascii_digit() || "IVXQHTSĐFNBOM²³".contains(c)) {
        return Cow::Borrowed(text);
    }
    // What stands between <en> tags goes to the English engine as written.
    let (mut out, mut at) = (String::with_capacity(text.len() + 16), 0);
    for tag in rule!(r"(?is)<en>.*?</en>").find_iter(text) {
        out.push_str(&part(&text[at..tag.start()]));
        out.push_str(tag.as_str());
        at = tag.end();
    }
    out.push_str(&part(&text[at..]));
    Cow::Owned(out)
}

fn part(text: &str) -> String {
    let mut text = text.to_string();
    quotes(&mut text);
    numerals(&mut text);
    names(&mut text);
    capitals(&mut text);
    if text.contains(|c: char| c.is_ascii_digit() || "²³".contains(c)) {
        amounts(&mut text);
        spans(&mut text);
        slashes(&mut text);
    }
    text
}

/// A quote after a number ("Tôi có 5".) is read as inches or feet. A closing one is dropped; the others are minutes (15', 46° 49'), seconds
/// behind minutes (53' 40") and inches (27").
fn quotes(text: &mut String) {
    if !text.contains(['"', '\'', '’']) {
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut double, mut single, mut minutes) = (String::with_capacity(text.len()), false, false, None);
    for (i, &c) in chars.iter().enumerate() {
        let digit = i > 0 && chars[i - 1].is_ascii_digit();
        let word = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric());
        let next = chars.get(i + 1);
        match c {
            '"' if digit && double => {
                double = false;
                out.push_str(if word(next) { " " } else { "" });
            }
            '"' if digit && minutes.is_none() && !inches(&chars[..i]) => {
                out.push_str(if word(next) { " " } else { "" })
            }
            '"' if digit => {
                let seconds =
                    minutes.is_some_and(|m| chars[m..i].iter().all(|c| c.is_ascii_digit() || " .,".contains(*c)));
                out.push_str(if seconds { " giây" } else { " inch" });
                out.push_str(if word(next) { " " } else { "" });
            }
            '"' | '“' | '”' => {
                let before = i.checked_sub(1).map(|i| chars[i]);
                double = c != '”'
                    && before.map_or(true, |c| c.is_whitespace() || "([{<:=-–—/".contains(c))
                    && next.is_some_and(|c| !c.is_whitespace());
                out.push(c);
            }
            '\'' | '’' if digit && single && !word(next) => single = false,
            '\'' | '’' if digit => {
                let start = out.trim_end_matches(|c: char| c.is_ascii_digit() || ".,-–".contains(c));
                let named = last_word(start) == "phút";
                let hour = start.ends_with(['h', 'H', 'g', ':']); // "1h20'" is read right
                let seconds =
                    chars[i + 1..].iter().find(|c| !(c.is_ascii_digit() || " .,".contains(**c))) == Some(&'"');
                match next {
                    _ if hour => out.push(c),
                    Some(n) if n.is_alphanumeric() && !seconds => out.push(c), // "5'11", "80's"
                    Some('-' | '–') => {}                                      // "15'-20'"
                    _ if named => {}                                           // "phút 45'"
                    _ => {
                        let dash = start.len(); // "Nghỉ -5'": nothing is minus five minutes
                        if (start.is_empty() || start.ends_with(char::is_whitespace)) && out[dash..].starts_with('-') {
                            out.remove(dash);
                        }
                        out.push_str(if word(next) { " phút " } else { " phút" });
                        minutes = Some(i + 1);
                    }
                }
            }
            '\'' | '‘' if i == 0 || !chars[i - 1].is_alphanumeric() => {
                single = word(next);
                out.push(c);
            }
            '\'' | '’' => {
                single = single && word(next); // "Rock'n'Roll"
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    *text = out;
}

/// A screen or a pipe, not the end of a quotation whose start is another sign ("... năm 1975\"").
fn inches(before: &[char]) -> bool {
    let number: String = before.iter().rev().take_while(|c| c.is_ascii_digit() || ".,".contains(**c)).collect();
    let word: String = before[..before.len() - number.len()].iter().collect();
    number.len() < 5
        && !matches!(
            last_word(tail(&word)).as_str(),
            "năm" | "số" | "đoạn" | "phần" | "tập" | "chương" | "ngày" | "tháng"
        )
}

/// The normaliser reads a Roman numeral only behind a word it knows ("thế kỷ XIX", "Louis XVI"); elsewhere it spells it ("cấp III",
/// "Karl III", "Phaolô II") or takes it for a word ("II. NỘI DUNG").
fn numerals(text: &mut String) {
    if !text.contains(['I', 'V', 'X']) {
        return;
    }
    // A lone letter heads a section only before a title: "V. Kết luận", not "V. Lenin".
    swap(text, rule!(r"^(\s*)([IV])([.)]|\s*[-–:])(\s+)(\p{L}+)"), |c, _, _| {
        let title = c[5].contains(|c: char| !c.is_ascii()) || c[5].chars().count() > 1 && shouted(&c[5]);
        title.then(|| format!("{}{}{}{}{}", &c[1], roman(&c[2]).unwrap(), &c[3], &c[4], &c[5]))
    });
    swap(
        text,
        rule!(
            r"\b((?i:loại|cấp|hạng|nhóm|bậc|giai đoạn|khu|khu vực|quân khu|vùng|phụ lục|thế giới|thế chiến|tháng)\s+)([IV])"
        ),
        |c, _, after| {
            (alone("", after) && !after.starts_with('-')).then(|| format!("{}{}", &c[1], roman(&c[2]).unwrap()))
        },
    );
    // "Elizabeth I", "khu Đồng Văn I"; another single letter may be a name's own ("System V", "Model X").
    swap(text, rule!(r"(\p{Lu}\p{Ll}{2,}\s)I\b"), |c, before, after| {
        let vietnamese = |s: &str| s.contains(|c: char| c.is_alphabetic() && !c.is_ascii());
        let ends = after.is_empty() || rule!(r"^(?:\s+[\p{Ll}(]|[,;.)](?:\s|$))").is_match(after);
        (ends && alone(before, "") && (vietnamese(tail(before)) || vietnamese(after))).then(|| format!("{}1", &c[1]))
    });
    // A single letter counts in a list of numerals that grow: "khóa VIII, IX và X".
    swap(text, rule!(r"[IVX]+(?:(?:,|\s+và|\s+hoặc|\s+hay)\s+[IVX]+)+"), |c, before, after| {
        let list: Vec<usize> = rule!(r"[IVX]+").find_iter(&c[0]).map(|m| roman(m.as_str()).unwrap_or(0)).collect();
        let grows = list[0] > 0 && list.windows(2).all(|pair| pair[0] < pair[1]);
        (grows
            && list.iter().any(|n| !matches!(n, 1 | 5 | 10 | 20))
            && alone(before, after)
            && !after.starts_with(['-', '–']))
        .then(|| rule!(r"[IVX]+").replace_all(&c[0], |m: &Captures| roman(&m[0]).unwrap().to_string()).into_owned())
    });
    let letters = |word: Option<&str>| {
        let word = word.unwrap_or("").trim_matches(|c: char| !c.is_alphabetic());
        word.chars().count() > 1 && shouted(word) && roman(word).is_none()
    };
    let read = |s: &str, before: &str, after: &str| {
        let n = roman(s).filter(|_| s.len() > 1 && !matches!(s, "XX" | "XXX"))?;
        let word = matches!(s, "VI" | "XI") // "VI PHẠM", "XI MĂNG"
            && (letters(before.split_whitespace().next_back()) || letters(after.split_whitespace().next()));
        let vein = s == "IV" && matches!(last_word(before).as_str(), "tiêm" | "truyền");
        (!word && !vein).then_some(n)
    };
    swap(text, rule!(r"([IVX]+)(?:(\s*[-–—]\s*)([IVX]+))?"), |c, before, after| {
        if !alone(before, after) {
            return None;
        }
        let (first, second) = (&c[1], c.get(3).map(|m| m.as_str()));
        let Some(second) = second else { return read(first, before, after).map(|n| n.to_string()) };
        let to = if capitals_around(before, after) { "ĐẾN" } else { "đến" };
        match (roman(first), roman(second)) {
            (Some(a), Some(b)) if a < b && first.len() + second.len() > 2 => Some(format!("{a} {to} {b}")),
            _ => {
                let one = |s: &str| read(s, "", "").map_or(s.to_string(), |n| n.to_string());
                Some(format!("{}{}{}", one(first), &c[2], one(second)))
            }
        }
    });
}

/// The match stands in a line in capitals: no small letter near it, and a word of two capitals.
fn capitals_around(before: &str, after: &str) -> bool {
    let (before, after) = (tail(before), &after[..after.char_indices().nth(60).map_or(after.len(), |(i, _)| i)]);
    let word = rule!(r"\p{Lu}{2}");
    shouted(before) && shouted(after) && (word.is_match(before) || word.is_match(after))
}

/// Abbreviations of addresses, years and documents that the normaliser spells or ends a sentence after.
fn names(text: &mut String) {
    let cased = |before: &str, after: &str, word: &str| {
        if capitals_around(before, after) {
            word.to_uppercase()
        } else {
            word.to_string()
        }
    };
    if text.contains('.') || text.contains("Tp") {
        swap(text, rule!(r"\bTp(\.?\s*\p{Lu})"), |c, before, _| alone(before, "").then(|| format!("TP{}", &c[1])));
        const NAME: &str = r"((?:\p{Lu}\p{L}*[ \t]?){1,4}";
        static P: OnceLock<[(Regex, &str); 7]> = OnceLock::new();
        let rules = P.get_or_init(|| {
            [
                (r"\bQ\.\s+()(\d{1,2}\b|\p{Lu}\p{L})".into(), "quận"),
                (r"\bP\.\s+()(\d{1,2}\b)".into(), "phường"),
                (format!(r"\bP\.\s+(){NAME},\s*(?:quận|Q\.|T[PX]\b|thành phố|thị xã))"), "phường"),
                (format!(r"\bX\.\s+(){NAME},\s*(?:huyện|H\.|TX\b|thị xã))"), "xã"),
                (format!(r"\bH\.\s+(){NAME},\s*(?:tỉnh|T\.|TP\b|thành phố|\p{{Lu}}\p{{Ll}}))"), "huyện"),
                (r"(?i:\b(huyện [\p{L} ]{2,30},\s*))T\.\s+(\p{Lu}\p{Ll})".into(), "tỉnh"),
                (r"\bT[Xx]\.\s*()(\p{Lu}\p{L})".into(), "thị xã"),
            ]
            .map(|(pattern, word)| (Regex::new(&pattern).unwrap(), word))
        });
        for (rule, word) in rules {
            swap(text, rule, |c, before, after| {
                alone(before, "")
                    .then(|| format!("{}{} {}", &c[1], cased(before, &format!("{}{after}", &c[2]), word), &c[2]))
            });
        }
        swap(text, rule!(r"\b[Tt]r\.\s?(\d)"), |c, before, _| alone(before, "").then(|| format!("trang {}", &c[1])));
        swap(text, rule!(r"(\d\s?)tr\.(\s|$)"), |c, _, _| Some(format!("{}triệu.{}", &c[1], &c[2])));
    }
    if text.contains("CN") {
        swap(text, rule!(r"\b([TS])CN\b"), |c, before, after| {
            let era = if &c[1] == "T" { "trước Công nguyên" } else { "sau Công nguyên" };
            let number = before.trim_end().ends_with(|c: char| c.is_ascii_digit() || "IVX".contains(c));
            (alone(before, after) && (&c[1] == "T" || number)).then(|| era.to_string())
        });
        swap(text, rule!(r"([\dIVX]\s+(?:trước|sau)\s+)CN\b"), |c, _, after| {
            alone("", after).then(|| format!("{}Công nguyên", &c[1]))
        });
    }
    if text.contains(['Q', 'T', 'C', 't', 'c']) {
        swap(text, rule!(r"\b(QL|TL)\s?(\d)"), |c, before, after| {
            let road = if &c[1] == "QL" { "quốc lộ" } else { "tỉnh lộ" };
            alone(before, "").then(|| format!("{} {}", cased(before, after, road), &c[2]))
        });
        swap(text, rule!(r"\b(?:S[ĐD]T|sđt|Sđt)\b"), |_, before, after| {
            alone(before, after.trim_start_matches(':')).then(|| "số điện thoại".to_string())
        });
        swap(text, rule!(r"\bĐT(\s*:|\s+\(?0\d)"), |c, before, _| {
            alone(before, "").then(|| format!("điện thoại{}", &c[1]))
        });
        swap(text, rule!(r"\bĐC(\s*:)"), |c, before, _| alone(before, "").then(|| format!("địa chỉ{}", &c[1])));
    }
}

/// English words in capitals are spelled out in a line with a number or small letters ("SALE 50%", "Tặng VOUCHER"). Words, not abbreviations:
/// four letters and more that can be said, and a few shorter ones of shop posts. A line all in capitals is read as words already.
fn capitals(text: &mut String) {
    if !text.contains(|c: char| c.is_ascii_digit() || c.is_lowercase()) {
        return;
    }
    swap(text, rule!(r"\b[A-Z]{3,}\b"), |c, before, after| {
        let word = c[0].to_lowercase();
        let said = rule!(concat!(
            r"^(?:(?:b[lr]?|c[hlr]?|d[r]?|f[lr]?|g[lr]?|h|j|k|l|m|n|p[hlr]?|qu|r|s[chklmnptw]?|str|t[hrw]?|v|w[hr]?|y|z)[aeiouy]{1,2}|[aeiou](?:[a-z]{4}))",
            r"(?:[bcdfghjklmnpqrstvwxz]{1,3}[aeiouy]{1,2})*[bcdfghjklmnpqrstvwxz]{0,3}$"
        ));
        let english = match word.as_str() {
            "new" | "hot" | "big" | "top" | "web" | "max" | "off" | "mix" | "freeship" | "hotline" => true,
            w => w.len() > 3 && said.is_match(w) && EN_TOP_WORDS.contains(w) && !ABBRS.contains_key(&c[0]),
        };
        // With a capital, so that the words do not make the line an English one ("FLASH SALE 12.12").
        let titled = format!("{}{}", &c[0][..1], &word[1..]);
        (english && alone(before, after) && !before.ends_with('-') && !after.starts_with('-')).then_some(titled)
    });
}

fn amounts(text: &mut String) {
    // With a full stop behind it the amount is taken for a version number ("một chấm hai chín không...").
    swap(text, rule!(r"(\d{1,3}(?:\.\d{3}){2,})\."), |c, before, after| {
        (alone(before, "") && !after.starts_with(|c: char| c.is_alphanumeric())).then(|| format!("{} .", &c[1]))
    });
    swap(text, rule!(r"(\d)\s?[oº]\s?C\b"), |c, _, after| alone("", after).then(|| format!("{}°C", &c[1])));
    swap(text, rule!(r"(\d+(?:[.,]\d+)?)\s?V\b"), |c, before, after| {
        let name = after.starts_with('-') || rule!(r"^\.\p{L}").is_match(after); // "V-League", "V.League"
        (alone(before, after) && !name).then(|| format!("{} vôn", &c[1]))
    });
    swap(text, rule!(r"(\d)\s?gr\b"), |c, _, after| alone("", after).then(|| format!("{} gam", &c[1])));
    // A unit behind a slash is read only when a number stands right before the unit in front of it.
    swap(text, rule!(r"([\p{Ll}D])\s?/\s?(km|m)([2²3³])|(\p{L})\s?/\s?ha\b"), |c, _, after| {
        if !alone("", after) {
            return None;
        }
        let Some(unit) = c.get(2) else { return Some(format!("{} trên héc ta", &c[4])) };
        let (unit, power) = (
            if unit.as_str() == "km" { "ki lô mét" } else { "mét" },
            if "2²".contains(&c[3]) { "vuông" } else { "khối" },
        );
        Some(format!("{} trên {unit} {power}", &c[1]))
    });
    // Away from a number a unit is spelled ("3 triệu m³", "mỗi m²").
    swap(text, rule!(r"(\p{L}\s+|\(|^)(km|m|cm)([²³])"), |c, before, after| {
        let unit = ["ki lô mét", "mét", "xăng ti mét"][["km", "m", "cm"].iter().position(|u| *u == &c[2])?];
        (!before.ends_with('/') && alone("", after))
            .then(|| format!("{}{unit} {}", &c[1], if &c[3] == "²" { "vuông" } else { "khối" }))
    });
    swap(text, rule!(r"(\d)\s?(đ|k|nghìn|ngàn|đồng)/h\b"), |c, _, after| {
        let money = if &c[2] == "đ" {
            "đồng"
        } else if &c[2] == "k" {
            "nghìn"
        } else {
            &c[2]
        };
        alone("", after).then(|| format!("{} {money} trên giờ", &c[1]))
    });
    swap(text, rule!(r"\b(\d{1,2})H(\d{2})?\b"), |c, before, after| {
        let hour = c.get(2).is_some()
            || matches!(last_word(before).as_str(), "lúc" | "từ" | "đến" | "trước" | "sau" | "vào")
            || rule!(r"^\s+(?i:sáng|trưa|chiều|tối|đêm|ngày|hôm)\b").is_match(after);
        (hour && alone(before, after) && c[1].parse::<u8>().is_ok_and(|h| h < 25))
            .then(|| format!("{}h{}", &c[1], c.get(2).map_or("", |m| m.as_str())))
    });
    swap(text, rule!(r"(\d)\s+:\s+(\d[\d.,]*\s*=)"), |c, _, _| Some(format!("{} chia {}", &c[1], &c[2])));
}

fn spans(text: &mut String) {
    swap(
        text,
        rule!(
            r"(?i)\b(thứ\s+(?:[2-7]|hai|ba|tư|năm|sáu|bảy))\s*[-–—]\s*(thứ\s+(?:[2-7]|hai|ba|tư|năm|sáu|bảy)|CN|chủ nhật)\b"
        ),
        |c, _, after| {
            let to = if shouted(&c[1]) { "ĐẾN" } else { "đến" };
            alone("", after).then(|| format!("{} {to} {}", &c[1], &c[2]))
        },
    );
    // The working week; other pairs may be months ("T1-T3").
    swap(text, rule!(r"\bT2\s*[-–—]\s*(?:T([67])|CN)\b"), |c, before, after| {
        let end = c.get(1).map_or("chủ nhật".to_string(), |d| format!("thứ {}", d.as_str()));
        alone(before, after).then(|| format!("thứ 2 đến {end}"))
    });
    if text.contains('=') {
        return;
    }
    // "Ngày uống 2-3 lần" is no second of March, and "1-0" no span.
    swap(text, rule!(r"(\d{1,2})(\s?)[-–—](\s?)(\d{1,2})"), |c, before, after| {
        let (a, b): (u8, u8) = (c[1].parse().ok()?, c[4].parse().ok()?);
        let zero = |s: &str| s.len() > 1 && s.starts_with('0');
        if !alone(before, after)
            || before.ends_with(['-', '–'])
            || after.starts_with(['-', '–', '%', '°'])
            || zero(&c[1])
            || zero(&c[4])
        {
            return None;
        }
        let glued = c[2].is_empty() && c[3].is_empty();
        let lead = last_word(before);
        let dated = matches!(
            lead.as_str(),
            "ngày"
                | "hôm"
                | "mùng"
                | "mồng"
                | "sáng"
                | "trưa"
                | "chiều"
                | "tối"
                | "đêm"
                | "khuya"
                | "lễ"
                | "dịp"
                | "tết"
                | "khánh"
                | "từ"
                | "đến"
                | "tới"
                | "trước"
                | "sau"
                | "vào"
                | "hạn"
                | "nghỉ"
                | "qua"
                | "tháng"
                | "và"
                | "khoảng"
        );
        let doses = rule!(&format!(r"(?i)^\s+(?:{DOSES})\b")).is_match(after);
        let counted = doses || rule!(&format!(r"(?i)^\s+(?:{COUNTED})\b")).is_match(after);
        if a < b {
            let people = after.trim_start().starts_with("người ta");
            return (glued && !people && (doses || counted && !dated)).then(|| format!("{a} đến {b}"));
        }
        let game = rule!(r"(?i)\b(?:set|hiệp|thắng|thua|hòa|hoà|dẫn|tỷ số|tỉ số|kết quả|chung cuộc|đánh bại)\b")
            .is_match(tail(before));
        let next = rule!(r"(?i)^\s+(?:đến|tới|tháng|phần trăm)\b").is_match(after);
        // Without a word of sport it may be a date ("nghỉ lễ 30-4"), two years ("69-64 TCN") or a power of ten that lost its height ("10-6").
        let sum = rule!(r"^\)\s*[*x×:/+=-]").is_match(after); // "(5-3)*2"
        let plain = glued && !dated && a < 13 && a != 10 && b < 13 && !sum;
        let days = rule!(r"(?i)^\s+(?:ngày|tuần|năm)\b").is_match(after);
        (!counted && !next && !days && (game || plain)).then(|| format!("{a} {b}"))
    });
}

fn slashes(text: &mut String) {
    if !text.contains('/') {
        return;
    }
    // A document's number, where the month is the first number it has: "08/2021/TT-BTC".
    swap(text, rule!(r"\b(\d{1,2})/(\d{4})/(\p{Lu})"), |c, before, _| {
        alone(before, "").then(|| format!("{} trên {} trên {}", &c[1], &c[2], &c[3]))
    });
    if text.contains('=') {
        return;
    }
    swap(text, rule!(r"(\d{1,2})/(\d{1,2})"), |c, before, after| {
        let (a, b): (u8, u8) = (c[1].parse().ok()?, c[2].parse().ok()?);
        if !alone(before, after)
            || before.ends_with(['-', '–'])
            || after.starts_with(['-', '–', '%'])
            || c[1].starts_with('0')
            || c[2].starts_with('0')
        {
            return None;
        }
        let lead = last_word(before);
        // Numbers of houses, classes and tasks, marks, ratios, blood pressure.
        let other = matches!(
            lead.as_str(),
            "số" | "nhà"
                | "ngõ"
                | "ngách"
                | "hẻm"
                | "kiệt"
                | "đường"
                | "phố"
                | "lệ"
                | "điểm"
                | "đạt"
                | "áp"
                | "lớp"
                | "tổ"
                | "câu"
                | "bài"
                | "phòng"
                | "căn"
                | "lô"
                | "tập"
                | "hình"
                | "khung"
                | "dạng"
                | "chuẩn"
                | "nhịp"
                | "trang"
                | "khu"
                | "ấp"
                | "thôn"
                | "xóm"
        );
        if other {
            return None;
        }
        let mark =
            rule!(r"(?i)^\s+(?:điểm|sao|câu|bài|môn|đường|phố|phường|âm lịch|hàng năm|hằng năm)\b").is_match(after);
        if a < b && b <= 10 && !mark {
            let share = matches!(
                lead.as_str(),
                "hơn"
                    | "gần"
                    | "khoảng"
                    | "chừng"
                    | "chiếm"
                    | "chỉ"
                    | "bằng"
                    | "thêm"
                    | "tầm"
                    | "quá"
                    | "nhất"
                    | "tăng"
                    | "giảm"
                    | "mất"
                    | "pha"
                    | "lấy"
            );
            let whole = rule!(
                r"(?i)^\s+(?:số|dân|diện|tổng|thìa|muỗng|cốc|chén|bát|ly|tách|quả|trái|củ|viên|lượng|chặng|quãng|đoạn|thời gian|đời|doanh|chiều|thể tích|khối|sản|của|còn lại|cả|lít|giờ|tiếng|gói|hộp|chai)\b"
            );
            if share || whole.is_match(after) {
                return Some(format!("{a} phần {}", if b == 4 { "tư".into() } else { b.to_string() }));
            }
        }
        // "20/11" cannot be a share. Before a name it is the number of a house ("25/4 Nguyễn Trãi").
        let days = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let day = (1..=12).contains(&b)
            && (13..=days[usize::from(b) - 1]).contains(&a)
            && !matches!((a, b), (24, 7) | (16, 9));
        let named = after.trim_start().starts_with(char::is_uppercase);
        let counted = rule!(&format!(r"(?i)^\s+(?:{DOSES}|{COUNTED})\b")).is_match(after);
        let holiday = matches!((a, b), (8, 3) | (2, 9));
        let month = if b == 4 { "tư".into() } else { b.to_string() };
        let known = matches!(
            lead.as_str(),
            "ngày"
                | "hôm"
                | "mùng"
                | "mồng"
                | "từ"
                | "đến"
                | "vào"
                | "sáng"
                | "trưa"
                | "chiều"
                | "tối"
                | "đêm"
                | "lễ"
        ); // read right
        ((day || holiday) && !known && !mark && !named && !counted).then(|| format!("{a} tháng {month}"))
    });
}

/// Without one accented letter the normaliser takes three small words for an English sentence and reads its numbers in English ("Em mua 2
/// cam" = "two cam"). Here such a text is normalised with one accented word more, when its words are Vietnamese syllables rather than
/// English words.
pub(super) fn in_vietnamese(text: &str, normalize: impl Fn(&str) -> String) -> String {
    let plain = text.is_ascii()
        && !shouted(text)
        && !text.contains('<')
        && text.contains(|c: char| c.is_ascii_digit() || "@/%$+=".contains(c));
    if !plain || !vietnamese(text) {
        return normalize(text);
    }
    let text = rule!(r"\b([1-9]\d{0,2})(\d{3})(000\s?(?i:dong))\b").replace_all(text, "${1}.${2}.${3}");
    let text = &*rule!(r"(\d{3}\s?)(?i:dong)\b").replace_all(&text, "${1}đồng");
    let body = text.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && !"%$".contains(c));
    let out = normalize(&format!("{body} ơi{}", &text[body.len()..]));
    match out.rfind(" ơi") {
        Some(at) => format!("{}{}", &out[..at], &out[at + " ơi".len()..]),
        None => normalize(text),
    }
}

/// More words that are only Vietnamese syllables than words that are only English; a word that is both ("an", "to", "can") says nothing. Or a
/// headline of words with a capital and nothing that joins them, as "Flash Sale 12.12" and "iPhone 15 Pro Max".
fn vietnamese(text: &str) -> bool {
    const JOINING: [&str; 16] =
        ["the", "and", "of", "is", "are", "for", "with", "you", "your", "we", "in", "on", "at", "by", "from", "my"];
    let syllable = rule!(concat!(
        r"^(?:b|ch?|d|gh?|gi|h|kh?|l|m|ngh?|nh?|ph?|qu|r|s|th?|tr|v|x)?",
        r"(?:[aeiouy]|ai|ao|au|ay|eo|eu|ia|ie|iu|oa|oe|oi|ua|ue|ui|uo|uu|uy|ye|ieu|oai|oay|uoi|uou|uya|uye|yeu|uay)(?:ch?|m|ng?|nh|p|t)?$"
    ));
    let (mut ours, mut english, mut headline) = (0, 0, true);
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic()))
    {
        let small = word.to_lowercase();
        headline &= word.contains(char::is_uppercase) && !JOINING.contains(&&*small);
        match (syllable.is_match(&small), EN_TOP_WORDS.contains(&*small)) {
            (true, false) => ours += 1,
            (false, _) if !shouted(word) => english += 1,
            _ => {}
        }
    }
    ours > english || headline
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_g2p_rs::lang::vi::Normalizer;

    /// One line and more for every rule: what the normaliser gets to read.
    #[test]
    fn writes_what_the_normaliser_reads_right() {
        for (text, want) in [
            // quotes
            ("Ông nói \"tôi có 5\" rồi đi", "Ông nói \"tôi có 5 rồi đi"),
            ("“Chiến tranh kết thúc năm 1975\".", "“Chiến tranh kết thúc năm 1975."),
            ("\"Lưu\" rồi tới \"Đoạn 4\" và \"Đoạn 5\" nhé", "\"Lưu\" rồi tới \"Đoạn 4 và \"Đoạn 5 nhé"),
            ("Luộc thêm 15' rồi tắt bếp", "Luộc thêm 15 phút rồi tắt bếp"),
            ("Chạy hết 53' 40\"", "Chạy hết 53 phút 40 giây"),
            ("Màn hình 27\" và 32\" rất nét", "Màn hình 27 inch và 32 inch rất nét"),
            // Roman numerals
            ("Học sinh cấp III", "Học sinh cấp 3"),
            ("Đô thị loại I, từ tháng V", "Đô thị loại 1, từ tháng 5"),
            ("Giáo hoàng Phaolô VI", "Giáo hoàng Phaolô 6"),
            ("Thế kỷ XIII-XIV", "Thế kỷ 13 đến 14"),
            ("THẾ KỶ XVIII - XIX", "THẾ KỶ 18 ĐẾN 19"),
            ("Khóa VIII, IX và X", "Khóa 8, 9 và 10"),
            ("Vua Napoléon I tiến quân", "Vua Napoléon 1 tiến quân"),
            ("II. NỘI DUNG", "2. NỘI DUNG"),
            ("I. MỞ ĐẦU", "1. MỞ ĐẦU"),
            ("V. Kết luận", "5. Kết luận"),
            // addresses, years, documents
            ("Ở Tp. Hồ Chí Minh", "Ở TP. Hồ Chí Minh"),
            ("Ở Q. 3, P. 12", "Ở quận 3, phường 12"),
            ("Ở P. Bến Nghé, Q. Bình Thạnh", "Ở phường Bến Nghé, quận Bình Thạnh"),
            ("X. Tân Phú, H. Đức Trọng, T. Lâm Đồng", "xã Tân Phú, huyện Đức Trọng, tỉnh Lâm Đồng"),
            ("TX. Sơn Tây", "thị xã Sơn Tây"),
            ("Xem tr. 15", "Xem trang 15"),
            ("Xe cũ giá 15 tr.", "Xe cũ giá 15 triệu."),
            ("Năm 208 TCN", "Năm 208 trước Công nguyên"),
            ("Năm 43 SCN", "Năm 43 sau Công nguyên"),
            ("Thế kỷ 2 sau CN", "Thế kỷ 2 sau Công nguyên"),
            ("Đi theo QL1A và TL 8", "Đi theo quốc lộ 1A và tỉnh lộ 8"),
            ("Để lại SĐT nhé", "Để lại số điện thoại nhé"),
            ("ĐC: 12 Lê Lợi, ĐT: 0901 234 567", "địa chỉ: 12 Lê Lợi, điện thoại: 0901 234 567"),
            // English words in capitals
            ("SALE 50%, tặng VOUCHER", "Sale 50%, tặng Voucher"),
            // amounts and units
            ("Giá là 1.290.000.", "Giá là 1.290.000 ."),
            ("Nóng 30oC", "Nóng 30°C"),
            ("Điện 220V", "Điện 220 vôn"),
            ("Lấy 200gr bột", "Lấy 200 gam bột"),
            ("Mật độ 240 người/km2", "Mật độ 240 người trên ki lô mét vuông"),
            ("Giá 25tr/m2, năng suất 6 tấn/ha", "Giá 25tr trên mét vuông, năng suất 6 tấn trên héc ta"),
            ("Mỗi m² trồng 5 cây, hết 3 triệu m³ nước", "Mỗi mét vuông trồng 5 cây, hết 3 triệu mét khối nước"),
            ("Lương 30k/h", "Lương 30 nghìn trên giờ"),
            ("Đóng cửa lúc 20H", "Đóng cửa lúc 20h"),
            ("6 : 2 = 3", "6 chia 2 = 3"),
            // spans
            ("Từ thứ 2 - thứ 7", "Từ thứ 2 đến thứ 7"),
            ("Mở cửa T2 - T6", "Mở cửa thứ 2 đến thứ 6"),
            ("Ngày uống 2-3 lần", "Ngày uống 2 đến 3 lần"),
            ("Đội nhà thắng 3-1", "Đội nhà thắng 3 1"),
            ("Tỷ số 1 - 0", "Tỷ số 1 0"),
            ("Giành cúp bằng đá 11m (5–4)", "Giành cúp bằng đá 11m (5 4)"),
            // slashes
            ("Thông tư 08/2021/TT-BTC", "Thông tư 08 trên 2021 trên TT-BTC"),
            ("Chỉ 1/3 số người", "Chỉ 1 phần 3 số người"),
            ("Khoảng 3/4 diện tích", "Khoảng 3 phần tư diện tích"),
            ("Dời sang 20/11", "Dời sang 20 tháng 11"),
            ("Mừng Quốc khánh 2/9", "Mừng Quốc khánh 2 tháng 9"),
        ] {
            let out = spoken(text);
            assert_eq!(out, want, "{text}");
            assert_eq!(spoken(&out), want, "a second run changes {text}");
        }
    }

    #[test]
    fn leaves_what_two_readers_read_differently() {
        for text in [
            "VI PHẠM giao thông, XI MĂNG giá tốt",
            "Kháng sinh tiêm IV",
            "V. Lenin và I. Newton",
            "Hệ thống System V",
            "Then I went home",
            "Size XX, vitamin C, IPv6, XML, chip M1",
            "Cược 1, X, 2",
            "<en>World War II</en>",
            "Rock'n'Roll thập niên 80's",
            "Cao 5'11",
            "P. Anh và H. Mai",
            "Đi TP.HCM",
            "Xem trên TV, gửi CV cho CEO",
            "Mã SPX-SALE-01",
            "Vòng 1 V.League",
            "Bản 1.290.000.1",
            "Mã số 1500000",
            "Gọi 0912345678 người nhận",
            "Nghỉ lễ 30-4",
            "Hẹn ngày 21-7 và 22-7",
            "Trị vì 95-88",
            "Cỡ 10-6 mét",
            "Khoảng 7-5 ngày",
            "Ngày 2-3 người ta đi lễ",
            "x = 5-3",
            "Tính (5-3)*2",
            "Số nhà 12/5 Lê Lợi",
            "Hẻm 25/4",
            "Đạt 7/10 điểm",
            "Huyết áp 12/8",
            "Từ 21/11 đến 20/12",
            "Ngày 08/03",
            "Cường độ (W/m²)",
            "Mở cửa 24/7",
        ] {
            assert_eq!(spoken(text), text);
        }
    }

    /// The whole way through the normaliser, twice, as the app goes it.
    #[test]
    fn the_normaliser_says_the_right_words() {
        let sp = crate::tts::site_packages().join("sea_g2p").join("sea_g2p.bin");
        if !sp.is_file() {
            return; // needs the runtime's dictionary (parity.yml runs this)
        }
        let norm = Normalizer::new("vi", sp.to_str());
        for (text, want) in [
            ("Trường cấp III", "trường cấp ba"),
            ("Thế kỷ XVIII-XIX", "thế kỷ mười tám đến mười chín"),
            ("Khoảng 3/4 diện tích rừng", "khoảng ba phần tư diện tích rừng"),
            ("Ngày uống 2-3 lần", "ngày uống hai đến ba lần"),
            ("Ông nói \"tôi có 5\".", "ông nói tôi có năm"),
            ("Giá 1.290.000.", "giá một triệu hai trăm chín mươi nghìn"),
            // a Vietnamese line without accents keeps its numbers Vietnamese, an English one reads them in English
            ("Em mua 2 cam", "em mua hai cam"),
            ("Gia 50000 dong nhe em", "gia năm mươi nghìn đồng nhe em"),
            ("Gia 1500000 dong viet", "gia một triệu năm trăm nghìn đồng viet"),
            ("FLASH SALE 12.12", "flash sale mười hai chấm một hai"),
            ("We have 2 dogs in the garden", "we have two dogs in the garden"),
        ] {
            let trim = |s: String| s.trim_end_matches(['.', ' ']).to_string();
            let once = super::super::text::normalize(text, &norm, false);
            assert_eq!(trim(once.clone()), want, "{text}");
            assert_eq!(trim(super::super::text::normalize(&once, &norm, false)), want, "a second run changes {text}");
        }
    }
}
