//! The ear of a careful reading: viet-asr (a Zipformer transducer, Apache-2.0) tells how well the sound of a reading fits the words it
//! was made from. Its tokens are mostly whole syllables with their tone, so a word read in another tone costs as much as a wrong word.

use crate::error::{Result, WorkerError};
use ortffi::{Env, Session, SessionOptions};
use std::collections::HashMap;
use std::path::Path;

const MELS: usize = 80;
/// The model hears 16 kHz; a reading is 48 kHz.
const RATE: i32 = 16_000;
/// Silence put around a reading, in samples of 16 kHz: without it the recogniser misses the word at the edge.
const PAD: (usize, usize) = (3_200, 6_400);
/// The seconds of a frame of the encoder: four rows of 10 ms.
const FRAME_S: f64 = 0.04;
extern "C" {
    fn vang_knf_fbank_lhotse(wav: *const f32, n: i32, sample_rate: i32, n_mels: i32, out: *mut f32, max: i32) -> i32;
}

/// A piece of the expected text: a token, the same word with a capital, and which word it belongs to.
struct Step {
    token: usize,
    capital: Option<usize>,
    word: usize,
}

pub struct Ear {
    env: Env,
    encoder: Session,
    decoder: Session,
    joiner: Session,
    tokens: Vec<String>,
    ids: HashMap<String, usize>,
    /// The tokens that mean no word: nothing, and the punctuation marks.
    silent: Vec<usize>,
}

fn is_mark(token: &str) -> bool {
    let token = token.trim_start_matches('▁');
    !token.is_empty() && token.chars().all(|c| ".,?!:;\"“”…-()".contains(c))
}

fn with_capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

/// Log-softmax of one row, in place.
fn log_softmax(row: &mut [f32]) {
    let top = row.iter().copied().fold(f32::MIN, f32::max);
    let sum: f64 = row.iter().map(|&x| f64::from(x - top).exp()).sum();
    let norm = top + sum.ln() as f32;
    row.iter_mut().for_each(|x| *x -= norm);
}

/// The log-probability of any of `tokens` in a row of log-probabilities.
fn log_sum<'a>(row: &[f32], tokens: impl IntoIterator<Item = &'a usize>) -> f64 {
    tokens.into_iter().map(|&t| f64::from(row[t]).exp()).sum::<f64>().max(f64::MIN_POSITIVE).ln()
}

/// 48 kHz to 16 kHz through a windowed sinc (Kaiser, beta 5, 61 taps: `scipy.signal.resample_poly(x, 1, 3)`).
pub fn to_16k(wav: &[f32]) -> Vec<f32> {
    fn bessel(x: f64) -> f64 {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..30 {
            term *= (x / 2.0 / f64::from(k)).powi(2);
            sum += term;
        }
        sum
    }
    let tap = |i: i32| {
        let (t, edge) = (f64::from(i), f64::from(i) / 30.0);
        let sinc = if i == 0 { 1.0 / 3.0 } else { (std::f64::consts::PI * t / 3.0).sin() / (std::f64::consts::PI * t) };
        sinc * bessel(5.0 * (1.0 - edge * edge).max(0.0).sqrt()) / bessel(5.0)
    };
    let taps: Vec<f64> = (-30..=30).map(tap).collect();
    let sum: f64 = taps.iter().sum();
    let at = |i: i64| usize::try_from(i).ok().and_then(|i| wav.get(i)).map_or(0.0, |&x| f64::from(x));
    (0..wav.len().div_ceil(3) as i64)
        .map(|n| (taps.iter().zip(-30..).map(|(t, k)| t * at(3 * n + k)).sum::<f64>() / sum) as f32)
        .collect()
}

impl Ear {
    /// Loads `encoder.int8.onnx`, `decoder.int8.onnx`, `joiner.int8.onnx` and `tokens.txt` from the model folder.
    pub fn load(env: &Env, options: &SessionOptions, model_dir: &Path) -> Result<Ear> {
        let open = |name: &str| Session::from_file(env, &model_dir.join(name), options);
        let listed =
            std::fs::read_to_string(model_dir.join("tokens.txt")).map_err(|e| WorkerError::py("OSError", e))?;
        let tokens: Vec<String> =
            listed.lines().map(|l| l.rsplit_once(' ').map_or(l, |(token, _)| token).to_string()).collect();
        Ok(Ear {
            env: env.clone(),
            encoder: open("encoder.int8.onnx")?,
            decoder: open("decoder.int8.onnx")?,
            joiner: open("joiner.int8.onnx")?,
            silent: (0..tokens.len()).filter(|&i| i == 0 || is_mark(&tokens[i])).collect(),
            ids: tokens.iter().enumerate().map(|(i, t)| (t.clone(), i)).collect(),
            tokens,
        })
    }

    /// How likely each of `words` (small letters, numbers written out) is at its place in a 48 kHz reading, as a log-probability, and the
    /// second where it is heard. A word of which the ear can write no letter is where the one before it is.
    pub fn listen(&self, wav: &[f32], words: &[String]) -> Result<Vec<(f64, f64)>> {
        let steps: Vec<Step> = (0..words.len()).flat_map(|word| self.steps(word, &words[word])).collect();
        let (mut heard, mut at) = (vec![(0.0, 0.0); words.len()], vec![None; words.len()]);
        for (step, (p, frame)) in steps.iter().zip(self.align(wav, &steps)?) {
            heard[step.word].0 += p;
            at[step.word].get_or_insert(frame as f64 * FRAME_S - PAD.0 as f64 / f64::from(RATE));
        }
        let mut last = 0.0;
        for (word, at) in heard.iter_mut().zip(at) {
            last = at.unwrap_or(last);
            word.1 = last;
        }
        Ok(heard)
    }

    /// Whether the ear has a token for the whole word.
    pub fn knows(&self, word: &str) -> bool {
        self.ids.contains_key(&format!("▁{word}"))
    }

    /// The encoder's frames, row after row, and the length of a row.
    fn encode(&self, wav: &[f32]) -> Result<(Vec<f32>, usize)> {
        let sound = [vec![0.0; PAD.0], to_16k(wav), vec![0.0; PAD.1]].concat();
        let most = sound.len() / 160 + 2;
        let mut mel = vec![0f32; most * MELS];
        // SAFETY: `mel` holds `most` rows of `MELS` floats, which the shim never exceeds.
        let rows = unsafe {
            vang_knf_fbank_lhotse(sound.as_ptr(), sound.len() as i32, RATE, MELS as i32, mel.as_mut_ptr(), most as i32)
        };
        let rows = usize::try_from(rows).map_err(|_| WorkerError::new("WORKER_ERROR", "The reading is too long."))?;
        let lengths = [rows as i64];
        let x = self.env.tensor(&mel[..rows * MELS], &[1, rows as i64, MELS as i64])?;
        let x_lens = self.env.tensor(&lengths, &[1])?;
        let out = self.encoder.run(&[("x", &x), ("x_lens", &x_lens)], &["encoder_out"])?;
        Ok((out[0].to_vec::<f32>()?, out[0].info()?.shape[2] as usize))
    }

    /// Log-probabilities of every token for one frame after each of the contexts, row after row.
    fn join(&self, frame: &[f32], contexts: &[f32]) -> Result<Vec<f32>> {
        let n = contexts.len() / frame.len();
        let shape = [n as i64, frame.len() as i64];
        let frames = frame.repeat(n);
        let (e, d) = (self.env.tensor(&frames, &shape)?, self.env.tensor(contexts, &shape)?);
        let mut out = self.joiner.run(&[("encoder_out", &e), ("decoder_out", &d)], &["logit"])?[0].to_vec::<f32>()?;
        out.chunks_mut(self.tokens.len()).for_each(log_softmax);
        Ok(out)
    }

    /// A word as the longest tokens that write it.
    fn steps(&self, word: usize, text: &str) -> Vec<Step> {
        let (mut left, mut steps) = (format!("▁{text}"), Vec::new());
        while !left.is_empty() {
            let ends: Vec<usize> = left.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
            match ends.iter().rev().find_map(|&end| Some((end, *self.ids.get(&left[..end])?))) {
                Some((end, token)) => {
                    steps.push(Step { token, capital: None, word });
                    left.drain(..end);
                }
                // A letter the recogniser cannot write says nothing about the reading.
                None => drop(left.drain(..ends[0])),
            }
        }
        if let [whole] = steps.as_mut_slice() {
            whole.capital = self.ids.get(&format!("▁{}", with_capital(text))).copied();
        }
        steps
    }

    /// The likeliest way through the sound that writes just `steps`: the log-probability of each at its place, and the frame.
    fn align(&self, wav: &[f32], steps: &[Step]) -> Result<Vec<(f64, usize)>> {
        let (sound, width) = self.encode(wav)?;
        // What the decoder answers after each step; it looks back two tokens.
        let (mut after, mut last) = (Vec::new(), [0i64; 2]);
        for next in steps.iter().map(|s| s.token as i64).chain([0]) {
            let out = self.decoder.run(&[("y", &self.env.tensor(&last, &[1, 2])?)], &["decoder_out"])?;
            after.extend(out[0].to_vec::<f32>()?);
            last = [last[1], next];
        }
        // best[u]: the likeliest way to have written `u` steps so far; wrote[t][u]: whether step `u - 1` was written in frame `t`.
        let n = steps.len();
        let (mut best, mut wrote, mut said) = (vec![f64::NEG_INFINITY; n + 1], Vec::new(), Vec::new());
        best[0] = 0.0;
        for frame in sound.chunks(width) {
            let rows = self.join(frame, &after)?;
            let row = |u: usize| &rows[u * self.tokens.len()..];
            let now: Vec<f64> =
                steps.iter().enumerate().map(|(u, s)| log_sum(row(u), [s.token].iter().chain(&s.capital))).collect();
            let mut here = vec![false; n + 1];
            for u in 1..=n {
                if best[u - 1] + now[u - 1] > best[u] {
                    (best[u], here[u]) = (best[u - 1] + now[u - 1], true);
                }
            }
            for (u, b) in best.iter_mut().enumerate() {
                *b += log_sum(row(u), &self.silent);
            }
            wrote.push(here);
            said.push(now);
        }
        let (mut places, mut u, mut t) = (vec![(0.0, 0); n], n, wrote.len());
        while u > 0 && t > 0 {
            if wrote[t - 1][u] {
                u -= 1;
                places[u] = (said[t - 1][u], t - 1);
            } else {
                t -= 1;
            }
        }
        Ok(places)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_keeps_its_low_tones_at_16_khz() {
        let tone =
            |hz: f64, rate: f64| (0..4800).map(move |i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32);
        let low = to_16k(&tone(440.0, 48_000.0).collect::<Vec<_>>());
        assert_eq!(low.len(), 1600);
        let want: Vec<f32> = tone(440.0, 16_000.0).take(1600).collect();
        assert!(low[20..1580].iter().zip(&want[20..]).all(|(a, b)| (a - b).abs() < 0.01));
        assert!(to_16k(&tone(11_000.0, 48_000.0).collect::<Vec<_>>())[20..1580].iter().all(|x| x.abs() < 0.01));
    }

    /// `VANG_EAR_LIST`: lines of `{"wav": 48 kHz PCM16, "words": [...]}`; prints what the ear makes of each.
    #[test]
    #[ignore = "needs the viet-asr model (VANG_EAR_MODEL)"]
    fn listens_to_a_list() {
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        let env = Env::load(&crate::health::ort_dll_path(), "ear").unwrap();
        let mut options = SessionOptions::new(&env).unwrap();
        options.intra_op_threads(4).unwrap().config_entry("session.intra_op.allow_spinning", "0").unwrap();
        let ear = Ear::load(&env, &options, Path::new(&var("VANG_EAR_MODEL"))).unwrap();
        for line in std::fs::read_to_string(var("VANG_EAR_LIST")).unwrap().lines() {
            let item: serde_json::Value = serde_json::from_str(line).unwrap();
            let bytes = std::fs::read(item["wav"].as_str().unwrap()).unwrap();
            let wav: Vec<f32> =
                bytes[44..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();
            let words: Vec<String> = serde_json::from_value(item["words"].clone()).unwrap();
            let start = std::time::Instant::now();
            let heard = ear.listen(&wav, &words).unwrap();
            let out = serde_json::json!({"wav": item["wav"], "lp": heard,
                "ms": start.elapsed().as_millis() as u64, "sound_ms": wav.len() / 48});
            println!("EAR {out}");
        }
    }
}
