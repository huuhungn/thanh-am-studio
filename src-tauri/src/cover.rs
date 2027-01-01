//! The cover and the author of an audiobook. Both come from a file somebody else may have made (a picture, an EPUB, a PDF), so neither is
//! trusted: FFmpeg gets the bytes of the picture, never a path, and what it makes of them is the only thing that is kept and shown.
use crate::{runtime::Job, store::Result};
use std::{io::{Read, Write}, path::Path, process::{Command, Stdio}, time::{Duration, Instant}};

const INVALID: &str = "INVALID_COVER";
/// Bytes of a picture file, far above any real cover.
const MAX_BYTES: u64 = 50_000_000;
/// What decoding one picture may take: a small file can unpack to any size.
const MEMORY: usize = 2 << 30;
const TIME: Duration = Duration::from_secs(30);
/// The longest side a cover keeps, in pixels: as much as a player shows.
const SIDE: u32 = 1400;
/// UTF-8 bytes of an author, as of the titles.
pub const MAX_AUTHOR: usize = 512;

/// The picture file at `path` as the JPEG a cover is stored as.
pub fn read(path: &Path, ffmpeg: Option<&Path>) -> Result<Vec<u8>> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) {
        return Err(INVALID.into());
    }
    jpeg(std::fs::read(path).map_err(|_| INVALID)?, ffmpeg)
}

/// A JPEG or PNG picture as a plain JPEG: at most `SIDE` pixels long, upright, its clear parts white. What the bytes are
/// decides, not a name; a picture that is cut off or has more than some 100 million pixels is `INVALID_COVER`.
pub fn jpeg(picture: Vec<u8>, ffmpeg: Option<&Path>) -> Result<Vec<u8>> {
    let format = match picture.as_slice() {
        p if p.len() as u64 > MAX_BYTES => return Err(INVALID.into()),
        [0xFF, 0xD8, 0xFF, ..] => "jpeg_pipe",
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => "png_pipe",
        _ => return Err(INVALID.into()),
    };
    let filters = format!(
        "scale=w='min({SIDE},iw)':h='min({SIDE},ih)':force_original_aspect_ratio=decrease:flags=area,format=gbrap,split[a][b];\
         [a]drawbox=c=white:replace=1:t=fill[w];[w][b]overlay=format=gbrp,format=yuvj420p"
    );
    let mut command = Command::new(ffmpeg.ok_or("RUNTIME_MISSING: FFmpeg")?);
    command.args(["-nostdin", "-hide_banner", "-v", "error", "-protocol_whitelist", "pipe", "-threads", "1", "-max_pixels", "110000000", "-err_detect", "explode", "-f", format, "-i", "pipe:0"]);
    command.args(["-frames:v", "1", "-an", "-vf", &filters, "-c:v", "mjpeg", "-q:v", "3", "-f", "mjpeg", "pipe:1"]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("RUNTIME_MISSING: FFmpeg: {e}"))?;
    let job = Job::new(MEMORY);
    job.adopt(&child);
    let (input, output) = (child.stdin.take(), child.stdout.take());
    // FFmpeg may stop before it has read everything, so an error here says nothing
    std::thread::spawn(move || input.map(|mut i| i.write_all(&picture)));
    let made = std::thread::spawn(move || { let mut b = Vec::new(); output?.take(MAX_BYTES).read_to_end(&mut b).ok().map(|_| b) });
    let start = Instant::now();
    let done = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status.success();
        }
        if start.elapsed() > TIME {
            job.kill();
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    made.join().ok().flatten().filter(|b| done && b.starts_with(&[0xFF, 0xD8])).ok_or_else(|| INVALID.into())
}

/// A name as it is shown and written into a file: on one line, without control characters and no longer than `MAX_AUTHOR`.
/// None when nothing is left.
pub fn author(name: &str) -> Option<String> {
    let name = name.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut end = name.len().min(MAX_AUTHOR);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let name = name[..end].trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

/// The author or title a file names, unless that is only what programs write for "nobody".
pub fn credited(name: &str) -> Option<String> {
    author(name).filter(|n| !n.eq_ignore_ascii_case("unknown"))
}
