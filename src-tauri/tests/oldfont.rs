mod common;
use vang::{docx, oldfont::{font, plain, windows_1252, Encoding, Font, Stretch}};

const BASES: [char; 12] = ['a', 'ă', 'â', 'e', 'ê', 'i', 'o', 'ô', 'ơ', 'u', 'ư', 'y'];
const TONES: [&str; 6] = ["", "\u{300}", "\u{309}", "\u{303}", "\u{301}", "\u{323}"];

fn nfc(s: &str) -> String {
    vang::script::nfc(s)
}

/// All 67 letters outside ASCII, small.
fn alphabet() -> Vec<String> {
    BASES.iter().flat_map(|b| TONES.iter().map(move |t| nfc(&format!("{b}{t}")))).filter(|l| !l.is_ascii()).chain(["đ".into()]).collect()
}

/// The codes of `alphabet()`, in its order, read off the published charts.
const TCVN3: [u8; 67] = [
    0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xA8, 0xBB, 0xBC, 0xBD, 0xBE, 0xC6, 0xA9, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCE, 0xCF, 0xD0, 0xD1, 0xAA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xDC, 0xDD, 0xDE, 0xDF,
    0xE1, 0xE2, 0xE3, 0xE4, 0xAB, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xAC, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xF1, 0xF2, 0xF3, 0xF4, 0xAD, 0xF5, 0xF6, 0xF7, 0xF8, 0xF9, 0xFA, 0xFB, 0xFC, 0xFD, 0xFE, 0xAE,
];
const VNI: &str = "aø aû aõ aù aï aê aè aú aü aé aë aâ aà aå aã aá aä eø eû eõ eù eï eâ eà eå eã eá eä ì æ ó í ò oø oû oõ où oï oâ oà oå oã oá oä ô ôø ôû ôõ ôù ôï uø uû uõ uù uï ö öø öû öõ öù öï yø yû yõ yù î ñ";

/// One stretch in `name`'s font, converted.
fn read(name: &str, text: &str) -> String {
    let (mut out, mut s) = (String::new(), Stretch::default());
    s.push(&mut out, text, Some(font(name).unwrap()));
    s.end(&mut out);
    out
}

#[test]
fn every_letter_in_both_encodings_and_both_cases() {
    let letters = alphabet();
    assert_eq!(letters.len(), 67);
    for (letter, (code, vni)) in letters.iter().zip(TCVN3.iter().zip(VNI.split(' '))) {
        // the z makes it no word in either reading, so that only the font counts
        let (tcvn, small, capital) = (windows_1252(&[*code]) + "z", format!("{letter}z"), letter.to_uppercase() + "Z");
        assert_eq!(read(".VnTime", &tcvn), small);
        assert_eq!(read(".VnTimeH", &tcvn), capital);
        assert_eq!(read("VNI-Times", &format!("{vni}z")), small);
        assert_eq!(read("VNI-Times", &format!("{}Z", vni.to_uppercase())), capital);
        // a capital with a small mark, as some keyboards typed it
        assert_eq!(read("VNI-Times", &vni.chars().enumerate().map(|(i, c)| if i == 0 { c.to_uppercase().next().unwrap() } else { c }).chain(['Z']).collect::<String>()), capital);
    }
    // the capitals `.VnTime` itself has
    assert_eq!(read(".VnTime", "¡n ¢u £m ¤ng ¥n ¦u §a"), "Ăn Âu Êm Ông Ơn Ưu Đa");
}

#[test]
fn font_names() {
    let (tcvn, vni) = (|capitals| Some(Font { encoding: Encoding::Tcvn3, capitals }), Some(Font { encoding: Encoding::Vni, capitals: false }));
    for name in [".VnTime", ".vntime", " .VnArial Narrow", ".VnBook-Antiqua", "ABCDEF+.VnTime,Bold", ".VnTime-BoldItalic"] {
        assert_eq!(font(name), tcvn(false), "{name}");
    }
    for name in [".VnTimeH", ".VnArialH", "ABCDEF+.VnTimeH,BoldItalic", ".VnTimeH-Bold", ".VnBook-AntiquaH"] {
        assert_eq!(font(name), tcvn(true), "{name}");
    }
    for name in ["VNI-Times", "vni-helve", "ABCDEF+VNI-Times,Italic"] {
        assert_eq!(font(name), vni, "{name}");
    }
    for name in ["Times New Roman", "Arial", "", "Vni", ".V", "Đ", "UVN Bai Sau", "SVN-Gilroy", "Calibri"] {
        assert_eq!(font(name), None, "{name}");
    }
}

#[test]
fn unicode_text_under_an_old_font_name_stays() {
    for text in ["Cộng hòa xã hội chủ nghĩa Việt Nam", "Em là học sinh, anh có nhà ở quê.", "Mình thì làm gì có tôi", "«Việt Nam» · 5°C", "café Noël", "Cô có bò", "Vie\u{302}\u{323}t Nam"] {
        assert_eq!(read("VNI-Times", &format!("Tiếng Việt đây. {text}")), format!("Tiếng Việt đây. {text}"));
        assert_eq!(read(".VnTime", &format!("Tiếng Việt đây. {text}")), format!("Tiếng Việt đây. {text}"));
    }
    // common words whose VNI spelling only gives itself away by where the tone stands
    assert_eq!(read("VNI-Times", "caù laø nhaø toù ôû sau"), "cá là nhà tó ở sau");
    // words with one reading decide for the words with two, and for the paragraphs after them
    let (mut out, mut s) = (String::new(), Stretch::default());
    let old = font(".VnTime");
    for line in ["Mình đi làm. ", "Cô có. "] {
        s.push(&mut out, line, old);
        s.end(&mut out);
    }
    assert_eq!((out.as_str(), s.changed), ("Mình đi làm. Cô có. ", false));
    // a word corrected with a Unicode keyboard inside old text
    assert_eq!(read(".VnTime", "C«ng việc cña t«i"), "Công việc của tôi");
}

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn word(body: &str, styles: &str) -> (String, bool) {
    let (body, styles) = (format!("<w:document {NS}><w:body>{body}</w:body></w:document>"), format!("<w:styles {NS}>{styles}</w:styles>"));
    docx::read(&common::zip_parts(&[("word/document.xml", body.as_bytes(), true), ("word/styles.xml", styles.as_bytes(), true)])).unwrap()
}

fn run(font: &str, text: &str) -> String {
    let font = if font.is_empty() { String::new() } else { format!(r#"<w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}"/></w:rPr>"#) };
    format!(r#"<w:r>{font}<w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

#[test]
fn a_word_run_in_an_old_font_is_converted() {
    let p = |runs: &[String]| word(&format!("<w:p>{}</w:p>", runs.concat()), "");
    assert_eq!(p(&[run(".VnTime", "Céng hßa x· héi chñ nghÜa ViÖt Nam")]), ("Cộng hòa xã hội chủ nghĩa Việt Nam".into(), true));
    assert_eq!(p(&[run(".VnTimeH", "Céng hßa x· héi chñ nghÜa ViÖt Nam")]), ("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM".into(), true));
    assert_eq!(p(&[run("VNI-Times", "Coäng hoøa xaõ hoäi chuû nghóa Vieät Nam")]), ("Cộng hòa xã hội chủ nghĩa Việt Nam".into(), true));
    // mixed: Unicode runs stay, letters that are the same codes in both included
    assert_eq!(p(&[run("Arial", "Có bò. "), run(".VnTime", "Cã bß. "), run("", "Có bò. "), run("VNI-Helve", "Coù boø.")]), ("Có bò. Có bò. Có bò. Có bò.".into(), true));
    // Word ends runs anywhere: between a letter and its mark, and for a capital from the other font
    assert_eq!(p(&[run("VNI-Times", "Vie"), run("VNI-Times", "ät Nam")]).0, "Việt Nam");
    assert_eq!(p(&[run(".VnTime", "VI"), run(".VnTimeH", "Ö"), run(".VnTime", "T NAM, "), run(".VnTimeH", "¸"), run(".VnTime", "nh")]).0, "VIỆT NAM, Ánh");
    // the soft hyphen is a letter there, and a font marked as a symbol font has its own codes
    assert_eq!(p(&[run(".VnTime", "n&#xAD;íc \u{f076}\u{f0b5}")]).0, "nước và");
    // Unicode text in runs with an old font's name
    assert_eq!(p(&[run(".VnTime", "Cộng hòa có bò")]), ("Cộng hòa có bò".into(), false));
}

#[test]
fn the_font_comes_from_the_run_its_style_the_paragraph_style_or_the_defaults() {
    let font = |f: &str| format!(r#"<w:rPr><w:rFonts w:ascii="{f}" w:hAnsi="{f}"/></w:rPr>"#);
    let theme = r#"<w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:ascii=".VnTime" w:hAnsi=".VnTime"/></w:rPr>"#;
    let styles = format!(
        r#"<w:docDefaults><w:rPrDefault>{}</w:rPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
        <w:style w:type="paragraph" w:styleId="New">{}</w:style><w:style w:type="paragraph" w:styleId="NewChild"><w:basedOn w:val="New"/></w:style>
        <w:style w:type="paragraph" w:styleId="Theme">{theme}</w:style>
        <w:style w:type="character" w:styleId="Vni">{}</w:style><w:style w:type="character" w:styleId="VniChild"><w:basedOn w:val="Vni"/></w:style>"#,
        font(".VnTime"), font("Arial"), font("VNI-Times")
    );
    let p = |style: &str, props: &str, text: &str| word(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/><w:rPr><w:rFonts w:hAnsi="VNI-Times"/></w:rPr></w:pPr><w:r><w:rPr>{props}</w:rPr><w:t>{text}</w:t></w:r></w:p>"#), &styles).0;
    assert_eq!(p("Normal", "", "cã bß"), "có bò");
    assert_eq!(p("Missing", "", "cã bß"), "có bò");
    assert_eq!(p("NewChild", "", "có bò"), "có bò");
    assert_eq!(p("Theme", "", "có bò"), "có bò");
    assert_eq!(p("NewChild", r#"<w:rStyle w:val="VniChild"/>"#, "coù boø"), "có bò");
    assert_eq!(p("Normal", r#"<w:rStyle w:val="VniChild"/><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/>"#, "có bò"), "có bò");
    assert_eq!(p("NewChild", r#"<w:rFonts w:ascii=".VnTime"/>"#, "cã bß"), "có bò");
    // the font before a tracked change is not the current one
    assert_eq!(p("NewChild", r#"<w:rPrChange><w:rPr><w:rFonts w:hAnsi=".VnTime"/></w:rPr></w:rPrChange>"#, "có bò"), "có bò");
    // a table cell and a heading go the same way
    let r = run(".VnTime", "Ch\u{ad}¬ng mét");
    let body = format!(r#"<w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr>{r}</w:p><w:tbl><w:tr><w:tc><w:p>{r}</w:p></w:tc><w:tc><w:p>{r}</w:p></w:tc></w:tr></w:tbl>"#);
    assert_eq!(word(&body, "").0, "# Chương một\nChương một, Chương một");
}

const TEXT: &str = "Mẹ tôi kể rằng ngày xưa, ở một làng nhỏ ven sông, có hai anh em sống với nhau rất hòa thuận. Người anh chăm chỉ cày ruộng, người em thì thích thổi sáo. Mỗi buổi chiều, tiếng sáo bay qua những cánh đồng lúa chín.";

/// `text` as someone typed it for an old font.
fn typed(text: &str, tcvn: bool) -> String {
    let (letters, vni): (Vec<_>, Vec<_>) = (alphabet(), VNI.split(' ').collect());
    text.chars().map(|c| match letters.iter().position(|l| l.chars().eq([c])) {
        Some(i) if tcvn => windows_1252(&[TCVN3[i]]),
        Some(i) => vni[i].into(),
        None => c.into(),
    }).collect()
}

#[test]
fn plain_text_is_converted_only_when_it_is_certain() {
    for tcvn in [true, false] {
        assert_eq!(plain(&typed(TEXT, tcvn)).as_deref(), Some(TEXT));
    }
    // too little to be certain
    assert_eq!(plain("Céng hßa x· héi"), None);
    for other in [
        TEXT,
        "Quả bưởi, cái áo, mùa thu, cây chuối, hoà thuận, khoẻ, thuý, quý, giá, già, gìn giữ, quốc, khuya, yêu, rượu, thuở, tuần, khuỷu.",
        "Em có nhà, có bò, có cá. Mình là mình, làm gì thì làm. Bà già có hai con gà, ba con bò, có vài con cá và có cả quà cho bà.",
        "The café's naïve façade cost £5 — “quite” a lot. Zoë and Chloë agreed, as did Noël, Renée and the rest of the résumé crowd at the exposé soirée.",
        "Où est passé le garçon ? Il a été très occupé à préparer le dîner. Après le café, nous étions déjà à côté de la forêt ; ça m'a plu, même là-bas où l'été était déjà fini. Voilà, c'était à Noël.",
        "Er hört die Vögel über den Dächern. Für Müller wäre es schöner, früher zu gehen; die Tür war natürlich größer als nötig. Jörg fährt täglich über die Brücke.",
        "Så på en gård må vi få gå på ski nå. Å være på fjellet er å få nye krefter. Det går så bra når vi får så mye snø på åsen, på hytta, på vidda og på sjøen.",
        "Það er svo gott að vera á Íslandi. Ég á hús við ána og þú átt bát. Hér er sól, sjór og snjór og ís á fjöllum. Já, það er rétt hjá þér, ó já.",
        "El niño comió piña mañana y también bebió café. ¿Qué más quería él? Sí, señor, así está. Él dirá que sí, tú dirás que no, y yo sé que mamá está allí.",
        "Não há pão nem maçã. Você já está lá? Só há três lições, então não são difíceis. É à noite que o avô vê a avó.",
        "fn main() { let s = \"é\"; /* ñ ü ö */ println!(\"{s} § © ® ± µ ¶ · ¸ ¹ º » ¼ ½ ¾\"); }\n// à è ì ò ù\nconst A: &[u8] = b\"\\xE9\";",
        "¸ · µ ¶ ¹ ¨ » ¼ ½ ¾ Æ © Ç È É Ê Ë",
        "",
    ] {
        assert_eq!(plain(other), None, "{other}");
    }
}

#[test]
fn text_files_in_an_old_encoding_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let read = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        vang::read_text(path.to_string_lossy().into_owned()).map(|d| (d.text, d.old_font))
    };
    for tcvn in [true, false] {
        let typed = typed(TEXT, tcvn);
        assert_eq!(read("a.txt", format!("\u{feff}{typed}").as_bytes()), Ok((TEXT.into(), true)));
        // before UTF-8 the file had one byte for each letter
        assert_eq!(read("a.srt", &typed.chars().map(|c| c as u8).collect::<Vec<_>>()), Ok((TEXT.into(), true)));
        assert_eq!(read("a.csv", typed.as_bytes()), Ok((typed.clone(), false)));
    }
    assert_eq!(read("a.txt", "\u{feff}Em có nhà.".as_bytes()), Ok(("Em có nhà.".into(), false)));
    assert!(read("a.txt", b"caf\xe9").unwrap_err().starts_with("UTF8_REQUIRED"));
}
