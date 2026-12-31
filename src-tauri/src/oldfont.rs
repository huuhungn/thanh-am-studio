//! Vietnamese typed for the fonts from before Unicode, turned into Unicode (NFC). Such text is stored as Windows-1252
//! letters that only look right in its own fonts: `Céng hßa` in `.VnTime` shows as `Cộng hòa`. The tables are written from
//! the published encodings: VN3 of the national standard TCVN 5712:1993 ("ABC", the `.Vn...` fonts), and VNI for Windows
//! (the `VNI-...` fonts), a base letter followed by a letter that stands for its marks.
use crate::script::nfc;
use icu_normalizer::DecomposingNormalizerBorrowed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Tcvn3,
    Vni,
}

/// What a font of that time does to its text: `capitals` are the `.Vn...H` fonts, which draw small letters as capitals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Font {
    pub encoding: Encoding,
    pub capitals: bool,
}

/// The old font a name stands for, also as PDF files write it (`ABCDEF+.VnTimeH,Bold`), or None for any other font.
pub fn font(name: &str) -> Option<Font> {
    let name = name.trim();
    let name = name.split_once('+').filter(|(tag, _)| tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase())).map_or(name, |(_, rest)| rest);
    let starts = |with: &str| name.get(..with.len()).is_some_and(|s| s.eq_ignore_ascii_case(with));
    if starts("VNI-") || starts("VNI ") {
        return Some(Font { encoding: Encoding::Vni, capitals: false });
    }
    let mut family = name;
    while let Some(shorter) = ["Bold", "Italic", ",", "-", " "].iter().find_map(|end| family.strip_suffix(end)) {
        family = shorter;
    }
    starts(".Vn").then(|| Font { encoding: Encoding::Tcvn3, capitals: family.ends_with('H') })
}

/// TCVN 5712:1993, VN3: the letters of the codes 0xA0 to 0xFF; `_` is a code without one.
const TCVN3: &str = "_ĂÂÊÔƠƯĐăâêôơưđ______àảãáạ_ằẳẵắ_______ặầẩẫấậè_ẻẽéẹềểễếệìỉ___ĩíịò_ỏõóọồổỗốộờởỡớợù_ủũúụừửữứựỳỷỹýỵ_";
/// VNI for Windows: the letters that stand for another one by themselves...
const VNI_LETTERS: [(char, char); 8] = [('ô', 'ơ'), ('ö', 'ư'), ('ñ', 'đ'), ('æ', 'ỉ'), ('ó', 'ĩ'), ('ò', 'ị'), ('î', 'ỵ'), ('Î', 'Ỵ')];
/// ...and those that put marks on the letter before them, with the letters each may follow.
const VNI_MARKS: [(char, &str, &str); 17] = [
    ('ø', "\u{300}", "aeouyôö"), ('ù', "\u{301}", "aeouyôö"), ('û', "\u{309}", "aeouyôö"), ('õ', "\u{303}", "aeouyôö"), ('ï', "\u{323}", "aeouyôö"),
    ('â', "\u{302}", "aeo"), ('à', "\u{302}\u{300}", "aeo"), ('á', "\u{302}\u{301}", "aeo"), ('å', "\u{302}\u{309}", "aeo"), ('ã', "\u{302}\u{303}", "aeo"), ('ä', "\u{302}\u{323}", "aeo"),
    ('ê', "\u{306}", "a"), ('è', "\u{306}\u{300}", "a"), ('é', "\u{306}\u{301}", "a"), ('ú', "\u{306}\u{309}", "a"), ('ü', "\u{306}\u{303}", "a"), ('ë', "\u{306}\u{323}", "a"),
];

fn small(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn decode(word: &[(char, bool)], encoding: Encoding) -> String {
    let mut out = String::with_capacity(word.len() * 2);
    let mut before = ' '; // the small form of the letter a VNI mark would follow
    for &(c, _) in word {
        match encoding {
            Encoding::Tcvn3 => out.push((c as u32).checked_sub(0xA0).and_then(|i| TCVN3.chars().nth(i as usize)).filter(|l| *l != '_').unwrap_or(c)),
            Encoding::Vni => {
                let low = small(c);
                if let Some((_, marks, _)) = VNI_MARKS.iter().find(|m| m.0 == low && m.2.contains(before)) {
                    out.push_str(marks);
                    before = ' ';
                    continue;
                }
                before = low;
                match VNI_LETTERS.iter().find(|l| l.0 == low) {
                    Some((_, letter)) if c == low => out.push(*letter),
                    Some((_, letter)) => out.extend(letter.to_uppercase()),
                    None => out.push(c),
                }
            }
        }
    }
    if encoding == Encoding::Vni { nfc(&out) } else { out }
}

const FRONT: [char; 4] = ['e', 'ê', 'i', 'y'];
const ONSETS: [&str; 28] = [
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh", "nh", "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];
const RIMES: &str = " a ac ach ai am an ang anh ao ap at au ay ăc ăm ăn ăng ăp ăt âc âm ân âng âp ât âu ây e ec em en eng eo ep et \
ê êch êm ên ênh êp êt êu i ia ich im in inh ip it iu iêc iêm iên iêng iêp iêt iêu o oa oac oach oai oam oan oang oanh oao oap oat oay \
oăc oăm oăn oăng oăt oc oe oen oeo oet oi om on ong ooc oong op ot ô ôc ôi ôm ôn ông ôp ôt ơ ơi ơm ơn ơp ơt \
u ua uân uâng uât uây uc uê uêch uênh ui um un ung uôc uôi uôm uôn uông uôt up ut uơ uy uya uych uyn uynh uyên uyêt uyt uyu \
ư ưa ưc ưi ưm ưng ưt ưu ươc ươi ươm ươn ương ươp ươt ươu y yêm yên yêng yêt yêu ";

/// Whether `word` can be a Vietnamese syllable, by its spelling.
pub(crate) fn syllable(word: &str) -> bool {
    if word.len() > 40 {
        return false;
    }
    let (mut tone, mut toned, mut at, mut letters) = (None, 0usize, 0usize, String::new());
    for c in DecomposingNormalizerBorrowed::new_nfd().normalize(word).chars() {
        match c {
            '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}' => {
                if tone.replace(c).is_some() {
                    return false;
                }
                toned = at;
            }
            _ => {
                at += usize::from(!('\u{300}'..='\u{36f}').contains(&c));
                letters.extend(c.to_lowercase());
            }
        }
    }
    let letters = nfc(&letters);
    // a syllable that ends in a stop has one of two tones
    if (letters.ends_with(['c', 'p', 't']) || letters.ends_with("ch")) && !matches!(tone, Some('\u{301}' | '\u{323}')) {
        return false;
    }
    // `cá` in VNI is `caù`, whose tone stands where Vietnamese never puts it: on the last of two vowels, but for these
    let last = tone.is_some() && toned == letters.chars().count() && letters.ends_with(['a', 'i', 'o', 'u', 'y']);
    ONSETS.iter().any(|onset| {
        letters.strip_prefix(onset).is_some_and(|rime| {
            let front = rime.starts_with(FRONT);
            let fits = match *onset {
                "k" | "gh" | "ngh" => front,
                "c" | "ng" => !front,
                "g" => !front || rime.starts_with('i'),
                _ => true,
            };
            let misplaced = last && rime.chars().count() > 1 && !matches!(rime, "oa" | "oe" | "uy");
            fits && !misplaced && !rime.is_empty() && !rime.contains(' ') && RIMES.contains(&format!(" {rime} "))
        })
    })
}

/// A letter no old font's text has: the encodings above only use the codes of Windows-1252.
fn beyond(c: char) -> bool {
    c > '\u{ff}' && (c.is_alphabetic() && !matches!(c, 'Œ' | 'œ' | 'Š' | 'š' | 'Ž' | 'ž' | 'Ÿ' | 'ƒ' | 'ˆ') || ('\u{300}'..='\u{36f}').contains(&c))
}

#[derive(PartialEq)]
enum Reads {
    Old,
    Unicode,
    Either,
}

/// How a word labelled with an old font has to be read: people change fonts around, so the name alone proves little.
fn reads(raw: &str, decoded: &str) -> Reads {
    if raw.contains(beyond) {
        return Reads::Unicode;
    }
    if raw == decoded || !raw.contains(char::is_alphabetic) {
        return Reads::Either;
    }
    match (syllable(raw.trim_matches(['«', '»', '·'])), syllable(decoded)) {
        (true, false) => Reads::Unicode,
        (false, true) => Reads::Old,
        _ => Reads::Either,
    }
}

fn between(c: char) -> bool {
    c.is_whitespace() || c.is_ascii_punctuation() || ('\u{2000}'..='\u{206f}').contains(&c)
}

/// One stretch of text in old fonts of one encoding (runs end anywhere, also between a letter and its mark), and what the
/// text before it turned out to be.
pub struct Stretch {
    encoding: Encoding,
    text: Vec<(char, bool)>,
    old: bool,
    /// Some text was converted.
    pub changed: bool,
}

impl Default for Stretch {
    fn default() -> Self {
        Stretch { encoding: Encoding::Tcvn3, text: Vec::new(), old: true, changed: false }
    }
}

impl Stretch {
    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Adds text in `font` to `out`: at once in any font but the old ones, else when its stretch ends (see `end`).
    pub fn push(&mut self, out: &mut String, text: &str, font: Option<Font>) {
        match font {
            None => {
                self.end(out);
                out.push_str(text);
            }
            Some(f) => {
                if f.encoding != self.encoding {
                    self.end(out);
                    self.encoding = f.encoding;
                }
                // a font marked as a symbol font has its codes in the private use area
                self.text.extend(text.chars().map(|c| (char::from_u32((c as u32).wrapping_sub(0xF000)).filter(|_| ('\u{f020}'..='\u{f0ff}').contains(&c)).unwrap_or(c), f.capitals)));
            }
        }
    }

    /// Ends the stretch and adds it to `out`. A word that is Vietnamese in one reading only gets that one; the others go
    /// with most of those in the stretch or, without any, with the text before it.
    pub fn end(&mut self, out: &mut String) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        let mut words = Vec::new();
        let (mut old, mut unicode) = (0usize, 0usize);
        for word in text.chunk_by(|a, b| between(a.0) == between(b.0)) {
            let raw: String = word.iter().map(|c| c.0).collect();
            let decoded = if raw.is_ascii() || between(word[0].0) { raw.clone() } else { decode(word, self.encoding) };
            let kind = reads(&raw, &decoded);
            match kind {
                Reads::Old => old += 1,
                Reads::Unicode => unicode += 1,
                Reads::Either => {}
            }
            words.push((raw, decoded, kind, word));
        }
        if old != unicode {
            self.old = old > unicode;
        }
        for (raw, mut decoded, kind, word) in words {
            if kind == Reads::Unicode || kind == Reads::Either && !self.old {
                out.push_str(&raw);
                continue;
            }
            // only the `.Vn...H` fonts have capitals, and theirs is the encoding with one code for each letter
            if word.iter().any(|c| c.1) {
                decoded = decoded.chars().zip(word).flat_map(|(c, w)| if w.1 { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }).collect();
            }
            self.changed |= decoded != raw;
            out.push_str(&decoded);
        }
    }
}

/// The Unicode text of a plain text in an old encoding, or None when it is anything else. There is no font to go by here,
/// so nearly every word has to be Vietnamese once converted, and hardly any before.
pub fn plain(text: &str) -> Option<String> {
    if text.is_ascii() || text.contains(beyond) {
        return None;
    }
    [Encoding::Tcvn3, Encoding::Vni].into_iter().find_map(|encoding| {
        let (mut words, mut good, mut marked, mut marked_good, mut already) = (0usize, 0usize, 0usize, 0usize, 0usize);
        for raw in text.split(between).filter(|w| w.contains(|c: char| c.is_alphabetic() || !c.is_ascii())).take(5000) {
            let decoded = decode(&raw.chars().map(|c| (c, false)).collect::<Vec<_>>(), encoding);
            let ok = syllable(&decoded);
            words += 1;
            good += usize::from(ok);
            if decoded != raw {
                marked += 1;
                marked_good += usize::from(ok);
                already += usize::from(syllable(raw));
            }
        }
        if marked < 10 || marked_good * 10 < marked * 9 || already * 2 > marked || good * 10 < words * 7 {
            return None;
        }
        let (mut out, mut stretch) = (String::with_capacity(text.len() * 3 / 2), Stretch::default());
        stretch.push(&mut out, text, Some(Font { encoding, capitals: false }));
        stretch.end(&mut out);
        Some(out)
    })
}

/// Windows-1252, the code page these texts were saved in when their file is not UTF-8.
pub fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { HIGH.chars().nth(b as usize - 0x80).unwrap_or(' ') } else { b as char }).collect()
}
