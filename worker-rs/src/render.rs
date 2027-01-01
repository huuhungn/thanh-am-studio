//! `render`: per-clip FFmpeg passes, the concat/mix/normalise pass and the final file, as `render()` in `worker/main.py`.

use crate::error::{Result, WorkerError};
use crate::media::{executable, loudness, probe, run_process, run_watched, wav_frames, written_ms};
use crate::paths::{replace_with_retry, resolve};
use crate::pyfmt::{float_repr, round_half_even, truthy};
use crate::video;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Codec arguments per export format (`EXPORT_CODECS`); the order is the order the format list is reported in.
const EXPORT_CODECS: &[(&str, &[&str])] = &[
    ("wav", &["-c:a", "pcm_s24le"]),
    ("mp3", &["-c:a", "libmp3lame", "-b:a", "192k"]),
    ("m4a", &["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]),
    ("flac", &["-c:a", "flac", "-sample_fmt", "s32"]), // s32 = 24-bit FLAC
    ("opus", &["-c:a", "libopus", "-b:a", "128k"]),
    ("m4b", &["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "ipod"]),
];

/// `number()`: a finite JSON number (not a boolean) inside `[low, high]`.
pub fn number(value: Option<&Value>, name: &str, low: f64, high: f64) -> Result<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite() && low <= *x && *x <= high),
        _ => None,
    }
    .ok_or_else(|| WorkerError::new("INVALID_RECIPE", format!("{name} is outside the supported range.")))
}

const DAY_MS: f64 = 86_400_000.0;

/// What one clip asks for after validation against its source duration (`clip_recipe`).
pub struct ClipRecipe {
    start_ms: f64,
    duration_ms: f64,
    fade_in_ms: f64,
    fade_out_ms: f64,
    gain_db: f64,
    gap_ms: f64,
}

/// Validates a clip's trim, fades, gain and gap against the source length.
pub fn clip_recipe(clip: &Map<String, Value>, source_duration: f64) -> Result<ClipRecipe> {
    let duration = number(Some(&Value::from(source_duration)), "duration", 0.001, DAY_MS)?;
    let start = number(Some(clip.get("trim_start_ms").unwrap_or(&Value::from(0))), "trim_start_ms", 0.0, DAY_MS)?;
    let end = match clip.get("trim_end_ms") {
        None | Some(Value::Null) => duration,
        Some(v) => number(Some(v), "trim_end_ms", 0.0, DAY_MS)?,
    };
    if end > duration + 2.0 || end <= start {
        return Err(WorkerError::new("INVALID_RECIPE", "Trim end must be after start and inside source duration."));
    }
    let length = end.min(duration) - start;
    let get = |key: &str, low: f64, high: f64| number(Some(clip.get(key).unwrap_or(&Value::from(0))), key, low, high);
    Ok(ClipRecipe {
        start_ms: start,
        duration_ms: length,
        fade_in_ms: get("fade_in_ms", 0.0, DAY_MS)?.min(length),
        fade_out_ms: get("fade_out_ms", 0.0, DAY_MS)?.min(length),
        gain_db: get("gain_db", -60.0, 24.0)?,
        gap_ms: get("gap_ms", 0.0, 600_000.0)?,
    })
}

fn ffmpeg_args(ffmpeg: &str, head: &[&str]) -> Vec<String> {
    std::iter::once(ffmpeg).chain(head.iter().copied()).map(str::to_string).collect()
}

fn py_type_error(what: &str) -> WorkerError {
    WorkerError::py("TypeError", what.to_string())
}

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    match obj.get(key) {
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(py_type_error("argument should be a str or an os.PathLike object")),
        None => Err(WorkerError::py("KeyError", format!("'{key}'"))),
    }
}

/// Removes the temp folder when dropped (the `TemporaryDirectory` of the Python worker).
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A value of an FFMETADATA1 file. FFmpeg takes a last backslash, even an escaped one, for a line that goes on: a NUL ends the line first.
fn metadata_value(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().filter(|c| *c != '\0') {
        if "\\=;#\n\r".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    if out.ends_with('\\') {
        out.push('\0');
    }
    out
}

fn sample_ms(samples: i64) -> i64 {
    round_half_even(samples as f64 / 48.0)
}
/// Where each chapter of the payload starts, in ms, and its title.
fn chapter_starts<'a>(payload: &'a Map<String, Value>, starts: &[i64]) -> Result<Vec<(i64, &'a str)>> {
    let invalid = || WorkerError::new("INVALID_RECIPE", "A chapter needs the index of a clip and a title.");
    let list = payload.get("chapters").and_then(Value::as_array).into_iter().flatten();
    list.map(|chapter| {
        let index =
            chapter["index"].as_u64().map(|i| i as usize).filter(|i| *i < starts.len() - 1).ok_or_else(invalid)?;
        Ok((sample_ms(starts[index]), chapter["title"].as_str().ok_or_else(invalid)?))
    })
    .collect()
}

/// The input options of a cover, a JPEG whatever its name says. Nothing it holds can make FFmpeg open another file or a huge picture.
const COVER_INPUT: [&str; 7] = ["-protocol_whitelist", "file", "-max_pixels", "16000000", "-f", "jpeg_pipe", "-i"];

/// The cover of an audiobook, decoded once: a bad one fails before the clips are rendered.
fn cover<'a>(payload: &'a Map<String, Value>, ffmpeg: &str) -> Result<Option<&'a str>> {
    let Some(path) = payload.get("cover_path").filter(|v| !v.is_null()) else { return Ok(None) };
    let invalid = || WorkerError::new("INVALID_COVER", "The cover is not a readable JPEG picture.");
    let path = path.as_str().ok_or_else(invalid)?;
    let mut args = ffmpeg_args(ffmpeg, &["-nostdin", "-hide_banner", "-loglevel", "error", "-xerror"]);
    args.extend(COVER_INPUT.map(String::from));
    args.extend([path, "-frames:v", "1", "-f", "null", "-"].map(String::from));
    run_process(&args).map_err(|_| invalid())?;
    Ok(Some(path))
}

/// The FFMETADATA1 file of an audiobook: its title, its author, and each chapter from its first clip to the next chapter. `starts` holds
/// the first sample of every clip at 48 kHz, then the total length. Players group a book by its album, which is its title.
fn chapter_metadata(payload: &Map<String, Value>, starts: &[i64]) -> Result<String> {
    let chapters = chapter_starts(payload, starts)?;
    let mut out = ";FFMETADATA1\n".to_string();
    let text = |key: &str| payload.get(key).and_then(Value::as_str).map(metadata_value);
    if let Some(title) = text("title") {
        out += &format!("title={title}\n");
        if text("author").or(text("cover_path")).is_some() {
            out += &format!("album={title}\n");
        }
    }
    if let Some(author) = text("author") {
        out += &format!("artist={author}\nalbum_artist={author}\n");
    }
    for (i, (start, title)) in chapters.iter().enumerate() {
        let end = chapters.get(i + 1).map_or(sample_ms(starts[starts.len() - 1]), |next| next.0);
        out += &format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={}\n", metadata_value(title));
    }
    Ok(out)
}

/// Runs a render request and returns `{path, duration_ms, sample_rate, channels}` of the finished file.
pub fn render(payload: &Map<String, Value>, output_dir: &Path, progress: &dyn Fn(f64, &str)) -> Result<Value> {
    let invalid = |msg: &str| WorkerError::new("INVALID_RECIPE", msg);
    let clips = match payload.get("clips") {
        Some(Value::Array(c)) if (1..=10_000).contains(&c.len()) => c,
        _ => return Err(invalid("Select at least one audio take to export.")),
    };
    let fmt = payload.get("format").map_or("wav", |f| f.as_str().unwrap_or(""));
    // An `mp4` is the sound of an `m4a` under a picture. Only this worker makes it, so it is no row of the table both workers share.
    let shape = (fmt == "mp4")
        .then(|| {
            video::shape(payload.get("video").filter(|v| !v.is_null()).map_or("9:16", |v| v.as_str().unwrap_or("")))
        })
        .transpose()?;
    let sound = if shape.is_some() { "m4a" } else { fmt };
    let Some(&(_, codec)) = EXPORT_CODECS.iter().find(|(name, _)| *name == sound) else {
        let names: Vec<&str> = EXPORT_CODECS.iter().map(|(n, _)| *n).collect();
        return Err(invalid(&format!("Supported export formats: {}.", names.join(", "))));
    };
    let ffmpeg = executable("ffmpeg", payload.get("ffmpeg_path").and_then(Value::as_str))?;
    // Subtitle timeline: each clip starts at its at_ms (silence fills the wait), sped up by its rate, and the output runs at least
    // to pad_to_ms; the gaps are not used. The places come from the app's dub plan; this only applies them.
    let timeline = payload.get("timeline") == Some(&Value::Bool(true));
    let book = (fmt == "m4b").then_some(payload);
    if book.is_some() && timeline {
        return Err(invalid("An audiobook cannot follow the subtitle timeline."));
    }
    let book = book.map(|book| cover(book, &ffmpeg).map(|cover| (book, cover))).transpose()?;
    let pad_to = if timeline {
        round_half_even(
            number(Some(payload.get("pad_to_ms").unwrap_or(&Value::from(0))), "pad_to_ms", 0.0, DAY_MS)? * 48.0,
        )
    } else {
        0
    };
    // The source's background (a separate job's stem) under the dub: both start at sample 0 of the same media.
    let background = payload.get("background_path").filter(|v| truthy(v)).and_then(Value::as_str);
    if background.is_some() && !timeline {
        return Err(WorkerError::new("INVALID_BACKGROUND", "A background is mixed only under the subtitle timeline."));
    }
    if let Some(background) = background {
        probe(background, Some(&ffmpeg))?; // a missing stem fails before the clips are rendered
    }
    let normalize = payload.get("normalize").is_some_and(truthy);
    let encoder = shape.map(|shape| video::encoder(&ffmpeg, shape)).transpose()?;
    let film = shape.zip(encoder).map(|(shape, encoder)| (shape, encoder, payload));
    std::fs::create_dir_all(output_dir).map_err(|e| WorkerError::py("OSError", e))?;
    let id = uuid::Uuid::new_v4();
    let final_path = output_dir.join(format!("{id}.{fmt}"));
    let partial = output_dir.join(format!("{id}.partial.{fmt}"));
    let outcome = render_into(
        clips,
        &ffmpeg,
        output_dir,
        &final_path,
        &partial,
        (timeline, pad_to, background, normalize, codec, book, film),
        progress,
    );
    let _ = std::fs::remove_file(&partial);
    outcome
}

/// The payload of an audiobook render (`m4b`), which carries its title, author and chapters, with its cover; None for the other formats.
type Book<'a> = Option<(&'a Map<String, Value>, Option<&'a str>)>;
/// The shape and the encoder of a video render (`mp4`) with its payload; None for the other formats.
type Film<'a> = Option<(&'static video::Shape, &'static [&'static str], &'a Map<String, Value>)>;
/// How far a video is when its clips are cut, and when its sound is one file; drawing the picture takes the rest.
const CLIPS_DONE: f64 = 0.1;
const SOUND_DONE: f64 = 0.4;

fn render_into(
    clips: &[Value],
    ffmpeg: &str,
    output_dir: &Path,
    final_path: &Path,
    partial: &Path,
    (timeline, pad_to, background, normalize, codec, book, film): (bool, i64, Option<&str>, bool, &[&str], Book, Film),
    progress: &dyn Fn(f64, &str),
) -> Result<Value> {
    let share = if film.is_some() { CLIPS_DONE } else { 1.0 };
    let temp = TempDir(output_dir.join(format!("render-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])));
    std::fs::create_dir_all(&temp.0).map_err(|e| WorkerError::py("OSError", e))?;
    let mut written: i64 = 0; // samples of the clips rendered so far, at 48 kHz
    let mut starts = vec![0]; // of an audiobook or a video: `written` before each clip, then in all
    let mut words = Vec::new(); // of a video
    for (i, clip) in clips.iter().enumerate() {
        let clip =
            clip.as_object().ok_or_else(|| WorkerError::py("AttributeError", "'str' object has no attribute 'get'"))?;
        let clip_path = str_field(clip, "path")?;
        let info = probe(clip_path, Some(ffmpeg))?;
        let recipe = clip_recipe(clip, info["duration_ms"].as_f64().unwrap_or(0.0))?;
        let rate =
            if timeline { number(Some(clip.get("rate").unwrap_or(&Value::from(1))), "rate", 1.0, 2.0)? } else { 1.0 };
        // A take read at another speed fits its cue from its reading before the speed change: one stretch, not two.
        let (source, scale) = match clip.get("raw_path").filter(|v| truthy(v)) {
            Some(raw) if rate != 1.0 => {
                let speed = number(clip.get("speed"), "speed", 0.5, 2.0)?;
                (raw.as_str().ok_or_else(|| py_type_error("argument should be a str or an os.PathLike object"))?, speed)
            }
            _ => (clip_path, 1.0),
        };
        let length = recipe.duration_ms / 1000.0 * scale;
        let mut filters = vec![
            format!("atrim=start={}:duration={}", float_repr(recipe.start_ms / 1000.0 * scale), float_repr(length)),
            "asetpts=PTS-STARTPTS".to_string(),
            "aresample=48000".to_string(),
            "aformat=sample_fmts=flt:channel_layouts=mono".to_string(),
            format!("volume={}dB", float_repr(recipe.gain_db)),
        ];
        if recipe.fade_in_ms != 0.0 {
            filters.push(format!("afade=t=in:st=0:d={}", float_repr(recipe.fade_in_ms / 1000.0 * scale)));
        }
        if recipe.fade_out_ms != 0.0 {
            let fade = recipe.fade_out_ms / 1000.0 * scale;
            filters.push(format!("afade=t=out:st={}:d={}", float_repr((length - fade).max(0.0)), float_repr(fade)));
        }
        let mut wait = 0;
        if timeline {
            let at = number(clip.get("at_ms"), "at_ms", 0.0, DAY_MS)?;
            wait = (round_half_even(at * 48.0) - written).max(0);
            if rate * scale != 1.0 {
                filters.push(format!("atempo={}", float_repr(rate * scale)));
            }
            if wait > 0 {
                filters.push(format!("adelay=delays={wait}S:all=1"));
            }
            if i == clips.len() - 1 && pad_to > written {
                filters.push(format!("apad=whole_len={}", pad_to - written));
            }
        } else if recipe.gap_ms != 0.0 {
            filters.push(format!("apad=pad_dur={}", float_repr(recipe.gap_ms / 1000.0)));
        }
        let clip_wav = temp.0.join(format!("{i:06}.wav"));
        let mut args =
            ffmpeg_args(ffmpeg, &["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i", source, "-vn", "-af"]);
        args.extend([filters.join(","), "-c:a".into(), "pcm_f32le".into(), clip_wav.to_string_lossy().into_owned()]);
        run_process(&args)?;
        if film.is_some() {
            words.push(video::Clip {
                parts: clip.get("words").and_then(Value::as_array).map_or(&[], Vec::as_slice),
                speech_end: clip.get("speech_end_ms").and_then(Value::as_f64).unwrap_or(f64::MAX),
                at: (written + wait) as f64 / 48.0,
                trim: recipe.start_ms,
                length: recipe.duration_ms,
                rate,
            });
        }
        if timeline || book.is_some() || film.is_some() {
            written += wav_frames(&clip_wav)?;
            starts.push(written);
        }
        progress(
            share * (i + 1) as f64 / (clips.len() + 1) as f64,
            &format!("Rendered {}/{} segments", i + 1, clips.len()),
        );
    }
    let listing = temp.0.join("concat.txt");
    let list: String = (0..clips.len()).map(|i| format!("file '{i:06}.wav'\n")).collect();
    std::fs::write(&listing, list).map_err(|e| WorkerError::py("OSError", e))?;
    let mut inputs: Vec<String> = ["-f", "concat", "-safe", "1", "-i"].iter().map(|s| s.to_string()).collect();
    inputs.push(listing.to_string_lossy().into_owned());
    if let Some(background) = background {
        inputs.extend(["-i".into(), background.into()]);
    }
    if let Some((book, cover)) = book {
        let metadata = temp.0.join("chapters.txt");
        std::fs::write(&metadata, chapter_metadata(book, &starts)?).map_err(|e| WorkerError::py("OSError", e))?;
        inputs.extend(["-f", "ffmetadata", "-i"].map(String::from));
        inputs.push(metadata.to_string_lossy().into_owned());
        if let Some(cover) = cover {
            inputs.extend(COVER_INPUT.map(String::from));
            inputs.push(cover.into());
            inputs.extend(
                ["-map", "0:a", "-map", "2:v", "-c:v", "copy", "-disposition:v:0", "attached_pic"].map(String::from),
            );
        }
        inputs.extend(["-map_metadata", "1", "-map_chapters", "1"].map(String::from));
    }
    let mut args = ffmpeg_args(ffmpeg, &["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
    args.extend(inputs.iter().cloned());
    if background.is_some() {
        // pan, not aformat: aformat's stereo upmix lowers each channel by 3 dB. amix at 0 dB each (normalize=0), as long as
        // the longer input; no loop, stretch or fade.
        let mix = "[0:a]pan=stereo|c0=c0|c1=c0[v];[1:a]aresample=48000,aformat=sample_fmts=flt:channel_layouts=stereo[b];[v][b]amix=inputs=2:duration=longest:normalize=0";
        // Normalising applies one gain to -16 LUFS measured over the whole mix: loudnorm's single pass is dynamic and would
        // swell the bed between lines (its linear mode turns dynamic when the true-peak target cannot be met).
        let lufs = if normalize { loudness(ffmpeg, &inputs, mix)? } else { -16.0 };
        let gain = if lufs.is_finite() { -16.0 - lufs } else { 0.0 };
        // A latency-compensated limiter keeps the sum below full scale without moving the takes.
        args.extend([
            "-filter_complex".into(),
            format!("{mix},volume={gain:.3}dB,alimiter=limit=0.98:level=0:latency=1"),
            "-ar".into(),
            "48000".into(),
            "-ac".into(),
            "2".into(),
        ]);
    } else {
        if normalize {
            // asetpts: loudnorm emits 100 ms frames, so M4A and Opus would report a length rounded up to them
            args.extend(["-af".into(), "loudnorm=I=-16:TP=-1.5:LRA=11,asetpts=N/SR/TB".into()]);
        }
        args.extend(["-ar".into(), "48000".into(), "-ac".into(), "1".into()]);
    }
    args.extend(codec.iter().map(|s| s.to_string()));
    let voice = temp.0.join("voice.m4a");
    if film.is_none() {
        args.push(partial.to_string_lossy().into_owned());
        run_process(&args)?;
    }
    if let Some((shape, encoder, payload)) = film {
        args.extend(["-nostats", "-progress", "pipe:1"].map(String::from));
        args.push(voice.to_string_lossy().into_owned());
        let length = written as f64 / 48.0;
        run_watched(&args, Path::new("."), &mut |line| {
            if let Some(ms) = written_ms(line) {
                let done = (ms / length).clamp(0.0, 1.0);
                progress(CLIPS_DONE + (SOUND_DONE - CLIPS_DONE) * done, "Joining the sound");
            }
        })?;
        for i in 0..clips.len() {
            let _ = std::fs::remove_file(temp.0.join(format!("{i:06}.wav"))); // a book's clips are gigabytes
        }
        let duration = probe(&voice.to_string_lossy(), Some(ffmpeg))?["duration_ms"].as_f64().unwrap_or(0.0);
        let title = payload.get("title").and_then(Value::as_str);
        let mut titles: Vec<(i64, &str)> = title.map(|t| (0, t)).into_iter().collect();
        for (start, title) in chapter_starts(payload, &starts)? {
            titles.push((start, title));
        }
        let script = video::script(shape, &titles, &words, duration as i64)?;
        std::fs::write(temp.0.join("words.ass"), script).map_err(|e| WorkerError::py("OSError", e))?;
        video::encode((ffmpeg, encoder), &temp.0, shape, (title, duration), partial, &|done| {
            progress(SOUND_DONE + (1.0 - SOUND_DONE) * done, "Drawing the video")
        })?;
    }
    let mut info = probe(&partial.to_string_lossy(), Some(ffmpeg))?;
    replace_with_retry(partial, final_path).map_err(|e| WorkerError::py("OSError", e))?;
    info["path"] = Value::from(resolve(final_path).to_string_lossy().into_owned());
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn clip(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn number_takes_finite_non_boolean_values_inside_the_range() {
        let ok = |v: Value| number(Some(&v), "x", 0.0, 10.0);
        assert_eq!(ok(json!(10)).unwrap(), 10.0);
        assert_eq!(ok(json!(0.0)).unwrap(), 0.0);
        for bad in [json!(10.5), json!(-0.1), json!(true), json!("5"), Value::Null] {
            assert_eq!(ok(bad).unwrap_err().code, "INVALID_RECIPE");
        }
        assert_eq!(number(None, "x", 0.0, 1.0).unwrap_err().message, "x is outside the supported range.");
    }

    #[test]
    fn a_clip_defaults_to_the_whole_source_and_clamps_fades_to_its_length() {
        let r = clip_recipe(&clip(json!({"fade_in_ms": 5000, "fade_out_ms": 10, "gain_db": -3})), 1000.0).unwrap();
        assert_eq!(
            (r.start_ms, r.duration_ms, r.fade_in_ms, r.fade_out_ms, r.gain_db, r.gap_ms),
            (0.0, 1000.0, 1000.0, 10.0, -3.0, 0.0)
        );
        let r = clip_recipe(&clip(json!({"trim_start_ms": 200, "trim_end_ms": 1001.5})), 1000.0).unwrap();
        assert_eq!((r.start_ms, r.duration_ms), (200.0, 800.0), "an end up to 2 ms past the source is clamped");
    }

    #[test]
    fn chapter_metadata_escapes_titles_and_starts_each_chapter_at_its_first_sample() {
        let book = |v: Value| chapter_metadata(&clip(v), &[0, 60_000, 112_800, 172_823]);
        assert_eq!(
            book(json!({"title": "a\\b=c;d#e\nf\rg", "chapters": [{"index": 0, "title": "Mở đầu"}, {"index": 2, "title": "C:\\"}]}))
                .unwrap(),
            ";FFMETADATA1\ntitle=a\\\\b\\=c\\;d\\#e\\\nf\\\rg\n\
             [CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2350\ntitle=Mở đầu\n\
             [CHAPTER]\nTIMEBASE=1/1000\nSTART=2350\nEND=3600\ntitle=C:\\\\\0\n"
        );
        // the lead-in before a late first chapter gets no chapter of its own; no chapters: only the title
        assert_eq!(
            book(json!({"chapters": [{"index": 1, "title": "Hai"}]})).unwrap(),
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1250\nEND=3600\ntitle=Hai\n"
        );
        assert_eq!(book(json!({"title": "Sách", "chapters": []})).unwrap(), ";FFMETADATA1\ntitle=Sách\n");
        // an author or a cover makes the title the album too
        assert_eq!(
            book(json!({"title": "Sách", "author": "Tô Hoài = #1;\\", "chapters": []})).unwrap(),
            ";FFMETADATA1\ntitle=Sách\nalbum=Sách\nartist=Tô Hoài \\= \\#1\\;\\\\\0\nalbum_artist=Tô Hoài \\= \\#1\\;\\\\\0\n"
        );
        assert_eq!(
            book(json!({"title": "Sách", "cover_path": "a.jpg"})).unwrap(),
            ";FFMETADATA1\ntitle=Sách\nalbum=Sách\n"
        );
        for bad in [json!([{"index": 3, "title": "x"}]), json!([{"index": -1, "title": "x"}]), json!([{"index": 0}])] {
            assert_eq!(book(json!({"chapters": bad})).unwrap_err().code, "INVALID_RECIPE");
        }
    }

    /// Runs when FFmpeg is found (`VANG_FFMPEG`, or on PATH) with ffprobe beside it.
    #[test]
    fn an_audiobook_carries_its_title_and_chapters_at_the_rendered_places() {
        let Some(ffmpeg) = executable("ffmpeg", None)
            .ok()
            .filter(|f| Path::new(f).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }).is_file())
        else {
            eprintln!("skipped: no FFmpeg");
            return;
        };
        let dir = TempDir(std::env::temp_dir().join(format!("m4b-{}", uuid::Uuid::new_v4())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let clips: Vec<Value> = [("1", 220, 250), ("0.7", 330, 400), ("1.3", 440, 250)]
            .iter()
            .map(|(seconds, hz, gap)| {
                let path = dir.0.join(format!("câu {hz}.wav")).to_string_lossy().into_owned();
                let tone = format!("sine=frequency={hz}:duration={seconds}:sample_rate=48000");
                run_process(&ffmpeg_args(&ffmpeg, &["-v", "error", "-f", "lavfi", "-i", &tone, &path])).unwrap();
                json!({"path": path, "gap_ms": gap})
            })
            .collect();
        let titles = ["Chương 1: Mở đầu; #1 = \\", "Ngày xưa\nở làng nọ", "Kết"];
        let chapters: Vec<Value> = titles.iter().enumerate().map(|(i, t)| json!({"index": i, "title": t})).collect();
        let payload = json!({"clips": clips, "normalize": true, "format": "m4b", "ffmpeg_path": ffmpeg, "title": "Truyện cổ tích \\", "chapters": chapters});
        let result = render(&clip(payload.clone()), &dir.0, &|_, _| {}).unwrap();
        let path = result["path"].as_str().unwrap();
        assert!(path.ends_with(".m4b") && (result["duration_ms"].as_i64().unwrap() - 3900).abs() <= 30, "{result}");
        let ffprobe = Path::new(&ffmpeg).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
        let probed = run_process(&ffmpeg_args(
            &ffprobe.to_string_lossy(),
            &["-v", "error", "-show_chapters", "-show_entries", "format_tags:stream=codec_name", "-of", "json", path],
        ))
        .unwrap();
        let probed: Value = serde_json::from_str(&probed).unwrap();
        assert_eq!(probed["format"]["tags"]["title"], "Truyện cổ tích \\");
        assert_eq!(probed["streams"][0]["codec_name"], "aac");
        let found = probed["chapters"].as_array().unwrap();
        let ms = |v: &Value| v.as_str().unwrap().parse::<f64>().unwrap() * 1000.0;
        assert_eq!(found.iter().map(|c| c["tags"]["title"].as_str().unwrap()).collect::<Vec<_>>(), titles);
        for (chapter, (start, end)) in found.iter().zip([(0.0, 1250.0), (1250.0, 2350.0), (2350.0, 3900.0)]) {
            assert!((ms(&chapter["start_time"]) - start).abs() <= 30.0, "{chapter}");
            assert!((ms(&chapter["end_time"]) - end).abs() <= 30.0, "{chapter}");
        }
        let mut dub = clip(payload.clone());
        dub.insert("timeline".into(), json!(true));
        assert_eq!(render(&dub, &dir.0, &|_, _| {}).unwrap_err().code, "INVALID_RECIPE");

        // With an author and a cover: the same sound and chapters, the tags, and the picture as it was.
        let run = |args: &[&str]| run_process(&ffmpeg_args(&ffmpeg, args)).unwrap();
        let file = |name: &str| dir.0.join(name).to_string_lossy().into_owned();
        let (cover, author) = (file("bìa.jpg"), "Tô Hoài = #1; \\ \"x\"\ntitle=Khác");
        run(&["-v", "error", "-f", "lavfi", "-i", "testsrc=size=300x400", "-frames:v", "1", "-f", "mjpeg", &cover]);
        let look = |path: &str| -> Value {
            let entries = "format_tags:format=duration:stream=codec_name,width,height:stream_disposition=attached_pic";
            let args = ["-v", "error", "-show_chapters", "-show_entries", entries, "-of", "json", path];
            serde_json::from_str(&run_process(&ffmpeg_args(&ffprobe.to_string_lossy(), &args)).unwrap()).unwrap()
        };
        let sound = |path: &str| run(&["-v", "error", "-i", path, "-map", "0:a", "-f", "md5", "-"]);
        let with = |more: Value| {
            let mut book = clip(payload.clone());
            book.extend(clip(more));
            render(&book, &dir.0, &|_, _| {})
        };
        let (plain, plain_sound) = (look(path), sound(path));
        let pictures = |seen: &Value| -> Vec<Value> {
            seen["streams"].as_array().unwrap().iter().filter(|s| s["codec_name"] == "mjpeg").cloned().collect()
        };
        assert!(pictures(&plain).is_empty());
        assert!(plain["format"]["tags"].get("album").or(plain["format"]["tags"].get("artist")).is_none(), "{plain}");
        for (more, by, covers) in [
            (json!({"author": author, "cover_path": cover}), Some(author), 1),
            (json!({"cover_path": cover}), None, 1),
            (json!({"author": author, "cover_path": null}), Some(author), 0),
        ] {
            let result = with(more).unwrap();
            let path = result["path"].as_str().unwrap();
            let seen = look(path);
            let tags = &seen["format"]["tags"];
            assert_eq!((&tags["title"], &tags["album"]), (&json!("Truyện cổ tích \\"), &json!("Truyện cổ tích \\")));
            assert_eq!((tags["artist"].as_str(), tags["album_artist"].as_str()), (by, by));
            assert_eq!(seen["chapters"], plain["chapters"]);
            assert_eq!(seen["format"]["duration"], plain["format"]["duration"]);
            assert_eq!(sound(path), plain_sound);
            assert_eq!((pictures(&seen).len(), &seen["streams"][0]["codec_name"]), (covers, &json!("aac")));
            for picture in pictures(&seen) {
                assert_eq!((&picture["width"], &picture["disposition"]["attached_pic"]), (&json!(300), &json!(1)));
                run(&["-v", "error", "-y", "-i", path, "-map", "0:v", "-c", "copy", "-f", "mjpeg", &file("out.jpg")]);
                assert!(std::fs::read(file("out.jpg")).unwrap() == std::fs::read(&cover).unwrap());
            }
        }
        // A cover that cannot be read, or is no JPEG whatever its name, ends the work before the first clip.
        std::fs::write(file("chữ.jpg"), "#EXTM3U\nfile:C:/secret").unwrap();
        run(&["-v", "error", "-f", "lavfi", "-i", "testsrc", "-frames:v", "1", "-f", "image2", &file("bìa.png")]);
        std::fs::copy(file("bìa.png"), file("png.jpg")).unwrap();
        for bad in [json!(file("chữ.jpg")), json!(file("png.jpg")), json!(file("không có.jpg")), json!(5)] {
            let mut book = clip(payload.clone());
            book.insert("cover_path".into(), bad.clone());
            let clips = std::cell::Cell::new(0);
            let failed = render(&book, &dir.0, &|_, _| clips.set(clips.get() + 1)).unwrap_err();
            assert_eq!((&*failed.code, clips.get()), ("INVALID_COVER", 0), "{bad}");
        }
    }

    /// Runs as the audiobook test does. Two clips with a pause between them: the word that is lit in the picture is the one that sounds.
    #[test]
    fn a_video_lights_each_word_where_it_sounds() {
        let Some(ffmpeg) = executable("ffmpeg", None)
            .ok()
            .filter(|f| Path::new(f).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }).is_file())
        else {
            eprintln!("skipped: no FFmpeg");
            return;
        };
        let run = |args: &[&str]| run_process(&ffmpeg_args(&ffmpeg, args)).unwrap();
        let dir = TempDir(std::env::temp_dir().join(format!("mp4 'thử', {}", uuid::Uuid::new_v4())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let file = |name: &str| dir.0.join(name).to_string_lossy().into_owned();
        // each take is 200 ms of silence, then a tone; the trim cuts the silence of the second one
        for (name, hz) in [("một.wav", 300), ("hai.wav", 500)] {
            let tone = format!("sine=frequency={hz}:duration=1:sample_rate=48000,adelay=200");
            run(&["-v", "error", "-f", "lavfi", "-i", &tone, &file(name)]);
        }
        let words = |a: &str, b: &str| json!([{"text": a, "start_ms": 200}, {"text": " "}, {"text": b, "start_ms": 700}, {"text": "."}]);
        let payload = json!({"format": "mp4", "video": "1:1", "normalize": true, "ffmpeg_path": ffmpeg, "title": "Truyện = \"ngắn\"", "clips": [
            {"path": file("một.wav"), "gap_ms": 600, "words": words("Một", "hai"), "speech_end_ms": 1200},
            {"path": file("hai.wav"), "trim_start_ms": 200, "words": words("ba", "bốn"), "speech_end_ms": 1200}]});
        let seen = std::cell::RefCell::new(Vec::new());
        let result = render(&clip(payload.clone()), &dir.0, &|p, _| seen.borrow_mut().push(p)).unwrap();
        let path = result["path"].as_str().unwrap();
        assert!(path.ends_with(".mp4") && (result["duration_ms"].as_i64().unwrap() - 2800).abs() <= 50, "{result}");
        let seen = seen.into_inner();
        assert!(
            seen.is_sorted()
                && seen.iter().any(|p| *p > CLIPS_DONE && *p <= SOUND_DONE)
                && seen.iter().any(|p| *p > SOUND_DONE)
                && seen.iter().all(|p| *p <= 1.0),
            "{seen:?}"
        );
        let left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 3, "the takes and the video, nothing else: {left:?}");

        let ffprobe = Path::new(&ffmpeg).with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
        let entries = "stream=codec_name,width,height,pix_fmt,r_frame_rate,color_space,color_range:format_tags=title:format=duration";
        let probed = run_process(&ffmpeg_args(
            &ffprobe.to_string_lossy(),
            &["-v", "error", "-show_entries", entries, "-of", "json", path],
        ));
        let probed: Value = serde_json::from_str(&probed.unwrap()).unwrap();
        let picture = &probed["streams"][0];
        for (key, value) in [
            ("codec_name", json!("h264")),
            ("width", json!(1080)),
            ("height", json!(1080)),
            ("pix_fmt", json!("yuv420p")),
            ("r_frame_rate", json!("30/1")),
            ("color_space", json!("bt709")),
            ("color_range", json!("tv")),
        ] {
            assert_eq!(picture[key], value, "{key}");
        }
        assert_eq!(
            (&probed["streams"][1]["codec_name"], &probed["format"]["tags"]["title"]),
            (&json!("aac"), &json!("Truyện = \"ngắn\""))
        );
        let head = std::fs::read(path).unwrap();
        let place = |tag: &[u8]| head.windows(4).position(|w| w == tag).unwrap();
        assert!(place(b"moov") < place(b"mdat"), "the index comes first");

        // The side of the picture the yellow word is on, every 1/30 s: the first word of a clip is left of the second.
        const SIDE: usize = 270;
        let turns = |path: &str, to: bool| -> Vec<usize> {
            let small = ["-vf", "scale=270:270", "-pix_fmt", "rgb24", "-f", "rawvideo"];
            run(&[&["-v", "error", "-y", "-i", path][..], &small, &[&file("frames")]].concat());
            let frames = std::fs::read(file("frames")).unwrap();
            let side = |frame: &[u8]| {
                let yellow = frame
                    .chunks(3)
                    .enumerate()
                    .filter(|(_, p)| p[0] > 180 && p[1] > 130 && p[2] < 90)
                    .map(|(i, _)| i % SIDE);
                let (n, sum) = yellow.fold((0, 0), |(n, sum), x| (n + 1, sum + x));
                (n > 0).then(|| sum / n > SIDE / 2)
            };
            let sides: Vec<Option<bool>> = frames.chunks(SIDE * SIDE * 3).map(side).collect();
            (0..sides.len())
                .filter(|&i| sides[i] == Some(to) && (i == 0 || sides[i - 1] != Some(to)))
                .map(|i| i * 1000 / 30)
                .collect()
        };
        // ... and where the tones start in its sound
        run(&["-v", "error", "-i", path, "-ac", "1", "-ar", "48000", "-f", "f32le", &file("sound")]);
        let sound = std::fs::read(file("sound")).unwrap();
        let loud: Vec<bool> = sound
            .chunks(4 * 480)
            .map(|c| c.chunks_exact(4).any(|b| f32::from_le_bytes(b.try_into().unwrap()).abs() > 0.02))
            .collect();
        let onsets: Vec<usize> = (0..loud.len())
            .filter(|&i| loud[i] && !loud[i.saturating_sub(5)..i].contains(&true))
            .map(|i| i * 10)
            .collect();
        let near = |a: &[usize], b: &[usize]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 80);
        assert!(near(&onsets, &[200, 1800]), "{onsets:?}");
        let (first, second) = (turns(path, false), turns(path, true));
        assert!(near(&first, &onsets), "first words {first:?}, sound {onsets:?}");
        assert!(near(&second, &[700, 2300]), "second words {second:?}");

        // under the subtitle timeline a word follows the wait and the faster reading of its clip
        let mut dub = clip(payload.clone());
        dub.extend(clip(json!({"timeline": true, "pad_to_ms": 4000})));
        for (c, (at, rate)) in dub["clips"].as_array_mut().unwrap().iter_mut().zip([(500, 1.0), (2500, 2.0)]) {
            c["at_ms"] = json!(at);
            c["rate"] = json!(rate);
        }
        let result = render(&dub, &dir.0, &|_, _| {}).unwrap();
        assert!((result["duration_ms"].as_i64().unwrap() - 4000).abs() <= 50, "{result}");
        let path = result["path"].as_str().unwrap();
        let (first, second) = (turns(path, false), turns(path, true));
        assert!(near(&first, &[700, 2500]) && near(&second, &[1200, 2750]), "{first:?} {second:?}");

        for (key, value, code) in
            [("video", json!("4:3"), "INVALID_RECIPE"), ("clips", json!([{"path": file("một.wav")}]), "NO_WORDS")]
        {
            let mut bad = clip(payload.clone());
            bad.insert(key.into(), value);
            assert_eq!(render(&bad, &dir.0, &|_, _| {}).unwrap_err().code, code);
        }
        assert!(!std::fs::read_dir(&dir.0).unwrap().any(|e| e.unwrap().path().is_dir()), "an error leaves no folder");
    }

    #[test]
    fn a_bad_trim_or_range_is_an_invalid_recipe() {
        for bad in [
            json!({"trim_end_ms": 1002.5}),
            json!({"trim_start_ms": 500, "trim_end_ms": 500}),
            json!({"gain_db": 25}),
            json!({"gap_ms": 600001}),
            json!({"trim_start_ms": -1}),
        ] {
            assert_eq!(clip_recipe(&clip(bad.clone()), 1000.0).err().unwrap().code, "INVALID_RECIPE", "{bad}");
        }
    }
}
