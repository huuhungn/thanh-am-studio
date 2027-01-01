//! The exit and terminal-event contract at the process level: exactly one terminal event, `result` then exit 0, `error` then exit 1,
//! nothing after it, whatever the request. The kept reader (`serve`) gives one terminal event per request and goes on.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

fn run(input: &[u8]) -> (i32, Vec<Value>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_vang-worker"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let mut text = String::new();
    child.stdout.take().unwrap().read_to_string(&mut text).unwrap();
    let code = child.wait().unwrap().code().unwrap();
    (code, text.lines().map(|l| serde_json::from_str(l).unwrap()).collect())
}

fn terminal(events: &[Value]) -> usize {
    events.iter().filter(|e| e["event"] == "result" || e["event"] == "error").count()
}

#[test]
fn a_result_is_the_last_event_and_exit_is_zero() {
    let (code, events) = run(b"{\"protocol\":1,\"id\":\"h\",\"operation\":\"health\",\"payload\":{}}\n");
    assert_eq!(code, 0);
    assert_eq!((terminal(&events), events.last().unwrap()["event"].as_str()), (1, Some("result")));
    assert_eq!(events.last().unwrap()["result"]["engine"], "rust");
}

#[test]
fn an_error_is_the_last_event_and_exit_is_one() {
    for input in
        [&b""[..], b"not json\n", b"[]\n", b"{\"protocol\":1,\"id\":\"x\",\"operation\":\"nope\",\"payload\":{}}\n"]
    {
        let (code, events) = run(input);
        assert_eq!(code, 1, "{input:?}");
        assert_eq!((terminal(&events), events.last().unwrap()["event"].as_str()), (1, Some("error")), "{input:?}");
    }
}

#[test]
fn an_operation_not_yet_ported_ends_with_a_worker_error_never_a_hang() {
    let (code, events) = run(b"{\"protocol\":1,\"id\":\"s\",\"operation\":\"stt\",\"payload\":{}}\n");
    assert_eq!(code, 1);
    assert_eq!(events.last().unwrap()["code"], "WORKER_ERROR");
}

/// A kept reader that ends after `idle` seconds without a request.
struct Kept(Child, ChildStdin, Receiver<Value>);

impl Kept {
    fn start(idle: &str) -> Kept {
        let mut command = Command::new(env!("CARGO_BIN_EXE_vang-worker"));
        command.args(["serve", idle]).env("VANG_TTS_SEED", "7");
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let (tx, rx) = channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            out.lines().map_while(Result::ok).all(|l| tx.send(serde_json::from_str(&l).unwrap()).is_ok())
        });
        let input = child.stdin.take().unwrap();
        Kept(child, input, rx)
    }

    fn send(&mut self, line: &str) {
        writeln!(self.1, "{line}").unwrap();
    }

    /// The next terminal event.
    fn end(&self) -> Value {
        loop {
            let e = self.2.recv_timeout(Duration::from_secs(120)).unwrap();
            if e["event"] == "result" || e["event"] == "error" {
                return e;
            }
        }
    }
}

#[test]
fn the_kept_reader_answers_one_request_after_another_and_ends_when_idle_or_left_alone() {
    let mut kept = Kept::start("2");
    for (line, id, event) in [
        (r#"{"protocol":1,"id":"a","operation":"health","payload":{}}"#, "a", "result"),
        ("not json", "unknown", "error"),
        (r#"{"protocol":1,"id":"b","operation":"warm","payload":{"model_path":"Z:/none"}}"#, "b", "error"),
        (r#"{"protocol":1,"id":"c","operation":"health","payload":{}}"#, "c", "result"),
    ] {
        kept.send(line);
        let end = kept.end();
        assert_eq!((end["id"].as_str(), end["event"].as_str()), (Some(id), Some(event)), "{line}");
    }
    assert_eq!(kept.0.wait().unwrap().code(), Some(0), "idle");

    let Kept(mut child, input, _events) = Kept::start("600");
    drop(input);
    assert_eq!(child.wait().unwrap().code(), Some(0), "the desktop is gone");
}

/// In a module of its own so that the parity run, which has the model and asks for the `tts::` tests, takes it along.
mod tts {
    use super::*;

    /// The kept reader gives the very audio a worker of its own gives, also after a reading that was called off in the middle, and what is
    /// heard while it reads is that audio too. Runs when `VANG_TTS_MODEL` names the vieneu-v3 folder and `VANG_PYTHON` the runtime's python.exe.
    #[test]
    fn a_kept_engine_reads_like_a_fresh_one() {
        let (Some(model), Some(python)) = (std::env::var("VANG_TTS_MODEL").ok(), std::env::var("VANG_PYTHON").ok())
        else {
            return;
        };
        // The worker reads models.json and onnxruntime.dll beside its exe, as scripts/stage-worker.ps1 lays them out.
        let here = Path::new(env!("CARGO_BIN_EXE_vang-worker")).parent().unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        std::fs::copy(repo.join("worker/models.json"), here.join("models.json")).unwrap();
        let ort = Path::new(&python).with_file_name("Lib").join("site-packages/onnxruntime/capi/onnxruntime.dll");
        std::fs::copy(ort, here.join("onnxruntime.dll")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let request = |id: &str, folder: &str, texts: &[&str]| {
            let item = |(i, t)| json!({"text": t, "output_name": format!("{i}.wav"), "aloud": id == "aloud"});
            let items: Vec<Value> = texts.iter().enumerate().map(item).collect();
            json!({"protocol": 1, "id": id, "operation": "tts", "output_dir": dir.path().join(folder),
            "payload": {"model_path": model, "items": items}})
            .to_string()
        };
        let texts = ["Xin chào các bạn.", "Hôm nay trời rất đẹp."];
        let long = "Việc đọc sách mỗi ngày giúp chúng ta hiểu thêm về thế giới, và cũng giúp ta bình tâm hơn.";

        let mut fresh = Kept::start("600");
        fresh.send(&request("fresh", "fresh", &texts));
        assert_eq!(fresh.end()["event"], "result");
        drop(fresh.1);

        let mut kept = Kept::start("600");
        kept.send(
            &json!({"protocol": 1, "id": "w", "operation": "warm", "payload": {"model_path": model}}).to_string(),
        );
        assert_eq!(kept.end()["event"], "result");
        kept.send(&request("long", "long", &[long, long, long]));
        std::thread::sleep(Duration::from_millis(300));
        kept.send("cancel");
        let end = kept.end();
        assert_eq!((end["id"].as_str(), end["code"].as_str()), (Some("long"), Some("CANCELLED")));
        for folder in ["one", "two"] {
            kept.send(&request(folder, folder, &texts));
            assert_eq!(kept.end()["event"], "result");
            for i in 0..texts.len() {
                let read = |f: &str| std::fs::read(dir.path().join(f).join(format!("{i}.wav"))).unwrap();
                assert!(read("fresh") == read(folder), "{folder} {i}");
            }
        }

        // The second has chunks with the pauses between them, a text that is heard only when it is done, a pause mark and silence at its end.
        let many = format!("Chương một.\n\n{long} {long} {long}\n\nHết rồi. [nghỉ 1s] Chào các bạn nhé. [nghỉ 0.5s]");
        kept.send(&request("aloud", "aloud", &[long, &many]));
        let samples = |path: &str| {
            let wav = std::fs::read(path).unwrap();
            let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            wav[data..].to_vec()
        };
        let (mut heard, mut whole) = ([Vec::new(), Vec::new()], [Vec::new(), Vec::new()]);
        loop {
            let e = kept.2.recv_timeout(Duration::from_secs(120)).unwrap();
            let i = e["index"].as_u64().unwrap_or(0) as usize;
            if let Some(bit) = e["sound"].as_str() {
                heard[i].extend(samples(bit));
            } else if let Some(path) = e["result"]["path"].as_str() {
                whole[i] = samples(path);
            } else if e["event"] == "result" {
                break;
            }
        }
        // A computer that reads slower than one listens gives the whole only.
        for (heard, whole) in heard.iter().zip(&whole) {
            assert!(!whole.is_empty() && (heard.is_empty() || heard == whole), "{} of {}", heard.len(), whole.len());
        }
    }
}
