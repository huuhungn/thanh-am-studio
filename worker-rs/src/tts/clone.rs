//! Cloned voices: `clone_window`, `clone_reference` and `clone_preview` of `worker/main.py`, and VieNeu's enrollment of a reference
//! (`V3TurboVieNeuTTS._enroll_reference`: `_preclean_reference_audio`, then `OnnxV3LiteEngine.prepare_reference`: the 8 s cap,
//! `OnnxDenoiser.denoise`, the speaker embedding and the codec reference codes). Ported from spikes S5/S5b, where every step was
//! bitwise equal to the Python recorder on 20 references and the preview on 31/31.
//!
//! What makes each step E0 (S5 section 7.4):
//! * reference audio is read and written by the runtime's own libsndfile ([`super::sndfile`]);
//! * the three soxr resamples are FFmpeg's `aresample=resampler=soxr:precision=20` (python-soxr 1.1.0's HQ; bit-identical on every
//!   recorded call), with the FFmpeg build's `swresample` DLL pinned;
//! * the denoiser's FFTs are numpy's own pocketfft (`native/pocketfft_shim.cc`), `np.abs` of complex128 is numpy's SIMD formula with
//!   its FMA dispatch, and `atan2`/`cos`/`sin` are the dynamic C runtime's, which numpy calls too;
//! * the fbank is kaldi-native-fbank 1.23.0 (`native/knf_shim.cc`);
//! * the ONNX sessions get the engine's options (the speaker encoder is not thread-count invariant), and the preview's denoiser
//!   ORT's defaults, as `OnnxDenoiser(path)` gets them in Python.
//!
//! A case the port does not mirror (a clip too short for the denoiser's reflect padding or for one fbank frame) is `WORKER_ERROR`,
//! which the desktop reruns on the Python worker.

use super::np::{pairwise_sum, sum};
use super::sndfile::{Audio, SndFile, Subtype};
use crate::error::{Result, WorkerError};
use crate::media::{executable, spawn_capture};
use crate::paths::{contained_path, replace_with_retry};
use crate::pyfmt::tail_chars;
use ortffi::{ElementType, Env, Session, SessionOptions};
use serde_json::{json, Map, Value as Json};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Seconds of a reference that VieNeu clones from (`CLONE_SECONDS`, `_MAX_REF_SECONDS`).
const CLONE_SECONDS: f64 = 8.0;
const N_FFT: usize = 1680;
const HOP: usize = 420;
const WAV_RATE: u32 = 44100;
const FBANK_RATE: u32 = 16000;
const N_MELS: usize = 80;
const SPEAKER_MAX_SECONDS: f64 = 30.0;
const CODEC_RATE: u32 = 48000;
const CODEC_FRAME: usize = 3840;
/// The runtime's libsndfile, beside python-soundfile.
const SNDFILE_DLL: &str = "libsndfile_x64.dll";
/// SHA-256 of the FFmpeg build's `swresample-7.dll` (BtbN autobuild-2026-10-31-12-59, `setup-runtime.ps1`), which holds the libsoxr
/// that was checked bit for bit against python-soxr.
const SWRESAMPLE_SHA256: &str = "12b907ddfff765e10c3b7da1a7985513dc9282c08953259f337f952f7b8a9f2a";

fn worker_error(message: &str) -> WorkerError {
    WorkerError::new("WORKER_ERROR", message)
}

/// `VANG_CLONE_TRACE=<file>`: one JSON line per conditioning step (row K-cond), the same lines `parity/tts_trace.py` writes from
/// the Python worker: arrays as `[sha256 of their bytes, length]`, positions as integers.
pub struct Trace(Option<PathBuf>);

impl Trace {
    pub fn from_env() -> Trace {
        Trace(std::env::var_os("VANG_CLONE_TRACE").filter(|s| !s.is_empty()).map(PathBuf::from))
    }

    fn line(&self, step: &str, value: impl FnOnce() -> Json) {
        if let Some(path) = &self.0 {
            let line = json!({"step": step, "value": value()});
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    fn bytes(&self, step: &str, data: &[u8], len: usize) {
        self.line(step, || json!([Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect::<String>(), len]));
    }

    fn f32(&self, step: &str, data: &[f32]) {
        if self.0.is_some() {
            self.bytes(step, &data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(), data.len());
        }
    }

    fn ints(&self, step: &str, values: &[i64]) {
        self.line(step, || json!(values));
    }
}

/// `frames.mean(axis=1)` of interleaved float32 frames (numpy's sum starts from +0.0, which decides the sign of a zero mean).
fn mean_channels(samples: &[f32], channels: usize) -> Vec<f32> {
    samples.chunks_exact(channels).map(|c| sum(c) / channels as f32).collect()
}

/// `clone_window(audio, sr)`: `(start, end)` samples of the `CLONE_SECONDS` of mono `audio` with the most speech; all of it when not
/// longer. Float32 as numpy computes it.
fn clone_window(audio: &[f32], sr: u32) -> (usize, usize) {
    let size = (CLONE_SECONDS * f64::from(sr)) as usize;
    let hop = std::cmp::max(1, sr as usize / 50);
    if audio.len() <= size {
        return (0, audio.len());
    }
    let (count, width) = (audio.len() / hop, size / hop);
    let mut squares = vec![0.0f32; hop];
    let energy: Vec<f32> = (0..count)
        .map(|f| {
            for (s, &v) in squares.iter_mut().zip(&audio[f * hop..(f + 1) * hop]) {
                *s = v * v;
            }
            (pairwise_sum(&squares) / hop as f32 + 1e-12f32).sqrt()
        })
        .collect();
    let emax = energy.iter().copied().fold(f32::MIN, f32::max);
    let voiced: Vec<bool> = energy.iter().map(|&e| 20.0f32 * (e / emax).log10() > -35.0f32).collect();
    // np.convolve(voiced, ones(width), 'valid') over exact small integers, then the first argmax
    let mut score = Vec::with_capacity(count - width + 1);
    let mut running: i64 = voiced[..width].iter().map(|&v| i64::from(v)).sum();
    score.push(running);
    for i in 1..count - width + 1 {
        running += i64::from(voiced[i + width - 1]) - i64::from(voiced[i - 1]);
        score.push(running);
    }
    let at = (0..score.len()).fold(0, |best, i| if score[i] > score[best] { i } else { best });
    let mut start = at;
    for f in at..std::cmp::min(at + 50, score.len()) {
        if voiced[f] && !voiced[f.saturating_sub(3)..f].iter().any(|&v| v) {
            start = f.saturating_sub(2);
            break;
        }
    }
    let start = std::cmp::min(start * hop, audio.len() - size);
    (start, start + size)
}

/// The `clone_window` of each of up to `most` stretches `audio` is divided in, none shorter than a window unless it is the only one.
fn stretches(audio: &[f32], sr: u32, most: usize) -> Vec<(usize, usize)> {
    let count = (audio.len() / (CLONE_SECONDS * f64::from(sr)) as usize).clamp(1, most.max(1));
    (0..count)
        .map(|i| {
            let (from, to) =
                (audio.len() / count * i, if i + 1 == count { audio.len() } else { audio.len() / count * (i + 1) });
            let (start, end) = clone_window(&audio[from..to], sr);
            (from + start, from + end)
        })
        .collect()
}

/// `librosa.effects.trim(y, top_db=30)` (librosa 0.11) as bounds: frame RMS (2048 / 512, centred with zero padding), dB against the
/// loudest frame, the first and last frame above -30 dB. Float32 in numpy's order.
fn trim(y: &[f32]) -> (usize, usize) {
    const FRAME: usize = 2048;
    const STEP: usize = 512;
    let mut padded = vec![0.0f32; y.len() + FRAME];
    padded[FRAME / 2..FRAME / 2 + y.len()].copy_from_slice(y);
    let mut squares = vec![0.0f32; FRAME];
    let rms: Vec<f32> = (0..1 + (padded.len() - FRAME) / STEP)
        .map(|t| {
            for (s, &v) in squares.iter_mut().zip(&padded[t * STEP..t * STEP + FRAME]) {
                *s = v * v;
            }
            (pairwise_sum(&squares) / FRAME as f32).sqrt()
        })
        .collect();
    // amplitude_to_db(rms, ref=np.max, top_db=None) = 10 log10(max(amin, rms^2)) - 10 log10(max(amin, ref^2)), amin = 1e-10
    let reference = rms.iter().copied().fold(f32::MIN, |a, b| if b > a { b } else { a });
    let ref_db = 10.0f32 * 1e-10f32.max(reference * reference).log10();
    let loud: Vec<usize> =
        (0..rms.len()).filter(|&i| 10.0f32 * 1e-10f32.max(rms[i] * rms[i]).log10() - ref_db > -30.0).collect();
    match (loud.first(), loud.last()) {
        (Some(&first), Some(&last)) => (first * STEP, std::cmp::min(y.len(), (last + 1) * STEP)),
        _ => (0, 0),
    }
}

/// Python's `str(Path(path))` for the paths the desktop sends (separators only).
// shortcut: no `..`/`.`/doubled-separator folding, which desktop paths never need; port pathlib's parsing if other callers appear.
pub fn py_path(path: &str) -> String {
    path.replace('/', "\\")
}

/// What `clone_reference(path)` hands VieNeu: the decoded reference and the window it clones from, or the read error, which VieNeu's
/// own read of the file raises again at enrollment (Python passes the path on unchanged).
pub struct Crop(Result<(Audio, usize, usize)>);

impl Crop {
    /// A second of mono sound a worker has read.
    #[cfg(test)]
    pub fn of(samples: Vec<f32>) -> Self {
        let end = samples.len();
        Crop(Ok((Audio { rate: 48_000, channels: 1, samples }, 0, end)))
    }

    /// Whether `error`, met while hearing this, is the fault of the recording: it cannot be read, or nothing of it is left. Anything else (a full
    /// disk, FFmpeg that does not start) would fail with every recording.
    pub fn is_to_blame(&self, error: &WorkerError) -> bool {
        let unread = self.0.as_ref().is_err_and(|e| e.message.starts_with("LibsndfileError"));
        unread
            || ["The reference is too short", "The cleaned reference is"].iter().any(|m| error.message.starts_with(m))
    }
}

/// Reference I/O and the resampler: the runtime's libsndfile and FFmpeg's soxr.
pub struct Io {
    snd: SndFile,
    ffmpeg: String,
}

impl Io {
    /// The runtime's libsndfile (`site_packages\_soundfile_data`) and the FFmpeg `ffmpeg_path` names (else `VANG_FFMPEG`), whose
    /// `swresample` DLL must match its pin.
    pub fn load(site_packages: &Path, ffmpeg_path: Option<&str>) -> Result<Io> {
        let snd = SndFile::load_pinned(&site_packages.join("_soundfile_data").join(SNDFILE_DLL))?;
        let ffmpeg = executable("ffmpeg", ffmpeg_path)?;
        let swr = Path::new(&ffmpeg).with_file_name("swresample-7.dll");
        let hex: String = std::fs::read(&swr)
            .map(|b| Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect())
            .unwrap_or_default();
        if hex != SWRESAMPLE_SHA256 {
            return Err(WorkerError::new(
                "RUNTIME_MISSING",
                format!("{} is not the pinned FFmpeg build (SHA-256 {hex}).", swr.display()),
            ));
        }
        Ok(Io { snd, ffmpeg })
    }

    /// `soxr.resample(x, in_rate, out_rate)` (python-soxr HQ) through FFmpeg's soxr.
    fn resample(&self, x: &[f32], in_rate: u32, out_rate: u32, trace: &Trace) -> Result<Vec<f32>> {
        let args: Vec<String> = [
            self.ffmpeg.as_str(),
            "-nostdin",
            "-v",
            "error",
            "-f",
            "f32le",
            "-ar",
            &in_rate.to_string(),
            "-ac",
            "1",
            "-i",
            "pipe:0",
            "-af",
            &format!("aresample={out_rate}:resampler=soxr:precision=20"),
            "-f",
            "f32le",
            "-ar",
            &out_rate.to_string(),
            "-ac",
            "1",
            "pipe:1",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let input: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
        let out = spawn_capture(&args, Some(&input))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(worker_error(&format!("Resampling failed: {}", tail_chars(&stderr, 2500))));
        }
        let y: Vec<f32> = out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        trace.f32(&format!("soxr_{in_rate}_{out_rate}"), &y);
        Ok(y)
    }

    /// `clone_reference(path)`, `path` as `str(Path(...))` gives it.
    pub fn crop(&self, path: &str, trace: &Trace) -> Crop {
        Crop(self.snd.read(path).map(|audio| {
            trace.f32("decode", &audio.samples);
            trace.ints("decode_format", &[i64::from(audio.rate), audio.channels as i64]);
            let (start, end) = clone_window(&mean_channels(&audio.samples, audio.channels), audio.rate);
            trace.ints("window", &[start as i64, end as i64]);
            (audio, start, end)
        }))
    }

    /// The recording in up to `most` stretches of equal length, `CLONE_SECONDS` or more each, every one cut as `crop` cuts a recording.
    pub fn crops(&self, path: &str, most: usize, trace: &Trace) -> Vec<Crop> {
        let audio = match self.snd.read(path) {
            Ok(audio) => audio,
            Err(e) => return vec![Crop(Err(e))],
        };
        let (rate, channels) = (audio.rate, audio.channels);
        stretches(&mean_channels(&audio.samples, channels), rate, most)
            .into_iter()
            .map(|(start, end)| {
                let samples = audio.samples[start * channels..end * channels].to_vec();
                trace.ints("window", &[start as i64, end as i64]);
                Crop(Ok((Audio { rate, channels, samples }, 0, end - start)))
            })
            .collect()
    }

    /// `_preclean_reference_audio` of what `clone_reference` returned (channel mean, trim, a PCM_16 WAV), then `_load_mono` of that
    /// file: the mono clip VieNeu goes on with, and its rate.
    fn cleaned(&self, crop: &Crop, trace: &Trace) -> Result<(Vec<f32>, u32)> {
        let (audio, start, end) = crop.0.as_ref().map(|(a, s, e)| (a, *s, *e)).map_err(Clone::clone)?;
        let (rate, channels) = (audio.rate, audio.channels);
        // The crop is a FLOAT WAV in Python, which reads back exactly; read with always_2d=False, a mono clip is not averaged.
        let frames = audio.samples.len() / channels;
        let crop =
            if end - start >= frames { &audio.samples[..] } else { &audio.samples[start * channels..end * channels] };
        let mono = if channels > 1 { mean_channels(crop, channels) } else { crop.to_vec() };
        trace.f32("trim_in", &mono);
        let (t0, t1) = trim(&mono);
        trace.ints("trim", &[t0 as i64, t1 as i64]);
        let file = std::env::temp_dir().join(format!("clone-trim-{}.wav", uuid::Uuid::new_v4()));
        let file_str = file.to_string_lossy().into_owned();
        let back = (|| {
            self.snd.write(&file_str, &mono[t0..t1], rate, Subtype::Pcm16)?;
            if trace.0.is_some() {
                let bytes = std::fs::read(&file).map_err(|e| WorkerError::py("OSError", e))?;
                trace.bytes("pcm16_file", &bytes, bytes.len());
            }
            self.snd.read(&file_str)
        })();
        let _ = std::fs::remove_file(&file);
        let back = back?;
        Ok((mean_channels(&back.samples, back.channels), back.rate))
    }
}

/// `sum += x` per column, then `/ rows`: `features.mean(axis=0)` of a `(rows, n)` float32 matrix, subtracted from every row.
fn mean_norm(features: &mut [f32], n: usize) {
    let rows = features.len() / n;
    let mut mean = vec![0.0f32; n];
    for row in features.chunks_exact(n) {
        for (m, v) in mean.iter_mut().zip(row) {
            *m += v;
        }
    }
    for m in &mut mean {
        *m /= rows as f32;
    }
    for row in features.chunks_exact_mut(n) {
        for (v, m) in row.iter_mut().zip(&mean) {
            *v -= m;
        }
    }
}

extern "C" {
    fn vang_knf_fbank(wav: *const f32, n: i32, sample_rate: i32, n_mels: i32, out: *mut f32, max_frames: i32) -> i32;
    fn vang_pf_rfft_f64(input: *const f64, rows: usize, npts: usize, out: *mut f64, fct: f64) -> i32;
    fn vang_pf_irfft_f32(input: *const f32, rows: usize, nin: usize, nout: usize, out: *mut f32, fct: f32) -> i32;
}

/// `_kaldi_fbank(wav, 16000, 80, 0.0)`: the raw `(frames, 80)` features.
fn kaldi_fbank(wav: &[f32]) -> Result<Vec<f32>> {
    let max_frames = wav.len() / 160 + 4;
    let mut out = vec![0.0f32; max_frames * N_MELS];
    // SAFETY: `wav` holds `wav.len()` floats and `out` `max_frames * N_MELS`; the shim writes at most that many.
    let frames = unsafe {
        vang_knf_fbank(
            wav.as_ptr(),
            wav.len() as i32,
            FBANK_RATE as i32,
            N_MELS as i32,
            out.as_mut_ptr(),
            max_frames as i32,
        )
    };
    if frames <= 0 {
        return Err(worker_error("The reference is too short for one fbank frame."));
    }
    out.truncate(frames as usize * N_MELS);
    Ok(out)
}

/// numpy's dispatch for `np.abs(complex128)` lands on a target with fused multiply-add: X86_V3 or V4 (AVX2, FMA3, F16C, BMI1/2,
/// LZCNT, MOVBE); the X86_V2 baseline has none.
fn numpy_abs_is_fused() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("f16c")
        && std::arch::is_x86_feature_detected!("bmi1")
        && std::arch::is_x86_feature_detected!("bmi2")
        && std::arch::is_x86_feature_detected!("lzcnt")
        && std::arch::is_x86_feature_detected!("movbe")
}

/// numpy's SIMD `np.abs` of a finite complex128 (`simd_cabsolute_f64`): `larger * sqrt(1 + (smaller / larger)^2)`, the multiply-add
/// fused when numpy's target has FMA.
fn np_cabs(re: f64, im: f64, fused: bool) -> f64 {
    let (re, im) = (re.abs(), im.abs());
    let (larger, smaller) = (re.max(im), re.min(im));
    let ratio = if larger == 0.0 { 0.0 } else { smaller / larger };
    let s = if fused { ratio.mul_add(ratio, 1.0) } else { ratio * ratio + 1.0 };
    s.sqrt() * larger
}

/// `sep_mag * (sep_cos + 1j * sep_sin)` in complex64 as numpy evaluates it (each operand promoted to `x + 0j`), signed zeros included.
fn np_complex_product(m: f32, c: f32, s: f32) -> (f32, f32) {
    let (t_re, t_im) = (0.0f32 * s - 1.0 * 0.0, 0.0f32 * 0.0 + 1.0 * s);
    let (u_re, u_im) = (c + t_re, 0.0f32 + t_im);
    (m * u_re - 0.0 * u_im, m * u_im + 0.0 * u_re)
}

#[cfg(test)]
thread_local! {
    /// Every denoiser output on this thread, as the Python test captures `OnnxDenoiser.denoise`.
    pub static DENOISED: std::cell::RefCell<Vec<Vec<f32>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `OnnxDenoiser` (`vieneu/_v3_turbo_engine/onnx_denoiser.py`).
pub struct Denoiser {
    env: Env,
    session: Session,
    outputs: Vec<String>,
    /// `_WIN`: `0.5 - 0.5 * np.cos(2 * np.pi * np.arange(N_FFT) / N_FFT)`.
    window: Vec<f64>,
}

impl Denoiser {
    /// `OnnxDenoiser(path, sess_options)`.
    pub fn new(env: &Env, onnx: &Path, options: &SessionOptions) -> Result<Denoiser> {
        let session = Session::from_file(env, onnx, options)?;
        let outputs = session.outputs().iter().map(|o| o.name.clone()).collect();
        let window =
            (0..N_FFT).map(|n| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / N_FFT as f64).cos()).collect();
        Ok(Denoiser { env: env.clone(), session, outputs, window })
    }

    /// `denoise(wav, sr)`: float32 mono at 44.1 kHz.
    fn denoise(&self, io: &Io, wav: &[f32], sr: u32, trace: &Trace) -> Result<Vec<f32>> {
        trace.f32("den_wav", wav);
        let wav = if sr == WAV_RATE { wav.to_vec() } else { io.resample(wav, sr, WAV_RATE, trace)? };
        let length = wav.len();
        if length == 0 {
            return Err(worker_error("The cleaned reference is empty."));
        }
        // abs_max is a Python float: float32 in `wav / abs_max`, float64 in `o * abs_max`
        let abs_max = f64::from(wav.iter().fold(0.0f32, |m, &v| m.max(v.abs()))).max(1e-7);
        let mut w: Vec<f32> = wav.iter().map(|&v| v / abs_max as f32).collect();
        w.extend(std::iter::repeat(0.0).take(441));
        // _forward: _normalize, _stft, abs/angle/cos/sin, _core, _istft
        let divisor = w.iter().fold(0.0f32, |m, &v| m.max(v.abs())) + 1e-7f32;
        let x: Vec<f32> = w.iter().map(|&v| v / divisor).collect();
        if x.len() <= N_FFT / 2 {
            return Err(worker_error("The cleaned reference is too short for the denoiser."));
        }
        let (mag, cos, sin, frames) = self.stft(&x);
        trace.f32("den_mag", &mag);
        trace.f32("den_cos", &cos);
        trace.f32("den_sin", &sin);
        let shape = [1, (N_FFT / 2 + 1) as i64, frames as i64];
        let (v_mag, v_cos, v_sin) =
            (self.env.tensor(&mag, &shape)?, self.env.tensor(&cos, &shape)?, self.env.tensor(&sin, &shape)?);
        let names: Vec<&str> = self.outputs.iter().map(String::as_str).collect();
        let outs = self.session.run(&[("mag", &v_mag), ("cos", &v_cos), ("sin", &v_sin)], &names)?;
        let (sep_mag, sep_cos, sep_sin) =
            (outs[0].to_vec::<f32>()?, outs[1].to_vec::<f32>()?, outs[2].to_vec::<f32>()?);
        trace.f32("den_sep_mag", &sep_mag);
        trace.f32("den_sep_cos", &sep_cos);
        trace.f32("den_sep_sin", &sep_sin);
        let o = self.istft(&sep_mag, &sep_cos, &sep_sin, frames, x.len())?;
        let out: Vec<f32> = o[..length].iter().map(|&v| (v * abs_max) as f32).collect();
        trace.f32("den_out", &out);
        #[cfg(test)]
        DENOISED.with_borrow_mut(|d| d.push(out.clone()));
        Ok(out)
    }

    /// `_stft(x)` (reflect padding, periodic Hann, float64 rfft, last frame dropped), then `np.abs`, `np.angle`, `np.cos`, `np.sin`,
    /// cast to float32 for `_core`: `(mag, cos, sin)` as `(841, frames)` row-major, and `frames`.
    fn stft(&self, x: &[f32]) -> (Vec<f32>, Vec<f32>, Vec<f32>, usize) {
        let (pad, n) = (N_FFT / 2, x.len());
        let mut xp = Vec::with_capacity(n + 2 * pad);
        xp.extend((1..=pad).rev().map(|i| x[i]));
        xp.extend_from_slice(x);
        xp.extend((1..=pad).map(|i| x[n - 1 - i]));
        let frames = (xp.len() - N_FFT) / HOP; // 1 + (len - N_FFT) // HOP frames, the last one dropped
        let bins = N_FFT / 2 + 1;
        let mut windowed = vec![0.0f64; frames * N_FFT];
        for t in 0..frames {
            for i in 0..N_FFT {
                windowed[t * N_FFT + i] = f64::from(xp[t * HOP + i]) * self.window[i];
            }
        }
        let mut spec = vec![0.0f64; frames * bins * 2];
        // SAFETY: `windowed` holds `frames * N_FFT` doubles and `spec` `frames * bins` complex values.
        let rc = unsafe { vang_pf_rfft_f64(windowed.as_ptr(), frames, N_FFT, spec.as_mut_ptr(), 1.0) };
        assert_eq!(rc, 0, "pocketfft rfft failed");
        let fused = numpy_abs_is_fused();
        let (mut mag, mut cos, mut sin) =
            (vec![0f32; bins * frames], vec![0f32; bins * frames], vec![0f32; bins * frames]);
        for t in 0..frames {
            for k in 0..bins {
                let (re, im) = (spec[(t * bins + k) * 2], spec[(t * bins + k) * 2 + 1]);
                let phi = im.atan2(re);
                mag[k * frames + t] = np_cabs(re, im, fused) as f32;
                cos[k * frames + t] = phi.cos() as f32;
                sin[k * frames + t] = phi.sin() as f32;
            }
        }
        (mag, cos, sin, frames)
    }

    /// `_istft(sep_mag * (sep_cos + 1j * sep_sin), out_len)`: the last frame repeated, float32 irfft (numpy 2 for complex64), the
    /// window, float64 overlap-add and window-sum normalisation.
    fn istft(
        &self,
        sep_mag: &[f32],
        sep_cos: &[f32],
        sep_sin: &[f32],
        frames: usize,
        out_len: usize,
    ) -> Result<Vec<f64>> {
        let bins = N_FFT / 2 + 1;
        let t_total = frames + 1;
        let siglen = N_FFT + HOP * (t_total - 1);
        let mut spec = vec![0.0f32; t_total * bins * 2];
        for i in 0..t_total {
            let src = std::cmp::min(i, frames - 1);
            for k in 0..bins {
                let (re, im) =
                    np_complex_product(sep_mag[k * frames + src], sep_cos[k * frames + src], sep_sin[k * frames + src]);
                spec[(i * bins + k) * 2] = re;
                spec[(i * bins + k) * 2 + 1] = im;
            }
        }
        let mut time = vec![0.0f32; t_total * N_FFT];
        let fct = (1.0f64 / N_FFT as f64) as f32;
        // SAFETY: `spec` holds `t_total * bins` complex values and `time` `t_total * N_FFT` floats.
        let rc = unsafe { vang_pf_irfft_f32(spec.as_ptr(), t_total, bins, N_FFT, time.as_mut_ptr(), fct) };
        if rc != 0 {
            return Err(worker_error("pocketfft irfft failed"));
        }
        let (mut out, mut wsum) = (vec![0.0f64; siglen], vec![0.0f64; siglen]);
        let w2: Vec<f64> = self.window.iter().map(|w| w * w).collect();
        for i in 0..t_total {
            for j in 0..N_FFT {
                out[i * HOP + j] += f64::from(time[i * N_FFT + j]) * self.window[j];
                wsum[i * HOP + j] += w2[j];
            }
        }
        let pad = N_FFT / 2;
        let mut res: Vec<f64> = (pad..siglen - pad).map(|j| out[j] / wsum[j].max(1e-11)).collect();
        res.resize(out_len, 0.0);
        Ok(res)
    }
}

/// `OnnxSpeakerEncoder.embed`: 30 s cap, extract_speaker_fbank (16 kHz, 80 bins, mean norm), the encoder.
fn embed(env: &Env, speaker: &Session, io: &Io, wav: &[f32], rate: u32, trace: &Trace) -> Result<Vec<f32>> {
    let capped = &wav[..wav.len().min((f64::from(rate) * SPEAKER_MAX_SECONDS) as usize)];
    let at16 = io.resample(capped, rate, FBANK_RATE, trace)?;
    let mut fbank = kaldi_fbank(&at16)?;
    trace.f32("fbank_raw", &fbank);
    mean_norm(&mut fbank, N_MELS);
    trace.f32("fbank", &fbank);
    let input = env.tensor(&fbank, &[1, (fbank.len() / N_MELS) as i64, N_MELS as i64])?;
    let (input_name, name) = (speaker.inputs()[0].name.clone(), speaker.outputs()[0].name.clone());
    let emb = speaker.run(&[(&input_name, &input)], &[&name])?[0].to_vec::<f32>()?;
    trace.f32("embedding", &emb);
    Ok(emb)
}

/// The sessions enrollment needs besides the engine's: the denoiser, the speaker and codec encoders, all with the engine's session
/// options (`self._so` in Python).
pub struct Enroller {
    env: Env,
    denoiser: Denoiser,
    speaker: Session,
    codec: Session,
}

impl Enroller {
    /// Loads the three sessions from the model folder (`backbone\denoiser.onnx`, `backbone\speaker_encoder.onnx`,
    /// `codec\moss_audio_tokenizer_encode.onnx`).
    pub fn load(env: &Env, options: &SessionOptions, model_dir: &Path) -> Result<Enroller> {
        let backbone = model_dir.join("backbone");
        Ok(Enroller {
            denoiser: Denoiser::new(env, &backbone.join("denoiser.onnx"), options)?,
            speaker: Session::from_file(env, &backbone.join("speaker_encoder.onnx"), options)?,
            codec: Session::from_file(env, &model_dir.join("codec").join("moss_audio_tokenizer_encode.onnx"), options)?,
            env: env.clone(),
        })
    }

    /// `_enroll_reference(<the crop>, denoise=True, use_ref_codes=True)`: the 192-d speaker embedding and the reference codes
    /// `(T, 16)` row-major.
    pub fn enroll(&self, io: &Io, crop: &Crop, trace: &Trace) -> Result<(Vec<f32>, Vec<i64>)> {
        let clean = self.clean(io, crop, trace)?;
        Ok((self.embedding(io, &clean, trace)?, self.codes(io, &clean, trace)?))
    }

    /// The seconds of the crop that make a voice, without noise, at 44.1 kHz.
    pub fn clean(&self, io: &Io, crop: &Crop, trace: &Trace) -> Result<Vec<f32>> {
        let (mut wav, sr) = io.cleaned(crop, trace)?;
        wav.truncate((CLONE_SECONDS * f64::from(sr)) as usize);
        self.denoiser.denoise(io, &wav, sr, trace)
    }

    /// The speaker embedding of 44.1 kHz sound.
    pub fn embedding(&self, io: &Io, clean: &[f32], trace: &Trace) -> Result<Vec<f32>> {
        embed(&self.env, &self.speaker, io, clean, WAV_RATE, trace)
    }

    /// The reference codes of 44.1 kHz sound.
    pub fn codes(&self, io: &Io, clean: &[f32], trace: &Trace) -> Result<Vec<i64>> {
        // _encode_ref_wav: 48 kHz, zero-padded to whole codec frames, the same signal on two channels, cut to n_padded / 3840 frames
        let mut wav48 = io.resample(clean, WAV_RATE, CODEC_RATE, trace)?;
        if wav48.len() % CODEC_FRAME != 0 {
            wav48.resize(wav48.len() + CODEC_FRAME - wav48.len() % CODEC_FRAME, 0.0);
        }
        let n_frames = wav48.len() / CODEC_FRAME;
        let stereo = [wav48.as_slice(), wav48.as_slice()].concat();
        let lengths = [wav48.len() as i32];
        let (wave, lens) = (self.env.tensor(&stereo, &[1, 2, wav48.len() as i64])?, self.env.tensor(&lengths, &[1])?);
        let name = self.codec.outputs()[0].name.clone();
        let out = self.codec.run(&[("waveform", &wave), ("input_lengths", &lens)], &[&name])?;
        let info = out[0].info()?;
        let flat: Vec<i64> = match info.element {
            ElementType::I64 => out[0].to_vec::<i64>()?,
            ElementType::I32 => out[0].to_vec::<i32>()?.into_iter().map(i64::from).collect(),
            other => return Err(worker_error(&format!("Unexpected codec output type {other:?}."))),
        };
        let n_vq = info.shape.last().copied().unwrap_or(1).max(1) as usize;
        let codes = flat[..n_frames.min(flat.len() / n_vq) * n_vq].to_vec();
        trace.line("codes", || {
            let bytes: Vec<u8> = codes.iter().flat_map(|c| c.to_le_bytes()).collect();
            json!([Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(), codes.len()])
        });
        Ok(codes)
    }
}

/// The SHA-256 that opens a kept enrollment: of the model pack it was made with and of the numbers themselves.
fn seal(model_dir: &Path, body: &[u8]) -> std::io::Result<[u8; 32]> {
    let pack = std::fs::read(model_dir.join("installed.json"))?;
    Ok(Sha256::new().chain_update(pack).chain_update(body).finalize().into())
}

/// The enrollment an earlier request left at `path` ([`remember`]), or nothing when the file is missing, damaged or of another model pack.
pub fn recall(path: &Path, model_dir: &Path) -> Option<(Vec<f32>, Vec<i64>)> {
    let file = std::fs::read(path).ok()?;
    let (sum, body) = file.split_at_checked(32)?;
    if sum != seal(model_dir, body).ok()? {
        return None;
    }
    let (count, rest) = body.split_first_chunk::<4>()?;
    let (emb, codes) = rest.split_at_checked(u32::from_le_bytes(*count) as usize * 4)?;
    Some((
        emb.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
        codes.chunks_exact(8).map(|b| i64::from_le_bytes(b.try_into().expect("8 bytes"))).collect(),
    ))
}

/// Keeps an enrollment for the next request: loading the three sessions and running them takes longer than reading a sentence. A file
/// that cannot be written only means enrolling again.
pub fn remember(path: &Path, model_dir: &Path, emb: &[f32], codes: &[i64]) -> std::io::Result<()> {
    let mut body = (emb.len() as u32).to_le_bytes().to_vec();
    body.extend(emb.iter().flat_map(|v| v.to_le_bytes()));
    body.extend(codes.iter().flat_map(|v| v.to_le_bytes()));
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    // Two requests may keep the same voice at once.
    let partial = path.with_file_name(format!("{}.part", uuid::Uuid::new_v4()));
    let kept = std::fs::write(&partial, [&seal(model_dir, &body)?[..], &body].concat())
        .and_then(|()| replace_with_retry(&partial, path));
    if kept.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    kept
}

/// `clone_preview(payload, output_dir, progress)`: the reference as a cloned `tts` enrolls it (the `clone_reference` crop, VieNeu's
/// silence trim, its first 8 s and its denoiser), saved as a 44.1 kHz PCM_24 WAV.
pub fn clone_preview(
    payload: &Map<String, Json>,
    output_dir: &Path,
    progress: &dyn Fn(f64, &str),
    site_packages: &Path,
) -> Result<Json> {
    let type_error = || WorkerError::py("TypeError", "expected str, bytes or os.PathLike object");
    // `x or default` for a str value; another truthy value is not a path
    let text_or = |key: &str, default: String| match payload.get(key) {
        Some(Json::String(s)) if !s.is_empty() => Ok(s.clone()),
        Some(v) if crate::pyfmt::truthy(v) => Err(type_error()),
        _ => Ok(default),
    };
    let model_dir = match payload.get("model_path") {
        None => PathBuf::new(),
        Some(Json::String(s)) => PathBuf::from(s),
        Some(_) => return Err(type_error()),
    };
    crate::download::verify_model(&model_dir, Some("vieneu-v3"))?;
    let reference = text_or("reference_path", String::new())?;
    if reference.is_empty() || !Path::new(&reference).is_file() {
        return Err(WorkerError::new("INPUT_MISSING", "Reference voice file is missing."));
    }
    // Python imports soundfile and onnxruntime here
    let io = Io::load(site_packages, None)?;
    let env = Env::load(&crate::health::ort_dll_path(), "vang-clone")?;
    std::fs::create_dir_all(output_dir).map_err(|e| WorkerError::py("OSError", e))?;
    let final_path = contained_path(output_dir, &text_or("output_name", format!("{}.wav", uuid::Uuid::new_v4()))?)?;
    let stem = final_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let partial = final_path.with_file_name(format!("{stem}.partial.wav"));
    progress(0.1, "Cleaning the voice sample");
    let trace = Trace::from_env();
    let result = (|| -> Result<usize> {
        let (mut wav, sr) = io.cleaned(&io.crop(&py_path(&reference), &trace), &trace)?;
        wav.truncate((CLONE_SECONDS * f64::from(sr)) as usize);
        // OnnxDenoiser(path): ORT's default session options
        let denoiser =
            Denoiser::new(&env, &model_dir.join("backbone").join("denoiser.onnx"), &SessionOptions::new(&env)?)?;
        let clean = denoiser.denoise(&io, &wav, sr, &trace)?;
        io.snd.write(&partial.to_string_lossy(), &clean, WAV_RATE, Subtype::Pcm24)?;
        replace_with_retry(&partial, &final_path).map_err(|e| WorkerError::py("OSError", e))?;
        Ok(clean.len())
    })();
    let _ = std::fs::remove_file(&partial);
    let samples = result?;
    Ok(json!({"path": final_path.to_string_lossy(), "duration_ms": (samples as f64 / 44.1).round_ties_even() as i64,
        "sample_rate": WAV_RATE}))
}

/// The most recordings one voice holds; the desktop has the same limit (`MAX_RECORDINGS` in store.rs).
pub const MAX_RECORDINGS: usize = 20;
/// Two recordings whose speaker embeddings are less alike than this (cosine) do not sound like one person. Measured on 19 VIVOS speakers,
/// clean, noisy, echoing and clipped: 1 of 486 pairs of one person is under it, 2.7 % of 6,400 pairs of two persons are not.
pub const SAME_PERSON: f32 = 0.5;

/// Speech under this level (dB of full scale) makes a voice less like its owner.
const QUIET_DB: f32 = -50.0;
/// The share of samples at the top from which a recording is distorted enough to hear it in the voice.
const CLIPPED: f32 = 0.05;
/// A channel this far (in dB) under the mean of all is not the one the voice is on.
const UNUSED_DB: f32 = 10.0;
/// What the denoiser takes out of a recording, against all of it: more is noise.
const NOISY_DB: f64 = -13.0;
/// Less speech than this is too little for a voice.
const SHORT_SECONDS: f64 = 3.0;

/// How loud speech is in `x`, in dB of full scale: the level 5 % of its 20 ms stretches are over, without a constant offset, which is no sound.
fn speech_level(x: &[f32], rate: u32) -> f32 {
    let mut power: Vec<f32> = x
        .chunks_exact(std::cmp::max(1, rate as usize / 50))
        .map(|f| {
            let mean = f.iter().sum::<f32>() / f.len() as f32;
            f.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / f.len() as f32
        })
        .collect();
    power.sort_by(f32::total_cmp);
    10.0 * power.get(power.len() * 95 / 100).map_or(1e-12, |p| p.max(1e-12)).log10()
}

/// The share of one channel within a tenth of its top. Speech only touches the top, a cut wave stays there: also after MP3 or AAC, which leave it
/// uneven, and when the level was turned down afterwards. The top is what 1 sample in 200 is over, so that neither a click nor the peaks a codec
/// puts on a cut wave count as one, and both are measured from the middle of the wave, as a microphone may add a constant offset. Peaks over full
/// scale do not fit into the 16 bits the voice is cloned from.
fn at_the_top(mut x: Vec<f32>) -> f32 {
    let n = x.len();
    if n == 0 {
        return 0.0;
    }
    x.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
    let mean = x.iter().sum::<f32>() / n as f32;
    x.iter_mut().for_each(|v| *v = (*v - mean).abs());
    let top = *x.select_nth_unstable_by(n - 1 - n / 200, f32::total_cmp).1;
    x.iter().filter(|&&v| v > 0.0 && v >= 0.9 * top).count() as f32 / n as f32
}

impl Crop {
    /// What makes a voice of this recording worse, in the seconds the voice is cloned from and before the denoiser: `quiet`, `clipped`, `short` or
    /// nothing worth a word. An unreadable recording has an error instead.
    pub fn problem(&self) -> Option<&'static str> {
        let (audio, start, end) = self.0.as_ref().ok()?;
        let channels = audio.channels;
        let heard = &audio.samples[start * channels..end * channels];
        let mono = mean_channels(heard, channels);
        let (from, to) = trim(&mono);
        // First, as the last bits of a silent file look like a cut wave. Without the silence around it, in which a few words are lost.
        let level = speech_level(&mono[from..to], audio.rate);
        if level < QUIET_DB {
            return Some("quiet");
        }
        // Each channel by itself: the mean of two that are cut at different moments has no flat top. But one the voice is not on has only hum or
        // the last bits, which stay near their top too, and nobody hears it in the mean.
        let cut = |c: usize| {
            let one: Vec<f32> = heard.iter().skip(c).step_by(channels).copied().collect();
            speech_level(&one, audio.rate) > level - UNUSED_DB && at_the_top(one) > CLIPPED
        };
        if (0..channels).any(cut) {
            return Some("clipped");
        }
        (((to - from) as f64) < SHORT_SECONDS * f64::from(audio.rate)).then_some("short")
    }
}

/// Whether the denoiser takes so much out of the sound a voice is cloned from that it must have been noisy; `left` is what it left of `wav`.
/// Measured on 69 people the limit was not set with: 97 % of the recordings with noise 5 or 10 dB under the speech are over it, and none of 75
/// with quiet pauses (echo and a telephone among them); only short sounds such as a bird call are missed.
fn noisy(wav: &[f32], left: &[f32]) -> bool {
    let power = |x: &mut dyn Iterator<Item = f32>| x.map(|v| f64::from(v * v)).sum::<f64>();
    let taken = power(&mut wav.iter().zip(left).map(|(w, l)| w - l));
    taken > power(&mut wav.iter().take(left.len()).copied()) * 10f64.powf(NOISY_DB / 10.0)
}

/// The recording most like all the others together, the first one of equals, among those `fit` to lead. `like[i][j]` is the cosine of recordings
/// i and j; an unreadable one has no row. Of recordings of unequal quality it is the clearest: noise, echo and clipping each move an embedding
/// their own way.
pub fn middle(like: &[Option<Vec<f32>>], fit: impl Fn(usize) -> bool) -> Option<usize> {
    let total = |i: usize| like[i].as_ref().map(|row| row.iter().sum::<f32>());
    (0..like.len()).filter(|&i| like[i].is_some() && fit(i)).fold(None, |best, i| match best {
        Some(b) if total(i) <= total(b).map(|t| t + 1e-4) => best,
        _ => Some(i),
    })
}

/// The recording to read from: the `middle` one of those without a problem, else of those that are only quiet (the engine evens the level out), else
/// of all. Of three or more it must sound like the person the `middle` one of all is: two clipped recordings of one person do not make way for a
/// good one of somebody else.
fn leader(like: &[Option<Vec<f32>>], problems: &[Option<&str>]) -> Option<usize> {
    let all = middle(like, |_| true)?;
    let several = like.iter().flatten().count() > 2;
    let same = |i: usize| like[i].as_ref().is_some_and(|row| row[all] >= SAME_PERSON);
    let of = |problem| middle(like, |i| problems[i] == problem && (!several || same(i)));
    of(None).or_else(|| of(Some("quiet"))).or(Some(all))
}

/// Which recordings do not sound like the person of the one that leads (so of two that differ it is the second).
fn odd_ones(like: &[Option<Vec<f32>>], lead: Option<usize>) -> Vec<bool> {
    like.iter().map(|row| row.as_ref().zip(lead).is_some_and(|(r, m)| r[m] < SAME_PERSON)).collect()
}

/// `voice_match`: whether the recordings of one voice are good enough (`Crop::problem`) and sound like one person, by the speaker embedding of the
/// seconds each would be enrolled with. Without the denoiser: measured, the comparison is no worse without it. What it would take out only tells
/// whether a recording without another problem is `noisy`.
/// One recording alone is compared with nothing and needs no model; without the voice pack nothing is said of noise.
/// `{"recordings": [{"odd": bool, "error": null | str, "problem": null | "quiet" | "clipped" | "short" | "noisy"}], "best": index | null, "similarity": [[cosine]]}`,
/// in the order of `reference_paths`; `best` is the `leader`.
pub fn voice_match(payload: &Map<String, Json>, progress: &dyn Fn(f64, &str), site_packages: &Path) -> Result<Json> {
    let model_dir = PathBuf::from(payload.get("model_path").and_then(Json::as_str).unwrap_or_default());
    let listed = payload.get("reference_paths").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    let paths: Vec<&str> = listed.iter().filter_map(Json::as_str).collect();
    if paths.len() != listed.len() || !(1..=MAX_RECORDINGS).contains(&paths.len()) {
        return Err(WorkerError::new("INVALID_REQUEST", "reference_paths must list 1..20 recordings."));
    }
    let models = || -> Result<(Session, Denoiser, Env)> {
        crate::download::verify_model(&model_dir, Some("vieneu-v3"))?;
        let env = Env::load(&crate::health::ort_dll_path(), "vang-clone")?;
        let (backbone, options) = (model_dir.join("backbone"), SessionOptions::new(&env)?);
        let speaker = Session::from_file(&env, &backbone.join("speaker_encoder.onnx"), &options)?;
        Ok((speaker, Denoiser::new(&env, &backbone.join("denoiser.onnx"), &options)?, env))
    };
    let models = if paths.len() > 1 { Some(models()?) } else { models().ok() };
    let io = Io::load(site_packages, None)?;
    let trace = Trace(None);
    let (problems, heard): (Vec<Option<&str>>, Vec<Result<Vec<f32>>>) = paths
        .iter()
        .enumerate()
        .map(|(i, path)| {
            progress(0.1 + 0.9 * i as f64 / paths.len() as f64, "Comparing the recordings");
            let crop = io.crop(&py_path(path), &trace);
            let problem = crop.problem();
            let voice = || -> Result<(Vec<f32>, bool)> {
                let (mut wav, sr) = io.cleaned(&crop, &trace)?;
                wav.truncate((CLONE_SECONDS * f64::from(sr)) as usize);
                // Silence would be a person of its own, and lead a voice of two recordings.
                if wav.iter().all(|v| v.abs() < 1e-3) {
                    return Err(WorkerError::new("INVALID_AUDIO", "The recording is silent."));
                }
                let Some((speaker, denoiser, env)) = &models else { return Ok((vec![1.0], false)) };
                // At 16 kHz, as the limit was measured. A sound that cannot be looked at gets no word.
                let noise = || -> Result<bool> {
                    let wav = io.resample(&wav, sr, FBANK_RATE, &trace)?;
                    let clean = denoiser.denoise(&io, &wav, FBANK_RATE, &trace)?;
                    Ok(noisy(&wav, &io.resample(&clean, WAV_RATE, FBANK_RATE, &trace)?))
                };
                let noise = problem.is_none() && noise().unwrap_or(false);
                if paths.len() == 1 {
                    return Ok((vec![1.0], noise));
                }
                let emb = embed(env, speaker, &io, &wav, sr, &trace)?;
                let norm = emb.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
                Ok((emb.iter().map(|v| v / norm).collect(), noise))
            };
            match voice() {
                Ok((emb, noise)) => (if noise { Some("noisy") } else { problem }, Ok(emb)),
                Err(e) => (problem, Err(e)),
            }
        })
        .unzip();
    let cosine =
        |a: &[f32], b: &Result<Vec<f32>>| b.as_ref().map_or(0.0, |b| a.iter().zip(b).map(|(x, y)| x * y).sum());
    let like: Vec<Option<Vec<f32>>> =
        heard.iter().map(|a| a.as_ref().ok().map(|a| heard.iter().map(|b| cosine(a, b)).collect())).collect();
    let lead = leader(&like, &problems);
    let recordings: Vec<Json> = odd_ones(&like, lead)
        .into_iter()
        .zip(heard.iter().zip(&problems))
        .map(|(odd, (h, problem))| json!({"odd": odd, "error": h.as_ref().err().map(|e| e.message.clone()), "problem": problem}))
        .collect();
    Ok(json!({"recordings": recordings, "best": lead, "similarity": like}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_abs_follows_numpy() {
        // |3 + 4i| = 5 either way; a ratio whose square is inexact shows the fused and unfused roundings apart
        assert_eq!(np_cabs(3.0, -4.0, true), 5.0);
        assert_eq!(np_cabs(0.0, 0.0, false), 0.0);
        let (a, b) = (np_cabs(1.0, 0.1, true), np_cabs(1.0, 0.1, false));
        assert!((a - b).abs() <= f64::EPSILON * 2.0);
    }

    #[test]
    fn window_keeps_short_clips_whole_and_finds_speech() {
        assert_eq!(clone_window(&vec![0.1f32; 16000 * 8], 16000), (0, 128000));
        // 4 s of silence, then 10 s of a tone: the window starts 2 frames (40 ms) before the speech
        let mut audio = vec![0.0f32; 16000 * 4];
        audio.extend((0..16000 * 10).map(|i| (i as f32 * 0.05).sin() * 0.5));
        assert_eq!(clone_window(&audio, 16000), (64000 - 640, 64000 - 640 + 128000));
    }

    #[test]
    fn a_recording_the_denoiser_takes_much_out_of_is_noisy() {
        let speech: Vec<f32> = (0..16000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let with = |db: f32| -> Vec<f32> {
            let level = 10f32.powf(db / 20.0);
            speech.iter().enumerate().map(|(i, v)| v + (i as f32 * 1.3).sin() * 0.5 * level).collect()
        };
        assert!(noisy(&with(-10.0), &speech));
        assert!(!noisy(&with(-16.0), &speech));
        assert!(!noisy(&speech, &speech) && !noisy(&[], &[]));
        // the resampler may leave a few samples less
        assert!(noisy(&with(-10.0), &speech[..15990]) && !noisy(&speech, &speech[..15990]));
    }

    /// `VANG_MODEL_DIR` the voice pack, `VANG_NOISE_LIST` lines of `{"wav", "noisy"}`; prints what does not agree.
    #[test]
    #[ignore = "needs the voice pack (VANG_MODEL_DIR)"]
    fn names_the_noisy_recordings() {
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k}"));
        // Without the pack, or `models.json` and ONNX Runtime beside this program, nothing would be said of noise.
        crate::download::verify_model(Path::new(&var("VANG_MODEL_DIR")), Some("vieneu-v3")).unwrap();
        Env::load(&crate::health::ort_dll_path(), "noise").unwrap();
        let (mut right, mut all) = (0, 0);
        for line in std::fs::read_to_string(var("VANG_NOISE_LIST")).unwrap().lines() {
            let item: Json = serde_json::from_str(line).unwrap();
            let payload = json!({"model_path": var("VANG_MODEL_DIR"), "reference_paths": [item["wav"]]});
            let found = voice_match(payload.as_object().unwrap(), &|_, _| {}, &super::super::site_packages()).unwrap();
            let problem = &found["recordings"][0]["problem"];
            all += 1;
            if (problem == "noisy") == item["noisy"] {
                right += 1;
            } else {
                println!("{} -> {problem}", item["wav"]);
            }
        }
        println!("{right} of {all}");
        assert!(right * 10 >= all * 9);
    }

    #[test]
    fn a_long_recording_is_heard_in_several_places() {
        let sr = 1000;
        // 8 s of sound in the middle of each 20 s
        let long: Vec<f32> = (0..60 * sr).map(|i| if (6..14).contains(&(i / sr % 20)) { 0.3 } else { 0.0 }).collect();
        let found = stretches(&long, sr as u32, 3);
        assert_eq!(found.len(), 3);
        for (i, (start, end)) in found.iter().enumerate() {
            assert_eq!(end - start, 8 * sr);
            assert!(start.abs_diff(i * 20 * sr + 6 * sr) <= sr / 10, "{found:?}");
        }
        assert_eq!(stretches(&long, sr as u32, 50).len(), 7, "none shorter than a window");
        for short in [&long[..15 * sr], &long[..5 * sr]] {
            assert_eq!(stretches(short, sr as u32, 50), [clone_window(short, sr as u32)], "as it was before");
        }
    }

    #[test]
    fn trim_drops_silent_edges() {
        let mut y = vec![0.0f32; 10000];
        y.extend(vec![0.5f32; 10000]);
        y.extend(vec![0.0f32; 10000]);
        let (t0, t1) = trim(&y);
        assert!((1..=10000).contains(&t0) && (20000..30000).contains(&t1), "{t0} {t1}");
        assert_eq!(t0 % 512, 0);
    }

    #[test]
    fn a_kept_enrollment_comes_back_to_the_bit_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let (model, path) = (dir.path().join("model"), dir.path().join("samples").join("a.voice"));
        std::fs::create_dir(&model).unwrap();
        std::fs::write(model.join("installed.json"), "pack 1").unwrap();
        let (emb, codes) = (vec![0.1f32, -0.0, f32::MIN_POSITIVE / 2.0], vec![7i64, -1, 1023, 0]);
        assert!(recall(&path, &model).is_none());
        remember(&path, &model, &emb, &codes).unwrap();
        let (e, c) = recall(&path, &model).unwrap();
        assert_eq!(
            e.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            emb.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(c, codes);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no partial file stays");
        // cut short, one bit changed, or empty
        let file = std::fs::read(&path).unwrap();
        let mut flipped = file.clone();
        flipped[40] ^= 1;
        for damaged in [&file[..file.len() - 8], &file[..20], &flipped, &[]] {
            std::fs::write(&path, damaged).unwrap();
            assert!(recall(&path, &model).is_none());
        }
        // another model pack makes other numbers
        std::fs::write(&path, &file).unwrap();
        std::fs::write(model.join("installed.json"), "pack 2").unwrap();
        assert!(recall(&path, &model).is_none());
    }

    #[test]
    fn the_recording_of_another_person_is_the_odd_one() {
        let rows = |m: &[&[f32]]| m.iter().map(|r| Some(r.to_vec())).collect::<Vec<_>>();
        let odd_ones = |like: &[Option<Vec<f32>>]| odd_ones(like, leader(like, &vec![None; like.len()]));
        assert_eq!(odd_ones(&rows(&[&[1.0]])), [false]);
        assert_eq!(odd_ones(&rows(&[&[1.0, 0.9], &[0.9, 1.0]])), [false, false]);
        // of two it is the second, as the first one is there already
        assert_eq!(odd_ones(&rows(&[&[1.0, 0.1], &[0.1, 1.0]])), [false, true]);
        // the first recording is the stranger once two others agree
        assert_eq!(odd_ones(&rows(&[&[1.0, 0.1, 0.2], &[0.1, 1.0, 0.9], &[0.2, 0.9, 1.0]])), [true, false, false]);
        // an unreadable recording is neither judged nor a judge
        assert_eq!(odd_ones(&[None, Some(vec![0.0, 1.0, 0.1]), Some(vec![0.0, 0.1, 1.0])]), [false, false, true]);
        assert_eq!(odd_ones(&[None, None]), [false, false]);
    }

    #[test]
    fn the_recording_most_like_the_others_is_the_middle_one() {
        let rows = |m: &[&[f32]]| m.iter().map(|r| Some(r.to_vec())).collect::<Vec<_>>();
        let middle = |like: &[Option<Vec<f32>>]| leader(like, &vec![None; like.len()]);
        assert_eq!(middle(&rows(&[&[1.0, 0.8, 0.6], &[0.8, 1.0, 0.7], &[0.6, 0.7, 1.0]])), Some(1));
        // two recordings are equally like each other, whatever their own cosine was rounded to
        assert_eq!(middle(&rows(&[&[0.999_999_6, 0.8], &[0.8, 1.0]])), Some(0));
        assert_eq!(middle(&[None, Some(vec![0.0, 1.0])]), Some(1));
        assert_eq!(middle(&[None]), None);
    }

    #[test]
    fn a_clipped_or_short_recording_leads_only_when_all_are() {
        let like: Vec<_> =
            [[1.0f32, 0.8, 0.6], [0.8, 1.0, 0.7], [0.6, 0.7, 1.0]].iter().map(|r| Some(r.to_vec())).collect();
        assert_eq!(leader(&like, &[None, None, None]), Some(1));
        assert_eq!(leader(&like, &[None, Some("clipped"), None]), Some(0));
        assert_eq!(leader(&like, &[Some("short"), Some("clipped"), None]), Some(2));
        assert_eq!(leader(&like, &[Some("short"), Some("clipped"), Some("short")]), Some(1));
        // of two that differ the good one leads, and the bad one is the stranger
        let two = [Some(vec![1.0f32, 0.1]), Some(vec![0.1, 1.0])];
        let lead = leader(&two, &[Some("clipped"), None]);
        assert_eq!((lead, odd_ones(&two, lead)), (Some(1), vec![true, false]));
        // a good recording that cannot be read does not lead
        assert_eq!(leader(&[None, Some(vec![0.0, 1.0])], &[None, Some("short")]), Some(1));
    }

    #[test]
    fn a_quiet_recording_leads_only_when_there_is_no_good_one() {
        // somebody is told that the first is quiet and adds a good one; with the cosine measured, and with that of a file of noise only
        for like in [0.85f32, 0.06] {
            let two = [Some(vec![1.0, like]), Some(vec![like, 1.0])];
            let lead = leader(&two, &[Some("quiet"), None]);
            assert_eq!((lead, odd_ones(&two, lead)), (Some(1), vec![like < SAME_PERSON, false]));
            assert_eq!(leader(&two, &[Some("clipped"), Some("quiet")]), Some(1));
        }
    }

    #[test]
    fn a_good_recording_of_a_stranger_does_not_lead() {
        // two clipped recordings of one person and a clean one of another, then also a clean one of the first person
        let rows = |rows: &[&[f32]]| rows.iter().map(|r| Some(r.to_vec())).collect::<Vec<_>>();
        let three = rows(&[&[1.0, 0.93, 0.2], &[0.93, 1.0, 0.12], &[0.2, 0.12, 1.0]]);
        let lead = leader(&three, &[Some("clipped"), Some("clipped"), None]);
        assert_eq!((lead, odd_ones(&three, lead)), (Some(0), vec![false, false, true]));
        let four =
            rows(&[&[1.0, 0.93, 0.2, 0.58], &[0.93, 1.0, 0.12, 0.6], &[0.2, 0.12, 1.0, 0.37], &[0.58, 0.6, 0.37, 1.0]]);
        let lead = leader(&four, &[Some("clipped"), Some("clipped"), None, None]);
        assert_eq!((lead, odd_ones(&four, lead)), (Some(3), vec![false, false, true, false]));
    }

    /// Eight seconds like speech: harmonics whose phases drift, in syllables, with the highest value `peak`.
    fn speech(rate: u32, peak: f32) -> Vec<f32> {
        let x: Vec<f64> = (0..8 * rate)
            .map(|i| {
                let t = f64::from(i) / f64::from(rate) * std::f64::consts::TAU;
                let syllable = (3.1 * t).sin().max(0.0) * (0.6 + 0.4 * (0.37 * t).sin());
                syllable
                    * (1..=6)
                        .map(|k| ((171.0 + 1.3 * f64::from(k)) * f64::from(k) * t).sin() / f64::from(k))
                        .sum::<f64>()
            })
            .collect();
        let top = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        x.iter().map(|v| (v / top) as f32 * peak).collect()
    }

    fn judge(samples: Vec<f32>, channels: usize, rate: u32) -> Option<&'static str> {
        let end = samples.len() / channels;
        Crop(Ok((Audio { rate, channels, samples }, 0, end))).problem()
    }

    #[test]
    fn what_is_left_on_an_unused_channel_is_not_judged() {
        let rate = 16000;
        let x = speech(rate, 0.5);
        let level = speech_level(&x, rate);
        let hum = |below: f32| {
            let amplitude = 2f32.sqrt() * 10f32.powf((level - below) / 20.0);
            (0..x.len())
                .map(|i| amplitude * (std::f32::consts::TAU * 50.0 * (i % 320) as f32 / 16000.0).sin())
                .collect::<Vec<_>>()
        };
        let bits = |v: f32| (v * 32768.0).round() / 32768.0;
        let dither = (0..x.len()).map(|i| ((i * 7919 % 3) as f32 - 1.0) / 32768.0).collect();
        let crosstalk = x.iter().map(|v| bits(v * 1e-4)).collect();
        for (name, rest) in [("hum", hum(50.0)), ("loud hum", hum(20.0)), ("bits", dither), ("crosstalk", crosstalk)] {
            let of = |a: &[f32], b: &[f32]| judge(a.iter().zip(b).flat_map(|(a, b)| [*a, *b]).collect(), 2, rate);
            assert_eq!((of(&x, &rest), of(&rest, &x)), (None, None), "{name}");
            // the voice itself is still judged
            let cut: Vec<f32> = x.iter().map(|v| (v * 16.0).clamp(-1.0, 1.0)).collect();
            assert_eq!(of(&cut, &rest), Some("clipped"), "{name}");
        }
    }

    #[test]
    fn a_word_in_a_long_quiet_is_short_and_not_quiet() {
        let rate = 16000;
        let word = |gain: f32| {
            let mut y: Vec<f32> = (0..8 * rate).map(|i| (i % 2) as f32 / 8192.0).collect();
            let x = speech(rate, gain);
            y[48_000..52_800].copy_from_slice(&x[1000..5800]);
            judge(y, 1, rate)
        };
        assert_eq!((word(0.5), word(0.005)), (Some("short"), Some("quiet")));
    }

    #[test]
    fn a_quiet_cut_or_short_recording_is_told_from_a_normal_one() {
        let rate = 16000;
        let x = speech(rate, 0.5);
        let gain = |db: f32| x.iter().map(|v| v * 10f32.powf(db / 20.0)).collect::<Vec<_>>();
        let cut = |db: f32| gain(db + 6.02).iter().map(|v| v.clamp(-1.0, 1.0)).collect::<Vec<_>>();
        assert_eq!(judge(x.clone(), 1, rate), None);
        assert_eq!(judge(speech(48000, 1.0), 1, 48000), None, "at full scale, not over it");
        // one dB on either side of the limit, whatever constant offset the microphone adds
        let to_limit = QUIET_DB - speech_level(&x, rate);
        for offset in [0.0, 0.1] {
            let moved = |db: f32| gain(to_limit + db).iter().map(|v| v + offset).collect::<Vec<_>>();
            assert_eq!((judge(moved(1.0), 1, rate), judge(moved(-1.0), 1, rate)), (None, Some("quiet")), "{offset}");
        }
        assert_eq!(judge(vec![0.0; 1000], 1, rate), Some("quiet"));
        assert_eq!(judge(vec![], 1, rate), Some("quiet"));
        // cut a little, cut hard, and turned down after it was cut
        assert_eq!(judge(cut(2.0), 1, rate), None);
        assert_eq!(judge(cut(18.0), 1, rate), Some("clipped"));
        assert_eq!(judge(cut(18.0).iter().map(|v| v * 0.1).collect(), 1, rate), Some("clipped"));
        // the peaks of a codec on a cut wave: many over full scale, and a few when it was turned down first
        let peaks = |level: f32, every: usize| {
            let y = cut(18.0)
                .iter()
                .enumerate()
                .map(|(i, v)| if i % every == 0 { v * level * 1.3 } else { v * level })
                .collect();
            judge(y, 1, rate)
        };
        assert_eq!((peaks(1.0, 50), peaks(0.5, 300)), (Some("clipped"), Some("clipped")));
        // just under and just over the share, with a cut wave as uneven as a codec leaves it
        let with = |share: f32| {
            let mut y = x.clone();
            let cut = (share * x.len() as f32) as usize;
            y.iter_mut().step_by(7).take(cut).enumerate().for_each(|(i, v)| *v = [-1.0, 0.97, 0.94][i % 3]);
            judge(y, 1, rate)
        };
        assert_eq!((with(CLIPPED * 0.95), with(CLIPPED * 1.05)), (None, Some("clipped")));
        // a click is not the top of the speech: it neither hides the cut wave nor makes one
        let click = |mut y: Vec<f32>| {
            y[40_000..40_030].fill(1.0);
            judge(y, 1, rate)
        };
        assert_eq!(click(cut(18.0).iter().map(|v| v * 0.3).collect()), Some("clipped"));
        assert_eq!(click(x.clone()), None);
        // the last bit of a silent file
        assert_eq!(judge((0..rate).map(|i| (i % 2) as f32 / 32768.0).collect(), 1, rate), Some("quiet"));
        // a little speech, and as much of it in a long silence
        let of = |seconds: f64| x[..(seconds * f64::from(rate)) as usize].to_vec();
        let hushed = |seconds: f64| [vec![0.0; 2 * rate as usize], of(seconds), vec![0.0; 2 * rate as usize]].concat();
        assert_eq!((judge(of(2.5), 1, rate), judge(of(3.6), 1, rate)), (Some("short"), None));
        assert_eq!((judge(hushed(2.5), 1, rate), judge(hushed(3.6), 1, rate)), (Some("short"), None));
        // one channel cut, the other one quieter and clean
        let stereo = cut(18.0).iter().zip(&x).flat_map(|(a, b)| [*a, b * 0.3]).collect();
        assert_eq!(judge(stereo, 2, rate), Some("clipped"));
        // only the seconds of the crop count
        let mut long = cut(18.0);
        long.extend(&x);
        let n = x.len();
        assert_eq!(Crop(Ok((Audio { rate, channels: 1, samples: long }, n, 2 * n))).problem(), None);
        assert_eq!(Crop(Err(worker_error("x"))).problem(), None);
        // a file that does not open and a clip of which nothing is left are the recording's own fault, a full disk or a broken engine is not
        let unread = Crop(Err(WorkerError::py("LibsndfileError", "Format not recognised.")));
        assert!(unread.is_to_blame(&WorkerError::py("LibsndfileError", "Format not recognised.")));
        let read = Crop(Ok((Audio { rate, channels: 1, samples: x.clone() }, 0, n)));
        assert!(read.is_to_blame(&worker_error("The cleaned reference is too short for the denoiser.")));
        for other in
            ["LibsndfileError: System error.", "OSError: no space left", "Resampling failed: x", "RuntimeError: onnx"]
        {
            assert!(!read.is_to_blame(&worker_error(other)), "{other}");
        }
    }
}
