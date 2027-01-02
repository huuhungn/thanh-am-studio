//! The word comparison of a take check (`compare_words` of `worker/main.py`). Listening to the take is `stt::Checker`.

use super::pyuni;
use super::text::{class_body, folded, pause_mark_pattern, py_s};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `SAME_WORD`: number words with two spellings or regional forms, and the words they follow in a number (none: any).
const SAME_WORD: [(&str, &str, &[&str]); 4] = [
    ("ngàn", "nghìn", &[]),
    ("tỉ", "tỷ", &[]),
    ("lẻ", "linh", &["trăm", "nghìn", "triệu", "tỷ"]),
    ("tư", "bốn", &["mươi", "linh", "tháng", "thứ", "quý"]),
];
/// `SAME_ENDING`: the two places of the tone mark (hoà/hòa, uỷ/ủy).
pub(crate) const SAME_ENDING: [(&str, &str); 15] = [
    ("oà", "òa"),
    ("oá", "óa"),
    ("oả", "ỏa"),
    ("oã", "õa"),
    ("oạ", "ọa"),
    ("oè", "òe"),
    ("oé", "óe"),
    ("oẻ", "ỏe"),
    ("oẽ", "õe"),
    ("oẹ", "ọe"),
    ("uỳ", "ùy"),
    ("uý", "úy"),
    ("uỷ", "ủy"),
    ("uỹ", "ũy"),
    ("uỵ", "ụy"),
];

/// Writes a text out as the engine reads it (the normaliser of the front end).
type Speak<'a> = Option<&'a dyn Fn(&str) -> String>;

/// `words`: the words of a text in lower case, without pause marks, `CUE_MARK`s and `<en>` tags; with `speak`, as they are read.
pub fn words(text: &str, speak: Speak) -> Vec<String> {
    static P: OnceLock<[Regex; 8]> = OnceLock::new();
    let [pause, cue, word, kmh, doubled @ ..] = P.get_or_init(|| {
        let s = py_s();
        let cues =
            ["chuckle", "cười", "cuoi", "sigh", "thở dài", "tho dai", "clear throat", "hắng giọng", "hang giong"];
        let cue = format!(r"\[[{s}]*(?:{})[{s}]*\]", cues.map(folded).join("|"));
        let word = format!("[{}]+", class_body(pyuni::word_ranges()));
        // `kmh\b` with IGNORECASE (U+212A KELVIN SIGN is a `k` there): the character after it is kept by the replacement.
        let kmh = format!("([0-9] ?)[kK\u{212a}][mM][hH]([^{}]|$)", class_body(pyuni::word_ranges()));
        // The normaliser drops one of a doubled word before a number word.
        let [day, month, year, minus] = ["ngày", "tháng", "năm", "âm"].map(|w| format!(r"(?i)\b({w}) ({w})\b"));
        [pause_mark_pattern(), cue, word, kmh, day, month, year, minus].map(|p| Regex::new(&p).unwrap())
    });
    let text = pause.replace_all(text, " ");
    let untagged = |text: &str| text.replace("</en>", " ").replace("<en>", " ");
    let text = untagged(&cue.replace_all(&text, " "));
    let split = |text: String| word.find_iter(&text.to_lowercase()).map(|m| m.as_str().to_string()).collect();
    let Some(speak) = speak else { return split(text) };
    let text = kmh.replace_all(&text, "${1}km/h${2}").into_owned();
    // Twice for "năm năm năm": matches do not overlap.
    let text = doubled.iter().chain(doubled).fold(text, |text, p| p.replace_all(&text, "${1}, ${2}").into_owned());
    let mut said = split(untagged(&speak(&text)));
    for i in 0..said.len() {
        let same = SAME_WORD.iter().find(|(w, _, after)| {
            *w == said[i] && (after.is_empty() || i > 0 && after.contains(&said[i - 1].as_str()))
        });
        if let Some((_, same, _)) = same {
            said[i] = same.to_string();
        }
    }
    let ending = |w: String| match SAME_ENDING.iter().find_map(|(a, b)| Some((w.strip_suffix(a)?, b))) {
        Some((rest, b)) => format!("{rest}{b}"),
        None => w,
    };
    said.into_iter().map(ending).collect()
}

/// `difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()`: (equal, a0, a1, b0, b1).
fn opcodes(a: &[String], b: &[String]) -> Vec<(bool, usize, usize, usize, usize)> {
    let mut at: HashMap<&str, Vec<usize>> = HashMap::new();
    for (j, w) in b.iter().enumerate() {
        at.entry(w).or_default().push(j);
    }
    // find_longest_match: the longest common run, the earliest in `a`, then in `b`.
    let longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| {
        let (mut best, mut runs) = ((alo, blo, 0), HashMap::new());
        for (i, w) in a.iter().enumerate().take(ahi).skip(alo) {
            let mut next = HashMap::new();
            for &j in at.get(w.as_str()).into_iter().flatten().filter(|&&j| (blo..bhi).contains(&j)) {
                let k = if j > 0 { runs.get(&(j - 1)).copied().unwrap_or(0) } else { 0 } + 1;
                next.insert(j, k);
                if k > best.2 {
                    best = (i + 1 - k, j + 1 - k, k);
                }
            }
            runs = next;
        }
        best
    };
    let (mut queue, mut blocks) = (vec![(0, a.len(), 0, b.len())], vec![(a.len(), b.len(), 0)]);
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            queue.push((alo, i, blo, j));
            queue.push((i + k, ahi, j + k, bhi));
        }
    }
    blocks.sort_unstable();
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    for (ai, bj, size) in blocks {
        if i < ai || j < bj {
            out.push((false, i, ai, j, bj));
        }
        if size > 0 {
            out.push((true, ai, ai + size, bj, bj + size));
        }
        (i, j) = (ai + size, bj + size);
    }
    out
}

/// `merged`: initials and finals that sound alike in southern speech, which Whisper often confuses.
fn merged(word: &str) -> String {
    let swap_start = |w: String, from: &[&str], to: &str| match from.iter().find_map(|f| w.strip_prefix(f)) {
        Some(rest) => format!("{to}{rest}"),
        None => w,
    };
    let swap_end = |w: String, from: &[&str], to: &str| match from.iter().find_map(|f| w.strip_suffix(f)) {
        Some(rest) => format!("{rest}{to}"),
        None => w,
    };
    let w = swap_start(word.to_string(), &["x", "s"], "s");
    let w = swap_start(w, &["gi", "d", "r"], "d");
    let w = swap_start(w, &["tr", "ch"], "ch");
    swap_end(swap_end(w, &["c", "t"], "t"), &["ng", "n"], "n")
}

/// `edges`: for each index in `said`, the index in `written` where a written word starts or ends, if one does.
fn edges(written: &[String], said: &[String]) -> Vec<Option<usize>> {
    let ends = |a: &[String], b: &[String]| {
        let mut at = vec![None; b.len() + 1];
        for (equal, i, j, c, d) in opcodes(a, b) {
            if equal {
                (0..=j - i).for_each(|k| at[c + k] = Some(i + k));
            } else {
                at[c] = Some(i);
                at[d] = Some(j);
            }
        }
        at
    };
    // From both ends: "5 năm" is read "năm năm", and which of them the written word is differs, so no edge is taken between them.
    let reversed = |words: &[String]| words.iter().rev().cloned().collect::<Vec<_>>();
    let (n, m, back) = (written.len(), said.len(), ends(&reversed(written), &reversed(said)));
    let mut at = ends(written, said);
    for (c, a) in at.iter_mut().enumerate() {
        *a = a.filter(|&a| {
            let inside = 0 < c && c < m && 0 < a && a < n;
            back[m - c] == Some(n - a) && !(inside && said[c - 1] == said[c] && written[a - 1] != written[a])
        });
    }
    at[m] = Some(n); // also when both are empty: a silent take
    at
}

/// `compare_words`: the word error rate of `heard` against `expected` and the differing word spans, compared as `speak` reads both
/// texts and reported as they are written.
pub fn compare_words(expected: &str, heard: &str, speak: Speak) -> (f64, Vec<Value>) {
    let (a, b) = (words(expected, None), words(heard, None));
    let (a_said, b_said) =
        if speak.is_some() { (words(expected, speak), words(heard, speak)) } else { (a.clone(), b.clone()) };
    let (a_at, b_at) = (edges(&a, &a_said), edges(&b, &b_said));
    let (mut errors, mut spans, mut pending, mut i, mut j) = (0, Vec::new(), Vec::new(), 0, 0);
    for (equal, a0, a1, b0, b1) in opcodes(&a_said, &b_said) {
        if !equal {
            pending.push((&a_said[a0..a1], &b_said[b0..b1]));
        }
        let first = if equal { 0 } else { a1 - a0 };
        for k in first..=a1 - a0 {
            let (p, q) = (a0 + k, if equal { b0 + k } else { b1 });
            let (Some(p), Some(q)) = (a_at[p], b_at[q]) else {
                continue; // inside a number or a unit: the difference is reported with all of it
            };
            let (mut wanted, mut got) = (&a[i..p], &b[j..q]);
            if !pending.is_empty() && wanted != got {
                let hard = pending
                    .iter()
                    .filter(|(x, y)| x.len() != y.len() || x.iter().zip(*y).any(|(x, y)| merged(x) != merged(y)))
                    .map(|(x, y)| x.len().max(y.len()));
                let (hard, count) = (hard.clone().count(), hard.sum::<usize>());
                errors += count;
                let n = wanted.len().min(got.len()); // words only missing or only added: report just those
                if wanted[..n] == got[..n] {
                    (wanted, got) = (&wanted[n..], &got[n..]);
                } else if wanted[wanted.len() - n..] == got[got.len() - n..] {
                    (wanted, got) = (&wanted[..wanted.len() - n], &got[..got.len() - n]);
                } else {
                    // A number stays whole; plain words around it that are the same do not belong to the difference.
                    let plain = |w: &String| !w.contains(|c: char| c.is_ascii_digit());
                    while wanted[0] == got[0] && plain(&got[0]) {
                        (wanted, got) = (&wanted[1..], &got[1..]);
                    }
                    while wanted.last() == got.last() && got.last().is_some_and(plain) {
                        (wanted, got) = (&wanted[..wanted.len() - 1], &got[..got.len() - 1]);
                    }
                }
                spans.push(json!({"expected": wanted.join(" "), "heard": got.join(" "), "soft": hard == 0}));
            }
            pending.clear();
            (i, j) = (p, q);
        }
    }
    // `round(errors / max(len(ref_said), 1), 3)`: both format the exact value and round a tie to even.
    let rate = format!("{:.3}", errors as f64 / a_said.len().max(1) as f64);
    (rate.parse().unwrap_or_default(), spans)
}

/// The words that differ in `heard` as a part of the words of `expected`, and those of `expected` that are certainly other words there.
/// Unlike the rate of a take check the part counts sounds that are alike in southern speech too: between two readings they tell.
pub fn missed_words(expected: &str, heard: &str, speak: Speak) -> (f64, Vec<String>) {
    let (_, spans) = compare_words(expected, heard, speak);
    let side = |span: &Value, key: &str| span[key].as_str().unwrap_or_default().split_whitespace().count();
    let differ: usize = spans.iter().map(|s| side(s, "expected").max(side(s, "heard"))).sum();
    let hard = spans.iter().filter(|s| s["soft"] == false).filter_map(|s| s["expected"].as_str());
    let missed = hard.flat_map(|s| s.split_whitespace().map(String::from)).collect();
    (differ as f64 / words(expected, None).len().max(1) as f64, missed)
}

#[cfg(test)]
mod tests {
    /// `parity/tts/compare.json`, written by `parity/compare_cases.py` from `worker/main.py`.
    #[test]
    fn recorded_comparisons_match_python() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("../../parity/tts/compare.json")).unwrap();
        let cases = cases.as_array().unwrap();
        assert!(cases.len() > 400);
        for c in cases {
            // `said` holds the normaliser's output for each text of the case; without it the words are compared as written.
            let said =
                |text: &str| c["said"][text].as_str().unwrap_or_else(|| panic!("not recorded: {text}")).to_string();
            let speak: super::Speak = if c["said"].is_null() { None } else { Some(&said) };
            let (wer, spans) =
                super::compare_words(c["expected"].as_str().unwrap(), c["heard"].as_str().unwrap(), speak);
            assert_eq!(
                (serde_json::json!(wer), serde_json::json!(spans)),
                (c["wer"].clone(), c["mismatches"].clone()),
                "{c}"
            );
        }
    }

    #[test]
    fn a_vote_counts_every_differing_word_and_names_the_certain_ones() {
        let missed = |expected, heard| super::missed_words(expected, heard, None);
        assert_eq!(missed("Chiếu mới.", "chiều mới"), (0.5, vec!["chiếu".to_string()]));
        assert_eq!(missed("Trăng sáng.", "chăng sáng"), (0.5, vec![]), "alike in southern speech");
        assert_eq!(missed("Trăng sáng.", "trăng sáng quá"), (0.5, vec![]), "a word too many");
        assert_eq!(missed("Trăng sáng.", ""), (1.0, vec!["trăng".to_string(), "sáng".to_string()]));
        assert_eq!(missed("...", ""), (0.0, vec![]));
    }
}
