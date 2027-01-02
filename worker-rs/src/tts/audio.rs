//! The audio-side numpy logic around the engine: frame cap, babble guard, chunk joining (`vieneu_utils/core_utils.py`), `speech_edges`,
//! `limit_peak` and the PCM_24 WAV writer (`worker/main.py`), each operation-for-operation as numpy 2.4.6 evaluates it.

use super::{np, pyuni};
use crate::paths::replace_with_retry;
use std::io;
use std::path::Path;

/// Sample rate of the engine's output.
pub const SR: usize = 48_000;
/// `PEAK_CEILING`.
pub const PEAK_CEILING: f64 = 0.98;
/// `10 ** (-45.0 / 20)` (Python float); compared against float32 data, so numpy casts it to float32.
const EDGE_THRESH: f64 = 0.005623413251903491;
/// `10 ** (-18.0 / 20)`.
const BURST_RATIO: f64 = 0.12589254117941673;
/// Maximum babble retries (`BABBLE_MAX_RETRIES`).
pub const BABBLE_MAX_RETRIES: usize = 2;

const IPA_VOWELS: &str = "aeiouyæɐɑɒɔəɘɛɜɤɯɵøœʉʊʌɪɨɚɝᵻᵿ";

/// `_FRAME_MARKUP_RE.sub("", s)`: removes `<|emotion_N|>`, `<en>` and `</en>`.
fn strip_markup(s: &str) -> String {
    super::text::strip_frame_markup(s)
}

fn is_cue_only(ph: &str) -> bool {
    ph.contains("<|emotion_") && !strip_markup(ph).chars().any(pyuni::is_alpha)
}

/// `syllable_count`.
pub fn syllable_count(phonemes: &str) -> usize {
    let stripped = strip_markup(phonemes);
    let mut total = 0;
    for tok in pyuni::split(&stripped) {
        let (mut groups, mut in_v, mut consonant_seen) = (0usize, false, true);
        for ch in tok.chars() {
            if IPA_VOWELS.contains(ch) {
                if !in_v && consonant_seen {
                    groups += 1;
                }
                in_v = true;
                consonant_seen = false;
            } else if "ːˈˌ".contains(ch) || pyuni::is_digit(ch) {
                if "ˈˌ".contains(ch) && groups > 0 {
                    in_v = false;
                    consonant_seen = true;
                } else {
                    in_v = false;
                }
            } else {
                in_v = false;
                consonant_seen = true;
            }
        }
        if tok.chars().any(pyuni::is_alpha) {
            total += groups.max(1);
        }
    }
    total
}

/// `max_expected_frames`.
pub fn max_expected_frames(phonemes: &str) -> usize {
    let eff_len = strip_markup(phonemes).chars().count();
    // _FRAME_CAP_SLACK + int(np.ceil(MAX_FRAMES_PER_PHONE * eff_len)); 2.0 * n is exact.
    let mut cap = 24 + 2 * eff_len;
    if is_cue_only(phonemes) {
        return cap.min(13);
    }
    if !phonemes.contains("<|emotion_") {
        let syl = syllable_count(phonemes).max(1);
        if syl <= 4 && eff_len <= 24 * syl {
            cap = cap.min(13 + 5 * (syl - 1));
        }
    }
    cap
}

/// `count_speech_bursts(wav, sr=48000)`.
pub fn count_speech_bursts(wav: &[f32]) -> usize {
    let hop = ((SR as f64 * 0.010) as usize).max(1);
    let n = wav.len() / hop;
    if n == 0 {
        return 0;
    }
    let env: Vec<f32> = (0..n)
        .map(|r| {
            let sq: Vec<f32> = wav[r * hop..(r + 1) * hop].iter().map(|&x| x * x).collect();
            np::mean(&sq).sqrt()
        })
        .collect();
    let peak = f64::from(np::max(&env));
    if peak <= 1e-6 {
        return 0;
    }
    let thr = (peak * BURST_RATIO) as f32;
    let (min_gap, min_len) = (6i64, 3i64);
    let mut bursts: Vec<(i64, i64)> = Vec::new();
    let (mut start, mut last_on): (Option<i64>, i64) = (None, 0);
    for (i, &e) in env.iter().enumerate() {
        if e > thr {
            let i = i as i64;
            match start {
                None => start = Some(i),
                Some(s) if i - last_on > min_gap => {
                    bursts.push((s, last_on));
                    start = Some(i);
                }
                _ => {}
            }
            last_on = i;
        }
    }
    if let Some(s) = start {
        bursts.push((s, last_on));
    }
    bursts.iter().filter(|(a, b)| b - a + 1 >= min_len).count()
}

/// `(suspect, syllables, bursts, n_frames)` of `babble_suspect`.
pub type Babble = (bool, usize, usize, usize);

/// `babble_suspect(wav, 48000, phonemes, cap_frames, n_frames)`.
pub fn babble_suspect(wav: &[f32], phonemes: &str, cap_frames: usize, n_frames: usize) -> Babble {
    if is_cue_only(phonemes) {
        return (n_frames + 1 >= cap_frames, 0, 0, n_frames);
    }
    let syl = syllable_count(phonemes);
    if syl == 0 || syl > 3 || phonemes.contains("<|emotion_") {
        return (false, syl, 0, 0);
    }
    let bursts = count_speech_bursts(wav);
    let hit_cap = syl <= 2 && n_frames + 1 >= cap_frames;
    (bursts > syl || hit_cap, syl, bursts, n_frames)
}

/// `babble_prefer(new, old)`.
pub fn babble_prefer(new: Babble, old: Babble) -> bool {
    let ((n_bad, _, n_b, n_len), (o_bad, _, o_b, o_len)) = (new, old);
    if n_bad != o_bad {
        return !n_bad;
    }
    n_b < o_b || (n_b == o_b && n_len < o_len)
}

/// Root mean square of every 10 ms.
fn envelope(wav: &[f64]) -> Vec<f64> {
    wav.chunks_exact(SR / 100).map(|c| (c.iter().map(|x| x * x).sum::<f64>() / c.len() as f64).sqrt()).collect()
}

/// Second-order Butterworth low-pass or high-pass at `hz`, in place.
fn butterworth(wav: &mut [f64], hz: f64, high: bool) {
    let (sin, cos) = (std::f64::consts::TAU * hz / SR as f64).sin_cos();
    let alpha = sin / std::f64::consts::SQRT_2;
    let b1 = if high { -1.0 - cos } else { 1.0 - cos };
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for s in wav {
        let y = (b1.abs() / 2.0 * (*s + x2) + b1 * x1 + 2.0 * cos * y1 - (1.0 - alpha) * y2) / (1.0 + alpha);
        (x2, x1, y2, y1) = (x1, *s, y1, y);
        *s = y;
    }
}

/// How deep the dip between two syllables is, of the peak beside it.
const DIP: f64 = 0.7;

/// The syllables that can be heard: the peaks of the vowel band (300-2500 Hz) with a dip to 0.7 of their level between them.
fn heard_syllables(wav: &[f64]) -> usize {
    let mut band = wav.to_vec();
    for _ in 0..2 {
        butterworth(&mut band, 300.0, true);
        butterworth(&mut band, 2500.0, false);
    }
    let env = envelope(&band);
    // A Hann window of 70 ms.
    let smooth: Vec<f64> = (0..env.len() as isize)
        .map(|i| {
            [0.146, 0.5, 0.854, 1.0, 0.854, 0.5, 0.146]
                .iter()
                .zip(i - 3..)
                .map(|(w, k)| w * usize::try_from(k).ok().and_then(|k| env.get(k)).unwrap_or(&0.0))
                .sum()
        })
        .collect();
    let floor = 0.1 * smooth.iter().copied().fold(0.0, f64::max);
    let (mut heard, mut peak, mut valley) = (0, 0.0, 0.0);
    for x in smooth {
        if heard == 0 || valley < DIP * peak {
            valley = x.min(valley);
            if x > floor && x >= valley / DIP {
                heard += 1;
                (peak, valley) = (x, x);
            }
        } else if x > peak {
            (peak, valley) = (x, x);
        } else {
            valley = x.min(valley);
        }
    }
    heard
}

/// The number of words that `phonemes` say at least twice in a row at their end ("xa xa" 1, "come on, come on!" 2), or 0.
fn repeated_end(phonemes: &str) -> usize {
    let stripped = strip_markup(phonemes);
    let words: Vec<String> = pyuni::split(&stripped)
        .map(|w| w.chars().filter(|c| !c.is_ascii_punctuation() && *c != '…').collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    let n = words.len();
    (1..=n / 2).find(|unit| words[n - 2 * unit..n - unit] == words[n - unit..]).unwrap_or(0)
}

/// Whether the first reading of a text often is not the one that stays: a very short one, which the model babbles, one that ends by
/// repeating itself, and one with a cue, which is none of the readings measured here.
pub fn often_read_again(phonemes: &str) -> bool {
    syllable_count(phonemes) <= 3 || repeated_end(phonemes) > 0 || phonemes.contains("<|emotion_")
}

/// Whether `env` ends in sound: the model sometimes stops inside a further word, which leaves a click at the end.
fn clicks(env: &[f64]) -> bool {
    let max = |e: &[f64]| e.iter().copied().fold(0.0, f64::max);
    max(&env[env.len().saturating_sub(3)..]) > 0.1 * max(env)
}

/// How much sound a reading has that `phonemes` do not, 0 when it is right. The model loses count in a text that ends by repeating itself
/// (a third of such readings say it once or twice too often), so there the syllables are counted; no other text is ever repeated, and the
/// count is too rough to judge it. It is also too rough to cut by: "fire" and a broken tone can be heard as two. A cue (a sigh, a laugh)
/// is sound without words, so a text with one is not judged.
pub fn surplus(wav: &[f32], phonemes: &str) -> usize {
    if phonemes.contains("<|emotion_") {
        return 0;
    }
    let wav: Vec<f64> = wav.iter().map(|&x| f64::from(x)).collect();
    let unit = repeated_end(phonemes);
    let more = if unit > 0 { heard_syllables(&wav).saturating_sub(syllable_count(phonemes)) } else { 0 };
    // Less than half of what is repeated is an error of the count.
    usize::from(clicks(&envelope(&wav))) + if 2 * more >= unit { more } else { 0 }
}

/// `wav` without the click at its end, or None when there is none or no silence right before it (at most 80 ms go, which is no syllable).
pub fn without_click(wav: &[f32]) -> Option<Vec<f32>> {
    let env = envelope(&wav.iter().map(|&x| f64::from(x)).collect::<Vec<_>>());
    if !clicks(&env) {
        return None;
    }
    let quiet = 0.05 * env.iter().copied().fold(0.0, f64::max);
    let cut = (env.len().saturating_sub(8)..env.len()).rev().find(|&i| env[i] < quiet)?;
    if cut < 4 || env[cut - 4..cut].iter().any(|&e| e >= quiet) {
        return None;
    }
    let hop = SR / 100;
    let mut out = wav[..cut * hop].to_vec();
    for (i, x) in out[(cut - 1) * hop..].iter_mut().enumerate() {
        *x *= 1.0 - i as f32 / hop as f32;
    }
    Some(out)
}

/// The silences of at least `least` seconds inside the speech of a reading: the second where each begins and ends.
pub fn holes(wav: &[f32], least: f64) -> Vec<(f64, f64)> {
    let env = envelope(&wav.iter().map(|&x| f64::from(x)).collect::<Vec<_>>());
    let peak = env.iter().copied().fold(0.0, f64::max);
    let loud = |e: &&f64| **e > 0.02 * peak;
    let (Some(first), Some(last)) = (env.iter().position(|e| loud(&e)), env.iter().rposition(|e| loud(&e))) else {
        return Vec::new();
    };
    let (mut found, mut from) = (Vec::new(), first);
    for (i, e) in env.iter().enumerate().take(last + 1).skip(first) {
        if *e >= 0.01 * peak {
            if (i - from) as f64 / 100.0 >= least {
                found.push((from as f64 / 100.0, i as f64 / 100.0));
            }
            from = i + 1;
        }
    }
    found
}

/// `edge_silence(wav, sr)`: `(lead, tail)` samples of silence.
pub fn edge_silence(wav: &[f32]) -> (usize, usize) {
    let n_samp = wav.len();
    let win = ((0.01f64 * SR as f64) as usize).max(1);
    let n_win = n_samp / win;
    if n_win == 0 {
        return (n_samp, 0);
    }
    let thr = EDGE_THRESH as f32;
    let env: Vec<f32> = (0..n_win)
        .map(|r| {
            let a: Vec<f32> = wav[r * win..(r + 1) * win].iter().map(|x| x.abs()).collect();
            np::mean(&a)
        })
        .collect();
    let above: Vec<usize> = env.iter().enumerate().filter(|(_, &e)| e > thr).map(|(i, _)| i).collect();
    match (above.first(), above.last()) {
        (Some(&f), Some(&l)) => (f * win, n_samp - (l + 1) * win),
        _ => (n_samp, 0),
    }
}

/// `pause_pad_samples(prev, next, sr, pause_s)`.
pub fn pause_pad_samples(prev: &[f32], next: &[f32], pause_s: f64) -> usize {
    let (lead_prev, mut tail) = edge_silence(prev);
    if lead_prev == prev.len() {
        tail = prev.len();
    }
    let (lead, _) = edge_silence(next);
    ((pause_s * SR as f64) as i64 - tail as i64 - lead as i64).max(0) as usize
}

/// `gaps_to_silence` for one gap kind: the median pause there.
pub fn gap_silence(gap: &str) -> f64 {
    match gap {
        "para" => 0.70,
        "minor" => 0.30,
        _ => 0.50,
    }
}

/// How far the pauses of a person spread around their median, on a log scale: measured 0.28 at sentence ends and 0.27 at paragraph ends
/// within each of five long Vietnamese readings (113 minutes), and 0.26 at the sentence ends inside what the model reads in one go.
const PAUSE_SPREAD: f64 = 0.27;
/// The fade at both ends of a join: the model may start a chunk inside its own noise, which would tick after the silence.
const JOIN_FADE: usize = SR / 200;

/// The seconds of pause for `gaps`. With `draw`, a source of standard normal numbers, each is a length of its own around the median of its
/// kind, never that of the one before; without it the medians.
pub fn pauses(gaps: &[&str], mut draw: Option<&mut dyn FnMut() -> f64>) -> Vec<f64> {
    let mut last = f64::NAN;
    let pause = |gap: &&str| {
        let Some(draw) = &mut draw else { return gap_silence(gap) };
        let mut z = draw().clamp(-2.0, 2.0);
        if (z - last).abs() < 0.2 {
            z += if last > 0.0 { -0.5 } else { 0.5 };
        }
        last = z;
        gap_silence(gap) * (PAUSE_SPREAD * z).exp()
    };
    gaps.iter().map(pause).collect()
}

/// Lets a chunk begin from silence, after a pause.
pub fn fade_in(wav: &mut [f32]) {
    wav.iter_mut().take(JOIN_FADE).enumerate().for_each(|(k, x)| *x *= k as f32 / JOIN_FADE as f32);
}

/// Lets a chunk end in silence, before a pause.
pub fn fade_out(wav: &mut [f32]) {
    wav.iter_mut().rev().take(JOIN_FADE).enumerate().for_each(|(k, x)| *x *= k as f32 / JOIN_FADE as f32);
}

/// The chunks with `pauses` between them: `join_audio_chunks(chunks, 48000, silence_ps=pauses)`. With `fades` there is no step at a join, nor
/// at the start and the end where its two say that the user wrote a pause there. The pad
/// is silence because the model leaves the same: over 23 joins of preset and cloned voices the 20 ms before one were at least 79 dB below
/// the speech. `engine::Aloud` gives the same sound bit by bit.
pub fn join_audio_chunks(chunks: &[Vec<f32>], pauses: &[f64], fades: Option<(bool, bool)>) -> Vec<f32> {
    let mut out = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        if i > 0 {
            let pad = pause_pad_samples(&chunks[i - 1], chunk, pauses.get(i - 1).copied().unwrap_or(0.0));
            out.extend(std::iter::repeat(0.0f32).take(pad));
        }
        let start = out.len();
        out.extend_from_slice(chunk);
        if let Some((starts, ends)) = fades {
            if i > 0 || starts {
                fade_in(&mut out[start..]);
            }
            if i + 1 < chunks.len() || ends {
                fade_out(&mut out[start..]);
            }
        }
    }
    out
}

/// Python `round(x)` (half to even) for a finite float.
pub fn py_round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `speech_edges(audio, keep_start, keep_end)`: `(start_ms, end_ms)`; `end_ms` is `None` when speech runs to the end.
pub fn speech_edges(audio: &[f32], keep_start: bool, keep_end: bool) -> (i64, Option<i64>) {
    let level: Vec<f32> = audio.iter().map(|x| x.abs()).collect();
    let peak = f64::from(np::max(&level));
    let thr = (1e-3f64.max(0.02 * peak)) as f32;
    let loud: Vec<usize> = level.iter().enumerate().filter(|(_, &l)| l > thr).map(|(i, _)| i).collect();
    let (Some(&first), Some(&last)) = (loud.first(), loud.last()) else { return (0, None) };
    let margin = py_round(0.08f64 * SR as f64) as usize;
    let len = audio.len();
    let start = if keep_start { 0 } else { first.saturating_sub(margin) };
    let end = if keep_end { len } else { len.min(last + 1 + margin) };
    (py_round(start as f64 / 48.0), if end >= len { None } else { Some(py_round(end as f64 / 48.0)) })
}

/// `limit_peak(audio, peak)`: scale down so the peak stays under `PEAK_CEILING`.
pub fn limit_peak(audio: &[f32], peak: f64) -> Vec<f32> {
    if peak > PEAK_CEILING {
        let scale = (PEAK_CEILING / peak) as f32;
        audio.iter().map(|x| x * scale).collect()
    } else {
        audio.to_vec()
    }
}

/// float32 to PCM_24 as libsndfile 1.2.2 (python-soundfile 0.14.0) writes it: `lrintf(x * 2^31)` clipped to int32, then `>> 8`.
/// Measured against soundfile on 200,013 samples (`scripts/sf_probe.py`): 100% identical.
pub fn to_i24(x: f32) -> i32 {
    let s = x * 2_147_483_648.0f32;
    let v: i32 = if s >= 2_147_483_648.0 {
        i32::MAX
    } else if s <= -2_147_483_648.0 {
        i32::MIN
    } else {
        s.round_ties_even() as i32
    };
    v >> 8
}

/// The bytes of a mono 48 kHz PCM_24 WAV file as libsndfile writes it (44-byte header, a pad byte after an odd data length).
pub fn wav_pcm24(samples: &[f32]) -> Vec<u8> {
    let data_len = samples.len() * 3;
    let pad = data_len % 2;
    let mut out = Vec::with_capacity(44 + data_len + pad);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len + pad) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(SR as u32).to_le_bytes());
    out.extend_from_slice(&((SR * 3) as u32).to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&to_i24(s).to_le_bytes()[..3]);
    }
    out.extend(std::iter::repeat(0u8).take(pad));
    out
}

/// `save(path, samples)`: writes `<stem>.partial.wav`, then moves it over `path` (`replace_with_retry`); the partial file never stays.
pub fn save_wav(path: &Path, samples: &[f32]) -> io::Result<()> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let partial = path.with_file_name(format!("{stem}.partial.wav"));
    let result = std::fs::write(&partial, wav_pcm24(samples)).and_then(|()| replace_with_retry(&partial, path));
    let _ = std::fs::remove_file(&partial);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silence_inside_the_speech_is_found_and_those_around_it_are_not() {
        let part = |s: f64, loud: f32| (0..(s * SR as f64) as usize).map(move |i| loud * (i as f32 * 0.05).sin());
        let wav: Vec<f32> = part(0.8, 0.0)
            .chain(part(1.0, 0.5))
            .chain(part(0.6, 0.0))
            .chain(part(1.0, 0.5))
            .chain(part(0.9, 0.0))
            .collect();
        let found = holes(&wav, 0.4);
        assert!(matches!(found[..], [(a, b)] if (a - 1.8).abs() < 0.03 && (b - 2.4).abs() < 0.03), "{found:?}");
        assert_eq!(holes(&wav, 0.7), [], "shorter than asked");
        assert_eq!(holes(&[0.0; 48000], 0.4), [], "nothing said");
    }

    /// `n` syllables of 120 ms 200 ms apart over a hum the voice band does not hold, then `tail_ms` of the hum going silent.
    fn said(n: usize, end: f32) -> Vec<f32> {
        let sr = SR;
        let mut wav: Vec<f32> = (0..(n + 1) * sr / 5)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let (voice, at) = ((t * 5000.0).sin(), t % 0.2);
                let syllable =
                    if t < n as f32 * 0.2 && at < 0.12 { (at / 0.12 * std::f32::consts::PI).sin() } else { 0.0 };
                0.5 * voice * syllable + 0.02 * (t * 400.0).sin()
            })
            .collect();
        let last = wav.len() - sr / 50;
        for (i, x) in wav[last..].iter_mut().enumerate() {
            *x += end * (i as f32 * 0.1).sin();
        }
        wav
    }

    #[test]
    fn pauses_differ_and_start_and_end_without_a_step() {
        let chunks = vec![vec![0.2f32; 9600]; 4];
        let gaps = ["sentence", "sentence", "minor"];
        let rests = |wav: &[f32]| -> Vec<usize> {
            wav.split(|x| x.abs() > 1e-4).map(<[f32]>::len).filter(|n| *n > 1000).collect()
        };
        assert_eq!(rests(&join_audio_chunks(&chunks, &pauses(&gaps, None), None)), [24000, 24000, 14400]);
        let mut zs = [0.0, 0.0, 5.0].into_iter();
        let wav = join_audio_chunks(&chunks, &pauses(&gaps, Some(&mut || zs.next().unwrap())), Some((true, true)));
        let got = rests(&wav);
        assert!(
            got[0].abs_diff(24000) < 4 && got[1].abs_diff(27469) < 4,
            "the same draw twice is not the same pause: {got:?}"
        );
        assert!(got[2].abs_diff(24711) < 4, "no pause is more than two spreads from its median: {got:?}");
        assert_eq!((wav[0], wav[wav.len() - 1]), (0.0, 0.0), "a pause the user wrote begins or ends with a click");
        let step = wav.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step < 0.001, "a step of {step} is a click");
    }

    #[test]
    fn the_repeat_at_the_end_of_a_text_is_found() {
        for (ph, unit) in [
            ("sˈaː sˈaː, sˈaː sˈaː.", 1),
            ("ɲˈe-ɲ lˈen, ɲˈe-ɲ lˈen!", 2),
            ("ˈe-ɲ ˈəːj, ɗˈy2ŋ ɗˈi, ɗˈy2ŋ ɗˈi!", 2),
            ("t̪ˈoj ɗˈi", 0),
            ("xˌoŋ, xˌoŋ! t̪ˈoj ɗˈi.", 0),
            ("", 0),
        ] {
            assert_eq!(repeated_end(ph), unit, "{ph}");
        }
    }

    #[test]
    fn a_reading_with_more_syllables_than_its_repeating_text_has_a_surplus() {
        let four = "sˈaː sˈaː, sˈaː sˈaː.";
        assert_eq!(
            (3..7)
                .map(|n| heard_syllables(&said(n, 0.0).iter().map(|&x| x.into()).collect::<Vec<_>>()))
                .collect::<Vec<_>>(),
            [3, 4, 5, 6]
        );
        assert_eq!((3..7).map(|n| surplus(&said(n, 0.0), four)).collect::<Vec<_>>(), [0, 0, 1, 2]);
        // A text that does not repeat itself is not counted, and one syllable more than three said twice is an error of the count.
        assert_eq!(surplus(&said(6, 0.0), "mˈo6t̪ hˈaːj bˈaː bˈoɜn."), 0);
        assert_eq!(surplus(&said(7, 0.0), "mˈo6t̪ hˈaːj bˈaː mˈo6t̪ hˈaːj bˈaː."), 0);
        assert_eq!(surplus(&said(8, 0.0), "mˈo6t̪ hˈaːj bˈaː mˈo6t̪ hˈaːj bˈaː."), 2);
    }

    #[test]
    fn a_reading_that_stops_inside_a_word_has_a_surplus() {
        assert_eq!(surplus(&said(2, 0.3), "sˈin tʃˈaː2w."), 1);
        assert_eq!(surplus(&[], "sˈin tʃˈaː2w."), 0);
        assert_eq!(surplus(&[0.0; 4800], "sˈin tʃˈaː2w."), 0);
    }

    #[test]
    fn a_text_with_a_cue_is_not_judged() {
        assert_eq!(surplus(&said(4, 0.3), "ɗˈi, ɗˈi! <|emotion_3|>"), 0);
        assert_eq!(surplus(&said(4, 0.0), "ɗˈi, ɗˈi!"), 2);
    }

    #[test]
    fn only_a_click_is_cut_off_and_never_a_word() {
        let click = without_click(&said(2, 0.3)).unwrap();
        assert_eq!(surplus(&click, "sˈin tʃˈaː2w."), 0);
        assert!(click.len() > SR / 2);
        // "Fire, fire!" can be heard as four syllables: all of them stay.
        assert_eq!(without_click(&said(4, 0.0)), None);
        // A last word that breaks off has no silence before its end: cutting there would take the word.
        assert_eq!(without_click(&said(3, 0.0)[..SR / 2]), None);
        assert_eq!(without_click(&[]), None);
    }
}
