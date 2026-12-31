mod common;
use common::zip_parts;
use vang::epub::epub_text;

const CONTAINER: &[u8] = br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

/// An EPUB whose chapters are `bodies`, in reverse order in the manifest and in reading order in the spine.
fn epub(bodies: &[&str], more: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let items: String = (0..bodies.len()).rev().map(|i| format!(r#"<opf:item id="c{i}" href="Text/ch%20{i}.xhtml" media-type="application/xhtml+xml"/>"#)).collect();
    let refs: String = (0..bodies.len()).map(|i| format!(r#"<opf:itemref idref="c{i}"/>"#)).collect();
    let opf = format!(r#"<opf:package xmlns:opf="http://www.idpf.org/2007/opf"><opf:manifest>{items}<opf:item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><opf:item id="css" href="a.css" media-type="text/css"/></opf:manifest><opf:spine><opf:itemref idref="nav"/>{refs}</opf:spine></opf:package>"#);
    let pages: Vec<(String, String)> = bodies.iter().enumerate().map(|(i, b)| (format!("OEBPS/Text/ch {i}.xhtml"), format!("\u{feff}<!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>Never read</title><style>p{{}}</style></head><body>{b}</body></html>"))).collect();
    let mut parts: Vec<(&str, &[u8], bool)> = vec![("mimetype", b"application/epub+zip", false), ("META-INF/container.xml", CONTAINER, true), ("OEBPS/content.opf", opf.as_bytes(), true), ("OEBPS/nav.xhtml", b"<html><body><nav>Contents</nav></body></html>", true)];
    parts.extend(pages.iter().map(|(name, page)| (name.as_str(), page.as_bytes(), true)));
    parts.extend(more);
    zip_parts(&parts)
}

fn text(body: &str) -> String {
    epub_text(&epub(&[body], &[])).unwrap()
}

#[test]
fn reads_the_chapters_in_spine_order_with_their_titles() {
    let book = epub(&["<h1>Chương 1</h1><p>Câu   một.\n Vẫn câu một.</p><p>Câu hai.</p>", "<h3>Chương 2</h3><div>Câu ba.</div><h3>Mục nhỏ</h3><p>Câu bốn.</p>"], &[]);
    assert_eq!(epub_text(&book).unwrap(), "# Chương 1\nCâu một. Vẫn câu một.\nCâu hai.\n# Chương 2\nCâu ba.\nMục nhỏ\nCâu bốn.");
}

#[test]
fn joins_a_number_and_a_name_into_one_title() {
    assert_eq!(text("<h2>Chương 1<br/>Cơn bão</h2><p>A.</p>"), "# Chương 1. Cơn bão\nA.");
    assert_eq!(text("<h2>Chương 1:</h2><h3>Cơn bão</h3><p>A.</p><h2>Chương 2</h2><p>B.</p>"), "# Chương 1: Cơn bão\nA.\n# Chương 2\nB.");
}

#[test]
fn keeps_the_words_and_leaves_out_what_is_not_text() {
    assert_eq!(text("<p>M<b>ộ</b>t &amp; hai&nbsp;&hellip; &#8220;ba&#8221;</p>"), "Một & hai … “ba”");
    assert_eq!(text("<p>Có chú thích<sup><a href=\"#n1\">1</a></sup>, <a href=\"x.xhtml#n2\">[2]</a> và <a href=\"#c2\">chương 2</a>.</p>"), "Có chú thích, và chương 2.");
    assert_eq!(text("<p>Trang<span epub:type=\"pagebreak\">12</span> sau.</p><script>var a=1;</script><svg><text>Bìa</text></svg>"), "Trang sau.");
    assert_eq!(text("<table><tr><td>Tên</td><td>Tuổi</td></tr><tr><td>Lan</td><td>9</td></tr></table>"), "Tên, Tuổi\nLan, 9");
    assert_eq!(text("<p># Không phải tiêu đề</p>"), "Không phải tiêu đề");
}

#[test]
fn keeps_a_linked_number_that_is_no_footnote() {
    assert_eq!(text("<h1><a href=\"toc.xhtml#c1\">1</a></h1><p>A.</p>"), "# 1\nA.");
    assert_eq!(text("<p>Năm <a href=\"#n\">1975</a> và (<a href=\"#m\">1980</a>).</p>"), "Năm 1975 và (1980).");
    assert_eq!(text("<p>\"<a href=\"#a\">1984</a>\" là sách, xem hình 1.<a href=\"#h\">2</a> và Ga 3:<a href=\"#g\">16</a>, \"thế\"<a href=\"#n\">7</a>.</p>"), "\"1984\" là sách, xem hình 1.2 và Ga 3:16, \"thế\".");
    assert_eq!(text("<p>Một<sup>a.</p><p>Năm <a href=\"#n\">1975</a>.</p>"), "Mộta.\nNăm 1975.");
    assert_eq!(text("<p>Một<a href=\"#n\">1</a>, hai.<a href=\"#n\">(12)</a> Ba <a href=\"#n\">*</a></p>"), "Một, hai. Ba");
    assert_eq!(text("<p>Một <a href=\"#n\"><sup>1</sup></a>, hai <a epub:type=\"noteref\" href=\"#n\">2</a> và <a role=\"doc-noteref\" href=\"#n\">3</a>.</p><p>Bốn <a href=\"#n\">4</a></p>"), "Một , hai và .\nBốn 4");
}

#[test]
fn reads_on_after_something_left_out_that_never_ends() {
    assert_eq!(text("<p>Một.</p><hr epub:type=\"pagebreak\"><p>Hai.</p><hr epub:type=\"pagebreak\"><p>Ba.</p>"), "Một.\nHai.\nBa.");
    assert_eq!(text("<p>Một.</p><script>if(a<b)c();</script><p>Hai.</p><style>p>a{}</style><p>Ba.</p>"), "Một.\nHai.\nBa.");
    assert_eq!(text("<p><ruby>漢<rt>kan</ruby> một.</p><p>Hai.</p>"), "漢kan một.\nHai.");
    assert_eq!(text("<p>Một.</p><script src=\"a.js\"><p>Hai.</p>"), "Một.\nHai.");
    assert_eq!(text("<script src=\"a.js\"/><p>Một.</p><script>b()</script><p>Hai.</p>"), "Một.\nHai.");
    assert_eq!(text("<svg>\u{feff}<p>Một.</p><nav title=\"ế\">x</nav><p>Hai.</p>"), "Một.\nHai.");
    let many: String = (0..9).map(|n| format!("<x{n} epub:type=\"pagebreak\">")).collect();
    assert_eq!(epub_text(&epub(&[&format!("<p>A.</p>{many}<p>B.</p>")], &[])), Err("INVALID_EPUB".into()));
}

#[test]
fn does_not_search_the_chapter_again_for_every_script() {
    let started = std::time::Instant::now();
    for script in ["<script/>", "<x:script></x:script>", "<script></x:script>"] {
        assert_eq!(text(&format!("<p>A.</p>{}<p>B.</p>", script.repeat(100_000))), "A.\nB.");
    }
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

#[test]
fn forgives_a_missing_end_tag_and_a_bare_ampersand() {
    assert_eq!(text("<p>Một<br>hai & ba<p>Bốn</p>"), "Một\nhai & ba\nBốn");
}

#[test]
fn says_when_a_book_is_locked_broken_or_no_book() {
    let locks = |uri: &str| format!(r#"<encryption><EncryptedData><CipherData><CipherReference URI="{uri}"/></CipherData></EncryptedData></encryption>"#);
    let (chapter, font) = (locks("OEBPS/Text/ch%200.xhtml"), locks("OEBPS/a.ttf"));
    assert_eq!(epub_text(&epub(&["<p>A.</p>"], &[("META-INF/encryption.xml", chapter.as_bytes(), true)])), Err("EPUB_LOCKED".into()));
    assert_eq!(epub_text(&epub(&["<p>A.</p>"], &[("META-INF/encryption.xml", font.as_bytes(), true)])), Ok("A.".into()));
    assert_eq!(epub_text(b"not a zip"), Err("INVALID_EPUB".into()));
    assert_eq!(epub_text(&zip_parts(&[("word/document.xml", b"<a/>", true)])), Err("INVALID_EPUB".into()));
    assert_eq!(epub_text(&zip_parts(&[("META-INF/container.xml", CONTAINER, true)])), Err("INVALID_EPUB".into()));
}

#[test]
fn refuses_more_text_than_a_text_file_may_hold() {
    let page = format!("<p>{}</p>", "a".repeat(6_000_000));
    assert_eq!(epub_text(&epub(&[&page, &page], &[])), Err("TEXT_FILE_TOO_LARGE".into()));
}

/// The reading order names files by `hrefs`, all of them `times` over; the zip holds only `a.xhtml`.
fn order(hrefs: &[String], times: usize) -> Result<String, String> {
    let items: String = hrefs.iter().enumerate().map(|(i, h)| format!(r#"<item id="c{i}" href="{h}" media-type="application/xhtml+xml"/>"#)).collect();
    let refs: String = (0..hrefs.len()).map(|i| format!(r#"<itemref idref="c{i}"/>"#)).collect::<String>().repeat(times);
    let opf = format!("<package><manifest>{items}</manifest><spine>{refs}</spine></package>");
    epub_text(&zip_parts(&[("META-INF/container.xml", CONTAINER, true), ("OEBPS/content.opf", opf.as_bytes(), true), ("OEBPS/a.xhtml", b"<p>A.</p>", true)]))
}

#[test]
fn reads_a_file_once_however_often_the_reading_order_names_it() {
    let parts = |n: usize| (0..n).map(|i| format!("a.xhtml#n{i}")).collect::<Vec<_>>();
    assert_eq!(order(&parts(9_000), 1), Ok("A.".into()));
    assert_eq!(order(&[format!("a.xhtml#{}", "n".repeat(1_000_000))], 100_000), Ok("A.".into()));
    assert_eq!(order(&parts(10_001), 1), Err("TEXT_FILE_TOO_LARGE".into()));
}

#[test]
fn does_not_go_over_the_same_spaces_for_every_cell() {
    let started = std::time::Instant::now();
    let (spaces, cells) = (" ".repeat(2_000_000), "<td></td>".repeat(100_000));
    assert_eq!(text(&format!("<table><tr>{spaces}{cells}<td>A</td></tr></table>")), "A");
    assert!(text(&format!("<table><tr>{spaces}A{cells}</tr></table>")).starts_with("A,"));
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}
