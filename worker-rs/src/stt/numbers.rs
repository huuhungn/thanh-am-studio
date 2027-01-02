//! How written words sound, and the ways people say a written number: "25" is "hai mươi lăm" or "hai lăm", "1998" may be said digit
//! by digit, "20/11" is a day and a month. `join` asks whether a number was heard as written.

use crate::tts::SAME_ENDING;
use std::collections::BTreeSet;

const DIGITS: [&str; 10] = ["không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín"];

/// The words of a written token as they sound, one spelling for each way to read a number, so that "24" equals "hai mươi tư".
/// `spell` reads out a token with digits.
pub(super) fn sounds(token: &str, spell: &dyn Fn(&str) -> String) -> Vec<String> {
    let text = if has_digits(token) { spell(token) } else { token.replace('&', " và ") }.to_lowercase();
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).flat_map(sound).collect()
}

pub(super) fn has_digits(token: &str) -> bool {
    token.contains(|c: char| c.is_ascii_digit() || c == '%')
}

fn sound(word: &str) -> Vec<String> {
    let one = match word {
        "hăm" => return vec!["hai".into(), "mười".into()],
        "linh" => "lẻ",
        "ngàn" => "nghìn",
        "mốt" => "một",
        "lăm" | "nhăm" => "năm",
        "tư" => "bốn",
        "mươi" => "mười",
        "tỉ" => "tỷ",
        "bẩy" => "bảy",
        w => match SAME_ENDING.iter().find_map(|(a, b)| Some((w.strip_suffix(a)?, b))) {
            Some((rest, b)) => return vec![format!("{rest}{b}")],
            None => w,
        },
    };
    vec![one.into()]
}

/// Whether `y` right after `x` goes on with the same number. Both are lower-case words or written numbers. "năm" is a five only after
/// a hundred and the like ("hai mươi năm" is twenty years), and before a digit it is a year. One digit after the other, as in a
/// telephone number or when somebody counts, is one number only beside a number in digits (`by_digit`).
pub(super) fn goes_on(x: &str, y: &str, by_digit: bool) -> bool {
    let scale = |w: &str| {
        matches!(
            w,
            "mươi" | "trăm" | "nghìn" | "ngàn" | "triệu" | "tỷ" | "tỉ" | "phẩy" | "rưỡi" | "lẻ" | "linh" | "phần"
        )
    };
    let digit = |w: &str| {
        DIGITS.contains(&w) || matches!(w, "mốt" | "tư" | "lăm" | "nhăm" | "bẩy" | "mười" | "hăm") || has_digits(w)
    };
    match (x, y) {
        (x, "năm") => scale(x) && x != "mươi",
        ("năm" | "không", y) => scale(y),
        _ if digit(x) && digit(y) => {
            by_digit
                || has_digits(x)
                || has_digits(y)
                || x == "mười"
                || x == "hăm"
                || matches!(y, "mốt" | "lăm" | "nhăm")
        }
        _ => (scale(x) || digit(x)) && (scale(y) || digit(y)),
    }
}

/// Whether a lower-case word can be part of a number.
pub(super) fn numeral(word: &str) -> bool {
    goes_on(word, "trăm", false)
}

/// A number below a thousand. `after` tells that a larger part came before it.
fn below_thousand(n: usize, after: bool) -> Vec<Vec<&'static str>> {
    let (h, t, u) = (n / 100, n / 10 % 10, n % 10);
    let heads = match h {
        0 if after => vec![vec!["không", "trăm"], vec![]],
        0 => vec![vec![]],
        h => vec![vec![DIGITS[h], "trăm"]],
    };
    let mut rests = match (t, u) {
        (0, 0) => vec![vec![]],
        (0, u) if h > 0 || after => vec![vec!["lẻ", DIGITS[u]]],
        (0, u) => vec![vec![DIGITS[u]]],
        (1, 0) => vec![vec!["mười"]],
        (1, u) => vec![vec!["mười", DIGITS[u]]],
        (t, 0) => vec![vec![DIGITS[t], "mười"]],
        (t, 5) => vec![vec![DIGITS[t], "mười", "năm"], vec![DIGITS[t], "lăm"]],
        (t, u) => vec![vec![DIGITS[t], "mười", DIGITS[u]], vec![DIGITS[t], DIGITS[u]]],
    };
    if h > 0 && t > 0 && u == 0 {
        rests.push(vec![if t == 5 { "rưỡi" } else { DIGITS[t] }]); // "một trăm hai", "một trăm rưỡi"
    }
    heads.iter().flat_map(|a| rests.iter().map(move |b| [a.as_slice(), b].concat())).collect()
}

/// The ways to say a whole number as a quantity. "lăm" stands for a five that must not sound like "năm".
fn quantity(digits: &str) -> Vec<Vec<&'static str>> {
    let Some(n) = digits.parse::<usize>().ok().filter(|&n| n < 1_000_000_000_000) else { return Vec::new() };
    if n == 0 {
        return vec![vec!["không"]];
    }
    let mut out: Vec<Vec<&'static str>> = vec![vec![]];
    for (size, name) in [(1_000_000_000, "tỷ"), (1_000_000, "triệu"), (1000, "nghìn"), (1, "")] {
        let part = n / size % 1000;
        if part == 0 {
            continue;
        }
        let after = n / size >= 1000;
        let mut ways = below_thousand(part, after);
        ways.iter_mut().filter(|_| !name.is_empty()).for_each(|w| w.push(name));
        // "hai nghìn ba" is 2300 and "một triệu rưỡi" 1,500,000: the last hundreds right below a full part.
        if n / size / 1000 % 1000 > 0 && part % 100 == 0 && n % size == 0 {
            ways.push(vec![DIGITS[part / 100]]);
            ways.extend((part == 500).then(|| vec!["rưỡi"]));
        }
        out = out.iter().flat_map(|a| ways.iter().map(move |b| [a.as_slice(), b].concat())).collect();
    }
    let short: Vec<_> = (out.iter())
        .filter(|w| w[0] == "một" && w.get(1).is_some_and(|w| matches!(*w, "trăm" | "nghìn" | "triệu" | "tỷ")))
        .map(|w| w[1..].to_vec()) // "trăm phần trăm"
        .collect();
    out.extend(short);
    out
}

/// The ways to say a sign between two numbers, or the letters behind one.
fn sign(text: &str) -> &'static [&'static str] {
    match text {
        "." => &["chấm", "phẩy", "tháng"],
        "," => &["phẩy"],
        "/" => &["tháng", "năm", "trên", "phần", "một", "mỗi"],
        "-" | "–" => &["", "đến", "tới", "trừ", "tháng"],
        ":" | "h" | "g" | "giờ" => &["giờ", "tiếng", "gam", "gờ", ""],
        "%" => &["phần trăm"],
        "mm" => &["mi li mét", "mi li", "li", "ly"],
        "cm" => &["xen ti mét", "xăng ti mét", "xen ti", "xăng ti", "phân"],
        "m" => &["mét", "phút"],
        "km" => &["ki lô mét", "cây số", "cây", "ki lô", "ký"],
        "kg" => &["ki lô gam", "ki lô", "ký", "kí", "cân"],
        "ml" => &["mi li lít", "mi li"],
        "l" => &["lít"],
        "s" => &["giây"],
        "k" => &["nghìn", "ca"],
        "đ" | "₫" => &["đồng"],
        "$" => &["đô la", "đô", ""],
        "°c" => &["độ xê", "độ"],
        "°" => &["độ"],
        _ => &[],
    }
}

/// The letters of a word without any mark, for units: "ki lô mét" and "kilomet" are one.
fn bare(word: &str) -> String {
    let letter = |c| match super::join::plain(c) {
        'ă' | 'â' => 'a',
        'ê' => 'e',
        'ô' | 'ơ' => 'o',
        'ư' => 'u',
        c => c,
    };
    word.chars().filter(|c| *c != ' ').map(letter).collect()
}

/// How many of the heard words, from the first one on, say the written number, or None when they say something else. `heard` holds
/// each word as heard and as it sounds. `row_of_digits`: the number stands beside another one, as in a telephone number.
pub(super) fn said(token: &str, heard: &[(&str, &str)], row_of_digits: bool) -> Option<usize> {
    let lower = token.to_lowercase();
    let text: Vec<char> = lower
        .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '$')
        .trim_end_matches(|c: char| !c.is_alphanumeric() && !"%°₫$".contains(c))
        .chars()
        .collect();
    let starts = |at: usize, want: &[&str]| {
        let same = |(w, (raw, sound)): (&&str, &(&str, &str))| match *w {
            "lăm" => matches!(*raw, "lăm" | "nhăm"),
            w => w == *sound,
        };
        heard.len() >= at + want.len() && want.iter().zip(&heard[at..]).all(same)
    };
    // reached[i]: where the heard words can stand once the first i characters are read.
    let mut reached = vec![BTreeSet::new(); text.len() + 1];
    reached[0].insert(0);
    for i in 0..text.len() {
        let from: Vec<usize> = reached[i].iter().copied().collect();
        let run = |i: usize, f: fn(&char) -> bool| i + text[i..].iter().take_while(|c| f(c)).count();
        if text[i].is_ascii_digit() {
            let end = run(i, char::is_ascii_digit);
            let mut numbers = vec![(end, text[i..end].iter().collect::<String>())];
            // "15.000": points between groups of three.
            let (mut last, mut whole) = (end, numbers[0].1.clone());
            while last < text.len()
                && ".,".contains(text[last])
                && text[last] == text[end]
                && run(last + 1, char::is_ascii_digit) == last + 4
            {
                whole.extend(&text[last + 1..last + 4]);
                last += 4;
                numbers.push((last, whole.clone()));
            }
            for (end, digits) in numbers {
                let zero = digits.len() > 1 && digits.starts_with('0');
                let mut ways = if zero && digits.len() > 2 { Vec::new() } else { quantity(&digits) };
                let fraction = i > 0 && ".,".contains(text[i - 1]);
                if digits.len() > 2 || zero || row_of_digits || fraction {
                    ways.push(digits.bytes().map(|d| DIGITS[usize::from(d - b'0')]).collect());
                }
                for &at in &from {
                    reached[end].extend(ways.iter().filter(|w| starts(at, w)).map(|w| at + w.len()));
                }
            }
            continue;
        }
        let end = if text[i].is_alphabetic() || text[i] == '°' {
            (i + 1) + text[i + 1..].iter().take_while(|c| c.is_alphabetic()).count()
        } else {
            i + 1
        };
        let name: String = text[i..end].iter().collect();
        let ways: &[&str] = match name.as_str() {
            "m" if text.get(end) == Some(&'2') => &["mét vuông"],
            "." if text[0] == '0' && text[1].is_ascii_digit() => &[""], // a telephone number
            name => sign(name),
        };
        let end = end + usize::from(ways == ["mét vuông"]);
        // "2,5" is also "hai rưỡi".
        if ".,".contains(&name) && text.get(end) == Some(&'5') && run(end, char::is_ascii_digit) == end + 1 {
            reached[end + 1].extend(from.iter().filter(|&&at| starts(at, &["rưỡi"])).map(|at| at + 1));
        }
        for &at in &from {
            for way in ways {
                let (want, mut got, mut to) = (bare(way), String::new(), at);
                while got.len() < want.len() && to < heard.len() {
                    got += &bare(heard[to].0);
                    to += 1;
                }
                if got == want {
                    reached[end].insert(to);
                }
            }
        }
    }
    let end = *reached[text.len()].last().filter(|&&end| end > 0)?;
    let minutes = lower.contains([':', 'h']) && heard.get(end).is_some_and(|h| h.0 == "phút");
    Some(end + usize::from(minutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_said(token: &str, heard: &str, row_of_digits: bool) -> bool {
        let words: Vec<(&str, String)> =
            heard.split(' ').flat_map(|w| sound(w).into_iter().map(move |s| (w, s))).collect();
        let words: Vec<(&str, &str)> = words.iter().map(|(w, s)| (*w, s.as_str())).collect();
        said(token, &words, row_of_digits) == Some(words.len())
    }

    #[test]
    fn a_number_is_known_in_every_way_people_say_it() {
        for (token, ways) in [
            ("25", "hai mươi lăm|hai lăm|hăm lăm|hai nhăm"),
            ("21,", "hai mươi mốt|hăm mốt"),
            ("105", "một trăm linh năm|một trăm lẻ năm|một không năm"),
            ("120", "một trăm hai mươi|một trăm hai"),
            ("150", "một trăm năm mươi|trăm rưỡi|một trăm rưỡi"),
            ("15.000", "mười lăm nghìn|mười lăm ngàn"),
            ("1.200.000", "một triệu hai trăm nghìn|một triệu hai"),
            ("2.500", "hai nghìn năm trăm|hai nghìn rưỡi"),
            ("1998", "một nghìn chín trăm chín mươi tám|một chín chín tám"),
            (
                "2023",
                "hai nghìn không trăm hai mươi ba|hai nghìn hai mươi ba|hai không hai ba|hai nghìn không trăm hăm ba",
            ),
            ("0912.345.678", "không chín một hai ba bốn năm sáu bảy tám"),
            ("2,5%", "hai phẩy năm phần trăm|hai rưỡi phần trăm"),
            ("0.9%", "không phẩy chín phần trăm|không chấm chín phần trăm"),
            ("100%.", "một trăm phần trăm|trăm phần trăm"),
            ("20/11", "hai mươi tháng mười một"),
            ("05/09/2023", "năm tháng chín năm hai nghìn không trăm hai mươi ba"),
            ("1/2", "một phần hai|một tháng hai"),
            ("10h30", "mười giờ ba mươi|mười giờ ba mươi phút"),
            ("8:15", "tám giờ mười lăm"),
            ("2-3", "hai ba|hai đến ba"),
            ("6mm", "sáu mi li mét|sáu milimet"),
            ("3km", "ba ki lô mét|ba cây số"),
            ("15m2", "mười lăm mét vuông"),
            ("(37°C)", "ba mươi bảy độ|ba bảy độ xê"),
        ] {
            for way in ways.split('|') {
                assert!(is_said(token, way, false), "{token}: {way}");
            }
        }
        for (token, other) in [
            ("25", "ba mươi lăm"),
            ("25", "hai năm"), // two years
            ("25", "hai mươi"),
            ("15.000", "mười lăm triệu"),
            ("100", "một"),
            ("2,5%", "ba phẩy năm phần trăm"),
            ("2,5%", "hai phẩy năm"),
            ("105", "một trăm năm"),
            ("20/11", "hai mươi tháng mười hai"),
        ] {
            assert!(!is_said(token, other, false), "{token}: {other}");
        }
        assert!(is_said("45", "bốn năm", true) && !is_said("45", "bốn năm", false));
    }

    #[test]
    fn a_number_goes_on_only_with_words_that_belong_to_it() {
        for (x, y) in
            [("mười", "lăm"), ("lăm", "triệu"), ("trăm", "năm"), ("ba", "phẩy"), ("15", "triệu"), ("năm", "mươi")]
        {
            assert!(goes_on(x, y, false), "{x} {y}");
        }
        for (x, y) in [("mươi", "năm"), ("năm", "hai"), ("một", "trong"), ("nhà", "hai"), ("không", "ba")] {
            assert!(!goes_on(x, y, false), "{x} {y}");
        }
        assert!(goes_on("một", "hai", true) && !goes_on("một", "hai", false)); // counting
    }
}
