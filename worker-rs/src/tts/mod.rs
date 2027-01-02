//! `tts` and `clone_preview`: `tts()` in `worker/main.py` (checks, pause marks, speed, raw reading, WAV files, per-item events) over the
//! ported VieNeu engine, for preset and cloned voices ([`clone`]). A take check ([`check`]) listens with the
//! `stt` engine; a build without it (feature `ct2`) refuses the request with `WORKER_ERROR`, so the desktop reruns it on Python.

mod audio;
mod blas;
#[cfg_attr(not(any(feature = "ct2", test)), allow(dead_code))]
mod check;
mod clone;
#[cfg_attr(not(any(feature = "ct2", test)), allow(dead_code))]
mod ear;
mod engine;
mod exp;
mod fit;
mod front;
mod head;
mod mt19937;
mod np;
mod npy;
mod pyuni;
mod sndfile;
mod sort;
mod spoken;
mod text;

use crate::download::verify_model;
use crate::error::{Result, WorkerError};
use crate::media::{executable, spawn_capture};
use crate::paths::contained_path;
use crate::pyfmt::{float_repr, tail_chars, truthy};
use crate::render::number;
pub(crate) use blas::OpenBlas;
#[cfg(any(feature = "ct2", test))]
pub(crate) use check::SAME_ENDING;
#[cfg(feature = "ct2")]
pub(crate) use clone::py_path;
use ear::Ear;
#[cfg(feature = "ct2")]
pub(crate) use engine::cpu_count;
use engine::{
    Aloud, Care, Draws, Engine, Paths, Voice, Vote, CLONED_CHOICE_TEMPERATURE, CLONED_TEMPERATURE, PRESET_TEMPERATURE,
};
pub(crate) use exp::{isa, ucrt_log10f, Isa};
use serde_json::{json, Map, Value};
use std::cell::Cell;
#[cfg(feature = "ct2")]
use std::cell::RefCell;
#[cfg(feature = "ct2")]
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// numpy's OpenBLAS, which the engine head loads from the private Python runtime.
pub(crate) const OPENBLAS_DLL: &str = "libscipy_openblas64_-63c857e738469261263c764a36be9436.dll";

/// The private Python runtime's `site-packages`: next to `VANG_PYTHON` when set, else `runtime\python` beside the `worker` folder.
pub(crate) fn site_packages() -> PathBuf {
    let python = std::env::var_os("VANG_PYTHON").filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        let exe = std::env::current_exe().unwrap_or_default();
        exe.parent().and_then(Path::parent).unwrap_or(Path::new(".")).join("runtime").join("python").join("python.exe")
    });
    python.parent().unwrap_or(Path::new(".")).join("Lib").join("site-packages")
}

/// `item.get(key)` is truthy.
fn asks(item: &Value, key: &str) -> bool {
    item.get(key).is_some_and(truthy)
}

/// `stretch(audio, speed, ffmpeg)`: FFmpeg `atempo` over raw float32 samples.
fn stretch(audio: &[f32], speed: &Value, ffmpeg: &str) -> Result<Vec<f32>> {
    // f'atempo={speed}': an int prints without a decimal point
    let tempo = speed.as_i64().map_or_else(|| float_repr(speed.as_f64().unwrap_or(1.0)), |n| n.to_string());
    let args: Vec<String> =
        [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "f32le", "-ar", "48000", "-ac", "1"]
            .into_iter()
            .chain(["-i", "pipe:0", "-af", &format!("atempo={tempo}"), "-f", "f32le", "pipe:1"])
            .map(str::to_string)
            .collect();
    let input: Vec<u8> = audio.iter().flat_map(|x| x.to_le_bytes()).collect();
    let out = spawn_capture(&args, Some(&input))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail = tail_chars(&stderr, 2500);
        return Err(WorkerError::new(
            "AUDIO_PROCESS_FAILED",
            if tail.is_empty() { "Speed change failed." } else { tail },
        ));
    }
    Ok(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

fn silence(n: i64) -> Vec<f32> {
    vec![0.0; n.max(0) as usize]
}

fn total(parts: &[Vec<f32>]) -> i64 {
    parts.iter().map(Vec::len).sum::<usize>() as i64
}

/// The cloned voices of one request. As in Python, each reference is cropped once per request (`crops`), and a voice is enrolled at
/// its first engine call and kept once it succeeds.
// shortcut: voices are keyed by path, VieNeu's memo by content (an LRU of 32); the desktop names assets by content hash, so the two
// differ only for one recording imported in two formats or a request with over 32 references, where the takes stay the same and
// only the K-cond trace repeats an enrollment. Key by content if such requests appear.
struct Clones {
    model_dir: PathBuf,
    io: Option<clone::Io>,
    enroller: Option<clone::Enroller>,
    crops: Vec<(String, clone::Crop)>,
    /// By recording and kept file: voices made of several recordings can share the first one.
    voices: Vec<(String, Option<PathBuf>, Voice)>,
}

impl Clones {
    /// `crops[ref] = clone_reference(ref)` unless this request already cut it.
    fn crop(&mut self, reference: &str, ffmpeg_path: Option<&str>) -> Result<()> {
        if self.io.is_none() {
            self.io = Some(clone::Io::load(&site_packages(), ffmpeg_path)?);
        }
        if !self.crops.iter().any(|(r, _)| r == reference) {
            let crop = self.io.as_ref().expect("loaded above").crop(reference, &clone::Trace::from_env());
            self.crops.push((reference.to_string(), crop));
        }
        Ok(())
    }

    /// Whether the voice of `reference` needs no crop: this request has enrolled it, or an earlier one kept it at `cache`.
    fn recall(&mut self, reference: &str, cache: Option<&Path>) -> bool {
        if self.known(reference, cache).is_some() {
            return true;
        }
        let Some((emb, codes)) = cache.and_then(|c| clone::recall(c, &self.model_dir)) else { return false };
        self.voices.push((reference.to_string(), cache.map(Path::to_path_buf), Voice::cloned(emb, codes)));
        true
    }

    /// Where this request has the voice.
    fn known(&self, reference: &str, cache: Option<&Path>) -> Option<usize> {
        self.voices.iter().position(|(r, c, _)| r == reference && c.as_deref() == cache)
    }

    /// The voice `_resolve_ref(None, crop, denoise=True, use_ref_codes=True)` enrolls from the crop of `reference`, kept at `cache` for
    /// the next request.
    fn voice(&mut self, engine: &Engine, reference: &str, cache: Option<&Path>) -> Result<&Voice> {
        if let Some(at) = self.known(reference, cache) {
            return Ok(&self.voices[at].2);
        }
        if self.enroller.is_none() {
            let (env, options) = engine.sessions();
            self.enroller = Some(clone::Enroller::load(env, options, &self.model_dir)?);
        }
        let crop = &self.crops.iter().find(|(r, _)| r == reference).expect("cropped before synthesis").1;
        let io = self.io.as_ref().expect("loaded with the crop");
        let (emb, codes) = self.enroller.as_ref().expect("loaded above").enroll(io, crop, &clone::Trace::from_env())?;
        if let Some(cache) = cache {
            if let Err(e) = clone::remember(cache, &self.model_dir, &emb, &codes) {
                eprintln!("The voice was not kept: {e}");
            }
            // Deleted while this read with it: the desktop removes the recording first and the kept numbers last.
            if !Path::new(reference).is_file() {
                let _ = std::fs::remove_file(cache);
            }
        }
        self.voices.push((reference.to_string(), cache.map(Path::to_path_buf), Voice::cloned(emb, codes)));
        Ok(&self.voices[self.voices.len() - 1].2)
    }
}

/// `_CHECKERS`: the Whisper engine per `check_model_path`, or why its model cannot be used.
#[cfg(feature = "ct2")]
#[derive(Default)]
struct Checkers(Vec<(String, std::result::Result<crate::stt::Checker, String>)>);

#[cfg(feature = "ct2")]
impl Checkers {
    /// Loads the engines the items need before the first take. A missing or damaged model is reported with each take, as in Python;
    /// anything else that does not load fails the request while the desktop can still rerun it on Python.
    fn load<'a>(items: impl Iterator<Item = &'a Value>) -> Result<Self> {
        let mut all = Self::default();
        for dir in items.filter(|i| asks(i, "check_model_path")).map(|i| i["check_model_path"].as_str()) {
            let dir = dir.ok_or_else(|| WorkerError::py("TypeError", "expected str, bytes or os.PathLike object"))?;
            if all.0.iter().any(|(d, _)| d == dir) {
                continue;
            }
            let checker = match verify_model(Path::new(dir), Some("whisper-small")) {
                Ok(_) => Ok(crate::stt::Checker::load(dir)?),
                Err(e) if e.code.starts_with("MODEL_") => Err(e.message),
                Err(e) => return Err(e),
            };
            all.0.push((dir.to_string(), checker));
        }
        Ok(all)
    }

    /// `check_take`: listens back to a take; a failed check never fails the take.
    fn check(&mut self, take: &Path, text: &str, model_dir: &str, front: &front::Front) -> Value {
        let (_, checker) = self.0.iter_mut().find(|(d, _)| d == model_dir).expect("loaded before the first take");
        match checker.as_mut().map_err(|m| m.clone()).and_then(|c| c.heard(take).map_err(|e| e.message)) {
            Ok((heard, words)) => {
                // By sentence, as the text was read: the rules for signs and for lines in capitals look at one sentence.
                let speak =
                    |t: &str| self::text::normalized_sentences_by_para(t, false, front.normalizer()).concat().join(" ");
                let (wer, mismatches) = check::compare_words(text, &heard, Some(&speak));
                let words: Vec<Value> = words
                    .iter()
                    .map(|(w, start)| json!({"text": w, "start_ms": (start * 1000.0).round_ties_even() as i64}))
                    .collect();
                json!({"model": "whisper-small", "wer": wer, "heard": heard, "mismatches": mismatches, "words": words})
            }
            Err(m) => json!({"model": "whisper-small", "error": m.chars().take(300).collect::<String>()}),
        }
    }
}

/// The two recognisers that compare careful readings (`load`, from their folder), or why there are none: `missing` when the items name no
/// folder, `damaged` when the files in it are not what they should be, `failed` when they cannot be loaded now (memory is short, another
/// program holds one). Then the items are read as without `careful`. The items of a request name one folder.
#[cfg(any(feature = "ct2", test))]
fn load_listeners<T>(items: &[Value], load: impl FnOnce(&Path) -> Result<T>) -> std::result::Result<T, &'static str> {
    let named = items.iter().filter(|i| asks(i, "careful")).find_map(|i| i["listen_model_path"].as_str());
    let dir = Path::new(named.ok_or("missing")?);
    verify_model(dir, Some("reading-check")).and_then(|_| load(dir)).map_err(|e| {
        eprintln!("The readings are not compared: {}: {}", e.code, e.message);
        why_not(&e)
    })
}

/// Whether the pack itself is at fault; the two messages are of an install marker that is no JSON object.
#[cfg(any(feature = "ct2", test))]
fn why_not(e: &WorkerError) -> &'static str {
    let bad =
        e.code.starts_with("MODEL_") || ["JSONDecodeError", "AttributeError"].iter().any(|k| e.message.starts_with(k));
    ["failed", "damaged"][usize::from(bad)]
}

/// Gets each bit of the sound of a take: its file and how many seconds it lasts.
type Heard<'a> = &'a dyn Fn(&Path, f64);

/// Whether the user wrote a pause before part `i` of `split_pauses`, and after it.
fn beside_pause(parts: &[(String, f64)], trailing: f64, i: usize) -> (bool, bool) {
    (parts[i].1 > 0.0, parts.get(i + 1).map_or(trailing, |p| p.1) > 0.0)
}

/// The sampling temperature of a voice: of the first reading, and of those read further to choose from.
fn temperature(cloned: bool) -> [f64; 2] {
    if cloned {
        [CLONED_TEMPERATURE, CLONED_CHOICE_TEMPERATURE]
    } else {
        [PRESET_TEMPERATURE; 2]
    }
}

/// `synth(item)`: one take, or the error to report for it.
/// With `sound`, the take is heard while it is made: it gets a WAV file for each further bit, the last one before the result. `aloud` of
/// the item says "take" when the take is kept too: then a doubtful reading is read again after it was heard, for the take alone.
/// `done` hears which part of a careful reading is over.
#[allow(clippy::too_many_arguments)]
fn synth(
    engine: &Engine,
    draws: &mut Draws,
    clones: &mut Clones,
    item: &Value,
    output_dir: &Path,
    sound: Option<Heard>,
    listeners: Option<(&Ear, &Vote)>,
    done: &dyn Fn(f64),
) -> Result<Value> {
    // voice_kwargs(item): a cloned voice's reference must exist; VieNeu gets it as str(Path(reference_path))
    let reference = match item.get("reference_path").filter(|v| truthy(v)) {
        None => None,
        Some(Value::String(s)) => Some(clone::py_path(s)),
        Some(_) => return Err(WorkerError::py("TypeError", "expected str, bytes or os.PathLike object")),
    };
    if reference.as_ref().is_some_and(|r| !Path::new(r).is_file()) {
        return Err(WorkerError::new("INPUT_MISSING", "Reference voice file is missing."));
    }
    let name = match item.get("output_name") {
        Some(v) if !truthy(v) => uuid::Uuid::new_v4().to_string() + ".wav",
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(WorkerError::py("TypeError", "expected str, bytes or os.PathLike object")),
        None => uuid::Uuid::new_v4().to_string() + ".wav",
    };
    if Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() != Some("wav") {
        return Err(WorkerError::new("INVALID_PATH", "TTS output must be a WAV file."));
    }
    let final_path = contained_path(output_dir, &name)?;
    if final_path.exists() {
        return Err(WorkerError::new("OUTPUT_EXISTS", "A take already exists at that output name."));
    }
    let cache = item.get("voice_cache").and_then(Value::as_str).map(Path::new);
    if let Some(r) = reference.as_ref().filter(|r| !clones.recall(r, cache)) {
        clones.crop(r, item.get("ffmpeg_path").and_then(Value::as_str))?;
    }
    let (parts, trailing) = text::split_pauses(item["text"].as_str().unwrap_or_default())?;
    let speed_value = item.get("speed").cloned().unwrap_or(json!(1));
    let speed = number(Some(&speed_value), "speed", 0.5, 2.0)?;
    let ffmpeg =
        if speed != 1.0 { Some(executable("ffmpeg", item.get("ffmpeg_path").and_then(Value::as_str))?) } else { None };
    let careful = listeners.filter(|_| asks(item, "careful"));
    let temperature = temperature(reference.is_some());
    let voice: &Voice = match &reference {
        Some(r) => clones.voice(engine, r, cache)?,
        None => engine.voice(item.get("voice_id").filter(|v| truthy(v)))?,
    };
    let (mut pieces, mut unstretched): (Vec<Vec<f32>>, Vec<Vec<f32>>) = (Vec::new(), Vec::new());
    let (mut call, mut reread, mut doubtful, mut misread, mut unheard) = (0, 0, Vec::new(), Vec::new(), false);
    let mut bits = 0;
    let mut hear = |more: &[f32]| -> Result<()> {
        if let Some(sound) = sound.filter(|_| !more.is_empty()) {
            let path = final_path.with_extension(format!("{bits}.wav"));
            // The loudest sample of the whole take is not known yet, so the few above the ceiling are cut instead of all made quieter.
            let ceiling = audio::PEAK_CEILING as f32;
            let more: Vec<f32> = more.iter().map(|x| x.clamp(-ceiling, ceiling)).collect();
            audio::save_wav(&path, &more).map_err(|e| WorkerError::py("OSError", e))?;
            sound(&path, more.len() as f64 / audio::SR as f64);
            bits += 1;
        }
        Ok(())
    };
    let mut aloud = (sound.is_some() && ffmpeg.is_none() && parts[0].1 <= 0.0)
        .then(|| Aloud::new(&mut hear, item["aloud"] == "take"));
    for (at, (chunk, before)) in parts.iter().enumerate() {
        pieces.push(silence(audio::py_round(before * 48000.0)));
        if let Some(aloud) = aloud.as_mut().filter(|_| pieces.len() > 1) {
            aloud.give(pieces[pieces.len() - 1].clone(), true)?;
        }
        let part_done = |part| done((at as f64 + part) / parts.len() as f64);
        let care = careful.map(|listeners| Care { listeners, done: &part_done });
        let engine::Reading { audio: reading, reread: again, doubtful: doubts, misread: unclear, unheard: deaf } =
            engine.infer(
                chunk,
                voice,
                temperature,
                draws,
                &name,
                &mut call,
                beside_pause(&parts, trailing, at),
                &mut aloud,
                care.as_ref(),
            )?;
        unheard |= deaf;
        misread.extend(unclear);
        reread += again;
        doubtful.extend(doubts);
        if let Some(ff) = &ffmpeg {
            unstretched.push(silence(audio::py_round(total(&pieces) as f64 * speed) - total(&unstretched)));
            pieces.push(stretch(&reading, &speed_value, ff)?);
            unstretched.push(reading);
        } else {
            pieces.push(reading);
        }
    }
    let mut samples = pieces.concat();
    samples.extend(silence(audio::py_round(trailing * 48000.0)));
    let peak = samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if samples.is_empty() || !samples.iter().all(|x| x.is_finite()) || f64::from(peak) < 1e-7 {
        return Err(WorkerError::new("INVALID_AUDIO", "Engine returned empty, silent or non-finite audio."));
    }
    if let Some(aloud) = &mut aloud {
        aloud.give(silence(audio::py_round(trailing * 48000.0)), true)?;
    }
    let peak = f64::from(peak);
    let save = |path: &Path, data: &[f32]| {
        audio::save_wav(path, &audio::limit_peak(data, peak)).map_err(|e| WorkerError::py("OSError", e))
    };
    let stem = final_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let raw_path = final_path.with_file_name(format!("{stem}.raw.wav"));
    if ffmpeg.is_some() {
        let mut raw = unstretched.concat();
        raw.extend(silence(audio::py_round(samples.len() as f64 * speed) - total(&unstretched)));
        save(&raw_path, &raw)?;
    }
    save(&final_path, &samples)?;
    // Pause marks at the very start or end are wanted silence, so that edge stays.
    let (start_ms, end_ms) = audio::speech_edges(&samples, parts[0].1 > 0.0, trailing > 0.0);
    let mut result = json!({"path": final_path.to_string_lossy(), "duration_ms": audio::py_round(samples.len() as f64 / 48.0),
        "sample_rate": 48000, "speech_start_ms": start_ms, "speech_end_ms": end_ms});
    if ffmpeg.is_some() {
        result["raw_path"] = json!(raw_path.to_string_lossy());
        result["speed"] = speed_value;
    }
    if reread > 0 {
        result["reread"] = json!(reread);
    }
    if !doubtful.is_empty() {
        result["doubtful"] = json!(doubtful);
    }
    if asks(item, "careful") {
        result["careful"] = json!(careful.is_some() && !unheard);
    }
    if !misread.is_empty() {
        result["misread"] = json!(misread);
    }
    Ok(result)
}

/// The speech engine between the requests of the kept reader, with the model folder and the install marker it was loaded from.
#[derive(Default)]
pub struct Kept(Option<(PathBuf, Vec<u8>, Engine)>);

impl Kept {
    fn marker(model_dir: &Path) -> Vec<u8> {
        std::fs::read(model_dir.join("installed.json")).unwrap_or_default()
    }

    /// Whether the engine of this very installation is loaded.
    fn holds(&self, model_dir: &Path) -> bool {
        self.0.as_ref().is_some_and(|(dir, marker, _)| dir == model_dir && *marker == Self::marker(model_dir))
    }

    /// The engine of a verified model folder, loaded unless it already is.
    fn engine(&mut self, model_dir: &Path) -> Result<&Engine> {
        if !self.holds(model_dir) {
            self.0 = None; // first, so there are never two in memory
            let sp = site_packages();
            let marker = Self::marker(model_dir);
            let engine = Engine::load(&Paths {
                ort_dll: crate::health::ort_dll_path(),
                openblas_dll: sp.join("numpy.libs").join(OPENBLAS_DLL),
                model_dir: model_dir.to_path_buf(),
                sea_g2p_bin: sp.join("sea_g2p").join("sea_g2p.bin"),
                voices_json: sp.join("vieneu").join("assets").join("voices_v3_turbo.json"),
            })?;
            self.0 = Some((model_dir.to_path_buf(), marker, engine));
        }
        Ok(&self.0.as_ref().expect("loaded above").2)
    }

    /// `warm(payload)`: loads the engine and has it say a word nobody hears, because the first reading of a fresh engine is slower.
    pub fn warm(&mut self, payload: &Map<String, Value>) -> Result<Value> {
        let model_dir = Path::new(payload.get("model_path").and_then(Value::as_str).unwrap_or_default());
        if !self.holds(model_dir) {
            verify_model(model_dir, Some("vieneu-v3"))?;
            let engine = self.engine(model_dir)?;
            engine.infer(
                "xin chào",
                engine.voice(None)?,
                temperature(false),
                &mut Draws::from_env(),
                "",
                &mut 0,
                (false, false),
                &mut None,
                None,
            )?;
        }
        Ok(json!({}))
    }
}

/// Which items hold a text the engine cannot read. In a batch each is reported through `emit_item` and the others go on; a single
/// item's refusal is the request's error.
fn refuse_texts(items: &[Value], batch: bool, emit_item: &dyn Fn(usize, &str, Value)) -> Result<Vec<bool>> {
    let mut refused = vec![false; items.len()];
    for (i, item) in items.iter().enumerate() {
        // `item.get('text', '') if isinstance(item, dict) else None`, which must be a str
        let text = item.as_object().and_then(|o| o.get("text").map_or(Some(""), Value::as_str));
        if let Err(e) = text::check_text(text) {
            if !batch {
                return Err(e);
            }
            emit_item(i, "error", json!({"code": e.code, "message": e.message}));
            refused[i] = true;
        }
    }
    Ok(refused)
}

/// Somebody listens to this while it is made. Until it is dropped this process goes before the programs a busy computer runs at normal
/// priority, but only as long as the voice would soon run out of sound: a small computer stutters under it.
struct Ahead {
    usual: u32,
    pace: Arc<Mutex<Pace>>,
}

#[derive(Default)]
struct Pace {
    /// When the first sound was there, and the seconds of sound made since.
    begun: Option<Instant>,
    made: f64,
    done: bool,
}

impl Ahead {
    fn new() -> Self {
        let (usual, pace) = (priority(), Arc::new(Mutex::new(Pace::default())));
        set_priority(ABOVE_NORMAL);
        let watched = pace.clone();
        std::thread::spawn(move || {
            let mut ahead = true;
            loop {
                std::thread::sleep(Duration::from_millis(100));
                // Held while the priority is changed, so that it stays as `drop` leaves it.
                let pace = watched.lock().unwrap();
                if pace.done {
                    break;
                }
                let spare = pace.made - pace.begun.map_or(0.0, |t| t.elapsed().as_secs_f64());
                let wanted = goes_first(ahead, spare);
                if wanted != ahead {
                    set_priority(if wanted { ABOVE_NORMAL } else { usual });
                }
                ahead = wanted;
            }
        });
        Ahead { usual, pace }
    }

    fn made(&self, seconds: f64) {
        let mut pace = self.pace.lock().unwrap();
        pace.begun.get_or_insert_with(Instant::now);
        pace.made += seconds;
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.pace.lock().unwrap().done = true;
        set_priority(self.usual);
    }
}

/// Whether the voice goes first with `spare` seconds of sound nobody has heard yet; two limits, so it does not change with every sound.
fn goes_first(ahead: bool, spare: f64) -> bool {
    spare < if ahead { 2.0 } else { 1.0 }
}

const ABOVE_NORMAL: u32 = 0x8000;

fn priority() -> u32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetPriorityClass};
        // SAFETY: a plain query about this process, whose pseudo handle is always valid.
        unsafe { GetPriorityClass(GetCurrentProcess()) }
    }
    #[cfg(not(windows))]
    0
}

/// A class Windows refuses (0, when it could not be read) changes nothing.
fn set_priority(class: u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass};
        // SAFETY: changes only this process, whose pseudo handle is always valid.
        unsafe { SetPriorityClass(GetCurrentProcess(), class) };
    }
    #[cfg(not(windows))]
    let _ = class;
}

/// `tts(payload, output_dir, progress, emit_item)`: one item, or `payload["items"]` with one engine load, each reported through
/// `emit_item(index, "result" | "error", value)`, and with `aloud` also each bit of its sound as soon as it is there (`"sound"`, the
/// path of a WAV file). The engine stays in `kept`.
pub fn tts(
    kept: &mut Kept,
    payload: &Map<String, Value>,
    output_dir: &Path,
    progress: &dyn Fn(f64, &str),
    emit_item: &dyn Fn(usize, &str, Value),
) -> Result<Value> {
    let batch = payload.contains_key("items");
    let single = [Value::Object(payload.clone())];
    let listed = if batch { payload["items"].as_array().map(Vec::as_slice) } else { Some(&single[..]) };
    let ahead = listed.unwrap_or_default().iter().any(|i| asks(i, "aloud")).then(Ahead::new);
    #[cfg(not(feature = "ct2"))]
    if listed.unwrap_or_default().iter().any(|i| asks(i, "check_model_path") || asks(i, "listen_model_path")) {
        return Err(WorkerError::new("WORKER_ERROR", "This build has no engine that listens to takes."));
    }
    let model_dir = match payload.get("model_path") {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(WorkerError::py("TypeError", "expected str, bytes or os.PathLike object")),
    };
    let model_dir = PathBuf::from(model_dir);
    let loaded = kept.holds(&model_dir);
    if !loaded {
        verify_model(&model_dir, Some("vieneu-v3"))?;
    }
    let items = match listed {
        Some(items) if (1..=1000).contains(&items.len()) => items,
        _ => return Err(WorkerError::new("INVALID_REQUEST", "items must list 1..1000 segments.")),
    };
    let refused = refuse_texts(items, batch, emit_item)?;
    if refused.iter().all(|r| *r) {
        return Ok(json!({"count": items.len()})); // nothing to read: do not load the engine
    }
    if !loaded {
        progress(0.05, "Loading local VieNeu CPU model");
    }
    let engine = kept.engine(&model_dir)?;
    #[cfg(feature = "ct2")]
    let recognisers = load_listeners(items, |dir| {
        let (env, options) = engine.sessions();
        let vote = crate::stt::Checker::load(&dir.join("vote").to_string_lossy())?;
        Ok((Ear::load(env, options, &dir.join("ear"))?, RefCell::new(vote)))
    });
    #[cfg(feature = "ct2")]
    let hearing = recognisers.as_ref().ok().map(|(ear, vote)| {
        let vote = |wav: &[f32], text: &str, foreign: &HashSet<String>| {
            let heard = vote.borrow_mut().text(&ear::to_16k(wav))?;
            let speak = |t: &str| text::normalize(t, engine.front().normalizer(), false);
            Ok(check::missed_words(text, &heard, foreign, Some(&speak)))
        };
        (ear, vote)
    });
    #[cfg(feature = "ct2")]
    let listeners = hearing.as_ref().map(|(ear, vote)| (*ear, vote as &Vote));
    #[cfg(not(feature = "ct2"))]
    let (listeners, recognisers): (Option<(&Ear, &Vote)>, std::result::Result<(), &str>) = (None, Err("missing"));
    #[cfg(feature = "ct2")]
    let mut checkers =
        Checkers::load(items.iter().zip(&refused).filter(|(_, refused)| !**refused).map(|(item, _)| item))?;
    #[cfg_attr(not(feature = "ct2"), allow(unused_mut))]
    let mut take = |draws: &mut Draws, clones: &mut Clones, item: &Value, sound: Option<Heard>, done: &dyn Fn(f64)| {
        #[cfg_attr(not(feature = "ct2"), allow(unused_mut))]
        let mut result = synth(engine, draws, clones, item, output_dir, sound, listeners, done)?;
        if let Some(why) = recognisers.as_ref().err().filter(|_| asks(item, "careful")) {
            result["reading_check"] = json!(why);
        }
        #[cfg(feature = "ct2")]
        if asks(item, "check_model_path") {
            let [path, text, model] =
                [&result["path"], &item["text"], &item["check_model_path"]].map(|v| v.as_str().unwrap_or(""));
            result["check"] = checkers.check(Path::new(path), text, model, engine.front());
        }
        Ok::<_, WorkerError>(result)
    };
    crate::protocol::wanted()?;
    std::fs::create_dir_all(output_dir).map_err(|e| WorkerError::py("OSError", e))?;
    let mut draws = Draws::from_env();
    let mut clones = Clones { model_dir, io: None, enroller: None, crops: Vec::new(), voices: Vec::new() };
    if !batch {
        progress(0.3, "Synthesizing speech");
        let done = |part: f64| progress(0.3 + 0.7 * part, "Synthesizing speech");
        return take(&mut draws, &mut clones, &items[0], None, &done);
    }
    for (i, item) in items.iter().enumerate() {
        if refused[i] {
            continue;
        }
        let done = |part: f64| {
            let all = items.len();
            progress(0.1 + 0.9 * (i as f64 + part) / all as f64, &format!("Synthesizing {}/{all}", i + 1));
        };
        done(0.0);
        // What is heard early must be what is kept, and a careful reading is chosen only when it is whole.
        let aloud = asks(item, "aloud") && !(asks(item, "careful") && listeners.is_some());
        let heard = Cell::new(false);
        let made = |seconds: f64| ahead.iter().for_each(|a| a.made(seconds));
        let sound = |path: &Path, seconds: f64| {
            heard.set(true);
            emit_item(i, "sound", json!(path.to_string_lossy()));
            made(seconds);
        };
        match take(&mut draws, &mut clones, item, aloud.then_some(&sound as _), &done) {
            Ok(result) => {
                if !heard.get() {
                    made(result["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0);
                }
                emit_item(i, "result", result)
            }
            Err(e) if e.code == "CANCELLED" => return Err(e),
            Err(e) => emit_item(i, "error", json!({"code": e.code, "message": e.message})),
        }
    }
    Ok(json!({"count": items.len()}))
}

/// `clone_preview(payload, output_dir, progress)`.
pub fn clone_preview(payload: &Map<String, Value>, output_dir: &Path, progress: &dyn Fn(f64, &str)) -> Result<Value> {
    clone::clone_preview(payload, output_dir, progress, &site_packages())
}

/// `voice_match(payload, progress)`.
pub fn voice_match(payload: &Map<String, Value>, progress: &dyn Fn(f64, &str)) -> Result<Value> {
    clone::voice_match(payload, progress, &site_packages())
}

/// `voice_fit(payload, output_dir, progress)`.
pub fn voice_fit(payload: &Map<String, Value>, output_dir: &Path, progress: &dyn Fn(f64, &str)) -> Result<Value> {
    fit::voice_fit(payload, output_dir, progress, &site_packages())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_knows_the_pauses_the_user_wrote_beside_it() {
        let beside = |text: &str| -> Vec<(bool, bool)> {
            let (parts, trailing) = text::split_pauses(text).unwrap();
            (0..parts.len()).map(|i| beside_pause(&parts, trailing, i)).collect()
        };
        assert_eq!(beside("Một. Hai."), [(false, false)]);
        assert_eq!(beside("Chờ. [nghỉ 0.5s] Xong. [nghỉ 1s] Đi."), [(false, true), (true, true), (true, false)]);
        assert_eq!(beside("[nghỉ 1s] Đi. [nghỉ 1s]"), [(true, true)]);
    }

    #[test]
    fn voices_that_share_their_first_recording_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let model_dir = dir.path().join("model");
        std::fs::create_dir(&model_dir).unwrap();
        std::fs::write(model_dir.join("installed.json"), "pack").unwrap();
        let (a, b) = (dir.path().join("a.voice"), dir.path().join("b.voice"));
        clone::remember(&a, &model_dir, &[0.25], &[1]).unwrap();
        clone::remember(&b, &model_dir, &[0.5], &[2]).unwrap();
        let mut clones = Clones { model_dir, io: None, enroller: None, crops: Vec::new(), voices: Vec::new() };
        assert!(
            clones.recall("x.wav", Some(&a)) && clones.recall("x.wav", Some(&b)) && clones.recall("x.wav", Some(&a))
        );
        let of = |cache: &Path| clones.known("x.wav", Some(cache));
        assert_eq!((of(&a), of(&b), clones.voices.len()), (Some(0), Some(1), 2));
        assert!(!clones.recall("x.wav", None), "nor is either the recording alone");
    }

    #[test]
    fn a_cloned_voice_read_once_is_cooler_than_one_to_choose_from() {
        assert_eq!(temperature(true), [CLONED_TEMPERATURE, CLONED_CHOICE_TEMPERATURE]);
        assert!(temperature(true)[0] < temperature(true)[1]);
        assert_eq!(temperature(false), [PRESET_TEMPERATURE; 2]);
        let python = include_str!("../../../worker/main.py"); // the fallback reads once, with the same voice
        assert!(python.contains(&format!("\nCLONED_TEMPERATURE = {CLONED_TEMPERATURE}")));
        assert!(python.contains(&format!("\nPRESET_TEMPERATURE = {PRESET_TEMPERATURE}")));
    }

    /// Only models that are not what they should be are to be fetched anew; short memory or a file in use says nothing about them.
    #[test]
    fn a_pack_that_cannot_be_opened_is_not_called_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let ask = |careful: bool| [json!({"careful": careful, "listen_model_path": dir.path().to_str()})];
        let fine = |_: &Path| Ok(());
        assert_eq!(load_listeners(&[json!({"careful": true, "listen_model_path": null})], fine), Err("missing"));
        assert_eq!(load_listeners(&ask(false), fine), Err("missing"), "nobody asked");
        assert_eq!(load_listeners(&ask(true), fine), Err("damaged"), "an empty folder");
        for broken in ["no json", "[]"] {
            std::fs::write(dir.path().join("installed.json"), broken).unwrap();
            assert_eq!(load_listeners(&ask(true), fine), Err("damaged"), "{broken}");
        }
        assert_eq!(why_not(&WorkerError::new("OrtError", "bad allocation")), "failed");
        assert_eq!(why_not(&WorkerError::new("MODEL_CHECKSUM", "x")), "damaged");
    }

    #[cfg(windows)]
    #[test]
    fn a_reading_goes_first_only_while_its_sound_runs_short() {
        assert_eq!([0.0, 1.5, 2.5].map(|spare| goes_first(true, spare)), [true, true, false]);
        assert_eq!([2.5, 1.5, 0.5, -3.0].map(|spare| goes_first(false, spare)), [false, false, true, true]);
        let becomes = |class: u32| {
            let asked = Instant::now();
            while priority() != class && asked.elapsed().as_secs() < 20 {
                std::thread::sleep(Duration::from_millis(50));
            }
            priority() == class
        };
        let usual = priority();
        let ahead = Ahead::new();
        assert_eq!(priority(), ABOVE_NORMAL);
        // Four seconds to see it: a busy computer may leave the watching thread out for more than one.
        ahead.made(6.0);
        assert!(becomes(usual), "enough to hear");
        assert!(becomes(ABOVE_NORMAL), "it runs out");
        drop(ahead);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(priority(), usual);
    }

    #[test]
    fn a_bad_text_is_refused_alone_in_a_batch() {
        let seen = std::cell::RefCell::new(Vec::new());
        let emit = |i: usize, key: &str, v: Value| seen.borrow_mut().push((i, key.to_string(), v["code"].clone()));
        let items = [json!({"text": " "}), json!({"text": "Xin chào"}), json!({"text": "b".repeat(601)}), json!(7)];
        assert_eq!(refuse_texts(&items, true, &emit).unwrap(), [true, false, true, true]);
        let want: Vec<_> = [0, 2, 3].map(|i| (i, "error".to_string(), json!("INVALID_TEXT"))).into();
        assert_eq!(seen.take(), want);
        assert_eq!(refuse_texts(&items[..1], false, &emit).unwrap_err().code, "INVALID_TEXT");
        assert!(seen.take().is_empty());
    }

    /// What `parity/tts_cases.py` records for one line, from the port.
    fn record(text: &str, front: &front::Front) -> Value {
        let read = |chunk: &str| {
            let phonemes = front.phonemes(chunk);
            let ids = front.ids(&phonemes).unwrap();
            json!([phonemes, ids])
        };
        let mut rec = json!({"text": text, "check": null});
        if let Err(e) = text::check_text(Some(text)) {
            rec["check"] = json!({"code": e.code, "message": e.message});
            return rec;
        }
        match text::split_pauses(text) {
            Err(e) => rec["pauses"] = json!({"code": e.code, "message": e.message}),
            Ok((parts, trailing)) => {
                rec["parts"] = json!(parts);
                rec["trailing"] = json!(trailing);
                let chunks: Vec<Value> = parts
                    .iter()
                    .map(|(part, _)| {
                        let (chunks, gaps) = text::chunks_with_gaps(part, front.normalizer(), false);
                        let readings: Vec<Value> = chunks.iter().map(|c| read(c)).collect();
                        json!({"chunks": chunks, "gaps": gaps, "readings": readings})
                    })
                    .collect();
                rec["chunks"] = json!(chunks);
            }
        }
        if pyuni::len(text) <= 600 {
            rec["line"] = read(text);
        }
        rec
    }

    /// Rows L and P1: the port against the v1.0.16 worker's own output for every corpus line (`parity/tts_cases.py`). Runs when
    /// `VANG_TTS_CASES` names that file; `VANG_TTS_MODEL` is the vieneu-v3 folder and `VANG_PYTHON` the runtime's python.exe.
    #[test]
    fn recorded_cases_match_python() {
        let Some(cases) = std::env::var_os("VANG_TTS_CASES") else { return };
        let model = PathBuf::from(std::env::var_os("VANG_TTS_MODEL").expect("VANG_TTS_MODEL"));
        let sp = site_packages();
        let onnx = model.join("backbone").join("onnx_update");
        let front = front::Front::load(&sp.join("sea_g2p").join("sea_g2p.bin"), &onnx.join("tokenizer.json")).unwrap();
        let recorded = std::fs::read_to_string(cases).unwrap();
        let mut lines = recorded.lines();
        let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let voices = std::fs::read(sp.join("vieneu").join("assets").join("voices_v3_turbo.json")).unwrap();
        let (described, default_voice) = engine::describe_voices(&serde_json::from_slice(&voices).unwrap());
        assert_eq!(json!({"voices": described, "default_voice": default_voice}), head, "preset voices");
        // The worker's own rules up to the sounds: a bracket that is no cue, also one the chunker cuts, and an English sentence with a brand.
        let say = |t: &str| {
            let chunks = text::chunks_with_gaps(t, front.normalizer(), false).0;
            chunks.iter().map(|c| front.phonemes(c)).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(say("[FREESHIP VIETTEL POST] Hôm nay"), say("freeship việt theo post hôm nay"));
        let long = format!("[FLASH SALE ZALOPAY! {}]", "Con voi đi chậm rãi trong rừng. ".repeat(12));
        assert!(say(&long).starts_with("flˈæʃ sˈeɪl zˈaː lˈo "), "{}", say(&long));
        assert!(say("Thế đó. The TPBank app is fast.").contains("ðə tˌiːpˈiː bˈæŋk "));
        let (mut total, mut differ, mut kept) = (0, 0, 0);
        for line in lines {
            let want: Value = serde_json::from_str(line).unwrap();
            let text = want["text"].as_str().unwrap();
            let norm = front.normalizer();
            // Twice, as `Front` does: a letter P may be written out only in the second pass.
            let ours = |s: &str| {
                let once = norm.normalize(s, false);
                text::normalize(s, norm, false) != once
                    || text::normalize(&once, norm, false) != norm.normalize(&once, false)
            };
            // `Front::phonemes` adds a word to a short line, and the line is no longer all in capitals.
            let probe = format!("{text} ơi");
            if ours(text)
                || spoken::spoken(&probe) != probe
                || ours(&probe)
                || text.split('\n').flat_map(text::split_into_sentences).any(|s| {
                    // The text on each side of a cue is normalised by itself, and so is a bracket that is no cue.
                    let said = |(i, part): (usize, &&str)| i % 2 == 0 || text::emotion_tag_token(part).is_none();
                    // Behind a cue a mark starts no list: "[thở dài] + Huế" has its plus read.
                    let sign = |(i, part): (usize, &&str)| {
                        i > 0 && i % 2 == 0 && part.trim_start().starts_with(['+', '*', '#', '>'])
                    };
                    ours(&s) || text::emotion_split(&s).iter().enumerate().any(|at| said(at) && ours(at.1) || sign(at))
                })
            {
                kept += 1; // the worker's own rules, tested in text.rs: Python reads these sentences otherwise
                continue;
            }
            let got = record(text, &front);
            total += 1;
            if got != want {
                differ += 1;
                if differ <= 20 {
                    eprintln!("DIFFERS\n python {want}\n rust   {got}");
                }
            }
        }
        eprintln!("rows L and P1: {total} lines, {differ} differ; {kept} more read by the worker's own rules");
        // A floor, so that the filter above cannot grow until it compares nothing.
        assert!(total > 11_400 && differ == 0);
    }

    /// The Rust form of `test_clone_preview_matches_what_synthesis_enrolls`: the preview is the denoised clip a cloned `tts`
    /// enrolls, within 1e-4 as in Python (the enrollment's denoiser runs with the engine's session options, the preview's with ORT's
    /// defaults, and the preview is PCM_24).
    /// Runs when `VANG_TTS_MODEL` names the vieneu-v3 folder, `VANG_PYTHON` the runtime's python.exe and `VANG_FFMPEG` its
    /// ffmpeg.exe.
    #[test]
    fn clone_preview_matches_what_synthesis_enrolls() {
        let (Some(model), Some(_), Some(_)) =
            (std::env::var("VANG_TTS_MODEL").ok(), std::env::var_os("VANG_PYTHON"), std::env::var_os("VANG_FFMPEG"))
        else {
            return;
        };
        // The worker reads models.json and onnxruntime.dll beside its exe, as scripts/stage-worker.ps1 lays them out.
        let here = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("worker").join("models.json"), here.join("models.json")).unwrap();
        let ort = site_packages().join("onnxruntime").join("capi").join("onnxruntime.dll");
        std::fs::copy(ort, here.join("onnxruntime.dll")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        // A noisy, syllable-gated harmonic tone after 1 s of near silence: something to trim, crop and denoise.
        let sr = 24000;
        let mut seed = 0x2545_f491u32;
        let audio: Vec<f32> = (0..12 * sr)
            .map(|i| {
                let t = i as f64 / sr as f64;
                let voiced = f64::from(u8::from((2.0 * std::f64::consts::PI * 3.0 * t).sin() > -0.3 && t > 1.0));
                let tone: f64 =
                    (1..=5).map(|k| (2.0 * std::f64::consts::PI * 180.0 * k as f64 * t).sin() / k as f64).sum();
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (0.2 * voiced * tone + 0.01 * (f64::from(seed >> 8) / f64::from(1u32 << 24) * 2.0 - 1.0)) as f32
            })
            .collect();
        let reference = dir.path().join("reference.wav").to_string_lossy().into_owned();
        let snd =
            sndfile::SndFile::load_pinned(&site_packages().join("_soundfile_data").join("libsndfile_x64.dll")).unwrap();
        snd.write(&reference, &audio, sr, sndfile::Subtype::Pcm16).unwrap();
        let payload = |extra: Value| {
            let mut p = json!({"model_path": model, "reference_path": reference});
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            p.as_object().unwrap().clone()
        };
        let out = dir.path().join("out");
        let (kept, again) = (dir.path().join("kept.voice"), dir.path().join("again.voice"));
        let read = |name: &str, cache: &Path| {
            let item = json!({"text": "Xin chào.", "output_name": name, "voice_cache": cache.to_string_lossy()});
            tts(&mut Kept::default(), &payload(item), &out, &|_, _| {}, &|_, _, _| {}).unwrap();
        };
        read("take.wav", &kept);
        // The next request takes what this one kept, and enrolling again gives the same numbers.
        read("take2.wav", &kept);
        assert_eq!(clone::DENOISED.with_borrow(Vec::len), 1);
        read("take3.wav", &again);
        assert_eq!(clone::DENOISED.with_borrow_mut(|d| d.drain(1..).count()), 1);
        assert!(std::fs::read(&kept).unwrap() == std::fs::read(&again).unwrap());
        let preview = clone_preview(&payload(json!({"output_name": "preview.wav"})), &out, &|_, _| {}).unwrap();
        let captured = clone::DENOISED.take();
        let data = snd.read(preview["path"].as_str().unwrap()).unwrap();
        assert_eq!((data.rate, captured.len()), (44100, 2));
        assert_eq!(data.samples.len(), captured[0].len());
        let worst = data.samples.iter().zip(&captured[0]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst <= 1e-4, "{worst}");
    }
}
