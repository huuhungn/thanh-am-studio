mod common;
use common::zip_parts;
use vang::epub::{epub_about, epub_text};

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

/// A book whose package file has this inside, next to two pictures.
fn named(package: &str) -> (Option<String>, Option<String>, Option<Vec<u8>>) {
    let opf = format!(r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">{package}</package>"#);
    epub_about(&zip_parts(&[("META-INF/container.xml", CONTAINER, true), ("OEBPS/content.opf", opf.as_bytes(), true), ("OEBPS/Images/bìa 1.jpg", b"one", false), ("OEBPS/two.png", b"two", true)]))
}

/// Its author and its cover.
fn about(package: &str) -> (Option<String>, Option<Vec<u8>>) {
    let (_, author, cover) = named(package);
    (author, cover)
}

#[test]
fn names_its_title() {
    let title = |inside: &str| named(&format!("<metadata>{inside}</metadata>")).0;
    assert_eq!(title("<dc:creator>Tô Hoài</dc:creator><dc:title id=\"t\">\n Dế Mèn  &amp; <b>bạn</b>\n</dc:title><dc:title>Một cuốn phụ</dc:title>"), Some("Dế Mèn & bạn".into()));
    // one that says nothing leaves the place to the next
    assert_eq!(title("<dc:title/><dc:title> </dc:title><dc:title>Unknown</dc:title><dc:title>\u{200b}</dc:title><dc:title>1984</dc:title>"), Some("1984".into()));
    // one that is never closed takes nothing from what follows it
    assert_eq!(named("<metadata><dc:title>Sách<dc:creator>Tô Hoài</dc:creator></metadata>"), (Some("Sách".into()), Some("Tô Hoài".into()), None));
    assert_eq!(title("<dc:creator>Tô Hoài</dc:creator>"), None);
    // as long as a project's name may be
    assert_eq!(title(&format!("<dc:title>{}</dc:title>", "ế".repeat(600))).map(|t| t.len()), Some(510));
}

#[test]
fn names_its_author_and_its_cover() {
    let items = r#"<manifest><item id="two" href="two.png" media-type="image/png"/><item id="page" href="two.png" media-type="application/xhtml+xml"/><item id="c" PROPERTIES href="Images/b%C3%ACa%201.jpg" media-type="image/jpeg"/></manifest>"#;
    let (epub2, epub3) = (items.replace("PROPERTIES", ""), items.replace("PROPERTIES", r#"properties="x cover-image""#));
    let one = (Some("Tô Hoài & bạn".to_string()), Some(b"one".to_vec()));
    assert_eq!(about(&format!("<metadata><dc:title>Dế Mèn</dc:title><dc:creator>\n Tô  Hoài &amp; bạn\n</dc:creator></metadata>{epub3}")), one);
    // EPUB 2: the picture by its id, and the people by what they did
    let people = r#"<dc:creator opf:role="Aut">Một</dc:creator><dc:creator opf:role="trl">Dịch</dc:creator><dc:creator>Hai</dc:creator><dc:creator>Một</dc:creator>"#;
    assert_eq!(about(&format!(r#"<metadata>{people}<meta name="cover" content="c"/></metadata>{epub2}"#)), (Some("Một, Hai".into()), Some(b"one".to_vec())));
    // EPUB 3: a role stands in an element of its own, before or after the person; a code of another list says nothing
    let role = |id: &str, code: &str| format!(r##"<meta refines="#{id}" property="role" scheme="marc:relators">{code}</meta>"##);
    let people = format!(
        r##"{}<dc:creator id="t">Dịch</dc:creator><dc:creator id="a">Một</dc:creator>{}<dc:creator id="b">Hai</dc:creator>{}{}<dc:creator id="o">Ba</dc:creator><meta refines="#o" property="role" scheme="onix:codelist17">A01</meta><dc:creator id="n">Bốn</dc:creator>"##,
        role("t", "trl"), role("a", " aut "), role("b", "ill"), role("b", "aut")
    );
    assert_eq!(about(&format!("<metadata>{people}</metadata>{epub3}")).0, Some("Một, Hai, Ba, Bốn".into()));
    // what the newer one says counts, wherever the other stands
    assert_eq!(about(&format!(r#"<metadata><meta name="cover" content="two"/></metadata>{epub3}"#)), (None, Some(b"one".to_vec())));
    assert_eq!(about(&format!(r#"<metadata><meta content="two" name="cover"/><dc:creator>Unknown</dc:creator></metadata>{epub2}"#)), (None, Some(b"two".to_vec())));
    // a page, an id nobody has, a file that is not there, no package at all
    for none in [r#"<meta name="cover" content="page"/>"#, r#"<meta name="cover" content="x"/>"#, "<dc:creator/>", ""] {
        assert_eq!(about(&format!("<metadata>{none}</metadata>{epub2}")), (None, None), "{none}");
    }
    assert_eq!(about(r#"<manifest><item id="c" href="../../../gone.jpg" media-type="image/jpeg" properties="cover-image"/></manifest>"#), (None, None));
    assert_eq!(epub_about(b"PK no zip"), (None, None, None));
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

/// A book of `files` (name, body) in reading order, with the body of its EPUB 3 contents, its EPUB 2 contents (`navMap`) and a `guide`; an empty one is left out.
fn book(files: &[(&str, &str)], nav: &str, ncx: &str, guide: &str) -> Vec<u8> {
    let mut items: String = files.iter().enumerate().map(|(i, (name, _))| format!(r#"<item id="c{i}" href="Text/{}" media-type="application/xhtml+xml"/>"#, name.replace(' ', "%20"))).collect();
    let refs: String = (0..files.len()).map(|i| format!(r#"<itemref idref="c{i}"/>"#)).collect();
    let page = |body: &str| format!(r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Never read</title></head><body>{body}</body></html>"#);
    let mut parts: Vec<(String, String)> = files.iter().map(|(name, body)| (format!("OEBPS/Text/{name}"), page(body))).collect();
    if !nav.is_empty() {
        items += r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#;
        parts.push(("OEBPS/nav.xhtml".into(), page(nav)));
    }
    if !ncx.is_empty() {
        items += r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#;
        parts.push(("OEBPS/toc.ncx".into(), format!("<ncx><docTitle><text>The book</text></docTitle><navMap>{ncx}</navMap><pageList><pageTarget><navLabel><text>1</text></navLabel><content src=\"Text/a.xhtml\"/></pageTarget></pageList></ncx>")));
    }
    parts.push(("OEBPS/content.opf".into(), format!("<package><manifest>{items}</manifest><spine>{refs}</spine><guide>{guide}</guide></package>")));
    let mut all: Vec<(&str, &[u8], bool)> = vec![("META-INF/container.xml", CONTAINER, true)];
    all.extend(parts.iter().map(|(name, text)| (name.as_str(), text.as_bytes(), true)));
    zip_parts(&all)
}

/// An EPUB 3 contents of `(title, href)`; a nested list is written into the title's place by the caller.
fn toc(entries: &[(&str, &str)]) -> String {
    format!(r#"<nav epub:type="toc"><h1>Contents</h1><ol>{}</ol></nav>"#, entries.iter().map(|(title, href)| format!(r#"<li><a href="{href}">{title}</a></li>"#)).collect::<String>())
}

fn point(title: &str, src: &str, inner: &str) -> String {
    format!(r#"<navPoint><navLabel><text>{title}</text></navLabel><content src="{src}"/>{inner}</navPoint>"#)
}

fn read(files: &[(&str, &str)], nav: &str) -> String {
    epub_text(&book(files, nav, "", "")).unwrap()
}

#[test]
fn the_contents_of_the_book_set_the_chapters() {
    let files = [("a.xhtml", "<h1>Lời tựa</h1><p>Tựa.</p>"), ("b c.xhtml", "<h2>Một</h2><p>A.</p><h2>Mục nhỏ</h2><p>B.</p><h2 id=\"hai\">Hai</h2><p>C.</p>")];
    let expected = "Lời tựa\nTựa.\n# Một\nA.\nMục nhỏ\nB.\n# Hai\nC.";
    assert_eq!(read(&files, &toc(&[("Một", "Text/b%20c.xhtml"), ("Hai", "./x/../Text/b%20c.xhtml#h%61i")])), expected);
    let ncx = point("Một", "Text/b%20c.xhtml", "") + &point("Hai", "Text/b%20c.xhtml#hai", "");
    assert_eq!(epub_text(&book(&files, "", &ncx, "")).unwrap(), expected);
    // an EPUB 3 contents that says nothing leaves it to the EPUB 2 one
    assert_eq!(epub_text(&book(&files, "<nav epub:type=\"landmarks\"><ol><li><a href=\"Text/a.xhtml\">Start</a></li></ol></nav>", &ncx, "")).unwrap(), expected);
}

#[test]
fn a_chapter_title_is_read_once() {
    let opens = |title: &str, body: &str| read(&[("a.xhtml", "<p>A.</p>"), ("b.xhtml", body)], &toc(&[("Mở", "Text/a.xhtml"), (title, "Text/b.xhtml")])).split_once("\n# ").unwrap().1.to_string();
    assert_eq!(opens("Chương 1: Cơn bão", "<h2>CHƯƠNG 1</h2><h3>Cơn bão</h3><p>B.</p>"), "Chương 1: Cơn bão\nB.");
    assert_eq!(opens("Chương 1: Cơn bão", "<p>Chương 1</p><p>Cơn bão</p><p>B.</p>"), "Chương 1: Cơn bão\nB.");
    assert_eq!(opens("Cơn bão", "<h2>Chương 1</h2><h3>Cơn bão</h3><h3>Mục nhỏ</h3><p>B.</p>"), "Chương 1. Cơn bão\nMục nhỏ\nB.");
    assert_eq!(opens("Cơn bão", "<p>Chương 1</p><p>Cơn bão</p><p>B.</p>"), "Chương 1. Cơn bão\nB.");
    assert_eq!(opens("Chương 1. Cơn bão", "<h2>Cơn bão</h2><p>B.</p>"), "Chương 1. Cơn bão\nB.");
    // other words are not the title: a heading of its own, and prose that only holds it
    assert_eq!(opens("Cơn bão", "<h2>Đêm ấy</h2><p>B.</p>"), "Cơn bão\nĐêm ấy\nB.");
    assert_eq!(opens("Cơn bão", "<p>Cơn bão đến.</p>"), "Cơn bão\nCơn bão đến.");
    assert_eq!(opens("I", "<h2>Chương III</h2><p>B.</p>"), "I\nChương III\nB.");
}

#[test]
fn a_chapter_opens_where_its_mark_stands() {
    let files = [("a.xhtml", "<h1><a id=\"c1\"/>Một</h1><p>A.</p><p>Hết một.<a name=\"c2\"/></p><h1>Hai</h1><p>B.</p><span epub:type=\"pagebreak\" id=\"c3\">9</span><h1>Ba</h1><p>C.</p>")];
    assert_eq!(read(&files, &toc(&[("Một", "Text/a.xhtml#c1"), ("Hai", "Text/a.xhtml#c2"), ("Ba", "Text/a.xhtml#c3")])), "# Một\nA.\nHết một.\n# Hai\nB.\n# Ba\nC.");
}

#[test]
fn parts_and_chapters_open_chapters_and_small_sections_do_not() {
    let files = [("p1.xhtml", "<h1>Phần I</h1>"), ("a.xhtml", "<h2>Một</h2><p>A.</p><h3 id=\"s1\">Mục 1</h3><p>B.</p><h3 id=\"s2\">Mục 2</h3><p>C.</p>"), ("b.xhtml", "<h1>Phần II</h1><h2>Hai</h2><p>D.</p>")];
    let sections = point("Mục 1", "Text/a.xhtml#s1", "") + &point("Mục 2", "Text/a.xhtml#s2", "");
    let ncx = point("Phần I", "Text/p1.xhtml", &point("Một", "Text/a.xhtml", &sections)) + &point("Phần II", "Text/b.xhtml", &point("Hai", "Text/b.xhtml", ""));
    // a part that starts at the same place as its first chapter shares its title
    assert_eq!(epub_text(&book(&files, "", &ncx, "")).unwrap(), "# Phần I\n# Một\nA.\nMục 1\nB.\nMục 2\nC.\n# Phần II. Hai\nD.");
    // so does a part whose page only lists its chapters
    let links = "<h1>Phần I</h1><p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a></p><p><a href=\"c.xhtml\">Ba</a></p>";
    let three = [("p1.xhtml", links), ("a.xhtml", "<p>A.</p>"), ("b.xhtml", "<p>B.</p>"), ("c.xhtml", "<p>C.</p>")];
    let ncx = point("Phần I", "Text/p1.xhtml", &(point("Một", "Text/a.xhtml", "") + &point("Hai", "Text/b.xhtml", ""))) + &point("Ba", "Text/c.xhtml", "");
    assert_eq!(epub_text(&book(&three, "", &ncx, "")).unwrap(), "# Phần I. Một\nA.\n# Hai\nB.\n# Ba\nC.");
    // chapters inside one file are told from sections by their length
    let long = |n: usize| format!("<h2 id=\"c{n}\">Chương {n}</h2><p>{}</p>", "Dài. ".repeat(1_000));
    let (one, two) = (format!("<h1>Phần I</h1>{}{}", long(1), long(2)), format!("<h1>Phần II</h1>{}{}", long(3), long(4)));
    let nested = |file: &str, a: usize| point(&format!("Chương {a}"), &format!("Text/{file}#c{a}"), "") + &point(&format!("Chương {}", a + 1), &format!("Text/{file}#c{}", a + 1), "");
    let ncx = point("Phần I", "Text/a.xhtml", &nested("a.xhtml", 1)) + &point("Phần II", "Text/b.xhtml", &nested("b.xhtml", 3));
    let out = epub_text(&book(&[("a.xhtml", &one), ("b.xhtml", &two)], "", &ncx, "")).unwrap();
    assert_eq!(out.lines().filter(|l| l.starts_with("# ")).collect::<Vec<_>>(), ["# Phần I", "# Chương 1", "# Chương 2", "# Phần II", "# Chương 3", "# Chương 4"]);
}

#[test]
fn entries_without_a_place_of_their_own_open_nothing() {
    let files = [("bia.xhtml", "<img src=\"bia.jpg\"/>"), ("a.xhtml", "<h1>Một</h1><p>A.</p>"), ("b.xhtml", "<h1>Hai</h1><p>B.</p>")];
    let entries = [("Bìa", "Text/bia.xhtml"), ("Một", "Text/a.xhtml"), ("Một", "Text/a.xhtml"), ("Mất", "Text/a.xhtml#mat"), ("Ngoài", "https://example.com/x.xhtml"), ("Không có", "Text/z.xhtml"), ("", "Text/b.xhtml"), ("Hai", "Text/b.xhtml#mat")];
    assert_eq!(read(&files, &toc(&entries)), "# Một\nA.\n# Hai\nB.");
}

#[test]
fn a_contents_of_no_use_leaves_the_headings() {
    let files = [("a.xhtml", "<h2>Chương 1</h2><h3>Cơn bão</h3><p>A.</p><h2>Chương 2</h2><p>B.</p>"), ("b.xhtml", "<h3>Chương 3</h3><p>C.</p>")];
    let expected = "# Chương 1. Cơn bão\nA.\n# Chương 2\nB.\n# Chương 3\nC.";
    for nav in ["", "<p>No list</p>", "<nav epub:type=\"toc\"><ol><li><a href=\"Text/a.xhtml\">Một</a>", &toc(&[("Một", "Text/a.xhtml")]), &toc(&[("Một", "Text/a.xhtml"), ("Hai", "Text/a.xhtml")]), &toc(&[("Một", "Text/a.xhtml#x"), ("Hai", "Text/a.xhtml#y")]), &toc(&[("X", "x.xhtml"), ("Y", "y.xhtml")]), "<nav epub:type=\"toc\"><ol><li><a <<"] {
        assert_eq!(read(&files, nav), expected, "{nav}");
    }
    assert_eq!(epub_text(&book(&files, "", "<navPoint><navLabel><text>Một", "")).unwrap(), expected);
}

const FOUR: [(&str, &str); 4] = [("a.xhtml", "<h1>Một</h1><p>A.</p>"), ("b.xhtml", "<h1>Hai</h1><p>B.</p>"), ("c.xhtml", "<h1>Ba</h1><p>C.</p>"), ("d.xhtml", "<h1>Bốn</h1><p>D.</p>")];
const FOUR_READ: &str = "# Một\nA.\n# Hai\nB.\n# Ba\nC.\n# Bốn\nD.";

/// What is read of a `page` before four chapters, up to the first of them.
fn before_four(page: &str, guide: &str) -> String {
    let files = [&[("p.xhtml", page)], &FOUR[..]].concat();
    let nav = toc(&[("Trang đầu", "Text/p.xhtml"), ("Một", "Text/a.xhtml"), ("Hai", "Text/b.xhtml"), ("Ba", "Text/c.xhtml"), ("Bốn", "Text/d.xhtml")]);
    let by_headings = epub_text(&book(&files, "", "", guide)).unwrap();
    let by_contents = epub_text(&book(&files, &nav, "", guide)).unwrap();
    let front = by_headings.strip_suffix(FOUR_READ).unwrap().trim_end().to_string();
    assert!(by_contents.ends_with(FOUR_READ) && (by_contents == FOUR_READ) == front.is_empty(), "{by_contents}");
    front
}

#[test]
fn leaves_out_a_contents_page_printed_in_the_book() {
    assert_eq!(before_four("<h1>Mục lục</h1><p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a> 12</p><p><a href=\"../Text/c.xhtml#x\">Ba</a></p><p><a href=\"d.xhtml\">Bốn</a></p>", ""), "");
    assert_eq!(before_four("<div>Contents</div><table><tr><td>I</td><td><a href=\"a.xhtml\">Một và hai</a></td></tr><tr><td><a href=\"b.xhtml\">Hai</a></td></tr></table><a href=\"c.xhtml\"><p>Ba</p></a><a href=\"d.xhtml\"><p>Bốn</p></a>", ""), "");
    // half links are enough only when the book itself calls the page its contents
    let half = "<p>Mục lục</p><p>Quyển đầu</p><p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a></p><p>Quyển sau</p><p><a href=\"c.xhtml\">Ba</a></p>";
    assert_eq!(before_four(half, "<reference type=\"toc\" href=\"Text/p.xhtml#x\"/>"), "");
    assert_eq!(before_four(half, "<reference type=\"text\" href=\"Text/p.xhtml\"/>"), "Mục lục\nQuyển đầu\nMột\nHai\nQuyển sau\nBa");
    let landmarks = "<nav epub:type=\"landmarks\"><ol><li><a epub:type=\"toc\" href=\"Text/p.xhtml\">Contents</a></li></ol></nav>";
    assert_eq!(epub_text(&book(&[&[("p.xhtml", half)], &FOUR[..]].concat(), landmarks, "", "")).unwrap(), FOUR_READ);
}

#[test]
fn keeps_every_page_that_is_no_list_of_the_chapters() {
    let toc_here = "<reference type=\"toc\" href=\"Text/p.xhtml\"/>";
    let notes: String = ["a", "b", "c", "d"].iter().map(|f| format!("<p>Câu văn có chú thích<a href=\"{f}.xhtml#n\">12</a> trong bài.</p>")).collect();
    let outside: String = (0..9).map(|n| format!("<p><a href=\"https://example.com/{n}\">Sách số {n}</a></p>")).collect();
    let people = "<h1>Nhân vật</h1><p>Lan, chị cả</p><p>Minh, em út</p><p>Bà Tư</p>";
    let cover = "<h1>Bến sông</h1><p>Nguyễn Văn A</p><p><a href=\"a.xhtml\">Đọc</a></p>";
    let itself: String = (0..9).map(|n| format!("<p><a href=\"#n{n}\">Mục {n}</a></p>")).collect();
    let poem: String = (0..9).map(|n| format!("<p><a href=\"d.xhtml#n{n}\">Câu thơ {n}</a></p>")).collect();
    let prose = format!("<p>{}</p>{}", "Một câu văn dài. ".repeat(30), ["a", "b", "c", "d"].map(|f| format!("<p><a href=\"{f}.xhtml\">Chương {f}</a></p>")).concat());
    for (page, says) in [(&*notes, "Câu văn có chú thích trong bài."), (&outside, "Sách số 8"), (people, "Bà Tư"), (cover, "Nguyễn Văn A"), (&itself, "Mục 8"), (&poem, "Câu thơ 8"), (&prose, "Một câu văn dài.")] {
        for guide in ["", toc_here] {
            let front = before_four(page, guide);
            assert!(front.contains(says), "{says}: {front}");
        }
    }
}

#[test]
fn keeps_a_page_that_lets_the_reader_choose() {
    let choices = "<p><a href=\"a.xhtml\">Rẽ trái</a></p><p><a href=\"b.xhtml\">Rẽ phải</a></p><p><a href=\"c.xhtml\">Quay lại</a></p>";
    assert_eq!(before_four(&format!("<p>Bạn đứng ở ngã ba.</p>{choices}"), ""), "Bạn đứng ở ngã ba.\nRẽ trái\nRẽ phải\nQuay lại");
    // only links under a heading, but to a few of many files
    let many: Vec<(String, String)> = (0..20).map(|n| (format!("{n}.xhtml"), format!("<p>Đoạn {n}.</p>"))).collect();
    let page = format!("<h1>Ngã ba</h1>{}", choices.replace("a.x", "1.x").replace("b.x", "2.x").replace("c.x", "3.x"));
    let files: Vec<(&str, &str)> = [("p.xhtml", &*page)].into_iter().chain(many.iter().map(|(n, t)| (&**n, &**t))).collect();
    assert!(epub_text(&book(&files, "", "", "")).unwrap().starts_with("# Ngã ba\nRẽ trái\nRẽ phải\nQuay lại\nĐoạn 0."));
}

#[test]
fn keeps_lists_of_links_that_are_no_contents() {
    let row = |f: &str, t: &str| format!("<p><a href=\"{f}.xhtml\">{t}</a></p>");
    let list = |head: &str, t: [&str; 4]| format!("{head}{}{}{}{}", row("a", t[0]), row("b", t[1]), row("c", t[2]), row("d", t[3]));
    for (page, says) in [
        (list("<h1>Chọn đường</h1>", ["Rẽ trái", "Rẽ phải", "Đi thẳng", "Quay lại"]), "Chọn đường\nRẽ trái\nRẽ phải\nĐi thẳng\nQuay lại"),
        (list("<h1>Nhân vật</h1>", ["Lan", "Minh", "Bà Tư", "Ông Năm"]), "Nhân vật\nLan\nMinh\nBà Tư\nÔng Năm"),
        (list("", ["Biển, 12", "Gió, 30", "Mưa, 41", "Trăng, 55"]), "Biển, 12\nGió, 30\nMưa, 41\nTrăng, 55"),
        // one link has the name of a chapter, most do not
        (list("<h1>Thơ</h1>", ["Một", "Chiều xuống", "Đêm lên", "Sáng ra"]), "Thơ\nMột\nChiều xuống\nĐêm lên\nSáng ra"),
    ] {
        assert_eq!(before_four(&page, "").replace("# ", ""), says);
    }
}

#[test]
fn leaves_out_only_the_list_of_a_declared_contents() {
    let toc_here = "<reference type=\"toc\" href=\"Text/p.xhtml\"/>";
    let links = "<p><a href=\"a.xhtml\">I</a></p><p><a href=\"b.xhtml\">II</a></p><p><a href=\"c.xhtml\">III</a></p>";
    let page = format!("<h1>Bến sông</h1><p>Nguyễn Văn A</p><p>Tặng mẹ</p><h2>Mục lục</h2>{links}<p>In lần thứ hai</p>");
    assert_eq!(before_four(&page, toc_here).replace("# ", ""), "Bến sông\nNguyễn Văn A\nTặng mẹ\nIn lần thứ hai");
}

#[test]
fn a_link_without_an_end_ends_with_its_paragraph() {
    let page = "<p>Chương trước: <a href=\"a.xhtml\">Một</p><p>Trời tối.</p><p>Gió lên.</p><p>Mưa rơi.</p>";
    assert_eq!(before_four(page, ""), "Chương trước: Một\nTrời tối.\nGió lên.\nMưa rơi.");
    let list = "<p>Mục lục</p><p><a href=\"a.xhtml\">Một</p><p><a href=\"b.xhtml\">Hai</p><p><a href=\"c.xhtml\">Ba</p><p>Trời tối.</p><p>Gió lên.</p>";
    assert_eq!(before_four(list, ""), "Trời tối.\nGió lên.");
    assert_eq!(before_four(&list.replace("Ba</p>", "Ba<br></p>"), ""), "Trời tối.\nGió lên.");
}

#[test]
fn the_entry_of_a_left_out_contents_opens_nothing() {
    let page = "<h2 id=\"toc\">Contents</h2><p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a></p><p><a href=\"c.xhtml\">Ba</a></p>";
    let nav = toc(&[("Contents", "Text/p.xhtml#toc"), ("Một", "Text/a.xhtml"), ("Hai", "Text/b.xhtml"), ("Ba", "Text/c.xhtml"), ("Bốn", "Text/d.xhtml")]);
    let files = |p: &'static str| [&[("p.xhtml", p)], &FOUR[..]].concat();
    assert_eq!(read(&files(page), &nav), FOUR_READ);
    let mixed: &str = Box::leak(format!("<p>Lời tựa.</p>{page}<p>Lời cuối.</p>").into_boxed_str());
    assert_eq!(read(&files(mixed), &nav), format!("Lời tựa.\nLời cuối.\n{FOUR_READ}"));
}

#[test]
fn a_contents_with_only_the_numbers_linked_is_left_out() {
    let row = |f: &str, n: &str, t: &str| format!("<p><a href=\"{f}.xhtml\">{n}</a>. {t}</p>");
    let page = format!("<h2>Trong tập này</h2>{}{}{}{}<p>Lời tựa.</p>", row("a", "I", "Cơn bão lớn"), row("b", "II", "Đêm trên sông"), row("c", "III", "Người trở về"), row("d", "IV", "Bến cũ"));
    let files = [&[("p.xhtml", &*page)], &FOUR[..]].concat();
    let nav = toc(&[("I. Cơn bão lớn", "Text/a.xhtml"), ("II. Đêm trên sông", "Text/b.xhtml"), ("III. Người trở về", "Text/c.xhtml"), ("IV. Bến cũ", "Text/d.xhtml")]);
    let out = read(&files, &nav);
    assert!(out.contains("Lời tựa.") && out.matches("Đêm trên sông").count() == 1, "{out}");
}

#[test]
fn a_link_back_to_the_contents_is_not_the_word_above_a_list() {
    let back = |word: &str, rest: &str| format!("<p><a href=\"d.xhtml\">{word}</a></p>{rest}");
    let list = |t: [&str; 3]| format!("<p><a href=\"a.xhtml\">{}</a></p><p><a href=\"b.xhtml\">{}</a></p><p><a href=\"c.xhtml\">{}</a></p>", t[0], t[1], t[2]);
    let choice = back("Mục lục", &format!("<h1>Ngã ba</h1>{}", list(["Rẽ trái", "Rẽ phải", "Quay lại"])));
    assert_eq!(before_four(&choice, "").replace("# ", ""), "Mục lục\nNgã ba\nRẽ trái\nRẽ phải\nQuay lại");
    let index = back("Contents", &format!("<h1>Bảng tra</h1>{}<p>Hết.</p>", list(["Cây", "Biển", "Gió"])));
    assert_eq!(before_four(&index, "").replace("# ", ""), "Contents\nBảng tra\nCây\nBiển\nGió\nHết.");
}

#[test]
fn text_beside_the_list_of_a_declared_page_stays() {
    let toc_here = "<reference type=\"toc\" href=\"Text/p.xhtml\"/>";
    let list = "<p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a></p><p><a href=\"c.xhtml\">Ba</a></p><p><a href=\"d.xhtml\">Bốn</a></p>";
    let foreword = "<h2>Lời tựa</h2><p>Trời tối rồi.</p><p>Gió đã lên.</p><p>Mưa rơi mau.</p>";
    let front = |page: &str| before_four(page, toc_here).replace("# ", "");
    assert!(front(&format!("<h1>Mục lục</h1>{list}{foreword}<p><a href=\"a.xhtml\">Trang sau</a></p>")).starts_with("Lời tựa\nTrời tối rồi.\nGió đã lên.\nMưa rơi mau."));
    let lines: String = (1..=9).map(|n| format!("<p>Câu {n}.</p>")).collect();
    let said: Vec<String> = (1..=9).map(|n| format!("Câu {n}.")).collect();
    assert!(front(&format!("<h1>Nội dung</h1>{lines}{list}")).contains(&said.join("\n")));
    assert!(front(&format!("<p><a href=\"a.xhtml\">Vào đọc</a></p><p>Tặng mẹ tôi.</p><p>Người đã đi xa.</p><h2>Mục lục</h2>{list}")).contains("Tặng mẹ tôi.\nNgười đã đi xa."));
    assert!(front("<p><a href=\"a.xhtml\">Chương trước</a></p><p>Anh ở đâu?</p><p>Ở nhà.</p><p><a href=\"b.xhtml\">Chương sau</a></p>").contains("Anh ở đâu?\nỞ nhà."));
}

#[test]
fn a_part_title_stays_when_the_headings_open_the_chapters() {
    let list = "<p><a href=\"a.xhtml\">Một</a></p><p><a href=\"b.xhtml\">Hai</a></p><p><a href=\"c.xhtml\">Ba</a></p>";
    let page = format!("<h1>Phần một</h1>{list}<p>Lời dẫn.</p>");
    let nav = toc(&[("Phần một", "x/p.xhtml"), ("Một", "x/a.xhtml"), ("Hai", "x/b.xhtml"), ("Ba", "x/c.xhtml")]);
    let out = epub_text(&book(&[&[("p.xhtml", &*page)], &FOUR[..]].concat(), &nav, "", "")).unwrap();
    assert!(out.starts_with("# Phần một\n") && out.contains("Lời dẫn."), "{out}");
}

#[test]
fn many_entries_named_like_a_contents_take_no_time() {
    let pages: Vec<(String, String)> = (0..400).map(|n| (format!("{n}.xhtml"), format!("<p>Contents</p>{}", (1..4).map(|k| format!("<p><a href=\"{}.xhtml\">x</a></p>", (n + k) % 400)).collect::<String>()))).collect();
    let files: Vec<(&str, &str)> = pages.iter().map(|(n, t)| (&**n, &**t)).collect();
    let title = "Contents ".repeat(70);
    let nav = toc(&vec![(&*title, "Text/0.xhtml"); 10_000]);
    let zip = book(&files, &nav, "", "");
    let start = std::time::Instant::now();
    let _ = epub_text(&zip);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn leaves_out_a_contents_printed_between_other_text() {
    let names = ["a", "b", "c", "d", "e", "f"];
    let links: String = names.map(|f| format!("<p><a href=\"{f}.xhtml\">Chương {f}</a></p>")).concat();
    let bodies = names.map(|f| (format!("{f}.xhtml"), format!("<h2>Chương {f}</h2><p>Câu {f}.</p>")));
    let told = names.map(|f| format!("# Chương {f}\nCâu {f}.")).join("\n");
    let entries = names.map(|f| (format!("Chương {f}"), format!("Text/{f}.xhtml")));
    let listed: Vec<(&str, &str)> = [("Mục lục", "Text/p.xhtml#toc")].into_iter().chain(entries.iter().map(|(t, h)| (&**t, &**h))).collect();
    for (page, before) in [
        (format!("<p>Bến sông</p><h2 id=\"toc\">Mục lục</h2>{links}<p>Tặng mẹ.</p>"), "Bến sông\nTặng mẹ.\n"),
        (format!("<h2 id=\"toc\">Mục lục</h2>{links}<p>Tặng mẹ.</p><p>Và cha.</p>"), "Tặng mẹ.\nVà cha.\n"),
        (format!("<p>Bến sông</p><p>Tặng mẹ.</p><p id=\"toc\">Mục lục</p>{links}"), "Bến sông\nTặng mẹ.\n"),
    ] {
        let files: Vec<(&str, &str)> = [("p.xhtml", &*page)].into_iter().chain(bodies.iter().map(|(n, b)| (&**n, &**b))).collect();
        assert_eq!(epub_text(&book(&files, "", "", "")).unwrap(), format!("{before}{told}"), "by headings");
        let by_list = read(&files, &toc(&listed));
        assert_eq!(by_list, format!("{before}{told}"), "by the contents");
    }
}

#[test]
fn a_thin_contents_gives_way_to_many_headings() {
    let chapters = |n: usize| (1..=n).map(|i| format!("<h1>Chương {i}</h1><p>Câu {i}.</p>")).collect::<String>();
    let list = toc(&[("Bìa", "Text/a.xhtml"), ("Nội dung", "Text/b.xhtml")]);
    for (headings, opened) in [(30, 30), (4, 2)] {
        let text = read(&[("a.xhtml", "<p>Bến sông</p>"), ("b.xhtml", &chapters(headings))], &list);
        assert_eq!(text.lines().filter(|l| l.starts_with("# ")).count(), opened, "{text}");
        assert!(text.contains(&format!("Câu {headings}.")));
    }
}

#[test]
fn a_hostile_contents_takes_no_longer_than_a_long_one() {
    let started = std::time::Instant::now();
    let ids: String = (0..100_000).map(|n| format!("<p id=\"i{n}\">x</p>")).collect();
    let nested: String = (0..100_000).map(|n| format!("<li><a href=\"Text/a.xhtml#i{n}\">x{n}</a><ol>")).collect();
    let same = "<li><a href=\"Text/a.xhtml\">x</a></li>".repeat(100_000);
    let links = "<a href=\"b.xhtml\">x</a> ".repeat(200_000);
    let files = [("a.xhtml", &*ids), ("b.xhtml", "<p>B.</p>"), ("c.xhtml", &links)];
    for list in [&nested, &same] {
        epub_text(&book(&files, &format!("<nav epub:type=\"toc\"><ol>{list}</ol></nav>"), "", "")).unwrap();
    }
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}
