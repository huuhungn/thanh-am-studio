//! The second hearing of a Vietnamese recording: `vang-diarize.exe hear` listens with a small recogniser that knows Vietnamese only,
//! in a process of its own like the speaker separation, and `join` puts its words and Whisper's transcript together.

use super::diarize::{child_command, exit_failure, in_temp_dir, write_npy, Failure};
use super::glue::STT_RATE;
use super::join::Heard;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// The recogniser hears a recording in pieces of this many seconds, cut at the quietest moment between the two.
const PIECE_S: (usize, usize) = (10, 20);
/// Energy is measured in frames of 10 ms, and a cut is the middle of the quietest 0.2 s. At least a second is left behind it.
const FRAME: usize = STT_RATE / 100;
const QUIET: usize = 10;
const LEFT: usize = 100;

/// The sample ranges the recogniser hears one by one; together they are the whole recording.
fn pieces(audio: &[f32]) -> Vec<(usize, usize)> {
    let frames: Vec<f64> =
        audio.chunks_exact(FRAME).map(|f| f.iter().map(|&v| f64::from(v) * f64::from(v)).sum()).collect();
    let loudness = |i: usize| -> f64 {
        frames[i.saturating_sub(QUIET)..(i + QUIET).min(frames.len())].iter().map(|e| e.sqrt()).sum()
    };
    let (mut out, mut start) = (Vec::new(), 0);
    while audio.len() - start > PIECE_S.1 * STT_RATE {
        let first = start / FRAME;
        let quietest = (first + PIECE_S.0 * 100..(first + PIECE_S.1 * 100).min(frames.len() - LEFT))
            .map(|i| (i, loudness(i)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("the range is not empty");
        out.push((start, quietest.0 * FRAME));
        start = quietest.0 * FRAME;
    }
    if start < audio.len() {
        out.push((start, audio.len()));
    }
    out
}

/// The words `exe` hears in `audio`, run with sherpa-onnx from `sherpa_lib`. `progress` gets the share heard so far.
pub fn hear_isolated(
    exe: &Path,
    sherpa_lib: &Path,
    audio: &[f32],
    model_dir: &str,
    folder: &Path,
    progress: &dyn Fn(f64),
) -> Result<Vec<Heard>, Failure> {
    in_temp_dir(folder, |tmp| {
        let process = |e: std::io::Error| Failure::Process(e.to_string());
        let (audio_path, words_path, spec_path) =
            (tmp.join("audio.npy"), tmp.join("words.json"), tmp.join("pieces.json"));
        write_npy(&audio_path, audio).map_err(|e| Failure::Other(e.to_string()))?;
        // In a file: the pieces of a day of sound are more than a command line takes.
        let spec = json!([model_dir, pieces(audio)]).to_string();
        std::fs::write(&spec_path, spec).map_err(|e| Failure::Other(e.to_string()))?;
        let mut child = child_command(exe, sherpa_lib)
            .arg("hear")
            .args([&audio_path, &words_path, &spec_path])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(process)?;
        let (out, mut err) = (child.stdout.take().expect("piped"), child.stderr.take().expect("piped"));
        // Both pipes are read at once, so that a full one never stops the child.
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = err.read_to_end(&mut text);
            text
        });
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(samples) = line.trim().parse::<f64>() {
                progress((samples / audio.len().max(1) as f64).clamp(0.0, 1.0));
            }
        }
        let status = child.wait().map_err(process)?;
        let errors = errors.join().unwrap_or_default();
        if !status.success() {
            return Err(exit_failure("Second hearing", status, &errors));
        }
        let unusable =
            |e: String| Failure::Process(format!("The second hearing returned no usable words (exit code 0): {e}"));
        let text = std::fs::read_to_string(&words_path).map_err(|e| unusable(e.to_string()))?;
        let value: Vec<Vec<Value>> = serde_json::from_str(&text).map_err(|e| unusable(e.to_string()))?;
        value
            .iter()
            .flatten()
            .map(|w| match (w["start"].as_f64(), w["text"].as_str(), w["p"].as_f64()) {
                (Some(start), Some(text), Some(p)) => {
                    Ok(Heard { start: (start * 100.0).round() / 100.0, text: text.into(), p: p as f32 })
                }
                _ => Err(unusable(format!("bad word {w}"))),
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_cover_the_recording_and_cut_where_it_is_quiet() {
        assert!(pieces(&[]).is_empty());
        assert_eq!(pieces(&[0.1; 100]), [(0, 100)]);
        let mut audio = vec![0.5f32; 45 * STT_RATE + 7];
        audio[13 * STT_RATE..13 * STT_RATE + STT_RATE / 2].fill(0.0);
        let cut = pieces(&audio);
        assert!((13 * STT_RATE..14 * STT_RATE).contains(&cut[0].1), "{cut:?}");
        assert_eq!((cut[0].0, cut[cut.len() - 1].1), (0, audio.len()));
        assert!(cut.windows(2).all(|w| w[0].1 == w[1].0), "{cut:?}");
        assert!(cut.iter().all(|(a, b)| b - a <= PIECE_S.1 * STT_RATE), "{cut:?}");
    }

    #[test]
    fn no_short_piece_is_left_at_the_end() {
        // Silence right before the end draws the cut there.
        for (ms, quiet_ms) in [(20_020, 200), (20_005, 5), (20_900, 60), (40_030, 30), (21_500, 900)] {
            let mut audio = vec![0.5f32; ms * STT_RATE / 1000];
            let n = audio.len();
            audio[n - quiet_ms * STT_RATE / 1000..].fill(0.0);
            let cut = pieces(&audio);
            assert!(cut.iter().all(|(a, b)| b - a >= STT_RATE - FRAME), "{ms} ms: {cut:?}");
            assert_eq!(cut[cut.len() - 1].1, n);
        }
    }

    #[test]
    fn a_child_that_cannot_run_is_a_process_failure() {
        let missing = Path::new("no-such-child.exe");
        let got = hear_isolated(missing, Path::new("."), &[0.0; 16], "model", &std::env::temp_dir(), &|_| {});
        assert!(matches!(got, Err(Failure::Process(_))), "{got:?}");
    }
}
