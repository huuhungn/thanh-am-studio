use vang::pdf::{pdf_author, pdf_text};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}.pdf", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// What the files of `fixtures/make-pdf.mjs` were made from.
const STORIES: [&str; 3] = [
    "Mẹ tôi kể rằng ngày xưa, ở một làng nhỏ ven sông, có hai anh em sống với nhau rất hòa thuận. Người anh chăm chỉ cày ruộng, người em thì thích thổi sáo dưới gốc đa đầu làng mỗi khi chiều xuống.",
    "“Em ơi, về ăn cơm!” – người anh gọi. Tiếng sáo bay qua những cánh đồng lúa chín, vượt cả con đê, rồi tan vào làn khói bếp.",
    "Quỹ đất ở Đắk Lắk và Bà Rịa – Vũng Tàu tăng 12,5% trong năm 2026. Những hộ nghèo sẽ được hưởng ưu đãi trước ngày 30/6.",
];

/// A file of these objects, the first of which is the catalog.
fn file(objects: &[String], trailer: &str) -> Vec<u8> {
    let (mut out, mut table) = ("%PDF-1.4\n".to_string(), String::new());
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let n = objects.len() + 1;
    let at = out.len();
    (out + &format!("xref\n0 {n}\n0000000000 65535 f \n{table}trailer<</Size {n}/Root 1 0 R{trailer}>>\nstartxref\n{at}\n%%EOF")).into_bytes()
}

/// Pages of 600 by 800 points with lines of (left, top, size, text) in Helvetica.
fn typed(pages: &[Vec<(u32, u32, u32, String)>]) -> Vec<u8> {
    laid("", pages)
}

/// The same with something drawn on every page first.
fn laid(under: &str, pages: &[Vec<(u32, u32, u32, String)>]) -> Vec<u8> {
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 4 + 2 * i)).collect();
    let mut objects = vec!["<</Type/Catalog/Pages 2 0 R>>".into(), format!("<</Type/Pages/Count {}/Kids[{kids}]>>", pages.len()), "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into()];
    for lines in pages {
        let stream = under.to_string() + &lines.iter().map(|(x, y, size, text)| format!("BT /F {size} Tf {x} {} Td ({text}) Tj ET\n", 800 - y)).collect::<String>();
        objects.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>", objects.len() + 2));
        objects.push(format!("<</Length {}>>stream\n{stream}\nendstream", stream.len()));
    }
    file(&objects, "")
}

fn line(y: u32, text: &str) -> (u32, u32, u32, String) {
    (72, y, 12, text.into())
}

#[test]
fn the_author_is_the_one_the_document_names() {
    let named = |info: &str| {
        let objects = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Count 1/Kids[3 0 R]>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]>>", info].map(String::from);
        pdf_author(file(&objects, "/Info 4 0 R"))
    };
    assert_eq!(named("<</Author<FEFF005400F400200048006F00E00069>/Creator(Word)>>"), Some("Tô Hoài".into()));
    assert_eq!(named("<</Author(Nam Cao\\n)>>"), Some("Nam Cao".into()));
    for none in ["<</Author()>>", "<</Creator(Word)>>", "<</Author 5>>"] {
        assert_eq!(named(none), None, "{none}");
    }
    assert_eq!(pdf_author(fixture("book")), None);
}

#[test]
fn a_book_comes_out_as_its_paragraphs_and_chapters() {
    // stories 1 to 3 from the page's number on, all three, and those before it again: see the script
    let page = |n: usize| [&STORIES[n % 3..], &STORIES, &STORIES[..n % 3]].concat().join("\n");
    let expected = format!("# Chương 1\n{}\n{}\n# Chương 2\n{}\n{}", page(1), page(2), page(3), page(4));
    let (text, old) = pdf_text(fixture("book")).unwrap();
    assert_eq!(text, expected);
    assert!(!old);
}

#[test]
fn columns_are_read_one_after_the_other_and_a_list_stays_one() {
    let stories = STORIES.join("\n");
    assert_eq!(pdf_text(fixture("columns")).unwrap().0, format!("# Bản tin làng\n{stories}\n{stories}\nGạo nếp hai cân\nĐậu xanh nửa cân\nLá dong, lạt giang"));
}

#[test]
fn old_fonts_are_known_by_name_or_by_enough_text() {
    let long = "Cộng hòa xã hội chủ nghĩa Việt Nam. Mẹ tôi kể rằng ngày xưa, ở một làng nhỏ ven sông, có hai anh em sống với nhau rất hòa thuận.";
    assert_eq!(pdf_text(fixture("old-font")).unwrap(), (long.into(), true));

    let mut short = fixture("old-name");
    assert_eq!(pdf_text(short.clone()).unwrap(), ("KÝnh göi b¹n, mïa xu©n t\u{ad}¬i.".replace('\u{ad}', ""), false));
    let (from, to) = (b"BeVietnamPro-Regular", b".VnTime-Regular-Subs");
    let at: Vec<usize> = short.windows(from.len()).enumerate().filter(|(_, w)| w == from).map(|(i, _)| i).collect();
    assert!(!at.is_empty());
    for i in at {
        short[i..i + to.len()].copy_from_slice(to);
    }
    assert_eq!(pdf_text(short).unwrap(), ("Kính gửi bạn, mùa xuân tươi.".into(), true));
}

#[test]
fn only_a_line_that_is_certainly_a_running_one_is_dropped() {
    let page = |n: u32, last: &str| vec![(72, 30, 9, "Village tales".into()), (72, 90, 18, format!("Lesson {n}")), line(130, "The brother worked in the fields all day, and the sister"), line(146, last), (290, 770, 9, format!("- {n} -"))];
    let (text, _) = pdf_text(typed(&[page(1, "sang."), page(2, "read."), page(3, "slept."), page(4, "wrote.")])).unwrap();
    let lesson = |n: u32, last: &str| format!("# Lesson {n}\nThe brother worked in the fields all day, and the sister {last}");
    assert_eq!(text, [lesson(1, "sang."), lesson(2, "read."), lesson(3, "slept."), lesson(4, "wrote.")].join("\n"));
    // the same words on two pages only, or numbers that do not count the pages, are text
    let (text, _) = pdf_text(typed(&[page(1, "sang."), vec![(72, 30, 9, "Village tales".into()), line(130, "End of the year."), (290, 770, 9, "1954".into())]])).unwrap();
    assert_eq!((text.matches("Village tales").count(), text.contains("1954")), (2, true), "{text}");
}

#[test]
fn words_cut_by_the_end_of_a_line_are_whole_again() {
    let lines = [line(100, "All we have is the same old infor-"), line(116, "mation that people in Long-"), line(132, "Xuyen know of it.")];
    assert_eq!(pdf_text(typed(&[lines.to_vec()])).unwrap().0, "All we have is the same old information that people in Long-Xuyen know of it.");
}

#[test]
fn a_picture_book_is_text_and_a_scan_with_the_name_of_its_app_is_not() {
    let picture = "q 500 0 0 500 50 250 cm BI /W 1 /H 1 /BPC 8 /CS /G ID x EI Q\n";
    let book = ["Once there was a small cat.", "It lived by the sea.", "One day it saw a boat.", "The end."];
    assert_eq!(pdf_text(laid(picture, &book.map(|t| vec![line(700, t)]))).unwrap().0.matches('.').count(), 4);
    let mut plates = vec![vec![line(700, "A story goes on.")]; 3];
    plates.extend(vec![vec![]; 4]);
    assert!(pdf_text(laid(picture, &plates)).is_err(), "the same line on every page");
    let tales: Vec<_> = (0..7).map(|n| if n % 2 == 0 { vec![] } else { vec![line(700, ["Once.", "Then.", "After that."][n / 2])] }).collect();
    assert!(pdf_text(laid(picture, &tales)).is_ok(), "pages of pictures between those with words");
    let scan: Vec<_> = (1..5).map(|n| vec![line(700, &format!("Scanned with an app {n}"))]).collect();
    assert_eq!(pdf_text(laid(picture, &scan)), Err("PDF_NO_TEXT".into()));
}

#[test]
fn scans_locked_and_broken_files_say_what_they_are() {
    let page = |more: &str| ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Resources<</XObject<</I 5 0 R>>>>/Contents 4 0 R>>", more, "<</Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8/Length 1>>stream\nA\nendstream"].map(String::from);
    let scan = page("<</Length 26>>stream\nq 600 0 0 800 0 0 cm /I Do Q\nendstream");
    assert_eq!(pdf_text(file(&scan, "")), Err("PDF_NO_TEXT".into()));
    let key = "0123456789abcdef".repeat(4);
    assert_eq!(pdf_text(file(&scan, &format!("/ID[<00><00>]/Encrypt<</Filter/Standard/V 2/R 3/Length 128/P -4/O<{key}>/U<{key}>>>"))), Err("PDF_LOCKED".into()));
    for data in [&b""[..], b"%PDF-1.7", b"<!doctype html><p>Not found</p>", &[0; 4096]] {
        assert_eq!(pdf_text(data.to_vec()), Err("INVALID_PDF".into()));
    }
    // cut short or with wrong bytes: any answer, no panic
    let book = fixture("columns");
    for i in 1..24 {
        let _ = pdf_text(book[..book.len() * i / 24].to_vec());
        let mut data = book.clone();
        (0..40).for_each(|k| { let at = (k * 7919 * i + i * 31) % data.len(); data[at] ^= (k + i) as u8; });
        let _ = pdf_text(data);
    }
}
