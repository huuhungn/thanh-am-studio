//! Two hearings of one recording become one transcript. Whisper gives the rows, their times, capitals, marks, digits and foreign
//! words, but writes sentences nobody said where it is unsure. A small Vietnamese recogniser (`vang-diarize.exe hear`) gives plain
//! lower-case words and hardly ever invents one. So its words are kept, and written the way Whisper writes them wherever the two
//! agree. The limits below were chosen on recordings with human transcripts (docs/CONTRACT.md, "Second hearing").

use super::glue::{Row, Word};
use super::numbers::{begins, goes_on, has_digits, numeral, said, says, sounds, MONEY};
use std::ops::Range;

/// A word of the Vietnamese recogniser: its start in seconds and the probability of its least sure token.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub start: f64,
    pub text: String,
    pub p: f32,
}

/// Words further apart than this are never the same word.
const BAND_S: f64 = 5.0;
/// A Whisper row with less than this share of its words heard by the other recogniser was made up.
const MADE_UP: f64 = 0.5;
/// How much surer Whisper must be for its word to replace a heard one.
const SURER: f32 = 0.4;
/// How sure Whisper must be of a word that cannot be Vietnamese (the recogniser only knows Vietnamese syllables).
const FOREIGN: f32 = 0.4;
/// A row Whisper is this sure of, with at least this share of words that cannot be Vietnamese, is in another language: the
/// recogniser cannot judge it, and its own words there mean nothing. Many English words look Vietnamese ("can", "me", "to"), so a
/// row it is very sure of needs fewer, as long as next to nothing of it was heard.
const OTHER_LANGUAGE: [(f32, f64); 2] = [(0.5, 0.4), (0.9, 0.25)];
const UNHEARD: f64 = 0.2;
/// Heard words this far from every word Whisper's writing replaces them with were said beside it, not instead of it.
const NEAR_S: f64 = 0.5;
/// Words only Whisper heard: at most this many together, and at least this sure.
const ADDED: (usize, f32) = (3, 0.8);
/// A pause that starts a new row among the words no Whisper row holds.
const PAUSE_S: f64 = 1.0;
/// At most this many such words join the row beside them.
const FEW: usize = 4;
/// Heard words at least this sure were said, however few they are.
const SURE: f32 = 0.9;
/// A row over this many seconds or words is cut at a pause.
const LONG: (f64, usize) = (12.0, 30);
/// One of these sounds with a pause on both sides, less sure than this, is a breath or a noise: in silence the recogniser writes
/// "ừm". Any other word stays and is marked: a "không" left out turns the sentence round.
const ALONE: f32 = 0.6;
const BREATH: [&str; 11] = ["ừm", "ừ", "ờ", "à", "ơ", "ờm", "ạ", "a", "á", "ồ", "ô"];
/// A joined word below this probability is marked as doubtful.
const DOUBT: f32 = 0.5;
/// The recogniser gives starts only: a word lasts to the next one, at most this long and at least the other.
const WORD_S: f64 = 0.4;
const LEAST_S: f64 = 0.02;

/// Without its tone mark, so that only the letters of a syllable are left.
pub(super) fn plain(c: char) -> char {
    const ROWS: [&str; 12] = [
        "aàáảãạ",
        "ăằắẳẵặ",
        "âầấẩẫậ",
        "eèéẻẽẹ",
        "êềếểễệ",
        "iìíỉĩị",
        "oòóỏõọ",
        "ôồốổỗộ",
        "ơờớởỡợ",
        "uùúủũụ",
        "ưừứửữự",
        "yỳýỷỹỵ",
    ];
    ROWS.iter().find(|r| r.contains(c)).and_then(|r| r.chars().next()).unwrap_or(c)
}

/// Whether a lower-case word has the shape of a Vietnamese syllable: initial, one to three vowels, final. `strict`: as Vietnamese is
/// written, with vowels that go together and the sharp or the heavy tone before a stop, so "mean" and "it" are not and "ít" is. A
/// single odd word of Whisper is more often misspelt than foreign ("lýa"), so only whole rows are judged that way.
fn syllable(word: &str, strict: bool) -> bool {
    const INITIALS: [&str; 28] = [
        "ngh", "ng", "nh", "gh", "gi", "kh", "ph", "th", "tr", "ch", "qu", "b", "c", "d", "đ", "g", "h", "k", "l", "m",
        "n", "p", "q", "r", "s", "t", "v", "x",
    ];
    const VOWELS: &str =
        " a ă â e ê i o ô ơ u ư y ai ao au ay âu ây eo êu ia iê iu oa oă oai oao oay oe oeo oi ôi ơi ua uâ uai \
                          uay uây uê ui uô uôi uơ uy uya uyê uyu ưa ưi ươ ươi ươu ưu yê yêu iêu ";
    const FINALS: [(&str, bool); 9] = [
        ("ng", false),
        ("nh", false),
        ("ch", true),
        ("c", true),
        ("m", false),
        ("n", false),
        ("p", true),
        ("t", true),
        ("", false),
    ];
    let stopped = !strict || word.contains(|c| "áắấéếíóốớúứýạặậẹệịọộợụựỵ".contains(c));
    let word: String = word.chars().map(plain).collect();
    let vowels = |s: &str| match strict {
        true => !s.is_empty() && VOWELS.contains(&format!(" {s} ")),
        false => (1..=3).contains(&s.chars().count()) && s.chars().all(|c| "aăâeêioôơuưy".contains(c)),
    };
    INITIALS.iter().chain([&""]).filter_map(|i| word.strip_prefix(i)).any(|rest| {
        let mut ends = FINALS.iter().filter(|(_, stop)| !stop || stopped);
        ends.any(|(end, _)| rest.strip_suffix(end).is_some_and(vowels))
    })
}

/// A word of one side as it sounds: the sound, the index of its token, the time of the token.
struct Sound {
    word: String,
    token: usize,
    at: f64,
}

/// A stretch of both sides that is the same, or differs.
#[derive(Debug, PartialEq)]
struct Span {
    same: bool,
    a: Range<usize>,
    b: Range<usize>,
}

/// The cheapest alignment of the two word lists, comparing only words at most `BAND_S` apart.
fn align(a: &[Sound], b: &[Sound]) -> Vec<Span> {
    let (n, m) = (a.len(), b.len());
    // Word times may step back a little between windows: the running latest time keeps the search ordered.
    let times: Vec<f64> = b
        .iter()
        .scan(f64::MIN, |t, s| {
            *t = t.max(s.at);
            Some(*t)
        })
        .collect();
    let upto = |t: f64| times.partition_point(|&x| x <= t);
    let mut band = vec![(0, upto(a.first().map_or(f64::MAX, |s| s.at) + BAND_S))];
    for s in a {
        let (low, high) = band[band.len() - 1];
        let first = times.partition_point(|&x| x < s.at - BAND_S);
        let first = first.min(high).max(low);
        band.push((first, upto(s.at + BAND_S).max(high)));
    }
    band[n].1 = m;
    const PAIR: u8 = 0;
    const ONLY_A: u8 = 1;
    const ONLY_B: u8 = 2;
    let (mut steps, mut above): (Vec<Vec<u8>>, Vec<f64>) = (Vec::with_capacity(n + 1), Vec::new());
    for i in 0..=n {
        let (low, high) = band[i];
        let (mut row, mut step) = (Vec::with_capacity(high - low + 1), Vec::with_capacity(high - low + 1));
        let up = |j: usize| -> Option<f64> {
            let (l, h) = band[i.checked_sub(1)?];
            (l..=h).contains(&j).then(|| above[j - l])
        };
        for j in low..=high {
            let mut best = if i == 0 && j == 0 { (0.0, PAIR) } else { (f64::INFINITY, PAIR) };
            if let Some(cost) = up(j).filter(|c| c + 1.0 < best.0) {
                best = (cost + 1.0, ONLY_A);
            }
            if let Some(cost) = row.last().filter(|&c| c + 1.0 < best.0) {
                best = (cost + 1.0, ONLY_B);
            }
            if let Some(cost) = j.checked_sub(1).and_then(up) {
                let (x, y) = (&a[i - 1], &b[j - 1]);
                let cost = cost + if x.word == y.word { 0.0 } else { 1.5 } + 0.01 * (x.at - y.at).abs();
                if cost <= best.0 {
                    best = (cost, PAIR);
                }
            }
            row.push(best.0);
            step.push(best.1);
        }
        above = row;
        steps.push(step);
    }
    let (mut i, mut j, mut spans) = (n, m, Vec::<Span>::new());
    while i > 0 || j > 0 {
        let step = steps[i][j - band[i].0];
        let (x, y) = (i - usize::from(step != ONLY_B), j - usize::from(step != ONLY_A));
        let same = step == PAIR && a[x].word == b[y].word;
        match spans.last_mut().filter(|s| s.same == same) {
            Some(s) => (s.a.start, s.b.start) = (x, y),
            None => spans.push(Span { same, a: x..i, b: y..j }),
        }
        (i, j) = (x, y);
    }
    spans.reverse();
    spans
}

/// A written word of Whisper and its row.
type Written = (usize, Word);

/// A written token in lower case without the marks around it.
fn inner(text: &str) -> String {
    text.trim_matches(|c: char| !c.is_alphanumeric() && c != '%').to_lowercase()
}

/// The alignment with every written word heard as a whole or not at all, and the written tokens that are part of a number heard
/// differently. A number is one thing, in one token ("15.000") or in several ("15 triệu"): when only a part of it agrees, or the
/// heard number goes on where the written one ends, the whole of it differs.
fn whole(spans: &[Span], a: &[Sound], b: &[Sound], heard: &[Heard], written: &[Written]) -> (Vec<Span>, Vec<bool>) {
    let mut pair: Vec<Option<usize>> = vec![None; b.len()];
    for s in spans.iter().filter(|s| s.same) {
        s.b.clone().zip(s.a.clone()).for_each(|(j, i)| pair[j] = Some(i));
    }
    let names: Vec<String> = written.iter().map(|(_, w)| inner(&w.text)).collect();
    let raw = |i: usize| heard[a[i].token].text.as_str();
    let mut number = vec![false; written.len()];
    // Words that sound alike here and are different numbers: "hai mươi năm" is not 25, "hai mươi lăm" not "20 năm", and "bảy mươi"
    // not "7, 10".
    for j in 0..b.len() {
        let Some(i) = pair[j] else { continue };
        let (name, inside) = (&names[b[j].token], j > 0 && b[j - 1].token == b[j].token);
        let differs = match raw(i) {
            "năm" => has_digits(name) && inside && b[j - 1].word == "mười" && i > 0 && a[i - 1].word == "mười",
            "lăm" | "nhăm" | "mốt" if has_digits(name) => !inside,
            "mươi" if has_digits(name) && !inside => {
                // "Năm 14" and "năm mươi bốn" are one sound: Whisper's writing stays, and is to be looked at.
                number[b[j].token] = true;
                j > 0 && pair[j - 1].is_some() && has_digits(&names[b[j - 1].token])
            }
            "lăm" | "nhăm" => name == "năm",
            _ => false,
        };
        if differs {
            pair[j] = None;
        }
    }
    // The written numbers beside each heard word before any number is taken apart. A word that begins a number and stands for one of
    // them does not go on with the number before it: of "12, 25, 48" only the last is wrong when 49 was heard.
    let mut stands_for = vec![0..0; a.len()];
    for s in spans {
        for i in s.a.clone() {
            stands_for[i] = if s.same { s.b.start + i - s.a.start..s.b.start + i - s.a.start + 1 } else { s.b.clone() };
        }
    }
    let together = |t: usize| {
        let ((row, x), (next, _)) = (&written[t], &written[t + 1]);
        row == next
            && x.text.ends_with(|c: char| c.is_alphanumeric() || c == '%')
            && goes_on(&names[t], &names[t + 1], false)
    };
    let more = |i: usize, k: usize, by_digit: bool| {
        a[k].at - a[i].at <= PAUSE_S && a[i].token != a[k].token && goes_on(raw(i), raw(k), by_digit)
    };
    loop {
        let (mut from, mut changed) = (0, false);
        while from < b.len() {
            let mut to = from + 1;
            while to < b.len() && (b[to].token == b[to - 1].token || together(b[to - 1].token)) {
                to += 1;
            }
            let unit = from..to;
            from = to;
            if unit.clone().all(|j| pair[j].is_none()) {
                continue;
            }
            let (first, last) = (b[unit.start].token, b[unit.end - 1].token);
            let all =
                unit.clone().all(|j| pair[j].is_some_and(|i| Some(i) == pair[unit.start].map(|i| i + j - unit.start)));
            let (i, k) = (pair[unit.start].unwrap_or(0), pair[unit.end - 1].unwrap_or(0));
            // Whether the heard word `i` beside this number, of which `second` is the later one, was not taken for another number.
            let free = |i: usize, second: usize| {
                let elsewhere = |j: usize| {
                    let t = b[j].token;
                    (t < first || t > last) && (has_digits(&names[t]) || numeral(&names[t]))
                };
                !pair.contains(&Some(i))
                    && !(begins(raw(second - 1), raw(second), a.get(second + 1).map_or("", |_| raw(second + 1)))
                        && stands_for[i].clone().any(elsewhere))
            };
            let digits = (first..=last).any(|t| has_digits(&names[t]));
            // Only a number read digit by digit goes on with any digit.
            let by_digit =
                digits && all && (i..=k).all(|i| begins("", raw(i), "") && raw(i) != "mười" && raw(i) != "hăm");
            let on = all
                && (i > 0 && more(i - 1, i, by_digit) && free(i - 1, i)
                    || k + 1 < a.len() && more(k, k + 1, by_digit) && free(k + 1, k + 1));
            if all && !on {
                continue;
            }
            pair[unit].fill(None);
            changed = true;
            if on || first < last || digits {
                number[first..=last].fill(true);
            }
        }
        // A heard word of two sounds ("hăm" is "hai mươi") is heard as a whole as well.
        for j in 0..b.len() {
            let Some(i) = pair[j] else { continue };
            let other = |k: Option<usize>, by: Option<usize>| {
                k.and_then(|k| a.get(k)).is_some_and(|s| s.token == a[i].token)
                    && by.and_then(|j| pair.get(j).copied().flatten()).is_none()
            };
            if other(i.checked_sub(1), j.checked_sub(1)) || other(Some(i + 1), Some(j + 1)) {
                (pair[j], changed) = (None, true);
            }
        }
        if !changed {
            break;
        }
    }
    let (mut out, mut at) = (Vec::<Span>::new(), (0, 0));
    for (j, i) in pair.iter().enumerate().filter_map(|(j, i)| Some((j, (*i)?))).chain([(b.len(), a.len())]) {
        if (i, j) != at {
            out.push(Span { same: false, a: at.0..i, b: at.1..j });
        }
        at = (i + 1, j + 1);
        match out.last_mut().filter(|s| s.same) {
            _ if j == b.len() => {}
            Some(s) => (s.a.end, s.b.end) = at,
            None => out.push(Span { same: true, a: i..i + 1, b: j..j + 1 }),
        }
    }
    (out, number)
}

/// The indices of the tokens of some sounds, each once.
fn tokens(sounds: &[Sound]) -> Vec<usize> {
    let mut out: Vec<usize> = sounds.iter().map(|s| s.token).collect();
    out.dedup();
    out
}

/// With a capital, unless it has one further on ("iPhone").
fn capital(word: &str) -> String {
    match word.char_indices().find(|(_, c)| c.is_alphanumeric()) {
        Some((i, c)) if !word.contains(char::is_uppercase) => {
            word[..i].chars().chain(c.to_uppercase()).chain(word[i + c.len_utf8()..].chars()).collect()
        }
        _ => word.into(),
    }
}

/// Whether a sentence ends with this word: not at "..." and not at "v.v.".
fn ends_sentence(word: &str) -> bool {
    let word = word.trim_end_matches(['"', '”', '’', '\'', ')', ']', '»']);
    word.ends_with(['.', '?', '!']) && !word[..word.len() - 1].contains('.')
}

/// Whether a mark around a written word may stand around the heard word in its place: a dash only when it stands free, and no sign
/// that is part of a number ("-5", "38°").
fn mark(c: char) -> bool {
    !c.is_alphanumeric() && says(c).is_empty() && !matches!(c, '/' | '#' | '*')
}

/// Heard words with the capitals and the marks around the written words they replace.
fn dress(heard: &[&Heard], written: &[&Word]) -> Vec<String> {
    let mut out: Vec<String> = heard.iter().map(|h| h.text.clone()).collect();
    let (n, m) = (out.len(), written.len());
    if n == 0 || m == 0 {
        return out;
    }
    // Word for word when there are as many, else only the first and the last one.
    let of =
        |i: usize| if n == m { [Some(i), Some(i)] } else { [(i == 0).then_some(0), (i + 1 == n).then_some(m - 1)] };
    for (i, word) in out.iter_mut().enumerate() {
        let [first, last] = of(i).map(|w| w.map(|w| written[w].text.trim()));
        if let Some(text) = first {
            if text.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_uppercase) {
                *word = capital(word);
            }
            let marks = &text[..text.len() - text.trim_start_matches(|c: char| !c.is_alphanumeric()).len()];
            let dash = marks.trim_end().ends_with(['-', '–', '—']) && marks.ends_with(' ');
            word.insert_str(0, &if dash { marks.into() } else { marks.trim_end().replace(|c| !mark(c), "") });
        }
        // No comma inside a heard number: "bảy mươi" for "7, 10".
        let inside = heard.get(i + 1).is_some_and(|next| goes_on(&heard[i].text, &next.text, false));
        if let Some(text) = last.filter(|_| !inside) {
            let marks = &text[text.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..];
            // A mark that stands free stays ("Hà Nội - Huế"); `once` removes it when it was said.
            let (near, free) = marks.split_at(marks.find(' ').unwrap_or(marks.len()));
            word.push_str(&near.replace(|c| !mark(c), ""));
            word.push_str(if free.contains(|c| c == '°' || c == '₫' || MONEY.contains(c)) { "" } else { free });
        }
    }
    out
}

fn mean(p: impl ExactSizeIterator<Item = f32>) -> f32 {
    let n = p.len().max(1) as f32;
    p.sum::<f32>() / n
}

/// The words of a row whose word times Whisper could not give (`words_fallback`), spread over its time.
fn evenly(row: &Row) -> Vec<Word> {
    let texts: Vec<&str> = row.text.split_whitespace().collect();
    let each = (row.end - row.start) / texts.len().max(1) as f64;
    let at = |i: usize| row.start + each * i as f64;
    let word =
        |(i, t): (usize, &&str)| Word { start: at(i), end: at(i + 1), text: format!(" {t}"), p: 0.6, doubt: false };
    texts.iter().enumerate().map(word).collect()
}

/// Whisper's tokens: "10" and "%" are one, as written, and a mark that stands alone ("Hà Nội - Huế") belongs to the word before it.
fn tokens_of(rows: &[Row], words: &[Vec<Word>]) -> Vec<Written> {
    let mut out: Vec<Written> = Vec::new();
    for (row, words) in words.iter().enumerate() {
        let spread;
        let words = if words.is_empty() && !rows[row].text.trim().is_empty() {
            spread = evenly(&rows[row]);
            &spread
        } else {
            words
        };
        let (from, mut opening) = (out.len(), String::new());
        for w in words.iter().filter(|w| !w.text.trim().is_empty()) {
            let mark = !w.text.contains(|c: char| c.is_alphanumeric() || c == '%' || c == '&');
            let joins = mark || !w.text.starts_with(char::is_whitespace);
            // "$" belongs to the number behind it, unless it stands behind one.
            let money = mark && w.text.trim().chars().all(|c| MONEY.contains(c));
            let last = out[from..].last_mut();
            match last.filter(|(_, l)| joins && !(money && !l.text.ends_with(|c: char| c.is_ascii_digit()))) {
                Some((_, last)) => {
                    last.text.push_str(&w.text);
                    (last.end, last.p) = (w.end, last.p.min(w.p));
                }
                None if mark => opening = format!("{} ", w.text.trim()),
                None => {
                    let text = format!("{}{}", std::mem::take(&mut opening), w.text.trim());
                    out.push((row, Word { text, ..w.clone() }));
                }
            }
        }
    }
    out
}

/// A word of the joined text and the Whisper row it belongs to. `heard`: it stands at the time the recogniser gave.
struct Joined {
    row: Option<usize>,
    word: Word,
    heard: bool,
}

/// The joined transcript: rows, and the words of each. `words` are Whisper's, one list for each of `rows`.
pub fn join(
    heard: &[Heard],
    rows: &[Row],
    words: &[Vec<Word>],
    spell: &dyn Fn(&str) -> String,
) -> (Vec<Row>, Vec<Vec<Word>>) {
    let written = tokens_of(rows, words);
    let list = |token: usize, words: Vec<String>, at: f64| words.into_iter().map(move |word| Sound { word, token, at });
    let a: Vec<Sound> = heard.iter().enumerate().flat_map(|(i, h)| list(i, sounds(&h.text, spell), h.start)).collect();
    // A number sounds the way it was heard, if that is a way to say it.
    let names: Vec<(&str, &str)> = a.iter().map(|s| (heard[s.token].text.as_str(), s.word.as_str())).collect();
    let digits = |t: Option<usize>| {
        t.and_then(|t| written.get(t)).is_some_and(|(_, w)| !inner(&w.text).contains(|c: char| !c.is_ascii_digit()))
    };
    let sound = |t: usize| -> Vec<Sound> {
        let w = &written[t].1;
        let near = a.partition_point(|s| s.at < w.start - BAND_S)..a.partition_point(|s| s.at <= w.start + BAND_S);
        let row_of_digits = digits(t.checked_sub(1)) || digits(Some(t + 1));
        let ways: Vec<Range<usize>> = near
            .filter(|_| has_digits(&w.text))
            .filter_map(|i| Some(i..i + said(&w.text, &names[i..], row_of_digits)?))
            .collect();
        let nearest =
            ways.iter().min_by(|x, y| (a[x.start].at - w.start).abs().total_cmp(&(a[y.start].at - w.start).abs()));
        // "một trăm hai mươi" rather than its end, "trăm hai mươi", however late Whisper's time is. A number takes the times of the
        // heard words: read digit by digit it may last longer than the alignment looks around.
        match nearest.and_then(|n| ways.iter().filter(|w| w.end == n.end).min_by_key(|w| w.start)) {
            Some(way) => a[way.clone()].iter().map(|s| Sound { word: s.word.clone(), token: t, at: s.at }).collect(),
            None => list(t, sounds(&w.text, spell), w.start).collect(),
        }
    };
    let b: Vec<Sound> = (0..written.len()).flat_map(sound).collect();
    let spans = align(&a, &b);

    #[derive(Clone, Default)]
    struct Counts {
        all: usize,
        both: usize,
        foreign: usize,
        sure: f32,
    }
    let mut counts = vec![Counts::default(); rows.len()];
    for s in &b {
        let (row, word) = &written[s.token];
        let c = &mut counts[*row];
        c.all += 1;
        c.foreign += usize::from(!syllable(&s.word, true));
        c.sure += word.p;
    }
    spans.iter().filter(|s| s.same).flat_map(|s| &b[s.b.clone()]).for_each(|s| counts[written[s.token].0].both += 1);
    let share = |part: usize, c: &Counts| part as f64 / c.all.max(1) as f64;
    let other: Vec<bool> = counts
        .iter()
        .map(|c| {
            let [usual, sure] =
                OTHER_LANGUAGE.map(|(p, part)| share(c.foreign, c) >= part && c.sure / c.all as f32 >= p);
            usual || sure && share(c.both, c) < UNHEARD
        })
        .collect();
    let real: Vec<bool> =
        counts.iter().zip(&other).map(|(c, &other)| other || c.all > 0 && share(c.both, c) >= MADE_UP).collect();
    let (spans, disputed) = whole(&spans, &a, &b, heard, &written);

    let end = |i: usize| {
        let h = &heard[i];
        heard.get(i + 1).map_or(h.start + WORD_S, |next| next.start.clamp(h.start + LEAST_S, h.start + WORD_S))
    };
    let as_heard = |i: usize, text: String, row: Option<usize>| {
        let (start, p) = (heard[i].start, heard[i].p);
        Joined { row, word: Word { start, end: end(i), text, p, doubt: p < DOUBT }, heard: true }
    };
    let as_written = |t: usize, p: f32| {
        let (row, w) = &written[t];
        Joined { row: Some(*row), word: Word { p, doubt: p < DOUBT, ..w.clone() }, heard: false }
    };
    let foreign = |t: &usize| !sounds(&written[*t].1.text, spell).iter().all(|s| syllable(s, false));
    let mut out: Vec<Joined> = Vec::new();
    for span in &spans {
        let (mine, theirs) = (tokens(&a[span.a.clone()]), tokens(&b[span.b.clone()]));
        if span.same {
            let mut next = span.a.start; // the first sound not written yet
            for &t in &theirs {
                // The heard words behind this token.
                let n = b[span.b.clone()].iter().filter(|s| s.token == t).count();
                let of = tokens(&a[next..next + n]);
                let again = next > span.a.start && a[next - 1].token == of[0]; // "hăm" for "hai mươi"
                next += n;
                if real[written[t].0] {
                    let mut word =
                        as_written(t, of.iter().map(|&i| heard[i].p).fold(1.0, f32::min).max(written[t].1.p));
                    if (word.word.start - heard[of[0]].start).abs() > NEAR_S {
                        (word.word.start, word.word.end) = (heard[of[0]].start, end(of[of.len() - 1]));
                    }
                    word.word.doubt |= disputed[t];
                    out.push(Joined { heard: true, ..word });
                } else {
                    out.extend(of.iter().skip(usize::from(again)).map(|&i| as_heard(i, heard[i].text.clone(), None)));
                }
            }
            continue;
        }
        let first = out.len();
        let has_number = |w: &str| has_digits(w) || numeral(w);
        let number = theirs.iter().any(|&t| disputed[t] || has_digits(&written[t].1.text))
            || mine.iter().any(|&i| numeral(&heard[i].text))
                && theirs.iter().any(|&t| numeral(&inner(&written[t].1.text)));
        // Numbers among the heard words here ("không" alone is "no").
        let counted = |i: usize| numeral(&heard[i].text);
        let mut runs: Vec<Vec<usize>> = Vec::new();
        for &i in mine.iter().filter(|&&i| counted(i)) {
            match runs.last_mut().filter(|r| r[r.len() - 1] + 1 == i) {
                Some(run) => run.push(i),
                None => runs.push(vec![i]),
            }
        }
        runs.retain(|r| r.iter().any(|&i| begins("", &heard[i].text, "") && heard[i].text != "không"));
        let strange = theirs.iter().any(|&t| {
            let (row, word) = &written[t];
            share(counts[*row].foreign, &counts[*row]) >= OTHER_LANGUAGE[1].1 && word.p > FOREIGN
        });
        let theirs: Vec<usize> = theirs.into_iter().filter(|&t| real[written[t].0]).collect();
        let them: Vec<&Word> = theirs.iter().map(|&t| &written[t].1).collect();
        let (pa, pb) = (mean(mine.iter().map(|&i| heard[i].p)), mean(them.iter().map(|w| w.p)));
        let take = match (mine.len(), them.len()) {
            (_, 0) => false,
            _ if theirs.iter().all(|&t| other[written[t].0]) => true,
            (0, n) => n <= ADDED.0 && (pb > ADDED.1 || number),
            // A number in the place of other words is Whisper's guess ("100 trong những" for "một trong những").
            (m, n) => n <= m + 1 && (pb > pa + SURER && !number || pb > FOREIGN && theirs.iter().any(foreign)),
        };
        // Foreign words with a number beside them: "hai mươi ai phôn" is "hai mươi iPhone". The number is never Whisper's alone.
        let is_number = |t: usize| has_digits(&written[t].1.text) || numeral(&inner(&written[t].1.text));
        let in_words = |t: usize| {
            let name = inner(&written[t].1.text);
            let of = name.trim_start_matches(|c: char| !c.is_ascii_digit());
            let want = if of.is_empty() { vec![name.clone()] } else { sounds(of, spell) };
            // All that was heard of a number, not its beginning: "hai mươi ai phôn" is not "2 iPhone".
            runs.iter().any(|r| a[span.a.clone()].iter().filter(|s| r.contains(&s.token)).map(|s| &s.word).eq(&want))
        };
        // What was heard while Whisper wrote nothing was said as well: a whole sentence can lie between two English ones. A few such
        // words are only the foreign ones, heard at another moment, unless they are sure.
        let apart = |i: usize| {
            let at = heard[i].start;
            them.iter().all(|w| at < w.start - NEAR_S || at > w.end + NEAR_S)
        };
        let mut beside: Vec<usize> = mine.iter().copied().filter(|&i| apart(i)).collect();
        if beside.len() <= FEW && (beside.is_empty() || mean(beside.iter().map(|&i| heard[i].p)) < SURE) {
            beside.clear();
        }
        // A row that is foreign all through has no Vietnamese numbers, only sounds like them.
        let all_foreign =
            |t: usize| other[written[t].0] && share(counts[written[t].0].both, &counts[written[t].0]) < UNHEARD;
        let mixed = take && !runs.is_empty() && !theirs.iter().all(|&t| all_foreign(t));
        let agreed =
            mixed && theirs.iter().any(|&t| is_number(t)) && theirs.iter().all(|&t| !is_number(t) || in_words(t));
        let words: Vec<usize> = theirs.iter().copied().filter(|&t| !is_number(t)).collect();
        if mixed && !agreed && !words.is_empty() {
            let (mut left, end_of_mine) = (words.iter().peekable(), mine.last());
            let kept: Vec<usize> =
                mine.iter().copied().filter(|i| beside.contains(i) || runs.iter().flatten().any(|r| r == i)).collect();
            for run in kept.chunk_by(|a, b| a + 1 == *b) {
                // At an end of the stretch it stays there; inside it, its first word says where it stands.
                let all = run.last() == end_of_mine && run.first() != mine.first();
                while let Some(&&t) = left
                    .peek()
                    .filter(|&&&t| run.first() != mine.first() && (all || written[t].1.start < heard[run[0]].start))
                {
                    out.push(as_written(t, written[t].1.p));
                    left.next();
                }
                out.extend(
                    run.iter().map(|&i| as_heard(i, heard[i].text.clone(), words.first().map(|&t| written[t].0))),
                );
            }
            out.extend(left.map(|&t| as_written(t, written[t].1.p)));
        } else if take && (agreed || !mixed) {
            out.extend(theirs.iter().map(|&t| as_written(t, written[t].1.p)));
            out.extend(beside.into_iter().map(|i| as_heard(i, heard[i].text.clone(), None)));
            out[first..].sort_by(|a, b| a.word.start.total_cmp(&b.word.start));
        } else {
            let texts = dress(&mine.iter().map(|&i| &heard[i]).collect::<Vec<_>>(), &them);
            for (n, (&i, text)) in mine.iter().zip(texts).enumerate() {
                let row = theirs.get(n).or(theirs.last()).map(|&t| written[t].0);
                out.push(as_heard(i, text, row));
            }
            // Whisper wrote something else there that the recogniser cannot know.
            out[first..].iter_mut().filter(|j| strange && j.word.p < SURE).for_each(|j| j.word.doubt = true);
        }
        // Only one side has a number, in a row that is real.
        let inside = |i: usize| {
            let at = heard[i].start;
            rows.iter().zip(&real).any(|(r, &real)| real && at > r.start - NEAR_S && at < r.end + NEAR_S)
        };
        let alone =
            !runs.is_empty() && !theirs.iter().any(|&t| is_number(t)) && runs.iter().flatten().any(|&i| inside(i));
        // Two numbers were understood: whichever is written, it is to be looked at.
        if (number || alone) && !agreed {
            let some = out[first..].iter().any(|j| has_number(&inner(&j.word.text)));
            for j in &mut out[first..] {
                j.word.doubt |= !some || has_number(&inner(&j.word.text));
            }
        }
    }
    in_order(&mut out);
    once(&mut out);
    into_rows(out, rows)
}

/// A sign and the word that says it are one: "2 + cộng 3" is "2 cộng 3", "$5 tỷ đô la" is "5 tỷ đô la".
fn once(words: &mut [Joined]) {
    for i in 0..words.len() {
        let word = |k: usize| words.get(k).map_or(String::new(), |j| inner(&j.word.text));
        let said = |c: char, k: usize| says(c).contains(&word(k).as_str());
        let text = words[i].word.text.trim();
        let (first, last) = (text.chars().next().unwrap_or(' '), text.chars().last().unwrap_or(' '));
        let rest = (i + 1..words.len()).take_while(|&k| k == i + 1 || numeral(&word(k - 1))).any(|k| said(first, k));
        let opening =
            !says(first).is_empty() && (said(first, i) || i > 0 && said(first, i - 1) || MONEY.contains(first) && rest);
        let closing = !says(last).is_empty() && text.chars().count() > 1 && said(last, i + 1);
        let text = if opening { text[first.len_utf8()..].trim_start() } else { text };
        let text = if closing { text[..text.len() - last.len_utf8()].trim_end() } else { text };
        words[i].word.text = text.to_string();
    }
}

/// Every word after the one before it. The recogniser's times hold: Whisper's may be seconds off.
fn in_order(words: &mut [Joined]) {
    let ms = |t: f64| (t * 1000.0).round() / 1000.0;
    let mut next = f64::MAX;
    for j in words.iter_mut().rev() {
        j.word.start = j.word.start.min(next);
        next = if j.heard { j.word.start } else { next };
    }
    let mut from = 0.0;
    for j in words.iter_mut() {
        j.word.start = ms(j.word.start.max(from));
        from = j.word.start + LEAST_S;
    }
    for i in 0..words.len() {
        let least = words[i].word.start + LEAST_S;
        let most = words.get(i + 1).map_or(f64::MAX, |next| next.word.start).max(least);
        words[i].word.end = ms(words[i].word.end.clamp(least, most));
    }
}

/// The pieces of a row that is too long, cut where the speaker paused, best after a sentence.
fn cut(words: &[Joined]) -> Vec<Range<usize>> {
    let (mut out, mut todo) = (Vec::new(), Vec::new());
    todo.push(0..words.len());
    while let Some(part) = todo.pop() {
        let n = part.len();
        if n < 2 || n <= LONG.1 && words[part.end - 1].word.end - words[part.start].word.start <= LONG.0 {
            out.push(part);
            continue;
        }
        let pause = |&k: &usize| {
            let before = &words[k - 1].word;
            let mark = match before.text.chars().last() {
                _ if ends_sentence(&before.text) => 1.0,
                Some(',' | ';' | ':') => 0.3,
                _ => 0.0,
            };
            words[k].word.start - before.end + mark
        };
        let edge = (n / 4).max(1);
        let at = (part.start + edge..=part.end - edge).max_by(|a, b| pause(a).total_cmp(&pause(b))).expect("two words");
        todo.extend([at..part.end, part.start..at]);
    }
    out
}

/// Words no Whisper row holds join the row they sit in, or the one beside them when few; the others become rows, cut at pauses.
fn into_rows(mut words: Vec<Joined>, rows: &[Row]) -> (Vec<Row>, Vec<Vec<Word>>) {
    let n = words.len();
    let mut owner: Vec<Option<usize>> = words.iter().map(|w| w.row).collect();
    let (mut i, mut new) = (0, rows.len());
    while i < n {
        if owner[i].is_some() {
            i += 1;
            continue;
        }
        let stop = (i..n).find(|&k| owner[k].is_some()).unwrap_or(n);
        let (before, after) = (i.checked_sub(1).and_then(|k| owner[k]), owner.get(stop).copied().flatten());
        let first = i;
        while i < stop {
            let cut = (i + 1..stop).find(|&k| words[k].word.start - words[k - 1].word.start > PAUSE_S).unwrap_or(stop);
            let few = cut - i <= FEW;
            let apart = |a: usize, b: usize| words[b].word.start - words[a].word.start > PAUSE_S;
            let alone = cut == i + 1 && (i == 0 || apart(i - 1, i)) && (cut == n || apart(i, cut));
            if alone && words[i].word.p < ALONE {
                if BREATH.contains(&words[i].word.text.as_str()) {
                    i = cut; // stays without a row, which leaves it out
                    continue;
                }
                words[i].word.doubt = true;
            }
            let row = match (before, after) {
                (Some(r), Some(s)) if r == s => r,
                (Some(r), _) if i == first && few && words[i].word.start <= rows[r].end + 0.3 => r,
                (_, Some(r)) if cut == stop && few && words[cut - 1].word.start >= rows[r].start - 0.6 => r,
                _ => {
                    new += 1;
                    new - 1
                }
            };
            owner[i..cut].fill(Some(row));
            i = cut;
        }
    }
    let mut kept: Vec<(usize, Joined)> = owner.into_iter().zip(words).filter_map(|(r, w)| Some((r?, w))).collect();
    let (mut out, mut lists) = (Vec::<Row>::new(), Vec::<Vec<Word>>::new());
    let mut opened = vec![false; new];
    let mut before = None::<(String, f64)>; // the last word and its end
    while !kept.is_empty() {
        let row = kept[0].0;
        let rest = kept.split_off(kept.iter().position(|k| k.0 != row).unwrap_or(kept.len()));
        let mut line: Vec<Joined> = std::mem::replace(&mut kept, rest).into_iter().map(|k| k.1).collect();
        let pieces = cut(&line);
        let again = kept.iter().any(|k| k.0 == row);
        for (n, piece) in pieces.iter().enumerate() {
            let (first, last) = (line[0].word.start, line[piece.len() - 1].word.end);
            // Whisper's times of the whole row, as far as they leave the words of the rows beside it alone.
            let whole = rows.get(row).filter(|_| !opened[row]);
            opened[row] = true;
            let start = whole.map_or(first, |r| r.start.min(first)).max(before.as_ref().map_or(0.0, |b| b.1));
            let end = rows.get(row).filter(|_| n + 1 == pieces.len() && !again).map_or(last, |r| r.end.max(last));
            if let Some(above) = out.last_mut() {
                above.end = above.end.min(start);
            }
            let mut list = Vec::new();
            for (k, Joined { mut word, .. }) in line.drain(..piece.len()).enumerate() {
                let sentence = before.as_ref().is_some_and(|b| ends_sentence(&b.0));
                if sentence || k + n == 0 && row >= rows.len() {
                    word.text = capital(&word.text);
                }
                before = Some((word.text.clone(), word.end));
                word.text.insert(0, ' ');
                list.push(word);
            }
            let text = list.iter().map(|w| w.text.as_str()).collect::<String>().trim_start().to_string();
            out.push(Row { start, end, text });
            lists.push(list);
        }
    }
    (out, lists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn heard(text: &str, from: f64) -> Vec<Heard> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Heard { start: from + 0.3 * i as f64, text: w.into(), p: 0.9 })
            .collect()
    }

    /// A Whisper row of one word each 0.3 s, all of probability `p`.
    fn row(text: &str, from: f64, p: f32) -> (Row, Vec<Word>) {
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| {
                let start = from + 0.3 * i as f64;
                Word { start, end: start + 0.3, text: format!(" {w}"), p, doubt: false }
            })
            .collect();
        (Row { start: from, end: words[words.len() - 1].end, text: text.into() }, words)
    }

    fn joined(heard: &[Heard], rows: &[(Row, Vec<Word>)]) -> (Vec<Row>, Vec<Vec<Word>>) {
        let normalizer = sea_g2p_rs::lang::vi::Normalizer::new("vi", None);
        let (rows, words): (Vec<Row>, Vec<Vec<Word>>) = rows.iter().cloned().unzip();
        let (rows, words) = join(heard, &rows, &words, &|t| normalizer.normalize(t, false));
        check_rows(&rows, &words);
        (rows, words)
    }

    /// What holds for every transcript: rows follow each other, each holds its words, and no row is too long.
    fn check_rows(rows: &[Row], words: &[Vec<Word>]) {
        assert_eq!(rows.len(), words.len());
        let mut before = 0.0;
        for (row, words) in rows.iter().zip(words) {
            assert!(row.start >= before && row.end > row.start, "{row:?} after {before}");
            before = row.start;
            for w in words {
                assert!(w.start >= before && w.end > w.start && w.end <= row.end, "{w:?} in {row:?}");
                before = w.end;
            }
            before = row.end;
            assert_eq!(row.text, words.iter().map(|w| w.text.as_str()).collect::<String>().trim_start());
            assert!(words.len() <= LONG.1 && words[words.len() - 1].end - words[0].start <= LONG.0, "{row:?}");
        }
    }

    /// The doubtful words of a joined transcript.
    fn marked(words: &[Vec<Word>]) -> Vec<String> {
        super::super::diarize::doubts(words.iter().flatten())
    }

    fn texts(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn heard_words_keep_whispers_writing() {
        let h = heard("tôi trả hai mươi tư phần trăm tiền nhà ở hà nội", 0.0);
        let (rows, words) = joined(&h, &[row("Tôi trả 24% tiền, nhà ở Hà Lội.", 0.0, 0.8)]);
        assert_eq!(texts(&rows), ["Tôi trả 24% tiền, nhà ở Hà Nội."]);
        assert_eq!(rows[0].start, 0.0);
        assert!(words[0].iter().all(|w| w.text.starts_with(' ') && !w.doubt));
    }

    #[test]
    fn a_number_is_heard_as_a_whole_or_not_at_all() {
        for (said, written, want, doubt) in [
            (
                "lớp này có ba mươi lăm học sinh",
                "Lớp này có 25 học sinh.",
                "Lớp này có ba mươi lăm học sinh.",
                "ba mươi lăm",
            ),
            ("giá là mười lăm triệu đồng", "Giá là 15.000 đồng", "Giá là mười lăm triệu đồng", "mười lăm triệu"),
            (
                "tổng cộng một trăm hai mươi ba triệu",
                "Tổng cộng 153 triệu",
                "Tổng cộng một trăm hai mươi ba triệu",
                "một trăm hai mươi ba triệu",
            ),
            (
                "tăng ba phẩy năm phần trăm so với",
                "Tăng 2,5% so với",
                "Tăng ba phẩy năm phần trăm so với",
                "ba phẩy năm phần trăm",
            ),
            ("ngày hai mươi tháng mười một năm nay", "Ngày 20/11 năm nay.", "Ngày 20/11 năm nay.", ""),
            (
                "đây là một trong những bài hay",
                "Đây là 100 trong những bài hay",
                "Đây là một trong những bài hay",
                "một",
            ),
            ("tôi tin trăm phần trăm vào anh", "Tôi tin 100% vào anh", "Tôi tin 100% vào anh", ""),
            ("năm hai nghìn không trăm hăm ba ở huế", "Năm 2023, ở Huế", "Năm 2023, ở Huế", ""),
            ("sinh năm một chín chín tám ở huế", "Sinh năm 1998 ở Huế", "Sinh năm 1998 ở Huế", ""),
            ("gọi số không chín một hai ba bốn năm nhé", "Gọi số 0912 345 nhé", "Gọi số 0912 345 nhé", ""),
            ("cháu nó mười lăm tuổi rồi", "Cháu nó 5 tuổi rồi", "Cháu nó mười lăm tuổi rồi", "mười lăm"),
            ("phải trả hai trăm nghìn đồng", "Phải trả 2 nghìn đồng", "Phải trả hai trăm nghìn đồng", "hai trăm nghìn"),
            (
                "phải trả ba trăm nghìn đồng",
                "Phải trả hai trăm nghìn đồng",
                "Phải trả ba trăm nghìn đồng",
                "ba trăm nghìn",
            ),
            ("chờ hai mươi năm rồi", "Chờ 20 năm rồi", "Chờ 20 năm rồi", ""),
        ] {
            for p in [0.3, 0.99] {
                let mut h = heard(said, 0.0);
                h.iter_mut().for_each(|h| h.p = 0.55);
                let (rows, words) = joined(&h, &[row(written, 0.0, p)]);
                assert_eq!(texts(&rows), [want], "{said} / {written}");
                assert_eq!(marked(&words).join(" "), doubt, "{said} / {written}");
            }
        }
        // Only Whisper has the number: written, and to be looked at.
        let (rows, words) = joined(&heard("giá là đồng", 0.0), &[row("Giá là 50 đồng", 0.0, 0.9)]);
        assert_eq!((texts(&rows), marked(&words).join(" ").as_str()), (vec!["Giá là 50 đồng"], "50"));
    }

    /// Joins each pair at 0.3 s a word and lists the ones that do not come out as wanted: heard, written, wanted, marked words.
    fn check_pairs(pairs: &[(&str, &str, &str, &str)]) {
        let mut wrong = Vec::new();
        for &(said, written, want, doubt) in pairs {
            let (rows, words) = joined(&heard(said, 0.0), &[row(written, 0.0, 0.8)]);
            let got = (texts(&rows).join(" / "), marked(&words).join(" "));
            if got != (want.to_string(), doubt.to_string()) {
                wrong.push(format!("{said} | {written}\n   want {want} [{doubt}]\n   got  {} [{}]", got.0, got.1));
            }
        }
        assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), pairs.len(), wrong.join("\n"));
    }

    #[test]
    fn a_sign_or_a_currency_is_written_once() {
        check_pairs(&[
            // Money.
            ("nó giá năm mươi đô la thôi", "Nó giá $50 thôi", "Nó giá $50 thôi", ""),
            ("nó giá năm mươi đô thôi", "Nó giá $50 thôi", "Nó giá $50 thôi", ""),
            ("nó giá năm mươi thôi", "Nó giá $50 thôi", "Nó giá $50 thôi", ""),
            ("nó giá năm mươi đô la thôi", "Nó giá 50$ thôi", "Nó giá 50$ thôi", ""),
            ("nó giá năm mươi đô la thôi", "Nó giá 50 $ thôi", "Nó giá 50 $ thôi", ""),
            ("nó giá năm mươi đô la thôi", "Nó giá $ 50 thôi", "Nó giá $ 50 thôi", ""),
            ("nó giá năm mươi đô la thôi", "Nó giá $50 đô la thôi", "Nó giá $50 thôi", ""),
            ("nó giá sáu mươi đô la thôi", "Nó giá $50 thôi", "Nó giá sáu mươi đô la thôi", "sáu mươi"),
            ("nó lãi năm tỷ đô la rồi", "Nó lãi $5 tỷ rồi", "Nó lãi 5 tỷ đô la rồi", ""),
            ("nó giá mười lăm nghìn đồng thôi", "Nó giá 15.000₫ thôi", "Nó giá 15.000₫ thôi", ""),
            ("nó giá mười lăm nghìn đồng thôi", "Nó giá 15.000 đ thôi", "Nó giá 15.000 đ thôi", ""),
            ("nó giá hai mươi euro thôi", "Nó giá €20 thôi", "Nó giá €20 thôi", ""),
            ("nó giá hai mươi ơ rô thôi", "Nó giá 20€ thôi", "Nó giá 20€ thôi", ""),
            // Minus and plus before a number.
            ("trời lạnh âm năm độ nhé", "Trời lạnh -5 độ nhé", "Trời lạnh -5 độ nhé", ""),
            ("trời lạnh trừ năm độ nhé", "Trời lạnh -5 độ nhé", "Trời lạnh -5 độ nhé", ""),
            ("trời lạnh âm năm độ nhé", "Trời lạnh −5°C nhé", "Trời lạnh −5°C nhé", ""),
            ("trời lạnh năm độ nhé", "Trời lạnh -5 độ nhé", "Trời lạnh năm độ nhé", "năm"),
            ("trời lạnh âm sáu độ nhé", "Trời lạnh -5 độ nhé", "Trời lạnh âm sáu độ nhé", "sáu"),
            ("kết quả là trừ hai nhé", "Kết quả là -2 nhé", "Kết quả là -2 nhé", ""),
            ("kết quả là âm hai nhé", "Kết quả là âm 2 nhé", "Kết quả là âm 2 nhé", ""),
            ("gọi số cộng tám mươi tư nhé", "Gọi số +84 nhé", "Gọi số +84 nhé", ""),
            ("gọi số tám mươi tư nhé", "Gọi số +84 nhé", "Gọi số +84 nhé", ""),
            ("gọi số cộng tám mươi lăm nhé", "Gọi số +84 nhé", "Gọi số cộng tám mươi lăm nhé", "tám mươi lăm"),
            // Signs between numbers.
            ("hai cộng ba bằng năm", "2 + 3 = 5", "2 cộng 3 bằng 5", ""),
            ("hai cộng ba bằng năm", "2+3=5", "2+3=5", ""),
            ("hai cộng ba bằng sáu", "2 + 3 = 5", "2 cộng 3 bằng sáu", "sáu"),
            ("mười trừ ba còn bảy", "10 - 3 còn 7", "10 trừ 3 còn 7", ""),
            ("ba nhân bốn là mười hai", "3 × 4 là 12", "3 nhân 4 là 12", ""),
            ("từ năm đến mười người", "Từ 5 - 10 người", "Từ 5 đến 10 người", ""),
            ("từ năm đến mười người", "Từ 5-10 người", "Từ 5-10 người", ""),
            ("từ năm tới mười người", "Từ 5 – 10 người", "Từ 5 tới 10 người", ""),
            ("từ năm đến mười người", "Từ 5 đến 10 người", "Từ 5 đến 10 người", ""),
            ("từ năm đến mười hai người", "Từ 5 - 10 người", "Từ 5 đến mười hai người", "mười hai"),
            ("nhà có năm mười người", "Nhà có 5-10 người", "Nhà có 5-10 người", ""),
            // Degrees and percentages.
            ("sốt ba mươi tám độ rồi", "Sốt 38° rồi", "Sốt 38° rồi", ""),
            ("sốt ba mươi tám độ rồi", "Sốt 38 ° rồi", "Sốt 38 ° rồi", ""),
            ("sốt ba mươi tám độ rồi", "Sốt 38° độ rồi", "Sốt 38° rồi", ""),
            ("sốt ba mươi tám độ xê rồi", "Sốt 38°C rồi", "Sốt 38°C rồi", ""),
            ("sốt ba mươi tám độ rồi", "Sốt 39° rồi", "Sốt ba mươi tám độ rồi", "ba mươi tám"),
            ("giảm mười phần trăm rồi", "Giảm 10% rồi", "Giảm 10% rồi", ""),
            ("giảm mười phần trăm rồi", "Giảm 10 % rồi", "Giảm 10 % rồi", ""),
            ("giảm mười hai phần trăm rồi", "Giảm 10% rồi", "Giảm mười hai phần trăm rồi", "mười hai phần trăm"),
            // Marks that say nothing stay.
            ("đường hà nội huế dài lắm", "Đường Hà Nội - Huế dài lắm", "Đường Hà Nội - Huế dài lắm", ""),
            ("đường hà nội đến huế dài lắm", "Đường Hà Nội - Huế dài lắm", "Đường Hà Nội đến Huế dài lắm", ""),
            ("năm quả táo nhé", "- 5 quả táo nhé", "- 5 quả táo nhé", ""),
            ("mẹ và con đi chợ", "Mẹ & con đi chợ", "Mẹ & con đi chợ", ""),
            ("anh ấy ba mươi lăm tuổi", "Anh ấy \"25\" tuổi", "Anh ấy \"ba mươi lăm\" tuổi", "ba mươi lăm"),
        ]);
    }

    #[test]
    fn a_wrong_number_leaves_the_numbers_beside_it_alone() {
        check_pairs(&[
            (
                "các số mười hai hai mươi lăm ba mươi bảy bốn mươi chín",
                "Các số 12, 25, 37, 48",
                "Các số 12, 25, 37, bốn mươi chín",
                "bốn mươi chín",
            ),
            (
                "năm hai nghìn không trăm hai mươi ba hai nghìn không trăm hai mươi tư",
                "Năm 2023, 2025",
                "Năm 2023, hai nghìn không trăm hai mươi tư",
                "hai nghìn không trăm hai mươi tư",
            ),
            (
                "giá mười lăm hai mươi ba mươi sáu nghìn",
                "Giá 15, 20, 35 nghìn",
                "Giá 15, 20, ba mươi sáu nghìn",
                "ba mươi sáu nghìn",
            ),
            ("đếm một hai ba", "Đếm 1, 2, 4", "Đếm 1, 2, ba", "ba"),
            // The heard number is one, and only seems to begin with the written one.
            ("còn hai mươi bốn người", "Còn 20, 3 người", "Còn hai mươi bốn người", "hai mươi bốn"),
            ("còn bảy mươi người", "Còn 7, 10 người", "Còn bảy mươi người", "bảy mươi"),
        ]);
    }

    #[test]
    fn a_heard_number_beside_a_foreign_word_stays_whole_and_is_marked() {
        for p in [0.6, 0.95] {
            for (said, written, want, doubt) in [
                ("tôi mua hai mươi ai phôn", "Tôi mua iPhone", "Tôi mua hai mươi iPhone", "hai mươi"),
                ("tôi mua hai mươi ai phôn", "Tôi mua 2 iPhone", "Tôi mua hai mươi iPhone", "hai mươi"),
                ("mở cho tôi ba mươi phai éc xeo", "Mở cho tôi file Excel", "Mở cho tôi ba mươi file Excel", "ba mươi"),
                ("tôi mua ai phôn mười sáu", "Tôi mua iPhone", "Tôi mua iPhone mười sáu", "mười sáu"),
                ("tiêm vắc xin cô vít mười chín", "Tiêm vắc xin Covid-19", "Tiêm vắc xin Covid-19", ""),
                ("tôi mua ai phôn nhé", "Tôi mua iPhone nhé", "Tôi mua iPhone nhé", ""),
            ] {
                let mut h = heard(said, 0.0);
                h.iter_mut().for_each(|h| h.p = p);
                // Whisper's last word lasts as long as it was heard.
                let (mut whisper, mut words) = row(written, 0.0, 0.97);
                whisper.end = h[h.len() - 1].start + 0.3;
                words.last_mut().unwrap().end = whisper.end;
                let (rows, words) = joined(&h, &[(whisper, words)]);
                assert_eq!(texts(&rows), [want], "{said} / {written}");
                assert_eq!(marked(&words).join(" "), doubt, "{said} / {written}");
            }
        }
    }

    #[test]
    fn numbers_that_sound_nearly_alike_are_different() {
        check_pairs(&[
            ("chờ hai mươi năm rồi", "Chờ 25 rồi", "Chờ hai mươi năm rồi", "hai mươi năm"),
            ("từ năm mươi bốn rồi", "Từ năm 14 rồi", "Từ năm 14 rồi", "14"),
            ("vào năm mười bảy ba ga", "Vào năm 17 Baga", "Vào năm 17 ba Baga", "ba"),
            ("chờ mười năm rồi", "Chờ 15 rồi", "Chờ mười năm rồi", "mười năm"),
            ("chờ hai mươi lăm rồi", "Chờ 25 rồi", "Chờ 25 rồi", ""),
            ("chờ hai mươi lăm rồi", "Chờ 20 năm rồi", "Chờ hai mươi lăm rồi", "hai mươi lăm"),
            ("lúc mười hai giờ nhé", "Lúc 10:02 nhé", "Lúc mười hai giờ nhé", "mười hai"),
            ("lúc mười giờ nhé", "Lúc 10:00 nhé", "Lúc 10:00 nhé", ""),
            ("lúc mười giờ hai phút nhé", "Lúc 10:02 nhé", "Lúc 10:02 nhé", ""),
            // Only the recogniser has it.
            ("nhà có năm người", "Nhà có người", "Nhà có năm người", "năm"),
            ("nhà có hai mươi người", "Nhà có nhiều người", "Nhà có hai mươi người", "hai mươi"),
            ("nhà không có người", "Nhà có người", "Nhà không có người", ""),
        ]);
    }

    #[test]
    fn a_number_heard_by_both_stays_however_late_or_slow_it_is() {
        // Whisper's times behind the heard ones, as in a real clip.
        for (said, written) in [
            ("nồng độ một trăm năm mươi đơn vị", "Nồng độ 150 đơn vị"),
            ("nồng độ một trăm hai mươi đơn vị", "Nồng độ 120 đơn vị"),
            ("nồng độ một trăm đơn vị", "Nồng độ 100 đơn vị"),
            ("nồng độ một nghìn năm trăm đơn vị", "Nồng độ 1.500 đơn vị"),
            ("nồng độ một triệu hai trăm nghìn đơn vị", "Nồng độ 1.200.000 đơn vị"),
            ("nồng độ một trăm phần trăm đơn vị", "Nồng độ 100% đơn vị"),
        ] {
            for late in [0.0, 0.15, 0.4, 0.9] {
                let (rows, words) = joined(&heard(said, 0.0), &[row(written, late, 0.8)]);
                assert_eq!((texts(&rows), marked(&words).len()), (vec![written], 0), "{late} s late");
            }
        }
    }

    #[test]
    fn a_number_read_slowly_is_one_number() {
        // Ten digits last longer than the alignment looks around.
        for (said, each, written) in [
            ("gọi số không chín một hai ba bốn năm sáu bảy tám nhé anh", 0.8, "Gọi số 0912345678 nhé anh"),
            (
                "có một trăm hai mươi ba triệu bốn trăm năm mươi sáu nghìn bảy trăm tám mươi chín người",
                0.35,
                "Có 123.456.789 người",
            ),
            ("ngày hai mươi mốt tháng ba năm một nghìn chín trăm chín mươi tám nhé anh", 0.5, "Ngày 21/3/1998 nhé anh"),
        ] {
            let mut h = heard(said, 0.0);
            h.iter_mut().enumerate().for_each(|(i, h)| h.start = each * i as f64);
            let (mut whisper, mut words) = row(written, 0.0, 0.8);
            // Each of Whisper's words stands where its first sound is.
            let first = |w: &str| h.iter().position(|h| h.text == w.to_lowercase()).map(|i| h[i].start);
            let number = h[if said.starts_with("gọi") { 2 } else { 1 }].start;
            words.iter_mut().for_each(|w| w.start = first(w.text.trim()).unwrap_or(number));
            let ends: Vec<f64> = words.iter().skip(1).map(|w| w.start).chain([h[h.len() - 1].start + 0.3]).collect();
            words.iter_mut().zip(ends).for_each(|(w, end)| w.end = end);
            whisper.end = words[words.len() - 1].end;
            let (rows, words) = joined(&h, &[(whisper, words)]);
            assert_eq!((texts(&rows), marked(&words).len()), (vec![written], 0));
        }
    }

    #[test]
    fn a_lone_word_is_left_out_only_when_it_is_a_breath() {
        for (word, kept) in [("không", true), ("đừng", true), ("ba", true), ("ừm", false), ("ờ", false)] {
            let mut h = heard(&format!("{word} đáng ngại đâu"), 0.0);
            h[0].p = 0.58;
            h[1..].iter_mut().for_each(|h| h.start += 2.0);
            let (rows, words) = joined(&h, &[row("Đáng ngại đâu.", 2.3, 0.8)]);
            let text = texts(&rows).join(" ").to_lowercase();
            assert_eq!(text, if kept { format!("{word} đáng ngại đâu.") } else { "đáng ngại đâu.".into() });
            assert_eq!(marked(&words).join(" ").to_lowercase(), if kept { word } else { "" });
        }
    }

    #[test]
    fn a_very_sure_row_needs_only_a_few_foreign_words() {
        // One word in four is foreign and nothing agrees: a row in another language when Whisper is very sure of it, else made up.
        let h = heard("teo mi đơ men", 0.0);
        let text = |p| texts(&joined(&h, &[row("Tell me the man", 0.0, p)]).0).join(" ");
        assert_eq!(text(0.95), "Tell me the man");
        assert_eq!(text(0.8).to_lowercase(), "teo mi đơ men");
    }

    /// Numbers from a fixed seed.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % n
        }
        fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
            of[self.roll(of.len())]
        }
    }

    /// Numbers as Whisper writes them, and ways to say them.
    const NUMBERS: [(&str, &str); 16] = [
        ("25", "hai mươi lăm|hai lăm"),
        ("35", "ba mươi lăm|ba lăm"),
        ("5", "năm"),
        ("15", "mười lăm"),
        ("100", "một trăm"),
        ("153", "một trăm năm mươi ba"),
        ("123", "một trăm hai mươi ba"),
        ("15.000", "mười lăm nghìn"),
        ("1.500", "một nghìn năm trăm|một nghìn rưỡi"),
        ("2023", "hai nghìn không trăm hai mươi ba|hai không hai ba"),
        ("1998", "một nghìn chín trăm chín mươi tám|một chín chín tám"),
        ("20/11", "hai mươi tháng mười một"),
        ("2,5%", "hai phẩy năm phần trăm"),
        ("3,5%", "ba phẩy năm phần trăm"),
        ("10h30", "mười giờ ba mươi"),
        ("0912", "không chín một hai"),
    ];

    /// Whether `out` is what one side says in every stretch, with words both say between the stretches.
    fn one_side_at_a_time(a: &[String], b: &[String], out: &[String]) -> bool {
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![(0, 0, 0, false)];
        while let Some(at @ (i, j, k, after_stretch)) = todo.pop() {
            if !seen.insert(at) {
                continue;
            }
            if (i, j, k) == (a.len(), b.len(), out.len()) {
                return true;
            }
            if i < a.len() && j < b.len() && k < out.len() && a[i] == b[j] && b[j] == out[k] {
                todo.push((i + 1, j + 1, k + 1, false));
            }
            if after_stretch {
                continue;
            }
            for (x, y) in (i..=a.len()).flat_map(|x| (j..=b.len()).map(move |y| (x, y))) {
                for side in [&a[i..x], &b[j..y]] {
                    if out[k..].starts_with(side) {
                        todo.push((x, y, k + side.len(), true));
                    }
                }
            }
        }
        false
    }

    #[test]
    fn nothing_is_lost_or_written_twice_whatever_the_numbers() {
        let mut dice = Dice(28);
        let plain =
            ["tôi", "nhà", "đi", "mua", "trả", "có", "khoảng", "đồng", "người", "và", "cho", "ngày", "triệu", "là"];
        for case in 0..3000 {
            // The sides agree, or differ in a number, in a word, or one of them has nothing.
            let (mut h, mut w) = (Vec::new(), Vec::new());
            for n in 0..3 + dice.roll(6) {
                if dice.roll(3) == 0 && n > 0 {
                    let (i, same) = (dice.roll(NUMBERS.len()), dice.roll(2) == 0);
                    let k = if same { i } else { dice.roll(NUMBERS.len()) };
                    let ways: Vec<&str> = NUMBERS[i].1.split('|').collect();
                    let way = dice.pick(&ways);
                    h.extend(way.split(' '));
                    w.push(NUMBERS[k].0);
                } else {
                    let (x, y) = (dice.pick(&plain), dice.pick(&plain));
                    match dice.roll(12) {
                        0 => (h.push(x), w.push(y)).0,
                        1 => h.push(x),
                        2 => w.push(y),
                        _ => (h.push(x), w.push(x)).0,
                    }
                }
            }
            if h.len() < 2 || w.is_empty() {
                continue; // a lone unsure word is taken for a noise
            }
            let step = 0.3;
            let p = |dice: &mut Dice| 0.3 + 0.69 * dice.roll(100) as f32 / 100.0;
            let mut a = heard(&h.join(" "), 0.0);
            a.iter_mut().for_each(|a| a.p = p(&mut dice));
            // Whisper's words stretched over the same time.
            let (mut row, mut words) = row(&w.join(" "), 0.0, 0.9);
            let each = step * h.len() as f64 / w.len() as f64;
            for (i, word) in words.iter_mut().enumerate() {
                (word.start, word.end, word.p) = (each * i as f64, each * (i + 1) as f64, p(&mut dice));
            }
            row.end = each * w.len() as f64;
            let (rows, words) = joined(&a, &[(row, words)]);
            // The sides and the result, in the words they say. A number is the same in each of its ways: "1.500" in the place of a 25 may
            // well be the "một nghìn rưỡi" heard a little earlier.
            let spoken = |t: &str| sounds(t, &|t| t.to_string());
            let in_all_ways = |texts: &[String]| {
                let mut outs = vec![Vec::new()];
                for text in texts {
                    let number = NUMBERS.iter().find(|n| n.0 == text).map(|n| n.1.split('|').collect());
                    let ways: Vec<&str> = number.unwrap_or(vec![text.as_str()]);
                    outs = (outs.iter())
                        .flat_map(|o: &Vec<String>| ways.iter().map(|w| [o.clone(), spoken(w)].concat()))
                        .collect();
                }
                outs
            };
            let side: Vec<String> = h.iter().flat_map(|t| spoken(t)).collect();
            let bs = in_all_ways(&w.iter().map(|w| inner(w)).collect::<Vec<_>>());
            let outs = in_all_ways(&words.iter().flatten().map(|w| inner(&w.text)).collect::<Vec<_>>());
            assert!(
                bs.iter().any(|b| outs.iter().any(|out| one_side_at_a_time(&side, b, out))),
                "{case}: {h:?} / {w:?} -> {:?}",
                texts(&rows)
            );
        }
    }

    #[test]
    fn two_different_numbers_are_always_marked() {
        for (i, (_, ways)) in NUMBERS.iter().enumerate() {
            for (k, (written, same)) in NUMBERS.iter().enumerate() {
                for way in ways.split('|') {
                    let h = heard(&format!("hôm qua tôi với mẹ trả {way} cho người bán hàng"), 0.0);
                    let w = format!("Hôm qua tôi với mẹ trả {written} cho người bán hàng");
                    for p in [0.3, 0.95] {
                        let (rows, words) = joined(&h, &[row(&w, 0.0, p)]);
                        let (want, doubt) = if i == k { (*written, false) } else { (way, true) };
                        assert_eq!(texts(&rows), [format!("Hôm qua tôi với mẹ trả {want} cho người bán hàng")]);
                        assert_eq!(!marked(&words).is_empty(), doubt, "{way} / {written} ({same})");
                    }
                }
            }
        }
    }

    #[test]
    fn rows_follow_each_other_whatever_the_times() {
        let mut dice = Dice(5);
        let said = ["tôi", "đi", "làm", "ở", "hà", "nội", "với", "mẹ", "hai", "mươi", "lăm", "người", "can", "nhà"];
        let written =
            ["Tôi", "đi", "làm,", "ở", "Hà", "Nội.", "-", "\"với", "mẹ\"", "25", "file", "What", "nhà.", "15.000"];
        for _ in 0..3000 {
            let mut at = 0.0;
            let h: Vec<Heard> = (0..dice.roll(60))
                .map(|_| {
                    at += [0.0, 0.1, 0.25, 0.3, 0.4, 1.5, 4.0][dice.roll(7)];
                    Heard { start: at, text: dice.pick(&said).into(), p: dice.roll(100) as f32 / 100.0 }
                })
                .collect();
            let (mut rows, mut from) = (Vec::new(), 0.0);
            for _ in 0..dice.roll(5) {
                from += dice.roll(3) as f64;
                let (mut t, mut words) = (from, Vec::new());
                for _ in 0..1 + dice.roll(15) {
                    let start = (t + dice.roll(20) as f64 / 10.0 - 1.0_f64).max(0.0); // up to a second off
                    let end = start + dice.roll(5) as f64 / 10.0;
                    let text = format!(" {}", dice.pick(&written));
                    words.push(Word { start, end, text, p: dice.roll(100) as f32 / 100.0, doubt: false });
                    t += 0.3;
                }
                let text = words.iter().map(|w| w.text.as_str()).collect::<String>().trim().to_string();
                let none = dice.roll(6) == 0;
                rows.push((Row { start: from, end: t, text }, if none { Vec::new() } else { words }));
                from = t;
            }
            joined(&h, &rows); // checks the rows
        }
    }

    #[test]
    fn a_row_starts_after_the_words_before_it() {
        // Heard from 0.0 on; Whisper's row also starts there, but its first own word is at 2.3.
        let h = [heard("còn đây là một câu khác", 0.0), heard("hôm nay trời rất đẹp", 2.3)].concat();
        let (mut row, mut words) = row("Hôm nay trời rất đẹp.", 2.3, 0.9);
        (row.start, words[0].start) = (0.0, 2.3);
        let (rows, _) = joined(&h, &[(row, words)]);
        assert_eq!(rows[rows.len() - 1].text, "Hôm nay trời rất đẹp.");
        assert!(rows[1].start >= rows[0].end && rows[1].start > 1.5, "{rows:?}");
    }

    #[test]
    fn a_long_row_is_cut_where_the_speaker_paused() {
        let words = "tôi kể cho các bạn nghe câu chuyện này vì nó rất hay";
        let h: Vec<Heard> = (0..10).flat_map(|i| heard(words, 4.5 * f64::from(i))).collect();
        let (rows, lists) = joined(&h, &[]);
        assert!(rows.len() >= 4, "{rows:?}");
        assert_eq!(lists.iter().map(Vec::len).sum::<usize>(), 130);
        assert!(rows.iter().all(|r| r.text.to_lowercase().starts_with("tôi kể")), "cut inside a sentence: {rows:?}");
    }

    #[test]
    fn a_sentence_whisper_missed_between_two_english_ones_stays() {
        let rows = [
            row("The painting is of a different quality", 0.0, 0.9),
            row("And finish in art is adding more fact", 8.0, 0.9),
        ];
        let said = "tôi về nhà ăn cơm với mẹ";
        let h = [heard("đờ pen tinh", 0.2), heard(said, 4.0), heard("phi nít in át", 8.3)].concat();
        let (rows, _) = joined(&h, &rows);
        assert_eq!(
            texts(&rows),
            [
                "The painting is of a different quality",
                "Tôi về nhà ăn cơm với mẹ",
                "And finish in art is adding more fact"
            ]
        );
    }

    #[test]
    fn a_row_nobody_said_gives_way_to_what_was_said() {
        let said = "bác sĩ khám xong thì dặn uống thuốc đều";
        let rows =
            [row("Hãy subscribe cho kênh Ghiền Mì Gõ Để không bỏ lỡ", 0.0, 0.9), row("Cảm ơn bác sĩ.", 6.0, 0.9)];
        let h = [heard(said, 0.2), heard("cảm ơn bác sĩ", 6.0)].concat();
        let (rows, words) = joined(&h, &rows);
        assert_eq!(texts(&rows), ["Bác sĩ khám xong thì dặn uống thuốc đều", "Cảm ơn bác sĩ."]);
        assert!(rows[0].end > rows[0].start && rows[0].end <= rows[1].start, "{rows:?}");
        assert_eq!((rows[0].start, words.len()), (0.2, 2));
        // Nobody speaks: a sign-off made from music is dropped.
        assert_eq!(joined(&[], &rows[..1].iter().map(|_| row("Hẹn gặp lại.", 0.0, 0.9)).collect::<Vec<_>>()).0, []);
    }

    #[test]
    fn a_lone_unsure_sound_is_not_a_word() {
        let lone = |at: f64, p: f32| Heard { start: at, text: "ừm".into(), p };
        assert!(joined(&[lone(0.0, 0.01), lone(15.0, 0.5)], &[]).0.is_empty());
        let (rows, _) = joined(&[lone(0.0, 0.01), lone(15.0, 0.9)], &[row("Vâng.", 30.0, 0.9)]);
        assert_eq!(texts(&rows), ["Ừm"]);
        // Said on from the words before it, it is kept.
        let h = [heard("tôi nghĩ là", 0.0), vec![lone(1.0, 0.2)]].concat();
        assert_eq!(texts(&joined(&h, &[row("Tôi nghĩ là", 0.0, 0.9)]).0), ["Tôi nghĩ là ừm"]);
    }

    #[test]
    fn a_word_that_cannot_be_vietnamese_is_whispers() {
        let h = heard("mở phai éc xeo ra", 0.0);
        assert_eq!(texts(&joined(&h, &[row("Mở file Excel ra.", 0.0, 0.7)]).0), ["Mở file Excel ra."]);
        // Too unsure: what was heard stays.
        assert_eq!(texts(&joined(&h, &[row("Mở file Excel ra.", 0.0, 0.3)]).0), ["Mở phai éc xeo ra."]);
    }

    #[test]
    fn a_row_in_another_language_stays_as_it_is() {
        let h = heard("xin chào các bạn quây com bách tu di am ring lai", 0.0);
        let rows = [row("Xin chào các bạn.", 0.0, 0.9), row("Welcome back to the English lesson", 1.2, 0.9)];
        assert_eq!(texts(&joined(&h, &rows).0), ["Xin chào các bạn.", "Welcome back to the English lesson"]);
    }

    #[test]
    fn short_english_rows_and_short_sure_answers_stay() {
        for (said, english) in [
            ("ken diu teo mi uôt tu đu", "Can you tell me what to do?"),
            ("com on lét mi si", "Come on, let me see."),
            ("nâu nâu ai min ít", "No, no, I mean it."),
        ] {
            assert_eq!(texts(&joined(&heard(said, 0.0), &[row(english, 0.0, 0.95)]).0), [english]);
        }
        let mut answer = heard("dạ vâng đúng rồi", 4.0);
        answer.iter_mut().for_each(|h| h.p = 0.99);
        let h = [heard("uôt iu oan tu đu", 0.0), answer, heard("âu kây gút", 8.0)].concat();
        let rows = [row("What do you want to do?", 0.0, 0.95), row("Okay, good night then.", 8.0, 0.95)];
        let (rows, _) = joined(&h, &rows);
        assert_eq!(texts(&rows), ["What do you want to do?", "Dạ vâng đúng rồi", "Okay, good night then."]);
        // Not clearly another language: what was heard stands, and is to be looked at.
        let mut h = heard("gâu tu bét", 0.0);
        h.iter_mut().for_each(|h| h.p = 0.8);
        let (_, words) = joined(&h, &[row("Go to bed.", 0.0, 0.7)]);
        assert!(!marked(&words).is_empty());
    }

    #[test]
    fn dashes_quotes_and_capitals_stay() {
        let same = [
            ("từ hà nội sài gòn", "Từ Hà Nội - Sài Gòn", "Từ Hà Nội - Sài Gòn"),
            ("xin chào các bạn", "- Xin chào các bạn.", "- Xin chào các bạn."),
            ("ông nói tôi sẽ về rồi đi", "Ông nói: \"Tui sẽ về\" rồi đi.", "Ông nói: \"Tôi sẽ về\" rồi đi."),
            ("tôi nghĩ là thế đấy", "Tôi nghĩ là. thấy đế", "Tôi nghĩ là. Thế đấy"),
        ];
        for (said, written, want) in same {
            assert_eq!(texts(&joined(&heard(said, 0.0), &[row(written, 0.0, 0.8)]).0), [want]);
        }
        let h = heard("tôi về rồi bạn ở lại nhé", 0.0);
        let rows = [row("Tôi về rồi.", 0.0, 0.9), row("bạn ở lại nhé", 0.9, 0.9)];
        assert_eq!(texts(&joined(&h, &rows).0), ["Tôi về rồi.", "Bạn ở lại nhé"]);
    }

    #[test]
    fn a_row_without_word_times_still_joins() {
        let h = heard("tôi ở hà nội", 0.0);
        let (row, _) = row("Tôi ở Hà Nội.", 0.0, 0.9);
        assert_eq!(texts(&joined(&h, &[(row, Vec::new())]).0), ["Tôi ở Hà Nội."]);
    }

    #[test]
    fn words_whisper_left_out_are_rows_of_their_own() {
        let h = [heard("một hai ba", 0.0), heard("còn đây là đoạn bị bỏ sót", 10.0), heard("bốn năm", 30.0)].concat();
        let (rows, _) = joined(&h, &[row("Một hai ba.", 0.0, 0.9), row("Bốn năm.", 30.0, 0.9)]);
        assert_eq!(texts(&rows), ["Một hai ba.", "Còn đây là đoạn bị bỏ sót", "Bốn năm."]);
        assert_eq!(rows[1].start, 10.0);
    }

    #[test]
    fn an_unsure_word_is_marked_unless_the_other_side_is_sure_of_it() {
        let mut h = heard("một hai ba bốn", 0.0);
        (h[1].p, h[2].p) = (0.2, 0.2);
        let (_, words) = joined(&h, &[row("Một hai bà bốn", 0.0, 0.4)]);
        // "hai" (0.4) and the heard "ba" (0.2) are unsure; the others were heard clearly.
        assert_eq!(super::super::diarize::doubts(&words[0]), ["hai", "ba"]);
        let (_, words) = joined(&h, &[row("Một hai ba bốn", 0.0, 0.9)]);
        assert!(super::super::diarize::doubts(&words[0]).is_empty());
    }

    #[test]
    fn syllables_are_told_from_foreign_words() {
        for w in ["nghiêng", "quyển", "xoáy", "ở", "giường", "gì", "đẹp", "uống", "khuya", "giếng", "quốc", "ít", "yêu"]
        {
            assert!(syllable(w, true), "{w}");
        }
        for w in ["file", "excel", "marketing", "facebook", "wifi", "subscribe", "it", "let", "you", "mean", "too"] {
            assert!(!syllable(w, true), "{w}");
        }
    }

    /// Joins the runs of a measurement: VANG_JOIN_IN names `[[heard [start, text, p]], rows {a, b, w: [[start, end, text, p]]}], ...]`.
    #[test]
    #[ignore = "needs measured runs"]
    fn join_measured_runs() {
        let file = std::env::var("VANG_JOIN_IN").expect("VANG_JOIN_IN");
        let normalizer = sea_g2p_rs::lang::vi::Normalizer::new("vi", std::env::var("VANG_SEA_G2P").ok().as_deref());
        let (f, s) = (|v: &Value| v.as_f64().unwrap(), |v: &Value| v.as_str().unwrap().to_string());
        let runs: Vec<Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let out = runs.iter().map(|run| {
            let h: Vec<Heard> = (run[0].as_array().unwrap().iter())
                .map(|h| Heard { start: f(&h[0]), text: s(&h[1]), p: f(&h[2]) as f32 })
                .collect();
            let (rows, words): (Vec<Row>, Vec<Vec<Word>>) = (run[1].as_array().unwrap().iter())
                .map(|r| {
                    let words = r["w"].as_array().unwrap().iter().map(|w| Word {
                        start: f(&w[0]),
                        end: f(&w[1]),
                        text: s(&w[2]),
                        p: f(&w[3]) as f32,
                        doubt: false,
                    });
                    (Row { start: f(&r["a"]), end: f(&r["b"]), text: String::new() }, words.collect())
                })
                .unzip();
            let (rows, words) = join(&h, &rows, &words, &|t| normalizer.normalize(t, false));
            let rows = rows.iter().zip(&words).map(|(r, w)| {
                let w: Vec<Value> = w.iter().map(|w| json!([w.start, w.end, w.text, w.p, w.doubt])).collect();
                json!({"a": r.start, "b": r.end, "t": r.text, "w": w})
            });
            Value::Array(rows.collect())
        });
        std::fs::write(format!("{file}.out"), Value::Array(out.collect()).to_string()).unwrap();
    }
}
