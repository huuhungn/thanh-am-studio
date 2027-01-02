//! A voice as a file: what goes in comes out on another computer, and a bad file leaves nothing behind.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{os::windows::fs::OpenOptionsExt, fs, io::{Read, Write}, path::{Path, PathBuf}};
use vang::{store::{Store, MAX_RECORDINGS}, voicefile::{export, import, MAX_BYTES}};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

/// The store goes first: Windows keeps a folder whose database is open.
struct Pc { store: Store, dir: tempfile::TempDir }

fn pc() -> Pc {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("data")).unwrap();
    Pc { store, dir }
}

impl Pc {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    fn add(&self, name: &str, bytes: &[u8]) -> Value {
        fs::write(self.file(name), bytes).unwrap();
        self.store.import_asset(&self.file(name)).unwrap()
    }
    fn voice(&self, name: &str, ids: &[&Value]) -> Value {
        self.store.save_voice(json!({"id":name,"name":name,"kind":"reference","reference_asset_id":ids[0],"more_asset_ids":ids[1..],"consent":true,"engine_voice_id":null})).unwrap()
    }
    /// The files in `assets`.
    fn left(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.dir.path().join("data/assets")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn zip(to: &Path, entries: &[(&str, &[u8])]) {
    let mut z = ZipWriter::new(fs::File::create(to).unwrap());
    for (name, bytes) in entries {
        z.start_file(*name, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
}

const ONE: &[u8] = b"the first recording";
const TWO: &[u8] = b"the second one";

fn good() -> Value {
    json!({"format":"vang-voice","version":1,"name":"Mẹ","app":"2.7.0","recordings":[
        {"file":"1.m4a","name":"mẹ kể.m4a","sha256":sha(ONE)},{"file":"2.wav","name":"mẹ hát.wav","sha256":sha(TWO)}]})
}

/// `good` with the value at the JSON pointer replaced.
fn with(at: &str, v: Value) -> Value {
    let mut m = good();
    *m.pointer_mut(at).unwrap() = v;
    m
}

#[test]
fn a_voice_arrives_on_another_computer_as_it_was() {
    let (here, there) = (pc(), pc());
    let (one, two) = (here.add("mẹ kể.M4A", ONE), here.add("mẹ hát.wav", TWO));
    here.voice("Mẹ", &[&two["id"], &one["id"]]);
    let to = here.file("Mẹ.vangvoice");
    export(&here.store, "Mẹ", &to).unwrap();
    assert!(fs::read_dir(here.dir.path()).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().ends_with(".part")));

    // Any ZIP program can open it, and it says nothing of this computer.
    let mut z = ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
    let mut text = String::new();
    z.by_name("voice.json").unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), json!({"format":"vang-voice","version":1,"name":"Mẹ","app":env!("CARGO_PKG_VERSION"),"recordings":[
        {"file":"1.wav","name":"mẹ hát.wav","sha256":sha(TWO)},{"file":"2.m4a","name":"mẹ kể.M4A","sha256":sha(ONE)}]}));
    assert_eq!(z.len(), 3);

    let got = import(&there.store, &to).unwrap();
    assert_eq!(got["name"], "Mẹ");
    let names: Vec<_> = got["recordings"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["mẹ hát.wav", "mẹ kể.M4A"], "the leading recording first");
    for (a, bytes) in got["recordings"].as_array().unwrap().iter().zip([TWO, ONE]) {
        assert_eq!(fs::read(a["path"].as_str().unwrap()).unwrap(), bytes);
        assert_eq!(&there.store.asset(&sha(bytes)).unwrap(), a);
    }
    assert!(there.store.list_voices().unwrap().is_empty(), "the user hears it and agrees first");
    assert_eq!(there.left().len(), 2);

    // Saved there, the same file again points at that voice, whatever it is called now and whichever recording leads.
    let ids: Vec<_> = got["recordings"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect();
    // As the window saves it: made of its recordings there, as the file holds none of that.
    fs::create_dir_all(there.store.models.join("vieneu-v3")).unwrap();
    fs::write(there.store.models.join("vieneu-v3/installed.json"), "{}").unwrap();
    there.store.save_voice_to_make(json!({"id":"Má","name":"Má","kind":"reference","reference_asset_id":ids[1],"more_asset_ids":[ids[0]],"consent":true,"engine_voice_id":null})).unwrap();
    assert_eq!(there.store.list_jobs().unwrap()[0]["payload"], json!({"voice_id":"Má","name":"Má"}));
    let saved = there.voice("Má", &[&ids[1], &ids[0]]);
    assert_eq!(import(&there.store, &to).unwrap(), json!({"voice": saved, "restored": false}));
    there.store.delete_voice("Má").unwrap();
    assert!(there.left().is_empty());

    // A voice with one recording more is another voice.
    let three = there.add("ba.wav", b"a third");
    import(&there.store, &to).unwrap();
    there.voice("Ba bản", &[&ids[0], &ids[1], &three["id"]]);
    assert_eq!(import(&there.store, &to).unwrap()["name"], "Mẹ");
}

#[test]
fn only_a_voice_of_ones_own_with_all_its_recordings_is_exported() {
    let a = pc();
    let rec = a.add("a.wav", ONE);
    a.voice("v", &[&rec["id"]]);
    a.store.save_voice(json!({"id":"preset","name":"preset","kind":"preset"})).unwrap();
    let to = a.file("v.vangvoice");
    assert_eq!(export(&a.store, "preset", &to).unwrap_err(), "VOICE_NOT_FOUND");
    assert_eq!(export(&a.store, "nobody", &to).unwrap_err(), "VOICE_NOT_FOUND");
    assert_eq!(export(&a.store, "v", &a.file("v.zip")).unwrap_err(), "VOICE_FILE_NAME");

    fs::write(&to, "an older file").unwrap();
    let path = PathBuf::from(rec["path"].as_str().unwrap());
    fs::write(&path, "damaged since").unwrap();
    assert_eq!(export(&a.store, "v", &to).unwrap_err(), "ASSET_NOT_FOUND");
    fs::File::create(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
    assert_eq!(export(&a.store, "v", &to).unwrap_err(), "VOICE_FILE_TOO_LARGE");
    fs::remove_file(&path).unwrap();
    assert_eq!(export(&a.store, "v", &to).unwrap_err(), "ASSET_NOT_FOUND");
    assert_eq!(fs::read(&to).unwrap(), b"an older file", "a failed export leaves what was there");
}

#[test]
fn a_damaged_or_foreign_file_is_refused_and_leaves_nothing() {
    let a = pc();
    let to = a.file("x.vangvoice");
    let both: [(&str, &[u8]); 2] = [("1.m4a", ONE), ("2.wav", TWO)];
    let refuse = |why: &str, what: &str| {
        assert_eq!(import(&a.store, &to).unwrap_err(), why, "{what}");
        assert!(a.left().is_empty(), "{what}: {:?}", a.left());
        for bytes in [ONE, TWO] {
            assert!(a.store.asset(&sha(bytes)).is_err(), "{what}");
        }
    };
    // Each of these holds every recording its list names, under that name, so that nothing but the named fault can refuse it.
    let many: Vec<Value> = (0..=MAX_RECORDINGS as u8).map(|i| json!({"file":format!("{i}.wav"),"name":"x.wav","sha256":sha(&[i])})).collect();
    for (m, why, what) in [
        (with("/version", json!(3)), "VOICE_FILE_NEWER", "a later version"),
        (with("/version", json!("1")), "INVALID_VOICE_FILE", "no version"),
        (with("/format", json!("other")), "INVALID_VOICE_FILE", "another format"),
        (with("/name", json!(" \n")), "INVALID_VOICE_FILE", "no name"),
        (with("/recordings", json!([])), "INVALID_VOICE_FILE", "no recording"),
        (with("/recordings", json!(many)), "INVALID_VOICE_FILE", "too many recordings"),
        (with("/recordings/1/sha256", json!(sha(ONE))), "INVALID_VOICE_FILE", "a recording twice"),
        (with("/recordings/1/sha256", json!(sha(b"other"))), "INVALID_VOICE_FILE", "a wrong sha256, after a good recording"),
        (with("/recordings/1/sha256", json!("../../x")), "INVALID_VOICE_FILE", "no sha256"),
        (with("/recordings/1/file", json!("../2.wav")), "INVALID_VOICE_FILE", "a path"),
        (with("/recordings/1/file", json!("C:\\2.wav")), "INVALID_VOICE_FILE", "a full path"),
        (with("/recordings/1/file", json!("2.exe")), "INVALID_VOICE_FILE", "no sound file"),
    ] {
        let bytes = |r: &Value| (0..=MAX_RECORDINGS as u8).map(|i| vec![i]).chain([ONE.to_vec()]).find(|b| r["sha256"] == sha(b)).unwrap_or(TWO.to_vec());
        let held: Vec<(&str, Vec<u8>)> = m["recordings"].as_array().unwrap().iter().map(|r| (r["file"].as_str().unwrap(), bytes(r))).collect();
        let text = m.to_string();
        zip(&to, &std::iter::once(("voice.json", text.as_bytes())).chain(held.iter().map(|(n, b)| (*n, &b[..]))).collect::<Vec<_>>());
        refuse(why, what);
    }

    let text = good().to_string();
    zip(&to, &[("voice.json", text.as_bytes()), ("1.m4a", ONE)]);
    refuse("INVALID_VOICE_FILE", "a recording that is not there");
    zip(&to, &[&[("voice.json", (text.clone() + &" ".repeat(64 * 1024)).as_bytes())], &both[..]].concat());
    refuse("INVALID_VOICE_FILE", "a list over 64 KB");
    zip(&to, &[("1.m4a", ONE), ("voice.json", text.as_bytes()), ("2.wav", TWO)]);
    refuse("INVALID_VOICE_FILE", "the list is not first");
    zip(&to, &[("voice.json", text.as_bytes()), ("../2.wav", TWO), ("1.m4a", ONE)]);
    refuse("INVALID_VOICE_FILE", "an entry with a path instead of the recording");

    zip(&to, &[&[("voice.json", text.as_bytes())], &both[..]].concat());
    let whole = fs::read(&to).unwrap();
    for (cut, what) in [(0, "an empty file"), (40, "a cut list"), (whole.len() / 2, "a cut recording")] {
        fs::write(&to, &whole[..cut]).unwrap();
        refuse("INVALID_VOICE_FILE", what);
    }
    fs::write(&to, "not a ZIP at all").unwrap();
    refuse("INVALID_VOICE_FILE", "another file with this name");

    // A header that lies about the size of the second recording: both of its size fields, made smaller and larger.
    let at = whole.windows(TWO.len()).position(|w| w == TWO).unwrap() - "2.wav".len() - 30;
    assert_eq!(&whole[at..at + 4], b"PK\x03\x04");
    for size in [1u32, TWO.len() as u32 + 7, u32::MAX - 1] {
        for fields in [&[18][..], &[22], &[18, 22]] {
            let mut lie = whole.clone();
            for f in fields {
                lie[at + f..at + f + 4].copy_from_slice(&size.to_le_bytes());
            }
            fs::write(&to, &lie).unwrap();
            // The stated unpacked size alone is not used: then the recording is whole and the file is good.
            match import(&a.store, &to) {
                Ok(v) => {
                    assert_eq!((fields, v["recordings"].as_array().unwrap().len()), (&[22][..], 2), "{size}");
                    a.voice("gone", &[&json!(sha(ONE)), &json!(sha(TWO))]);
                    a.store.delete_voice("gone").unwrap();
                }
                Err(e) => assert_eq!(e, "INVALID_VOICE_FILE", "{size} {fields:?}"),
            }
            assert!(a.left().is_empty(), "{size} {fields:?}");
        }
    }

    fs::File::create(&to).unwrap().set_len(MAX_BYTES + (1 << 20) + 1).unwrap();
    refuse("VOICE_FILE_TOO_LARGE", "a huge file");
}

#[test]
fn a_failed_import_keeps_what_was_there_and_labels_are_only_labels() {
    let a = pc();
    let mine = a.add("của tôi.m4a", ONE);
    let to = a.file("x.vangvoice");
    zip(&to, &[("voice.json", with("/recordings/1/sha256", json!(sha(b"other"))).to_string().as_bytes()), ("1.m4a", ONE), ("2.wav", TWO)]);
    assert_eq!(import(&a.store, &to).unwrap_err(), "INVALID_VOICE_FILE");
    assert_eq!(a.store.asset(&sha(ONE)).unwrap(), mine);
    assert_eq!(a.left(), [format!("{}.m4a", sha(ONE))]);

    // The store refuses the second file after the first is in its place: the first goes again, and the one that was there stays.
    let part = a.dir.path().join("data/assets/new.part");
    fs::write(&part, TWO).unwrap();
    let taken = a.store.keep_parts(&[(part, sha(TWO), "wav".into(), "2.wav".into()), (a.file("missing.part"), sha(b"x"), "wav".into(), "x.wav".into())]);
    assert!(taken.is_err() && a.store.asset(&sha(TWO)).is_err());
    assert_eq!(a.left(), [format!("{}.m4a", sha(ONE))]);

    // Unknown entries and fields are for a later version; a name is one line that reads in the order it is written, a file name has no folders.
    let mut m = with("/recordings/0/name", json!("C:\\Users\\ai đó\\mẹ\nkể\u{202e}\u{2066}.m4a"));
    m["name"] = json!("\u{200f}../Mẹ\u{202e}\u{7}");
    m["consent"] = json!(true);
    zip(&to, &[("voice.json", m.to_string().as_bytes()), ("note.txt", b"?"), ("1.m4a", ONE), ("2.wav", TWO)]);
    let got = import(&a.store, &to).unwrap();
    assert_eq!((&got["name"], &got["recordings"][0]["name"]), (&json!("../Mẹ"), &json!("mẹ kể.m4a")));
    assert_eq!(got.as_object().unwrap().len(), 2, "no consent comes out of a file");
    assert_eq!(got["recordings"][0]["path"], mine["path"]);
    assert_eq!(a.store.asset(&sha(ONE)).unwrap(), mine, "a recording the user has keeps the name they know");
}

#[test]
fn more_than_five_recordings_travel_in_a_file_2_7_0_refuses_as_newer() {
    for (count, version) in [(5, 1), (6, 2), (MAX_RECORDINGS as u8, 2)] {
        let (here, there) = (pc(), pc());
        let added: Vec<Value> = (0..count).map(|i| here.add(&format!("{i}.wav"), &[i])["id"].clone()).collect();
        here.voice("v", &added.iter().collect::<Vec<_>>());
        let to = here.file("v.vangvoice");
        export(&here.store, "v", &to).unwrap();
        let mut text = String::new();
        ZipArchive::new(fs::File::open(&to).unwrap()).unwrap().by_name("voice.json").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["version"], version);
        let got = import(&there.store, &to).unwrap();
        assert_eq!(got["recordings"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect::<Vec<_>>(), added);
    }
}

#[test]
fn a_voice_keeps_its_name_on_the_way() {
    for name in ["Mẹ 12/2026", "Mẹ/", "Chị Lan (Bắc/Nam)", "Giọng A\\B", "Ông Ba 👴🏽"] {
        let (here, there) = (pc(), pc());
        here.voice(name, &[&here.add("a.wav", ONE)["id"]]);
        let to = here.file("v.vangvoice");
        export(&here.store, name, &to).unwrap();
        assert_eq!(import(&there.store, &to).unwrap()["name"], name);
    }
}

#[test]
fn a_voice_gets_a_lost_or_damaged_recording_back_from_its_file() {
    let a = pc();
    let (one, two) = (a.add("một.m4a", ONE), a.add("hai.wav", TWO));
    let mine = a.voice("Mẹ", &[&one["id"], &two["id"]]);
    let to = a.file("v.vangvoice");
    export(&a.store, "Mẹ", &to).unwrap();
    let (first, second) = (Path::new(one["path"].as_str().unwrap()), Path::new(two["path"].as_str().unwrap()));
    let mut left = 1;
    // What the worker made of the recordings: that of a damaged one is as damaged, that of the others stays.
    let made = |sha: &str| a.dir.path().join("data/samples").join(format!("{sha}.wav"));
    fs::create_dir_all(made("x").parent().unwrap()).unwrap();
    [ONE, TWO].iter().for_each(|b| fs::write(made(&sha(b)), "worked out").unwrap());
    for spoil in [&(|| fs::remove_file(first).unwrap()) as &dyn Fn(), &|| fs::write(second, "damaged since").unwrap()] {
        spoil();
        assert_eq!(export(&a.store, "Mẹ", &a.file("again.vangvoice")).unwrap_err(), "ASSET_NOT_FOUND");
        assert_eq!(import(&a.store, &to).unwrap(), json!({"voice": mine, "restored": true}));
        assert!(!made(&sha(ONE)).exists() && made(&sha(TWO)).exists() == (left == 1));
        left = 0;
        assert_eq!((fs::read(first).unwrap(), fs::read(second).unwrap()), (ONE.to_vec(), TWO.to_vec()));
        export(&a.store, "Mẹ", &a.file("again.vangvoice")).unwrap();
        assert_eq!(import(&a.store, &to).unwrap(), json!({"voice": mine, "restored": false}));
    }
    // One that another program holds cannot be put back, and that is said. What was made of it stays; one put right before it is read anew.
    [first, second].iter().for_each(|f| fs::write(f, "damaged").unwrap());
    [ONE, TWO].iter().for_each(|b| fs::write(made(&sha(b)), "worked out").unwrap());
    for (held, left) in [(first, [true, true]), (second, [false, true])] {
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(held).unwrap();
        assert_eq!(import(&a.store, &to).unwrap_err(), "RECORDING_IN_USE");
        drop(open);
        assert_eq!([ONE, TWO].map(|b| made(&sha(b)).exists()), left);
    }
    // Nor does the refusal leave the other recording where the voice is not known.
    let b = pc();
    let there = b.add("hai.wav", TWO);
    fs::write(there["path"].as_str().unwrap(), "damaged").unwrap();
    let open = fs::OpenOptions::new().read(true).share_mode(1).open(there["path"].as_str().unwrap()).unwrap();
    assert_eq!(import(&b.store, &to).unwrap_err(), "RECORDING_IN_USE");
    drop(open);
    assert_eq!((b.left().len(), b.store.asset(&sha(ONE)).is_err()), (1, true));
    assert_eq!(import(&a.store, &to).unwrap()["restored"], true);
    assert_eq!(a.store.list_voices().unwrap(), [mine], "no second voice of the same person");
    assert_eq!([a.store.asset(&sha(ONE)).unwrap(), a.store.asset(&sha(TWO)).unwrap()], [one.clone(), two.clone()]);
    assert_eq!(a.left().len(), 2);
}
