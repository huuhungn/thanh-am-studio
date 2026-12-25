use std::{io::{Cursor, Read}, path::Path};
use thanh_am_studio::{copy_new, save_over, write_new};

#[test]
fn copies_to_a_new_path_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("a.wav"), dir.path().join("001-P1.wav"));
    std::fs::write(&from, b"audio").unwrap();
    assert!(copy_new(&from, &to).unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), b"audio");
    std::fs::write(&from, b"other").unwrap();
    assert!(!copy_new(&from, &to).unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), b"audio");
}

#[test]
fn a_missing_source_is_an_error_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("x.wav");
    assert!(copy_new(&dir.path().join("missing.wav"), &to).is_err());
    assert!(!to.exists());
}

#[test]
fn a_failed_copy_leaves_no_file_so_a_retry_is_not_skipped() {
    let dir = tempfile::tempdir().unwrap();
    // A directory cannot be read as a file: opening fails on Windows, reading fails after the destination exists on Unix.
    let (bad, to) = (dir.path().join("folder"), dir.path().join("001-P1.wav"));
    std::fs::create_dir(&bad).unwrap();
    assert!(copy_new(&bad, &to).is_err());
    assert!(!to.exists());
    let good = dir.path().join("a.wav");
    std::fs::write(&good, b"audio").unwrap();
    assert!(copy_new(&good, &to).unwrap());
}

#[test]
fn saving_over_a_file_replaces_it_only_when_the_new_one_is_complete() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("Phụ đề.srt");
    let names = || std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
    save_over(&to, |f| std::fs::write(f, "old")).unwrap();
    assert_eq!((std::fs::read(&to).unwrap(), names().len()), (b"old".to_vec(), 1));
    let full = |f: &Path| std::fs::write(f, "ne").and_then(|()| Err(std::io::Error::other("disk full")));
    assert!(save_over(&to, full).is_err());
    assert_eq!((std::fs::read(&to).unwrap(), names().len()), (b"old".to_vec(), 1), "the old file stays and no partial one is left");
    save_over(&to, |f| std::fs::write(f, "new")).unwrap();
    assert_eq!((std::fs::read(&to).unwrap(), names().len()), (b"new".to_vec(), 1));
    // A target that cannot be replaced (here a folder) is an error, and the partial file goes.
    let folder = dir.path().join("folder.srt");
    std::fs::create_dir(&folder).unwrap();
    assert!(save_over(&folder, |f| std::fs::write(f, "new")).is_err());
    assert_eq!(names().len(), 2);
}

/// A player or editor that holds the target open: it cannot be replaced, so it stays, and no partial file is left.
#[cfg(windows)]
#[test]
fn saving_over_a_file_another_program_holds_keeps_it() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("001-P1.wav");
    std::fs::write(&to, "old").unwrap();
    for share in [0, 1, 3] { // nothing shared; read; read and write, as a plain fopen shares it
        let held = std::fs::OpenOptions::new().read(true).share_mode(share).open(&to).unwrap();
        assert_eq!(save_over(&to, |f| std::fs::write(f, "new")).unwrap_err().to_string(), "FILE_IN_USE", "share mode {share}");
        drop(held);
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

/// Yields some bytes, then fails, like a source that dies midway through the copy.
struct Dies(bool);
impl Read for Dies {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.0 { return Err(std::io::Error::other("disk gone")) }
        self.0 = true;
        buf[..4].copy_from_slice(b"half");
        Ok(4)
    }
}

#[test]
fn a_read_error_midway_removes_the_partial_file_so_a_retry_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("001-P1.wav");
    assert!(write_new(&mut Dies(false), &to).is_err());
    assert!(!to.exists());
    assert!(write_new(&mut Cursor::new(b"audio"), &to).unwrap());
    assert_eq!(std::fs::read(&to).unwrap(), b"audio");
}
