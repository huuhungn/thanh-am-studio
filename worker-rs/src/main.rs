//! `vang-worker.exe`: the native worker. Reads one protocol-v1 request on stdin and writes JSON-lines events on stdout,
//! like `worker/main.py`. It serves `health`, `probe`, `render`, `download`, `tts`, `clone_preview`, `voice_match`, `voice_fit` and, built with
//! the STT engine, `stt` and the take checks of `tts`; the other operations arrive in later phases and, until then, never reach this
//! exe (the desktop does not route them here). `vang-worker serve <seconds>` is the kept reader: it answers one request after another
//! and keeps the speech engine between them.

#[cfg(feature = "ct2")]
mod ct2;
mod download;
mod error;
mod health;
mod hub;
mod media;
mod paths;
mod protocol;
mod pyfmt;
mod render;
mod video;
// Without the STT engine (feature `ct2`) the stt operation is not built and only the parity tests call into this module.
#[cfg_attr(not(feature = "ct2"), allow(dead_code))]
mod stt;
mod tts;

use error::{Result, WorkerError};
use protocol::{exit_now, run, Emitter, Request};
use serde_json::Value;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn serve(request: &Request, out: &Arc<Emitter>, kept: &RefCell<tts::Kept>) -> Result<Value> {
    let payload = &request.payload;
    match request.operation.as_str() {
        "health" => Ok(health::health()),
        "probe" => {
            let input = match payload.get("input_path") {
                Some(Value::String(s)) => s.as_str(),
                Some(_) => {
                    return Err(WorkerError::py("TypeError", "argument should be a str or an os.PathLike object"))
                }
                None => return Err(WorkerError::py("KeyError", "'input_path'")),
            };
            media::probe(input, payload.get("ffmpeg_path").and_then(Value::as_str))
        }
        "render" => {
            let emitter = out.clone();
            render::render(payload, &request.output_dir, &move |value, message| emitter.progress(value, message))
        }
        "download" => {
            let emitter = out.clone();
            download::download(
                payload,
                &request.models_dir,
                Arc::new(move |value, message| emitter.progress(value, message)),
            )
        }
        "warm" => kept.borrow_mut().warm(payload),
        "tts" => tts::tts(
            &mut kept.borrow_mut(),
            payload,
            &request.output_dir,
            &|value, message| out.progress(value, message),
            &|index, key, value| out.emit("item", serde_json::json!({"index": index, key: value})),
        ),
        "clone_preview" => {
            tts::clone_preview(payload, &request.output_dir, &|value, message| out.progress(value, message))
        }
        "voice_match" => tts::voice_match(payload, &|value, message| out.progress(value, message)),
        "voice_fit" => tts::voice_fit(payload, &request.output_dir, &|value, message| out.progress(value, message)),
        #[cfg(feature = "ct2")]
        "stt" => stt::stt(payload, &request.output_dir, &|value, message| out.progress(value, message)),
        other => {
            Err(WorkerError::py("NotImplementedError", format!("the Rust worker does not implement '{other}' yet")))
        }
    }
}

/// Whether the computer is about out of memory (at least 95 % in use), which the kept engine then gives back.
fn memory_is_short() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a plain query into a struct that carries its own size.
        unsafe { GlobalMemoryStatusEx(&mut m) != 0 && m.dwMemoryLoad >= 95 }
    }
    #[cfg(not(windows))]
    false
}

/// Whether reading the standard input now returns at once: something has come, it has been closed, or it is no pipe.
fn input_is_ready() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        let (mut waiting, none) = (0, std::ptr::null_mut());
        // SAFETY: a plain question about a handle this process keeps; the only thing written is the number of bytes waiting.
        unsafe {
            PeekNamedPipe(GetStdHandle(STD_INPUT_HANDLE), none, 0, none.cast(), &mut waiting, none.cast()) == 0
                || waiting > 0
        }
    }
    #[cfg(not(windows))]
    true
}

/// The kept reader: one request per line until stdin closes, `idle` has passed since the last one or memory runs short. A line `cancel`
/// calls off the request before it.
fn keep_serving(idle: Duration) -> ! {
    let out = Arc::new(Emitter::new(Box::new(std::io::stdout())));
    let (kept, mut last) = (RefCell::new(tts::Kept::default()), Instant::now());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (mut input, mut line) = (BufReader::new(std::io::stdin()), String::new());
        loop {
            // While a request is answered nothing waits in a read: Windows then keeps every other question about the standard input
            // waiting too, and the start-up of the speech libraries asks one.
            while input.buffer().is_empty() && protocol::busy() && !input_is_ready() {
                std::thread::sleep(Duration::from_millis(15));
            }
            line.clear();
            if !matches!(input.read_line(&mut line), Ok(1..))
                || protocol::arrived(&line) && tx.send(line.clone()).is_err()
            {
                break;
            }
        }
    });
    loop {
        match rx.recv_timeout(idle.min(Duration::from_secs(15))) {
            Ok(line) => {
                protocol::begin();
                run(&mut line.as_bytes(), &out, &|request, out| serve(request, out, &kept));
                protocol::done();
                last = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < idle && !memory_is_short() => {}
            Err(_) => exit_now(0),
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("serve") {
        keep_serving(Duration::from_secs(std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(0)));
    }
    if std::env::args().nth(1).as_deref() == Some("health") {
        // `vang-worker health`: the health result on stdout and the exit code, for the installer checks and the desktop.
        let result = health::health();
        println!("{result}");
        exit_now(if result["ready"] == true { 0 } else { 1 });
    }
    let out = Arc::new(Emitter::new(Box::new(std::io::stdout())));
    let stdin = std::io::stdin();
    let kept = RefCell::default();
    let code = run(&mut BufReader::new(stdin.lock()), &out, &|request, out| serve(request, out, &kept));
    exit_now(code);
}
