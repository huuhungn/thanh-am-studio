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

/// A word for a person, whose name news and letters shorten: "bà Q. Mai", "anh P., 35 tuổi".
fn person(before: &str) -> bool {
    rule!(r"(?i)\b(?:ông|bà|anh|chị|em|cô|chú|bác|cậu|dì|cháu|bé|cụ|sĩ|viên|sinh|báo|cáo|nhân|sư|thầy|bạn|tên|mẹ|cha|bố|vợ|chồng|con)\s+$").is_match(tail(before))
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
    if !text.contains(|c: char| c.is_ascii_digit() || "IVXQHTSDĐFJNBOMP²³/".contains(c)) {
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
    titles(&mut text);
    capitals(&mut text);
    if text.contains('/') {
        prices(&mut text);
        comrade(&mut text);
    }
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
    let minute_list = rule!(r"(?i)(?:^|[^\p{L}])phút\s+(?:\d+\s*(?:,|-|–|và|hoặc|hay|đến|tới)\s*)*\d+$");
    for (i, &c) in chars.iter().enumerate() {
        let digit = i > 0 && chars[i - 1].is_ascii_digit() && !feet(&chars, i);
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
                let seconds = minutes
                    .is_some_and(|m| chars[m..i].iter().all(|c| c.is_ascii_digit() || " .,".contains(*c)))
                    || lasts(&chars, i);
                match (seconds, measures(&chars, i)) {
                    (true, _) => out.push_str(" giây"),
                    (false, true) => out.push_str(" inch"),
                    _ => out.push(c),
                }
                out.push_str(if word(next) { " " } else { "" });
            }
            '"' | '“' | '”' => {
                let before = i.checked_sub(1).map(|i| chars[i]);
                double = c != '”'
                    && before.map_or(true, |c| c.is_whitespace() || "([{<:=-–—/".contains(c))
                    && next.is_some_and(|c| !c.is_whitespace());
                out.push(c);
            }
            '\'' | '’' if digit && strand(&chars, i) => out.push(c),
            '\'' | '’' if digit && single && !word(next) => single = false,
            '\'' | '’' if digit => {
                let start = out.trim_end_matches(|c: char| c.is_ascii_digit() || ".,-–".contains(c));
                let named = minute_list.is_match(tail(&out));
                let hour = start.ends_with(['h', 'H', 'g', ':']); // "1h20'" is read right
                let seconds =
                    chars[i + 1..].iter().find(|c| !(c.is_ascii_digit() || " .,".contains(**c))) == Some(&'"');
                match next {
                    _ if hour || start.ends_with(char::is_alphabetic) => out.push(c), // "1m6'"
                    Some(n) if n.is_alphanumeric() && !seconds => out.push(c),        // "5'11", "80's"
                    Some('-' | ',')
                        if chars
                            .get(i + 2)
                            .is_some_and(|c| c.is_alphabetic() || *next.unwrap() == ',' && c.is_ascii_digit()) =>
                    {
                        out.push(c)
                    } // "2'-deoxyribose", "3,3',5,5'"
                    Some('-' | '–') => {}                                             // "15'-20'"
                    _ if named => {}                                                  // "Phút 15' và 30'"
                    _ if decade(&chars, i) => {}                                      // "những năm 90'"
                    _ if !seconds && !clock(&chars, i) => out.push(c),
                    _ => {
                        let dash = start.len(); // "Nghỉ -5'" is no minus, "Kinh độ -45'" is one
                        if matches!(last_word(start).as_str(), "nghỉ" | "chờ" | "đợi") && out[dash..].starts_with('-')
                        {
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

/// The quote at `i` may be one of a height or a size in feet, which has no good reading here: "cao 6'2\"", "4' x 8'", "container 40'".
fn feet(chars: &[char], i: usize) -> bool {
    let from = i.saturating_sub(24);
    let (before, after): (String, String) = (chars[from..i].iter().collect(), chars[i..].iter().take(8).collect());
    let around = format!("{before}{after}");
    rule!(r#"(?:^|[^\d.,°])[1-9]['’]\d{1,2}["”]"#).is_match(&around)
        || rule!(r#"(?i)\d['’]\s*[x×]\s*\d"#).is_match(&around)
        || rule!(r"(?i)\bcont(?:ainer)?\s+(?:\d+['’]?\s*(?:x|,|/|-|và|hoặc|hay)\s*)*\d+$").is_match(&before)
}

/// The quote at `i` marks an end of a DNA strand, which the normaliser reads right: "đầu 5' của ADN", "chiều 5'-3'", "5'-OH".
fn strand(chars: &[char], mut i: usize) -> bool {
    let mut before: String = chars[i.saturating_sub(90)..i].iter().collect();
    // "Hai đầu tận cùng 3' và 5'": the second is what the first is. Four links at most, a text may be a long row of them.
    let linked = rule!(r"[35](['’]\s+(?:và|hoặc|hay|lẫn|đến|tới|sang)\s+[35])$");
    for _ in 0..4 {
        let Some(first) = linked.captures(&before) else {
            break;
        };
        i -= first[1].chars().count();
        before = chars[i.saturating_sub(90)..i].iter().collect();
    }
    let after: String = chars[i..].iter().take(90).collect();
    let Some(lead) = before.strip_suffix(['1', '2', '3', '4', '5']).filter(|s| !rule!(r"[\p{L}\d][.,]?$").is_match(s))
    else {
        return false;
    };
    let place = rule!(r"(?i)(?:^|[^\p{L}])(?:carbon|cacbon|vị trí|liên kết|(?-i:C))\s+(?:[1-5]['’′]\s*[-–]\s*)?$")
        .is_match(lead);
    if before.ends_with(['1', '2', '4']) {
        return place && !rule!(r"\d\s*[°ºo]?\s*C\s+$").is_match(lead);
    }
    // "3'-5'" may be a time as well ("Nghỉ 3'-5'"), "5'-3'" may not.
    let pair = rule!(r"^(?:['’]\s*(?:→|->)\s*[35]['’′]|['’]\s*(?:[-–]|đến|tới|sang)\s*3['’′])").is_match(&after)
        || rule!(r"(?:[35]['’′]\s*(?:→|->)\s*|5['’′]\s*(?:[-–]|đến|tới|sang)\s*)$").is_match(lead);
    let end = rule!(r"(?i)(?:^|[^\p{L}])(?:đầu(?: cực)?|đuôi|chiều|hướng|phía|vùng|mạch|sợi|exon|intron|primer|tận cùng)\s+(?:[35]['’′]\s*[-–]\s*)?$").is_match(lead);
    let start = rule!(
        r"(?i)\b(?:(?:bắt|ban|hiệp|lần|lúc|trận|buổi|giờ|phút|tuần|mỗi|đo|nhịp)\s+(?:đầu|chiều|mạch)|\d+\s*[°ºo]?\s*C)\s+$"
    )
    .is_match(lead);
    let group =
        rule!(r"^['’]-(?:OH|P|UTR|cap|[ACGTU]{3,}|(?i:hydroxyl|phosph\p{L}*|triphosph\p{L}*))\b").is_match(&after);
    let gene = rule!(
        r"(?i)\b(?:[AD]?[DR]NA|[ct]?ADN|[mtr]?[AR]RN|[mtr]RNA|nucl[eê]\p{L}*|(?:đoạn|cặp) mồi|\p{L}*nuclease|polymerase|(?-i:gen)|UTR|dịch mã|deoxyribose|phospho\p{L}+|nhóm (?:OH|phosph\p{L}*)|mạch (?:khuôn|gốc|mã|bổ sung|mới|đơn|kép))\b"
    );
    let time = rule!(
        r"(?i)\b(?:trong|ủ|nghỉ|chờ|đợi|sau|khoảng|mỗi|thêm|tầm|chừng|gần|hơn|đun|nấu|luộc|hấp|lắc|quay|ly tâm|độ)\s+(?:[35]['’]?\s*[-–]\s*)?$"
    )
    .is_match(lead);
    !time && !start && (pair || end || place || group || gene.is_match(lead) || gene.is_match(&after))
}

/// The sentence around the number that ends at `i`, without the number: some 70 characters before it and 30 behind the mark.
fn around(chars: &[char], i: usize) -> (String, String) {
    let before: String = chars[i.saturating_sub(70)..i].iter().collect();
    let before = before.trim_end_matches(|c: char| c.is_ascii_digit() || ".,-–".contains(c));
    let from = rule!(r"[.!?;]\s|\n").find_iter(before).last().map_or(0, |m| m.end());
    let after: String = chars[i + 1..].iter().take(30).collect();
    let to = rule!(r"[.!?;](?:\s|$)|\n").find(&after).map_or(after.len(), |m| m.start());
    (before[from..].to_string(), after[..to].to_string())
}

/// "Những năm 90'", "khóa 98'", "sinh năm 95', chị 93'": the mark stands for a year and says nothing.
fn decade(chars: &[char], i: usize) -> bool {
    let before: String = chars[i.saturating_sub(70)..i].iter().collect();
    rule!(concat!(
        r"(?i)(?:^|[^\p{L}])(?:năm|niên|thập k[ỷỉ]|đời|khóa|khoá|lớp|hồi|hè|kiểu|thế hệ|lứa)\s+",
        r"(?:(?:[2-9]\d|[12]\d{3})['’]?\s*(?:,|-|–|và|hoặc|hay|đến|tới)\s*(?:(?:anh|chị|em|tôi|bạn|vợ|chồng|con|khóa|khoá|năm|hè|đời)\s+)?){0,3}",
        r"(?:[2-9]\d|[12]\d{3})$"
    ))
    .is_match(&before)
        && !rule!(r"(?i)\b(?:mỗi|hàng|hằng|một|thứ)\s+(?:năm|đời|khóa|khoá|hồi|hè|kiểu|lứa)\s+\d+$").is_match(&before)
}

/// The number before the mark may be one of minutes. It is more likely a year ("sinh từ 80' đến 95'", "nữ 98'", "Cub 81'", "sau 75'",
/// "nhạc 90'") or a length in feet ("cont lạnh 40'", "tàu dài 300'") unless a word of time stands right before it.
fn likely(before: &str, after: &str, number: &[char]) -> bool {
    let digits = number.iter().rev().take_while(|c| c.is_ascii_digit()).take(5).count();
    let number: String = number[number.len() - digits..].iter().collect();
    let strong = rule!(concat!(
        r"(?i)(?:^|[^\p{L}])(?:phút|kéo dài|(?:phim|video|clip|podcast|cuộc|buổi|chuyến|tập|bài)\s+dài|bay|mất|hết|trong|nghỉ|chờ|đợi|thời (?:gian|lượng)(?:\s+\p{L}+)?|",
        r"nấu|luộc|hấp|hầm|ninh|nướng|ghi bàn(?:\s+ở)?)\s+(?:(?:thứ|khoảng|chừng|tầm|gần|hơn|đúng|chỉ|là)\s+)*$|(?:°|\d\s*độ)\s*$"
    ));
    let game = rule!(
        r"(?i)(?:^|[^\p{L}])(?:bàn thắng|ghi bàn|gỡ h(?:òa|oà)|thẻ (?:đỏ|vàng)|phạt đền|penalty|hiệp)(?:[^\p{L}]|$)"
    );
    if rule!(r"^(?:19|20)\d\d$").is_match(&number)
        || rule!(r"^\s*(?:đến|tới|-|–|,|và|hoặc|hay|đầu|cuối)\s*(?:đầu |cuối )?(?:19|20)\d\d(?:\D|$)").is_match(after)
    {
        return false;
    }
    if strong.is_match(before) {
        return true;
    }
    let late = rule!(r"^[5-9]\d$").is_match(&number);
    let year = late
        && (rule!(concat!(
            r"(?i)(?:^|[^\p{L}])(?:sinh|sn|nữ|nam|bạn|em|anh|chị|đời|thế hệ|lứa)\s+(?:(?:năm|trước|sau|từ|khoảng|tầm|cuối|đầu)\s+)*",
            r"(?:\d+['’]?\s*(?:,|-|–|và|hoặc|hay|đến|tới)?\s*)*$"
        ))
        .is_match(before)
            || rule!(r"(?i)^\s*(?:(?:đến|tới) nay|trở (?:đi|lại|về))(?:[^\p{L}]|$)").is_match(after));
    // "Cub 81'" and "khoảng 85'", but "Ronaldo 67'" behind "Bàn thắng:" and "(67')"
    let odd = rule!(r"^(?:[5-9][1-46-9]|[89]5)$").is_match(&number) && !before.ends_with('(');
    let model = late && rule!(r"[\p{L}\d,]\s+\p{Lu}[\p{L}\d]*\s+$").is_match(before);
    let since =
        rule!(r"^[5-9][1-9]$").is_match(&number) && rule!(r"(?i)(?:^|[^\p{L}])(?:trước|sau|từ)\s+$").is_match(before);
    let feet = rule!(
        r"(?i)(?:^|[^\p{L}])(?:nhạc|thời trang|phong cách|style|gu|lớp|dài|cao|rộng|sâu|tàu|thuyền|ghe|xuồng|ca nô|xà lan|moóc|ống|thép|tôn|dây|cáp|tấm|thanh)\s+$"
    )
    .is_match(before);
    let sent = rule!(r"(?i)(?:^|[^\p{L}])(?:cont(?:s|ainers?)?|công[ -]?ten[ -]?nơ)(?:[^\p{L}]|$)");
    let container = matches!(number.as_str(), "20" | "40" | "45") && (sent.is_match(before) || sent.is_match(after));
    !(year || (odd || model) && !game.is_match(before) || since || feet || container)
}

/// Minutes show by a word of time, cooking, sport or angles in the sentence, or a player's name before "(67')". Without one the mark stays:
/// it may be a year, a prime or a foot.
fn clock(chars: &[char], i: usize) -> bool {
    let (before, after) = around(chars, i);
    if !likely(&before, &after, &chars[..i]) {
        return false;
    }
    if before.ends_with('(') {
        let formula = rule!(
            r"(?i)(?:^|[^\p{L}])(?:phương trình|pt|hệ|hệ thức|biểu thức|công thức|đẳng thức|định (?:lý|lí|nghĩa)|bổ đề|mệnh đề|tính chất|suy ra|thay|xem)(?:[^\p{L}]|$)|(?:^|[^\p{L}])(?:từ|do|theo|và|có|được|vào|với|cho|đến|tới|ở)\s*\($"
        );
        if formula.is_match(&before) {
            return false;
        }
        if rule!(r"(?:^|[^\p{L}])\p{Lu}\p{Ll}+\s*\($").is_match(&before) {
            return true;
        }
    }
    let word = rule!(concat!(
        r"(?i)(?:^|[^\p{L}])(?:phút|giây|giờ|nghỉ|chờ|đợi|sau|trước|trong|khoảng|tầm|chừng|gần|hơn|mỗi|thêm|mất|hết|kéo dài|(?:phim|video|clip|podcast|cuộc|buổi|chuyến|tập|bài)\s+dài|thời (?:gian|lượng)|cách|tới|đến|lúc|từ|",
        r"muộn|trễ|sớm|nấu|luộc|hấp|chiên|xào|rán|nướng|hầm|ninh|đun|ủ|ngâm|ướp|khuấy|trộn|lắc|quay|ly tâm|sấy|phơi|hâm|kho|om|chần|trụng|hãm|pha|để|đánh|nhồi|",
        r"khởi động|giãn cơ|tập|chạy|đi|bộ|đạp|bơi|đứng|ngồi|nằm|ngủ|giữ|thiền|kiểm tra|giảng|thực hành|hướng dẫn|podcast|video|clip|plank|massage|xoa|đắp|học|họp|nói|đọc|gọi|thi|làm|trình bày|tiết|giải lao|trận|hiệp|ghi bàn|bàn|",
        r"gỡ hòa|gỡ hoà|thẻ|thay người|penalty|sút|biến tính|bắt mồi|gắn mồi|chu kỳ|rửa|kinh độ|vĩ độ|độ|góc|nghi|cho|sau|nau|luoc|hap|trong|khoang|chay|phut)(?:[^\p{L}]|$)|°"
    ));
    let behind = rule!(
        r"(?i)^\s*(?:/|(?:rồi|sau|đầu|cuối|nữa|mỗi|trước|hiệp|kéo dài|bắt mồi|đi|chạy|tập|nghỉ|học|giải lao|là|cho|một|hai|ba|roi|dau|nua)(?:[^\p{L}]|$))"
    );
    word.is_match(&before) || behind.is_match(&after)
}

const SIZED: &str = r"(?i)(?:^|[^\p{L}])(?:màn hình|màn|tv|tivi|ti vi|laptop|monitor|macbook|imac|ipad|tablet|máy tính(?: bảng)?|điện thoại|iphone|pc|vành|mâm|lốp|bánh|xe đạp|pizza|ống|ren|van|mũi khoan|đường kính|size|cỡ|khổ|kích (?:thước|cỡ)|chảo|nồi|đĩa|loa|quạt|ảnh|khung|tranh|giấy|gương|đồng hồ|nòng|pháo|dao|đàn|trống|tóc|eo|gót|oled|lcd|led|inch|man hinh|samsung|lg|sony|dell|asus|hp|lenovo|acer|android|ios|galaxy|xiaomi|redmi|oppo|vivo|realme|nokia|kindle|surface|thinkpad|chip)(?:[^\p{L}]|$)";

/// Seconds: a word of time in the sentence ("nghỉ giữa hiệp 30\""), or digits follow ("9\"58"). Beside a thing with a size the word must
/// stand right before the number: "giữ chảo 28\" trong 10\"", not "tivi chạy Android 55\"" or "lốp trước 17\", sau 18\"".
fn lasts(chars: &[char], i: usize) -> bool {
    let (before, _) = around(chars, i);
    if rule!(SIZED).is_match(&before) {
        let close = rule!(concat!(
            r"(?i)(?:^|[^\p{L}])(?:giây|phút|nghỉ|giữ|chờ|đợi|nín|plank|hít|thở|thời (?:gian|lượng)|clip|video|tvc|quảng cáo|intro|trailer|đèn (?:đỏ|xanh|vàng)|",
            r"màn trập|phơi sáng|bấm giờ|hẹn giờ|đếm|đếm ngược|delay|kéo dài|trong|hết|sau|mỗi)\s+(?:(?:dài|khoảng|đúng|chừng|tầm|gần|hơn|chỉ|nguyên|trong)\s+)*",
            r#"(?:1/)?(?:\d[\d/.,]*["”]\s*(?:,|-|–|và|hoặc|hay|đến|tới)?\s*(?:1/)?)*$"#
        ));
        let rear = rule!(r"(?i)(?:^|[^\p{L}])(?:vành|mâm|lốp|bánh|ống|loa)(?:[^\p{L}].*)?\ssau\s+$");
        let clip = rule!(r"(?i)(?:^|[^\p{L}])(?:clip|video|tvc|quảng cáo|intro|trailer)\s.*\sdài\s+$");
        let pipe = rule!(r"(?i)(?:ống|dây|dao|nòng|tóc|ren|khung)\s+dài\s+$");
        return close.is_match(&before) && !rear.is_match(&before) || clip.is_match(&before) && !pipe.is_match(&before);
    }
    let after: String = chars[i + 1..].iter().take(4).collect();
    rule!(concat!(
        r"(?i)(?:^|[^\p{L}])(?:giây|phút|nghỉ|giữ|chờ|đợi|nín|plank|squat|hít|thở|thời (?:gian|lượng)|clip|video|tvc|quảng cáo|intro|trailer|đèn (?:đỏ|xanh|vàng)|",
        r"phơi sáng|bấm giờ|hẹn giờ|đếm|k[ỷỉ] lục|thành tích|delay|kéo dài|(?:chạy|bơi).*\d\s*(?:m|mét|km|vòng))(?:[^\p{L}]|$)|",
        r"(?:^|[^\p{L}])(?:trong|hết|sau|mỗi|chạy|bơi)\s+$"
    ))
    .is_match(&before)
        || rule!(r#"^\d{1,2}(?:[^\p{L}\d/"'’”x×]|$)"#).is_match(&after)
}

/// Inches: a word for a thing that is sized so, or for a length, or a second measure behind the mark. Not behind a verb ("điện thoại reo 20\"",
/// "van mở 5\", đóng 10\""), a year ("ảnh chụp ở Huế, 1975\"") or a shutter time ("1/125\"").
fn measures(chars: &[char], i: usize) -> bool {
    let (before, after) = around(chars, i);
    let digits = chars[..i].iter().rev().take_while(|c| c.is_ascii_digit()).take(5).count();
    let number: String = chars[i - digits..i].iter().collect();
    let verb = rule!(concat!(
        r"(?i)(?:^|[^\p{L}])(?:reo|chuông|kêu|ngân|chạy|quay|mở|đóng|bật|tắt|hấp|nướng|hâm|chiên|rán|nóng|bếp|ép|mài|nhanh|chậm|sai|đếm|rung|nháy|sáng|dốc)\s+",
        r#"(?:(?:thêm|khoảng|đúng|gần|hơn)\s+)*(?:\d+["”]\s*(?:,|-|–|và|hoặc|hay|đến|tới)?\s*)*$"#
    ));
    if verb.is_match(&before)
        || rule!(r"^(?:19|20)\d\d$").is_match(&number)
        || before.ends_with('/') && number.parse::<u32>().is_ok_and(|n| n >= 32)
    {
        return false;
    }
    rule!(SIZED).is_match(&before)
        || rule!(r"(?i)(?:^|[^\p{L}])(?:dài|rộng|cao|dày|sâu|chiều|bản|loại)(?:[^\p{L}]|$)").is_match(&before)
        || rule!(r"(?i)^\s*(?:[x×]|inch|full ?hd|[248]k|oled|ips|led|lcd|\d+ ?hz|màn)").is_match(&after)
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

const RULERS: &str = r"Napol[eé]on|Eli[sz]abeth|George|Charles|William|Henry|Louis|Franz|Friedrich|Frederick|Wilhelm|Karl|Leopold|Nikolai|Nicholas|Ale[xk]sandr?|Alexander|Pyotr|Peter|Ekaterina|Catherine|Phaolô|Gioan|Piô|Lêô|Innôcentê|Philip(?:pe)?|Felipe|Pedro|Umberto|Ramesses|Seti|Darius|Xerxes|Ptolem(?:y|aios)|Mehmed|Selim|Murad|Suleiman|Edward|Otto|Heinrich|Gustav|Christian|Justinian(?:us)?|Constantin(?:e|us)?|Konstantin(?:os)?|Manuel|Andronikos|Alexios|Rama|Rudolf|Maximilian|Joseph|Ferdinand";

/// The normaliser reads a Roman numeral only behind a word it knows ("thế kỷ XIX", "Louis XVI"); elsewhere it spells it ("cấp III",
/// "Karl III", "Phaolô II") or takes it for a word ("II. NỘI DUNG").
fn numerals(text: &mut String) {
    if !text.contains(['I', 'V', 'X']) {
        return;
    }
    // A lone letter heads a section only before a title: "V. Kết luận", not "V. Lênin", "V: vận tốc" or "I – cường độ".
    swap(text, rule!(r"^(\s*)([IV])([.)]|\s*[-–:])(\s+)(\p{L}+)"), |c, _, after| {
        let capitals = c[5].chars().count() > 1 && shouted(&c[5]) && roman(&c[5]).is_none();
        let heading = rule!(r"^(?:Kết (?:luận|quả|thúc)|Đặt vấn|Mở (?:đầu|bài)|Nội dung|Tổng (?:quan|kết)|Giới thiệu|Khái (?:niệm|quát)|Mục (?:tiêu|đích|lục)|Phương (?:pháp|hướng|án)|Cơ sở|Tài liệu|Thực (?:trạng|hành|hiện)|Đánh giá|Kiến (?:thức|nghị)|Phân tích|Ý nghĩa|Yêu cầu|Hoạt động|Củng cố|Luyện tập|Bài (?:tập|học)|Lý (?:thuyết|do)|Lí (?:thuyết|do)|Trắc nghiệm|Tự luận|Đọc hiểu|Làm văn|Nhiệm vụ|Giải pháp|Tình hình|Quy (?:định|trình)|Điều (?:khoản|kiện)|Tổ chức|Thông tin|Đối tượng|Nguyên (?:nhân|tắc|liệu)|Chuẩn bị|Các|Những|Một số|Phần)\b")
            .is_match(&format!("{}{after}", &c[5]));
        (capitals || heading && c[3].starts_with(['.', ')']))
            .then(|| format!("{}{}{}{}{}", &c[1], roman(&c[2]).unwrap(), &c[3], &c[4], &c[5]))
    });
    swap(
        text,
        rule!(
            r"\b((?i:loại|cấp|hạng|nhóm|bậc|giai đoạn|khu|khu vực|quân khu|vùng|phụ lục|thế giới|thế chiến|tháng)\s+)([IV])"
        ),
        |c, _, after| {
            // "Cổ áo loại V" is the letter.
            let letter = &c[2] == "V" && c[1].to_lowercase().starts_with("loại");
            (alone("", after) && !after.starts_with('-') && !letter)
                .then(|| format!("{}{}", &c[1], roman(&c[2]).unwrap()))
        },
    );
    // "Vua Napoléon I", "khu công nghiệp Đồng Văn I"; elsewhere it is a letter ("Điểm I", "Khi I tăng") or English ("Theo I love you").
    swap(text, rule!(r"((\p{Lu}\p{L}+)\s)I\b"), |c, before, after| {
        let ends = after.is_empty() || rule!(r"^(?:\s+[\p{Ll}(–-]|[,;.)](?:\s|$))").is_match(after);
        let near = format!("{}{}", tail(before), &c[1]);
        let ruler = rule!(
            r"(?i)\b(?:vua|nữ vương|nữ hoàng|hoàng đế|hoàng hậu|quốc vương|sa hoàng|giáo hoàng|giáo tông|thượng phụ|công tước|đại đế|pharaoh?|pharaon|sultan|hoàng tử|đức)\s+(?:\p{Lu}[\p{L}'’-]*\s+|của\s+|nước\s+|đại đế\s+){1,5}$"
        );
        let place = rule!(
            r"(?i-u:\b)(?i:khu công nghiệp|kcn|khu chế xuất|khu đô thị|cụm công nghiệp|thủy điện|thuỷ điện|nhiệt điện|nhà máy|cầu|cảng|ga|hồ|trường|thpt|thcs|xã|phường|làng|ấp|khu)\s+(?:\p{Lu}[\p{L}]*\s+){1,4}$"
        );
        let known = rule!(&format!("^(?:{RULERS})$")).is_match(&c[2]);
        let english = rule!(r"^\s+(?:am|was|will|have|had|can|love|do|did|would|think|know|want|see|say|said|like)\b")
            .is_match(after);
        (ends
            && !english
            && alone(before, "")
            && !kings(&format!("{before}{}", &c[1]), after)
            && (known || ruler.is_match(&near) || place.is_match(&near)))
        .then(|| format!("{}1", &c[1]))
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
        let n = roman(s).filter(|_| s.len() > 1 && !matches!(s, "XX" | "XXX") && !person(before))?;
        let word = matches!(s, "VI" | "XI") // "VI PHẠM", "XI MĂNG"
            && (letters(before.split_whitespace().next_back())
                || letters(after.split_whitespace().next())
                || s == "XI" && rule!(r"^ (?:lanh|măng|rô|phông|nhan)\b").is_match(after));
        let vein = s == "IV"
            && !rule!(r"(?i)\b(?:cấp|độ|loại|bậc|hạng|nhóm|giai đoạn|khu|vùng|phụ lục|quý|chương|phần|mục|tập|điều|khóa|khoá|lần thứ|thế kỷ|thế kỉ|đời)\s+$").is_match(before)
            && (rule!(r"(?i)\b(?:tiêm|truyền|đường|đặt|thuốc|nạp|dịch|sinh|liều|chỉ số|kim|ven|test)\s+$").is_match(before)
                || rule!(r"(?i)\b(?:bệnh nhân|kháng sinh|thuốc|tiêm|truyền|tĩnh mạch)\b").is_match(tail(before)));
        (!word && !vein).then_some(n)
    };
    let century = rule!(r"(?i)\b(?:thế|thiên niên) k[ỷỉ](?: thứ)?\s+$");
    swap(text, rule!(r"([IVX]+)(?:(\s*[-–—]\s*)([IVX]+))?"), |c, before, after| {
        if !alone(before, after) || kings(before, after) {
            return None;
        }
        let (first, second) = (&c[1], c.get(3).map(|m| m.as_str()));
        let Some(second) = second else { return read(first, before, after).map(|n| n.to_string()) };
        let to = if capitals_around(before, after) { "ĐẾN" } else { "đến" };
        match (roman(first), roman(second)) {
            // Before Christ they fall: "thế kỷ thứ IV-III TCN".
            (Some(a), Some(b)) if a != b && century.is_match(tail(before)) => Some(format!("{a} {to} {b}")),
            (Some(a), Some(b)) if a < b && first.len() + second.len() > 2 => Some(format!("{a} {to} {b}")),
            // "thứ 4-3" would be a date.
            _ if last_word(before) == "thứ" => None,
            _ => {
                let one = |s: &str| read(s, "", "").map_or(s.to_string(), |n| n.to_string());
                Some(format!("{}{}{}", one(first), &c[2], one(second)))
            }
        }
    });
}

/// The match stands in a sentence of foreign names only ("Louis XIV, Elizabeth II, Henry VIII", "Henry VIII, King of England"). With figures
/// it would be read in English; the numerals are read right.
fn kings(before: &str, after: &str) -> bool {
    // This runs for every numeral, so a sentence of more than LONG characters is left out of it.
    const LONG: usize = 2_000;
    let (start, end) = (
        before.char_indices().rev().nth(LONG).map_or(0, |(i, _)| i),
        after.char_indices().nth(LONG).map_or(after.len(), |(i, _)| i),
    );
    let stop = ['.', '!', '?', ':', '\n'];
    let (from, to) = (before[start..].rfind(stop).map(|at| start + at + 1), after[..end].find(stop));
    if from.is_none() && start > 0 || to.is_none() && end < after.len() {
        return false;
    }
    let (from, to) = (from.unwrap_or(0), to.unwrap_or(end));
    if before.len() - from + to > LONG {
        return false;
    }
    let sentence = format!("{}I{}", &before[from..], &after[..to]);
    let list =
        rule!(r"^\s*[A-Z][a-z]+(?: [A-Z][a-z]+)*(?: [IVX]+)?(?:[,;] [A-Z][a-z]+(?: [A-Z][a-z]+)*(?: [IVX]+)?)+\s*$");
    let names = rule!(r"^(?:[^A-Za-z\d]*\b(?:[A-Z][a-z]*|[IVX]+|and|or|of|the)\b)+[^A-Za-z\d]*$");
    let ruler = rule!(&format!(r"\b(?:{RULERS}|James|John|Paul|Pius) [IVX]+\b"));
    sentence.is_ascii()
        && (list.is_match(&sentence) || names.is_match(&sentence) && ruler.is_match(&sentence))
        && !vietnamese(&sentence)
}

/// The match stands in a line in capitals: no small letter near it, and a word of two capitals.
fn capitals_around(before: &str, after: &str) -> bool {
    let (before, after) = (tail(before), &after[..after.char_indices().nth(60).map_or(after.len(), |(i, _)| i)]);
    let word = rule!(r"\p{Lu}{2}");
    shouted(before) && shouted(after) && (word.is_match(before) || word.is_match(after))
}

/// Abbreviations of addresses, years and documents that the normaliser spells or ends a sentence after.
fn names(text: &mut String) {
    if text.contains('.') || text.contains("Tp") {
        swap(text, rule!(r"\bTp(\.?\s*\p{Lu})"), |c, before, _| alone(before, "").then(|| format!("TP{}", &c[1])));
        const NAME: &str = r"((?:\p{Lu}\p{L}*[ \t]?){1,4}";
        // The districts the cities of Vietnam have or had; any other name behind "Q." may be a person's ("Bà Q. Mai").
        const DISTRICT: &str = "Bình Thạnh|Tân Bình|Tân Phú|Phú Nhuận|Gò Vấp|Bình Tân|Thủ Đức|Ba Đình|Hoàn Kiếm|Đống Đa|Hai Bà Trưng|Cầu Giấy|Thanh Xuân|Hoàng Mai|Long Biên|Tây Hồ|Hà Đông|Nam Từ Liêm|Bắc Từ Liêm|Hải Châu|Thanh Khê|Sơn Trà|Ngũ Hành Sơn|Liên Chiểu|Cẩm Lệ|Ninh Kiều|Bình Thủy|Bình Thuỷ|Cái Răng|Ô Môn|Thốt Nốt|Hồng Bàng|Ngô Quyền|Lê Chân|Hải An|Kiến An|Đồ Sơn|Dương Kinh|Thuận Hóa|Phú Xuân";
        static P: OnceLock<[(Regex, &str); 10]> = OnceLock::new();
        let rules = P.get_or_init(|| {
            [
                (r"\bQ\.\s+()([1-9]\b|1[0-2]\b)".into(), "quận"),
                (format!(r"\bQ\.\s+()((?i:{DISTRICT})\b|{}", &format!(r"{NAME},\s*(?:T[Pp]\b|[Tt]hành phố|Hà Nội|Đà Nẵng|Cần Thơ|Hải Phòng|Huế|Hồ Chí Minh|Sài Gòn|HCM|HN)))")), "quận"),
                (r"\bP\.\s+()(\d{1,2}\b)".into(), "phường"),
                (format!(r"\bP\.\s+(){NAME},\s*(?:quận|Q\.\s*(?:\d|(?i:{DISTRICT})\b)|T[PX]\b|thành phố|thị xã))"), "phường"),
                (r"\b(UBND )P\.\s?(\d{1,2}\b|\p{Lu}\p{Ll})".into(), "phường"),
                (
                    r"\bP\.\s?()(\d{3}\b|(?:Kế toán|Kinh doanh|Nhân sự|Hành chính|Kỹ thuật|Kế hoạch|Đào tạo|Tài chính|Tổ chức|Công chứng)\b)".into(),
                    "phòng",
                ),
                (format!(r"\bX\.\s+(){NAME},\s*(?:huyện|H\.|TX\b|thị xã))"), "xã"),
                (format!(r"\bH\.\s+(){NAME},\s*(?:tỉnh|T\.|TP\b|thành phố|\p{{Lu}}\p{{Ll}}))"), "huyện"),
                (r"(?i:\b(huyện [\p{L} ]{2,30},\s*))T\.\s+(\p{Lu}\p{Ll})".into(), "tỉnh"),
                (r"\bT[Xx]\.\s*()(\p{Lu}\p{L})".into(), "thị xã"),
            ]
            .map(|(pattern, word)| (Regex::new(&pattern).unwrap(), word))
        });
        let counted = rule!(r"^\s+(?:tuổi|tháng|năm|ngày|lần|người|con|cái)\b");
        let town = rule!(r"^,?\s*(?:Q\.|Q\d|[Qq]uận|T[Pp]|[Tt]hành phố|TX|[Tt]hị xã)");
        let address = rule!(r"(?:\d\S*\s+(?:(?:đường|phố)\s+)?\p{Lu}|[Qq]uận\s)[^,;.!?]*,\s*$");
        for (rule, word) in rules {
            swap(text, rule, |c, before, after| {
                // "Anh P. 12 tuổi"
                let age = counted.is_match(after);
                // "P. 12 là phòng của tôi": a ward stands in an address.
                let room = *word == "phường"
                    && c[1].is_empty()
                    && c[2].starts_with(|c: char| c.is_ascii_digit())
                    && !town.is_match(after)
                    && !address.is_match(before);
                (alone(before, "")
                    && !person(before)
                    && !room
                    && !(age && c[2].starts_with(|c: char| c.is_ascii_digit())))
                .then(|| format!("{}{} {}", &c[1], cased(before, &format!("{}{after}", &c[2]), word), &c[2]))
            });
        }
        swap(text, rule!(r"\b[Tt]r\.\s?(\d)"), |c, before, _| {
            (alone(before, "") && !person(before)).then(|| format!("trang {}", &c[1]))
        });
        // Pages too are "tr." behind a number ("Sách dày 320 tr.").
        swap(text, rule!(r"(\d\s?)tr\.(\s|$)"), |c, before, after| {
            let money = rule!(
                r"(?i)\b(?:giá|mất|lương|thu|chi|lãi|lỗ|vốn|tiền|phí|thưởng|phạt|nợ|vay|bán|mua|trả|cọc|hết|đồng)\b[^.;!?]*$"
            );
            (money.is_match(tail(before)) || rule!(r"^(?:dân|người|đồng|lượt|USD)\b").is_match(after))
                .then(|| format!("{}triệu.{}", &c[1], &c[2]))
        });
    }
    if text.contains("CN") {
        swap(text, rule!(r"\b([TS])CN\b"), |c, before, after| {
            let era = if &c[1] == "T" { "trước Công nguyên" } else { "sau Công nguyên" };
            // Not the "trung cấp nghề" of a school or the "tiêu chuẩn ngành" of a standard ("10 TCN 224:2003").
            let counted = rule!(r"(?:\d|\b[IVX]+)\s*$").is_match(before)
                || &c[1] == "T" && matches!(last_word(before).as_str(), "năm" | "kỷ" | "kỉ" | "tiên" | "niên");
            let standard = rule!(r"^\s*[-–:]?\s*\d").is_match(after) || tail(before).to_lowercase().contains("chuẩn");
            let today = rule!(r"\b(?:199\d|20[0-4]\d)\s+$").is_match(before);
            (alone(before, after) && counted && !standard && !today).then(|| era.to_string())
        });
        swap(text, rule!(r"([\dIVX]\s+(?:trước|sau)\s+)CN\b"), |c, _, after| {
            alone("", after).then(|| format!("{}Công nguyên", &c[1]))
        });
    }
    if text.contains("CK") {
        swap(text, rule!(r"\b(?:(BS)\.?\s?)?CK(II?)\b"), |c, before, after| {
            let doctor = if c.get(1).is_some() { "bác sĩ " } else { "" };
            let degree = rule!(r"(?i)\b(?:bác sĩ|bs|ths|ts|dược sĩ|ds|điều dưỡng|học|thi|bằng|trình độ|tốt nghiệp)\b");
            let word = cased(before, after, &format!("{doctor}chuyên khoa"));
            (alone("", after) && (!doctor.is_empty() || degree.is_match(tail(before))))
                .then(|| format!("{word} {}", if c[2].len() == 1 { "một" } else { "hai" }))
        });
    }
    if text.contains("QNg") {
        swap(text, rule!(r"\bQNg(\s?\d)"), |c, before, _| alone(before, "").then(|| format!("Quảng Ngãi{}", &c[1])));
        // a boat
    }
    if text.contains(['Q', 'T', 'C', 't', 'c', 'P']) {
        // In a Vietnamese line HP is no English word; behind a number it may be horsepower.
        if !text.is_ascii() {
            swap(text, rule!(r"\bHP(\b|Bank)"), |c, before, after| {
                (alone(before, after) && !before.trim_end().ends_with(|c: char| c.is_ascii_digit()))
                    .then(|| format!("hát pê {}", &c[1]).trim_end().to_string())
            });
        }
        swap(text, rule!(r"\b(QL|TL)\s?(\d)"), |c, before, after| {
            let road = if &c[1] == "QL" { "quốc lộ" } else { "tỉnh lộ" };
            // "TL 1:500" is a scale, "TL 5 kg" a weight, "QL 5 nhân viên" a manager's.
            let led = rule!(r"(?i)(?:\b(?:đường|tuyến|trên|theo|dọc|qua|ra|vào|cắt|nối|với|và|giao|ngã ba|ngã tư|cầu|tại|ở|từ|đến|đi)|\b[QT]L\s?\d+\p{L}?\s*[,–-])\s*$").is_match(tail(before));
            let other = rule!(&format!(r"(?i)^\d*\s*(?:[:.,]\s?\d|%|(?:{DOSES}|{COUNTED}|nhân viên|tấn|tạ)\b)"))
                .is_match(after);
            // "Gói cước QL 5 thiết bị": a thing counted, unless the word behind tells of a road.
            let counts = rule!(r"^\d*\s+\p{Ll}").is_match(after)
                && !rule!(r"^\d*\s+(?:đoạn|qua|đi|từ|tới|đến|nối|bị|ùn|kẹt|tắc|hướng|là|có|đang|đã|sẽ|và|cũ|mới|thuộc|dài|ngập|vào|ra|thường|với|được|về|cắt|rẽ|chạy)\b").is_match(after);
            (alone(before, "") && !other && (led || &c[1] == "QL" && !counts))
                .then(|| format!("{} {}", cased(before, after, road), &c[2]))
        });
        swap(text, rule!(r"\bP/S\b"), |_, before, after| {
            (alone(before, after.trim_start_matches(':')) && !before.trim_end().ends_with(|c: char| c.is_ascii_digit()))
                .then(|| "pê ét".to_string())
        });
        swap(text, rule!(r"\b(?:S[ĐD]T|sđt|Sđt)\b"), |_, before, after| {
            alone(before, after.trim_start_matches(':')).then(|| "số điện thoại".to_string())
        });
        swap(text, rule!(r"\bĐT(\s*:\s*\(?[\d+]|\s+\(?0\d)"), |c, before, _| {
            alone(before, "").then(|| format!("điện thoại{}", &c[1]))
        });
        swap(text, rule!(r"\bĐC(\s*:)"), |c, before, _| alone(before, "").then(|| format!("địa chỉ{}", &c[1])));
    }
}

/// The full stop of a title or "TP." is not the end of a sentence when a name follows: "TP. HCM", "PGS. TS. Lê Văn Bình". It is one in
/// "nhận bằng TS. Hôm sau anh về quê"; where neither shows, it stays.
fn titles(text: &mut String) {
    if !text.contains('.') {
        return;
    }
    swap(
        text,
        rule!(r"\b(T[Pp]|PGS|GS|TSKH|TS|Th[Ss]|BS|KS|chuyên khoa (?:một|hai)|Mrs?|Dr)\.([ \t\u{a0}]*)"),
        |c, before, after| {
            let full = match &c[1] {
                "TP" | "Tp" => "thành phố",
                "PGS" => "phó giáo sư",
                "GS" => "giáo sư",
                "TSKH" => "tiến sĩ khoa học",
                "TS" => "tiến sĩ",
                "ThS" | "Ths" => "thạc sĩ",
                "BS" => "bác sĩ",
                "KS" => "kỹ sư",
                other => other,
            };
            (!before.ends_with(['/', '\\', '@', '#', '&', '=', '_', '-'])
                && named(&c[1], !c[2].is_empty(), before, after))
            .then(|| format!("{} ", cased(before, after, full)))
        },
    );
    // "J.P. Morgan", "T.S. Eliot", but not "nạn nhân N.T. Công an ...".
    swap(text, rule!(r"\b(\p{Lu}\.[ ]?\p{Lu})\.([ ]+)(\p{Lu}\p{Ll}+)"), |c, before, _| {
        (!before.ends_with('.') && !opens(&c[3]) && (foreign(&c[3]) || matches!(&c[3], "Bach" | "King" | "Van")))
            .then(|| format!("{}{}{}", &c[1], &c[2], &c[3]))
    });
}

/// The word behind a title belongs to it.
fn named(title: &str, apart: bool, before: &str, after: &str) -> bool {
    let Some(c) = rule!(r"^(\p{L}+)(\.?[ \t\u{a0}]*)(\p{L}*)").captures(after) else {
        return false;
    };
    let (first, second) = (&c[1], if c[2].starts_with('.') { "" } else { &c[3] });
    let chain = rule!(r"^(?:PGS|GS|TSKH|TS|Th[Ss]|BS\p{Lu}*|KS|NCS|CK[I12]*)$").is_match(first);
    if &c[2] == "." && c[3].starts_with(char::is_lowercase) && !chain {
        return false; // "TS.Lan.docx"
    }
    if first.starts_with(char::is_lowercase) {
        return first == "bác" || apart && !rule!(r"^(?:tôi|mình|em|anh|chị|nó|họ|hôm|nhưng|vậy)$").is_match(first);
    }
    let pair = format!("{first} {second}").to_lowercase();
    let full = second.starts_with(char::is_uppercase);
    if matches!(title, "TP" | "Tp") {
        // The cities of Vietnam, those abroad with a Vietnamese name, and two foreign words ("TP. New York"); "Hai đứa lên TP. Xe Phương Trang chạy cả đêm" are two sentences.
        let city = rule!(concat!(
            r"^(?:(?:hcm|hn|hp|đn|ct|bmt|brvt|huế|vinh|pleiku)(?: |$)|(?:hà nội|hồ chí|sài gòn|đà nẵng|hải phòng|cần thơ|thủ đức|bà rịa|bạc liêu|bảo lộc|bắc giang|bắc (?:cạn|kạn)|bắc ninh|bến cát|bến tre|biên h(?:òa|oà)|",
            r"(?:ban|buôn) (?:ma|mê)|cà mau|cam ranh|cao bằng|cao lãnh|cẩm phả|châu đốc|chí linh|dĩ an|đà lạt|điện biên|đông hà|đông triều|đồng hới|đồng xoài|gia nghĩa|gò công|hà giang|hà tiên|hà tĩnh|hạ long|hải dương|h(?:òa|oà) bình|hoa lư|",
            r"hồng ngự|hội an|hưng yên|kon tum|lai châu|lạng sơn|lào cai|long khánh|long xuyên|móng cái|mỹ tho|nam định|ngã bảy|nha trang|ninh bình|phan rang|phan thiết|phổ yên|phú mỹ|phú quốc|phủ lý|phúc yên|quảng ngãi|qu[iy] nhơn|",
            r"rạch giá|sa đéc|sầm sơn|sóc trăng|sông công|sơn la|sơn tây|tam điệp|tam kỳ|tân an|tân uyên|tây ninh|thái bình|thái nguyên|thanh h(?:óa|oá)|thủ dầu|thuận an|th(?:ủy|uỷ) nguyên|trà vinh|tuy h(?:òa|oà)|tuyên quang|từ sơn|uông bí|vị thanh|việt trì|",
            r"vĩnh long|vĩnh yên|vũng tàu|yên bái|",
            r"bắc kinh|băng cốc|côn minh|đài bắc|hàng châu|nam kinh|nam ninh|quảng châu|thành đô|thâm quyến|thiên tân|thượng hải|trùng khánh|viêng chăn|vũ hán)(?:$|[^\p{L}]))"
        ));
        return city.is_match(&pair) && !rule!(r"^vinh (?:quang|dự|hạnh)").is_match(&pair) || full && foreign(first);
    }
    if title.starts_with(['M', 'D']) {
        return !opens(first);
    }
    if chain {
        return true;
    }
    // "Nhận bằng TS. Gia đình rất vui"
    let degree = rule!(
        r"(?i)(?:^|[^\p{L}])(?:bằng|học vị|học hàm|trình độ|danh hiệu|chức danh|luận án|làm|thi|đỗ|đậu|học|lấy|lên|xong)\s+(?:(?:PGS|GS|TSKH|TS|ThS|BS|KS)\.?\s*)*$"
    );
    if degree.is_match(tail(before)) || opens(first) {
        return false;
    }
    // In capitals ("HỎI BS. THUỐC NÀY UỐNG SAO?") only a family name or a given name shows.
    if full && shouted(first) && first.chars().count() > 1 {
        let family = rule!(
            r"^(?:nguyễn|trần|lê|phạm|huỳnh|hoàng|phan|vũ|võ|đặng|bùi|đỗ|hồ|ngô|dương|lý|đinh|đoàn|trịnh|trương|lâm|đào|hà|tô|tạ|lưu|cao|châu|mai|quách|thái|từ) "
        );
        if family.is_match(&pair) {
            return true;
        }
    } else if full {
        let place = rule!(
            r"^(?:việt nam|hà nội|sài gòn|đà nẵng|đà lạt|cần thơ|hải phòng|nha trang|bộ|sở|trường đ|đại học|quốc hội|ủy ban|uỷ ban|viện|bệnh|hàn quốc|nhật bản|trung quốc|hoa kỳ|thái lan)"
        );
        return !place.is_match(&pair);
    }
    // "Anh ấy là TS. Lan rất vui"
    if !second.is_empty() && matches!(last_word(tail(before)).as_str(), "là" | "một" | "thành") {
        return false;
    }
    // One word alone is a name when it is a usual given name and no other word is made with it ("Hoa", not "Hoa hồng").
    let given = rule!(concat!(
        r"^(?:an|ánh|bách|bảo|bình|bích|châu|chi|cường|cúc|cương|diễm|diệp|diệu|dũng|dung|duy|duyên|dương|đạt|điệp|đông|đức|giang|giàu|hà|hải|hạnh|hằng|hậu|hân|hiền|hiển|hiếu|",
        r"hiệp|hoa|hòa|hoà|hoài|hoàn|hoàng|hoan|hồng|hợp|huân|huệ|hùng|huy|huyền|hưng|hương|hường|hữu|khải|khang|khanh|khánh|khôi|khuê|kiên|kiệt|kiều|kim|kỳ|lam|lan|lâm|lân|lệ|liên|liễu|linh|loan|",
        r"long|lộc|lợi|luân|ly|mai|mạnh|minh|my|nam|nga|ngân|nghĩa|nghị|ngọc|nguyên|nguyệt|nhàn|nhân|nhi|nhung|oanh|phát|phong|phú|phúc|phương|phượng|phước|quang|quế|quốc|",
        r"quý|quyên|quyết|quỳnh|sơn|tâm|tân|tấn|thái|thanh|thảo|thạch|thắm|thắng|thiện|thịnh|thoa|thu|thuận|thủy|thuỷ|thúy|thuý|thùy|thuỳ|thư|thương|tiến|tín|toản|",
        r"trâm|trân|trí|trinh|trúc|trung|tú|tuấn|tuệ|tùng|tuyên|tuyền|tuyết|tường|uyên|vân|việt|vinh|vĩnh|vũ|vương|vy|xuân|yên|yến)$"
    ));
    let other = rule!(concat!(
        r"^(?:an (?:ninh|toàn|tâm|ủi)|bảo (?:hiểm|vệ|đảm|tàng)|bình (?:thường|luận|quân|an)|chi (?:phí|tiết|nhánh|tiêu|bộ)|",
        r"dung (?:dịch|lượng|môi)|duy (?:trì|nhất)|dương (?:tính|lịch)|đông (?:đảo|người)|hà mã|hải (?:quan|sản|quân|cảng)|hạnh phúc|hiệp (?:hội|định)|hoa (?:hồng|quả|nở|lá|văn)|hòa (?:bình|hợp|nhạc)|hoàn (?:cảnh|toàn|thành)|",
        r"hoàng hôn|hồng (?:cầu|ngoại)|hợp (?:đồng|tác)|huyền thoại|hương (?:vị|thơm)|khánh thành|kim (?:loại|tiêm|cương)|kỳ (?:thi|nghỉ|lạ|này|sau|họp|vọng)|lâm (?:sàng|nghiệp)|",
        r"liên (?:hệ|quan|đoàn|tục|kết|bang)|linh (?:hoạt|hồn|cảm)|long trọng|lợi (?:nhuận|ích|thế)|mai (?:sau|này|mốt|tôi|anh|em|mình|là)|mạnh mẽ|minh (?:họa|chứng|bạch)|",
        r"nam (?:giới|sinh|nữ|bệnh|nhân|và)|ngân (?:hàng|sách)|nghĩa (?:vụ|là|trang)|nghị (?:định|quyết|viện)|nguyên (?:nhân|tắc|liệu|đán|lý)|nhân (?:viên|dân|dịp|loại|sự|lực|vật|tiện)|",
        r"phát (?:hiện|triển|biểu|ngôn)|phong (?:cách|cảnh|trào|tục)|phú quý|phúc lợi|phương (?:pháp|án|tiện|hướng|tây|đông)|quang cảnh|quốc (?:gia|hội|tế|lộ|ca|khánh)|quyết (?:định|tâm)|",
        r"sang (?:năm|tuần|tháng|thu|xuân|hè|đông)|tâm (?:lý|trạng|sự|trí)|tân (?:binh|sinh)|tấn công|thái độ|thanh (?:niên|toán|tra)|thảo (?:luận|dược)|thiện chí|",
        r"thu (?:xếp|tiền|hồi|gọn|mua|này|nhập|hoạch|phí|đến|về)|thuận lợi|thủy (?:điện|lợi|sản)|thư (?:viện|ký|từ)|thương (?:mại|hiệu|tích|em)|tiến (?:độ|trình|hành)|tín (?:dụng|hiệu)|",
        r"trang (?:bị|thiết|phục|web|trại)|trí (?:tuệ|nhớ|thức)|trung (?:bình|tâm|ương|tuần|học)|tuyên (?:bố|truyền)|tuyết rơi|tường nhà|vân tay|việt kiều|",
        r"vinh (?:quang|dự)|vĩnh viễn|xuân (?:này|về|đến|sang|hè)|yên (?:tâm|tĩnh|bình))(?:$|[^\p{L}])"
    ));
    foreign(first) || given.is_match(&first.to_lowercase()) && !other.is_match(&pair)
}

/// A word a sentence starts with, and so no name; "Anh Tuấn" may be both and counts here too.
fn opens(word: &str) -> bool {
    rule!(concat!(
        r"(?i)^(?:tôi|ta|mình|chúng|họ|nó|anh|chị|em|ông|bà|cô|chú|bác|cậu|dì|thầy|con|cháu|bạn|bố|mẹ|cha|vợ|chồng|ai|mọi|người|nhiều|các|những|mỗi|một|hai|ba|bốn|cả|tất|hôm|ngày|tháng|năm|tuần|tết|thứ|chủ|sáng|trưa|chiều|tối|đêm|",
        r"nay|giờ|bây|hiện|lúc|khi|hồi|thời|trước|sau|đến|từ|tới|cuối|đầu|gần|mới|vừa|rồi|đã|đang|sẽ|cũng|còn|vẫn|chỉ|được|bị|có|không|chưa|chẳng|đừng|hãy|cần|phải|nên|thì|là|và|nhưng|hoặc|hay|nếu|tuy|dù|mặc|bởi|vì|do|nhờ|để|theo|",
        r"với|cùng|ở|tại|trong|ngoài|trên|dưới|giữa|bên|qua|về|cho|của|đây|đó|kia|này|ấy|thế|vậy|vâng|dạ|ừ|ôi|à|thưa|xin|mời|chào|cảm|gặp|nghe|nhìn|thấy|biết|đi|ra|vào|lên|xuống|sao|gì|nào|bao|rất|quá|thật|cứ|lại|nơi|chỗ|việc|xe|tàu|phố|chợ|khán|biển|bãi|sông|cầu|quán|nhà|khách|hàng|mưa|nắng|nhớ|phòng|thuốc|trẻ|",
        r"the|he|she|they|it|we|you|but|and|in|on|at|this|that|there|then|after|when|his|her|my|our|if|so)$"
    ))
    .is_match(word)
}

/// No Vietnamese syllable: "Morgan", "Smith".
fn foreign(word: &str) -> bool {
    !rule!(
        r"(?i)^(?:ngh?|nh|ch|gh|gi|kh|ph|qu|th|tr|[bcdđghklmnpqrstvx])?[aàáảãạăằắẳẵặâầấẩẫậeèéẻẽẹêềếểễệiìíỉĩịoòóỏõọôồốổỗộơờớởỡợuùúủũụưừứửữựyỳýỷỹỵ]{1,3}(?:ch|ng|nh|[cmnpt])?$"
    )
    .is_match(word)
}

/// The word in the capitals of the line around it.
fn cased(before: &str, after: &str, word: &str) -> String {
    if capitals_around(before, after) {
        word.to_uppercase()
    } else {
        word.to_string()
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

/// The sentence is about members of the party, the army or a union, who are "đ/c" ("đồng chí").
fn comrades(before: &str, after: &str) -> bool {
    let near = after.char_indices().nth(60).map_or(after, |(i, _)| &after[..i]);
    let rule = rule!(
        r"(?i)\b(?:đảng (?:viên|bộ|ủy|uỷ)|chi (?:bộ|ủy|uỷ|đoàn)|đoàn viên|hội viên|(?:dự|cuộc) họp|tham dự|hội nghị|đại hội|kết nạp|quân số|quân nhân|chiến sĩ|cán bộ|liệt sĩ|hy sinh|biên chế|bí thư|chủ tịch|(?:ủy|uỷ) viên|đại biểu|khen thưởng|vắng mặt|đồng chí)\b"
    );
    rule.is_match(tail(before)) || rule.is_match(near)
}

/// "25.000đ/c" is "25.000 đồng một chiếc", and so are a box, a kilo and a month behind a price.
fn prices(text: &mut String) {
    let price = rule!(
        r"(\d+tr\d|\d[\d.,]*)(\s?)(đ|Đ|₫|đồng|vnđ|vnd|VNĐ|VND|k|K|nghìn|ngàn|tr|triệu|tỷ|tỉ|)((?: đồng| đ)?)\s?/\s?(c|C|chiếc|cái|hộp|kg|ký|bộ|đôi|gói|túi|chai|lon|thùng|suất|phần|con|cây|cuốn|quyển|quả|trái|bó|ly|cốc|tô|bát|tấm|cặp|chục|lít|lọ|bao|vé|cm|m|mét|l|kWh|số|người|lần|buổi|giờ|ngày|đêm|tháng|năm)\b"
    );
    swap(text, price, |c, before, after| {
        let (short, money) = (matches!(&c[5], "c" | "C"), &c[3]);
        let split = c[1].split_once("tr"); // "1tr2"
        if before.ends_with(|c: char| c.is_alphanumeric() || ".,/".contains(c))
            || after.starts_with('/')
            || (&c[5] == "C" && !matches!(money, "Đ" | "K"))
            || money.is_empty() != split.is_some()
            || rule!(r"^ (?:thứ|đầu)\b").is_match(after)
        {
            return None;
        }
        // "25 đ/c dự họp": only an amount that a thing can cost, and not beside comrades.
        if short && matches!(money, "đ" | "Đ") {
            let digits = c[1].chars().filter(char::is_ascii_digit).count();
            let priced = last_word(before) == "giá" && c[2].is_empty();
            if digits < 3 && !priced || comrades(before, after) {
                return None;
            }
        }
        let (gap, money) = match money {
            "k" | "K" => (" ", "nghìn"),
            "tr" => (" ", "triệu"),
            "đ" | "Đ" if !c[2].is_empty() => (" ", "đồng"),
            money => (&c[2], money),
        };
        let amount = split.map_or(c[1].to_string(), |(million, rest)| format!("{million} triệu {rest}"));
        let currency = if c[4].is_empty() { "" } else { " đồng" };
        let piece = match &c[5] {
            "c" | "C" => "chiếc",
            "kg" => "ki lô gam",
            "l" => "lít",
            "kWh" => "ki lô oát giờ",
            "cm" => "xăng ti mét",
            "m" => "mét",
            piece => piece,
        };
        Some(format!("{amount}{gap}{money}{currency} một {piece}"))
    });
}

/// "đ/c" is "đồng chí" before one name, a title or a person's deeds and beside the party's words; else the normaliser's "địa chỉ".
fn comrade(text: &mut String) {
    swap(text, rule!(r"[đĐ]/[cC]\b"), |_, before, after| {
        if !alone(before, "") {
            return None;
        }
        let lead = last_word(before);
        let counted = lead.ends_with(|c: char| c.is_ascii_digit())
            || matches!(&*lead, "hai" | "ba" | "bốn" | "năm" | "sáu" | "bảy" | "tám" | "chín" | "mười" | "một");
        let sign = comrades(before, after);
        let place = rule!(
            r"(?i)^\s*(?:\d|(?:số|nhà|ngõ|ngách|hẻm|đường|phố|phường|quận|huyện|xã|thôn|ấp|tổ|khu|tòa|toà|chợ|lô|kiot|tại|ở|cũ|mới|shop|công ty|chi nhánh|cửa hàng|huế|vinh)\b)"
        );
        let at = matches!(&*lead, "ở" | "tại" | "tới" | "đến" | "về" | "theo" | "từ" | "ghi" | "qua");
        let title = rule!(
            r"(?i)^ (?:(?:phó |tổng )?(?:bí thư|chủ tịch|giám đốc|trưởng (?:ban|phòng|đoàn|công an)|thủ tướng|tư lệnh|tham mưu|(?:(?:tỉnh|thành|huyện|quận|thị|đảng|xã) )?(?:ủy|uỷ) viên)|phó (?:ban|phòng|đoàn|trưởng)|(?:bộ|thứ|hiệu|đội) trưởng|chính (?:ủy|uỷ|trị viên)|(?:đại|thượng|trung|thiếu) (?:tá|tướng|úy|uý))\b"
        );
        let one = rule!(r"^ \p{Lu}\p{Ll}+(?:[,;.!?)]|\s+[\p{Ll}(]|\s*$)");
        let initial = rule!(r"^(?: \p{Lu}\p{L}+){1,3} \p{Lu}(?:[,;!?)]|\s+[^\d\s]|\s*$)");
        let deed = rule!(
            r"^(?: \p{Lu}\p{L}*){1,4} (?i:phát biểu|báo cáo|trình bày|chủ trì|tham dự|dự|kết luận|chỉ đạo|nhấn mạnh|khẳng định|cho biết|yêu cầu|đề nghị|thay mặt|phụ trách|trao|đọc|ký|khai mạc|bế mạc)\b"
        );
        let addressed = rule!(r"(?i)\b(?:kính (?:gửi|mời|thưa)|chúc mừng|cảm ơn|đề nghị|phân công|giao cho)\s+$")
            .is_match(before)
            && rule!(r"^ \p{Lu}").is_match(after);
        let meant = if after.starts_with(':') {
            counted && sign
        } else {
            !at && (!place.is_match(after) || title.is_match(after))
                && (sign && (counted || rule!(r"^ \p{Lu}").is_match(after)) // "Chi bộ đổi đ/c họp"
                    || addressed
                    || matches!(&*lead, "các" | "quý" | "những")
                    || [title, one, initial, deed].iter().any(|rule| rule.is_match(after)))
        };
        meant.then(|| if capitals_around(before, after) { "ĐỒNG CHÍ" } else { "đồng chí" }.to_string())
    });
}

fn amounts(text: &mut String) {
    // "3 ngành" is taken for "3 ngàn h", three thousand hours; `text::normalize` writes the word right again.
    swap(text, rule!(r"(\d\s+[Nn][Gg])([Àà][Nn][Hh])\b"), |c, _, _| {
        Some(format!("{}{}{}", &c[1], if c[2].starts_with('À') { "H" } else { "h" }, &c[2]))
    });
    swap(text, rule!(r"\b(?i:sz)\.?\s?(\d{2})\b"), |c, before, after| {
        (alone(before, after) && last_word(before) != "mã").then(|| format!("size {}", &c[1]))
    });
    swap(text, rule!(r"\b([1-9]|1[0-2])T(\s+(?i:đầu|cuối)\s+(?i:năm)\b)"), |c, before, _| {
        alone(before, "").then(|| format!("{} {}{}", &c[1], if shouted(&c[2]) { "THÁNG" } else { "tháng" }, &c[2]))
    });
    // With a full stop behind it the amount is taken for a version number ("một chấm hai chín không...").
    swap(text, rule!(r"(\d{1,3}(?:\.\d{3}){2,})\."), |c, before, after| {
        let address = c[1].split('.').count() == 4 && c[1].split('.').all(|n| n.parse::<u16>().is_ok_and(|n| n < 256));
        // "Số tài khoản 1.234.567.890."
        let code = rule!(r"(?i)\b(?:tài khoản|tk|stk|mã(?:\s+\p{L}+){0,2}|mst|imei|số (?:hợp đồng|hồ sơ|hóa đơn|hoá đơn)|cccd|cmnd|căn cước|bản dựng|phiên bản|build|version|serial|seri|số hiệu|điện thoại|hotline)(?:\s+(?:số|là))*\s*:?\s*$").is_match(tail(before));
        (alone(before, "")
            && !address
            && (!code || c[1].ends_with(".000"))
            && !after.starts_with(|c: char| c.is_alphanumeric()))
        .then(|| format!("{} .", &c[1]))
    });
    swap(text, rule!(r"(\d)\s?[oº]\s?C\b"), |c, _, after| alone("", after).then(|| format!("{}°C", &c[1])));
    swap(text, rule!(r"(\d+(?:[.,]\d+)?)(\s?)V\b"), |c, before, after| {
        let name = after.starts_with('-') || rule!(r"^\.\p{L}").is_match(after); // "V-League", "V.League"
                                                                                 // With a space it may be a name or a numeral: "Năm 2000 V. Putin", "Điều 5 V. Kết luận".
        let current = c[2].is_empty()
            || rule!(r"(?i)\b(?:điện|điện áp|hiệu điện thế|nguồn|pin|ắc quy|acquy|bình|sạc|mạch|đèn|U\s*=)\b")
                .is_match(tail(before))
                && !rule!(r"^\.\s+\p{Lu}").is_match(after);
        (alone(before, after) && !name && current).then(|| format!("{} vôn", &c[1]))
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
        // Without a word of work it may be vertebrae ("Đốt sống T2-T7").
        let week = c.get(1).is_none()
            || rule!(r"(?i)\b(?:mở|làm|lịch|học|giờ|ngày|trực|phục vụ|bán|nghỉ|tuần|khám|ca|sáng|chiều|tối|giao|ship|hoạt động)\b").is_match(tail(before))
            || rule!(r"(?i)^\s*[:(,]?\s*(?:từ\s+|sáng\s+|chiều\s+|tối\s+)?\d{1,2}\s?[h:g]").is_match(after);
        let spine = rule!(r"(?i)\b(?:sống|ngực|lưng|tủy|tuỷ|đĩa đệm|MRI)\b").is_match(tail(before));
        (alone(before, after) && week && !spine).then(|| format!("thứ 2 đến {end}"))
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
        // Without a word of sport it may be a date ("nghỉ lễ 30-4"), years ("69-64 TCN"), a sum ("5-3 bằng 2") or a power of ten ("10-6").
        let sport = rule!(
            r"(?i)\b(?:set|hiệp|thắng|thua|hòa|hoà|tỷ số|tỉ số|t[iy] so|chung cuộc|đánh bại|vượt qua|gỡ hòa|gỡ hoà|luân lưu|phạt đền|penalty|11m|cầm hòa|cầm hoà|dẫn(?:\s+(?:trước|bàn|điểm|với))?)\b"
        );
        let goes_on = rule!(r"(?i)(?:dẫn trước|\d[-–]\d+\s+và)\s+$").is_match(before); // "dẫn trước 2-1", "6-4 và 7-5"
        let game =
            sport.is_match(tail(before)) && !tail(before).to_lowercase().contains("hướng dẫn") && (!dated || goes_on);
        // "Kết quả 2–1 sau hiệp phụ".
        let played = glued
            && !dated
            && tail(before).to_lowercase().contains("kết quả")
            && rule!(r"(?i)^\s+sau\s+(?:\d+\s+)?hiệp\b").is_match(after);
        // Two teams: "Arsenal 3-1 Chelsea".
        let teams = glued
            && a < 13
            && b < 13
            && rule!(r"(?:\p{Lu}[\p{L}]+|[UF][C\d]+)\s+$").is_match(before)
            && rule!(r"^\s+\p{Lu}[\p{L}]+").is_match(after)
            && rule!(
                r"(?i)\b(?:trận|đội|vòng|bảng|cúp|bàn|FC|U\d\d|V[.-]League|ngoại hạng|chung kết|bán kết|tứ kết)\b"
            )
            .is_match(&format!("{} {}", tail(before), after.chars().take(60).collect::<String>()));
        let next =
            rule!(r"(?i)^\s+(?:đến|tới|tháng|phần trăm|bằng|là|hằng năm|hàng năm|ngày|tuần|năm)\b").is_match(after);
        (!counted && !next && (game || played || teams)).then(|| format!("{a} {b}"))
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
        let mark = rule!(r"(?i)^\s+(?:điểm|sao|câu|bài|môn|đường|phố|phường|âm lịch|tổ|khu|cư xá|kiệt|ấp|ngõ|hẻm)\b")
            .is_match(after);
        let near = tail(before);
        let holiday = matches!((a, b), (1, 1) | (8, 3) | (30, 4) | (1, 5) | (1, 6) | (2, 9));
        // A word of time before it, or a date it goes on from ("ngày 30/4 và 1/5"): read as a date already.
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
        );
        let dated = known
            || rule!(r"(?i)\b(?:khuya|trước|sau|dịp|tết|hạn|nay|mai|qua|tới|tháng|tuần|nghỉ|thứ (?:hai|ba|tư|năm|sáu|bảy|[2-7])|chủ nhật),?\s+$").is_match(near)
            || rule!(r"(?i)\b(?:ngày|hôm|sáng|trưa|chiều|tối|đêm|lễ|dịp|nghỉ|từ)\s+\d{1,2}(?:/\d{1,2})?\s*(?:,|và|đến|tới|hoặc|hay|[-–])\s*$").is_match(near);
        if a < b && b <= 10 && !mark {
            // A share shows by the word before it, by what it is a share of, or by both.
            let clear = rule!(r"(?i)\b(?:hơn|chiếm|bằng|thêm|tăng|giảm|mất|pha|lấy|(?:ít|nhiều) nhất|(?:chưa|lên|chiếm|giảm|tăng|mất|ước tính) (?:đến|tới))\s+$").is_match(near);
            let about = matches!(lead.as_str(), "gần" | "khoảng" | "chừng" | "chỉ" | "tầm" | "quá" | "nhất");
            let whole = rule!(r"(?i)^\s+(?:số|dân số|dân cư|diện tích|tổng|thìa|muỗng|cốc|chén|bát|ly|tách|quả|trái|củ|viên|lượng|khối lượng|sản lượng|chặng|quãng|đoạn đường|thời gian|cuộc đời|doanh thu|doanh số|chiều (?:dài|rộng|cao|sâu)|thể tích|còn lại|lít|giờ|tiếng|gói|hộp|chai)\b")
                .is_match(after);
            let some =
                rule!(&format!(r"(?i)^\s+(?:{DOSES}|{COUNTED}|các|những|dân|thế giới|trong số)\b")).is_match(after);
            // "Công văn 5/8 của Bộ" has a date, "một bài 5/10 của lớp" a mark.
            let part_of = after.starts_with(" của")
                && (before.trim().is_empty()
                    || about
                    || matches!(
                        lead.as_str(),
                        "là" | "được"
                            | "hết"
                            | "chia"
                            | "còn"
                            | "có"
                            | "đạt"
                            | "nhận"
                            | "góp"
                            | "nắm"
                            | "tính"
                            | "tìm"
                            | "với"
                            | "và"
                            | "lớn"
                            | "nhỏ"
                            | "sở"
                            | "đương"
                    ));
            let whole = whole || part_of;
            // "Muối, 1/2 thìa tiêu": behind a comma only what a cook measures with.
            let spoonful = rule!(r"(?i)^\s+(?:thìa|muỗng|cốc|chén|bát)\b").is_match(after);
            let share = clear
                || !dated
                    && (whole && (spoonful || !before.trim_end().ends_with(',')) || about && some)
                    && (!holiday || about && whole);
            if share {
                return Some(format!("{a} phần {}", if b == 4 { "tư".into() } else { b.to_string() }));
            }
        }
        // "20/11" cannot be a share, but it may be a house ("ở 15/3, gần chợ"), an eyesight or a ratio. Before a name it is a house as well.
        let days = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let day = (1..=12).contains(&b) && (1..=days[usize::from(b) - 1]).contains(&a);
        let led = rule!(r"(?i)\b(?:sang|sớm|mừng|niệm|khánh|hết|hạn|nay|qua|mai|dịp|tết|đợt|đúng|nhân|tới|trước|sau|quà|hoa|tặng|chúc|thứ (?:hai|ba|tư|năm|sáu|bảy|[2-7])|chủ nhật|sự kiện|khủng bố),?\s+$").is_match(near)
            || rule!(r"(?i)\b(?:hạn (?:nộp|chót|cuối|đăng ký|trả|thanh toán|đóng)|deadline|lịch thi|ngày (?:thi|nộp|cưới|trả|giao))(?:\s+\p{L}+){0,3}\s+là\s+$").is_match(near)
            || before.ends_with('(') && after.starts_with(')')
            || before.trim().is_empty() && after.starts_with([',', ':'])
            || rule!(r"(?i)^\s+(?:này|tới|vừa qua|sắp tới|năm (?:nay|ngoái|sau)|hằng năm|hàng năm)\b").is_match(after);
        let sure =
            (a > 12 && !matches!((a, b), (24, 7) | (16, 9)) || matches!((a, b), (8, 3) | (2, 9) | (11, 9))) && day;
        let named = after.trim_start().starts_with(char::is_uppercase);
        let counted = rule!(&format!(r"(?i)^\s+(?:{DOSES}|{COUNTED}|mẫu|tỉnh|trường hợp)\b")).is_match(after);
        let month = if b == 4 { "tư".into() } else { b.to_string() };
        (sure && led && !known && !mark && !named && !counted).then(|| format!("{a} tháng {month}"))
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
/// line of a shop, of words with a capital and nothing that joins them: "Flash Sale 12.12", "iPhone 15 Pro Max".
fn vietnamese(text: &str) -> bool {
    const JOINING: [&str; 16] =
        ["the", "and", "of", "is", "are", "for", "with", "you", "your", "we", "in", "on", "at", "by", "from", "my"];
    let syllable = rule!(concat!(
        r"^(?:b|ch?|d|gh?|gi|h|kh?|l|m|ngh?|nh?|ph?|qu|r|s|th?|tr|v|x)?",
        r"(?:[aeiouy]|ai|ao|au|ay|eo|eu|ia|ie|iu|oa|oe|oi|ua|ue|ui|uo|uu|uy|ye|ieu|oai|oay|uoi|uou|uya|uye|yeu|uay)(?:ch?|m|ng?|nh|p|t)?$"
    ));
    let (mut ours, mut english, mut headline, mut shop) = (0, 0, true, false);
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic()))
    {
        let small = word.to_lowercase();
        shop |= matches!(&*small, "sale" | "combo" | "deal" | "pro" | "max" | "plus" | "ultra" | "mini" | "gb" | "tb");
        headline &= word.contains(char::is_uppercase) && !JOINING.contains(&&*small);
        match (syllable.is_match(&small), EN_TOP_WORDS.contains(&*small)) {
            (true, false) => ours += 1,
            (false, _) if !shouted(word) => english += 1,
            _ => {}
        }
    }
    ours > english || headline && shop
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_g2p_rs::lang::vi::Normalizer;

    #[test]
    fn a_long_row_of_marks_is_read() {
        for row in ["3' và ".repeat(3_000), format!("Đầu {}", "3' và ".repeat(3_000))] {
            assert_eq!(spoken(&row), row);
        }
    }

    #[test]
    fn a_very_long_sentence_of_kings_is_not_searched_for_each() {
        assert!(kings("Louis XIV, Henry ", ", Louis XIV"));
        let row = "Louis XIV, ".repeat(4_000);
        assert!(!kings(&row, ""));
        assert!(!kings("Louis ", &row));
    }

    /// One line and more for every rule: what the normaliser gets to read.
    #[test]
    fn writes_what_the_normaliser_reads_right() {
        for (text, want) in [
            // quotes
            ("Ông nói \"tôi có 5\" rồi đi", "Ông nói \"tôi có 5 rồi đi"),
            ("“Chiến tranh kết thúc năm 1975\".", "“Chiến tranh kết thúc năm 1975."),
            ("\"Lưu\" rồi tới \"Đoạn 4\" và \"Đoạn 5\" nhé", "\"Lưu\" rồi tới \"Đoạn 4 và \"Đoạn 5 nhé"),
            ("Luộc thêm 15' rồi tắt bếp", "Luộc thêm 15 phút rồi tắt bếp"),
            ("Kinh độ -45', nghỉ -5' rồi chạy", "Kinh độ -45 phút, nghỉ 5 phút rồi chạy"),
            ("Chạy hết 53' 40\"", "Chạy hết 53 phút 40 giây"),
            ("Phút 15' và 30' có bàn, phút 90'+3 hết trận", "Phút 15 và 30 có bàn, phút 90+3 hết trận"),
            ("Ở phút 5' và 12'", "Ở phút 5 và 12"),
            ("Messi (67') gỡ hòa", "Messi (67 phút) gỡ hòa"),
            ("Khởi động (10'), gỡ hòa (45')", "Khởi động (10 phút), gỡ hòa (45 phút)"),
            ("Nhạc thập niên 90', những năm 70' - 80'", "Nhạc thập niên 90, những năm 70 - 80"),
            ("Sinh năm 95', chị 93'. Khóa 98' họp lớp", "Sinh năm 95, chị 93. Khóa 98 họp lớp"),
            ("Hè 99', hồi 75', mỗi năm 30' là ít", "Hè 99, hồi 75, mỗi năm 30 phút là ít"),
            ("Plank 60\", nghỉ 30\" rồi tập tiếp", "Plank 60 giây, nghỉ 30 giây rồi tập tiếp"),
            ("Hít vào 4\", giữ 7\", thở ra 8\"", "Hít vào 4 giây, giữ 7 giây, thở ra 8 giây"),
            ("Clip 15\", đèn đỏ 45\", chạy 100m trong 11\"", "Clip 15 giây, đèn đỏ 45 giây, chạy 100m trong 11 giây"),
            ("Kỷ lục 100m là 9\"58", "Kỷ lục 100m là 9 giây 58"),
            ("Video trên màn hình 27\" và TV 55\"", "Video trên màn hình 27 inch và TV 55 inch"),
            ("Vành 17\", bánh pizza 12\", ống dài 20\"", "Vành 17 inch, bánh pizza 12 inch, ống dài 20 inch"),
            ("Xã ở 46° 54' vĩ độ bắc, 105°51' kinh đông", "Xã ở 46° 54 phút vĩ độ bắc, 105°51 phút kinh đông"),
            ("Chờ 3', 5', 10' tùy món", "Chờ 3 phút, 5 phút, 10 phút tùy món"),
            ("Tivi chạy Android 55\"", "Tivi chạy Android 55 inch"),
            ("Điện thoại quay video 4K 6.7\"", "Điện thoại quay video 4K 6.7 inch"),
            ("iPad chạy chip M2 11\" và 13\"", "iPad chạy chip M2 11 inch và 13 inch"),
            ("Ống 1/2\", ren 3/4\", bánh pizza 9\", 12\"", "Ống 1/2 inch, ren 3/4 inch, bánh pizza 9 inch, 12 inch"),
            ("Lốp trước 17\", sau 18\"", "Lốp trước 17 inch, sau 18 inch"),
            ("Video trên tivi dài 15\"", "Video trên tivi dài 15 giây"),
            ("Tắt màn hình sau 30\"", "Tắt màn hình sau 30 giây"),
            ("Bàn thắng: Ronaldo 67', Messi 72'", "Bàn thắng: Ronaldo 67 phút, Messi 72 phút"),
            ("Cuộc họp kéo dài 95'", "Cuộc họp kéo dài 95 phút"),
            ("Kiểm tra 15', giảng 30', thực hành 45'", "Kiểm tra 15 phút, giảng 30 phút, thực hành 45 phút"),
            ("Container trễ, chờ 40' ở cảng", "Container trễ, chờ 40 phút ở cảng"),
            ("Phim dài 90', lớp 98' họp lớp", "Phim dài 90 phút, lớp 98 họp lớp"),
            ("Tốc độ màn trập 1/60\"", "Tốc độ màn trập 1/60 giây"),
            ("Màn hình 27\" và 32\" rất nét", "Màn hình 27 inch và 32 inch rất nét"),
            // Roman numerals
            ("Học sinh cấp III", "Học sinh cấp 3"),
            ("Đô thị loại I, từ tháng V", "Đô thị loại 1, từ tháng 5"),
            ("Máy in HP và kem P/S", "Máy in hát pê và kem pê ét"),
            ("Giáo hoàng Phaolô VI", "Giáo hoàng Phaolô 6"),
            ("Thế kỷ XIII-XIV", "Thế kỷ 13 đến 14"),
            ("Giá hợp đồng 1.290.000.", "Giá hợp đồng 1.290.000 ."),
            ("Star Wars Episode IV", "Star Wars Episode 4"),
            ("Số dư tài khoản: 5.000.000.", "Số dư tài khoản: 5.000.000 ."),
            ("Nghỉ 3' đến 5' là đủ", "Nghỉ 3 phút đến 5 phút là đủ"),
            ("Nghỉ 3' và 5' xen kẽ", "Nghỉ 3 phút và 5 phút xen kẽ"),
            ("Bơm nghỉ 3'-5' rồi bật lại", "Bơm nghỉ 3 đến 5 phút rồi bật lại"),
            ("1' bắt mồi, 3' kéo dài, ủ ở 95°C 5'", "1 phút bắt mồi, 3 phút kéo dài, ủ ở 95°C 5 phút"),
            ("Thế kỷ thứ IV-III TCN", "Thế kỷ thứ 4 đến 3 trước Công nguyên"),
            (
                "Từ thế kỷ V-IV, thế kỷ II-I và thế kỷ thứ VI-V",
                "Từ thế kỷ 5 đến 4, thế kỷ 2 đến 1 và thế kỷ thứ 6 đến 5",
            ),
            ("Thiên niên kỷ thứ III-II", "Thiên niên kỷ thứ 3 đến 2"),
            ("Nghỉ 3'-5' rồi chạy", "Nghỉ 3 đến 5 phút rồi chạy"),
            ("Bắt đầu 5' sau, ủ ADN trong 5' ở 95 độ", "Bắt đầu 5 phút sau, ủ ADN trong 5 phút ở 95 độ"),
            ("THẾ KỶ XVIII - XIX", "THẾ KỶ 18 ĐẾN 19"),
            ("Khóa VIII, IX và X", "Khóa 8, 9 và 10"),
            ("Vua Napoléon I tiến quân", "Vua Napoléon 1 tiến quân"),
            ("Giáo hoàng Phaolô I qua đời", "Giáo hoàng Phaolô 1 qua đời"),
            ("Khu công nghiệp Tân Bình I đã đầy", "Khu công nghiệp Tân Bình 1 đã đầy"),
            ("II. NỘI DUNG", "2. NỘI DUNG"),
            ("I. MỞ ĐẦU", "1. MỞ ĐẦU"),
            ("V. Kết luận", "5. Kết luận"),
            // addresses, years, documents
            ("Ở Tp. Hồ Chí Minh", "Ở thành phố Hồ Chí Minh"),
            ("Đi TP.HCM, TP. HCM rồi TP.Huế", "Đi thành phố HCM, thành phố HCM rồi thành phố Huế"),
            (
                "Ở TP. Thủ Đức, TP. Bà Rịa, TP. Vinh, TP. New York",
                "Ở thành phố Thủ Đức, thành phố Bà Rịa, thành phố Vinh, thành phố New York",
            ),
            ("BS.CKI. Lan và ThS. Hoa ở TP. Cần Thơ", "bác sĩ chuyên khoa một Lan và thạc sĩ Hoa ở thành phố Cần Thơ"),
            ("Gặp TS. Lê Thị Hoa, BS. Minh", "Gặp tiến sĩ Lê Thị Hoa, bác sĩ Minh"),
            ("PGS. TS. Trần Văn Bình dạy", "phó giáo sư tiến sĩ Trần Văn Bình dạy"),
            ("PGS.TS. Hà và GS. TSKH. An", "phó giáo sư tiến sĩ Hà và giáo sư tiến sĩ khoa học An"),
            ("GẶP BS. HÀ Ở TX. SƠN TÂY", "GẶP BÁC SĨ HÀ Ở THỊ XÃ SƠN TÂY"),
            ("TS. NGUYỄN VĂN AN ĐẾN TP. HUẾ", "TIẾN SĨ NGUYỄN VĂN AN ĐẾN THÀNH PHỐ HUẾ"),
            ("Nhận bằng ThS. năm 1998", "Nhận bằng thạc sĩ năm 1998"),
            ("Ngân hàng J.P. Morgan và Mr. Smith", "Ngân hàng J.P Morgan và Mr Smith"),
            ("Bản nhạc của J.S. Bach", "Bản nhạc của J.S Bach"),
            ("Nhà ở TP. Thủy Nguyên, TP. Qui Nhơn", "Nhà ở thành phố Thủy Nguyên, thành phố Qui Nhơn"),
            ("Bay đến TP. Thượng Hải", "Bay đến thành phố Thượng Hải"),
            ("Sách của GS. Đường Hồng Dật", "Sách của giáo sư Đường Hồng Dật"),
            ("Gặp TS.KTS.Ngô Viết Nam Sơn", "Gặp tiến sĩ KTS.Ngô Viết Nam Sơn"),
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
            ("Gặp BS CKII Hà, ThS.BSCKI Lan", "Gặp bác sĩ chuyên khoa hai Hà, thạc sĩ bác sĩ chuyên khoa một Lan"),
            ("Tàu cá QNg 90123", "Tàu cá Quảng Ngãi 90123"),
            ("ĐC: 12 Lê Lợi, ĐT: 0901 234 567", "địa chỉ: 12 Lê Lợi, điện thoại: 0901 234 567"),
            // English words in capitals
            ("SALE 50%, tặng VOUCHER", "Sale 50%, tặng Voucher"),
            // amounts and units
            ("Giá là 1.290.000.", "Giá là 1.290.000 ."),
            ("Nóng 30oC", "Nóng 30°C"),
            ("Sz 38 còn một đôi", "size 38 còn một đôi"),
            ("Trong 6T đầu năm", "Trong 6 tháng đầu năm"),
            ("Điện 220V", "Điện 220 vôn"),
            ("Hiệu điện thế 12 V", "Hiệu điện thế 12 vôn"),
            ("Lấy 200gr bột", "Lấy 200 gam bột"),
            ("Trường có 3 ngành, 12 Ngành", "Trường có 3 nghành, 12 Nghành"),
            ("Mật độ 240 người/km2", "Mật độ 240 người trên ki lô mét vuông"),
            ("Giá 25.000đ/c, 25 nghìn/c", "Giá 25.000đ một chiếc, 25 nghìn một chiếc"),
            ("Áo thun 25.000 đ/c freeship", "Áo thun 25.000 đồng một chiếc freeship"),
            ("25k/c, 1,2tr/c", "25 nghìn một chiếc, 1,2 triệu một chiếc"),
            ("25.000 đồng/cái, 90 nghìn/kg", "25.000 đồng một cái, 90 nghìn một ki lô gam"),
            ("GIÁ 25.000Đ/C", "GIÁ 25.000Đ một chiếc"),
            ("25 nghìn đ/c, 25K/C, 1tr2/c", "25 nghìn đồng một chiếc, 25 nghìn một chiếc, 1 triệu 2 một chiếc"),
            (
                "Trứng 3.500đ/quả, 20.000đ/giờ, 8 triệu/tháng",
                "Trứng 3.500đ một quả, 20.000đ một giờ, 8 triệu một tháng",
            ),
            ("Đ/c Nguyễn Văn A phát biểu", "đồng chí Nguyễn Văn A phát biểu"),
            ("Thay mặt Đảng ủy, đ/c Trần Thị B trao quà", "Thay mặt Đảng ủy, đồng chí Trần Thị B trao quà"),
            ("Khen thưởng 25 đ/c: mỗi người một bằng", "Khen thưởng 25 đồng chí: mỗi người một bằng"),
            ("Chúc mừng đ/c Trần Thị Bích, đ/c chợ Bến Thành", "Chúc mừng đồng chí Trần Thị Bích, đ/c chợ Bến Thành"),
            ("Đề nghị đ/c Phó Giám đốc ký", "Đề nghị đồng chí Phó Giám đốc ký"),
            ("UBND P. Bến Thành, gửi P. Kế toán, ở P.302", "UBND phường Bến Thành, gửi phòng Kế toán, ở phòng 302"),
            ("Liên hệ đ/c Nam, hoặc đ/c Lan phòng 3", "Liên hệ đồng chí Nam, hoặc đồng chí Lan phòng 3"),
            ("Chi bộ có 25 đ/c dự họp", "Chi bộ có 25 đồng chí dự họp"),
            ("Kết nạp 1.200 đ/c trong năm, các đ/c trẻ", "Kết nạp 1.200 đồng chí trong năm, các đồng chí trẻ"),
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
            ("Dẫn trước 2-0, thắng 6-4 và 7-5", "Dẫn trước 2 0, thắng 6 4 và 7 5"),
            ("Trận Arsenal 3-1 Chelsea", "Trận Arsenal 3 1 Chelsea"),
            ("Giành cúp bằng đá 11m (5–4)", "Giành cúp bằng đá 11m (5 4)"),
            // slashes
            ("Thông tư 08/2021/TT-BTC", "Thông tư 08 trên 2021 trên TT-BTC"),
            ("Chỉ 1/3 số người", "Chỉ 1 phần 3 số người"),
            ("Muối, 1/2 thìa tiêu", "Muối, 1 phần 2 thìa tiêu"),
            ("Hạn nộp bài là 25/12.", "Hạn nộp bài là 25 tháng 12."),
            ("Sáng sớm 30/11, trời lạnh", "Sáng sớm 30 tháng 11, trời lạnh"),
            ("Kết quả 2–1 sau hiệp phụ", "Kết quả 2 1 sau hiệp phụ"),
            ("Khoảng 3/4 diện tích", "Khoảng 3 phần tư diện tích"),
            ("Dời sang 20/11", "Dời sang 20 tháng 11"),
            ("Mừng Quốc khánh 2/9", "Mừng Quốc khánh 2 tháng 9"),
            ("Sau sự kiện 11/9", "Sau sự kiện 11 tháng 9"),
            ("Chào mừng 20/11, hội thi (26/3)", "Chào mừng 20 tháng 11, hội thi (26 tháng 3)"),
            ("Ước tính đến 1/3 tiếng Nhật", "Ước tính đến 1 phần 3 tiếng Nhật"),
            ("Gần 2/5 sinh viên", "Gần 2 phần 5 sinh viên"),
        ] {
            let out = spoken(text);
            assert_eq!(out, want, "{text}");
            assert_eq!(spoken(&out), want, "a second run changes {text}");
        }
    }

    #[test]
    fn leaves_what_two_readers_read_differently() {
        for text in [
            "Tổng hợp từ 5' đến 3', các đầu tận cùng 3' và 5', exon 5'",
            "Mạch 1 chiều 3' đến 5', mạch 2 chiều 5' đến 3'.",
            "Cắt ở phía 3', phía 5'",
            "Liên kết 3',5'-phosphodieste",
            "Louis XIV & Henry VIII - Charles V",
            "Henry VIII, King of England.",
            "Mã đơn 1.234.567.",
            "Vùng 5' không dịch mã và vùng 3' UTR của gen.",
            "Liên kết giữa carbon 3' và carbon 5', nguyên tử C 5' và C 3'.",
            "Nhóm phosphat ở 5' và nhóm OH ở 3'.",
            "Mạch 3'-5' tổng hợp liên tục, sợi 5'-3' gián đoạn.",
            "Peter I, Catherine II, Nicholas II.",
            "James I, Charles I, Charles II, James II.",
            "Henry VIII; Louis XIV; Charles V.",
            "Đầu 5' và đầu 3' của ADN.",
            "Chiều 5'-3' của mạch khuôn.",
            "Tổng hợp theo chiều 5'→3'",
            "Đầu 5'-OH, nhóm 5'-hydroxyl và 5'-ATG-3'",
            "Hoạt tính exonuclease 3'-5′",
            "Louis XIV, Elizabeth II, Henry VIII, Charles V.",
            "Số tài khoản 1.234.567.890.",
            "Mã số: 1.234.567.",
            "Số hợp đồng 1.234.567.",
            "Hạn mức là 15/10 mmHg",
            "Ngày khám huyết áp là 13/8, cao",
            "Đề 10-5 sau hiệp 1",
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
            "Năm ngoái anh ấy nhận bằng TS. Hôm sau anh về quê.",
            "Tôi sống ở TP. Năm ngoái tôi mới về quê.",
            "Chị ấy lấy bằng ThS. Gia đình rất vui.",
            "Anh ấy là TS. Công ty cử anh đi học.",
            "Cháu hỏi BS. Anh Tuấn cũng hỏi.",
            "Tôi sẽ hỏi BS. Mai tôi trả lời chị.",
            "Thầy là PGS. Trường mời thầy dạy tiếp.",
            "Gặp BS. Nhớ mang theo sổ khám bệnh.",
            "HỎI BS. THUỐC NÀY UỐNG SAO?",
            "Trưởng phòng TP. Lan duyệt đơn.",
            "Hai đứa lên TP. Xe Phương Trang chạy cả đêm.",
            "ĐẾN TP. NHỚ GỌI CHO MẸ",
            "Nạn nhân W.T. Cảnh sát đang điều tra. Cháu F.L. Gia đình đã trình báo.",
            "Mở TS.Lan.docx",
            "Nhận phòng KS. Biển Nha Trang rất đẹp.",
            "Nhận bằng ThS.\nHoa đến chúc mừng.",
            "Nạn nhân là N.T. Công an đang điều tra.",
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
            "Tác giả: P. Nguyen, Q. Tran",
            "Đ/c Nguyễn Trãi, Thanh Xuân, Hà Nội",
            "Cho mình xin đ/c với, inbox đ/c nhận hàng, anh gửi đ/c email",
            "Shop ở đ/c Lê Lợi, Q.1, đ/c Tạ Quang Bửu, quận Hai Bà Trưng",
            "Tòa nhà 25 Đ/C Lê Lợi, mã 25Đ/C2, 25.000đ/c/ngày",
            "Xe 150 HP",
            "Ông Tr. 60 tuổi vẫn chạy bộ",
            "P. 12 là phòng của tôi",
            "P. 7 còn trống, P. 8 đã thuê",
            "Chi bộ đổi đ/c họp, bí thư hỏi đ/c email, cán bộ xã ghi sai đ/c nhận tiền",
            "Ông VI là hàng xóm, cô VII chưa chồng",
            "Kích hoạt XI lanh số 2",
            "Loại V là cổ hình chữ V",
            "Cao 1m6' thì vừa",
            "Sách dày 320 tr. Giấy tốt",
            "Gói cước QL 5 thiết bị, QL 3 cửa hàng",
            "ĐT: Việt Nam gặp Thái Lan",
            "Công văn 5/8 của Bộ Y tế, trận 3/8 của đội tuyển, bài 5/10 của lớp",
            "Mã lỗi CKI 05, mã SZ 12",
            "Trung tâm GDTX TCN Nha Trang",
            "Mã CKII-02, tải 6T mỗi xe",
            // a date, not a share
            "Ngày 1/5 cả nước nghỉ",
            "Từ ngày 1/7 doanh nghiệp phải dùng hóa đơn điện tử",
            "Tính đến ngày 5/8 tổng số ca mắc là 1.200",
            "Dịp lễ 2/9 cả gia đình về quê",
            "Chiều 6/7 đoạn đê bị vỡ",
            "Hôm 2/7 tổng số vé bán ra là 500",
            "Ngày 30/4 và 1/5 của năm nay",
            // a letter, not a number
            "Gọi I là trung điểm của đoạn thẳng AB",
            "Điểm I nằm giữa A và B, tâm I của đường tròn",
            "Chữ I đứng trước chữ K",
            "Khi I tăng thì U tăng",
            "Theo I love you thì đúng",
            "Ông Trần Văn I, 50 tuổi",
            "V. Lênin sinh năm 1870",
            "I. Niu-tơn phát hiện ra",
            "V: Vâng, tôi đồng ý",
            "V: vận tốc của xe",
            "I – cường độ dòng điện (A)",
            "Kháng sinh đường IV trong 7 ngày",
            "Bệnh nhân được đặt IV ở tay",
            "Thuốc IV, nạp IV",
            // a school, a standard, people
            "Trường TCN Việt Đức tuyển sinh",
            "Văn bằng TCN và CĐN",
            "Tiêu chuẩn 10 TCN 224:2003",
            "Bà Q. Mai cho biết, ca sĩ Q. Anh",
            "Anh Q. 12 tuổi, bé P. 3 tuổi",
            // houses, eyesight, ratios, samples
            "Địa chỉ: 27/8 tổ 2, khu phố 5",
            "Nhà ở 15/3, gần chợ",
            "Giao tới 18/5 cư xá Bắc Hải",
            "Thị lực 20/10 rất tốt",
            "Kết quả 15/10 mẫu dương tính",
            "Tỷ số nén 18/1",
            "Năm 2000 V. Putin lên làm tổng thống",
            "Điều 5 V. Kết luận",
            "Phép tính 5-3 bằng 2",
            "Gió mùa thổi 11-4 hằng năm",
            "TL 1:500 là bản đồ chi tiết, TL 5 kg",
            "Địa chỉ máy chủ là 192.168.100.200.",
            "Đốt sống T2-T7 bị tổn thương",
            "Anh ấy cao 6'2\"",
            "Tấm tôn 4' x 8', container 40'",
            "Container 20' và 40'",
            "Nhóm OH ở carbon 3', vị trí 2' và C 5'",
            "Liên kết 2'-5' trong ARN",
            "Gốc 2'-deoxyribose và 3,3',5,5'-tetra",
            "Archimedes tìm ra tỷ lệ 2 : 3' của khối cầu",
            "Nhạc 90' và 2000'",
            "Các bạn sinh sau 2000' rất năng động",
            "Người sinh từ 80' đến 95' được đăng ký",
            "Tuyển nữ từ 90' đến 2000', tìm bạn nữ 98' đi chơi",
            "Honda Cub 81' chạy êm, Mercedes 92' đi khỏe",
            "Nhạc Việt từ 90' tới nay",
            "Điện thoại reo 20\" mới nghe, bánh mì nướng thêm 30\" cho giòn",
            "Van mở 5\", đóng 10\". Đồng hồ nhanh 30\" mỗi ngày",
            "Chụp ảnh tốc độ 1/125\"",
            "Hồi đó, khoảng 85', đường còn đất",
            "Cước container đi Mỹ 40' là 5.000 USD",
            "Xe chở cont rỗng 40' chạy đêm",
            "Thuê tàu 40' đi câu",
            "Sau 75' gia đình chuyển vào Nam, nhà xây từ 85'",
            "Thay (3') vào (4') ta được kết quả",
            "Xem Định lý (3') ở trên, hệ thức Viète (4')",
            "Tàu dài 300' chạy qua, cáp dài 25'",
            "Bài thơ 5'",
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
            ("Trường có 3 ngành học", "trường có ba ngành học"),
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
