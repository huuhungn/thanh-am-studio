//! Two hearings of one recording become one transcript. Whisper gives the rows, their times, capitals, marks, digits and foreign
//! words, but writes sentences nobody said where it is unsure. A small Vietnamese recogniser (`vang-diarize.exe hear`) gives plain
//! lower-case words and hardly ever invents one. So its words are kept, and written the way Whisper writes them wherever the two
//! agree. The limits below were chosen on recordings with human transcripts (docs/CONTRACT.md, "Second hearing").

use super::glue::{Row, Word};
use crate::tts::SAME_ENDING;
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
/// recogniser cannot judge it, and its own words there mean nothing.
const OTHER_LANGUAGE: (f32, f64) = (0.5, 0.4);
/// Heard words this far from every word Whisper's writing replaces them with were said beside it, not instead of it.
const NEAR_S: f64 = 0.5;
/// Words only Whisper heard: at most this many together, and at least this sure.
const ADDED: (usize, f32) = (3, 0.8);
/// A pause that starts a new row among the words no Whisper row holds.
const PAUSE_S: f64 = 1.0;
/// At most this many such words join the row beside them.
const FEW: usize = 4;
/// A heard word with a pause on both sides, less sure than this, is a breath or a noise: in silence the recogniser writes "ừm".
const ALONE: f32 = 0.6;
/// A joined word below this probability is marked as doubtful.
const DOUBT: f32 = 0.5;
/// The recogniser gives starts only: a word lasts to the next one, at most this long.
const WORD_S: f64 = 0.4;

/// Without its tone mark, so that only the letters of a syllable are left.
fn plain(c: char) -> char {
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

/// Whether a lower-case word has the shape of a Vietnamese syllable: initial, one to three vowels, final.
fn syllable(word: &str) -> bool {
    const INITIALS: [&str; 28] = [
        "ngh", "ng", "nh", "gh", "gi", "kh", "ph", "th", "tr", "ch", "qu", "b", "c", "d", "đ", "g", "h", "k", "l", "m",
        "n", "p", "q", "r", "s", "t", "v", "x",
    ];
    const FINALS: [&str; 9] = ["ng", "nh", "ch", "c", "m", "n", "p", "t", ""];
    let word: String = word.chars().map(plain).collect();
    let vowels = |s: &str| (1..=3).contains(&s.chars().count()) && s.chars().all(|c| "aăâeêioôơuưy".contains(c));
    INITIALS
        .iter()
        .chain([&""])
        .filter_map(|i| word.strip_prefix(i))
        .any(|rest| FINALS.iter().filter_map(|f| rest.strip_suffix(f)).any(vowels))
}

/// The words of a written token as they sound, one spelling for each way to read a number, so that "24" equals "hai mươi tư".
/// `spell` reads out a token with digits.
fn sounds(token: &str, spell: &dyn Fn(&str) -> String) -> Vec<String> {
    let digits = token.contains(|c: char| c.is_ascii_digit() || c == '%');
    let text = if digits { spell(token) } else { token.to_string() }.to_lowercase();
    text.split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| match w {
            "" => None,
            "linh" => Some("lẻ".into()),
            "ngàn" => Some("nghìn".into()),
            "mốt" => Some("một".into()),
            "lăm" | "nhăm" => Some("năm".into()),
            "tư" => Some("bốn".into()),
            "mươi" => Some("mười".into()),
            "tỉ" => Some("tỷ".into()),
            "bẩy" => Some("bảy".into()),
            w => Some(match SAME_ENDING.iter().find_map(|(a, b)| Some((w.strip_suffix(a)?, b))) {
                Some((rest, b)) => format!("{rest}{b}"),
                None => w.to_string(),
            }),
        })
        .collect()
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

/// The indices of the tokens of some sounds, each once.
fn tokens(sounds: &[Sound]) -> Vec<usize> {
    let mut out: Vec<usize> = sounds.iter().map(|s| s.token).collect();
    out.dedup();
    out
}

fn capital(word: &str) -> String {
    let mut c = word.chars();
    c.next().map_or(String::new(), |first| first.to_uppercase().chain(c).collect())
}

/// Heard words with the capitals and the closing marks of the written words they replace.
fn dress(heard: &[&Heard], written: &[&Word]) -> Vec<String> {
    let mut out: Vec<String> = heard.iter().map(|h| h.text.clone()).collect();
    let is_capital = |w: &Word| w.text.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_uppercase);
    let (Some(last), false) = (written.last(), out.is_empty()) else { return out };
    let pairs = if out.len() == written.len() { out.len() } else { 1 };
    for (word, _) in out.iter_mut().zip(written).take(pairs).filter(|(_, w)| is_capital(w)) {
        *word = capital(word);
    }
    let text = last.text.trim();
    let marks = text.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '%');
    if let Some(word) = out.last_mut() {
        word.push_str(&text[marks.len()..]);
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

/// A word of the joined text and the Whisper row it belongs to.
struct Joined {
    row: Option<usize>,
    word: Word,
}

/// The joined transcript: rows, and the words of each. `words` are Whisper's, one list for each of `rows`.
pub fn join(
    heard: &[Heard],
    rows: &[Row],
    words: &[Vec<Word>],
    spell: &dyn Fn(&str) -> String,
) -> (Vec<Row>, Vec<Vec<Word>>) {
    // Whisper's tokens: "10" and "%" are one, as written.
    let mut written: Vec<(usize, Word)> = Vec::new();
    for (row, words) in words.iter().enumerate() {
        let spread;
        let words = if words.is_empty() && !rows[row].text.trim().is_empty() {
            spread = evenly(&rows[row]);
            &spread
        } else {
            words
        };
        for (i, w) in words.iter().enumerate().filter(|(_, w)| !w.text.trim().is_empty()) {
            match written.last_mut().filter(|_| i > 0 && !w.text.starts_with(char::is_whitespace)) {
                Some((_, last)) => {
                    last.text.push_str(&w.text);
                    (last.end, last.p) = (w.end, last.p.min(w.p));
                }
                None => written.push((row, w.clone())),
            }
        }
    }
    let list = |token: usize, text: &str, at: f64| {
        sounds(text, spell).into_iter().map(move |word| Sound { word, token, at }).collect::<Vec<_>>()
    };
    let a: Vec<Sound> = heard.iter().enumerate().flat_map(|(i, h)| list(i, &h.text, h.start)).collect();
    let b: Vec<Sound> = written.iter().enumerate().flat_map(|(i, (_, w))| list(i, &w.text, w.start)).collect();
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
        c.foreign += usize::from(!syllable(&s.word));
        c.sure += word.p;
    }
    spans.iter().filter(|s| s.same).flat_map(|s| &b[s.b.clone()]).for_each(|s| counts[written[s.token].0].both += 1);
    let share = |part: usize, c: &Counts| part as f64 / c.all.max(1) as f64;
    let other: Vec<bool> = counts
        .iter()
        .map(|c| share(c.foreign, c) >= OTHER_LANGUAGE.1 && c.sure / c.all as f32 >= OTHER_LANGUAGE.0)
        .collect();
    let real: Vec<bool> =
        counts.iter().zip(&other).map(|(c, &other)| other || c.all > 0 && share(c.both, c) >= MADE_UP).collect();

    let end = |i: usize| {
        let h = &heard[i];
        heard.get(i + 1).map_or(h.start + WORD_S, |next| next.start.clamp(h.start + 0.02, h.start + WORD_S))
    };
    let plain_word = |i: usize, text: String| Word {
        start: heard[i].start,
        end: end(i),
        text,
        p: heard[i].p,
        doubt: heard[i].p < DOUBT,
    };
    let as_written = |t: usize, p: f32| {
        let (row, w) = &written[t];
        Joined { row: Some(*row), word: Word { text: w.text.trim().into(), p, doubt: p < DOUBT, ..w.clone() } }
    };
    let mut out: Vec<Joined> = Vec::new();
    let mut next = (0, 0); // the first token of each side not used yet: a number may reach over two spans
    for span in &spans {
        let mine: Vec<usize> = tokens(&a[span.a.clone()]).into_iter().filter(|&t| t >= next.0).collect();
        let theirs: Vec<usize> = tokens(&b[span.b.clone()]).into_iter().filter(|&t| t >= next.1).collect();
        next = (mine.last().map_or(next.0, |t| t + 1), theirs.last().map_or(next.1, |t| t + 1));
        if span.same {
            for &t in &theirs {
                // The heard words behind this token.
                let of: Vec<usize> = span
                    .b
                    .clone()
                    .filter(|&j| b[j].token == t)
                    .map(|j| a[span.a.start + j - span.b.start].token)
                    .collect();
                if real[written[t].0] {
                    let p = of.iter().map(|&i| heard[i].p).fold(1.0, f32::min);
                    out.push(as_written(t, p.max(written[t].1.p)));
                } else {
                    out.extend(of.iter().map(|&i| Joined { row: None, word: plain_word(i, heard[i].text.clone()) }));
                }
            }
            continue;
        }
        let theirs: Vec<usize> = theirs.into_iter().filter(|&t| real[written[t].0]).collect();
        let them: Vec<&Word> = theirs.iter().map(|&t| &written[t].1).collect();
        let (pa, pb) = (mean(mine.iter().map(|&i| heard[i].p)), mean(them.iter().map(|w| w.p)));
        let foreign = || them.iter().any(|w| !sounds(&w.text, spell).iter().all(|s| syllable(s)));
        let take = match (mine.len(), them.len()) {
            (_, 0) => false,
            _ if theirs.iter().all(|&t| other[written[t].0]) => true,
            (0, n) => n <= ADDED.0 && pb > ADDED.1,
            (m, n) => n <= m + 1 && (pb > pa + SURER || pb > FOREIGN && foreign()),
        };
        if take {
            // What was heard while Whisper wrote nothing was said as well: a whole sentence can lie between two English ones. A
            // few such words are only the foreign ones, heard at another moment.
            let apart = |i: usize| {
                let at = heard[i].start;
                them.iter().all(|w| at < w.start - NEAR_S || at > w.end + NEAR_S)
            };
            let beside: Vec<usize> = mine.iter().copied().filter(|&i| apart(i)).collect();
            let first = out.len();
            out.extend(theirs.iter().map(|&t| as_written(t, written[t].1.p)));
            if beside.len() > FEW {
                let kept = |i: usize| Joined { row: None, word: plain_word(i, heard[i].text.clone()) };
                out.extend(beside.into_iter().map(kept));
                out[first..].sort_by(|a, b| a.word.start.total_cmp(&b.word.start));
            }
        } else {
            let texts = dress(&mine.iter().map(|&i| &heard[i]).collect::<Vec<_>>(), &them);
            for (n, (&i, text)) in mine.iter().zip(texts).enumerate() {
                let row = theirs.get(n).or(theirs.last()).map(|&t| written[t].0);
                out.push(Joined { row, word: plain_word(i, text) });
            }
        }
    }
    into_rows(out, rows)
}

/// Words no Whisper row holds join the row they sit in, or the one beside them when few; the others become rows, cut at pauses.
fn into_rows(words: Vec<Joined>, rows: &[Row]) -> (Vec<Row>, Vec<Vec<Word>>) {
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
                i = cut; // stays without a row, which leaves it out
                continue;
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
    let (mut out, mut lists, mut last) = (Vec::<Row>::new(), Vec::<Vec<Word>>::new(), None);
    for (row, Joined { mut word, .. }) in owner.into_iter().zip(words).filter(|(row, _)| row.is_some()) {
        if row != last {
            last = row;
            let whole = row.and_then(|r| rows.get(r));
            if whole.is_none() {
                word.text = capital(&word.text);
            }
            let (start, end) = whole.map_or((word.start, word.end), |r| (r.start, r.end));
            // A row ends where the next one starts.
            if let Some(before) = out.last_mut().filter(|r| r.end > start && r.start < start) {
                before.end = start;
            }
            out.push(Row { start, end, text: String::new() });
            lists.push(Vec::new());
        }
        let (row, list) = (out.last_mut().expect("pushed above"), lists.last_mut().expect("pushed above"));
        row.end = row.end.max(word.end);
        row.text.push_str(if row.text.is_empty() { "" } else { " " });
        row.text.push_str(&word.text);
        word.text.insert(0, ' ');
        list.push(word);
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

    fn spell(text: &str) -> String {
        text.replace("24", " hai mươi bốn ").replace('%', " phần trăm ")
    }

    fn joined(heard: &[Heard], rows: &[(Row, Vec<Word>)]) -> (Vec<Row>, Vec<Vec<Word>>) {
        let (rows, words): (Vec<Row>, Vec<Vec<Word>>) = rows.iter().cloned().unzip();
        join(heard, &rows, &words, &spell)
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
        for w in ["nghiêng", "quyển", "xoáy", "ở", "giường", "gì", "đẹp", "uống", "khuya"] {
            assert!(syllable(w), "{w}");
        }
        for w in ["file", "excel", "marketing", "facebook", "wifi", "subscribe", "zalo"] {
            assert!(!syllable(w), "{w}");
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
                let w: Vec<Value> = w.iter().map(|w| json!([w.start, w.end, w.text, w.p])).collect();
                json!({"a": r.start, "b": r.end, "t": r.text, "w": w})
            });
            Value::Array(rows.collect())
        });
        std::fs::write(format!("{file}.out"), Value::Array(out.collect()).to_string()).unwrap();
    }
}
