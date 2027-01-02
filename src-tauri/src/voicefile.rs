//! One of the user's own voices as a file (`.vangvoice`), to take it to another computer; docs/CONTRACT.md has the format.
//! Such a file can come from anywhere: nothing in it is trusted, no name in it is used as a path, and it never brings a consent along.
use crate::store::{kept_samples, recordings, Result, Store, MAX_RECORDINGS, MEDIA};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::{self, BufReader, Read, Write}, path::{Path, PathBuf}};
use zip::{read::read_zipfile_from_stream, write::SimpleFileOptions, CompressionMethod, ZipWriter};

const MANIFEST: &str = "voice.json";
const MAX_MANIFEST: u64 = 64 * 1024;
/// The recordings of one voice together. A file picked by hand has no limit, but this one is checked before the user sees what is in it.
pub const MAX_BYTES: u64 = 500_000_000;
const INVALID: &str = "INVALID_VOICE_FILE";
const NEWER: &str = "VOICE_FILE_NEWER";
const TOO_LARGE: &str = "VOICE_FILE_TOO_LARGE";
const GONE: &str = "ASSET_NOT_FOUND";

/// Writes the voice `id` with its recordings, as they were added, to `to`.
pub fn export(store: &Store, id: &str, to: &Path) -> Result<()> {
    if !to.is_absolute() || !to.extension().is_some_and(|e| e.eq_ignore_ascii_case("vangvoice")) {
        return Err("VOICE_FILE_NAME".into());
    }
    let voice = store.list_voices()?.into_iter().find(|v| v["id"] == id && v["kind"] == "reference").ok_or("VOICE_NOT_FOUND")?;
    let (mut from, mut listed, mut total) = (Vec::new(), Vec::new(), 0);
    for (i, id) in recordings(&voice).iter().enumerate() {
        let a = store.asset(id)?;
        let path = PathBuf::from(a["path"].as_str().unwrap_or(""));
        total += fs::metadata(&path).map_err(|_| GONE)?.len();
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        listed.push(json!({"file": format!("{}.{ext}", i + 1), "name": a["name"], "sha256": id}));
        from.push(path);
    }
    if total > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    // Vang 2.7.0 takes five and says that a file of a higher version needs a newer Vang.
    let version = if listed.len() > 5 { 2 } else { 1 };
    let manifest = json!({"format": "vang-voice", "version": version, "name": voice["name"], "app": env!("CARGO_PKG_VERSION"), "recordings": listed});
    crate::save_over(to, |f| {
        let mut zip = ZipWriter::new(fs::File::create(f)?);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(MANIFEST, stored)?;
        zip.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
        let mut left = MAX_BYTES;
        for (path, r) in from.iter().zip(&listed) {
            zip.start_file(r["file"].as_str().unwrap_or(""), stored)?;
            // A recording that is no longer what was added would only be refused on the other computer.
            pour(&mut fs::File::open(path).map_err(|_| io::Error::other(GONE))?, &mut zip, &mut left, r["sha256"].as_str().unwrap_or(""), GONE)?;
        }
        zip.finish()?;
        Ok(())
    })
    .map_err(|e| e.to_string())
}

/// Puts the recordings of the voice file `path` into the library and answers with them and the voice's name, for the form of a new voice:
/// `{name, recordings: Asset[]}`. No voice is saved. `{voice, restored}` when a saved voice has the same recordings: those of them that were
/// lost or damaged are put back, which `restored` tells, and nothing else is taken in.
pub fn import(store: &Store, path: &Path) -> Result<Value> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES + (1 << 20) {
        return Err(TOO_LARGE.into());
    }
    let mut zip = BufReader::new(file);
    let (name, listed) = manifest(&mut zip)?;
    let same = |v: &Value| {
        let has = recordings(v);
        v["kind"] == "reference" && has.len() == listed.len() && listed.iter().all(|r| has.contains(&r.sha))
    };
    let voice = store.list_voices()?.into_iter().find(same);
    if voice.is_some() && listed.iter().all(|r| whole(store, &r.sha)) {
        return Ok(json!({"voice": voice, "restored": false}));
    }
    let (mut parts, mut left) = (Parts(Vec::new()), MAX_BYTES);
    for r in &listed {
        let mut entry = loop {
            let e = read_zipfile_from_stream(&mut zip).map_err(|_| INVALID)?.ok_or(INVALID)?;
            if e.name().is_ok_and(|n| n == r.file) {
                break e;
            }
        };
        let part = store.root.join("assets").join(format!("{}.part", uuid::Uuid::new_v4()));
        let mut out = fs::File::create(&part).map_err(|e| e.to_string())?;
        parts.0.push(part);
        pour(&mut entry, &mut out, &mut left, &r.sha, INVALID).and_then(|()| out.sync_all()).map_err(|e| e.to_string())?;
    }
    let broken: Vec<String> = listed.iter().filter(|r| !whole(store, &r.sha)).map(|r| r.sha.clone()).collect();
    let kept = store.keep_parts(&parts.0.iter().zip(listed).map(|(p, r)| (p.clone(), r.sha, r.ext, r.name)).collect::<Vec<_>>());
    // What was worked out from a damaged recording would go on being read from. One may be put right although another could not be.
    for sha in broken.iter().filter(|sha| whole(store, sha)) {
        kept_samples(sha).iter().for_each(|n| drop(fs::remove_file(store.root.join("samples").join(n))));
    }
    let kept = kept?;
    Ok(if voice.is_some() { json!({"voice": voice, "restored": true}) } else { json!({"name": name, "recordings": kept}) })
}

/// Whether the recording is in the library as it was added.
fn whole(store: &Store, sha: &str) -> bool {
    store.asset(sha).is_ok_and(|a| intact(Path::new(a["path"].as_str().unwrap_or("")), sha))
}

/// Whether the file can be read and holds the bytes with this SHA-256.
pub(crate) fn intact(path: &Path, sha: &str) -> bool {
    fs::File::open(path).is_ok_and(|mut f| pour(&mut f, &mut io::sink(), &mut { u64::MAX }, sha, GONE).is_ok())
}

/// What was unpacked and not taken in goes, whatever ended the import.
struct Parts(Vec<PathBuf>);
impl Drop for Parts {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

struct Recording { file: String, ext: String, name: String, sha: String }

/// The name of the voice and its recordings, the leading one first, from the first entry of the ZIP.
fn manifest(zip: &mut impl Read) -> Result<(String, Vec<Recording>)> {
    let mut text = Vec::new();
    {
        let entry = read_zipfile_from_stream(zip).map_err(|_| INVALID)?.ok_or(INVALID)?;
        if !entry.name().is_ok_and(|n| n == MANIFEST) {
            return Err(INVALID.into());
        }
        entry.take(MAX_MANIFEST + 1).read_to_end(&mut text).map_err(|_| INVALID)?;
    }
    let v: Value = if text.len() as u64 > MAX_MANIFEST { Value::Null } else { serde_json::from_slice(&text).map_err(|_| INVALID)? };
    match (v["format"] == "vang-voice", v["version"].as_u64()) {
        (true, Some(1 | 2)) => {}
        (true, Some(3..)) => return Err(NEWER.into()),
        _ => return Err(INVALID.into()),
    }
    let name = label(v["name"].as_str(), 170).ok_or(INVALID)?;
    let mut listed: Vec<Recording> = Vec::new();
    for r in v["recordings"].as_array().ok_or(INVALID)? {
        let (file, sha) = (r["file"].as_str().ok_or(INVALID)?, r["sha256"].as_str().ok_or(INVALID)?);
        let ext = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let plain = file.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) && MEDIA.contains(&ext.as_str());
        let hash = sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !plain || !hash || listed.len() == MAX_RECORDINGS || listed.iter().any(|l| l.sha == sha || l.file == file) {
            return Err(INVALID.into());
        }
        let known = r["name"].as_str().and_then(|n| n.rsplit(['/', '\\']).next());
        listed.push(Recording { file: file.into(), ext, name: label(known, 255).unwrap_or_else(|| file.into()), sha: sha.into() });
    }
    if listed.is_empty() { Err(INVALID.into()) } else { Ok((name, listed)) }
}

/// A text from the file that is only ever shown: one line that reads in the order it is written, at most `max` characters; None when nothing is left.
fn label(text: Option<&str>, max: usize) -> Option<String> {
    let bidi = |c| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let s: String = text?.replace(bidi, "").replace(char::is_control, " ").trim().chars().take(max).collect();
    (!s.is_empty()).then_some(s)
}

/// Copies what is really there, whatever a header says of its size, and fails with `bad` unless it can be read and its SHA-256 is `sha`.
fn pour(from: &mut impl Read, to: &mut impl Write, left: &mut u64, sha: &str, bad: &'static str) -> io::Result<()> {
    let (mut hash, mut buf) = (Sha256::new(), [0u8; 65536]);
    loop {
        let n = from.read(&mut buf).map_err(|_| io::Error::other(bad))?;
        if n == 0 {
            break;
        }
        *left = left.checked_sub(n as u64).ok_or_else(|| io::Error::other(TOO_LARGE))?;
        hash.update(&buf[..n]);
        to.write_all(&buf[..n])?;
    }
    if format!("{:x}", hash.finalize()) == sha { Ok(()) } else { Err(io::Error::other(bad)) }
}
