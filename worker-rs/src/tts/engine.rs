//! The VieNeu v3 Turbo ONNX engine for preset voices: `OnnxV3LiteEngine.infer` (`onnx_runtime_lite.py:381`) and the wrapper's
//! `infer` (`vieneu/v3turbo.py:600`: voice, chunker, per-chunk engine calls, join), with ONNX Runtime through `ortffi` and the numpy
//! head from [`super::head`]. From spike S3 (head bitwise on native AVX2, SDE `-snb` and `-skx`; 232/232 WAVs identical).

use super::audio::{self, Babble};
use super::blas::OpenBlas;
use super::check::{self, Missed};
use super::ear::Ear;
use super::front::Front;
use super::head::{sample, ChannelWindow, Params, Weights, AUDIO_VOCAB, HIDDEN, N_VQ};
use super::mt19937::Mt19937;
use super::{np, text};
use crate::error::{Result, WorkerError};
use ortffi::{Env, ExecutionMode, GraphOptimizationLevel, Session, SessionOptions, Value};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Preset sampling temperature of the worker (`PRESET_TEMPERATURE`).
pub const PRESET_TEMPERATURE: f64 = 0.5;
/// Sampling temperature of a cloned voice that is read once (`CLONED_TEMPERATURE` of the worker).
pub const CLONED_TEMPERATURE: f64 = 0.5;
/// The same when the listeners choose among readings: the engine's default. Cooler readings are better one by one but repeat each
/// other's mistakes, so the best of them is not.
pub const CLONED_CHOICE_TEMPERATURE: f64 = 0.8;
const TOP_K: usize = 25;
const TOP_P: f64 = 0.95;
const REP_PEN: f64 = 1.2;
const REP_WINDOW: usize = 64;
const MAX_NEW_FRAMES: usize = 300;
/// The most often a careful reading reads one piece.
const MOST_READINGS: usize = 12;
/// The ear is content with a word that is likelier than this (log-probability).
const CLEAR: f64 = -1.0;
/// What one word can take off a reading's score: a word the ear does not know must not outweigh the others.
const WORST_WORD: f64 = -4.0;
/// A silence of so many seconds where the text has no mark is a fault of the sound.
const HOLE_S: f64 = 0.7;
/// The same at a mark. A pause the user wrote is no part of a reading.
const MARKED_HOLE_S: f64 = 1.5;

/// Files the engine needs.
pub struct Paths {
    /// `onnxruntime.dll` 1.31.1.
    pub ort_dll: PathBuf,
    /// numpy's OpenBLAS DLL.
    pub openblas_dll: PathBuf,
    /// The installed `vieneu-v3` folder.
    pub model_dir: PathBuf,
    /// `sea_g2p.bin`.
    pub sea_g2p_bin: PathBuf,
    /// `vieneu\assets\voices_v3_turbo.json`.
    pub voices_json: PathBuf,
}

/// A preset voice, or a cloned one.
pub struct Voice {
    speaker_emb: Vec<f32>,
    /// Reference codes `(T, 16)` row-major, encoder pad frame stripped.
    codes: Option<Vec<i64>>,
}

impl Voice {
    /// What `_enroll_reference` returns for a cloned voice: the speaker embedding and the reference codes.
    pub fn cloned(speaker_emb: Vec<f32>, codes: Vec<i64>) -> Voice {
        Voice { speaker_emb, codes: Some(codes) }
    }
}

struct Ids {
    audio_pad: i64,
    tps: i64,
    tpe: i64,
    sgs: i64,
    eos_speech: i64,
    ref_slot: i64,
    default_style: i64,
    layers: usize,
    local_heads: usize,
    local_head_dim: usize,
}

/// Where the draws come from: the legacy global stream (production, entropy-seeded), or a reseed before every engine call from
/// `VANG_TTS_SEED` (the P-op hook both workers carry: `np.random.seed(crc32(f"{seed}|{output_name}|{call}"))`).
pub enum Draws {
    /// One process-wide stream.
    Global(Box<Mt19937>),
    /// Re-seeded before each engine call from this seed string.
    Seeded(String),
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

impl Draws {
    /// From `VANG_TTS_SEED` when set, else a stream seeded from OS entropy (what numpy does at its first use).
    pub fn from_env() -> Draws {
        match std::env::var("VANG_TTS_SEED") {
            Ok(s) if !s.is_empty() => Draws::Seeded(s),
            _ => {
                use std::hash::{BuildHasher, Hasher};
                let mut h = std::collections::hash_map::RandomState::new().build_hasher();
                h.write_u8(0);
                Draws::Global(Box::new(Mt19937::seed(h.finish() as u32)))
            }
        }
    }

    /// The stream for `what`: under a seed one of its own, kept in `own`.
    fn stream<'a>(&'a mut self, what: &str, own: &'a mut Option<Mt19937>) -> &'a mut Mt19937 {
        match self {
            Draws::Seeded(seed) => own.insert(Mt19937::seed(crc32(format!("{seed}|{what}").as_bytes()))),
            Draws::Global(g) => g,
        }
    }
}

/// `VANG_TTS_TRACE=<file>`: one JSON line per engine call (phonemes, token ids, the codes of every decoded generation, a SHA-256 over
/// every audio-head logits vector in order, a SHA-256 per decoded waveform). `parity/tts_trace.py` records the same from Python (rows P1,
/// P3-P5).
struct Trace {
    logits: Sha256,
    gens: Vec<Vec<Vec<i64>>>,
    pcm: Vec<String>,
}

fn hex(d: impl AsRef<[u8]>) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn f32_bytes(a: &[f32]) -> Vec<u8> {
    a.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Frames per call of the streaming codec decoder (`_DECODE_WINDOW`).
const DECODE_WINDOW: usize = 25;
/// Who hears a take while it is made.
pub struct Aloud<'a> {
    /// Gets the next bit of its sound.
    hear: &'a mut dyn FnMut(&[f32]) -> Result<()>,
    /// The take is kept, so a doubtful reading is read again once it has been heard.
    again: bool,
    begun: bool,
    /// The chunk before and the seconds of pause after it, until the first sound of this chunk.
    join: Option<(Vec<f32>, f64)>,
    /// This chunk fades in, and it fades out, as `audio::join_audio_chunks` has it.
    fades: (bool, bool),
}

impl<'a> Aloud<'a> {
    pub fn new(hear: &'a mut dyn FnMut(&[f32]) -> Result<()>, again: bool) -> Self {
        Self { hear, again, begun: false, join: None, fades: (false, false) }
    }

    /// The next chunk, which stands after `join`.
    fn next(&mut self, join: Option<(Vec<f32>, f64)>, fades: (bool, bool)) -> Result<()> {
        self.end()?;
        (self.join, self.fades) = (join, fades);
        Ok(())
    }

    /// The chunk is over. One that made no sound leaves the pause before it, as in the take.
    fn end(&mut self) -> Result<()> {
        if self.join.is_some() {
            self.give(Vec::new(), false)?;
        }
        Ok(())
    }

    /// `last`: the chunk ends with it.
    pub fn give(&mut self, mut more: Vec<f32>, last: bool) -> Result<()> {
        self.begun = true;
        if let Some((before, pause)) = self.join.take() {
            (self.hear)(&vec![0.0; audio::pause_pad_samples(&before, &more, pause)])?;
        }
        if std::mem::take(&mut self.fades.0) {
            audio::fade_in(&mut more);
        }
        if last && self.fades.1 {
            audio::fade_out(&mut more);
        }
        (self.hear)(&more)
    }
}

/// Frames per call of the codec for such a reading. The first call takes one more: a start that is not cut off by the next one being late.
const ALOUD_WINDOW: usize = 5;
/// The end of the sound so far that is not given out yet: what `without_click` may change.
const HELD: usize = audio::SR / 10;
/// Seconds of sound in a frame.
const FRAME_S: f64 = 0.08;
/// The sound is given out early only where making it takes at most this share of hearing it, or it would stop inside a sentence.
const PACE: f64 = 0.85;

/// A state tensor of the streaming codec decoder at the start of a take: float zeros, or int32 filled with `ints`.
struct CodecState {
    input: String,
    shape: Vec<i64>,
    ints: Option<i32>,
}

/// `_stream_new_state` from the `streaming_decode` part of the codec's description, and the decoder's output names: the audio, its
/// length, then the next value of each state tensor in the same order.
fn codec_states(meta: &Json) -> Result<(Vec<CodecState>, Vec<String>)> {
    let missing = |k: &str| WorkerError::py("KeyError", format!("'{k}'"));
    let mut states = Vec::new();
    let mut outs = vec!["audio".to_string(), "audio_lengths".to_string()];
    for (list, tensors) in [
        ("transformer_offsets", &[("input_name", "output_name", "shape", Some(0))][..]),
        (
            "attention_caches",
            &[
                ("offset_input_name", "offset_output_name", "offset_shape", Some(0)),
                ("cached_keys_input_name", "cached_keys_output_name", "cache_shape", None),
                ("cached_values_input_name", "cached_values_output_name", "cache_shape", None),
                ("cached_positions_input_name", "cached_positions_output_name", "positions_shape", Some(-1)),
            ],
        ),
    ] {
        for item in meta["streaming_decode"][list].as_array().ok_or_else(|| missing(list))? {
            for &(input, output, shape, ints) in tensors {
                let name = |k: &str| item[k].as_str().map(String::from).ok_or_else(|| missing(k));
                let dims = item[shape].as_array().ok_or_else(|| missing(shape))?;
                let shape = dims.iter().map(|d| d.as_i64().ok_or_else(|| missing(shape))).collect::<Result<_>>()?;
                states.push(CodecState { input: name(input)?, shape, ints });
                outs.push(name(output)?);
            }
        }
    }
    Ok((states, outs))
}

/// What [`Engine::infer`] read.
#[derive(Default)]
pub struct Reading {
    /// The audio.
    pub audio: Vec<f32>,
    /// How many times a piece was read again because of sound the text does not have (`audio::surplus`).
    pub reread: usize,
    /// The pieces of the text whose best reading may still hold a repeat or other sound that is not in the text.
    pub doubtful: Vec<String>,
    /// The words that both listeners miss in every reading of their piece; a careful reading only.
    pub misread: Vec<String>,
    /// Whether a piece of a careful reading was read only once, because a listener failed.
    pub unheard: bool,
}

/// What another recogniser makes of a reading (48 kHz) of a text in which some words are foreign.
pub type Vote<'a> = dyn Fn(&[f32], &str, &HashSet<String>) -> Result<Missed> + 'a;

/// A careful reading: the ear and the second vote that compare the readings of a piece, and where to tell which part of the text is done.
pub struct Care<'a> {
    pub listeners: (&'a Ear, &'a Vote<'a>),
    pub done: &'a dyn Fn(f64),
}

/// The loaded engine.
pub struct Engine {
    blas: OpenBlas,
    weights: Weights,
    front: Front,
    env: Env,
    /// The engine's session options (`self._so`), which the clone sessions share.
    options: SessionOptions,
    sess_pre: Session,
    sess_dec: Session,
    sess_ac: Session,
    sess_codec: Session,
    names_pre: Vec<String>,
    names_dec: Vec<String>,
    names_ac: Vec<String>,
    names_codec: Vec<String>,
    codec_states: Vec<CodecState>,
    ids: Ids,
    voices: Vec<(String, Voice)>,
    aliases: Vec<(String, String)>,
    default_voice: Option<String>,
    trace: Option<PathBuf>,
}

/// `os.cpu_count()` on Windows: every active logical processor, whatever the affinity.
pub(crate) fn cpu_count() -> usize {
    #[cfg(windows)]
    {
        // SAFETY: a plain query; ALL_PROCESSOR_GROUPS (0xFFFF) counts every group.
        let n = unsafe { windows_sys::Win32::System::Threading::GetActiveProcessorCount(0xFFFF) };
        if n > 0 {
            return n as usize;
        }
    }
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// The result of a thread; its panic goes on in this one.
fn joined<T>(thread: std::thread::ScopedJoinHandle<T>) -> T {
    thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Python's `repr()` of a list of strings, for the "voice not found" message.
fn py_list_repr(items: &[&str]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| crate::pyfmt::str_repr(s)).collect();
    format!("[{}]", quoted.join(", "))
}

impl Engine {
    /// The text front end; a take check reads both texts with its normaliser.
    #[cfg(feature = "ct2")]
    pub fn front(&self) -> &Front {
        &self.front
    }

    /// Loads everything, mirroring `Vieneu(backend='onnx', ..., threads=min(8, cpu_count))` and its session options.
    pub fn load(p: &Paths) -> Result<Engine> {
        let blas =
            OpenBlas::load_pinned(&p.openblas_dll).map_err(|e| WorkerError::new("RUNTIME_MISSING", e.to_string()))?;
        let env = Env::load(&p.ort_dll, "vang-tts")?;
        let onnx_dir = p.model_dir.join("backbone").join("onnx_update");
        let read_json = |path: &Path| -> Result<Json> {
            let bytes = std::fs::read(path).map_err(|e| WorkerError::py("OSError", e))?;
            serde_json::from_slice(&bytes).map_err(|e| WorkerError::py("JSONDecodeError", e))
        };
        let cfg = read_json(&onnx_dir.join("config.json"))?;
        let gi = |k: &str| cfg[k].as_i64().ok_or_else(|| WorkerError::py("KeyError", format!("'{k}'")));
        let local_heads = cfg["local_num_attention_heads"].as_i64().unwrap_or(8) as usize;
        let ids = Ids {
            audio_pad: gi("audio_pad_token_id")?,
            tps: gi("text_prompt_start_token_id")?,
            tpe: gi("text_prompt_end_token_id")?,
            sgs: gi("speech_generation_start_token_id")?,
            eos_speech: gi("speech_generation_end_token_id")?,
            ref_slot: gi("audio_ref_slot_token_id")?,
            default_style: cfg["default_style_token_id"].as_i64().unwrap_or(16),
            layers: gi("num_hidden_layers")? as usize,
            local_heads,
            local_head_dim: HIDDEN / local_heads,
        };
        // threads=min(8, cpu_count) from the worker; inter_op 1; allow_spinning 0; ORT_ENABLE_ALL.
        let options = || -> Result<SessionOptions> {
            let mut so = SessionOptions::new(&env)?;
            so.graph_optimization_level(GraphOptimizationLevel::All)
                .and_then(|s| s.inter_op_threads(1))
                .and_then(|s| s.config_entry("session.intra_op.allow_spinning", "0"))
                .and_then(|s| s.intra_op_threads(cpu_count().min(8) as i32))
                .and_then(|s| s.execution_mode(ExecutionMode::Sequential))?;
            Ok(so)
        };
        let so = options()?;
        let codec_dir = p.model_dir.join("codec");
        // Opening a session is mostly one thread's work and the parts do not depend on each other: at once they take as long as the
        // slowest one. The errors keep the order in which the parts were once loaded.
        let open = |path: PathBuf| Ok::<_, WorkerError>(Session::from_file(&env, &path, &options()?)?);
        let (weights, front, sess_pre, sess_dec, sess_ac, sess_codec) = std::thread::scope(|s| {
            let weights = s.spawn(|| Weights::load(&onnx_dir.join("vieneu_v3_heads.npz")));
            let front = s.spawn(|| Front::load(&p.sea_g2p_bin, &onnx_dir.join("tokenizer.json")));
            let pre = s.spawn(|| open(onnx_dir.join("vieneu_prefill.onnx")));
            let dec = s.spawn(|| open(onnx_dir.join("vieneu_decode_step.onnx")));
            let ac = s.spawn(|| open(onnx_dir.join("vieneu_acoustic_cached.onnx")));
            let codec = open(codec_dir.join("moss_audio_tokenizer_decode_step.onnx"));
            let weights = joined(weights).map_err(|e| WorkerError::py("OSError", e))?;
            Ok::<_, WorkerError>((weights, joined(front)?, joined(pre)?, joined(dec)?, joined(ac)?, codec?))
        })?;
        let (codec_states, names_codec) = codec_states(&read_json(&codec_dir.join("codec_browser_onnx_meta.json"))?)?;
        let names = |s: &Session| s.outputs().iter().map(|o| o.name.clone()).collect::<Vec<_>>();
        // `_load_v3_voices`, then `_load_repo_voices(backbone)`: a voices file shipped with the model adds or overrides presets.
        let (mut voices, mut aliases, mut default_voice) = (Vec::new(), Vec::new(), None);
        load_voices(&read_json(&p.voices_json)?, false, &mut voices, &mut aliases, &mut default_voice);
        let repo = p.model_dir.join("backbone").join("voices_v3_turbo.json");
        if repo.is_file() {
            if let Ok(data) = read_json(&repo) {
                load_voices(&data, true, &mut voices, &mut aliases, &mut default_voice);
            }
        }
        Ok(Engine {
            names_pre: names(&sess_pre),
            names_dec: names(&sess_dec),
            names_ac: names(&sess_ac),
            names_codec,
            codec_states,
            blas,
            weights,
            front,
            env,
            options: so,
            sess_pre,
            sess_dec,
            sess_ac,
            sess_codec,
            ids,
            voices,
            aliases,
            default_voice,
            trace: std::env::var_os("VANG_TTS_TRACE").filter(|s| !s.is_empty()).map(PathBuf::from),
        })
    }

    /// The ONNX Runtime environment and the engine's session options, for the clone sessions.
    pub fn sessions(&self) -> (&Env, &SessionOptions) {
        (&self.env, &self.options)
    }

    /// `_resolve_ref(voice, None, ...)` for a preset: the named voice (or the preset an alias points to), else the default voice.
    /// `voice` is the item's `voice_id` when truthy: a string is looked up, any other value falls back to the default (a dict is the
    /// one shape Python reads differently, and it reruns there).
    pub fn voice(&self, voice: Option<&Json>) -> Result<&Voice> {
        let find = |n: &str| self.voices.iter().find(|(k, _)| k == n).map(|(_, v)| v);
        match voice {
            Some(Json::String(name)) => {
                let target = if find(name).is_some() {
                    Some(name.as_str())
                } else {
                    self.aliases.iter().rev().find(|(a, _)| a == name).map(|(_, t)| t.as_str())
                };
                target.and_then(find).ok_or_else(|| {
                    let names: Vec<&str> = self.voices.iter().map(|(k, _)| k.as_str()).collect();
                    WorkerError::py(
                        "ValueError",
                        format!("Voice '{name}' not found. Available: {}", py_list_repr(&names)),
                    )
                })
            }
            Some(Json::Object(_)) => {
                Err(WorkerError::new("WORKER_ERROR", "A voice given as an object is read by the Python worker."))
            }
            _ => self.default_voice.as_deref().and_then(find).ok_or_else(|| {
                WorkerError::py("ValueError", "Provide a preset `voice` name or a `ref_audio` to clone.")
            }),
        }
    }

    /// `_speaker_anchor`.
    fn anchor(&self, speaker_emb: &[f32]) -> Result<Vec<f32>> {
        if !speaker_emb.iter().any(|&x| x != 0.0) {
            return Err(WorkerError::py("ValueError", "speaker_emb is all-zero"));
        }
        Ok(self.weights.speaker_anchor(&self.blas, speaker_emb))
    }

    /// `_embed_rows(rows, anchor)` for `rows` of `n_vq + 1` ids each, flattened row-major.
    fn embed_rows(&self, rows: &[i64], anchor: &[f32]) -> Vec<f32> {
        let t = rows.len() / (N_VQ + 1);
        let mut out = vec![0.0f32; t * HIDDEN];
        for r in 0..t {
            let row = &rows[r * (N_VQ + 1)..(r + 1) * (N_VQ + 1)];
            let dst = &mut out[r * HIDDEN..(r + 1) * HIDDEN];
            dst.copy_from_slice(&self.weights.text_emb[row[0] as usize * HIDDEN..(row[0] as usize + 1) * HIDDEN]);
            for ch in 0..N_VQ {
                let id = row[ch + 1];
                let valid = if id != self.ids.audio_pad { 1.0f32 } else { 0.0 };
                let safe = if id != self.ids.audio_pad { id as usize } else { 0 };
                let base = (ch * AUDIO_VOCAB + safe) * HIDDEN;
                for (d, e) in dst.iter_mut().zip(&self.weights.audio_emb[base..base + HIDDEN]) {
                    *d += e * valid;
                }
            }
            for (d, a) in dst.iter_mut().zip(anchor) {
                *d += a;
            }
        }
        out
    }

    /// `_build_rows`.
    fn build_rows(&self, phoneme_ids: &[i64], ref_codes: Option<&[i64]>) -> Vec<i64> {
        let mut text_ids = vec![self.ids.default_style, self.ids.tps];
        text_ids.extend_from_slice(phoneme_ids);
        text_ids.push(self.ids.tpe);
        let mut rows = Vec::new();
        for &id in &text_ids {
            rows.push(id);
            rows.extend(std::iter::repeat(self.ids.audio_pad).take(N_VQ));
        }
        if let Some(rc) = ref_codes {
            for frame in rc.chunks_exact(N_VQ) {
                rows.push(self.ids.ref_slot);
                rows.extend_from_slice(frame);
            }
        }
        rows
    }

    /// `_acoustic_frame`: the 16 codes of one frame and the end-of-speech decision.
    fn acoustic_frame(
        &self,
        h: &[f32],
        p: &Params,
        hist: &mut [ChannelWindow],
        rng: &mut Mt19937,
        trace: &mut Option<Trace>,
    ) -> Result<(Vec<i64>, bool)> {
        let ids = &self.ids;
        let txt = &self.weights.text_emb[ids.sgs as usize * HIDDEN..(ids.sgs as usize + 1) * HIDDEN];
        let mut tok = h.to_vec();
        tok.extend_from_slice(txt);
        let pos = [0i64, 1];
        let empty: Vec<f32> = Vec::new();
        let past_shape = [1, ids.local_heads as i64, 0, ids.local_head_dim as i64];
        let tok_v = self.env.tensor(&tok, &[1, 2, HIDDEN as i64])?;
        let pos_v = self.env.tensor(&pos, &[1, 2])?;
        let pk0 = self.env.tensor(&empty, &past_shape)?;
        let pv0 = self.env.tensor(&empty, &past_shape)?;
        let outs: Vec<&str> = self.names_ac.iter().map(String::as_str).collect();
        let mut out = self
            .sess_ac
            .run(&[("token_emb", &tok_v), ("position_ids", &pos_v), ("past_k_0", &pk0), ("past_v_0", &pv0)], &outs)?;
        let hidden: Vec<f32> = out[0].to_vec::<f32>()?;
        let slot0 = hidden[..HIDDEN].to_vec();
        let mut vec = hidden[HIDDEN..2 * HIDDEN].to_vec();
        let mut codes: Vec<i64> = Vec::with_capacity(N_VQ);
        for ch in 0..N_VQ {
            if ch > 0 {
                let last = codes[ch - 1] as usize;
                let base = ((ch - 1) * AUDIO_VOCAB + last) * HIDDEN;
                let emb = self.weights.audio_emb[base..base + HIDDEN].to_vec();
                let pos = [(ch + 1) as i64];
                let emb_v = self.env.tensor(&emb, &[1, 1, HIDDEN as i64])?;
                let pos_v = self.env.tensor(&pos, &[1, 1])?;
                out = self.sess_ac.run(
                    &[("token_emb", &emb_v), ("position_ids", &pos_v), ("past_k_0", &out[1]), ("past_v_0", &out[2])],
                    &outs,
                )?;
                vec = out[0].to_vec::<f32>()?[..HIDDEN].to_vec();
            }
            let logits = self.weights.audio_logits(&self.blas, ch, &vec);
            if let Some(t) = trace.as_mut() {
                t.logits.update(f32_bytes(&logits));
            }
            let code = sample(&logits, p, &hist[ch], rng);
            hist[ch].add(code);
            codes.push(code as i64);
        }
        let text_logits = self.weights.text_logits(&self.blas, &slot0);
        let eos = np::argmax(&text_logits) as i64 == ids.eos_speech;
        Ok((codes, eos))
    }

    /// `_gen_once`: the frames of one generation. `each` gets those so far after every further one.
    #[allow(clippy::too_many_arguments)] // the steps of one generation, each called in few places
    fn gen_once(
        &self,
        prompt: &[f32],
        anchor: &[f32],
        p: &Params,
        max_frames: usize,
        rng: &mut Mt19937,
        trace: &mut Option<Trace>,
        each: &mut dyn FnMut(&[Vec<i64>]) -> Result<()>,
    ) -> Result<Vec<Vec<i64>>> {
        let ids = &self.ids;
        let t_prompt = prompt.len() / HIDDEN;
        let prompt_v = self.env.tensor(prompt, &[1, t_prompt as i64, HIDDEN as i64])?;
        let outs_pre: Vec<&str> = self.names_pre.iter().map(String::as_str).collect();
        let mut pre = self.sess_pre.run(&[("inputs_embeds", &prompt_v)], &outs_pre)?;
        let hid: Vec<f32> = pre[0].to_vec::<f32>()?;
        let mut h = hid[(t_prompt - 1) * HIDDEN..t_prompt * HIDDEN].to_vec();
        // pre[1..1+L] present keys, pre[1+L..1+2L] present values
        let mut past: Vec<Value<'static>> = pre.drain(1..1 + 2 * ids.layers).collect();
        let mut hist: Vec<ChannelWindow> = (0..N_VQ).map(|_| ChannelWindow::new(REP_WINDOW)).collect();
        let mut frames = Vec::new();
        let names_dec: Vec<String> =
            (0..ids.layers).flat_map(|i| [format!("past_k_{i}"), format!("past_v_{i}")]).collect();
        let outs_dec: Vec<&str> = self.names_dec.iter().map(String::as_str).collect();
        for t in 0..max_frames {
            crate::protocol::wanted()?;
            let (codes, eos) = self.acoustic_frame(&h, p, &mut hist, rng, trace)?;
            frames.push(codes.clone());
            each(&frames)?;
            if eos {
                break;
            }
            let mut slot = vec![ids.sgs];
            slot.extend_from_slice(&codes);
            let se = self.embed_rows(&slot, anchor);
            let se_v = self.env.tensor(&se, &[1, 1, HIDDEN as i64])?;
            let pos = [(t_prompt + t) as i64];
            let pos_v = self.env.tensor(&pos, &[1, 1])?;
            // keys then values, in the graph's own order (past_k_0.., past_v_0..)
            let mut inputs: Vec<(&str, &Value<'_>)> = vec![("inputs_embeds", &se_v), ("position_ids", &pos_v)];
            for i in 0..ids.layers {
                inputs.push((names_dec[2 * i].as_str(), &past[i]));
                inputs.push((names_dec[2 * i + 1].as_str(), &past[ids.layers + i]));
            }
            let mut out = self.sess_dec.run(&inputs, &outs_dec)?;
            drop(inputs);
            h = out[0].to_vec::<f32>()?[..HIDDEN].to_vec();
            past = out.drain(1..1 + 2 * ids.layers).collect();
        }
        Ok(frames)
    }

    /// `_decode_codes`: the codec decodes `(T, 16)` codes into the mono waveform (`audio[0].mean(0)`), 25 frames at a time. The state
    /// carries over between the calls; one call for the whole take needs far more memory.
    fn decode_codes(&self, frames: &[Vec<i64>], trace: &mut Option<Trace>) -> Result<Vec<f32>> {
        let (mut state, mut wav) = (None, Vec::new());
        for window in frames.chunks(DECODE_WINDOW) {
            self.decode_window(window, &mut state, &mut wav)?;
        }
        if let Some(t) = trace.as_mut() {
            t.gens.push(frames.to_vec());
            t.pcm.push(hex(Sha256::digest(f32_bytes(&wav))));
        }
        Ok(wav)
    }

    /// Adds the sound of the next frames to `wav`; `state` is None at the start of a reading.
    fn decode_window(
        &self,
        window: &[Vec<i64>],
        state: &mut Option<Vec<Value<'static>>>,
        wav: &mut Vec<f32>,
    ) -> Result<()> {
        let len = |s: &CodecState| s.shape.iter().product::<i64>() as usize;
        let most = if state.is_some() { 0 } else { self.codec_states.iter().map(len).max().unwrap_or(0) };
        let (floats, zeros, unset) = (vec![0f32; most], vec![0i32; most], vec![-1i32; most]);
        let mut fresh = Vec::new();
        if state.is_none() {
            for s in &self.codec_states {
                fresh.push(match s.ints {
                    None => self.env.tensor(&floats[..len(s)], &s.shape)?,
                    Some(0) => self.env.tensor(&zeros[..len(s)], &s.shape)?,
                    Some(_) => self.env.tensor(&unset[..len(s)], &s.shape)?,
                });
            }
        }
        let outs: Vec<&str> = self.names_codec.iter().map(String::as_str).collect();
        let codes: Vec<i32> = window.iter().flat_map(|f| f.iter().map(|&c| c as i32)).collect();
        let lens = [window.len() as i32];
        let c_v = self.env.tensor(&codes, &[1, window.len() as i64, N_VQ as i64])?;
        let l_v = self.env.tensor(&lens, &[1])?;
        let mut inputs = vec![("audio_codes", &c_v), ("audio_code_lengths", &l_v)];
        let names = self.codec_states.iter().map(|s| s.input.as_str());
        match state {
            Some(kept) => inputs.extend(names.zip(kept.iter())),
            None => inputs.extend(names.zip(&fresh)),
        }
        let mut out = self.sess_codec.run(&inputs, &outs)?;
        let shape = out[0].info()?.shape;
        let data = out[0].to_vec::<f32>()?;
        let samples = out[1].to_vec::<i32>()?[0].max(0) as usize;
        // (1, C, N): mean over the channel axis, sequential float32 sum then a float64 divide by C rounded to float32.
        let (c, n) = (shape[1] as usize, shape[2] as usize);
        wav.extend((0..n.min(samples)).map(|i| {
            let mut s = data[i];
            for ch in 1..c {
                s += data[ch * n + i];
            }
            ((f64::from(s)) / c as f64) as f32
        }));
        *state = Some(out.split_off(2));
        Ok(())
    }

    /// `OnnxV3LiteEngine.infer(phonemes=..., speaker_emb, ref_codes, temperature, ...)` for one chunk. The engine reads a chunk of up to
    /// three syllables again when it babbles. A reading that still has sound the text does not is read again here within the same
    /// number of tries, and a click left at its end is cut off, which Python does not do: also returns how often it was read again, and whether the best reading is still doubtful.
    ///
    /// `aloud` gets the sound of a reading while it is made, all but what may still change at its end. A text that often has to be read
    /// again is heard only when it is done, and a take nobody has heard of yet not at all where the computer would not keep up.
    fn infer_phonemes(
        &self,
        phonemes: &str,
        voice: &Voice,
        temperature: f64,
        rng: &mut Mt19937,
        trace: &mut Option<Trace>,
        aloud: &mut Option<Aloud>,
    ) -> Result<(Vec<i64>, Vec<f32>, usize, bool)> {
        let max_frames = MAX_NEW_FRAMES.min(audio::max_expected_frames(phonemes));
        let anchor = self.anchor(&voice.speaker_emb)?;
        let ph_ids = self.front.ids(phonemes)?;
        let rows = self.build_rows(&ph_ids, voice.codes.as_deref());
        let prompt = self.embed_rows(&rows, &anchor);
        let p = Params { temperature, top_k: TOP_K, top_p: TOP_P, rep_pen: REP_PEN };
        let whole = audio::often_read_again(phonemes);
        let (mut state, mut early, mut decoded, mut heard, mut first) = (None, Vec::new(), 0, 0, None);
        let frames = self.gen_once(&prompt, &anchor, &p, max_frames, rng, trace, &mut |frames| {
            let first = *first.get_or_insert_with(Instant::now);
            let enough = !whole && frames.len() - decoded >= ALOUD_WINDOW + usize::from(decoded == 0);
            let Some(aloud_now) = aloud.as_mut().filter(|_| enough) else { return Ok(()) };
            self.decode_window(&frames[decoded..], &mut state, &mut early)?;
            decoded = frames.len();
            if !aloud_now.begun && first.elapsed().as_secs_f64() > PACE * FRAME_S * (decoded - 1) as f64 {
                *aloud = None;
                return Ok(());
            }
            let now = early.len().saturating_sub(HELD);
            aloud_now.give(early[heard..now].to_vec(), false)?;
            heard = now;
            Ok(())
        })?;
        if frames.is_empty() {
            return Ok((ph_ids, Vec::new(), 0, false));
        }
        let mut wav = match aloud.as_mut().filter(|_| heard > 0) {
            None => self.decode_codes(&frames, trace)?,
            Some(aloud) => {
                if decoded < frames.len() {
                    self.decode_window(&frames[decoded..], &mut state, &mut early)?;
                }
                let said = audio::without_click(&early).unwrap_or_else(|| early.clone());
                aloud.give(said[heard..].to_vec(), true)?;
                if !aloud.again {
                    let doubtful = audio::surplus(&said, phonemes) > 0;
                    return Ok((ph_ids, said, 0, doubtful));
                }
                early
            }
        };
        let took = first.map_or(0.0, |f| f.elapsed().as_secs_f64());
        if took > PACE * FRAME_S * frames.len() as f64 {
            *aloud = aloud.take().filter(|a| a.begun);
        }
        let mut best: Babble = audio::babble_suspect(&wav, phonemes, max_frames, frames.len());
        let mut tries = 0;
        while best.0 && tries < audio::BABBLE_MAX_RETRIES {
            let f2 = self.gen_once(&prompt, &anchor, &p, max_frames, rng, trace, &mut |_| Ok(()))?;
            tries += 1;
            if f2.is_empty() {
                continue;
            }
            let w2 = self.decode_codes(&f2, trace)?;
            let cand = audio::babble_suspect(&w2, phonemes, max_frames, f2.len());
            if audio::babble_prefer(cand, best) {
                wav = w2;
                best = cand;
            }
        }
        let (mut surplus, mut reread) = (audio::surplus(&wav, phonemes), 0);
        while surplus > 0 && tries + reread < audio::BABBLE_MAX_RETRIES {
            let again = self.gen_once(&prompt, &anchor, &p, max_frames, rng, trace, &mut |_| Ok(()))?;
            reread += 1;
            if again.is_empty() {
                continue;
            }
            let w2 = self.decode_codes(&again, trace)?;
            let left = audio::surplus(&w2, phonemes);
            if left < surplus {
                wav = w2;
                surplus = left;
            }
        }
        if let Some(w2) = (surplus > 0).then(|| audio::without_click(&wav)).flatten() {
            surplus = audio::surplus(&w2, phonemes);
            wav = w2;
        }
        if let Some(aloud) = aloud.as_mut().filter(|_| heard == 0) {
            aloud.give(wav.clone(), true)?;
        }
        Ok((ph_ids, wav, reread, surplus > 0))
    }

    /// The wrapper's `infer(text, voice=..., temperature=...)`: chunk the text, phonemise every chunk, one engine call per chunk (the
    /// draws re-seeded first under `VANG_TTS_SEED`), then join with pauses drawn around the median of each boundary. `call` counts the
    /// engine calls of the take. `beside`: whether the user wrote a pause before the text, and after it. `aloud` hears the chunks and the
    /// pauses between them while they are made, or is None afterwards when it heard nothing. With `care` every sentence is a chunk of its own.
    /// `temperature`: of the first reading of a chunk, and of the further ones.
    #[allow(clippy::too_many_arguments)] // as the wrapper's own, plus the draws
    pub fn infer(
        &self,
        text: &str,
        voice: &Voice,
        temperature: [f64; 2],
        draws: &mut Draws,
        output_name: &str,
        call: &mut usize,
        beside: (bool, bool),
        aloud: &mut Option<Aloud>,
        care: Option<&Care>,
    ) -> Result<Reading> {
        let (chunks, gaps) = text::chunks_with_gaps(text, self.front.normalizer(), care.is_some());
        let mut reading = Reading::default();
        let phs: Vec<String> = chunks.iter().map(|c| self.front.phonemes(c)).collect();
        // Drawn before the first chunk is made, so that the pause is known as soon as the next one is heard. VANG_TTS_EVEN_PAUSES joins as
        // the Python worker does, for the parity harness, and is not heard early.
        let even = std::env::var_os("VANG_TTS_EVEN_PAUSES").is_some();
        if even {
            *aloud = None;
        }
        let calls = *call + chunks.len();
        let mut own = None;
        let rng = draws.stream(&format!("{output_name}|{calls}|pauses"), &mut own);
        // Box-Muller
        let mut normal =
            || (-2.0 * (1.0 - rng.random_sample()).ln()).sqrt() * (std::f64::consts::TAU * rng.random_sample()).cos();
        let pauses = audio::pauses(&gaps, (!even).then_some(&mut normal as &mut dyn FnMut() -> f64));
        let mut wavs: Vec<Vec<f32>> = Vec::new();
        for (at, (chunk, ph)) in chunks.into_iter().zip(&phs).enumerate() {
            *call += 1;
            if let Some(aloud) = aloud.as_mut() {
                let join =
                    wavs.last().map(|before| (before.clone(), pauses.get(wavs.len() - 1).copied().unwrap_or(0.0)));
                aloud.next(join, (!wavs.is_empty() || beside.0, wavs.len() + 1 < phs.len() || beside.1))?;
            }
            let mut own = None;
            let rng = draws.stream(&format!("{output_name}|{call}"), &mut own);
            let mut trace =
                self.trace.as_ref().map(|_| Trace { logits: Sha256::new(), gens: Vec::new(), pcm: Vec::new() });
            let mut readings = 0;
            let mut read = || {
                let temperature = temperature[usize::from(readings > 0)];
                readings += 1;
                self.infer_phonemes(ph, voice, temperature, rng, &mut trace, aloud)
            };
            let (ph_ids, wav, reread, doubtful) = match care {
                Some(care) => {
                    let (best, misread) = best_of(
                        MOST_READINGS,
                        read,
                        |(_, wav, _, doubtful)| judge(wav, *doubtful, &chunk, (care.listeners.0, care.listeners.1)),
                        |readings| (care.done)((at as f64 + readings as f64 / MOST_READINGS as f64) / phs.len() as f64),
                    )?;
                    reading.unheard |= misread.is_none();
                    reading.misread.extend(misread.unwrap_or_default());
                    best
                }
                None => read()?,
            };
            if let (Some(path), Some(t)) = (&self.trace, trace) {
                let line = serde_json::json!({"item": output_name, "call": *call, "phonemes": ph, "ids": ph_ids, "gens": t.gens,
                    "logits": hex(t.logits.finalize()), "pcm": t.pcm});
                let mut f = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .map_err(|e| WorkerError::py("OSError", e))?;
                writeln!(f, "{line}").map_err(|e| WorkerError::py("OSError", e))?;
            }
            wavs.push(wav);
            reading.reread += reread;
            reading.doubtful.extend(doubtful.then_some(chunk));
        }
        if let Some(aloud) = aloud.as_mut() {
            aloud.end()?;
        }
        reading.audio = audio::join_audio_chunks(&wavs, &pauses, (!even).then_some(beside));
        Ok(reading)
    }
}

/// What a reading of a piece is worth: its score, whether it needs no other try, and the words that neither listener hears in it.
#[derive(Debug, PartialEq)]
struct Verdict {
    score: f64,
    clean: bool,
    misread: Vec<String>,
}

/// What `judge` asks the ear.
trait Listener {
    fn listen(&self, wav: &[f32], words: &[String]) -> Result<Vec<(f64, f64)>>;
    fn knows(&self, word: &str) -> bool;
}

impl Listener for Ear {
    fn listen(&self, wav: &[f32], words: &[String]) -> Result<Vec<(f64, f64)>> {
        self.listen(wav, words)
    }
    fn knows(&self, word: &str) -> bool {
        self.knows(word)
    }
}

/// Judges a reading of a normalised chunk by its sound and by what the listeners hear in it.
fn judge(wav: &[f32], doubtful: bool, chunk: &str, (ear, vote): (&dyn Listener, &Vote)) -> Result<Verdict> {
    let text = text::strip_frame_markup(chunk);
    let words = check::words(&text, None);
    if words.is_empty() || wav.is_empty() {
        return Ok(weigh(!doubtful && !wav.is_empty(), &[], Missed::default()));
    }
    let foreign = check::foreign_words(&text::strip_emotions(chunk));
    let likely = ear.listen(wav, &words)?;
    let places: Vec<f64> = likely.iter().map(|(_, at)| *at).collect();
    let sound = !doubtful && !breaks_off(&audio::holes(wav, HOLE_S), &places, &check::marks_after(&text));
    // A word the ear writes in pieces is a name or a foreign word: it is never sure of those.
    let heard: Vec<_> =
        words.iter().zip(likely).map(|(w, (p, _))| (w.as_str(), p, ear.knows(w) && !foreign.contains(w))).collect();
    Ok(weigh(sound, &heard, vote(wav, &text, &foreign)?))
}

/// Whether one of the long silences is where no mark asks for a pause, or too long for any mark. `places`: the second of each word, `marks`: whether a mark follows it.
fn breaks_off(holes: &[(f64, f64)], places: &[f64], marks: &[bool]) -> bool {
    holes.iter().any(|(from, to)| {
        let before = places.iter().filter(|at| **at < (from + to) / 2.0).count();
        before > 0
            && before < places.len()
            && (to - from > MARKED_HOLE_S || !marks.get(before - 1).copied().unwrap_or(true))
    })
}

/// `heard`: each word, how likely it is to the ear, and whether it is a word the ear can be trusted with; `missed`: the second vote. Both
/// weigh the same, a reading is clean when both are content, and a word counts as misread when both miss it: one alone is wrong about half
/// of the time.
fn weigh(sound: bool, heard: &[(&str, f64, bool)], missed: Missed) -> Verdict {
    let likely = heard.iter().map(|(_, p, _)| p.max(WORST_WORD)).sum::<f64>() / heard.len().max(1) as f64;
    let unsure: Vec<&str> = heard.iter().filter(|(_, p, known)| *known && *p < CLEAR).map(|(w, ..)| *w).collect();
    Verdict {
        score: likely - missed.part - if sound { 0.0 } else { 1.0 },
        clean: sound && unsure.is_empty() && !missed.counts,
        misread: unsure.into_iter().filter(|w| missed.words.iter().any(|m| m == w)).map(String::from).collect(),
    }
}

/// Reads until a reading is clean, at most `most` times, and returns the best reading with the words misread in every one. `again` hears how
/// many readings are done before each further one. When `judge` fails, the best reading so far stays: without words when it was the first.
fn best_of<R>(
    most: usize,
    mut read: impl FnMut() -> Result<R>,
    judge: impl Fn(&R) -> Result<Verdict>,
    again: impl Fn(usize),
) -> Result<(R, Option<Vec<String>>)> {
    let judge = |reading: &R| match judge(reading) {
        Ok(verdict) => Ok(Some(verdict)),
        Err(e) if e.code == "CANCELLED" => Err(e),
        Err(e) => {
            eprintln!("The readings are not compared any more: {}", e.message);
            Ok(None)
        }
    };
    let mut best = read()?;
    let Some(mut verdict) = judge(&best)? else { return Ok((best, None)) };
    for done in 1..most {
        if verdict.clean {
            break;
        }
        again(done);
        let next = read()?;
        let Some(mut heard) = judge(&next)? else { break };
        verdict.misread.retain(|w| heard.misread.contains(w));
        heard.misread.clone_from(&verdict.misread);
        if heard.clean || heard.score > verdict.score {
            (best, verdict) = (next, heard);
        }
    }
    Ok((best, Some(verdict.misread)))
}

/// `_load_v3_voices` (`repo = false`) and `_load_repo_voices` (`repo = true`, which skips presets without an embedding and takes the
/// file's default voice only when it names a known preset).
fn load_voices(
    data: &Json,
    repo: bool,
    voices: &mut Vec<(String, Voice)>,
    aliases: &mut Vec<(String, String)>,
    default_voice: &mut Option<String>,
) {
    for (name, v) in data["presets"].as_object().into_iter().flatten() {
        let Some(emb) = v["speaker_emb"].as_array() else { continue };
        let speaker_emb: Vec<f32> = emb.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
        let codes = v["codes"].as_array().map(|rows| {
            let mut rows: Vec<Vec<i64>> = rows
                .iter()
                .map(|r| r.as_array().into_iter().flatten().map(|c| c.as_i64().unwrap_or(0)).collect())
                .collect();
            // strip_encoder_pad_frame: drop a trailing frame whose codebook 0 is 455 when there is more than one frame
            if rows.len() > 1 && rows.last().is_some_and(|r| r.first() == Some(&455)) {
                rows.pop();
            }
            rows.into_iter().flatten().collect::<Vec<i64>>()
        });
        let voice = Voice { speaker_emb, codes };
        match voices.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = voice,
            None => voices.push((name.clone(), voice)),
        }
        for a in v["aliases"].as_array().into_iter().flatten().filter_map(|a| a.as_str()) {
            if !a.is_empty() && a != name {
                aliases.push((a.to_string(), name.clone()));
            }
        }
    }
    let named = data["default_voice"].as_str().map(str::to_string);
    if !repo {
        *default_voice = named;
    } else if let Some(n) = named.filter(|n| voices.iter().any(|(k, _)| k == n)) {
        *default_voice = Some(n);
    }
}

/// Each built-in preset as `_load_v3_voices` reads it: SHA-256 of the float32 embedding and of the int64 codes (row L).
#[cfg(test)]
pub(super) fn describe_voices(data: &Json) -> (serde_json::Map<String, Json>, Option<String>) {
    let (mut voices, mut aliases, mut default_voice) = (Vec::new(), Vec::new(), None);
    load_voices(data, false, &mut voices, &mut aliases, &mut default_voice);
    let described = voices
        .iter()
        .map(|(name, v)| {
            let codes: Vec<u8> = v.codes.iter().flatten().flat_map(|c| c.to_le_bytes()).collect();
            (
                name.clone(),
                serde_json::json!([hex(Sha256::digest(f32_bytes(&v.speaker_emb))), hex(Sha256::digest(codes))]),
            )
        })
        .collect();
    (described, default_voice)
}

#[cfg(test)]
mod tests {
    use super::{best_of, breaks_off, check, judge, weigh, Listener, Missed, Result, Verdict};
    use std::collections::HashSet;

    /// Hears every word well, at its second of `.0`.
    struct Sharp([f64; 4]);
    impl Listener for Sharp {
        fn listen(&self, _: &[f32], words: &[String]) -> Result<Vec<(f64, f64)>> {
            Ok(words
                .iter()
                .zip(&self.0)
                .map(|(w, at)| (if w == "bã" || w == "zalo" { -3.0 } else { -0.1 }, *at))
                .collect())
        }
        fn knows(&self, _: &str) -> bool {
            true
        }
    }

    #[test]
    fn a_reading_is_judged_by_its_silences_and_by_vietnamese_words_only() {
        // Half a second of sound, `hole` seconds of none, half a second of sound.
        let sound = |hole: f64| -> Vec<f32> {
            let tone = |i: usize| (i as f32 * 0.05).sin() * 0.3;
            let quiet = (hole * 48_000.0) as usize;
            (0..24_000).map(tone).chain(vec![0.0; quiet]).chain((0..24_000).map(tone)).collect()
        };
        let verdict = |hole: f64, chunk: &str| {
            let vote = |_: &[f32], _: &str, foreign: &HashSet<String>| {
                let words = ["bã", "zalo"].map(String::from).into_iter().filter(|w| !foreign.contains(w)).collect();
                Ok(Missed { words, ..Missed::default() })
            };
            judge(&sound(hole), false, chunk, (&Sharp([0.1, 0.3, hole + 0.6, hole + 0.8]), &vote)).unwrap()
        };
        assert!(verdict(0.5, "một hai ba bốn.").clean);
        assert!(!verdict(1.0, "một hai ba bốn.").clean, "a silence inside a phrase");
        assert!(verdict(1.0, "một hai, ba bốn.").clean, "a mark asks for a pause");
        assert!(!verdict(2.0, "một hai, ba bốn.").clean, "no mark asks for that long a one");
        let heard = verdict(0.1, "một bã ba bốn.");
        assert_eq!((heard.clean, heard.misread), (false, vec!["bã".to_string()]));
        let heard = verdict(0.1, "một <en>zalo</en> ba bốn.");
        assert_eq!((heard.clean, heard.misread), (true, vec![]), "the listeners know no English");
    }

    /// The readings `scores` (score, clean) one after the other: which is kept, and after how many.
    fn kept(scores: &[(f64, bool)]) -> (usize, usize) {
        let (made, told) = (std::cell::Cell::new(0), std::cell::RefCell::new(Vec::new()));
        let read = || Ok(made.replace(made.get() + 1));
        let judge = |&i: &usize| Ok(Verdict { score: scores[i].0, clean: scores[i].1, misread: Vec::new() });
        let (best, _) = best_of(5, read, judge, |done| told.borrow_mut().push(done)).unwrap();
        assert_eq!(told.take(), (1..made.get()).collect::<Vec<_>>());
        (best, made.get())
    }

    #[test]
    fn a_careful_reading_stops_at_a_clean_one_and_else_keeps_the_best() {
        assert_eq!(kept(&[(-0.1, true)]), (0, 1));
        assert_eq!(kept(&[(-0.9, false), (-0.2, true)]), (1, 2));
        assert_eq!(kept(&[(-0.9, false), (-0.3, false), (-1.5, false), (-0.3, false), (-0.8, false)]), (1, 5));
    }

    #[test]
    fn only_a_word_missed_in_every_reading_is_named() {
        let missed = |readings: &[(f64, &[&str])]| {
            let made = std::cell::Cell::new(0);
            let judge = |&i: &usize| {
                let (score, words) = readings[i];
                Ok(Verdict { score, clean: words.is_empty(), misread: words.iter().map(|w| w.to_string()).collect() })
            };
            best_of(readings.len(), || Ok(made.replace(made.get() + 1)), judge, |_| ()).unwrap()
        };
        assert_eq!(
            missed(&[(-1.0, &["bã", "bạ"]), (-3.0, &["bã"]), (-2.0, &["ba", "bã"])]),
            (0, Some(vec!["bã".to_string()]))
        );
        assert_eq!(missed(&[(-3.0, &["bã"]), (-1.0, &["bạ"]), (-2.0, &["bã"])]), (1, Some(vec![])));
        assert_eq!(missed(&[(-3.0, &["bã"]), (-1.0, &[]), (-2.0, &["bã"])]), (1, Some(vec![])));
    }

    #[test]
    fn a_listener_that_fails_ends_the_readings_and_the_best_stays() {
        let kept = |fails_at: usize, code: &'static str| {
            let made = std::cell::Cell::new(0);
            let judge = |&i: &usize| match i {
                i if i == fails_at => Err(crate::error::WorkerError::new(code, "broken")),
                _ => Ok(Verdict { score: -2.0 - i as f64, clean: false, misread: vec!["bã".into()] }),
            };
            best_of(9, || Ok(made.replace(made.get() + 1)), judge, |_| ()).map(|best| (best, made.get()))
        };
        assert_eq!(kept(2, "WORKER_ERROR").unwrap(), ((0, Some(vec!["bã".to_string()])), 3));
        assert_eq!(kept(0, "WORKER_ERROR").unwrap(), ((0, None), 1));
        assert_eq!(kept(2, "CANCELLED").unwrap_err().code, "CANCELLED");
    }

    #[test]
    fn a_long_silence_needs_a_mark() {
        // "xin chào, tôi là lan": a mark after the second word; the words are heard a second apart.
        let (places, marks) = ([0.5, 1.5, 2.5, 3.5, 4.5], check::marks_after("Xin chào, tôi là Lan."));
        let off = |hole| breaks_off(&[hole], &places, &marks);
        assert!(!off((1.7, 2.5)), "at the comma");
        assert!(off((2.7, 3.5)), "inside a phrase");
        assert!(!off((0.1, 0.4)) && !off((4.6, 5.5)), "before and after the words");
    }

    #[test]
    fn both_listeners_weigh_the_same_and_must_be_content() {
        let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let missed = |part, of: &[&str]| Missed { part, counts: part > 0.0, words: words(of) };
        let sure = [("xin", -0.5, true), ("chào", -0.5, true)];
        let unsure = [("xin", -2.0, true), ("chào", -9.0, true)];
        let verdict = |score, clean, misread: &[&str]| Verdict { score, clean, misread: words(misread) };
        assert_eq!(weigh(true, &sure, missed(0.0, &[])), verdict(-0.5, true, &[]));
        assert_eq!(weigh(false, &sure, missed(0.0, &[])), verdict(-1.5, false, &[]), "a fault of the sound");
        assert_eq!(weigh(true, &sure, missed(0.5, &["chào"])), verdict(-1.0, false, &[]), "only the vote misses it");
        assert_eq!(weigh(true, &unsure, missed(0.0, &[])), verdict(-3.0, false, &[]), "only the ear misses them");
        assert_eq!(weigh(true, &unsure, missed(0.5, &["chào"])), verdict(-3.5, false, &["chào"]));
        let name = [("xin", -0.5, true), ("john", -3.5, false)];
        assert_eq!(weigh(true, &name, missed(0.0, &[])), verdict(-2.0, true, &[]), "the ear does not know the name");
        let other = Missed { part: 0.5, counts: false, words: vec![] };
        assert_eq!(weigh(true, &name, other), verdict(-2.5, true, &[]), "a name written in another way");
    }

    #[test]
    fn crc32_is_zlib_crc32() {
        assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(super::crc32(b""), 0);
    }

    /// The chunks as `Engine::infer` lets them be heard, each in bits, against the same chunks as they are kept.
    #[test]
    fn what_is_heard_is_what_is_kept() {
        let chunk = |n: usize| -> Vec<f32> { (0..n).map(|i| 0.3 + (i % 7) as f32 / 100.0).collect() };
        let pauses = [0.4, 0.3, 0.001, 0.5];
        for lens in [vec![9000], vec![9000, 7000], vec![9000, 0, 7000], vec![0, 9000, 0, 0, 7000], vec![9000, 7000, 0]]
        {
            let chunks: Vec<Vec<f32>> = lens.iter().map(|n| chunk(*n)).collect();
            for beside in [(false, false), (true, false), (false, true), (true, true)] {
                let mut heard = Vec::new();
                let mut hear = |more: &[f32]| {
                    heard.extend_from_slice(more);
                    Ok(())
                };
                let mut aloud = super::Aloud::new(&mut hear, false);
                for (i, wav) in chunks.iter().enumerate() {
                    let join = (i > 0).then(|| (chunks[i - 1].clone(), pauses[i - 1]));
                    aloud.next(join, (i > 0 || beside.0, i + 1 < chunks.len() || beside.1)).unwrap();
                    if !wav.is_empty() {
                        aloud.give(wav[..4000].to_vec(), false).unwrap();
                        aloud.give(wav[4000..].to_vec(), true).unwrap();
                    }
                }
                aloud.end().unwrap();
                let kept = super::audio::join_audio_chunks(&chunks, &pauses, Some(beside));
                assert!(heard == kept, "{lens:?} {beside:?}: {} samples heard, {} kept", heard.len(), kept.len());
                assert_eq!(kept.len(), super::audio::join_audio_chunks(&chunks, &pauses, None).len());
            }
        }
    }

    #[test]
    fn codec_states_keep_the_order_of_the_decoder_outputs() {
        let mut meta = serde_json::json!({"streaming_decode": {
            "transformer_offsets": [{"input_name": "t", "output_name": "t_out", "shape": [1]}],
            "attention_caches": [{
                "offset_input_name": "o", "offset_output_name": "o_out", "offset_shape": [1],
                "cached_keys_input_name": "k", "cached_keys_output_name": "k_out",
                "cached_values_input_name": "v", "cached_values_output_name": "v_out", "cache_shape": [1, 4, 8, 64],
                "cached_positions_input_name": "p", "cached_positions_output_name": "p_out", "positions_shape": [1, 8],
            }],
        }});
        let (states, outs) = super::codec_states(&meta).unwrap();
        let got: Vec<_> = states.iter().map(|s| (s.input.as_str(), s.shape.as_slice(), s.ints)).collect();
        assert_eq!(
            got,
            [
                ("t", &[1][..], Some(0)),
                ("o", &[1], Some(0)),
                ("k", &[1, 4, 8, 64], None),
                ("v", &[1, 4, 8, 64], None),
                ("p", &[1, 8], Some(-1)),
            ]
        );
        assert_eq!(outs, ["audio", "audio_lengths", "t_out", "o_out", "k_out", "v_out", "p_out"]);
        meta["streaming_decode"]["attention_caches"][0]["cache_shape"] = serde_json::Value::Null;
        assert!(super::codec_states(&meta).is_err());
    }
}
