use vang::store::Store;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[test]
fn project_roundtrip_uses_revision_lock_and_preserves_unicode() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path()).unwrap();
    let mut p = store.create_project("Tiếng Việt – bài thử").unwrap();
    let stale = p.clone();
    p["dictionary"] = json!({"TP.HCM":"Thành phố Hồ Chí Minh"});
    let saved = store.save_project(p).unwrap();
    assert_eq!(saved["revision"], 1);
    assert_eq!(store.load_project(saved["id"].as_str().unwrap()).unwrap(), saved);
    assert!(store.save_project(stale).unwrap_err().starts_with("REVISION_CONFLICT"));
}

#[test]
fn tts_take_landing_during_edit_is_kept_and_edit_saves() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Test").unwrap();
    p["segments"] = json!([{"id":"one","text":"Xin chào","takes":[],"selected_take_id":null}]);
    let mut p = s.save_project(p).unwrap();
    let pid = p["id"].as_str().unwrap().to_owned();
    s.enqueue("tts", Some(&pid), json!({"segment_id":"one","text":"Xin chào"})).unwrap();
    let job = s.claim_next().unwrap().unwrap();
    s.finish(job["id"].as_str().unwrap(), json!({"asset_id":"a1","path":"x.wav","duration_ms":10,"sample_rate":48000})).unwrap();
    // UI still holds the pre-take copy and the user keeps editing.
    p["segments"][0]["text"] = json!("Xin chào bạn");
    let saved = s.save_project(p).unwrap();
    assert_eq!(saved["segments"][0]["text"], "Xin chào bạn");
    let takes = saved["segments"][0]["takes"].as_array().unwrap();
    assert_eq!(takes.len(), 1);
    assert_eq!(saved["segments"][0]["selected_take_id"], takes[0]["id"]);
    assert_eq!(s.load_project(&pid).unwrap(), saved);
}

#[test]
fn first_take_trims_its_segment_to_the_speech_and_an_edit_keeps_that_trim() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Test").unwrap();
    p["segments"] = json!([{"id":"one","text":"Xin chào","takes":[],"selected_take_id":null,"trim_start_ms":0,"trim_end_ms":null}]);
    let mut p = s.save_project(p).unwrap();
    let pid = p["id"].as_str().unwrap().to_owned();
    for (start, end) in [(120, json!(1480)), (40, json!(null))] {
        s.enqueue("tts", Some(&pid), json!({"segment_id":"one","text":"Xin chào"})).unwrap();
        let job = s.claim_next().unwrap().unwrap();
        s.finish(job["id"].as_str().unwrap(), json!({"asset_id":"a1","path":"x.wav","duration_ms":1600,"sample_rate":48000,"speech_start_ms":start,"speech_end_ms":end})).unwrap();
    }
    p["segments"][0]["text"] = json!("Xin chào bạn"); // the UI never saw either take
    let saved = s.save_project(p).unwrap();
    let seg = &saved["segments"][0];
    assert_eq!(seg["takes"].as_array().unwrap().len(), 2);
    assert_eq!(seg["selected_take_id"], seg["takes"][0]["id"]); // the second take does not change the selection or its trim
    assert_eq!((seg["trim_start_ms"].as_f64(), seg["trim_end_ms"].as_f64()), (Some(120.0), Some(1480.0)));
    assert_eq!(seg["text"], "Xin chào bạn");
}

#[test]
fn first_take_keeps_the_whole_take_when_the_segment_fades_would_not_fit_its_speech() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Test").unwrap();
    p["segments"] = json!([{"id":"one","text":"Ừ","takes":[],"selected_take_id":null,"trim_start_ms":0,"trim_end_ms":null,"fade_in_ms":300,"fade_out_ms":300}]);
    let pid = s.save_project(p).unwrap()["id"].as_str().unwrap().to_owned();
    s.enqueue("tts", Some(&pid), json!({"segment_id":"one","text":"Ừ"})).unwrap();
    let job = s.claim_next().unwrap().unwrap();
    s.finish(job["id"].as_str().unwrap(), json!({"asset_id":"a1","path":"x.wav","duration_ms":900,"sample_rate":48000,"speech_start_ms":100,"speech_end_ms":560})).unwrap();
    let seg = &s.load_project(&pid).unwrap()["segments"][0];
    assert!(!seg["selected_take_id"].is_null());
    assert_eq!((seg["trim_start_ms"].as_f64(), seg["trim_end_ms"].is_null()), (Some(0.0), true)); // 460 ms of speech < 600 ms of fades
}

#[test]
fn a_clone_preview_is_claimed_before_earlier_queued_work_and_the_rest_stays_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let tts = s.enqueue("tts", None, json!({})).unwrap();
    let careful = s.enqueue("tts", None, json!({"careful": true})).unwrap();
    let render = s.enqueue("render", None, json!({})).unwrap();
    let preview = s.enqueue("clone_preview", None, json!({})).unwrap();
    for want in [&preview, &tts, &render, &careful] { assert_eq!(s.claim_next().unwrap().unwrap()["id"], want["id"]); }
}

#[test]
fn the_queue_has_one_order_for_quick_jobs_voices_and_careful_readings() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let add = |kind: &str, p: Value| s.enqueue(kind, None, p).unwrap()["id"].as_str().unwrap().to_string();
    let claim = || s.claim_next().unwrap().map(|j| j["id"].as_str().unwrap().to_string()).unwrap();
    let careful = add("tts", json!({"careful": true, "voice_id": "a"}));
    let waits = add("tts", json!({"careful": true, "voice_id": "v-1"}));
    let long = add("separate", json!({}));
    let slow = add("voice_fit", json!({"voice_id": "v-1"}));
    let first = add("tts", json!({"voice_id": "a"}));
    let wanted = add("voice_fit", json!({"voice_id": "v-2"}));
    let quick = add("tts", json!({"voice_id": "v-2"}));
    let later = add("stt", json!({}));
    // a careful reading that waits for a voice does not bring it forward, a quick one does
    for want in [&first, &wanted, &quick, &later, &long, &slow, &careful, &waits] {
        assert_eq!(&claim(), want);
        s.finish(want, json!({})).unwrap();
    }
}

#[test]
fn without_the_models_that_compare_readings_a_careful_one_waits_like_any_other() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    s.compared.store(false, std::sync::atomic::Ordering::Relaxed);
    let add = |kind: &str, p: Value| s.enqueue(kind, None, p).unwrap()["id"].as_str().unwrap().to_string();
    let claim = || s.claim_next().unwrap().map(|j| j["id"].as_str().unwrap().to_string()).unwrap();
    let long = add("separate", json!({}));
    let slow = add("voice_fit", json!({"voice_id": "v-1"}));
    let read = add("tts", json!({"careful": true, "voice_id": "a"}));
    let wanted = add("voice_fit", json!({"voice_id": "v-2"}));
    let waits = add("tts", json!({"careful": true, "voice_id": "v-2"}));
    let later = add("render", json!({}));
    for want in [&read, &wanted, &waits, &later, &long] {
        assert_eq!(&claim(), want);
        s.finish(want, json!({})).unwrap();
    }
    // a voice in the making gives way to it
    assert_eq!(claim(), slow);
    assert!(!s.give_way(&slow).unwrap());
    add("tts", json!({"careful": true, "voice_id": "a"}));
    s.compared.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!s.give_way(&slow).unwrap(), "compared readings go last");
    s.compared.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(s.give_way(&slow).unwrap());
}

#[test]
fn no_job_waits_for_ever_whatever_keeps_arriving() {
    for (kind, payload) in [("tts", json!({"careful": true})), ("separate", json!({})), ("voice_fit", json!({"voice_id": "v-1"}))] {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(t.path()).unwrap();
        let waits = s.enqueue(kind, None, payload).unwrap()["id"].clone();
        let mut ran = 0;
        loop {
            s.enqueue("tts", None, json!({"voice_id": "a"})).unwrap();
            let id = s.claim_next().unwrap().unwrap()["id"].clone();
            if id == waits { break }
            s.finish(id.as_str().unwrap(), json!({})).unwrap();
            ran += 1;
            assert!(ran < 50, "{kind} waits for ever");
        }
        assert_eq!(ran, 10, "{kind}");
        // and the quick ones go first again
        assert_eq!(s.claim_next().unwrap().unwrap()["payload"]["voice_id"], "a");
    }
}

#[test]
fn claim_queued_batches_only_queued_jobs_of_one_kind() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let a = s.enqueue("tts", None, json!({})).unwrap();
    s.enqueue("render", None, json!({})).unwrap();
    let c = s.enqueue("tts", None, json!({})).unwrap();
    s.cancel(c["id"].as_str().unwrap()).unwrap();
    s.enqueue("tts", None, json!({})).unwrap();
    let careful = s.enqueue("tts", None, json!({"careful": true})).unwrap();
    let got = s.claim_queued("tts", 10, false).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["id"], a["id"]);
    assert!(got.iter().all(|j| s.job(j["id"].as_str().unwrap()).unwrap()["status"] == "running"));
    assert!(s.claim_queued("tts", 10, false).unwrap().is_empty());
    assert_eq!(s.claim_queued("tts", 10, true).unwrap()[0]["id"], careful["id"]);
}

#[test]
fn only_a_running_job_fails_so_a_retried_or_finished_one_keeps_its_state() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let id = s.enqueue("render", None, json!({})).unwrap()["id"].as_str().unwrap().to_owned();
    let state = || { let j = s.job(&id).unwrap(); (j["status"].as_str().unwrap().to_owned(), j["error"].clone()) };
    s.claim_next().unwrap();
    s.cancel(&id).unwrap();
    s.fail(&id, "late").unwrap();
    assert_eq!(state(), ("cancelled".into(), json!(null)));
    s.retry(&id).unwrap();
    s.fail(&id, "INVALID_JOB_STATE").unwrap();
    assert_eq!(state(), ("queued".into(), json!(null)), "a retried job waits for its own run");
    assert_eq!(s.retry(&id).unwrap_err(), "INVALID_JOB_STATE");
    s.claim_next().unwrap();
    s.fail(&id, "INVALID_TEXT: empty").unwrap();
    s.fail(&id, "CANCELLED").unwrap();
    assert_eq!(state(), ("failed".into(), json!("INVALID_TEXT: empty")), "the first reason stays");
    assert_eq!(s.fail("missing", "x").unwrap_err(), "JOB_NOT_FOUND");
    assert_eq!(s.retry("missing").unwrap_err(), "JOB_NOT_FOUND");
}

#[test]
fn reopened_store_marks_running_jobs_interrupted_not_successful() {
    let tmp = tempfile::tempdir().unwrap();
    let id;
    {
        let s = Store::open(tmp.path()).unwrap();
        let p = s.create_project("Test").unwrap();
        let job = s.enqueue("tts", Some(p["id"].as_str().unwrap()), json!({"text":"Xin chào"})).unwrap();
        id = job["id"].as_str().unwrap().to_owned();
        assert!(s.claim_next().unwrap().is_some());
    }
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!(s.job(&id).unwrap()["status"], "interrupted");
    assert_eq!(s.retry(&id).unwrap()["status"], "queued");
}

#[test]
fn cancelled_job_is_not_claimed_and_cannot_be_completed() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let j = s.enqueue("render", None, json!({})).unwrap();
    let id = j["id"].as_str().unwrap();
    s.cancel(id).unwrap();
    assert!(s.claim_next().unwrap().is_none());
    assert!(s.finish(id, json!({"path":"fake.wav"})).is_err());
    assert_eq!(s.job(id).unwrap()["status"], "cancelled");
}

#[test]
fn import_is_content_addressed_and_rejects_non_media() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let source = tmp.path().join("nguồn.wav");
    std::fs::write(&source, b"RIFF1234WAVE").unwrap();
    let a = s.import_asset(&source).unwrap();
    let b = s.import_asset(&source).unwrap();
    assert_eq!(a["id"], b["id"]);
    assert_eq!(std::fs::read(source).unwrap(), b"RIFF1234WAVE");
    // the same recording under another name is the same asset, shown by the name it came in with last
    let renamed = tmp.path().join("đổi tên.WAV");
    std::fs::copy(tmp.path().join("nguồn.wav"), &renamed).unwrap();
    db(tmp.path()).execute("UPDATE assets SET data=json_set(data,'$.duration_ms',7)", []).unwrap();
    let mut c = s.import_asset(&renamed).unwrap();
    assert_eq!((c["name"].as_str(), c["duration_ms"].as_i64()), (Some("đổi tên.WAV"), Some(7)));
    assert_eq!(s.asset(a["id"].as_str().unwrap()).unwrap(), c);
    // what the app makes itself never takes the name of the user's file
    let made = tmp.path().join("0f3a.wav");
    std::fs::copy(&renamed, &made).unwrap();
    assert_eq!(s.keep_asset(&made).unwrap(), c);
    c["name"] = a["name"].clone();
    c["duration_ms"] = a["duration_ms"].clone();
    assert_eq!(c, a);
    let bad = tmp.path().join("config.env");
    std::fs::write(&bad, b"secret").unwrap();
    assert!(s.import_asset(&bad).unwrap_err().starts_with("UNSUPPORTED_MEDIA"));
}

#[test]
fn project_validation_rejects_negative_gaps_before_database_write() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Test").unwrap();
    p["segments"] = json!([{"id":"one","text":"a","gap_ms":-4,"takes":[]}]);
    assert!(s.save_project(p).unwrap_err().starts_with("INVALID_SEGMENT"));
}

#[test]
fn app_settings_default_roundtrip_and_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!(s.settings().unwrap(), json!({"dictionary":{}}));
    let saved = s.save_settings(json!({"dictionary":{"TP.HCM":"Thành phố Hồ Chí Minh"},"ignored":1})).unwrap();
    assert_eq!(saved, json!({"dictionary":{"TP.HCM":"Thành phố Hồ Chí Minh"}}));
    drop(s);
    assert_eq!(Store::open(tmp.path()).unwrap().settings().unwrap(), saved);
    let s = Store::open(tmp.path()).unwrap();
    for bad in [json!({}), json!({"dictionary":[]}), json!({"dictionary":{"a":1}}), json!({"dictionary":{"":"x"}})] { assert!(s.save_settings(bad).unwrap_err().starts_with("INVALID_SETTINGS")); }
    let many: serde_json::Map<String, serde_json::Value> = (0..5001).map(|i| (format!("k{i}"), json!("v"))).collect();
    assert!(s.save_settings(json!({"dictionary":many})).unwrap_err().starts_with("INVALID_SETTINGS"));
    assert_eq!(s.settings().unwrap(), saved);
}

#[test]
fn the_reading_key_and_the_background_choice_are_checked_and_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    s.save_settings(json!({"dictionary":{},"hotkey":"Ctrl+Shift+9","background":true,"autostart":true})).unwrap();
    // a dictionary-only save keeps both; "" turns the key off
    assert_eq!(s.save_settings(json!({"dictionary":{"a":"b"}})).unwrap(), json!({"dictionary":{"a":"b"},"hotkey":"Ctrl+Shift+9","background":true,"autostart":true}));
    assert_eq!(s.save_settings(json!({"dictionary":{},"hotkey":"","background":false,"autostart":false})).unwrap(), json!({"dictionary":{},"hotkey":"","background":false,"autostart":false}));
    for bad in [json!({"dictionary":{},"hotkey":"Ctrl+C"}), json!({"dictionary":{},"hotkey":7}), json!({"dictionary":{},"background":"yes"}), json!({"dictionary":{},"autostart":1})] { assert!(s.save_settings(bad).unwrap_err().starts_with("INVALID_SETTINGS")); }
}

#[test]
fn a_segment_chapter_survives_save_and_load() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path()).unwrap();
    let mut p = store.create_project("Chương").unwrap();
    p["segments"] = json!([
        {"id":"s1","text":"Một.","normalized_text":"Một.","takes":[],"selected_take_id":null,"chapter":"P1"},
        {"id":"s2","text":"Hai.","normalized_text":"Hai.","takes":[],"selected_take_id":null,"chapter":null}
    ]);
    let saved = store.save_project(p).unwrap();
    let loaded = store.load_project(saved["id"].as_str().unwrap()).unwrap();
    assert_eq!(loaded["segments"][0]["chapter"], "P1");
    assert!(loaded["segments"][1]["chapter"].is_null());
}

#[test]
fn queued_separations_run_after_other_queued_work() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let separation = s.enqueue("separate", None, json!({"asset_id":"a1"})).unwrap();
    let tts = s.enqueue("tts", None, json!({"text":"Xin chào"})).unwrap();
    let preview = s.enqueue("clone_preview", None, json!({})).unwrap();
    for want in [&preview, &tts, &separation] { assert_eq!(s.claim_next().unwrap().unwrap()["id"], want["id"]); }
    assert!(s.claim_next().unwrap().is_none());
}

#[test]
fn a_separation_cut_off_by_a_crash_leaves_only_its_log() {
    let tmp = tempfile::tempdir().unwrap();
    let id = {
        let s = Store::open(tmp.path()).unwrap();
        let j = s.enqueue("separate", None, json!({"asset_id":"a1"})).unwrap();
        s.claim_next().unwrap().unwrap();
        j["id"].as_str().unwrap().to_owned()
    };
    let dir = tmp.path().join("jobs").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["stem.partial.flac", "worker.log"] { std::fs::write(dir.join(f), b"x").unwrap(); }
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!(s.job(&id).unwrap()["status"], "interrupted");
    assert!(!dir.join("stem.partial.flac").exists() && dir.join("worker.log").exists());
}

#[test]
// Describes the merge result, which the HashMap must keep equal to the old linear search; it passes on main too and does not measure the speed-up.
fn takes_on_the_first_and_last_of_2000_segments_survive_a_save_of_the_pre_take_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Sách nói").unwrap();
    p["segments"] = json!((0..2000).map(|i| json!({"id":format!("s{i}"),"text":"Xin chào","takes":[],"selected_take_id":null})).collect::<Vec<_>>());
    let mut p = s.save_project(p).unwrap();
    let pid = p["id"].as_str().unwrap().to_owned();
    for seg in ["s0", "s1999"] {
        s.enqueue("tts", Some(&pid), json!({"segment_id":seg,"text":"Xin chào"})).unwrap();
        let job = s.claim_next().unwrap().unwrap();
        s.finish(job["id"].as_str().unwrap(), json!({"asset_id":seg,"path":"x.wav","duration_ms":10,"sample_rate":48000})).unwrap();
    }
    p["segments"][1000]["text"] = json!("Đã sửa");
    let saved = s.save_project(p).unwrap();
    let segs = saved["segments"].as_array().unwrap();
    assert_eq!((segs.len(), &segs[1000]["text"]), (2000, &json!("Đã sửa")));
    for (i, seg) in [(0, "s0"), (1999, "s1999")] {
        assert_eq!(segs[i]["takes"].as_array().unwrap().iter().map(|t| t["asset_id"].clone()).collect::<Vec<_>>(), [json!(seg)]);
        assert_eq!(segs[i]["selected_take_id"], segs[i]["takes"][0]["id"]);
    }
    assert!(segs[1..1999].iter().all(|x| x["takes"] == json!([]) && x["selected_take_id"].is_null()));
    assert_eq!(s.load_project(&pid).unwrap(), saved);
}

#[test]
fn a_database_without_the_jobs_index_gains_it_on_open_and_the_claim_query_uses_it() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("studio.sqlite3");
    // The v1.0.20 jobs table (no index) with a job that was running when the app stopped and one that finished.
    rusqlite::Connection::open(&file).unwrap().execute_batch(r#"CREATE TABLE jobs(id TEXT PRIMARY KEY, kind TEXT NOT NULL, project_id TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);
        INSERT INTO jobs VALUES('run','render',NULL,'running','2026-11-20T00:00:00Z','{"id":"run","kind":"render","status":"running"}');
        INSERT INTO jobs VALUES('done','render',NULL,'succeeded','2026-11-20T00:00:01Z','{"id":"done","kind":"render","status":"succeeded"}');"#).unwrap();
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!((&s.job("run").unwrap()["status"], &s.job("done").unwrap()["status"]), (&json!("interrupted"), &json!("succeeded")));
    let db = rusqlite::Connection::open(&file).unwrap();
    let plan: Vec<String> = db.prepare(&format!("EXPLAIN QUERY PLAN {}", vang::store::CLAIM_NEXT)).unwrap()
        .query_map([true], |r| r.get(3)).unwrap().collect::<Result<_, _>>().unwrap();
    assert!(plan.iter().any(|d| d.contains("USING INDEX jobs_status (status=?)")), "{plan:?}");
    drop(s);
    assert!(Store::open(tmp.path()).is_ok(), "reopening keeps the index");
}

#[test]
fn deleting_a_project_deletes_its_outputless_and_succeeded_tts_jobs_keeps_other_succeeded_ones_and_refuses_while_one_is_queued() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, interrupted);
    {
        let s = Store::open(tmp.path()).unwrap();
        a = s.create_project("A").unwrap()["id"].as_str().unwrap().to_owned();
        b = s.create_project("B").unwrap()["id"].as_str().unwrap().to_owned();
        s.enqueue("render", Some(&a), json!({})).unwrap();
        interrupted = s.claim_next().unwrap().unwrap()["id"].as_str().unwrap().to_owned();
    }
    let s = Store::open(tmp.path()).unwrap();
    let job = |kind: &str, p: Option<&str>, payload: serde_json::Value| s.enqueue(kind, p, payload).unwrap()["id"].as_str().unwrap().to_owned();
    let status = |id: &str| s.job(id).map(|j| j["status"].as_str().unwrap().to_owned());
    // Both projects import the same song: assets are content-addressed, so they share one asset id and one separation.
    let song = tmp.path().join("song.mp4");
    std::fs::write(&song, b"media").unwrap();
    let asset = s.import_asset(&song).unwrap()["id"].clone();
    assert_eq!(s.import_asset(&song).unwrap()["id"], asset);
    let mut pb = s.load_project(&b).unwrap();
    pb["source_asset_id"] = asset.clone();
    s.save_project(pb).unwrap();
    let separated = job("separate", Some(&a), json!({"asset_id":asset}));
    s.claim_next().unwrap();
    s.finish(&separated, json!({"asset_id":"stem","path":"stem.flac"})).unwrap();
    let rendered = job("render", Some(&a), json!({}));
    s.claim_next().unwrap();
    s.finish(&rendered, json!({"path":"x.wav"})).unwrap();
    // A succeeded tts job only fed a take of the deleted project; an stt result can still be applied to another project.
    let spoken = job("tts", Some(&a), json!({"segment_id":"s1"}));
    s.claim_next().unwrap();
    s.finish(&spoken, json!({"path":"take.wav"})).unwrap();
    let transcribed = job("stt", Some(&a), json!({}));
    s.claim_next().unwrap();
    s.finish(&transcribed, json!({"transcript":[]})).unwrap();
    let failed = job("render", Some(&a), json!({}));
    s.claim_next().unwrap();
    s.fail(&failed, "x").unwrap();
    let (other, unowned) = (job("render", Some(&b), json!({})), job("render", None, json!({})));
    for id in [&other, &unowned] { s.cancel(id).unwrap(); }
    let kept = tmp.path().join("jobs").join(&rendered);
    std::fs::create_dir_all(&kept).unwrap();
    let busy = job("render", Some(&a), json!({}));
    assert!(s.delete_project(&a).unwrap_err().starts_with("PROJECT_BUSY"));
    s.claim_next().unwrap();
    assert!(s.delete_project(&a).unwrap_err().starts_with("PROJECT_BUSY"), "a running job keeps the project too");
    s.cancel(&busy).unwrap();
    let gone = [(&interrupted, "interrupted"), (&failed, "failed"), (&busy, "cancelled"), (&spoken, "succeeded")];
    for (id, want) in gone { assert_eq!(status(id).unwrap(), want); }
    s.delete_project(&a).unwrap();
    for (id, _) in gone { assert_eq!(status(id).unwrap_err(), "JOB_NOT_FOUND"); }
    // B's keep-background render still finds the stem by asset id, and A's render can still be saved from the queue.
    let jobs = s.list_jobs().unwrap();
    assert!(jobs.iter().any(|j| j["kind"] == "separate" && j["payload"]["asset_id"] == asset && j["status"] == "succeeded"));
    assert!(jobs.iter().any(|j| j["id"] == rendered.as_str() && j["status"] == "succeeded"));
    assert!(jobs.iter().any(|j| j["id"] == transcribed.as_str() && j["status"] == "succeeded"));
    assert_eq!((status(&other).unwrap(), status(&unowned).unwrap()), ("cancelled".into(), "cancelled".into()));
    assert!(s.load_project(&a).is_err() && s.load_project(&b).is_ok() && kept.exists());
}

#[test]
// Describes concurrency safety (the Store was already Mutex-guarded); it passes on main too and does not prove the commands left the main thread.
fn saves_claims_and_job_lists_from_several_threads_at_once_neither_deadlock_nor_lose_a_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let s = std::sync::Arc::new(Store::open(tmp.path()).unwrap());
    let pid = s.create_project("A").unwrap()["id"].as_str().unwrap().to_owned();
    for _ in 0..40 { s.enqueue("render", Some(&pid), json!({})).unwrap(); }
    let (tx, rx) = std::sync::mpsc::channel();
    let (s2, pid2) = (s.clone(), pid.clone());
    std::thread::spawn(move || tx.send(std::thread::scope(|sc| {
        let (s, pid) = (&*s2, &pid2);
        let savers: Vec<_> = (0..4).map(|t| sc.spawn(move || (0..25).map(|i| loop {
            let mut p = s.load_project(pid).unwrap();
            p["name"] = json!(format!("{t}-{i}"));
            match s.save_project(p) { Ok(p) => break p["revision"].as_i64().unwrap(), Err(e) if e.starts_with("REVISION_CONFLICT") => continue, Err(e) => panic!("{e}") }
        }).collect::<Vec<_>>())).collect();
        let lister = sc.spawn(move || for _ in 0..50 { assert_eq!(s.list_jobs().unwrap().len(), 40); });
        let claimer = sc.spawn(move || std::iter::from_fn(|| s.claim_next().unwrap()).count());
        let saves: Vec<i64> = savers.into_iter().flat_map(|h| h.join().unwrap()).collect();
        lister.join().unwrap();
        (saves, claimer.join().unwrap())
    })).unwrap());
    let (mut saves, claimed) = rx.recv_timeout(std::time::Duration::from_secs(120)).expect("the threads finished (no deadlock, no panic)");
    saves.sort();
    assert_eq!(saves, (1..=100).collect::<Vec<_>>(), "every save got its own revision");
    assert_eq!((s.load_project(&pid).unwrap()["revision"].as_i64(), claimed), (Some(100), 40));
    assert!(s.list_jobs().unwrap().iter().all(|j| j["status"] == "running"));
}

#[test]
// The client owns `speaker_slots` (UI colour slot per speaker name, docs/CONTRACT.md); the store keeps it as opaque project JSON, so no store code knows it.
fn save_and_load_keep_the_client_speaker_slots() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Màu người nói").unwrap();
    p["segments"] = json!([{"id":"a","text":"Chào","speaker":"Lan","takes":[],"selected_take_id":null},{"id":"b","text":"Ừ","speaker":"Minh","takes":[],"selected_take_id":null}]);
    p["speaker_slots"] = json!({"Lan":0,"Minh":3});
    let saved = s.save_project(p).unwrap();
    assert_eq!(saved["speaker_slots"], json!({"Lan":0,"Minh":3}));
    assert_eq!(s.load_project(saved["id"].as_str().unwrap()).unwrap(), saved);
}

// ---- Project version history (schema v2). A second `rusqlite::Connection` reads and edits the file the store has open. ----

const V1_BATCH: &str = "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
   CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, revision INTEGER NOT NULL, updated_at TEXT NOT NULL, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, kind TEXT NOT NULL, project_id TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);
   CREATE INDEX IF NOT EXISTS jobs_status ON jobs(status, created_at);
   CREATE TABLE IF NOT EXISTS assets(id TEXT PRIMARY KEY, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS voices(id TEXT PRIMARY KEY, data TEXT NOT NULL);
   CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, data TEXT NOT NULL);
   PRAGMA user_version=1;";

fn db(dir: &std::path::Path) -> rusqlite::Connection { rusqlite::Connection::open(dir.join("studio.sqlite3")).unwrap() }
fn count(dir: &std::path::Path, sql: &str) -> i64 { db(dir).query_row(sql, [], |r| r.get(0)).unwrap() }
fn versions_of(dir: &std::path::Path) -> i64 { count(dir, "SELECT count(*) FROM project_versions") }
/// Makes every stored version old, in write order, so the next save finds the ten-minute throttle over.
fn age_versions(dir: &std::path::Path) {
    db(dir).execute("UPDATE project_versions SET created_at=printf('2020-01-01T%02d:%02d:00.000000000+00:00',rowid/60,rowid%60)", []).unwrap();
}
fn pid(p: &serde_json::Value) -> String { p["id"].as_str().unwrap().to_owned() }
fn seg(id: &str, text: &str) -> serde_json::Value { json!({"id":id,"text":text,"takes":[],"selected_take_id":null}) }
/// A non-empty project at revision 1 (the stored state before this save was empty, so it has no version).
fn project(s: &Store) -> serde_json::Value {
    let mut p = s.create_project("Dự án").unwrap();
    p["segments"] = json!([seg("one", "Xin chào"), seg("two", "Tạm biệt")]);
    s.save_project(p).unwrap()
}
fn edit(s: &Store, mut p: serde_json::Value, text: &str) -> serde_json::Value {
    p["segments"][0]["text"] = json!(text);
    s.save_project(p).unwrap()
}
fn land_take(s: &Store, project_id: &str, segment: &str, asset: &str) {
    s.enqueue("tts", Some(project_id), json!({"segment_id":segment,"text":"x"})).unwrap();
    let job = s.claim_next().unwrap().unwrap();
    s.finish(job["id"].as_str().unwrap(), json!({"asset_id":asset,"path":"x.wav","duration_ms":10,"sample_rate":48000})).unwrap();
}
fn take_ids(p: &serde_json::Value, segment: usize) -> Vec<String> {
    let mut ids: Vec<String> = p["segments"][segment]["takes"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect();
    ids.sort();
    ids
}

#[test]
fn a_1_0_23_database_gains_the_versions_table_and_user_version_2_with_its_project_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let data = r#"{"id":"p1","name":"Cũ","revision":4,"updated_at":"2026-11-20T00:00:00Z","segments":[{"id":"a","text":"Chào","takes":[],"selected_take_id":null}],"transcript":[],"dictionary":{},"source_asset_id":null}"#;
    {
        let old = db(tmp.path());
        old.execute_batch(V1_BATCH).unwrap();
        old.execute("INSERT INTO projects VALUES('p1','Cũ',4,'2026-11-20T00:00:00Z',?1)", [data]).unwrap();
    }
    let s = Store::open(tmp.path()).unwrap();
    let d = db(tmp.path());
    assert_eq!(d.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    assert_eq!(count(tmp.path(), "SELECT count(*) FROM sqlite_master WHERE name IN ('project_versions','project_versions_by_project')"), 2);
    assert_eq!(d.query_row("SELECT data FROM projects WHERE id='p1'", [], |r| r.get::<_, String>(0)).unwrap(), data);
    assert_eq!(s.load_project("p1").unwrap()["revision"], 4);
    assert_eq!(s.list_versions("p1").unwrap().len(), 0);
}

#[test]
fn opening_twice_keeps_the_version_schema_and_its_rows() {
    let tmp = tempfile::tempdir().unwrap();
    {
        let s = Store::open(tmp.path()).unwrap();
        let p = project(&s);
        edit(&s, p, "Đã sửa");
    }
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!(db(tmp.path()).query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    assert_eq!(versions_of(tmp.path()), 1);
    drop(s);
    assert!(Store::open(tmp.path()).is_ok());
}

#[test]
fn the_first_save_of_a_non_empty_project_keeps_the_stored_state_as_an_auto_version() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p1 = project(&s);
    assert_eq!(versions_of(tmp.path()), 0, "the stored state of the first save was empty");
    edit(&s, p1.clone(), "Đã sửa");
    let v = s.list_versions(&pid(&p1)).unwrap();
    assert_eq!(v.len(), 1);
    let chars = "Xin chào".chars().count() + "Tạm biệt".chars().count();
    assert_eq!(
        (&v[0]["reason"], &v[0]["revision"], &v[0]["state_at"], &v[0]["segments"], &v[0]["transcript"], &v[0]["chars"]),
        (&json!("auto"), &json!(1), &p1["updated_at"], &json!(2), &json!(0), &json!(chars))
    );
    let (data, bytes): (Vec<u8>, i64) = db(tmp.path()).query_row("SELECT data,bytes FROM project_versions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(bytes as usize, data.len());
    assert_eq!(v[0]["bytes"], bytes);
    let stored: serde_json::Value = serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec_with_limit(&data, 1 << 28).unwrap()).unwrap();
    assert_eq!(stored, p1, "the version is the stored JSON as it was before the save");
}

#[test]
fn an_empty_project_never_gets_a_version() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Trống").unwrap();
    for i in 0..3 {
        p["dictionary"] = json!({"k": i.to_string()});
        p = s.save_project(p).unwrap();
        age_versions(tmp.path());
    }
    assert_eq!(versions_of(tmp.path()), 0);
}

#[test]
fn a_second_save_within_ten_minutes_adds_no_version_but_a_stale_or_future_newest_one_does() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let set = |t: chrono::DateTime<chrono::Utc>| db(tmp.path()).execute("UPDATE project_versions SET created_at=?1", [t.to_rfc3339()]).unwrap();
    let mut p = edit(&s, project(&s), "a");
    assert_eq!(versions_of(tmp.path()), 1);
    p = edit(&s, p, "b");
    assert_eq!(versions_of(tmp.path()), 1, "within ten minutes");
    set(chrono::Utc::now() - chrono::Duration::minutes(9));
    p = edit(&s, p, "c");
    assert_eq!(versions_of(tmp.path()), 1, "nine minutes old is still fresh");
    set(chrono::Utc::now() - chrono::Duration::minutes(11));
    p = edit(&s, p, "d");
    assert_eq!(versions_of(tmp.path()), 2, "eleven minutes old is stale");
    set(chrono::Utc::now() + chrono::Duration::hours(1));
    p = edit(&s, p, "e");
    assert_eq!(versions_of(tmp.path()), 3, "a version dated in the future counts as stale");
    edit(&s, p, "f");
    assert_eq!(versions_of(tmp.path()), 3, "the version just written throttles again");
}

#[test]
fn a_revision_conflict_writes_no_version() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p1 = project(&s);
    let p2 = edit(&s, p1.clone(), "a");
    age_versions(tmp.path());
    assert_eq!(versions_of(tmp.path()), 1);
    let mut stale = p1;
    stale["segments"][0]["text"] = json!("zzz");
    assert!(s.save_project(stale).unwrap_err().starts_with("REVISION_CONFLICT"));
    assert_eq!(versions_of(tmp.path()), 1);
    assert_eq!(s.load_project(&pid(&p2)).unwrap(), p2);
}

#[test]
fn list_versions_is_newest_first_with_the_documented_fields_and_empty_for_an_unknown_project() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    for _ in 0..2 {
        p = edit(&s, p, "x");
        age_versions(tmp.path());
    }
    edit(&s, p.clone(), "y");
    let v = s.list_versions(&pid(&p)).unwrap();
    assert_eq!(v.iter().map(|x| x["revision"].as_i64().unwrap()).collect::<Vec<_>>(), [3, 2, 1]);
    let mut keys: Vec<&String> = v[0].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["bytes", "chars", "created_at", "id", "project_id", "reason", "revision", "segments", "state_at", "transcript"]);
    assert_eq!(s.list_versions("no-such-project").unwrap(), Vec::<serde_json::Value>::new());
}

#[test]
fn thirty_one_versions_keep_the_newest_thirty() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    for i in 0..31 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    assert_eq!(versions_of(tmp.path()), 30);
    assert_eq!(count(tmp.path(), "SELECT min(revision) FROM project_versions"), 2, "the oldest went first");
}

#[test]
fn the_byte_cap_drops_the_oldest_versions_but_always_keeps_the_newest() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    for i in 0..3 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    assert_eq!(versions_of(tmp.path()), 3);
    db(tmp.path()).execute("UPDATE project_versions SET bytes=20*1024*1024", []).unwrap();
    p = edit(&s, p, "next");
    assert_eq!(versions_of(tmp.path()), 2, "the new small version and one 20 MiB one fit in 32 MiB");
    assert_eq!(count(tmp.path(), "SELECT min(revision) FROM project_versions"), 3);
    db(tmp.path()).execute("UPDATE project_versions SET bytes=40*1024*1024", []).unwrap();
    age_versions(tmp.path());
    edit(&s, p, "last");
    assert_eq!(versions_of(tmp.path()), 1, "older versions are dropped, the newest stays");
}

#[test]
fn ten_restores_keep_five_before_restore_versions_and_every_auto_one() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    let id = pid(&p);
    for i in 0..3 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    let autos: Vec<String> = s.list_versions(&id).unwrap().iter().map(|v| v["id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(autos.len(), 3);
    for i in 0..10 {
        p = s.restore_version(&id, &autos[i % 3], p["revision"].as_i64().unwrap()).unwrap();
    }
    assert_eq!(count(tmp.path(), "SELECT count(*) FROM project_versions WHERE reason='before_restore'"), 5);
    assert_eq!(count(tmp.path(), "SELECT count(*) FROM project_versions WHERE reason='auto'"), 3);
    let kept: Vec<String> = s.list_versions(&id).unwrap().iter().filter(|v| v["reason"] == "auto").map(|v| v["id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kept.len(), 3);
    assert!(autos.iter().all(|a| kept.contains(a)));
}

#[test]
fn restore_brings_back_the_content_keeps_the_name_and_unseen_takes_and_records_before_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("A").unwrap();
    let id = pid(&p);
    p["segments"] = json!([{"id":"one","text":"v1","takes":[{"id":"t0","asset_id":"a0"}],"selected_take_id":"t0"},seg("two","hai")]);
    p = s.save_project(p).unwrap();
    p["segments"][0]["text"] = json!("v2");
    p["transcript"] = json!([{"id":"r1","start_ms":0,"end_ms":500,"text":"Chào"}]);
    s.save_project(p).unwrap();
    let version_one = s.list_versions(&id).unwrap().remove(0);
    assert_eq!(version_one["revision"], 1);
    age_versions(tmp.path());
    land_take(&s, &id, "one", "a1");
    p = s.load_project(&id).unwrap();
    p["name"] = json!("B");
    s.save_project(p).unwrap();
    land_take(&s, &id, "one", "a2");
    let current = s.load_project(&id).unwrap();
    assert_eq!((current["revision"].as_i64(), current["name"].as_str()), (Some(3), Some("B")));
    let before_updated_at = current["updated_at"].clone();
    let restored = s.restore_version(&id, version_one["id"].as_str().unwrap(), 3).unwrap();
    assert_eq!(restored["revision"], 4);
    assert_eq!(restored["name"], "B", "the name stays");
    assert_eq!(restored["segments"][0]["text"], "v1");
    assert_eq!(restored["transcript"], json!([]));
    assert_eq!(take_ids(&current, 0).len(), 3);
    assert_eq!(take_ids(&restored, 0), take_ids(&current, 0), "takes the version lacks are kept");
    assert_eq!(s.load_project(&id).unwrap(), restored);
    assert_eq!(db(tmp.path()).query_row("SELECT name FROM projects WHERE id=?1", [&id], |r| r.get::<_, String>(0)).unwrap(), "B");
    let before = s.list_versions(&id).unwrap().into_iter().find(|v| v["reason"] == "before_restore").unwrap();
    assert_eq!((&before["state_at"], &before["revision"]), (&before_updated_at, &json!(3)));
    assert_eq!(before["segments"], 2);
}

#[test]
fn restore_refuses_a_stale_revision_a_busy_project_an_unknown_version_and_another_projects_version() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let a = edit(&s, project(&s), "a2");
    let other = edit(&s, project(&s), "b2");
    let (aid, bid) = (pid(&a), pid(&other));
    let a_version = s.list_versions(&aid).unwrap().remove(0)["id"].as_str().unwrap().to_owned();
    let b_version = s.list_versions(&bid).unwrap().remove(0)["id"].as_str().unwrap().to_owned();
    let rev = a["revision"].as_i64().unwrap();
    let untouched = |s: &Store| (s.load_project(&aid).unwrap(), s.list_versions(&aid).unwrap().len());
    let before = untouched(&s);
    assert!(s.restore_version(&aid, &a_version, rev + 1).unwrap_err().starts_with("REVISION_CONFLICT: Dự án đã thay đổi. Hãy tải lại trước khi lưu."));
    assert!(s.restore_version(&aid, "nope", rev).unwrap_err().starts_with("VERSION_NOT_FOUND: Phiên bản này không còn. Mở lại lịch sử phiên bản."));
    assert!(s.restore_version(&aid, &b_version, rev).unwrap_err().starts_with("VERSION_NOT_FOUND"), "another project's version");
    assert!(s.restore_version("no-such-project", &a_version, rev).unwrap_err().starts_with("PROJECT_NOT_FOUND"));
    let job = s.enqueue("render", Some(&aid), json!({})).unwrap();
    assert!(s.restore_version(&aid, &a_version, rev).unwrap_err().starts_with("PROJECT_BUSY: Dự án đang có việc chạy hoặc chờ. Chờ xong, hoặc mở Hàng đợi và hủy các việc đang chờ, rồi khôi phục."));
    assert_eq!(untouched(&s), before, "every refusal leaves the project and its versions alone");
    s.cancel(job["id"].as_str().unwrap()).unwrap();
    assert_eq!(s.restore_version(&aid, &a_version, rev).unwrap()["revision"], rev + 1);
}

#[test]
fn deleting_a_project_deletes_its_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let a = edit(&s, project(&s), "a2");
    let b = edit(&s, project(&s), "b2");
    assert_eq!(versions_of(tmp.path()), 2);
    s.delete_project(&pid(&a)).unwrap();
    assert_eq!(count(tmp.path(), &format!("SELECT count(*) FROM project_versions WHERE project_id='{}'", pid(&a))), 0);
    assert_eq!(count(tmp.path(), &format!("SELECT count(*) FROM project_versions WHERE project_id='{}'", pid(&b))), 1);
}

#[test]
fn a_failing_version_insert_never_fails_the_save_and_is_logged_and_exported() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p1 = project(&s);
    let other = db(tmp.path());
    other.execute_batch("CREATE TRIGGER no_versions BEFORE INSERT ON project_versions BEGIN SELECT RAISE(ABORT,'boom'); END;").unwrap();
    let p2 = edit(&s, p1.clone(), "vẫn lưu");
    assert_eq!((p2["revision"].as_i64(), p2["segments"][0]["text"].as_str()), (Some(2), Some("vẫn lưu")));
    assert_eq!(s.load_project(&pid(&p1)).unwrap(), p2);
    assert_eq!(versions_of(tmp.path()), 0);
    let log = std::fs::read_to_string(tmp.path().join("version-errors.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 1);
    let line: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    assert_eq!(line["project_id"], pid(&p1));
    assert!(line["error"].as_str().unwrap().contains("boom"), "{line}");
    assert!(line["at"].as_str().is_some());
    let text = s.diagnostics().unwrap();
    assert!(text.contains("== version-errors.jsonl ==") && text.contains("boom") && text.contains(&pid(&p1)), "{text}");
    other.execute_batch("DROP TRIGGER no_versions").unwrap();
    edit(&s, p2, "lại");
    assert_eq!(versions_of(tmp.path()), 1, "the next save writes the version again");
    assert_eq!(std::fs::read_to_string(tmp.path().join("version-errors.jsonl")).unwrap().lines().count(), 1);
}

#[test]
fn diagnostics_say_the_version_log_is_empty_when_nothing_failed() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    assert!(s.diagnostics().unwrap().ends_with("== version-errors.jsonl ==\n(empty)\n"));
}

#[test]
fn a_corrupt_version_blob_fails_the_restore_and_leaves_the_project_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p = edit(&s, project(&s), "sau");
    let id = pid(&p);
    let version = s.list_versions(&id).unwrap().remove(0)["id"].as_str().unwrap().to_owned();
    db(tmp.path()).execute("UPDATE project_versions SET data=?1", [vec![0xffu8; 16]]).unwrap();
    assert!(s.restore_version(&id, &version, 2).unwrap_err().starts_with("VERSION_CORRUPT"));
    assert_eq!(s.load_project(&id).unwrap(), p);
    assert_eq!(versions_of(tmp.path()), 1, "no before_restore row is left behind");
    assert_eq!(s.save_project(p).unwrap()["revision"], 3, "the project still saves");
}

#[test]
fn a_2000_segment_save_costs_little_with_or_without_a_version_write() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("Lớn").unwrap();
    p["segments"] = json!((0..2000).map(|i| seg(&format!("s{i}"), &format!("Đoạn số {i}: Xin chào các bạn, hôm nay trời đẹp lắm, chúng ta cùng đi dạo {}.", i * 7919))).collect::<Vec<_>>());
    p = s.save_project(p).unwrap();
    let time = |s: &Store, p: serde_json::Value| { let t = std::time::Instant::now(); let saved = s.save_project(p).unwrap(); (saved, t.elapsed().as_millis()) };
    let (p, with_version) = time(&s, p);
    let (_, without_version) = time(&s, p.clone());
    let (raw, bytes) = (serde_json::to_vec(&p).unwrap().len() as i64, count(tmp.path(), "SELECT bytes FROM project_versions"));
    // Written to the stderr handle directly so CI shows it for a passing test (U10).
    let _ = writeln!(std::io::stderr(), "U10: 2000 segments json={raw} B deflated={bytes} B ratio={:.3}; save with version {with_version} ms, without {without_version} ms", bytes as f64 / raw as f64);
    assert_eq!(versions_of(tmp.path()), 1);
    assert!(bytes < raw / 2, "{bytes} of {raw}");
    assert!(with_version < 5000 && without_version < 5000, "{with_version} / {without_version} ms");
}

#[test]
fn a_1_0_23_open_batch_still_updates_and_deletes_a_project_and_cascades_its_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let id;
    {
        let s = Store::open(tmp.path()).unwrap();
        let p = edit(&s, project(&s), "sau");
        id = pid(&p);
        assert_eq!(versions_of(tmp.path()), 1);
    }
    // 1.0.23 opens the file with its own batch: it knows nothing of the table, resets user_version to 1 and keeps foreign keys on.
    let old = db(tmp.path());
    old.execute_batch(V1_BATCH).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    let n = old.execute("UPDATE projects SET name=?1,revision=?2,updated_at=?3,data=?4 WHERE id=?5 AND revision=?6", rusqlite::params!["Mới", 3, "2026-11-25T00:00:00Z", "{}", id, 2]).unwrap();
    assert_eq!(n, 1);
    assert_eq!(old.execute("DELETE FROM projects WHERE id=?1", [&id]).unwrap(), 1);
    assert_eq!(old.query_row("SELECT count(*) FROM project_versions", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "the delete cascaded");
    drop(old);
    let s = Store::open(tmp.path()).unwrap();
    assert_eq!(db(tmp.path()).query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2, "the next 1.0.24 start sets it back");
    assert_eq!(s.list_projects().unwrap().len(), 0);
}

// ---- Review round: restore never prunes its own source, lost transactions, corrupt blobs, selection, log bound. ----

fn ids_of(s: &Store, project_id: &str, reason: &str) -> Vec<String> {
    s.list_versions(project_id).unwrap().iter().filter(|v| v["reason"] == reason).map(|v| v["id"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn restoring_the_oldest_of_thirty_versions_keeps_that_version() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    let id = pid(&p);
    for i in 0..30 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    assert_eq!(versions_of(tmp.path()), 30);
    let oldest = ids_of(&s, &id, "auto").last().unwrap().clone();
    let restored = s.restore_version(&id, &oldest, p["revision"].as_i64().unwrap()).unwrap();
    assert_eq!(restored["segments"][0]["text"], "Xin chào");
    assert!(ids_of(&s, &id, "auto").contains(&oldest), "the restored version was pruned by its own restore");
    assert_eq!(versions_of(tmp.path()), 30);
}

#[test]
fn restoring_the_oldest_of_five_before_restore_versions_keeps_it() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = edit(&s, project(&s), "v0");
    let id = pid(&p);
    let auto = ids_of(&s, &id, "auto")[0].clone();
    for _ in 0..5 {
        p = s.restore_version(&id, &auto, p["revision"].as_i64().unwrap()).unwrap();
    }
    let before = ids_of(&s, &id, "before_restore");
    assert_eq!(before.len(), 5);
    let oldest = before.last().unwrap().clone();
    s.restore_version(&id, &oldest, p["revision"].as_i64().unwrap()).unwrap();
    let after = ids_of(&s, &id, "before_restore");
    assert!(after.contains(&oldest), "the before_restore version was pruned by its own restore");
    assert_eq!(after.len(), 5);
}

#[test]
fn restoring_a_version_that_falls_outside_the_byte_cap_keeps_it() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    let id = pid(&p);
    for i in 0..3 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    db(tmp.path()).execute("UPDATE project_versions SET bytes=20*1024*1024", []).unwrap();
    let oldest = ids_of(&s, &id, "auto").last().unwrap().clone();
    s.restore_version(&id, &oldest, p["revision"].as_i64().unwrap()).unwrap();
    assert!(ids_of(&s, &id, "auto").contains(&oldest), "the restored version was dropped by the byte cap");
}

#[test]
fn a_failing_retention_after_a_good_insert_rolls_the_insert_back_too() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = project(&s);
    for i in 0..30 {
        p = edit(&s, p, &format!("v{i}"));
        age_versions(tmp.path());
    }
    db(tmp.path()).execute_batch("CREATE TRIGGER no_delete BEFORE DELETE ON project_versions BEGIN SELECT RAISE(ABORT,'nodel'); END;").unwrap();
    let saved = edit(&s, p, "x");
    assert_eq!(saved["segments"][0]["text"], "x");
    assert_eq!(versions_of(tmp.path()), 30, "the insert stayed although its retention failed");
    assert!(std::fs::read_to_string(tmp.path().join("version-errors.jsonl")).unwrap().contains("nodel"));
}

#[test]
fn the_newest_version_stays_even_when_it_alone_exceeds_the_byte_cap() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p = project(&s);
    db(tmp.path()).execute_batch("CREATE TRIGGER big AFTER INSERT ON project_versions BEGIN UPDATE project_versions SET bytes=40*1024*1024 WHERE id=NEW.id; END;").unwrap();
    edit(&s, p, "x");
    assert_eq!(versions_of(tmp.path()), 1);
}

#[test]
fn a_version_error_that_ends_the_transaction_fails_the_save_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p1 = project(&s);
    let other = db(tmp.path());
    other.execute_batch("CREATE TRIGGER rb BEFORE INSERT ON project_versions BEGIN SELECT RAISE(ROLLBACK,'rb'); END;").unwrap();
    let mut p = p1.clone();
    p["segments"][0]["text"] = json!("mới");
    assert!(s.save_project(p.clone()).is_err());
    assert_eq!(s.load_project(&pid(&p1)).unwrap(), p1, "the reported failure left the stored project as it was");
    other.execute_batch("DROP TRIGGER rb").unwrap();
    assert_eq!(s.save_project(p).unwrap()["revision"], 2, "the same save goes through once the version write works");
}

#[test]
fn a_version_that_is_not_a_project_object_fails_the_restore_as_corrupt_and_the_store_keeps_working() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p = edit(&s, project(&s), "sau");
    let id = pid(&p);
    let version = ids_of(&s, &id, "auto")[0].clone();
    db(tmp.path()).execute("UPDATE project_versions SET data=?1", [miniz_oxide::deflate::compress_to_vec(b"[1]", 6)]).unwrap();
    assert!(s.restore_version(&id, &version, 2).unwrap_err().starts_with("VERSION_CORRUPT"));
    assert_eq!(s.load_project(&id).unwrap(), p, "no panic poisoned the store");
    assert_eq!(versions_of(tmp.path()), 1);
}

#[test]
fn a_version_that_fails_the_project_checks_fails_the_restore_as_corrupt() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let p = edit(&s, project(&s), "sau");
    let id = pid(&p);
    let version = ids_of(&s, &id, "auto")[0].clone();
    db(tmp.path()).execute("UPDATE project_versions SET data=?1", [miniz_oxide::deflate::compress_to_vec(br#"{"segments":"nope","transcript":[]}"#, 6)]).unwrap();
    assert!(s.restore_version(&id, &version, 2).unwrap_err().starts_with("VERSION_CORRUPT"));
    assert_eq!(s.load_project(&id).unwrap(), p);
    assert_eq!(versions_of(tmp.path()), 1, "no before_restore row is left behind");
}

#[test]
fn restore_appends_unseen_takes_but_keeps_the_versions_own_selection_and_trim() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let mut p = s.create_project("P").unwrap();
    let id = pid(&p);
    p["segments"] = json!([seg("one", "chữ cũ")]);
    p = s.save_project(p).unwrap();
    p["segments"][0]["text"] = json!("chữ mới");
    s.save_project(p).unwrap();
    let version = ids_of(&s, &id, "auto")[0].clone();
    land_take(&s, &id, "one", "a1");
    let current = s.load_project(&id).unwrap();
    assert!(!current["segments"][0]["selected_take_id"].is_null(), "the finished job selected its take");
    let restored = s.restore_version(&id, &version, current["revision"].as_i64().unwrap()).unwrap();
    let g = &restored["segments"][0];
    assert_eq!(g["text"], "chữ cũ");
    assert_eq!(take_ids(&restored, 0), take_ids(&current, 0), "the take is kept in the list");
    assert!(g["selected_take_id"].is_null() && g["trim_start_ms"].is_null() && g["trim_end_ms"].is_null(), "no selection or trim is carried into the restored text: {g}");
}

#[test]
fn the_version_error_log_stops_growing_past_256_kib() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let log = tmp.path().join("version-errors.jsonl");
    std::fs::write(&log, "x".repeat(300 * 1024)).unwrap();
    let p = project(&s);
    db(tmp.path()).execute_batch("CREATE TRIGGER no_versions BEFORE INSERT ON project_versions BEGIN SELECT RAISE(ABORT,'boom'); END;").unwrap();
    assert_eq!(edit(&s, p, "vẫn lưu")["revision"], 2);
    assert_eq!(std::fs::metadata(&log).unwrap().len(), 300 * 1024, "no line appended to a log over the cap");
    assert!(s.diagnostics().unwrap().contains("== version-errors.jsonl =="));
}

#[test]
fn cancel_queued_cancels_every_waiting_job_and_no_other() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(tmp.path()).unwrap();
    let ids: Vec<String> = (0..5).map(|i| s.enqueue("tts", None, json!({"text":format!("{i}")})).unwrap()["id"].as_str().unwrap().to_owned()).collect();
    let done = s.claim_next().unwrap().unwrap()["id"].as_str().unwrap().to_owned();
    s.finish(&done, json!({})).unwrap();
    let running = s.claim_next().unwrap().unwrap()["id"].as_str().unwrap().to_owned();
    assert_eq!(s.cancel_queued().unwrap(), 3);
    for id in &ids {
        let want = if *id == done { "succeeded" } else if *id == running { "running" } else { "cancelled" };
        assert_eq!(s.job(id).unwrap()["status"], want);
    }
    assert!(s.claim_next().unwrap().is_none());
    assert_eq!(s.cancel_queued().unwrap(), 0);
}

#[test]
fn a_deleted_voice_takes_its_recordings_along_but_not_what_something_else_uses() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let file = |name: &str| {
        let p = t.path().join(name);
        std::fs::write(&p, name).unwrap();
        s.import_asset(&p).unwrap()
    };
    let there = |a: &serde_json::Value| std::path::Path::new(a["path"].as_str().unwrap()).is_file();
    let voice = |id: &str, a: &serde_json::Value| s.save_voice(json!({"id":id,"name":id,"kind":"reference","reference_asset_id":a["id"],"consent":true})).unwrap();
    let (mine, shared, source, clean) = (file("mine.m4a"), file("shared.m4a"), file("source.m4a"), file("clean.wav"));
    let (heard, second, twin) = (file("heard.m4a"), file("second.m4a"), file("twin.wav"));
    for (id, a) in [("one", &mine), ("two", &shared), ("three", &shared), ("four", &source), ("five", &heard)] {
        voice(id, a);
    }
    let sample = t.path().join("samples").join(format!("{}.wav", mine["id"].as_str().unwrap()));
    std::fs::create_dir_all(sample.parent().unwrap()).unwrap();
    std::fs::write(&sample, "made of it").unwrap();
    let enrolled = sample.with_file_name(vang::store::enrolled_name(mine["id"].as_str().unwrap()));
    std::fs::write(&enrolled, "worked out from it").unwrap();
    let mut p = s.create_project("P").unwrap();
    p["source_asset_id"] = source["id"].clone();
    s.save_project(p).unwrap();

    let job = s.enqueue("clone_preview", None, json!({"asset_id": mine["id"]})).unwrap();
    assert_eq!(s.delete_voice("one").unwrap_err(), "VOICE_BUSY");
    s.claim_next().unwrap().unwrap();
    s.finish(job["id"].as_str().unwrap(), json!({"asset_id": clean["id"], "path": clean["path"]})).unwrap();
    s.delete_voice("one").unwrap();
    assert!(!there(&mine) && !sample.exists() && !enrolled.exists() && !there(&clean), "the recording, what was made of it and its cleaned preview are gone");
    assert!(s.asset(mine["id"].as_str().unwrap()).is_err());
    assert!(s.list_jobs().unwrap().is_empty());

    s.delete_voice("two").unwrap();
    assert!(there(&shared), "another voice reads from it");
    s.delete_voice("three").unwrap();
    assert!(!there(&shared));
    let of_source = vang::store::enrolled_name(source["id"].as_str().unwrap());
    std::fs::write(enrolled.with_file_name(&of_source), "worked out from it").unwrap();
    s.delete_voice("four").unwrap();
    assert!(there(&source), "a transcript was made from it");
    assert!(!enrolled.with_file_name(of_source).exists(), "only a voice reads from this");

    // Every recording of a voice goes, except one that only a transcription still names and a preview that is another recording's too.
    s.save_voice(json!({"id":"six","name":"six","kind":"reference","reference_asset_id":second["id"],"more_asset_ids":[heard["id"]],"consent":true})).unwrap();
    let stt = s.enqueue("stt", None, json!({"asset_id": heard["id"], "model_id": "whisper-small"})).unwrap();
    for (kind, a) in [("stt", &heard), ("clone_preview", &second), ("clone_preview", &heard)] {
        let job = if kind == "stt" { stt.clone() } else { s.enqueue(kind, None, json!({"asset_id": a["id"]})).unwrap() };
        s.claim_next().unwrap().unwrap();
        s.finish(job["id"].as_str().unwrap(), json!({"asset_id": twin["id"], "path": twin["path"]})).unwrap();
    }
    s.delete_voice("five").unwrap();
    assert!(there(&heard), "the sixth voice has it too");
    s.delete_voice("six").unwrap();
    assert!(!there(&second) && there(&heard), "the transcription can be run again");
    assert!(there(&twin), "the preview of the recording that stays is the same file");
    assert!(s.list_voices().unwrap().is_empty());
    assert_eq!(s.delete_voice("four").unwrap_err(), "VOICE_NOT_FOUND");
}

#[test]
fn a_start_removes_the_converted_samples_no_voice_reads_from() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let asset = |name: &str| {
        let p = t.path().join(name);
        std::fs::write(&p, name).unwrap();
        s.import_asset(&p).unwrap()["id"].as_str().unwrap().to_owned()
    };
    let (first, second, tried) = (asset("1.m4a"), asset("2.m4a"), asset("3.m4a"));
    s.sweep_samples().unwrap(); // no folder yet
    std::fs::create_dir_all(t.path().join("samples")).unwrap();
    let wav = |id: &str| t.path().join("samples").join(format!("{id}.wav"));
    let half = t.path().join("samples").join("half.part");
    let enrolled = |id: &str| t.path().join("samples").join(vang::store::enrolled_name(id));
    let older = t.path().join("samples").join(format!("{first}.0.0.1.voice"));
    for p in [wav(&first), wav(&second), wav(&tried), half.clone(), enrolled(&first), enrolled(&tried), older.clone()] {
        std::fs::write(p, "x").unwrap();
    }
    s.save_voice(json!({"id":"v","name":"v","kind":"reference","reference_asset_id":first,"more_asset_ids":[second],"consent":true})).unwrap();
    s.sweep_samples().unwrap();
    assert!(wav(&first).is_file() && wav(&second).is_file() && enrolled(&first).is_file());
    assert!(!wav(&tried).exists() && !half.exists() && !enrolled(&tried).exists());
    assert!(!older.exists(), "another version of the app worked it out");
}

#[test]
fn the_voice_made_last_is_listed_first_whatever_its_id_and_name() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let save = |id: &str, name: &str| s.save_voice(json!({"id":id,"name":name,"kind":"preset"})).unwrap();
    for id in ["b", "c", "a"] {
        save(id, id);
    }
    save("b", "renamed");
    s.delete_voice("c").unwrap();
    save("d", "d");
    let ids: Vec<_> = s.list_voices().unwrap().iter().map(|v| v["id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(ids, ["d", "a", "b"]);
}

#[test]
fn a_voice_takes_one_to_twenty_recordings_that_are_all_there() {
    let tmp = tempfile::tempdir().unwrap();
    let s = Store::open(&tmp.path().join("data")).unwrap();
    let asset = |name: &str| {
        let f = tmp.path().join(name);
        std::fs::write(&f, name).unwrap();
        s.import_asset(&f).unwrap()
    };
    let all: Vec<Value> = (0..21).map(|i| asset(&format!("{i}.wav"))).collect();
    let voice = |more: Value| json!({"id":"v","name":"Mẹ","kind":"reference","reference_asset_id":all[0]["id"],"more_asset_ids":more,"consent":true});
    let ids = |r: std::ops::Range<usize>| json!(all[r].iter().map(|a| a["id"].clone()).collect::<Vec<_>>());
    // One recording is stored exactly as before the field existed.
    for none in [json!(null), json!([])] {
        assert_eq!(s.save_voice(voice(none)).unwrap(), json!({"id":"v","name":"Mẹ","kind":"reference","reference_asset_id":all[0]["id"],"consent":true}));
    }
    let film = asset("phim.mp4");
    assert!(s.save_voice(voice(json!([film["id"]]))).is_ok(), "the sound of a video is a recording too");
    assert_eq!(s.save_voice(voice(ids(1..20))).unwrap()["more_asset_ids"], ids(1..20));
    let cover = s.keep_cover(b"jpeg", "bia.jpg").unwrap();
    std::fs::remove_file(all[20]["path"].as_str().unwrap()).unwrap();
    for (more, why) in [
        (ids(1..21), "INVALID_VOICE: too many recordings"),
        (ids(0..2), "INVALID_VOICE: the same recording twice"),
        (json!("x"), "INVALID_VOICE: more_asset_ids"),
        (json!([1]), "INVALID_VOICE: more_asset_ids"),
        (json!([cover["id"]]), "INVALID_VOICE: a recording is not audio"),
        (json!(["nobody"]), "ASSET_NOT_FOUND"),
        (ids(20..21), "ASSET_NOT_FOUND"),
    ] {
        assert_eq!(s.save_voice(voice(more)).unwrap_err(), why);
    }
    let mut unagreed = voice(ids(1..3));
    unagreed["consent"] = json!(false);
    assert_eq!(s.save_voice(unagreed).unwrap_err(), "VOICE_CONSENT_REQUIRED");
    assert_eq!(s.list_voices().unwrap()[0]["more_asset_ids"], ids(1..20), "a refused voice changes nothing");
}

#[test]
fn what_was_made_of_the_recordings_stays_with_the_voice_until_one_of_them_is_taken_out() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let ids: Vec<Value> = (0..4)
        .map(|i| {
            let p = t.path().join(format!("{i}.wav"));
            std::fs::write(&p, p.to_str().unwrap()).unwrap();
            s.import_asset(&p).unwrap()["id"].clone()
        })
        .collect();
    let save = |lead: usize, more: &[usize], name: &str| s.save_voice(json!({"id":"v","name":name,"kind":"reference","reference_asset_id":ids[lead],"more_asset_ids":more.iter().map(|&i| &ids[i]).collect::<Vec<_>>(),"consent":true,"fitted":{"from":[ids[lead]],"data":"00".repeat(40)}})).unwrap();
    let (pack, samples, made) = (t.path().join("pack"), t.path().join("samples"), t.path().join("made.voice"));
    std::fs::create_dir(&pack).unwrap();
    std::fs::write(pack.join("installed.json"), "pack 1").unwrap();
    let body = [7u8; 40];
    std::fs::write(&made, [&Sha256::new().chain_update("pack 1").chain_update(body).finalize()[..], &body].concat()).unwrap();
    let file = || vang::fitted::file(&samples, &pack, &s.list_voices().unwrap()[0]);

    assert!(save(0, &[1, 2], "Mẹ")["fitted"].is_null(), "only a job makes one");
    assert!(file().is_none());
    let rows = json!([{"id":ids[0],"used":true,"why":null},{"id":ids[1],"used":true,"why":null},{"id":ids[2],"used":false,"why":"other"}]);
    let fitted = vang::fitted::record(&made, &rows).unwrap();
    s.set_fitted("v", fitted.clone()).unwrap();
    let path = file().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), std::fs::read(&made).unwrap());
    // a start keeps it, a deleted or damaged file is written again
    s.sweep_samples().unwrap();
    assert!(path.is_file());
    std::fs::write(&path, "x").unwrap();
    assert_eq!(std::fs::read(file().unwrap()).unwrap(), std::fs::read(&made).unwrap());

    // a new name from a window that does not know of it, another recording in front, one more, and one that was not used taken out
    assert_eq!(save(0, &[1, 2], "Mẹ tôi")["fitted"], fitted);
    let fewer = save(1, &[0, 3], "Mẹ")["fitted"].clone();
    assert_eq!((&fewer["data"], &fewer["from"]), (&fitted["data"], &fitted["from"]));
    assert_eq!(fewer["recordings"].as_array().unwrap().len(), 2, "nothing names the one that is gone");
    // another model pack makes other numbers
    std::fs::write(pack.join("installed.json"), "pack 2").unwrap();
    assert!(file().is_none());
    std::fs::write(pack.join("installed.json"), "pack 1").unwrap();
    // one it comes from taken out: that may have been somebody else
    assert!(save(0, &[3], "Mẹ")["fitted"].is_null());
    assert!(file().is_none() && !path.exists(), "and nothing of it stays");
    assert!(s.set_fitted("v", fitted.clone()).unwrap_err().starts_with("VOICE_CHANGED"));
    assert_eq!(s.set_fitted("nobody", fitted.clone()).unwrap_err(), "VOICE_NOT_FOUND");
    assert!(vang::fitted::record(&t.path().join("0.wav"), &json!([{"used":true}])).is_err());

    // a recording taken out goes, as it would with the voice, but not while something reads from it
    let there = |i: usize| s.asset(ids[i].as_str().unwrap()).is_ok_and(|a| std::path::Path::new(a["path"].as_str().unwrap()).is_file());
    assert!(!there(1) && !there(2), "taken out above");
    let job = s.enqueue("clone_preview", None, json!({"asset_id": ids[3]})).unwrap();
    assert_eq!(s.save_voice(json!({"id":"v","name":"Mẹ","kind":"reference","reference_asset_id":ids[0],"consent":true})).unwrap_err(), "VOICE_BUSY");
    s.cancel(job["id"].as_str().unwrap()).unwrap();
    let job = s.enqueue("voice_fit", None, json!({"voice_id":"v","name":"Mẹ"})).unwrap();
    assert_eq!(s.save_voice(json!({"id":"v","name":"Mẹ","kind":"reference","reference_asset_id":ids[0],"consent":true})).unwrap_err(), "VOICE_BUSY");
    s.cancel(job["id"].as_str().unwrap()).unwrap();
    save(0, &[], "Mẹ");
    assert!(there(0) && !there(3));

    let rows = json!([{"id":ids[0],"used":true,"why":null}]);
    s.set_fitted("v", vang::fitted::record(&made, &rows).unwrap()).unwrap();
    let path = file().unwrap();
    // made again, with another result
    std::fs::write(&made, [&Sha256::new().chain_update("pack 1").chain_update([8u8; 40]).finalize()[..], &[8u8; 40]].concat()).unwrap();
    s.set_fitted("v", vang::fitted::record(&made, &rows).unwrap()).unwrap();
    assert!(!path.exists(), "the one before leaves nothing");
    let path = file().unwrap();
    s.delete_voice("v").unwrap();
    assert!(!path.exists(), "a deleted voice leaves nothing to read with");
}

#[test]
fn a_saved_voice_is_made_of_its_recordings_once_and_again_only_when_they_change() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let ids: Vec<Value> = (0..7)
        .map(|i| {
            let p = t.path().join(format!("{i}.wav"));
            std::fs::write(&p, p.to_str().unwrap()).unwrap();
            s.import_asset(&p).unwrap()["id"].clone()
        })
        .collect();
    let voice = |name: &str, of: &[usize]| {
        let more: Vec<_> = of[1..].iter().map(|&i| ids[i].clone()).collect();
        json!({"id":"v-1","name":name,"kind":"reference","reference_asset_id":ids[of[0]],"more_asset_ids":more,"consent":true})
    };
    let save = |name: &str, of: &[usize]| s.save_voice_to_make(voice(name, of)).unwrap();
    // the states of its jobs, the oldest first
    let jobs = || {
        let mut all: Vec<Value> = s.list_jobs().unwrap().into_iter().filter(|j| j["kind"] == "voice_fit").collect();
        all.reverse();
        all.iter().map(|j| j["status"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    let due = || s.list_voices().unwrap()[0]["fit_due"] == true;
    let pack = s.models.join("vieneu-v3");

    // without the voice pack it waits, also through a new name, and is made once the pack is there
    save("Mẹ", &[0]);
    s.make_due().unwrap();
    save("Má", &[0]);
    assert!(due() && jobs().is_empty());
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("installed.json"), "pack 1").unwrap();
    s.make_due().unwrap();
    s.make_due().unwrap();
    assert!(!due());
    assert_eq!(jobs(), ["queued"]);
    assert_eq!(s.list_jobs().unwrap()[0]["payload"], json!({"voice_id":"v-1","name":"Má"}));

    // a new name or the same recordings in another order leave the job, more recordings take its place, running or not
    save("Mẹ", &[0]);
    assert_eq!(jobs(), ["queued"]);
    save("Mẹ", &[0, 1, 2]);
    assert_eq!(jobs(), ["cancelled", "queued"]);
    save("Mẹ", &[1, 2, 0]);
    assert_eq!(jobs(), ["cancelled", "queued"]);
    s.claim_next().unwrap().unwrap();
    save("Mẹ", &[1, 2, 0, 3]);
    assert_eq!(jobs(), ["cancelled", "cancelled", "queued"]);
    // one a job still listens to can be taken out
    s.claim_next().unwrap().unwrap();
    save("Mẹ", &[1, 2, 0]);
    assert_eq!(jobs(), ["cancelled", "cancelled", "cancelled", "queued"]);

    // made: only what the made voice does not know starts another
    let made = |seal: &str, file: &str| {
        let p = t.path().join(file);
        let body = [7u8; 40];
        std::fs::write(&p, [&Sha256::new().chain_update(seal).chain_update(body).finalize()[..], &body].concat()).unwrap();
        let row = |i: usize, used: bool| json!({"id":ids[i],"used":used,"why":if used {Value::Null} else {json!("other")}});
        vang::fitted::record(&p, &json!([row(0, true), row(1, true), row(2, false)])).unwrap()
    };
    let end = || s.finish(s.claim_next().unwrap().unwrap()["id"].as_str().unwrap(), json!({})).unwrap();
    end();
    s.set_fitted("v-1", made("pack 1", "a")).unwrap();
    save("Bà", &[0, 1, 2]);
    save("Bà", &[1, 0]);
    s.make_due().unwrap();
    assert_eq!(jobs().last().unwrap(), "succeeded", "a new name, and one taken out it was not made of");
    save("Bà", &[1, 0, 4]);
    assert_eq!(jobs().last().unwrap(), "queued");
    end();

    // made with a pack that was replaced: it would be read from one recording without a word
    save("Bà", &[1, 0]);
    s.set_fitted("v-1", made("pack 0", "b")).unwrap();
    s.make_due().unwrap();
    s.make_due().unwrap();
    assert_eq!((jobs().len(), jobs().last().unwrap().as_str()), (6, "queued"));
    assert!(s.list_voices().unwrap()[0]["fitted"].is_null());

    // asked for by hand it takes the place of the one that waits; a voice can be deleted while it is made
    s.enqueue("voice_fit", None, json!({"voice_id":"another"})).unwrap();
    s.enqueue("voice_fit", None, json!({"voice_id":"v-1"})).unwrap();
    assert_eq!(jobs()[5..], ["cancelled", "queued", "queued"]);
    s.delete_voice("v-1").unwrap();
    assert_eq!(jobs()[5..], ["cancelled", "queued", "cancelled"], "that of another voice goes on");

    // what the command line copies for one reading is not made
    s.save_voice(voice("Bà", &[5])).unwrap();
    assert_eq!(jobs().len(), 8);
    assert!(!due());
    // a voice that is refused ends nothing
    save("Bà", &[5, 6]);
    let mut refused = voice("Bà", &[5]);
    refused["consent"] = json!(false);
    assert_eq!(s.save_voice_to_make(refused).unwrap_err(), "VOICE_CONSENT_REQUIRED");
    s.enqueue("clone_preview", None, json!({"asset_id": ids[6]})).unwrap();
    assert_eq!(s.save_voice_to_make(voice("Bà", &[5])).unwrap_err(), "VOICE_BUSY");
    assert_eq!(jobs().last().unwrap(), "queued");
}

#[test]
fn the_making_of_a_voice_gives_way_three_times_and_goes_on_after_a_restart() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let add = |kind: &str, voice: Value| {
        s.enqueue(kind, None, json!({"voice_id":voice,"text":"x"})).unwrap()["id"].as_str().unwrap().to_string()
    };
    let claim = || s.claim_next().unwrap().map(|j| j["id"].as_str().unwrap().to_string());
    let fit = add("voice_fit", json!("v-1"));
    assert_eq!(claim().as_ref(), Some(&fit));
    let long = add("separate", Value::Null);
    assert!(!s.give_way(&fit).unwrap(), "a long separation is no reason to stop");
    for round in 1..=3 {
        let other = add(["tts", "stt", "tts"][round - 1], if round == 1 { Value::Null } else { json!("v-2") });
        assert!(s.give_way(&fit).unwrap());
        assert!(!s.give_way(&fit).unwrap(), "it does not run");
        assert_eq!(s.job(&fit).unwrap()["gave_way"], round);
        assert_eq!(claim(), Some(other.clone()));
        s.finish(&other, json!({})).unwrap();
        assert_eq!(claim().as_ref(), Some(&fit));
    }
    // enough: it runs to its end, and what comes now does not overtake it either
    add("tts", json!("v-2"));
    let mine = add("tts", json!("v-1"));
    assert!(!s.give_way(&fit).unwrap());
    drop(s);
    let s = Store::open(t.path()).unwrap();
    assert_eq!((&s.job(&fit).unwrap()["status"], &s.job(&fit).unwrap()["error"]), (&json!("queued"), &Value::Null));
    assert_eq!(s.claim_next().unwrap().unwrap()["id"], json!(fit));
    s.fail(&fit, "x").unwrap();
    assert_eq!(s.claim_next().unwrap().unwrap()["payload"]["voice_id"], "v-2");
    assert_eq!(s.claim_next().unwrap().unwrap()["id"], json!(mine), "without it the reading goes on");
    assert_eq!(s.claim_next().unwrap().unwrap()["id"], json!(long));
}

#[test]
fn a_voice_that_a_reading_waits_for_is_made_in_the_place_of_that_reading() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let add = |kind: &str, voice: &str| {
        s.enqueue(kind, None, json!({"voice_id":voice,"text":"x"})).unwrap()["id"].as_str().unwrap().to_string()
    };
    let claim = || s.claim_next().unwrap().map(|j| j["id"].as_str().unwrap().to_string()).unwrap();
    let done = |id: &str| s.finish(id, json!({})).unwrap();
    let fit = add("voice_fit", "v-1");
    add("separate", "");
    let older = add("tts", "v-2");
    let mine = add("tts", "v-1");
    // one more job after each that ran: none of them goes before the two
    add("tts", "v-2");
    assert_eq!(claim(), older, "what was asked for before the reading goes first");
    done(&older);
    add("stt", "");
    assert_eq!(claim(), fit);
    assert!(!s.give_way(&fit).unwrap(), "nor does one of them stop it");
    let preview = add("clone_preview", "");
    assert!(s.give_way(&fit).unwrap(), "a preview is for somebody who stands there");
    assert_eq!(claim(), preview);
    done(&preview);
    assert_eq!(claim(), fit);
    s.fail(&fit, "x").unwrap();
    assert_eq!(claim(), mine);

    // running already when the reading comes: it stops for what is older than the reading, and for nothing later
    let fit = add("voice_fit", "v-3");
    while claim() != fit {}
    let before = add("tts", "v-2");
    add("tts", "v-3");
    add("tts", "v-2");
    assert!(s.give_way(&fit).unwrap());
    assert_eq!(claim(), before);
    done(&before);
    assert_eq!(claim(), fit);
    assert!(!s.give_way(&fit).unwrap());
}

#[test]
fn a_reading_waits_for_a_voice_in_the_queue_but_not_for_one_whose_end_could_not_be_written_down() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let job = |kind: &str| s.enqueue(kind, None, json!({"voice_id":"v-1","text":"x"})).unwrap()["id"].clone();
    let fit = job("voice_fit");
    let first = job("tts");
    let second = job("tts");
    assert!(s.claim_queued("tts", 9, false).unwrap().is_empty(), "nor does it join a batch");
    assert_eq!(s.claim_next().unwrap().unwrap()["id"], fit);
    // the disk was full: the job still says that it runs, and the queue goes on to the next one
    assert_eq!(s.claim_next().unwrap().unwrap()["id"], first);
    assert_eq!(s.claim_queued("tts", 9, false).unwrap()[0]["id"], second);
}

#[test]
fn trying_the_making_of_a_voice_again_takes_the_place_of_any_other_and_counts_anew() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let add = |kind: &str, voice: &str| {
        s.enqueue(kind, None, json!({"voice_id":voice,"text":"x"})).unwrap()["id"].as_str().unwrap().to_string()
    };
    let claim = || s.claim_next().unwrap().map(|j| j["id"].as_str().unwrap().to_string());
    let status = |id: &str| s.job(id).unwrap()["status"].as_str().unwrap().to_string();
    let (first, of_another) = (add("voice_fit", "v-1"), add("voice_fit", "v-2"));
    let second = add("voice_fit", "v-1");
    assert_eq!((status(&first).as_str(), status(&second).as_str()), ("cancelled", "queued"));
    s.retry(&first).unwrap();
    assert_eq!(
        (status(&first).as_str(), status(&second).as_str(), status(&of_another).as_str()),
        ("queued", "cancelled", "queued")
    );
    assert_eq!(claim(), Some(of_another), "it is at the end of the queue");
    assert_eq!(claim().as_ref(), Some(&first));
    for _ in 0..3 {
        let other = add("tts", "v-3");
        assert!(s.give_way(&first).unwrap());
        assert_eq!(claim(), Some(other));
        assert_eq!(claim().as_ref(), Some(&first));
    }
    s.fail(&first, "x").unwrap();
    let waiting = add("tts", "v-3");
    s.retry(&first).unwrap();
    assert_eq!(claim(), Some(waiting), "it gives way again");
    assert_eq!(claim().as_ref(), Some(&first));
    add("tts", "v-3");
    assert!(s.give_way(&first).unwrap());
}

#[test]
fn a_voice_an_older_version_could_not_make_is_made_after_all() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let pack = s.models.join("vieneu-v3");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("installed.json"), "pack").unwrap();
    let p = t.path().join("a.wav");
    std::fs::write(&p, "a").unwrap();
    let a = s.import_asset(&p).unwrap()["id"].clone();
    s.save_voice_to_make(json!({"id":"v-1","name":"Mẹ","kind":"reference","reference_asset_id":a,"consent":true})).unwrap();
    let end = |error: &str| s.fail(s.claim_next().unwrap().unwrap()["id"].as_str().unwrap(), error).unwrap();
    let waiting = || s.list_jobs().unwrap().iter().filter(|j| j["status"] == "queued").count();
    end("INVALID_JOB_KIND");
    assert_eq!(waiting(), 0);
    s.make_due().unwrap();
    s.make_due().unwrap();
    assert_eq!(waiting(), 1);
    end("INVALID_AUDIO: x");
    s.make_due().unwrap();
    assert_eq!(waiting(), 0, "one that failed by itself is not begun again at each start");
}

#[test]
fn a_take_read_from_a_recording_does_not_keep_that_recording_when_the_voice_is_deleted() {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open(t.path()).unwrap();
    let p = t.path().join("me.wav");
    std::fs::write(&p, "my voice").unwrap();
    let asset = s.import_asset(&p).unwrap();
    let id = asset["id"].as_str().unwrap();
    s.save_voice(json!({"id":"v-1","name":"Me","kind":"reference","reference_asset_id":id,"consent":true})).unwrap();
    let project = s.create_project("P").unwrap();
    let pid = project["id"].as_str().unwrap();
    let mut edited = project.clone();
    edited["segments"] = json!([{"id":"s1","text":"x","takes":[],"selected_take_id":null}]);
    s.save_project(edited).unwrap();
    let job = s.enqueue("tts", Some(pid), json!({"segment_id":"s1","text":"x","voice_id":"v-1"})).unwrap();
    s.claim_next().unwrap().unwrap();
    let done = s.finish(job["id"].as_str().unwrap(), json!({"asset_id":"take","path":"take.wav","duration_ms":10,"voice_state":id})).unwrap();
    assert_eq!(done["result"]["voice_state"], id, "the page compares it with the voice");
    let take = s.load_project(pid).unwrap()["segments"][0]["takes"][0].clone();
    assert_eq!((&take["asset_id"], &take["voice_state"]), (&json!("take"), &Value::Null));
    let file = std::path::PathBuf::from(asset["path"].as_str().unwrap());
    assert!(file.is_file());
    s.delete_voice("v-1").unwrap();
    assert!(!file.exists(), "the recording is deleted with the voice");
    assert_eq!(s.asset(id).unwrap_err(), "ASSET_NOT_FOUND");
}
