//! The word comparison of a take check (`compare_words` of `worker/main.py`). Listening to the take is `stt::Checker`.

use super::pyuni;
use super::text::{class_body, folded, pause_mark_pattern, py_s};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `words`: the spoken words of a text in lower case, without pause marks, `CUE_MARK`s and `<en>` tags.
fn words(text: &str) -> Vec<String> {
    static P: OnceLock<[Regex; 3]> = OnceLock::new();
    let [pause, cue, word] = P.get_or_init(|| {
        let s = py_s();
        let cues =
            ["chuckle", "cười", "cuoi", "sigh", "thở dài", "tho dai", "clear throat", "hắng giọng", "hang giong"];
        let cue = format!(r"\[[{s}]*(?:{})[{s}]*\]", cues.map(folded).join("|"));
        let word = format!("[{}]+", class_body(pyuni::word_ranges()));
        [pause_mark_pattern(), cue, word].map(|p| Regex::new(&p).unwrap())
    });
    let text = pause.replace_all(text, " ");
    let text = cue.replace_all(&text, " ").replace("</en>", " ").replace("<en>", " ").to_lowercase();
    word.find_iter(&text).map(|m| m.as_str().to_string()).collect()
}

/// `difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()` without the equal spans: (a0, a1, b0, b1).
fn differences(a: &[String], b: &[String]) -> Vec<(usize, usize, usize, usize)> {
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
            out.push((i, ai, j, bj));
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

/// `compare_words`: the word error rate of `heard` against `expected` and the differing word spans.
pub fn compare_words(expected: &str, heard: &str) -> (f64, Vec<Value>) {
    let (a, b) = (words(expected), words(heard));
    let (mut errors, mut spans) = (0, Vec::new());
    for (a0, a1, b0, b1) in differences(&a, &b) {
        let (x, y) = (&a[a0..a1], &b[b0..b1]);
        let soft = x.len() == y.len() && x.iter().zip(y).all(|(x, y)| merged(x) == merged(y));
        if !soft {
            errors += x.len().max(y.len());
        }
        spans.push(json!({"expected": x.join(" "), "heard": y.join(" "), "soft": soft}));
    }
    // `round(errors / max(len(ref), 1), 3)`: both format the exact value and round a tie to even.
    let rate = format!("{:.3}", errors as f64 / a.len().max(1) as f64);
    (rate.parse().unwrap_or_default(), spans)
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
            let (wer, spans) = super::compare_words(c["expected"].as_str().unwrap(), c["heard"].as_str().unwrap());
            assert_eq!(
                (serde_json::json!(wer), serde_json::json!(spans)),
                (c["wer"].clone(), c["mismatches"].clone()),
                "{c}"
            );
        }
    }
}
