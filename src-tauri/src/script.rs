//! What the app's window does to text before a voice reads it and to a transcript before it is saved, for `vang-cli`: a port of the rules in
//! src/domain.ts, where each one is explained. The patterns are the same ones, run by an ECMAScript engine, and tests/fixtures/script.json holds
//! texts both sides must treat alike (src/script.test.ts and tests/script.rs), so change the two files together.
use regress::{Match,Regex};
use serde_json::Value;
use std::collections::{BTreeMap,HashMap};

macro_rules! re{($flags:expr,$($part:expr),+)=>{{static RE:std::sync::LazyLock<Regex>=std::sync::LazyLock::new(||Regex::with_flags(&[$($part),+].concat(),$flags).expect("pattern"));&*RE}}}
const PAUSE:&str=r"\[\s*(?:(?:nghỉ|pause)(?![\p{L}\p{N}_])[^\]]*|nghi\s*(?:\d[^\]]*)?)\]";
const CUE:&str=r"\[\s*(?:chuckle|cười|cuoi|sigh|thở dài|tho dai|clear throat|hắng giọng|hang giong)\s*\]";
const UNIT_TAIL:&str=r"(?:[²³]|\/(?:h|s|l|ha|[cdkm]?m[23²³]?)(?![\p{L}\p{N}]))";
const PRICE:&str=r"\d{1,3}(?:[.,]\d{3})+";
const DASH:&str=r"[ \t]*[-–][ \t]*";
const MONEY:&str=r"[ \t]*(?:[₫đ]|đồng)(?!\p{L})";
const TO:&str=r"(?:[-–—]|[ \t]+[-–—][ \t]+)";
const ALONE:&str=r"(?<![\p{L}\p{M}\d.,/:_–—-])";
const NUM:&str=r"\d+(?:[.,]\d+)*";
const CLOCK:&str=r"\d{1,2}(?:h(?:\d{2})?|:\d{2})";
const ENDS:&str=r"(?![\p{L}\p{M}\d²³:])";
const CHOICE:&str="(?:anh|chị|em|ông|bà|cô|chú|bác|cậu|mợ|dì|thím|cháu|con|bố|mẹ|ba|má|cha|bạn|thầy|vợ|chồng|nội|ngoại|nam|nữ|trai|gái|và|hoặc|hay|có|không|đúng|sai|được|chưa|rồi)";
const ISO:&str=r"(?:1[5-9]|20)\d{2}([/-])\d{1,2}\2\d{1,2}(?!\d)";
const DAY_CUE:&str=r"(?<![\p{L}\p{M}])((?:ngày(?<!(?:mỗi|một|hàng|hằng)[ \t]+ngày)|hôm|mùng|mồng|tết|dịp|tuần(?<!(?:mỗi|một|hàng|hằng)[ \t]+tuần)|hạn|(?:lễ|lịch)(?:[ \t]+\p{L}+)?:?)[ \t]+(?:từ[ \t]+)?|(?<!(?:t[ỷỉ] lệ|sĩ số|trung bình)(?:[ \t]+|[ \t]*:[ \t]*))(?:từ|nghỉ|trong|diễn ra)[ \t]+)";
const SEP:&str=r"\)?[ \u00a0.–-]?";
const WHOLE:&str=r"(?:(?<![\p{L}\p{M}])(?:";
const LINKED:&str=r"|(?:từ|đến|tới|và|hay|là|còn|xuống|bằng)[ \t]+))";
const MEASURE:&str=r"(?:(?:lỗ|biển|thay đổi|biến động)(?:[ \t]+|[ \t]*[:(][ \t]*)|(?:lệch|độ sâu|độ cao|mực nước|số dư|nhuận|sai số|cân bằng dịch)(?:[ \t]+|(?:[ \t]+\p{L}+){0,4}[ \t]*[:(][ \t]*))";
const LOOSE:&str=r"(?<![\p{L}\p{M}\d.,/_–—)%°²³-])(?<!\d[ \t]?(?!(?:đến|tới|và|hay|là|còn)[ \t])[\p{L}°%²³$€]{0,4}[ \t])";
const MARK_AHEAD:&str=r"(?=\[[^\]]{0,60}\])";
const SUM:&str="[=+×÷≈≠≤≥±√]";
const POWER_NUM:&str=r"(?<![\p{L}\p{M}\p{N}.,/:_])(?!(?:1[5-9]|20)\d\d[²³])\d{1,4}(?:[.,]\d{1,2})?|(?<![\p{L}\p{M}])[A-Z]{1,2}";
pub const NARRATOR:&str="Người dẫn";
/// Characters a segment holds at most, counted as JavaScript does (UTF-16 units).
const MAX:usize=500;

// ---- JavaScript's idea of white space, length and replacement ------------------------------------------------------------------------
fn space(c:char)->bool{(c.is_whitespace()&&c!='\u{85}')||c=='\u{feff}'}
fn trim(s:&str)->&str{s.trim_matches(space)}
fn len(s:&str)->usize{s.encode_utf16().count()}
fn collapse(s:&str)->String{let mut out=String::with_capacity(s.len());for c in s.chars(){if !space(c){out.push(c)}else if !out.ends_with(' '){out.push(' ')}}out}
pub fn nfc(s:&str)->String{icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(s).into_owned()}
/// The text of group `i`, "" when it took no part.
fn group<'t>(m:&Match,s:&'t str,i:usize)->&'t str{m.group(i).map_or("",|r|&s[r])}
fn sub(re:&Regex,s:&str,f:impl Fn(&dyn Fn(usize)->String)->String)->String{let (mut out,mut at)=(String::with_capacity(s.len()),0);for m in re.find_iter(s){out.push_str(&s[at..m.start()]);out.push_str(&f(&|i|group(&m,s,i).to_string()));at=m.end();}out.push_str(&s[at..]);out}
fn put(re:&Regex,s:&str,with:&str)->String{sub(re,s,|_|with.into())}
fn has(re:&Regex,s:&str)->bool{re.find(s).is_some()}

// ---- What the engine is given to say ---------------------------------------------------------------------------------------------------
fn pause()->&'static Regex{re!("iu",PAUSE)}
fn spoken_text(s:&str)->String{trim(&collapse(&put(re!("iu",CUE),&put(pause(),s," ")," "))).to_string()}
/// What stands for a break between scenes until `chunks` has marked the one before it.
const SCENE:&str="⁂";
fn scene_break()->&'static Regex{re!("mu",r"^[ \t]*(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|⁂)[ \t\r]*$")}
fn read_powers(s:&str)->String{
 if !s.contains(['²','³']){return s.into()}
 let s=put(re!("u",r"(?<=(?<![\p{L}\p{M}])m\/s)²"),s," bình phương");
 let power=re!("u","(?:(?:",POWER_NUM,r")(?=[²³][ \t]{0,3}(?:",SUM,"|[−–-]))|(?<=",SUM,r"[ \t]{0,3}|[ \t][−–-][ \t]{1,3})(?!\d{3})(?:",POWER_NUM,r")|(?<![\p{L}\p{M}])[a-ln-zα-ω]|(?<=",SUM,r"[ \t]{0,3}[\d.,/½]{0,6}[ \t]?)(?![cdk]?m[²³])[a-zα-ω]{2,3}|(?<=[+×÷−–-][ \t]{0,3}[\p{L}\d]{1,6}[ \t]{0,3}|\([a-zα-ω\d]{1,3})\))[²³](?![¹²³⁰⁴-⁹])(?=([\p{L}\p{N}(])?)");
 sub(re!("mu",r"^[^\n]*[²³][^\n]*$"),&s,|line|if !has(re!("u",r"[^\s=+][ \t]{0,3}",SUM,"|√"),&line(0)){line(0)}else{sub(power,&line(0),|g|{
  let m=g(0);let (base,square)=m.strip_suffix('²').map_or_else(||(m.trim_end_matches('³'),false),|b|(b,true));
  let base=if has(re!("u","^[a-zα-ω]+$"),base){base.chars().map(String::from).collect::<Vec<_>>().join(" ")}else{base.into()};
  format!("{base} {}{}",if square{"bình phương"}else{"mũ ba"},if g(1).is_empty(){""}else{" "})})})
}
fn strip_book(s:&str)->String{
 let s=put(scene_break(),&read_powers(s),"");
 let s=put(re!("u",r#"(?<=[\p{L}\p{N}.,;:!?"'”’…)])\[\d{1,3}\]"#),&s,"");
 put(re!("u",r"[¹⁰⁴-⁹]|(?<!(?<![\p{L}\p{M}])[kcdm]?m)[²³]"),&s,"")
}
fn strip_markup(s:&str)->String{
 let s=sub(re!("u",r"\*\*(?=\S)([\s\S]*?\S)\*\*"),&strip_book(s),|g|g(1));
 let s=put(re!("imu",r"^[ \t]*>[ \t]+(?=\d[\d.,]*[ \t]*(?:%|°C|tuổi|kg|g|[kcm]?m[2²]?|k|nghìn|ngàn|tr|triệu|tỷ|tỉ|đ|đồng|năm|tháng|ngày|giờ|phút|điểm|người)[ \t]*$)"),&s,"lớn hơn ");
 let s=put(re!("mu",r"^[ \t]*(?:#{1,6}|>|\*)[ \t]+"),&s,"");
 let s=sub(re!("u",r"(?<![*\p{L}\p{N}])\*(?=[^\s*])([^*\n]*[^\s*]|)\*(?![*\p{L}\p{N}])"),&s,|g|g(1));
 let s=sub(re!("u",r"\[([^\]\n]+)\]\((?:https?:|www\.)[^)\s]*\)"),&s,|g|g(1));
 let s=put(re!("iu",r#"<[^\s<>:@]*(?::\/\/|@)[^\s<>]*>|<\/(?!en>)[a-z][^<>]*>|(?<![\p{L}\p{M}\p{N}])<(?!en>)[a-z][^<>]*>|<(?!en>)[a-z][\w:.-]*(?:\s+[a-z][\w:-]*\s*=\s*(?:"[^"<>]*"|'[^'<>]*'|[^\s<>"']+))*\s*\/?>"#),&s," ");
 put(re!("u",r"\{\\[^}]*\}|♪"),&s," ")
}
/// Whether there is anything to say; the engine refuses marks, markup and pauses alone.
pub fn has_words(s:&str)->bool{let word=re!("u",r"[\p{L}\p{N}]");has(word,s)&&(len(s)>MAX||has(re!("u",r"^\s*[\p{L}\p{N}]"),s)||has(word,&put(pause(),&strip_markup(&nfc(s)),"")))}

/// The pronunciation dictionary, ready to look up: whole words only, the longest entry first, keys in NFC like the text.
pub struct Dictionary(HashMap<char,Vec<(String,String,bool,bool)>>);
impl Dictionary{
 pub fn new(entries:&Value)->Self{
  let word=|s:&str|has(re!("u",r"^[\p{L}\p{M}\p{N}]$"),s);let mut readings=BTreeMap::new();let mut all:Vec<(&String,&str)>=entries.as_object().into_iter().flatten().filter_map(|(k,v)|Some((k,v.as_str()?))).filter(|(k,_)|!k.is_empty()).collect();
  // Of two spellings of one key the NFC one, sorted last, wins.
  all.sort_by_key(|(k,_)|**k==nfc(k));for (k,v) in all{readings.insert(fix_eth(&nfc(k)),v.to_string());}
  let mut by:HashMap<char,Vec<_>>=HashMap::new();
  for (k,v) in readings{let (first,last)=(k.chars().next().unwrap(),k.chars().last().unwrap());let bounds=(word(&first.to_string()),word(&last.to_string()));by.entry(first).or_default().push((k,v,bounds.0,bounds.1));}
  for keys in by.values_mut(){keys.sort_by_key(|k|std::cmp::Reverse(len(&k.0)));}
  Self(by)
 }
 fn apply(&self,s:&str)->String{
  if self.0.is_empty(){return s.into()}
  let word=|c:Option<char>|c.is_some_and(|c|has(re!("u",r"[\p{L}\p{M}\p{N}]"),c.encode_utf8(&mut [0;4])));
  let (mut out,mut at,mut before)=(String::with_capacity(s.len()),0,None);
  while let Some(c)=s[at..].chars().next(){
   let hit=self.0.get(&c).and_then(|keys|keys.iter().find(|(k,_,head,tail)|s[at..].starts_with(k.as_str())&&!(*head&&word(before))&&!(*tail&&word(s[at+k.len()..].chars().next()))));
   let end=match hit{Some((k,v,..))=>{out.push_str(v);at+k.len()},None=>{out.push(c);at+c.len_utf8()}};
   before=s[..end].chars().next_back();at=end;}
  out
 }
}

/// The text a job sends: dictionary, number, unit and markup rules on the spoken parts, pause marks and cues as they are.
pub fn normalize(s:&str,dictionary:&Dictionary)->String{
 let s=fix_eth(&nfc(s));let (mut out,mut at)=(String::with_capacity(s.len()),0);
 for m in re!("iu",PAUSE,"|",CUE).find_iter(&s){out.push_str(&normalize_spoken(&s[at..m.start()],dictionary));out.push_str(&s[m.range()]);at=m.end();}
 out.push_str(&normalize_spoken(&s[at..],dictionary));out
}
fn fix_eth(s:&str)->String{
 if !s.contains(['\u{d0}','\u{f0}']){return s.into()}
 let s=sub(re!("u",r"(?<![\p{L}\p{M}])[B-DF-HJ-NP-TV-Z\u00d0]*\u00d0"),s,|g|g(0).replace('\u{d0}',"Đ"));
 put(re!("u",r"(?<![\p{L}\p{M}/])\u00f0(?=\p{L})"),&s,"đ")
}
// Numbers are at most 15 digits here, and one that is missing counts as 0.
fn int(s:String)->u32{s.parse().unwrap_or(0)}
fn is_day(d:u32,m:u32)->bool{d>0&&(1..=12).contains(&m)&&d<=[31,29,31,30,31,30,31,31,30,31,30,31][m as usize-1]}
fn day_month(d:u32,m:u32)->String{if m==4{format!("{d} tháng tư")}else{format!("{d} tháng {m}")}}
fn full_year(yy:u32,born:bool)->u32{use chrono::Datelike;if !born&&(30..40).contains(&yy){return yy}yy+if yy<(if born{chrono::Local::now().year() as u32%100+1}else{30}){2000}else{1900}}
fn dots(n:&str)->String{n.char_indices().fold(String::new(),|mut out,(i,c)|{if i>0&&(n.len()-i).is_multiple_of(3){out.push('.');}out.push(c);out})}
fn digits(s:&str)->String{s.chars().filter(char::is_ascii_digit).collect()}
/// Digits of a phone number without its 0 or 84, in groups the engine reads one by one; groups typed that way already are kept.
fn phone_groups(n:&str)->[&str;3]{let (a,b)=if n.starts_with("24")||n.starts_with("28"){(2,6)}else{(3,6)};[&n[..a],&n[a..b],&n[b..]]}
fn read_numbers(s:&str)->String{
 if !s.contains(|c:char|c.is_ascii_digit()){return s.into()}
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}\d+]|\d[.,])((?:hotline|tổng đài|đầu số)[ \t]+)?(?<![\p{L}\p{M}\d+])(?:\((?=0\d{2,3}\)))?(0(?:[35789]\d(?:",SEP,r"\d){7}|2\d(?:",SEP,r"\d){8}))(?![.,:]?\d|/[1-9]|[–-]\d{1,2}(?!\d)|[ \u00a0][1-9]\d{2})"),s,|g|{let (cue,d)=(g(1),digits(&g(2)));if d==g(0)[cue.len()..]{return g(0)}let mut typed=put(re!("",r"\D+"),&g(2)," ");if !has(re!("",r"^\d{3,4}(?: \d{3,4}){2}$"),&typed){typed=format!("0{}",phone_groups(&d[1..]).join(" "));}if cue.is_empty(){typed}else{let (a,rest)=typed.split_once(' ').unwrap_or_default();format!("{cue}({a}) {rest}")}});
 let s=put(re!("",r"(?<=\d{3})\/(?=0\d{2,3} \d{3,4} \d{3,4}(?!\d))"),&s,", ");
 let s=sub(re!("u",r"(?:\(\+84\)|\+84)[ \u00a0.–-]?(?:\(0\)[ \u00a0]?)?\(?((?:[35789](?:",SEP,r"\d){8}|2(?:",SEP,r"\d){9}))(?![.,]?\d)"),&s,|g|if has(re!("",r"^\+(?:\d+|84(?: \d{2,4}){2,4}|84(?:[.–-]\d{2,4}){2,4})$"),&g(0)){g(0)}else{format!("+84 {}",phone_groups(&digits(&g(1))).join(" "))});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])((?:hotline|tổng đài|đầu số|gọi|điện thoại|liên hệ|s?đt|cskh)[ \t]*:?[ \t]+(?:số[ \t]+)?)(1[89]00(?:[ .–-]?\d){4}(?:(?:[ .–-]?\d){2})?)(?![.,]?\d|[ .–-]\d)"),&s,|g|g(1)+&digits(&g(2)));
 let s=sub(re!("u",r"(?<![\p{L}\p{M}\d.,/:_-])(",ISO,")",DASH,"(?=",ISO,")"),&s,|g|format!("{} đến ",g(1)));
 let s=sub(re!("u",r"((?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)?(?<![\p{L}\p{M}\d.,/:_-])((?:1[5-9]|20)\d{2})([/-])(\d{1,2})\3(\d{1,2})(?![\p{L}\p{M}\d]|[.,/:-]\d|\/)(?<!(?:[Ss]ố|[Nn]hà|chỉ|[Hh]ẻm|[Nn]gõ|[Kk]iệt|[Đđ]ường|(?<![\p{L}\p{M}])(?:[Ởở]|[Tt]ại))[ \t:]+[\d/-]+)(?!(?<=(?<!(?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)\b\d{4}\/[\d/]+)[ \t]+(?:đường|phố|hẻm|ngõ|ngách|kiệt|phường)(?![\p{L}\p{M}]))(?!(?<=(?<!(?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)\b\d{4}\/(?:[1-9]\/\d+|\d+\/[1-9]))[ \t]+\p{Lu})"),&s,|g|{let (d,m)=(int(g(5)),int(g(4)));if !is_day(d,m){return g(0)}format!("{}{} năm {}",if g(1).is_empty(){"ngày ".into()}else{g(1)},day_month(d,m),g(2))});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])((?:sinh(?:[ \t]+vào)?(?:[ \t]+ngày)?|ngày|hôm|sáng|trưa|chiều|tối|đêm|khuya)[ \t]+)(\d{1,2})([./-])(\d{1,2})\3(\d{2})(?:([ \t]*(?:đến|tới|[-–])[ \t]*)(\d{1,2})\3(\d{1,2})\3(\d{2}))?(?![\p{L}\p{M}\d]|[.,/-]\d)"),&s,|g|{
  let n=|i|int(g(i));let to=!g(6).is_empty();if !is_day(n(2),n(4))||(to&&!is_day(n(7),n(8))){return g(0)}
  let end=if to{format!(" đến ngày {} năm {}",day_month(n(7),n(8)),full_year(n(9),false))}else{String::new()};
  format!("{}{}{} năm {}{end}",g(1),if has(re!("iu",r"(?:ngày|hôm)[ \t]+$"),&g(1)){""}else{"ngày "},day_month(n(2),n(4)),full_year(n(5),has(re!("iu","^sinh"),&g(1))))});
 let weak=re!("iu",r"^(?:từ|nghỉ|trong|diễn ra)[ \t]+$");
 let s=sub(re!("iu",DAY_CUE,r"(\d{1,2})",DASH,r"(\d{1,2})/(\d{1,2})(?![\p{L}\p{M}\d²³]|[ \t]*[/%]|[.,:-]\d)(?=[ \t]+((?:ngày|tuần|tháng)(?![ \t]+(?:nào|này|nay|sau|tới|đó|trong)(?![\p{L}\p{M}]))|(?:giờ|phút|giây|tiếng|buổi|tiết|điểm|câu|lớp|trường hợp|dân số)|(?<=/1[ \t]+)(?:người|em|bạn|học sinh|sinh viên|học viên|giáo viên|nhân viên|ca|phòng|nhóm|tổ|đội|bàn|hộ|suất|phần|lần|trận|bài|bộ|hộp|gói))(?![\p{L}\p{M}])|)"),&s,|g|{let (a,b,m)=(int(g(2)),int(g(3)),int(g(4)));if a>0&&a<b&&is_day(b,m)&&(b>m||!has(weak,&g(1)))&&(g(5).is_empty()||!has(re!("iu",r"^(?:từ|nghỉ|trong|diễn ra|tuần)[ \t]+$"),&g(1))){format!("{}{a} đến {}",g(1),day_month(b,m))}else{g(0)}});
 let s=sub(re!("iu",DAY_CUE,r"?(?<![\p{L}\p{M}\d.,/:_–-])(\d{1,2})/(\d{1,2})(/\d{4})?",DASH,r"(\d{1,2})/(\d{1,2})(/\d{4})?(?![\p{L}\p{M}\d]|[.,/:-]\d|/)"),&s,|g|{
  let (cue,d,m,y,d2,m2,y2)=(g(1),int(g(2)),int(g(3)),g(4),int(g(5)),int(g(6)),g(7));let (dated,cued)=(!y.is_empty()||!y2.is_empty(),!cue.is_empty());
  if !(is_day(d,m)&&is_day(d2,m2)&&(dated||d>m||d2>m2||cued&&!has(weak,&cue))&&(!y.is_empty()||(m,d)<(m2,d2)||m>m2+5)){return g(0)}
  if !cued&&!dated{return format!("{}/{} đến {}/{}",g(2),g(3),g(5),g(6))}
  let year=|y:&str|y.strip_prefix('/').map_or(String::new(),|y|format!(" năm {y}"));
  format!("{cue}{}{}{} đến ngày {}{}",if has(re!("iu",r"(?:ngày|hôm|mùng|mồng)[ \t]+$"),&cue){""}else{"ngày "},day_month(d,m),year(&y),day_month(d2,m2),year(&y2))});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])(tháng[ \t]+)(\d{1,2})",DASH,r"(\d{1,2})(?:/|[ \t]+năm[ \t]+)(\d{4})(?![\d/-])"),&s,|g|{let (a,b)=(int(g(2)),int(g(3)));if a>0&&a<b&&b<=12{format!("{}{a} đến tháng {b} năm {}",g(1),g(4))}else{g(0)}});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}\d.,/:_–-])(\d{1,2}/\d{4})",DASH,r"(?=(?:tháng[ \t]+)?\d{1,2}/\d{4}(?![\d/-]))"),&s,|g|format!("{} đến ",g(1)));
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])(t[ỉỷ] số(?![ \t]+\d(?!\d?[-–—]\d{1,2}(?:[ \t]*[,;(]|[ \t]+và)[ \t]*\d{1,2}[-–—]\d))(?:[ \t]+(?:của|trận đấu|trận|chung cuộc|chung kết|cuối cùng|hiện tại|hiệp (?:một|hai|[12])))*(?:(?:[ \t]+(?:đang|hiện|vẫn|tạm))?[ \t]+là|[ \t]*:)?[ \t]+)(\d{1,2})[ \t]*[-–—][ \t]*(\d{1,2})(?![\p{L}\p{M}\d]|[ \t]*(?:%|phần trăm|lần)|[/.,:]\d|[ \t]*[-–—][ \t]*\d)((?:(?:[ \t]*[,;(]|[ \t]+và)[ \t]*\d{1,2}[-–—]\d{1,2}(?![\p{L}\p{M}\d]|[ \t]*(?:%|phần trăm|lần)|[/.,:]\d|[ \t]*[-–—][ \t]*\d|[ \t]+(?!(?:và|sau|ở|trong|nghiêng|hiệp|rồi|cho|đã|giúp|đưa|thì|là)(?![\p{L}\p{M}]))\p{L}))*)"),&s,|g|format!("{}{} {}{}",g(1),g(2),g(3),g(4).replace(['-','–','—']," ")));
 sub(re!("u",r"(?<![\p{L}\p{M}\d.,])([1-9]\d{6,14})(",DASH,r"|[ \t]+(?:đến|tới|hoặc)[ \t]+)([1-9]\d{6,14})(?=[ \t]*(?:[₫đĐ]|[đĐ]ồng|ĐỒNG)(?!\p{L}))|(?<![\p{L}\p{M}\d.,])([1-9]\d{6,14})(?=[ \t]*(?:(?:đồng|ĐỒNG|Đồng(?![ \t]+(?!Việt Nam)\p{Lu}))(?![ \t]+(?:ý|thời|loạt|hồ|nghiệp|bộ|tình|hành|đội|sở hữu|chí|kiểm(?![ \t]+tra)|giá(?![ \t]+trị)))|[đĐ]ô [lL]a)(?!\p{L}))"),&s,|g|if g(4).is_empty(){format!("{}{}{}",dots(&g(1)),if g(2).contains(char::is_alphabetic){g(2)}else{" đến ".into()},dots(&g(3)))}else{dots(&g(4))})
}
fn read_ranges(s:&str)->String{
 let units=re!("u",ALONE,"(-?",NUM,r"([ \t]?(?:°[CF]?|%|km/h|m/s|km[2²]|m[23²³]|kWh|km|cm|mm|kg|mg|ml|tr|GB|MB|TB|m|g|l|L|k|nghìn|ngàn|triệu|tỷ|tỉ)))",TO,"(?=-?",NUM,r"\2",ENDS,")|",ALONE,"(([$€¥£₩₫])",NUM,"[KMB]?)",TO,r"(?=\4\d)|",ALONE,"(",CLOCK,")",TO,"(?=",CLOCK,ENDS,")|",ALONE,r"(\d{1,2})[-–—](?=\d{1,2}h(?:\d{2})?",ENDS,")");
 let s=sub(re!("mu",r"^[^=\n]+$"),s,|line|sub(units,&line(0),|g|format!("{}{}{}{} đến ",g(1),g(3),g(5),g(6))));
 let s=sub(re!("iu",r"(?<!(?:^|[^\p{L}\p{M}])(?:ngày|hôm|mùng|mồng|lễ|dịp|tết|tháng)[ \t]+)(?<![\p{L}\p{M}\d.,/:_–—-])(\d{1,3})[-–—](\d{1,3})(?=[ \t]+(?:ngày|tuần|năm)(?![\p{L}\p{M}])(?![ \t]+(?:nay|này|ngoái|xưa|đó|ấy|\d)))"),&s,|g|if int(g(1))<int(g(2)){format!("{} đến {}",int(g(1)),int(g(2)))}else{g(0)});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}\d.,/:_–—-])(\d{1,3})[-–—](\d{1,3})(?=[ \t]+tháng(?![\p{L}\p{M}])|(?<=(?:mùng|mồng|ngày)[ \t]+[\d–—-]+)[ \t]+tết(?![\p{L}\p{M}]|[ \t]+(?:thiếu nhi|độc lập|lao động|cơm mới|trông trăng|của)(?![\p{L}\p{M}]))|(?<=tết[ \t]+[\d–—-]+)[ \t]+ngày(?![\p{L}\p{M}]))"),&s,|g|if int(g(1))<int(g(2)){format!("{} đến {}",int(g(1)),int(g(2)))}else{g(0)});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])((tháng|tuần)[ \t]+)(?!2[-–—]9(?!\d))(\d{1,2})[-–—](\d{1,2})(?![\p{L}\p{M}\d/%]|[ \t]*[-–—][ \t]*\d|[.,:]\d)"),&s,|g|{let (a,b)=(int(g(3)),int(g(4)));if a<b{format!("{}{a} đến {b}",g(1))}else if g(2).to_lowercase()=="tháng"&&a<=12&&b>0&&b<a{format!("{}{a} đến tháng {b}",g(1))}else{g(0)}});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}\d/._-])",CHOICE,"(?:/",CHOICE,r")+(?![\p{L}\p{M}\d/_]|\.[\p{L}\d])"),&s,|g|g(0).replace('/'," "));
 sub(re!("",r"\+84(?:[.–-]\d{2,4}){2,4}(?!\d)"),&s,|g|g(0).replace(['.','–','-']," "))
}
fn normalize_spoken(s:&str,dictionary:&Dictionary)->String{
 let s=dictionary.apply(&strip_markup(&nfc(s)));
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}])((?:mỗi[ \t]+(?:câu|ý|bài)[ \t]+\(?|(?:câu|ý|bài)[ \t]+\d{1,2}[ \t]*[(:][ \t]*)(?:10|\d(?:[.,]\d{1,2})?))[ \t]?đ(?![\p{L}\p{M}\d/])"),&s,|g|format!("{} điểm",g(1)));
 let s=sub(re!("imu",r"(?=\p{L})(?<![\p{L}\p{M}])(?<!(?:mỗi|giá|đóng)[ \t]+)((?:(size)|combo|gói|set|mẫu|deal|sp|sản phẩm|(?<=(?:^|[^\p{L}\p{M}\d \t])[ \t]*)(?:mã|loại|bộ|hộp|hạng|phòng|bàn|món|phần|lô|căn))[ \t]+(?:số[ \t]+)?(\d{1,2}))[ \t]+[-–—][ \t]+(?=(\d+)(?:([.,]\d{3})+|[.,]\d{1,2})?[ \t]*(?:k|nghìn|ngàn|tr|triệu|tỷ|tỉ|[đ₫]|đồng)(?![\p{L}\p{M}]))"),&s,|g|{
  let (n,price)=(g(3).parse::<f64>().unwrap_or(0.),g(4).parse::<f64>().unwrap_or(0.));if !g(2).is_empty()||!g(5).is_empty()||price<n||price>10.*n{format!("{}, ",g(1))}else{g(0)}});
 let s=if s.contains('\u{2212}'){put(re!("u",r"\u2212(?<=(?:[\d)%°²³][ \t]*|[\p{L}\p{M}])\u2212|[\p{L}\p{M}][ \t]+\u2212(?=[ \t]))"),&s,"-")}else{s};let s=read_ranges(&read_numbers(&s));
 let s=if s.contains(['-','\u{2212}']){put(re!("imu",r"(?=[-\u2212])",LOOSE,r"(?:\u2212(?=[$€¥£₩₫₿₹₽]?\d)|-(?=[$€¥£₩₫₿₹₽]\d)|(?<=",WHOLE,MEASURE,LINKED,r"|[(\[:=,;][ \t]*)-(?=\d[\d.,]*[ \t]?(?:USD|EUR|euro|VND|VNĐ|JPY|GBP|CNY)(?![\p{L}\p{M}\d²³]))|(?<=",WHOLE,MEASURE,LINKED,r")-(?=\d[\d.,]*[ \t]?[cdmn]?m(?![\p{L}\p{M}\d²³]))|(?<=(?<![\p{L}\p{M}])(?:",MEASURE,r"|(?:là|xuống|bằng)[ \t]+))-(?=\d[\d.,]*[ \t]?(?:[km]?g|ml|l|lít)(?![\p{L}\p{M}\d²³]))|(?<!^[ \t]*)-(?=\d[\d.,]*[ \t]?(?:km/h|m/s|dB)(?![\p{L}\p{M}\d²³])))"),&s,"âm ")}else{s};
 let s=sub(re!("",r"\b(\d{1,2})\/(\d{1,2})\/(\d{4})\b"),&s,|g|format!("{} năm {}",day_month(int(g(1)),int(g(2))),g(3)));
 let s=sub(re!("iu",r"((?<![\d.,])",PRICE,"(?=",DASH,PRICE,MONEY,r")|(?<![\p{L}\d.,/])\d{1,3}(?=[-–]",PRICE,MONEY,r")|\d(?=",DASH,r"\d[\d.,]*[ \t]*k[gm]",UNIT_TAIL,"))",DASH),&s,|g|format!("{} đến ",g(1)));
 let s=sub(re!("u",r"(\p{L}\d*)(?:[-–_]|(?<!\d)\.)(?=",PRICE,MONEY,")"),&s,|g|format!("{} - ",g(1)));
 let s=sub(re!("",r"(\d[\d.,]*)\s*[₫đ](?=\s|[.,;!?]|$)"),&s,|g|if has(re!("",r"\d{7}"),&g(1)){format!("{}đ",g(1))}else{format!("{} đồng",g(1))});
 let s=sub(re!("",r"(\d\s*)₫"),&s,|g|format!("{}đ",g(1)));
 let s=if s.contains('-'){put(re!("iu",r"(?=-\d)(?<=\p{L}[\p{L}\p{M}\d]*[ \t]+)(?<!(?<![\p{L}\p{M}])(?:",MEASURE,r"|(?:từ|đến|tới|là|còn|xuống|bằng)[ \t]+))-(?=\d+\s*kg\b(?!",UNIT_TAIL,"))"),&s,"")}else{s};
 let s=sub(re!("iu",r"\b(\d+(?:[.,]\d+)?)\s*kg\b(?!",UNIT_TAIL,")"),&s,|g|format!("{} ki lô gam",g(1)));
 let s=sub(re!("iu",r"\b(\d+(?:[.,]\d+)?)\s*km\b(?!",UNIT_TAIL,")"),&s,|g|format!("{} ki lô mét",g(1)));
 let s=sub(re!("u",r"(?<!\p{L})(\d?)\s*đ\/(c\p{L}+)"),&s,|g|match(g(1),g(2)){(d,u)if u=="cp"=>format!("{d}{}đồng trên cổ phiếu",if d.is_empty(){""}else{" "}),(d,u)if d.is_empty()=>format!("đồng trên {u}"),(d,u)=>format!("{d} đồng/{u}")});
 let s=put(re!("u",r"(?<![\p{L}\d])[-\u2212](?=\d+,\d|\d[\d.,]*\s*đ(?!\p{L}))"),&s,"âm ");
 let s=sub(re!("u",r"(?<![\p{L}\d.,])(\d[\d.,]*)k(?![\p{L}\d])"),&s,|g|format!("{} nghìn",g(1)));
 let s=sub(re!("u",r"(?<![\p{L}\d.,])(\d+)[.,](\d+)B(?![\p{L}\d])"),&s,|g|format!("{},{} tỷ",g(1),g(2)));
 let s=sub(re!("",r"(?<![\d.,])(\d{1,2})\.(\d{4})(?!\d|[.,]\d)"),&s,|g|if (1..=12).contains(&int(g(1)))&&!(1900..=2100).contains(&int(g(2))){format!("{} chấm {}",g(1),g(2).chars().map(String::from).collect::<Vec<_>>().join(" "))}else{g(0)});
 sub(re!("u",r"([₿₹₽¢])\s*(\d(?:[\d.,]*\d)?)|(\d(?:[\d.,]*\d)?)\s*([₿₹₽¢])"),&s,|g|format!("{}{} {}",g(2),g(3),match (g(1)+&g(4)).as_str(){"₿"=>"bitcoin","₹"=>"rupi","₽"=>"rúp",_=>"xu"}))
}

// ---- From a text to segments -----------------------------------------------------------------------------------------------------------
fn split_words(s:&str)->Vec<String>{
 let (mut out,mut current)=(Vec::new(),String::new());
 for word in re!("iu","(?:",MARK_AHEAD,"(?:",PAUSE,"|",CUE,r")|\S)+").find_iter(s){let word=&s[word.range()];
  if len(&current)+len(word)+1>MAX&&!current.is_empty(){out.push(std::mem::take(&mut current));}
  if len(word)>MAX{for c in re!("iu",MARK_AHEAD,"(?:",PAUSE,"|",CUE,r")|\S").find_iter(word){let c=&word[c.range()];if !current.is_empty()&&len(&current)+len(c)>MAX{out.push(std::mem::take(&mut current));}current.push_str(c);}out.push(std::mem::take(&mut current));}
  else{if !current.is_empty(){current.push(' ');}current.push_str(word);}}
 if !current.is_empty(){out.push(current);}out
}
/// Each line is a paragraph; its sentences are packed up to `MAX` characters and only an over-long sentence is cut, at a word.
fn sentence_end()->&'static Regex{re!("u",r#"(?<=[.!?…]["'”’)\]]*)\s+"#)}
fn split_text(s:&str)->Vec<String>{
 let mut out=Vec::new();
 for para in trim(s).split('\n'){let para=collapse(trim(para));let (mut current,mut at,mut sentences)=(String::new(),0,Vec::new());
  for m in sentence_end().find_iter(&para){sentences.push(&para[at..m.start()]);at=m.end();}sentences.push(&para[at..]);
  for sentence in sentences.into_iter().filter(|s|!s.is_empty()){
   if !current.is_empty()&&len(&current)+1+len(sentence)<=MAX{current.push(' ');current.push_str(sentence);continue}
   if !current.is_empty(){out.push(std::mem::take(&mut current));}
   if len(sentence)<=MAX{current=sentence.into();}else{let mut parts=split_words(sentence);current=parts.pop().unwrap_or_default();out.extend(parts);}}
  if !current.is_empty(){out.push(current);}}
 out
}
#[derive(Debug,Clone,PartialEq)] pub struct Chunk{pub speaker:String,pub text:String,pub chapter:Option<String>,/// A break between scenes follows.
 pub scene:bool}
fn chapter()->&'static Regex{re!("i",r"^\s*\[\s*P(\d+)\s*\](.*)$")}
/// `LABEL` of src/domain.ts, which is written out here so that a line with very many spaces takes one pass.
#[cfg(test)] const LABEL:&str=r"^\s*(?:\[([^\][:\n]+)\]|([^:[\]\n]{1,30}?))\s*[:：](?!\/\/)\s*(.*)$";
/// What `LABEL` finds in a trimmed line, its name trimmed; None as well for an empty name or one over 30 units, which are no names.
fn label_parts(line:&str)->Option<(&str,&str)>{
 let words=|s:&str|{if s.starts_with("//"){return None}let at=s.len()-s.trim_start_matches(space).len();(!s[at..].contains(['\n','\r','\u{2028}','\u{2029}'])).then_some(line.len()-s.len()+at)};let short=|s|{let s=trim(s);(!s.is_empty()&&len(s)<=30).then_some(s)};
 if let Some(l)=line.strip_prefix('['){let (name,after)=l.split_at(l.find(['[',']',':','\n'])?);return Some((short(name)?,&line[words(after.strip_prefix(']')?.trim_start_matches(space).strip_prefix([':','：'])?)?..]))}
 for (p,c) in line.char_indices(){match c{
  ':'|'：' if p>0=>{let name=short(&line[..p])?;if let Some(at)=words(&line[p+c.len_utf8()..]){return Some((name,&line[at..]))}if c==':'{return None}}
  ':'|'['|']'|'\n'=>return None,_=>{}}}
 None
}
/// "Name: words" or "[Name]: words" as (name, words).
fn label_of(line:&str)->Option<(String,String)>{
 let (name,rest)=label_parts(trim(line))?;let (name,rest)=(name.to_string(),rest.to_string());
 if !has(re!("i",r"\d|www\.|@"),&name){return Some((name,rest))}
 has(re!("u",r"^\s*\[?Người \d{1,3}\]?\s*[:：]\s"),&nfc(line)).then(||(nfc(&name),rest))
}
/// The segments of a text: speakers from "Name: words" lines when enough lines have one (never in a book), chapters from headings and [P1] marks.
pub fn chunks(text:&str,book:bool)->Vec<Chunk>{
 let heading=re!("s",r"^\s*(#{1,6})\s+(.*)$");
 // Lines without words are left out; a pause on a line of its own belongs to the text before it, unless that is a title.
 let (mut rows,mut last,mut title):(Vec<String>,Option<usize>,bool)=(Vec::new(),None,false);let ends=text.matches('\n').count();
 for (i,l) in text.split('\n').enumerate(){let l=if i<ends{l.strip_suffix('\r').unwrap_or(l)}else{l};
  if trim(l).is_empty(){rows.push(l.into());}
  else if has_words(l){last=Some(rows.len());rows.push(l.into());title=has(heading,l);}
  else if has(scene_break(),l){rows.push(SCENE.into());}
  else if let (Some(k),false)=(last,title){let l=nfc(l);for m in pause().find_iter(&l){rows[k].push(' ');rows[k].push_str(&l[m.range()]);}}}
 struct Line{line:String,label:Option<(String,String)>,chapter:Option<String>}
 let lines:Vec<Line>=rows.iter().map(|raw|{
  if let Some(h)=heading.find(raw){let name=group(&h,raw,2).trim_end_matches(|c|space(c)||c=='#').to_string();return Line{chapter:(group(&h,raw,1).len()<3&&!name.is_empty()).then(||name.clone()),line:name,label:None}}
  let m=chapter().find(raw);let mut line=m.as_ref().map_or_else(||raw.clone(),|m|trim(&put(re!("",r"^\s*[:：]"),group(m,raw,2),"")).to_string());
  let (mut label,mut mark)=(label_of(&line),m.map(|m|format!("P{}",group(&m,raw,1))));
  // The marker right after a speaker label: "Lan: [P1] text"
  if let (None,Some((name,rest)))=(&mark,label.clone()){if let Some(a)=chapter().find(&rest){mark=Some(format!("P{}",group(&a,&rest,1)));label=Some((name,trim(group(&a,&rest,2)).into()));if let Some(p)=re!("i",r"\[\s*P\d+\s*\]\s*").find(raw){line=format!("{}{}",&raw[..p.start()],&raw[p.end()..]);}}}
  Line{line,label,chapter:mark}
 }).collect();
 let labels=lines.iter().filter(|l|l.label.is_some()).count();let labelled=labels>1&&!book&&labels*4>=lines.iter().filter(|l|!trim(&l.line).is_empty()&&l.line!=SCENE).count();
 let mut blocks:Vec<(String,Vec<String>,Option<String>)>=vec![(NARRATOR.into(),Vec::new(),None)];
 for Line{line,label,chapter} in lines{match label.filter(|_|labelled){
  Some((name,rest))=>blocks.push((name,vec![rest],chapter)),
  None if chapter.is_some()=>blocks.push((blocks[blocks.len()-1].0.clone(),vec![line],chapter)),
  None=>blocks.last_mut().unwrap().1.push(line)}}
 let (mut out,mut pending)=(Vec::<Chunk>::new(),None); // a marker with no text yet waits for the next chunk
 for (speaker,lines,chapter) in blocks{pending=chapter.or(pending);for text in split_text(&lines.join("\n")){if text==SCENE{if let Some(c)=out.last_mut(){c.scene=true;}continue}out.push(Chunk{speaker:speaker.clone(),text,chapter:pending.take(),scene:false});}}
 out
}

/// `SPREAD` of src/domain.ts: a pause around its median, in thousandths.
const SPREAD:[u32;32]=[559,636,682,717,748,774,799,822,844,866,887,907,928,948,969,989,1011,1032,1055,1078,1102,1128,1155,1184,1216,1251,1291,1338,1394,1466,1572,1789];
/// `naturalGaps` of src/domain.ts, where the rule is explained: the `gap_ms` after each chunk.
pub fn natural_gaps(rows:&[Chunk])->Vec<u32>{
 let marks_out=|s:&str|trim(&put(pause(),&nfc(s),"\0")).to_string();let (mut last,mut seen)=(-9i32,std::collections::HashMap::new());
 rows.iter().enumerate().map(|(i,a)|{let b=rows.get(i+1);if has(re!("u",r#"\x00[\s.!?…,;:"'”’)\]]*$"#),&marks_out(&a.text))||b.is_some_and(|b|marks_out(&b.text).starts_with('\0')){return 0}
  let Some(b)=b else{return 300};let ended=has(re!("u",r#"[.!?…]["'”’)\]]*$"#),trim(&a.text));
  let same=a.speaker==b.speaker&&(!ended&&has(re!("u",r"^\p{Ll}"),trim(&b.text))||len(&a.text)+1+len(sentence_end().find(&b.text).map_or(b.text.as_str(),|m|&b.text[..m.start()]))>MAX);
  let rest=if b.chapter.is_some(){1500}else if a.scene{1200}else if a.chapter.as_deref()==Some(a.text.as_str()){1000}else if !same{700}else if ended{500}else{300};
  let again=seen.entry((&a.text,&b.text)).or_insert(0);let nth=if *again>0{format!("\n{again}")}else{String::new()};*again+=1;
  let h=a.text.encode_utf16().chain([10]).chain(b.text.encode_utf16()).chain(nth.encode_utf16()).fold(0x811c_9dc5u32,|h,c|(h^u32::from(c)).wrapping_mul(0x0100_0193));
  let mut step=((h^(h>>16))&31) as i32;if (step-last).abs()<3{step=(step+11)&31;}last=step;
  (rest*SPREAD[step as usize]+500)/1000-160}).collect()
}

// ---- The words of a take and when each is said -----------------------------------------------------------------------------------------
/// A stretch of a script: a word with the ms of the take it starts at, or what stands between two words.
pub type Part=(String,Option<i64>);
fn words(s:&str)->impl Iterator<Item=std::ops::Range<usize>>+'_{re!("u",r"[\p{L}\p{N}]+").find_iter(s).map(|m|m.range())}
/// The text with pause marks, cues and tags blanked to the same number of bytes, so a word's place in it is its place in the script.
fn words_only(s:&str)->String{[pause(),re!("iu",CUE),re!("",r"<\/?en>")].into_iter().fold(s.to_string(),|t,mark|sub(mark,&t,|g|" ".repeat(g(0).len())))}
fn pause_ms(mark:&str)->f64{re!("",r"(\d+(?:[.,]\d+)?)\s*(ms)?").find(mark).map_or(1000.0,|m|group(&m,mark,1).replace(',',".").parse().unwrap_or(0.0)*if m.group(2).is_some(){1.0}else{1000.0})}
fn syllables(word:&str)->f64{
 if has(re!("u",r"^\p{N}+$"),word){return 1.7*len(word) as f64}
 let bare=put(re!("u",r"\p{M}"),&icu_normalizer::DecomposingNormalizerBorrowed::new_nfd().normalize(word),"");(re!("i","[aeiouy]+").find_iter(&bare).count() as f64).max(1.0)
}
/// As Math.round does it.
fn round(x:f64)->i64{(x+0.5).floor() as i64}
/// `estimatedParts`: the speech between `from` and `to` shared out by syllables, with a rest after punctuation and the length of every pause mark.
fn estimated_parts(src:&str,from:f64,to:f64)->Vec<Part>{
 let blank=words_only(src);let pieces:Vec<_>=words(&blank).collect();
 let gaps:Vec<&str>=pieces.iter().enumerate().map(|(i,p)|if i>0{&src[pieces[i-1].end..p.start]}else{""}).collect();
 let pauses:Vec<f64>=gaps.iter().map(|g|pause().find_iter(g).map(|m|pause_ms(&g[m.range()])).sum()).collect();
 let rests:Vec<f64>=gaps.iter().map(|g|{let p=put(pause(),g,"");if p.contains(['.','!','?','…','\n']){2.2}else if p.contains([',',';',':','–','—']){1.0}else{0.0}}).collect();
 let spoken:Vec<f64>=pieces.iter().map(|p|syllables(&src[p.clone()])).collect();let sum=|a:&[f64]|a.iter().sum::<f64>();
 let unit=(to-from-sum(&pauses)).max(0.0)/(sum(&rests)+sum(&spoken)).max(1.0);let (mut at,mut end,mut parts)=(from,0,Vec::new());
 for (i,p) in pieces.into_iter().enumerate(){let start=at+pauses[i]+rests[i]*unit;at=start+spoken[i]*unit;
  if p.start>end{parts.push((src[end..p.start].to_string(),None));}parts.push((src[p.clone()].to_string(),Some(round(start))));end=p.end;}
 if end<src.len(){parts.push((src[end..].to_string(),None));}parts
}
/// `matchWords`: for each script word the start of the heard word it is, by the longest common subsequence.
fn match_words(script:&[String],heard:&[(String,f64)])->Vec<Option<f64>>{
 let h:Vec<(String,f64)>=heard.iter().flat_map(|(t,at)|{let t=nfc(t).to_lowercase();words(&t).map(|r|(t[r].to_string(),*at)).collect::<Vec<_>>()}).collect();
 let (n,m)=(script.len(),h.len());let mut found=vec![None;n];if n==0||m==0||n*m>4_000_000{return found}
 let at=|i:usize,j:usize|i*(m+1)+j;let mut l=vec![0i32;(n+1)*(m+1)];
 for i in (0..n).rev(){for j in (0..m).rev(){l[at(i,j)]=if script[i]==h[j].0{l[at(i+1,j+1)]+1}else{l[at(i+1,j)].max(l[at(i,j+1)])};}}
 let (mut i,mut j)=(0,0);while i<n&&j<m{if script[i]==h[j].0{found[i]=Some(h[j].1);i+=1;j+=1;}else if l[at(i+1,j)]>=l[at(i,j+1)]{i+=1;}else{j+=1;}}
 found
}
/// `karaokeParts`: the estimate, with every word that was heard moved to its real start and the ones between two of those keeping their share of the time there.
pub fn karaoke_parts(text:&str,heard:&[(String,f64)],from:f64,to:f64)->Vec<Part>{
 let mut parts=estimated_parts(&nfc(text),from,to);let said:Vec<usize>=(0..parts.len()).filter(|&i|parts[i].1.is_some()).collect();
 let real=match_words(&said.iter().map(|&i|parts[i].0.to_lowercase()).collect::<Vec<_>>(),heard);let guess:Vec<f64>=said.iter().map(|&i|parts[i].1.unwrap_or(0) as f64).collect();
 let (mut last,mut i)=((from,from),0);
 while i<said.len(){
  let n=(i..said.len()).find(|&n|real[n].is_some()).unwrap_or(said.len());let next=if n<said.len(){(guess[n],real[n].unwrap_or(0.0))}else{(to,to)};
  let scale=(next.1-last.1).max(0.0)/(next.0-last.0).max(1.0);
  while i<n{parts[said[i]].1=Some(round(last.1+(guess[i]-last.0)*scale));i+=1;}
  if n<said.len(){parts[said[n]].1=Some(round(next.1));}last=next;i+=1;}
 parts
}
/// What a video shows of a take: `karaoke_parts` of the text without its markup, pause marks, cues and tags.
pub fn shown_parts(text:&str,heard:&[(String,f64)],from:f64,to:f64)->Vec<Part>{
 karaoke_parts(&strip_markup(&nfc(text)),heard,from,to).into_iter().map(|(t,at)|if at.is_some(){(t,at)}else{(collapse(&words_only(&put(re!("",r"<\/?en>"),&t,""))),at)}).collect()
}

/// The title of an M4B and its chapters: the first segment of each and its name.
pub type Book=(Option<String>,Vec<(usize,String)>);
/// The `Book` of a text whose segments start these chapters: a segment belongs to the nearest chapter start before it, and those before the first form `P0`.
pub fn audiobook(name:&str,chapters:&[Option<String>])->Result<Book,String>{
 // Titles fit the 512 UTF-8 bytes the render takes.
 let cut=|s:&str|{let s=trim(s);let mut end=s.len().min(512);while !s.is_char_boundary(end){end-=1;}s[..end].trim_end_matches(space).to_string()};
 let named=|c:&Option<String>|c.as_deref().map(trim).filter(|c|!c.is_empty()).map(cut);let mut out=Vec::new();
 if chapters.iter().any(|c|named(c).is_some()){for (i,c) in chapters.iter().enumerate(){match named(c){Some(c)=>out.push((i,c)),None if i==0=>out.push((0,"P0".into())),None=>{}}}}
 if out.len()>1000{return Err(format!("INVALID_CHAPTERS: an M4B holds at most 1000 chapters and this text has {}.",out.len()))}
 Ok((Some(cut(name)).filter(|t|!t.is_empty()),out))
}
/// The name a text gets from its first words: at most 40 characters, cut at a word.
pub fn title_from(s:&str)->String{
 let all:Vec<char>=put(re!("",r"<\/?en>"),&spoken_text(s),"").chars().collect();let head:String=all.iter().take(40).collect();
 let cut=if all.len()>40&&all[40]!=' '{put(re!("u",r"\s+\S*$"),&head,"")}else{head};let title=put(re!("u",r"[\s.,;:!?…–—-]+$"),&cut,"");
 if title.is_empty(){"Dự án mới".into()}else if all.len()>40{title+"…"}else{title}
}

// ---- From a transcript to a file -------------------------------------------------------------------------------------------------------
#[derive(Debug,Clone)] pub struct Row{pub start_ms:u64,pub end_ms:u64,pub text:String,pub speaker:Option<u64>}
fn timestamp(ms:u64,separator:char)->String{format!("{:02}:{:02}:{:02}{separator}{:03}",ms/3_600_000,ms/60_000%60,ms/1000%60,ms%1000)}
/// A transcript as `txt`, `srt` or `vtt`.
pub fn subtitles(rows:&[Row],format:&str)->String{
 if format=="txt"{
  // Consecutive rows of one speaker become one paragraph "Người N: lời"; with a single turn the rows stay as they are.
  let mut out:Vec<(Option<u64>,String)>=Vec::new();
  for r in rows{let Some(n)=r.speaker else{out.push((None,r.text.clone()));continue};let text=collapse(trim(&r.text));if text.is_empty(){continue}
   match out.last_mut().filter(|l|l.0==Some(n)){Some(l)=>{l.1.push(' ');l.1.push_str(&text);},None=>out.push((Some(n),text))}}
  return if out.iter().filter(|p|p.0.is_some()).count()<2{rows.iter().map(|r|r.text.clone()).collect::<Vec<_>>()}else{out.into_iter().map(|(n,t)|n.map_or(t.clone(),|n|format!("Người {}: {t}",n+1))).collect()}.join("\n\n")}
 let (vtt,point)=(format=="vtt",if format=="vtt"{'.'}else{','});
 // A blank line ends a cue, so one inside a row would cut the rest of its text off.
 let cue=|t:&str|t.split('\n').map(|l|l.strip_suffix('\r').unwrap_or(l)).filter(|l|!trim(l).is_empty()).collect::<Vec<_>>().join("\n");
 let cues:Vec<String>=rows.iter().enumerate().map(|(i,r)|format!("{}{} --> {}\n{}",if vtt{String::new()}else{format!("{}\n",i+1)},timestamp(r.start_ms,point),timestamp(r.end_ms,point),cue(&r.text))).collect();
 format!("{}{}\n",if vtt{"WEBVTT\n\n"}else{""},cues.join("\n\n"))
}

#[cfg(test)] mod tests{use super::*;
 #[test] fn a_label_is_read_as_its_pattern_reads_it(){
  assert!(include_str!("../../src/domain.ts").contains(&format!("LABEL=/{LABEL}/u")));let re=Regex::with_flags(LABEL,"u").unwrap();let signs=['a','1',' ','[',']',':','：','/','\r','\u{2028}'];let mut seen=0;
  for n in 0..10usize.pow(6){let mut n=n;let mut raw=String::new();while n>0{raw.push(signs[n%10]);n/=10;}
   let line=trim(&raw);let want=re.find(line).map(|m|(trim(group(&m,line,1)).to_string()+trim(group(&m,line,2)),group(&m,line,3).to_string())).filter(|(name,_)|!name.is_empty());seen+=usize::from(want.is_some());
   assert_eq!(label_parts(line).map(|(a,b)|(a.to_string(),b.to_string())),want,"{line:?}");}
  assert!(seen>10_000);
  for (line,want) in [(format!("{}: x","a".repeat(30)),true),(format!("{}: x","a".repeat(31)),false),(format!("{}：//a: x","a".repeat(28)),false)]{assert_eq!(label_of(&line).is_some(),want,"{line}");}
 }
 #[test] fn a_line_full_of_spaces_is_no_work(){
  let gap=" ".repeat(1_000_000);let t=std::time::Instant::now();
  for (line,label) in [(format!("a{gap}b"),false),(format!("a{gap}b: c"),false),(format!("a{gap}: b"),true),(format!("a:{gap}b\rc"),false),(format!("[a]{gap}b"),false),(format!("a：//{gap}：//{gap}b"),false)]{assert_eq!(label_of(&line).is_some(),label);}
  assert!(t.elapsed().as_secs()<5,"{:?}",t.elapsed());
 }
}
