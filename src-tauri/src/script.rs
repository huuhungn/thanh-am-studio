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
const MONEY:&str=r"[ \t]*[₫đ](?!\p{L})";
const TO:&str=r"(?:[-–—]|[ \t]+[-–—][ \t]+)";
const ALONE:&str=r"(?<![\p{L}\p{M}\d.,/:_–—-])";
const NUM:&str=r"\d+(?:[.,]\d+)*";
const CLOCK:&str=r"\d{1,2}(?:h(?:\d{2})?|:\d{2})";
const ENDS:&str=r"(?![\p{L}\p{M}\d²³:])";
const CHOICE:&str="(?:anh|chị|em|ông|bà|cô|chú|bác|cậu|mợ|dì|thím|cháu|con|bố|mẹ|ba|má|cha|bạn|thầy|vợ|chồng|nội|ngoại|nam|nữ|trai|gái|và|hoặc|hay|có|không|đúng|sai|được|chưa|rồi)";
const MARK_AHEAD:&str=r"(?=\[[^\]]{0,60}\])";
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
fn strip_book(s:&str)->String{
 let s=put(re!("mu",r"^[ \t]*(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|⁂)[ \t\r]*$"),s,"");
 let s=put(re!("u",r#"(?<=[\p{L}\p{N}.,;:!?"'”’…)])\[\d{1,3}\]"#),&s,"");
 put(re!("u",r"[¹⁰⁴-⁹]|(?<!(?<![\p{L}\p{M}])[kcdm]?m)[²³]"),&s,"")
}
fn strip_markup(s:&str)->String{
 let s=sub(re!("u",r"\*\*(?=\S)([\s\S]*?\S)\*\*"),&strip_book(s),|g|g(1));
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
  all.sort_by_key(|(k,_)|**k==nfc(k));for (k,v) in all{readings.insert(nfc(k),v.to_string());}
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
 let s=nfc(s);let (mut out,mut at)=(String::with_capacity(s.len()),0);
 for m in re!("iu",PAUSE,"|",CUE).find_iter(&s){out.push_str(&normalize_spoken(&s[at..m.start()],dictionary));out.push_str(&s[m.range()]);at=m.end();}
 out.push_str(&normalize_spoken(&s[at..],dictionary));out
}
fn read_ranges(s:&str)->String{
 let units=re!("u",ALONE,"(-?",NUM,r"([ \t]?(?:°[CF]?|%|km/h|m/s|km[2²]|m[23²³]|kWh|km|cm|mm|kg|mg|ml|tr|GB|MB|TB|m|g|l|L|k|nghìn|ngàn|triệu|tỷ|tỉ)))",TO,"(?=-?",NUM,r"\2",ENDS,")|",ALONE,"(([$€¥£₩₫])",NUM,"[KMB]?)",TO,r"(?=\4\d)|",ALONE,"(",CLOCK,")",TO,"(?=",CLOCK,ENDS,")|",ALONE,r"(\d{1,2})[-–—](?=\d{1,2}h(?:\d{2})?",ENDS,")");
 let s=sub(re!("mu",r"^[^=\n]+$"),s,|line|sub(units,&line(0),|g|format!("{}{}{}{} đến ",g(1),g(3),g(5),g(6))));
 let s=sub(re!("iu",r"(?<!(?:^|[^\p{L}\p{M}])(?:ngày|hôm|mùng|mồng|lễ|dịp|tết|tháng)[ \t]+)(?<![\p{L}\p{M}\d.,/:_–—-])(\d{1,3})[-–—](\d{1,3})(?=[ \t]+(?:ngày|tuần|tháng|năm)(?![\p{L}\p{M}])(?![ \t]+(?:nay|này|ngoái|xưa|đó|ấy|\d)))"),&s,|g|{let n=|i|g(i).parse::<u32>().unwrap_or(0);if n(1)<n(2){format!("{} đến {}",g(1),g(2))}else{g(0)}});
 let s=sub(re!("iu",r"(?<![\p{L}\p{M}\d/._-])",CHOICE,"(?:/",CHOICE,r")+(?![\p{L}\p{M}\d/_]|\.[\p{L}\d])"),&s,|g|g(0).replace('/'," "));
 sub(re!("",r"\+84(?:[.–-]\d{2,4}){2,4}(?!\d)"),&s,|g|g(0).replace(['.','–','-']," "))
}
fn normalize_spoken(s:&str,dictionary:&Dictionary)->String{
 let s=read_ranges(&dictionary.apply(&strip_markup(&nfc(s))));let number=|s:String|s.parse::<u32>().unwrap_or(0);
 let s=sub(re!("",r"\b(\d{1,2})\/(\d{1,2})\/(\d{4})\b"),&s,|g|format!("{} tháng {} năm {}",number(g(1)),number(g(2)),g(3)));
 let s=sub(re!("iu",r"((?<![\d.,])",PRICE,"(?=",DASH,PRICE,MONEY,r")|(?<![\p{L}\d.,/])\d{1,3}(?=[-–]",PRICE,MONEY,r")|\d(?=",DASH,r"\d[\d.,]*[ \t]*k[gm]",UNIT_TAIL,"))",DASH),&s,|g|format!("{} đến ",g(1)));
 let s=sub(re!("u",r"(\p{L}\d*)(?:[-–_]|(?<!\d)\.)(?=",PRICE,MONEY,")"),&s,|g|format!("{} - ",g(1)));
 let s=sub(re!("",r"(\d[\d.,]*)\s*[₫đ](?=\s|[.,;!?]|$)"),&s,|g|if has(re!("",r"\d{7}"),&g(1)){format!("{}đ",g(1))}else{format!("{} đồng",g(1))});
 let s=sub(re!("",r"(\d\s*)₫"),&s,|g|format!("{}đ",g(1)));
 let s=sub(re!("iu",r"\b(\d+(?:[.,]\d+)?)\s*kg\b(?!",UNIT_TAIL,")"),&s,|g|format!("{} ki lô gam",g(1)));
 let s=sub(re!("iu",r"\b(\d+(?:[.,]\d+)?)\s*km\b(?!",UNIT_TAIL,")"),&s,|g|format!("{} ki lô mét",g(1)));
 let s=sub(re!("u",r"(?<!\p{L})(\d?)\s*đ\/(c\p{L}+)"),&s,|g|format!("{}{}đồng trên {}",g(1),if g(1).is_empty(){""}else{" "},if g(2)=="cp"{"cổ phiếu".into()}else{g(2)}));
 let s=put(re!("u",r"(?<![\p{L}\d])[-\u2212](?=\d+,\d|\d[\d.,]*\s*đ(?!\p{L}))"),&s,"âm ");
 let s=sub(re!("u",r"(?<![\p{L}\d.,])(\d[\d.,]*)k(?![\p{L}\d])"),&s,|g|format!("{} nghìn",g(1)));
 let s=sub(re!("u",r"(?<![\p{L}\d.,])(\d+)[.,](\d+)B(?![\p{L}\d])"),&s,|g|format!("{},{} tỷ",g(1),g(2)));
 let s=sub(re!("",r"(?<![\d.,])(\d{1,2})\.(\d{4})(?!\d|[.,]\d)"),&s,|g|if (1..=12).contains(&number(g(1)))&&!(1900..=2100).contains(&number(g(2))){format!("{} chấm {}",g(1),g(2).chars().map(String::from).collect::<Vec<_>>().join(" "))}else{g(0)});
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
fn split_text(s:&str)->Vec<String>{
 let mut out=Vec::new();
 for para in trim(s).split('\n'){let para=collapse(trim(para));let (mut current,mut at,mut sentences)=(String::new(),0,Vec::new());
  for m in re!("u",r#"(?<=[.!?…]["'”’)\]]*)\s+"#).find_iter(&para){sentences.push(&para[at..m.start()]);at=m.end();}sentences.push(&para[at..]);
  for sentence in sentences.into_iter().filter(|s|!s.is_empty()){
   if !current.is_empty()&&len(&current)+1+len(sentence)<=MAX{current.push(' ');current.push_str(sentence);continue}
   if !current.is_empty(){out.push(std::mem::take(&mut current));}
   if len(sentence)<=MAX{current=sentence.into();}else{let mut parts=split_words(sentence);current=parts.pop().unwrap_or_default();out.extend(parts);}}
  if !current.is_empty(){out.push(current);}}
 out
}
#[derive(Debug,Clone,PartialEq)] pub struct Chunk{pub speaker:String,pub text:String,pub chapter:Option<String>}
fn chapter()->&'static Regex{re!("i",r"^\s*\[\s*P(\d+)\s*\](.*)$")}
/// `LABEL` of src/domain.ts, which is written out here because the pattern takes minutes for a line with a hundred thousand spaces.
#[cfg(test)] const LABEL:&str=r"^\s*(?:\[([^\][:\n]+)\]|([^:[\]\n]+?))\s*[:：](?!\/\/)\s*(.*)$";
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
 let labels=lines.iter().filter(|l|l.label.is_some()).count();let labelled=labels>1&&!book&&labels*4>=lines.iter().filter(|l|!trim(&l.line).is_empty()).count();
 let mut blocks:Vec<(String,Vec<String>,Option<String>)>=vec![(NARRATOR.into(),Vec::new(),None)];
 for Line{line,label,chapter} in lines{match label.filter(|_|labelled){
  Some((name,rest))=>blocks.push((name,vec![rest],chapter)),
  None if chapter.is_some()=>blocks.push((blocks[blocks.len()-1].0.clone(),vec![line],chapter)),
  None=>blocks.last_mut().unwrap().1.push(line)}}
 let (mut out,mut pending)=(Vec::new(),None); // a marker with no text yet waits for the next chunk
 for (speaker,lines,chapter) in blocks{pending=chapter.or(pending);for text in split_text(&lines.join("\n")){out.push(Chunk{speaker:speaker.clone(),text,chapter:pending.take()});}}
 out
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
