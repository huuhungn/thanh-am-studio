//! The cover of an audiobook from a file to the asset. The pictures are made with FFmpeg, so these run when `VANG_FFMPEG` names one.
use serde_json::json;
use std::{path::{Path, PathBuf}, process::Command};
use vang::{cover, store::Store};

fn ffmpeg() -> Option<PathBuf> {
    let found = std::env::var_os("VANG_FFMPEG").map(PathBuf::from).filter(|f| f.is_file());
    if found.is_none() {
        eprintln!("skipped: no FFmpeg");
    }
    found
}

fn run(ffmpeg: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new(ffmpeg).args(["-v", "error", "-y"]).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// Width and height from the frame header of a baseline JPEG, and whether anything but a picture is in it (EXIF, a profile).
fn frame(jpeg: &[u8]) -> (usize, usize, bool) {
    let (mut at, mut more) = (2, false);
    loop {
        let (kind, size) = (jpeg[at + 1], usize::from(jpeg[at + 2]) << 8 | usize::from(jpeg[at + 3]));
        if kind == 0xC0 {
            let n = |i: usize| usize::from(jpeg[at + i]) << 8 | usize::from(jpeg[at + i + 1]);
            return (n(7), n(5), more);
        }
        more |= (0xE1..=0xEF).contains(&kind);
        at += 2 + size;
    }
}

#[test]
fn any_picture_becomes_an_upright_jpeg_of_a_size_players_take() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let dir = tempfile::Builder::new().prefix("bìa ế ").tempdir().unwrap();
    let file = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let make = |name: &str, source: &str, more: &[&str]| {
        run(&ffmpeg, &[&["-f", "lavfi", "-i", source], more, &["-frames:v", "1", &file(name)]].concat());
        PathBuf::from(file(name))
    };
    let fixture = |name: &str| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    // what the picture shows at the left and the right of its middle, and at its top and bottom
    let seen = |jpeg: &[u8]| {
        std::fs::write(file("made.jpg"), jpeg).unwrap();
        let (w, h, more) = frame(jpeg);
        assert!(!more, "nothing but the picture is left");
        let rgb = run(&ffmpeg, &["-i", &file("made.jpg"), "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]);
        let at = |x: usize, y: usize| match &rgb[3 * (y * w + x)..][..3] {
            [r, g, b] if *r > 240 && *g > 240 && *b > 240 => "white",
            [r, _, b] if *r > 180 && *b < 80 => "red",
            [r, _, b] if *b > 180 && *r < 80 => "blue",
            other => panic!("{other:?}"),
        };
        ((w, h), [at(w / 4, h / 2), at(w * 3 / 4, h / 2), at(w / 2, h / 4), at(w / 2, h * 3 / 4)])
    };
    let red = |size: &str| format!("color=c=0xDC1E1E:s={size}");
    let (left, top) = (["red", "blue"], ["red", "blue"]);
    for (path, size, sides) in [
        (fixture("cover-cmyk.jpg"), (120, 80), Some(left)),
        (fixture("cover-turned.jpg"), (80, 120), None),
    ] {
        let (made, colours) = seen(&cover::read(&path, Some(&ffmpeg)).unwrap());
        assert_eq!(made, size, "{path:?}");
        match sides {
            Some(sides) => assert_eq!(colours[..2], sides),
            None => assert_eq!(colours[2..], top, "turned as its EXIF data says"),
        }
    }
    for (path, size, colour) in [
        (make("big.jpg", &red("3000x4000"), &[]), (1050, 1400), "red"),
        (make("interlaced.png", &red("300x200"), &["-flags", "+ildct"]), (300, 200), "red"),
        (make("16 bit.png", &red("300x200"), &["-pix_fmt", "rgb48be"]), (300, 200), "red"),
        (make("clear.png", "color=c=black@0:s=300x200,format=rgba", &[]), (300, 200), "white"),
        (make("huge.png", &red("10000x10000"), &[]), (1400, 1400), "red"),
    ] {
        assert_eq!(seen(&cover::read(&path, Some(&ffmpeg)).unwrap()), (size, [colour; 4]), "{path:?}");
    }
    // what some programs leave after the picture does no harm
    for name in ["interlaced.png", "big.jpg"] {
        std::fs::write(file("more"), [std::fs::read(file(name)).unwrap(), b"\n<!-- more -->".to_vec()].concat()).unwrap();
        assert!(cover::read(Path::new(&file("more")), Some(&ffmpeg)).is_ok(), "{name}");
    }
    // the bytes say what it is, not the name
    std::fs::copy(file("big.jpg"), file("thật ra là jpeg.png")).unwrap();
    assert!(cover::read(Path::new(&file("thật ra là jpeg.png")), Some(&ffmpeg)).is_ok());
    assert!(std::fs::read(file("interlaced.png")).unwrap()[28] == 1, "the test picture is interlaced");
}

#[test]
fn what_is_no_whole_picture_is_refused() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    let noise = |name: &str| run(&ffmpeg, &["-f", "lavfi", "-i", "testsrc2=s=600x800,noise=alls=40", "-frames:v", "1", file(name).to_str().unwrap()]);
    for name in ["a.jpg", "a.png"] {
        noise(name);
        let whole = std::fs::read(file(name)).unwrap();
        std::fs::write(file(name), &whole[..whole.len() / 2]).unwrap();
    }
    std::fs::write(file("text.jpg"), "Đây là chữ, không phải ảnh.").unwrap();
    std::fs::write(file("list.jpg"), "#EXTM3U\nfile:C:/Windows/win.ini\n").unwrap();
    std::fs::write(file("head.jpg"), [0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
    std::fs::write(file("empty.png"), "").unwrap();
    std::fs::write(file("a.gif"), run(&ffmpeg, &["-f", "lavfi", "-i", "testsrc", "-frames:v", "1", "-f", "gif", "-"])).unwrap();
    // more pixels than any cover has, in a small file
    run(&ffmpeg, &["-f", "lavfi", "-i", "color=s=12000x12000", "-frames:v", "1", file("bomb.png").to_str().unwrap()]);
    assert!(std::fs::metadata(file("bomb.png")).unwrap().len() < 2_000_000);
    std::fs::File::create(file("long.jpg")).unwrap().set_len(50_000_001).unwrap();
    for name in ["a.jpg", "a.png", "text.jpg", "list.jpg", "head.jpg", "empty.png", "a.gif", "bomb.png", "long.jpg", "none.jpg", "."] {
        assert_eq!(cover::read(&file(name), Some(&ffmpeg)), Err("INVALID_COVER".into()), "{name}");
    }
    run(&ffmpeg, &["-f", "lavfi", "-i", "testsrc", "-frames:v", "1", file("good.png").to_str().unwrap()]);
    assert!(cover::read(&file("good.png"), None).unwrap_err().starts_with("RUNTIME_MISSING"));
}

#[test]
fn a_cover_is_an_asset_that_stays_with_every_version_of_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path()).unwrap();
    let a = s.keep_cover(b"\xFF\xD8 one", "Bìa.png").unwrap();
    let path = PathBuf::from(a["path"].as_str().unwrap());
    assert_eq!((a["name"].as_str(), path.parent().unwrap(), path.extension().unwrap()), (Some("Bìa.png"), &*dir.path().join("assets"), "jpg".as_ref()));
    // the same picture is one asset, and a damaged file is mended
    std::fs::write(&path, "x").unwrap();
    assert_eq!(s.keep_cover(b"\xFF\xD8 one", "other.jpg").unwrap(), a);
    assert_eq!(std::fs::read(&path).unwrap(), b"\xFF\xD8 one");
    assert_eq!(std::fs::read_dir(dir.path().join("assets")).unwrap().count(), 1, "no partial file");

    let mut p = s.create_project("Sách").unwrap();
    let id = p["id"].as_str().unwrap().to_string();
    (p["author"], p["cover_asset_id"]) = (json!("Tô Hoài"), a["id"].clone());
    p["segments"] = json!([{"id": "1", "text": "Một."}]);
    let mut p = s.save_project(p).unwrap();
    (p["author"], p["cover_asset_id"]) = (json!(null), json!(null));
    p["segments"] = json!([]);
    let p = s.save_project(p).unwrap();
    let versions = s.list_versions(&id).unwrap();
    let back = s.restore_version(&id, versions[0]["id"].as_str().unwrap(), p["revision"].as_i64().unwrap()).unwrap();
    assert_eq!((&back["author"], &back["cover_asset_id"]), (&json!("Tô Hoài"), &a["id"]));
    // the cleaning of old job folders looks at no asset
    vang::runtime::remove_imported_copies(dir.path());
    assert!(path.is_file());
}

#[test]
fn an_author_is_one_short_line() {
    let author = |s: &str| cover::author(s);
    assert_eq!(author("  Nguyễn\n Nhật\u{0}\tÁnh \r"), Some("Nguyễn Nhật Ánh".into()));
    assert_eq!(author("A = B; #1 \\ \"x\""), Some("A = B; #1 \\ \"x\"".into()));
    for nobody in ["", " \n\u{7}"] {
        assert_eq!(author(nobody), None);
    }
    assert_eq!((author("Unknown"), cover::credited("unknown "), cover::credited("Lan")), (Some("Unknown".into()), None, Some("Lan".into())), "typed it is a name, in a file it is nobody");
    assert_eq!(author(&"ạ".repeat(171)), Some("ạ".repeat(170)), "no letter is cut in two");
}
