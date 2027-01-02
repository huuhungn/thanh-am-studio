//! `vang-diarize hear <audio.npy> <words.json> <pieces.json>`: what the Vietnamese zipformer (a sherpa-onnx transducer) hears in each
//! piece (sample range) of a float32 16 kHz `.npy`, as `[[{"start", "text", "p"}, ...], ...]`: one list per piece, each word with its
//! start in seconds from the beginning of the audio and the lowest probability of its tokens. `pieces.json` holds
//! `[model_dir, [[start, end], ...]]`.

use super::{c_path, export, load_dll, read_npy, sherpa_dir, Fail, Handle, SAMPLE_RATE};
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, OsString};
use std::path::{Path, PathBuf};

/// sherpa-onnx 2.0.1 c-api.h, `SherpaOnnxOfflineRecognizerConfig`; the members of the other model families stay zero. Each run of
/// them is an array of pointer-sized words, as their strings and padded numbers take.
#[repr(C)]
struct RecognizerCfg {
    sample_rate: i32,
    feature_dim: i32,
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    paraformer_to_tdnn: [usize; 9],
    tokens: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    telespeech_to_cohere: [usize; 1 + 44],
    lm_model: *const c_char,
    lm_scale: f32,
    decoding_method: *const c_char,
    max_active_paths: i32,
    hotwords_file: *const c_char,
    hotwords_score: f32,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    homophones: [usize; 3],
    ctc_fst: [usize; 2],
}

/// The start of `SherpaOnnxOfflineRecognizerResult`, as far as it is read.
#[repr(C)]
struct Heard {
    text: *const c_char,
    timestamps: *const f32,
    count: i32,
    tokens: *const c_char,
    tokens_arr: *const *const c_char,
    json: *const c_char,
    lang: *const c_char,
    emotion: *const c_char,
    event: *const c_char,
    durations: *const f32,
    ys_log_probs: *const f32,
}

/// A shorter piece has no frame for the encoder, which then ends the process. Nobody says a word in it.
const LEAST: usize = SAMPLE_RATE as usize / 10;

struct Recognizer {
    create: unsafe extern "C" fn(*const RecognizerCfg) -> Handle,
    destroy: unsafe extern "C" fn(Handle),
    stream: unsafe extern "C" fn(Handle) -> Handle,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    decode: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle) -> *const Heard,
    destroy_result: unsafe extern "C" fn(*const Heard),
    destroy_stream: unsafe extern "C" fn(Handle),
}

fn load(dir: &Path) -> Result<Recognizer, Fail> {
    let (module, dll): (*mut c_void, PathBuf) = load_dll(dir)?;
    // SAFETY: each type above is the c-api.h prototype of the export it names.
    unsafe {
        Ok(Recognizer {
            create: export(module, &dll, c"SherpaOnnxCreateOfflineRecognizer")?,
            destroy: export(module, &dll, c"SherpaOnnxDestroyOfflineRecognizer")?,
            stream: export(module, &dll, c"SherpaOnnxCreateOfflineStream")?,
            accept: export(module, &dll, c"SherpaOnnxAcceptWaveformOffline")?,
            decode: export(module, &dll, c"SherpaOnnxDecodeOfflineStream")?,
            result: export(module, &dll, c"SherpaOnnxGetOfflineStreamResult")?,
            destroy_result: export(module, &dll, c"SherpaOnnxDestroyOfflineRecognizerResult")?,
            destroy_stream: export(module, &dll, c"SherpaOnnxDestroyOfflineStream")?,
        })
    }
}

/// Tokens (text, start, log probability) as words: a token that starts with a space (or the sentencepiece mark) opens a word.
fn words(tokens: &[(String, f32, f32)], offset: f64) -> Vec<Value> {
    let mut out: Vec<(f64, String, f32)> = Vec::new();
    for (token, at, lp) in tokens {
        let text = token.trim_start_matches([' ', '\u{2581}']);
        if out.is_empty() || text.len() < token.len() {
            out.push((offset + f64::from(*at), String::new(), 0.0));
        }
        let word = out.last_mut().expect("opened");
        word.1.push_str(text);
        word.2 = word.2.min(*lp);
    }
    out.retain(|w| !w.1.is_empty());
    out.into_iter()
        .map(|(start, text, lp)| json!({"start": start, "text": text.to_lowercase(), "p": f64::from(lp).exp()}))
        .collect()
}

/// `[model_dir, [[start, end], ...]]`, every piece inside the audio.
fn parse_spec(spec: &str, samples: usize) -> Result<(PathBuf, Vec<(usize, usize)>), Fail> {
    let bad = || Fail::new("ValueError", "hear needs [model_dir, [[start, end], ...]] with pieces inside the audio");
    let v: Value = serde_json::from_str(spec).map_err(|_| bad())?;
    let dir = v[0].as_str().ok_or_else(bad)?;
    let pieces = v[1].as_array().ok_or_else(bad)?.iter().map(|p| {
        let (a, b) = (p[0].as_u64()? as usize, p[1].as_u64()? as usize);
        (a < b && b <= samples && b - a <= i32::MAX as usize).then_some((a, b))
    });
    Ok((PathBuf::from(dir), pieces.collect::<Option<_>>().ok_or_else(bad)?))
}

/// The words in each piece. `heard` gets the end of each piece that was listened to.
///
/// # Safety
/// `recognizer` is a live handle of `api`.
unsafe fn listen(
    api: &Recognizer,
    recognizer: Handle,
    audio: &[f32],
    pieces: &[(usize, usize)],
    heard: impl Fn(usize),
) -> Vec<Value> {
    let mut out = Vec::new();
    for &(a, b) in pieces {
        let samples = &audio[a..b];
        if samples.len() < LEAST {
            out.push(json!([]));
            continue;
        }
        // SAFETY: the recogniser is live; the stream and its result are used and destroyed once here; arrays are read within `count`.
        let tokens: Vec<(String, f32, f32)> = unsafe {
            let stream = (api.stream)(recognizer);
            (api.accept)(stream, SAMPLE_RATE, samples.as_ptr(), samples.len() as i32);
            (api.decode)(recognizer, stream);
            let r = (api.result)(stream);
            let tokens = r.as_ref().map(|r| {
                (0..r.count.max(0) as usize)
                    .map(|i| {
                        let at = |p: *const f32, none: f32| if p.is_null() { none } else { *p.add(i) };
                        let token = CStr::from_ptr(*r.tokens_arr.add(i)).to_string_lossy().into_owned();
                        (token, at(r.timestamps, 0.0), at(r.ys_log_probs, 0.0))
                    })
                    .collect()
            });
            if !r.is_null() {
                (api.destroy_result)(r);
            }
            (api.destroy_stream)(stream);
            tokens.unwrap_or_default()
        };
        out.push(Value::Array(words(&tokens, a as f64 / f64::from(SAMPLE_RATE))));
        heard(b);
    }
    out
}

pub fn run(args: &[OsString]) -> Result<(), Fail> {
    let (Some(audio), Some(out_path), Some(spec)) = (args.get(1), args.get(2), args.get(3)) else {
        return Err(Fail::new("IndexError", "list index out of range"));
    };
    let audio = read_npy(Path::new(audio))?;
    let spec = std::fs::read_to_string(spec).map_err(|e| Fail::new("OSError", e))?;
    let (model_dir, pieces) = parse_spec(&spec, audio.len())?;
    let api = load(&sherpa_dir())?;
    let file = |name: &str| c_path(&model_dir.join(name));
    let (encoder, decoder, joiner, tokens) =
        (file("encoder.int8.onnx")?, file("decoder.onnx")?, file("joiner.int8.onnx")?, file("tokens.txt")?);
    // SAFETY: all-zero is valid for every field (numbers and null strings, which the C API replaces by its defaults).
    let mut config: RecognizerCfg = unsafe { std::mem::zeroed() };
    (config.sample_rate, config.feature_dim) = (SAMPLE_RATE, 80);
    (config.encoder, config.decoder) = (encoder.as_ptr(), decoder.as_ptr());
    (config.joiner, config.tokens) = (joiner.as_ptr(), tokens.as_ptr());
    (config.num_threads, config.provider, config.model_type) = (4, c"cpu".as_ptr(), c"transducer".as_ptr());
    (config.decoding_method, config.max_active_paths) = (c"modified_beam_search".as_ptr(), 8);
    // SAFETY: `config` and the strings it points to outlive the call.
    let recognizer = unsafe { (api.create)(&config) };
    if recognizer.is_null() {
        return Err(Fail::new("RuntimeError", "sherpa-onnx could not load the recogniser"));
    }
    // SAFETY: created above and still live. What is printed is how far it is, for the progress of the job.
    let out = unsafe { listen(&api, recognizer, &audio, &pieces, |end| println!("{end}")) };
    // SAFETY: created above, destroyed once.
    unsafe { (api.destroy)(recognizer) };
    std::fs::write(out_path, Value::Array(out).to_string()).map_err(|e| Fail::new("OSError", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_has_the_c_layout() {
        // c-api.h 2.0.1 on x64, field by field: 8 + 24 + 72 + 48 + 8 + 352 + 16 + 64 + 24 + 16 bytes
        assert_eq!(std::mem::offset_of!(RecognizerCfg, tokens), 8 + 24 + 72);
        assert_eq!(std::mem::offset_of!(RecognizerCfg, lm_model), 104 + 48 + 8 + 352);
        assert_eq!(std::mem::offset_of!(RecognizerCfg, decoding_method), 512 + 16);
        assert_eq!(std::mem::size_of::<RecognizerCfg>(), 528 + 64 + 24 + 16 - 8);
    }

    #[test]
    fn tokens_become_words() {
        let t = |s: &str, at: f32, lp: f32| (s.to_string(), at, lp);
        let w = words(&[t("\u{2581}XIN", 0.0, 0.0), t(" CH", 0.4, -0.1), t("ÀO", 0.5, -1.0)], 2.0);
        assert_eq!(w[0], json!({"start": 2.0, "text": "xin", "p": 1.0}));
        assert_eq!(w[1]["text"], "chào");
        assert!((w[1]["p"].as_f64().unwrap() - (-1.0f64).exp()).abs() < 1e-6, "the least sure token decides");
        assert!(words(&[], 0.0).is_empty());
    }

    /// The lengths of the pieces the false recogniser below was given.
    static GIVEN: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());

    #[test]
    fn a_piece_too_short_for_the_recogniser_is_not_given_to_it() {
        unsafe extern "C" fn accept(_: Handle, _: i32, _: *const f32, n: i32) {
            GIVEN.lock().unwrap().push(n);
        }
        unsafe extern "C" fn create(_: *const RecognizerCfg) -> Handle {
            std::ptr::null()
        }
        unsafe extern "C" fn stream(h: Handle) -> Handle {
            h
        }
        unsafe extern "C" fn end(_: Handle) {}
        unsafe extern "C" fn decode(_: Handle, _: Handle) {}
        unsafe extern "C" fn result(_: Handle) -> *const Heard {
            std::ptr::null()
        }
        unsafe extern "C" fn end_result(_: *const Heard) {}
        let api = Recognizer {
            create,
            destroy: end,
            stream,
            accept,
            decode,
            result,
            destroy_result: end_result,
            destroy_stream: end,
        };
        let ends = std::cell::RefCell::new(Vec::new());
        let pieces = [(0, 16_000), (16_000, 16_800), (16_800, 16_800 + LEAST)];
        // SAFETY: the false recogniser uses no handle.
        let out = unsafe { listen(&api, std::ptr::null(), &[0.0; 20_000], &pieces, |end| ends.borrow_mut().push(end)) };
        assert_eq!(out, [json!([]), json!([]), json!([])], "one list for each piece");
        assert_eq!(*GIVEN.lock().unwrap(), [16_000, LEAST as i32]);
        assert_eq!(*ends.borrow(), [16_000, 16_800 + LEAST]);
    }

    /// The real recogniser with a piece of 0.05 s, through the files the worker writes: `VANG_SHERPA_LIB` and `VANG_ZIPFORMER` name the
    /// wheel's `sherpa_onnx\lib` and the model folder (skipped when unset). Without `LEAST` this process would end here.
    #[test]
    fn a_recording_that_ends_in_a_short_piece_is_heard() {
        let (Some(_), Some(model)) = (std::env::var_os("VANG_SHERPA_LIB"), std::env::var("VANG_ZIPFORMER").ok()) else {
            eprintln!("VANG_SHERPA_LIB or VANG_ZIPFORMER not set: skipped");
            return;
        };
        let dir = std::env::temp_dir().join(format!("vang-hear-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let samples = 16_800;
        let mut header = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({samples},), }}");
        header.push_str(&" ".repeat((64 - (10 + header.len() + 1) % 64) % 64));
        header.push('\n');
        let mut npy = b"\x93NUMPY\x01\x00".to_vec();
        npy.extend((header.len() as u16).to_le_bytes());
        npy.extend(header.as_bytes());
        npy.resize(npy.len() + 4 * samples, 0);
        let path = |name: &str| dir.join(name).into_os_string();
        std::fs::write(path("audio.npy"), npy).unwrap();
        std::fs::write(path("pieces.json"), json!([model, [[0, 16_000], [16_000, samples]]]).to_string()).unwrap();
        let done = run(&["hear".into(), path("audio.npy"), path("words.json"), path("pieces.json")]);
        let words: Value =
            serde_json::from_slice(&std::fs::read(path("words.json")).unwrap_or_default()).unwrap_or_default();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(done.is_ok());
        assert_eq!((words.as_array().map(Vec::len), &words[1]), (Some(2), &json!([])));
    }

    #[test]
    fn pieces_must_lie_inside_the_audio() {
        assert_eq!(parse_spec(r#"["m",[[0,5],[7,10]]]"#, 10).unwrap().1, [(0, 5), (7, 10)]);
        for bad in [r#"["m",[[5,5]]]"#, r#"["m",[[0,11]]]"#, r#"["m",[[-1,3]]]"#, r#"["m"]"#, "x"] {
            assert!(parse_spec(bad, 10).is_err(), "{bad}");
        }
    }
}
