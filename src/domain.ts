import type {Job,Project,Segment,Take,TakeCheck,TranscriptSegment,Voice} from './types';
export const uid=()=>crypto.randomUUID();
/** A take length for display, in Vietnamese style: one decimal with a comma ("4,1 giây"). */
export const seconds=(ms:number)=>`${(ms/1000).toLocaleString('vi-VN',{minimumFractionDigits:1,maximumFractionDigits:1})} giây`;
export function timestamp(ms:number,separator=','):string {ms=Math.round(ms);return `${String(Math.floor(ms/3600000)).padStart(2,'0')}:${String(Math.floor(ms/60000)%60).padStart(2,'0')}:${String(Math.floor(ms/1000)%60).padStart(2,'0')}${separator}${String(ms%1000).padStart(3,'0')}`;}
/** Estimated time of the word at character `offset` of a row: snaps back to the start of that word, then interpolates by character across the row, clamped to the row. An estimate only: speech is not uniform, and STT here gives no word times. */
export function wordStartMs(row:{start_ms:number;end_ms:number;text:string},offset:number):number {
 const text=row.text.trimEnd(); // a caret in trailing whitespace belongs to the last word, never to the end of the row
 let i=Math.min(Math.max(Math.round(offset)||0,0),text.length);
 while(i>0&&!/\s/.test(text[i-1]))i--;
 const ms=row.start_ms+(row.end_ms-row.start_ms)*(text.length?i/text.length:0);
 return Math.round(Math.min(Math.max(ms,row.start_ms),Math.max(row.start_ms,row.end_ms)));
}
/** Compact clock for the transcript time editor: `0:09,200`, or `1:02:03,400` when `hours` is on. */
export function clock(ms:number,hours=false):string {ms=Math.round(ms);const m=Math.floor(ms/60000),sf=`${String(Math.floor(ms/1000)%60).padStart(2,'0')},${String(ms%1000).padStart(3,'0')}`;return hours?`${Math.floor(m/60)}:${String(m%60).padStart(2,'0')}:${sf}`:`${m}:${sf}`;}
export function parseTime(value:string):number {const parts=value.trim().replace(',','.').split(':').map(Number);if(parts.length<2||parts.length>3||parts.some(x=>!Number.isFinite(x)||x<0)||parts.at(-1)!>=60||parts.at(-2)!>=60)throw Error('Mốc thời gian không hợp lệ');return Math.round(parts.reduce((a,n)=>a*60+n,0)*1000);}
const ENTITY:Record<string,string>={nbsp:' ','#160':' ',amp:'&',lt:'<',gt:'>',quot:'"',apos:"'",'#39':"'",lrm:'',rlm:''};
/** Cue text without the time tags of automatic captions (`<00:00:01.400>`) and with its entities decoded once; other tags stay for normalizeText. */
const cueText=(text:string)=>text.replace(/<\d{1,2}:\d{2}(?::\d{2})?[.,]\d{1,3}>/g,'').replace(/&(nbsp|amp|lt|gt|quot|apos|lrm|rlm|#39|#160);/g,(_,e:string)=>ENTITY[e]);
export function parseSubtitles(input:string):TranscriptSegment[]{
 const blocks=input.replace(/^\uFEFF/,'').replace(/\r/g,'').trim().split(/\n\s*\n/);const rows:TranscriptSegment[]=[];
 for(const block of blocks){const lines=block.split('\n');if(/^(WEBVTT|NOTE|STYLE|REGION)(\s|$)/.test(lines[0]))continue;const idx=lines.findIndex(l=>l.includes('-->'));if(idx<0)continue;const match=lines[idx].match(/^(\S+)\s+-->\s+(\S+)/);if(!match)throw Error('Mốc thời gian không hợp lệ');const start_ms=parseTime(match[1]),end_ms=parseTime(match[2]);if(end_ms<=start_ms)throw Error('Khoảng thời gian phải tăng');const text=cueText(lines.slice(idx+1).join('\n'));if(text.trim())rows.push({id:uid(),start_ms,end_ms,text});}
 if(!rows.length)throw Error('Không tìm thấy đoạn phụ đề hợp lệ');return rows;
}
export function exportSubtitles(rows:TranscriptSegment[],format:'srt'|'vtt'|'txt'):string {
 // Consecutive rows of one speaker become one paragraph "Người N: lời", the form the script import reads back; a row without a speaker stays as it is.
 // The import needs at least two labelled lines, so with a single turn the rows export as they always did.
 if(format==='txt'){const out:{speaker?:number;text:string}[]=[];for(const r of rows){if(r.speaker===undefined){out.push({text:r.text});continue;}const text=r.text.trim().replace(/\s+/g,' '),last=out.at(-1);if(!text)continue;if(last?.speaker===r.speaker)last.text+=' '+text;else out.push({speaker:r.speaker,text});}return out.filter(p=>p.speaker!==undefined).length<2?rows.map(r=>r.text).join('\n\n'):out.map(p=>p.speaker===undefined?p.text:`Người ${p.speaker+1}: ${p.text}`).join('\n\n');}
 for(const r of rows)if(!Number.isFinite(r.start_ms)||!Number.isFinite(r.end_ms)||r.start_ms<0||r.end_ms<=r.start_ms)throw Error('Khoảng thời gian phải tăng');
 // A blank line ends a cue, so one inside a row would cut the rest of its text off in every reader.
 const cueText=(t:string)=>t.split(/\r?\n/).filter(l=>l.trim()).join('\n');
 return (format==='vtt'?'WEBVTT\n\n':'')+rows.map((r,i)=>`${format==='srt'?`${i+1}\n`:''}${timestamp(r.start_ms,format==='vtt'?'.':',')} --> ${timestamp(r.end_ms,format==='vtt'?'.':',')}\n${cueText(r.text)}`).join('\n\n')+'\n';
}
const escapeRegExp=(s:string)=>s.replace(/[.*+?^${}()|[\]\\]/g,'\\$&');
const exactPattern=(find:string)=>new RegExp(escapeRegExp(find.normalize('NFC')),'giu');
/** Replaces every case-insensitive literal match of `find` in transcript text; untouched rows keep their identity. */
export function replaceInTranscript(rows:TranscriptSegment[],find:string,replacement:string):{rows:TranscriptSegment[];count:number}{
 if(!find)return {rows,count:0};
 const pattern=exactPattern(find);let count=0;
 const next=rows.map(r=>{const text=r.text.normalize('NFC').replace(pattern,()=>{count++;return replacement;});return text===r.text.normalize('NFC')?r:{...r,text};});
 return {rows:next,count};
}
/** How many places `replaceInTranscript` would change: the same pattern, but no row objects are built. */
export function countExact(rows:TranscriptSegment[],find:string):number{
 if(!find)return 0;
 const pattern=exactPattern(find);let count=0;
 for(const r of rows)for(const _ of r.text.normalize('NFC').matchAll(pattern))count++;
 return count;
}
export const foldVi=(s:string)=>s.normalize('NFD').replace(/\p{M}/gu,'').replace(/[đĐ]/g,'d').toLowerCase();
/** Splits `text` at every match of `query`, ignoring case, tone marks and the stroke of đ; the parts always concatenate back to `text`. */
export function searchParts(text:string,query:string):{text:string;hit:boolean}[]{
 const q=foldVi(query);if(!query)return [{text,hit:false}];
 // Fast path: most rows do not match, and folding the whole text at once is far cheaper than the per-character loop below.
 if(!foldVi(text).includes(q))return [{text,hit:false}];
 // Fold char by char so every folded index maps back to an offset in the original, whatever its normalization form.
 let folded='';const at:number[]=[];let i=0;
 for(const ch of text){const f=foldVi(ch);for(let k=0;k<f.length;k++)at.push(i);folded+=f;i+=ch.length;}
 const parts:{text:string;hit:boolean}[]=[];let last=0;
 for(let p=q?folded.indexOf(q):-1;p>=0;p=folded.indexOf(q,p+q.length)){
  const from=at[p],to=at[p+q.length]??text.length;
  if(from>last)parts.push({text:text.slice(last,from),hit:false});
  parts.push({text:text.slice(from,to),hit:true});last=to;
 }
 if(last<text.length||!parts.length)parts.push({text:text.slice(last),hit:false});
 return parts;
}
/** Quick-open match, ignoring case, tone marks and the stroke of đ: 0 when every typed word is in `label`, 1 when the typed letters
 * (spaces removed) appear in it in order, else null. */
export function fuzzyRank(label:string,query:string):0|1|null{
 const l=foldVi(label),q=foldVi(query);
 if(q.split(/\s+/).every(w=>l.includes(w)))return 0;
 const s=q.replace(/\s+/g,'');let i=0;
 for(let j=0;j<l.length&&i<s.length;j++)if(l[j]===s[i])i++;
 return i===s.length?1:null;
}
/** Badge for a take that Whisper listened back to; soft mismatches (merged initials/finals) do not warn. */
export function checkSummary(check:TakeCheck|undefined):{tone:'ok'|'warn';label:string;detail:string}|null{
 if(!check||check.error||!check.mismatches)return null;
 const hard=check.mismatches.filter(m=>!m.soft);const detail=`Nghe lại thấy: “${check.heard??''}”`;
 if(!hard.length)return {tone:'ok',label:'Khớp với bài',detail};
 // The engine sometimes says words again. Whisper then hears them once or more as an extra span that continues the words beside it.
 const heard=wordTokens(check.heard??''),again=hard.find(m=>!m.expected&&saidAgain(heard,wordTokens(m.heard)));
 if(again)return {tone:'warn',label:`Giọng lặp lại “${again.heard}”: nên tạo lại`,detail:`${detail} Bấm “Tạo bản đọc mới” để đọc lại đoạn này.`};
 return {tone:'warn',label:`Có thể đọc sai: ${hard.slice(0,2).map(m=>`“${m.expected||'…'}” → “${m.heard||'…'}”`).join(', ')}${hard.length>2?` +${hard.length-2}`:''}`,detail};
}
/** Whether `extra` stands in `heard` as a repeat of the 1 to `extra.length` words before or after it. */
function saidAgain(heard:string[],extra:string[]):boolean{
 const n=extra.length;
 return n>0&&heard.some((_,p)=>extra.every((w,i)=>w===heard[p+i])&&extra.some((_,k)=>[-k-1,k+1].some(by=>extra.every((w,i)=>w===heard[p+i+by]))));
}
/** Badge for a take: what the self-check heard, or else, without one, the engine's own doubt (`again`: there is nothing to compare, the badge of a row reads
 * the segment again). Nobody says 10 words a second (before the reading was sped up): a check that heard so many made them up, as Whisper does with very short takes. */
export function takeSummary(take:Take|undefined):{tone:'ok'|'warn';label:string;detail:string;again?:boolean}|null{
 const madeUp=!!take&&wordTokens(take.check?.heard??'').length>take.duration_ms*(take.speed??1)/100,check=madeUp?null:checkSummary(take?.check),places=take?.doubtful??[],misread=take?.misread??[];
 if(check)return check;
 if(!places.length&&misread.length)return {tone:'warn',label:`Có thể đọc sai ${misread.slice(0,2).map(w=>`“${w}”`).join(', ')}${misread.length>2?` +${misread.length-2}`:''}`,detail:'Đã đọc nhiều lần mà chỗ này vẫn nghe chưa rõ.',again:true};
 if(!places.length)return null;
 return {tone:'warn',label:'Có thể lặp chữ',detail:`Nghe như có tiếng thừa ở: ${places.map(p=>`“${p}”`).join(', ')}.`,again:true};
}
/** `word` as the text writes it: a misread word comes in small letters, and the dictionary minds capitals. Null when the text says it in another way ("15"). */
export const wordIn=(text:string,word:string):string|null=>new RegExp(`(?<![\\p{L}\\p{N}])${word.replace(/[\\^$.*+?()[\]{}|/]/g,'\\$&')}(?![\\p{L}\\p{N}])`,'iu').exec(text.normalize('NFC'))?.[0]??null;
/** The selected take of a segment without its marks: the user listened and it is fine. */
export const acceptTake=(s:Segment):Segment=>({...s,takes:s.takes.map(t=>{if(t.id!==s.selected_take_id)return t;const {misread:_,doubtful:__,...fine}=t;return fine;})});
/** Speaker choices for a row: every speaker in the transcript plus one new one. */
export function speakerSlots(rows:TranscriptSegment[]):number{let top=-1;for(const r of rows)top=Math.max(top,r.speaker??-1);return top+2;} // a loop: spreading 200k rows into Math.max overflows the stack
/** Script lines from a transcript: consecutive rows of one speaker are joined (up to `max` characters). */
export function transcriptToScript(rows:TranscriptSegment[],max=500):{speaker:string;text:string;cue_start_ms:number;cue_end_ms:number}[]{
 const out:{speaker:string;text:string;cue_start_ms:number;cue_end_ms:number}[]=[];
 for(const r of rows){const text=r.text.trim();if(!text)continue;const speaker=r.speaker===undefined?'Người dẫn':`Người ${r.speaker+1}`;const last=out.at(-1);
  if(last&&last.speaker===speaker&&last.text.length+1+text.length<=max){last.text+=' '+text;last.cue_end_ms=r.end_ms;}else out.push({speaker,text,cue_start_ms:r.start_ms,cue_end_ms:r.end_ms});}
 return out;
}
/** The transcript row being heard at `ms` of the source audio, if any. */
/** Class of waveform bar `i` of `n`: outside the trim window, already played, or neither. */
export function barState(i:number,n:number,durationMs:number,trim:{trim_start_ms:number;trim_end_ms:number|null},playMs:number|null):''|'trimmed'|'played'{
 const t=(i+0.5)/n*durationMs;
 if(t<trim.trim_start_ms||t>(trim.trim_end_ms??durationMs))return 'trimmed';
 return playMs!==null&&t<=playMs?'played':'';
}
export const rowAt=(rows:TranscriptSegment[],ms:number)=>rows.find(r=>r.start_ms<=ms&&ms<r.end_ms)?.id??null;
/** Pause mark the worker turns into silence: "[nghỉ 0.5s]", "[nghỉ 300ms]", "[pause 2 sec]", bare "[nghỉ]" = 1 s. Any bracket opening with nghỉ or pause matches, and nghi only when bare or followed by a digit (so "[nghi ngờ]" stays text); one that does not parse is dropped by the worker (worker/main.py PAUSE_MARK). */
const PAUSE_MARK=/\[\s*(?:(?:nghỉ|pause)(?![\p{L}\p{N}_])[^\]]*|nghi\s*(?:\d[^\]]*)?)\]/giu;
/** Non-verbal cue the engine turns into an emotion token (experimental): the spellings its phonemizer accepts, which must reach it unchanged. */
const CUE_MARK=/\[\s*(?:chuckle|cười|cuoi|sigh|thở dài|tho dai|clear throat|hắng giọng|hang giong)\s*\]/giu;
export const spokenText=(text:string)=>text.replace(PAUSE_MARK,' ').replace(CUE_MARK,' ').replace(/\s+/g,' ').trim();
/** Insert `tag` over [start,end), with a space on each side when it would touch a word. */
export function insertAtCursor(text:string,start:number,end:number,tag:string):{text:string;caret:number} {
 const from=Math.max(0,Math.min(start,text.length)),to=Math.max(from,Math.min(end,text.length)),before=text.slice(0,from),after=text.slice(to);
 const inserted=`${before&&!/\s/.test(before.slice(-1))?' ':''}${tag}${after&&/\s/.test(after[0])?'':' '}`;
 return {text:before+inserted+after,caret:before.length+inserted.length};
}
/** Dictionary and number rules apply to spoken text only; pause marks and cues pass through untouched. `codeSwitch` wraps English-only words in <en>…</en>. */
export function normalizeText(text:string,dictionary:Record<string,string>,options:{codeSwitch?:boolean}={}):string {
 return fixEth(text.normalize('NFC')).split(new RegExp(`(${PAUSE_MARK.source}|${CUE_MARK.source})`,'iu')).map((part,i)=>i%2?part:normalizeSpoken(part,dictionary,options.codeSwitch)).join('');
}
/** normalizeText's output cut into parts that join back to it byte for byte, for display: a word no longer in the input (by a longest
 * common subsequence of whitespace-separated words) is `changed`, and `rule` names the dictionary entries whose reading it holds.
 * `tooLong`: the changed stretch was too long to align, so nothing is marked. */
export function normalizedParts(text:string,dictionary:Record<string,string>,options:{codeSwitch?:boolean}={}):{parts:{text:string;changed:boolean;rule?:string}[];tooLong:boolean}{
 const out=normalizeText(text,dictionary,options),src=text.normalize('NFC').split(/\s+/).filter(Boolean),tokens=out.split(/(\s+)/),at=tokens.flatMap((t,i)=>i%2||!t?[]:[i]),word=(j:number)=>tokens[at[j]],n=src.length,m=at.length,changed=new Set(at);
 // Words both ends share are kept before the LCS, so a long segment with its changes near one end stays cheap.
 let a=0,b=0;while(a<n&&a<m&&src[a]===word(a))changed.delete(at[a++]);while(b<n-a&&b<m-a&&src[n-1-b]===word(m-1-b))changed.delete(at[m-1-b++]);
 const N=n-a-b,M=m-a-b,tooLong=N*M>4e6;
 if(!tooLong){ // shortcut: a very long changed stretch is shown without highlights (the inspector says so)
  const L=new Int32Array((N+1)*(M+1)),ix=(i:number,j:number)=>i*(M+1)+j;
  for(let i=N-1;i>=0;i--)for(let j=M-1;j>=0;j--)L[ix(i,j)]=src[a+i]===word(a+j)?L[ix(i+1,j+1)]+1:Math.max(L[ix(i+1,j)],L[ix(i,j+1)]);
  for(let i=0,j=0;i<N&&j<M;)if(src[a+i]===word(a+j)){changed.delete(at[a+j]);i++;j++;}else if(L[ix(i+1,j)]>=L[ix(i,j+1)])i++;else j++;
 }else changed.clear();
 const {re,readings}=compileDictionary(dictionary),used=[...new Set(re?fixEth(text.normalize('NFC')).match(re):[])].filter(k=>readings.get(k)),parts:{text:string;changed:boolean;rule?:string}[]=[];
 // Spaces between two changed words belong to the same highlight.
 tokens.forEach((t,i)=>{if(!t)return;const c=i%2?changed.has(i-1)&&changed.has(i+1):changed.has(i),last=parts.at(-1);if(last?.changed===c)last.text+=t;else parts.push({text:t,changed:c});});
 for(const p of parts){const keys=p.changed?used.filter(k=>p.text.includes(readings.get(k)!)):[];if(keys.length)p.rule=keys.map(k=>`“${k}” → “${readings.get(k)}”`).join(', ');}
 return {parts,tooLong};
}
// Latin eth typed for Đ/đ, which the engine reads as "d" (idea of tuvienchonnhu/VieNeu-TTS 57e7d2f5, Apache-2.0): at the start of a word or in an acronym (HĐND, NĐ-CP). Icelandic never starts a word with it, so "Davíð" and "NORÐUR" stay.
const fixEth=(s:string)=>s.replace(/(?<![\p{L}\p{M}])[B-DF-HJ-NP-TV-Z\u00d0]*\u00d0/gu,m=>m.replaceAll('\u00d0','Đ')).replace(/(?<![\p{L}\p{M}/])\u00f0(?=\p{L})/gu,'đ');
const CURRENCY:Record<string,string>={'₿':'bitcoin','₹':'rupi','₽':'rúp','¢':'xu'};
// Code-switching idea ported from nguyenan97/VieNeu-TTS commit c836e480 (src/vieneu_utils/codeswitch.py, Apache-2.0): pinned sea-g2p reads <en>…</en> with its English engine.
// Its ALL-CAPS rule is left out: it needs sea-g2p's English word list, and without it UBND/THPT would be read as English.
const EN_TOKEN=/(<en>[\s\S]*?<\/en>|\[[^\]]*\]|<\|[^|]*\|>|\S*(?::\/\/|@|www\.|[\\/])\S*|\S*[A-Za-z0-9]\.[A-Za-z]\S*)|(?<![\p{L}\p{N}])[A-Za-z]{2,}(?:['’][A-Za-z]+)*(?![\p{L}\p{N}])/gu;
// Unaccented Vietnamese syllables end in a vowel, m, n, ng or nh (p/t/c/ch codas need a tone mark) and never contain f/j/w/z; all-caps and vowel-less words are acronyms or units.
const onlyEnglish=(w:string)=>w!==w.toUpperCase()&&/[aeiouy]/i.test(w)&&(/[fjwz]/i.test(w)||!/(?:[aeiouymn]|ng|nh)$/i.test(w));
// Only sentences typed with diacritics, so Vietnamese written without them ("hoc", "dep") is left alone.
const tagEnglish=(text:string)=>text.split(/(?<=[.!?…])(\s+)/u).map((s,i)=>i%2||!/\p{M}|đ/iu.test(s.normalize('NFD'))?s:s.replace(EN_TOKEN,(m,kept)=>kept||!onlyEnglish(m)?m:`<en>${m}</en>`)).join('').replace(/<\/en>(\s+)<en>/g,'$1');
// Book text the engine reads aloud ("một," for [1], "sao sao sao" for ***): a numeric footnote [1] right after a letter, digit or punctuation (a lone [1] is kept), superscript digits except powers and the ² and ³ of units like m² and cm³, and lines that are only a scene break. Footnote idea after bunyu/VieNeu-TTS 1dd0a8d0 VietnameseText.kt (Apache-2.0).
// A scene break is dropped, not turned into [nghỉ]: the worker rejects a segment of nothing but a pause, and the 300 ms gap between segments already separates the scenes.
const SCENE='⁂',SCENE_BREAK=/^[ \t]*(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|⁂)[ \t\r]*$/gmu;
/** Whether there is anything to say: the engine refuses marks alone ("…", "❦"), markup alone ("<br>") and pauses alone. Text longer than a segment is not searched for markup, which takes long on made-up input. */
export const hasWords=(text:string)=>/[\p{L}\p{N}]/u.test(text)&&(text.length>500||/^\s*[\p{L}\p{N}]/u.test(text)||/[\p{L}\p{N}]/u.test(stripMarkup(text.normalize('NFC')).replace(PAUSE_MARK,'')));
// A raised 2 or 3 is a power in a line that calculates: after a number beside a sign ("5² = 25"; a year keeps its footnote, and so does a large amount behind the sign, "= 500²"), a small letter ("2x²"; "m²" is a unit), letters after a sign ("E = mc²"),
// one or two capitals beside a sign ("AB² + AC²") or a bracket that holds one ("(a + b)²"). And in the unit m/s² anywhere.
const SUM='[=+×÷≈≠≤≥±√]',POWER_NUM='(?<![\\p{L}\\p{M}\\p{N}.,/:_])(?!(?:1[5-9]|20)\\d\\d[²³])\\d{1,4}(?:[.,]\\d{1,2})?|(?<![\\p{L}\\p{M}])[A-Z]{1,2}',POWER_SIGN=new RegExp(`[^\\s=+][ \\t]{0,3}${SUM}|√`,'u'),
 POWER=new RegExp(`(?:(?:${POWER_NUM})(?=[²³][ \\t]{0,3}(?:${SUM}|[−–-]))|(?<=${SUM}[ \\t]{0,3}|[ \\t][−–-][ \\t]{1,3})(?!\\d{3})(?:${POWER_NUM})|(?<![\\p{L}\\p{M}])[a-ln-zα-ω]|(?<=${SUM}[ \\t]{0,3}[\\d.,/½]{0,6}[ \\t]?)(?![cdk]?m[²³])[a-zα-ω]{2,3}|(?<=[+×÷−–-][ \\t]{0,3}[\\p{L}\\d]{1,6}[ \\t]{0,3}|\\([a-zα-ω\\d]{1,3})\\))[²³](?![¹²³⁰⁴-⁹])(?=([\\p{L}\\p{N}(])?)`,'gu');
const readPowers=(s:string)=>!/[²³]/.test(s)?s:s.replace(/(?<=(?<![\p{L}\p{M}])m\/s)²/gu,' bình phương').replace(/^[^\n]*[²³][^\n]*$/gmu,line=>!POWER_SIGN.test(line)?line:line.replace(POWER,(m,next?:string)=>{const base=m.slice(0,-1);return `${/^[a-zα-ω]+$/.test(base)?[...base].join(' '):base} ${m.endsWith('²')?'bình phương':'mũ ba'}${next?' ':''}`;}));
const stripBook=(s:string)=>readPowers(s).replace(SCENE_BREAK,'').replace(/(?<=[\p{L}\p{N}.,;:!?"'”’…)])\[\d{1,3}\]/gu,'').replace(/[¹⁰⁴-⁹]|(?<!(?<![\p{L}\p{M}])[kcdm]?m)[²³]/gu,'');
// Markup the engine reads aloud ("sao sao", "thăng", "nhỏ hơn font"): Markdown bold, headings and quotes at a line start, links (the text stays), HTML/subtitle tags other than our <en>, ASS overrides such as {\an8}, and ♪.
// Right after a letter or digit a "<" may be a comparison ("x<y và y>z"), so there only a bare name, real name=value attributes or a link in brackets make a tag.
const TAG=/<[^\s<>:@]*(?::\/\/|@)[^\s<>]*>|<\/(?!en>)[a-z][^<>]*>|(?<![\p{L}\p{M}\p{N}])<(?!en>)[a-z][^<>]*>|<(?!en>)[a-z][\w:.-]*(?:\s+[a-z][\w:-]*\s*=\s*(?:"[^"<>]*"|'[^'<>]*'|[^\s<>"']+))*\s*\/?>/giu;
// A line that is only an amount is no quotation: "> 18 tuổi" among the terms of an offer.
const MORE_THAN=/^[ \t]*>[ \t]+(?=\d[\d.,]*[ \t]*(?:%|°C|tuổi|kg|g|[kcm]?m[2²]?|k|nghìn|ngàn|tr|triệu|tỷ|tỉ|đ|đồng|năm|tháng|ngày|giờ|phút|điểm|người)[ \t]*$)/gimu;
const stripMarkup=(s:string)=>stripBook(s).replace(/\*\*(?=\S)([\s\S]*?\S)\*\*/gu,'$1').replace(MORE_THAN,'lớn hơn ').replace(/^[ \t]*(?:#{1,6}|>|\*)[ \t]+/gmu,'').replace(/(?<![*\p{L}\p{N}])\*(?=[^\s*])([^*\n]*[^\s*]|)\*(?![*\p{L}\p{N}])/gu,'$1').replace(/\[([^\]\n]+)\]\((?:https?:|www\.)[^)\s]*\)/gu,'$1').replace(TAG,' ').replace(/\{\\[^}]*\}|♪/gu,' ');
// Whole words only, so "AI" leaves "OpenAI" alone; a key that starts or ends with punctuation ("TP.", "đ/cp") is bounded on its letter side only.
const WORD='[\\p{L}\\p{M}\\p{N}]',bounded=(k:string)=>`${/^[\p{L}\p{M}\p{N}]/u.test(k)?`(?<!${WORD})`:''}${escapeRegExp(k)}${/[\p{L}\p{M}\p{N}]$/u.test(k)?`(?!${WORD})`:''}`;
// Compiled once per dictionary object (5,000 keys take ~3 ms); dictionaries are replaced on every change, never edited in place.
// Keys are matched in NFC like the text: an imported or pasted key may be decomposed. Of two spellings of one key the NFC one, sorted last, wins.
const compiledDictionaries=new WeakMap<Record<string,string>,{re:RegExp|null;readings:Map<string,string>}>();
function compileDictionary(dictionary:Record<string,string>){
 let c=compiledDictionaries.get(dictionary);if(c)return c;
 const readings=new Map(Object.entries(dictionary).filter(([k])=>k).sort(([a],[b])=>+(a===a.normalize('NFC'))-+(b===b.normalize('NFC'))).map(([k,v])=>[fixEth(k.normalize('NFC')),v])),keys=[...readings.keys()].sort((a,b)=>b.length-a.length);
 c={re:keys.length?new RegExp(keys.map(bounded).join('|'),'gu'):null,readings};compiledDictionaries.set(dictionary,c);return c;
}
// kg and km before these the engine reads right by itself, and spelled out it does not ("60 ki lô mét/h" → "trên hát").
const UNIT_TAIL='(?:[²³]|\\/(?:h|s|l|ha|[cdkm]?m[23²³]?)(?![\\p{L}\\p{N}]))',KG=new RegExp(`\\b(\\d+(?:[.,]\\d+)?)\\s*kg\\b(?!${UNIT_TAIL})`,'giu'),KM=new RegExp(`\\b(\\d+(?:[.,]\\d+)?)\\s*km\\b(?!${UNIT_TAIL})`,'giu');
// The dash of a range before an amount or such a unit: the engine drops it or reads "trừ" ("60 - 80km/h", "500.000-1.000.000đ").
// A loose dash after a plain number is no range ("Combo 2 - 50.000đ"), and one glued to a code or size needs spaces ("SP01-250.000đ", "L-35.000đ").
const PRICE='\\d{1,3}(?:[.,]\\d{3})+',DASH='[ \\t]*[-–][ \\t]*',MONEY='[ \\t]*(?:[₫đ]|đồng)(?!\\p{L})';
const RANGE=new RegExp(`((?<![\\d.,])${PRICE}(?=${DASH}${PRICE}${MONEY})|(?<![\\p{L}\\d.,/])\\d{1,3}(?=[-–]${PRICE}${MONEY})|\\d(?=${DASH}\\d[\\d.,]*[ \\t]*k[gm]${UNIT_TAIL}))${DASH}`,'giu'),CODE_DASH=new RegExp(`(\\p{L}\\d*)(?:[-–_]|(?<!\\d)\\.)(?=${PRICE}${MONEY})`,'gu');
// A name with a number and its price is no range: the engine reads "Gói 3 - 199k" as "ba nghìn một trăm…". Amounts that can be one stay ("Gói 2 - 3 triệu"),
// and so do words that are often part of another ("văn phòng 5 - 60 triệu") unless they start a line or a part of it.
const LABEL_PRICE=/(?=\p{L})(?<![\p{L}\p{M}])(?<!(?:mỗi|giá|đóng)[ \t]+)((?:(size)|combo|gói|set|mẫu|deal|sp|sản phẩm|(?<=(?:^|[^\p{L}\p{M}\d \t])[ \t]*)(?:mã|loại|bộ|hộp|hạng|phòng|bàn|món|phần|lô|căn))[ \t]+(?:số[ \t]+)?(\d{1,2}))[ \t]+[-–—][ \t]+(?=(\d+)(?:([.,]\d{3})+|[.,]\d{1,2})?[ \t]*(?:k|nghìn|ngàn|tr|triệu|tỷ|tỉ|[đ₫]|đồng)(?![\p{L}\p{M}]))/gimu;
// Dashes and slashes the pinned normaliser misreads: "3-5 ngày" as a date, "10%-20%" with "âm", "8h30-17h" with nothing, "anh/chị" with "trên". Rules, exceptions and the word list follow sea-g2p #27, #43 and #44 (Apache-2.0).
const TO='(?:[-–—]|[ \\t]+[-–—][ \\t]+)',ALONE='(?<![\\p{L}\\p{M}\\d.,/:_–—-])',NUM='\\d+(?:[.,]\\d+)*',CLOCK='\\d{1,2}(?:h(?:\\d{2})?|:\\d{2})',ENDS='(?![\\p{L}\\p{M}\\d²³:])';
const UNIT_RANGE=new RegExp(`${ALONE}(-?${NUM}([ \\t]?(?:°[CF]?|%|km/h|m/s|km[2²]|m[23²³]|kWh|km|cm|mm|kg|mg|ml|tr|GB|MB|TB|m|g|l|L|k|nghìn|ngàn|triệu|tỷ|tỉ)))${TO}(?=-?${NUM}\\2${ENDS})|${ALONE}(([$€¥£₩₫])${NUM}[KMB]?)${TO}(?=\\4\\d)|${ALONE}(${CLOCK})${TO}(?=${CLOCK}${ENDS})|${ALONE}(\\d{1,2})[-–—](?=\\d{1,2}h(?:\\d{2})?${ENDS})`,'gu');
const DAYS=/(?<!(?:^|[^\p{L}\p{M}])(?:ngày|hôm|mùng|mồng|lễ|dịp|tết|tháng)[ \t]+)(?<![\p{L}\p{M}\d.,/:_–—-])(\d{1,3})[-–—](\d{1,3})(?=[ \t]+(?:ngày|tuần|năm)(?![\p{L}\p{M}])(?![ \t]+(?:nay|này|ngoái|xưa|đó|ấy|\d)))/giu;
// A day range before its month is never a date ("ngày 5-7 tháng 3", "mùng 1-3 Tết"), and neither are two numbers right after "tháng" or "tuần" ("tháng 5-10", "tuần 3-5 buổi"), except the holiday in "cuối tháng 2-9"; the engine reads each as "ngày … tháng …".
const DATED=/(?<![\p{L}\p{M}\d.,/:_–—-])(\d{1,3})[-–—](\d{1,3})(?=[ \t]+tháng(?![\p{L}\p{M}])|(?<=(?:mùng|mồng|ngày)[ \t]+[\d–—-]+)[ \t]+tết(?![\p{L}\p{M}]|[ \t]+(?:thiếu nhi|độc lập|lao động|cơm mới|trông trăng|của)(?![\p{L}\p{M}]))|(?<=tết[ \t]+[\d–—-]+)[ \t]+ngày(?![\p{L}\p{M}]))/giu,NUMBERED=/(?<![\p{L}\p{M}])((tháng|tuần)[ \t]+)(?!2[-–—]9(?!\d))(\d{1,2})[-–—](\d{1,2})(?![\p{L}\p{M}\d/%]|[ \t]*[-–—][ \t]*\d|[.,:]\d)/giu;
const CHOICE='(?:anh|chị|em|ông|bà|cô|chú|bác|cậu|mợ|dì|thím|cháu|con|bố|mẹ|ba|má|cha|bạn|thầy|vợ|chồng|nội|ngoại|nam|nữ|trai|gái|và|hoặc|hay|có|không|đúng|sai|được|chưa|rồi)',CHOICES=new RegExp(`(?<![\\p{L}\\p{M}\\d/._-])${CHOICE}(?:/${CHOICE})+(?![\\p{L}\\p{M}\\d/_]|\\.[\\p{L}\\d])`,'giu');
const spanned=(m:string,a:string,b:string)=>+a<+b?`${+a} đến ${+b}`:m;
const readRanges=(s:string)=>s.replace(/^[^=\n]+$/gmu,line=>line.replace(UNIT_RANGE,(_m,unit?:string,_u?:string,money?:string,_s?:string,clock?:string,hours?:string)=>`${unit??money??clock??hours} đến `)).replace(DAYS,spanned).replace(DATED,spanned).replace(NUMBERED,(m,cue:string,noun:string,a:string,b:string)=>+a<+b?`${cue}${+a} đến ${+b}`:/^tháng$/iu.test(noun)&&+a<=12&&+b>0&&+b<+a?`${cue}${+a} đến tháng ${+b}`:m).replace(CHOICES,m=>m.replaceAll('/',' ')).replace(/\+84(?:[.–-]\d{2,4}){2,4}(?!\d)/g,m=>m.replace(/[.–-]/g,' '));
// Dates, scores, long amounts and phone numbers the pinned normaliser misreads. Rules follow sea-g2p e578b29 (two-digit years after a time word), 7d42053 (score words) and #46 (7+ digits before đồng), Apache-2.0.
// Every rule only rewrites to a form that normaliser reads right: "28/4 đến 3/5", "0912 345 678", and "(0912) 345 678" after hotline, where it takes the first group for a short number.
const isDay=(d:number,m:number)=>d>0&&d<=([31,29,31,30,31,30,31,31,30,31,30,31][m-1]??0),dayMonth=(d:number,m:number)=>`${d} tháng ${m===4?'tư':m}`,fullYear=(yy:number,born=false)=>!born&&yy>29&&yy<40?yy:yy+(yy<(born?new Date().getFullYear()%100+1:30)?2000:1900),dots=(n:string)=>n.replace(/\B(?=(?:\d{3})+$)/g,'.');
const ISO='(?:1[5-9]|20)\\d{2}([/-])\\d{1,2}\\2\\d{1,2}(?!\\d)',ISO_RANGE=new RegExp(`(?<![\\p{L}\\p{M}\\d.,/:_-])(${ISO})${DASH}(?=${ISO})`,'gu');
// Not a house number: "số 1979/2/12", "1979/2/12 Huỳnh Tấn Phát", "1806/12/17 đường Huỳnh Tấn Phát".
const ISO_DATE=/((?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)?(?<![\p{L}\p{M}\d.,/:_-])((?:1[5-9]|20)\d{2})([/-])(\d{1,2})\3(\d{1,2})(?![\p{L}\p{M}\d]|[.,/:-]\d|\/)(?<!(?:[Ss]ố|[Nn]hà|chỉ|[Hh]ẻm|[Nn]gõ|[Kk]iệt|[Đđ]ường|(?<![\p{L}\p{M}])(?:[Ởở]|[Tt]ại))[ \t:]+[\d/-]+)(?!(?<=(?<!(?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)\b\d{4}\/[\d/]+)[ \t]+(?:đường|phố|hẻm|ngõ|ngách|kiệt|phường)(?![\p{L}\p{M}]))(?!(?<=(?<!(?:[Nn]gày|[Mm]ùng|[Mm]ồng)[ \t]+)\b\d{4}\/(?:[1-9]\/\d+|\d+\/[1-9]))[ \t]+\p{Lu})/gu;
const SHORT_YEAR=/(?<![\p{L}\p{M}])((?:sinh(?:[ \t]+vào)?(?:[ \t]+ngày)?|ngày|hôm|sáng|trưa|chiều|tối|đêm|khuya)[ \t]+)(\d{1,2})([./-])(\d{1,2})\3(\d{2})(?:([ \t]*(?:đến|tới|[-–])[ \t]*)(\d{1,2})\3(\d{1,2})\3(\d{2}))?(?![\p{L}\p{M}\d]|[.,/-]\d)/giu;
// "10-15/3" and "28/4-3/5" may be fractions or marks ("từ 3-5/10 điểm", "1/2-2/3 dân số"): without a word for a day before them one part must be too large for that,
// and after such a cue or a week no counted noun may follow ("từ 25-30/1 lớp", "mỗi tuần 5-6/7 ngày").
const DAY_CUE='(?<![\\p{L}\\p{M}])((?:ngày(?<!(?:mỗi|một|hàng|hằng)[ \\t]+ngày)|hôm|mùng|mồng|tết|dịp|tuần(?<!(?:mỗi|một|hàng|hằng)[ \\t]+tuần)|hạn|(?:lễ|lịch)(?:[ \\t]+\\p{L}+)?:?)[ \\t]+(?:từ[ \\t]+)?|(?<!(?:t[ỷỉ] lệ|sĩ số|trung bình)(?:[ \\t]+|[ \\t]*:[ \\t]*))(?:từ|nghỉ|trong|diễn ra)[ \\t]+)',DAY_SPAN=new RegExp(`${DAY_CUE}(\\d{1,2})${DASH}(\\d{1,2})/(\\d{1,2})(?![\\p{L}\\p{M}\\d²³]|[ \\t]*[/%]|[.,:-]\\d)(?=[ \\t]+((?:ngày|tuần|tháng)(?![ \\t]+(?:nào|này|nay|sau|tới|đó|trong)(?![\\p{L}\\p{M}]))|(?:giờ|phút|giây|tiếng|buổi|tiết|điểm|câu|lớp|trường hợp|dân số)|(?<=/1[ \\t]+)(?:người|em|bạn|học sinh|sinh viên|học viên|giáo viên|nhân viên|ca|phòng|nhóm|tổ|đội|bàn|hộ|suất|phần|lần|trận|bài|bộ|hộp|gói))(?![\\p{L}\\p{M}])|)`,'giu');
const DATE_SPAN=new RegExp(`${DAY_CUE.replace(/\)$/,')?')}(?<![\\p{L}\\p{M}\\d.,/:_–-])(\\d{1,2})/(\\d{1,2})(/\\d{4})?${DASH}(\\d{1,2})/(\\d{1,2})(/\\d{4})?(?![\\p{L}\\p{M}\\d]|[.,/:-]\\d|/)`,'giu');
const MONTH_SPAN=new RegExp(`(?<![\\p{L}\\p{M}])(tháng[ \\t]+)(\\d{1,2})${DASH}(\\d{1,2})(?:/|[ \\t]+năm[ \\t]+)(\\d{4})(?![\\d/-])`,'giu'),MONTHS=new RegExp(`(?<![\\p{L}\\p{M}\\d.,/:_–-])(\\d{1,2}/\\d{4})${DASH}(?=(?:tháng[ \\t]+)?\\d{1,2}/\\d{4}(?![\\d/-]))`,'giu');
const SCORE=/(?<![\p{L}\p{M}])(t[ỉỷ] số(?![ \t]+\d(?!\d?[-–—]\d{1,2}(?:[ \t]*[,;(]|[ \t]+và)[ \t]*\d{1,2}[-–—]\d))(?:[ \t]+(?:của|trận đấu|trận|chung cuộc|chung kết|cuối cùng|hiện tại|hiệp (?:một|hai|[12])))*(?:(?:[ \t]+(?:đang|hiện|vẫn|tạm))?[ \t]+là|[ \t]*:)?[ \t]+)(\d{1,2})[ \t]*[-–—][ \t]*(\d{1,2})(?![\p{L}\p{M}\d]|[ \t]*(?:%|phần trăm|lần)|[/.,:]\d|[ \t]*[-–—][ \t]*\d)((?:(?:[ \t]*[,;(]|[ \t]+và)[ \t]*\d{1,2}[-–—]\d{1,2}(?![\p{L}\p{M}\d]|[ \t]*(?:%|phần trăm|lần)|[/.,:]\d|[ \t]*[-–—][ \t]*\d|[ \t]+(?!(?:và|sau|ở|trong|nghiêng|hiệp|rồi|cho|đã|giúp|đưa|thì|là)(?![\p{L}\p{M}]))\p{L}))*)/giu;
const MILLIONS=new RegExp(`(?<![\\p{L}\\p{M}\\d.,])([1-9]\\d{6,14})(${DASH}|[ \\t]+(?:đến|tới|hoặc)[ \\t]+)([1-9]\\d{6,14})(?=[ \\t]*(?:[₫đĐ]|[đĐ]ồng|ĐỒNG)(?!\\p{L}))|(?<![\\p{L}\\p{M}\\d.,])([1-9]\\d{6,14})(?=[ \\t]*(?:(?:đồng|ĐỒNG|Đồng(?![ \\t]+(?!Việt Nam)\\p{Lu}))(?![ \\t]+(?:ý|thời|loạt|hồ|nghiệp|bộ|tình|hành|đội|sở hữu|chí|kiểm(?![ \\t]+tra)|giá(?![ \\t]+trị)))|[đĐ]ô [lL]a)(?!\\p{L}))`,'gu');
const SEP='\\)?[ \\u00a0.–-]?',PHONE=new RegExp(`(?<![\\p{L}\\p{M}\\d+]|\\d[.,])((?:hotline|tổng đài|đầu số)[ \\t]+)?(?<![\\p{L}\\p{M}\\d+])(?:\\((?=0\\d{2,3}\\)))?(0(?:[35789]\\d(?:${SEP}\\d){7}|2\\d(?:${SEP}\\d){8}))(?![.,:]?\\d|/[1-9]|[–-]\\d{1,2}(?!\\d)|[ \\u00a0][1-9]\\d{2})`,'giu');
const PHONE84=new RegExp(`(?:\\(\\+84\\)|\\+84)[ \\u00a0.–-]?(?:\\(0\\)[ \\u00a0]?)?\\(?((?:[35789](?:${SEP}\\d){8}|2(?:${SEP}\\d){9}))(?![.,]?\\d)`,'gu'),SHORT_PHONE=/(?<![\p{L}\p{M}])((?:hotline|tổng đài|đầu số|gọi|điện thoại|liên hệ|s?đt|cskh)[ \t]*:?[ \t]+(?:số[ \t]+)?)(1[89]00(?:[ .–-]?\d){4}(?:(?:[ .–-]?\d){2})?)(?![.,]?\d|[ .–-]\d)/giu;
/** Digits of a phone number without its 0 or 84, in groups the engine reads one by one; groups typed that way already are kept. */
const phoneGroups=(n:string)=>n[0]!=='2'?[n.slice(0,3),n.slice(3,6),n.slice(6)]:/^2[48]/.test(n)?[n.slice(0,2),n.slice(2,6),n.slice(6)]:[n.slice(0,3),n.slice(3,6),n.slice(6)];
const readNumbers=(s:string)=>!/\d/.test(s)?s:s
 .replace(PHONE,(m,cue:string|undefined,n:string)=>{const d=n.replace(/\D/g,'');if(d===m.slice((cue??'').length))return m;const typed=n.match(/\d+/g)!.join(' '),[a,b,c]=(/^\d{3,4}(?: \d{3,4}){2}$/.test(typed)?typed:'0'+phoneGroups(d.slice(1)).join(' ')).split(' ');return cue?`${cue}(${a}) ${b} ${c}`:`${a} ${b} ${c}`;})
 .replace(/(?<=\d{3})\/(?=0\d{2,3} \d{3,4} \d{3,4}(?!\d))/g,', ').replace(PHONE84,(m,n:string)=>/^\+(?:\d+|84(?: \d{2,4}){2,4}|84(?:[.–-]\d{2,4}){2,4})$/.test(m)?m:`+84 ${phoneGroups(n.replace(/\D/g,'')).join(' ')}`).replace(SHORT_PHONE,(_,cue:string,n:string)=>cue+n.replace(/\D/g,''))
 .replace(ISO_RANGE,'$1 đến ').replace(ISO_DATE,(m,cue:string|undefined,y:string,_s,mo:string,d:string)=>isDay(+d,+mo)?`${cue??'ngày '}${dayMonth(+d,+mo)} năm ${y}`:m)
 .replace(SHORT_YEAR,(m,cue:string,d:string,_s,mo:string,y:string,to?:string,d2='',mo2='',y2='')=>isDay(+d,+mo)&&(!to||isDay(+d2,+mo2))?`${cue}${/(?:ngày|hôm)[ \t]+$/iu.test(cue)?'':'ngày '}${dayMonth(+d,+mo)} năm ${fullYear(+y,/^sinh/iu.test(cue))}${to?` đến ngày ${dayMonth(+d2,+mo2)} năm ${fullYear(+y2)}`:''}`:m)
 .replace(DAY_SPAN,(m,cue:string,a:string,b:string,mo:string,noun?:string)=>+a>0&&+a<+b&&isDay(+b,+mo)&&(+b>+mo||!WEAK_CUE.test(cue))&&!(noun&&/^(?:từ|nghỉ|trong|diễn ra|tuần)[ \t]+$/iu.test(cue))?`${cue}${+a} đến ${dayMonth(+b,+mo)}`:m)
 .replace(DATE_SPAN,(m,cue:string|undefined,d:string,mo:string,y='',d2='',mo2='',y2='')=>isDay(+d,+mo)&&isDay(+d2,+mo2)&&(y||y2||+d>+mo||+d2>+mo2||cue&&!WEAK_CUE.test(cue))&&(y||+mo<+mo2||mo===mo2&&+d<+d2||+mo-+mo2>5)?cue||y||y2?`${cue??''}${/(?:ngày|hôm|mùng|mồng)[ \t]+$/iu.test(cue??'')?'':'ngày '}${dayMonth(+d,+mo)}${y&&' năm '+y.slice(1)} đến ngày ${dayMonth(+d2,+mo2)}${y2&&' năm '+y2.slice(1)}`:`${d}/${mo} đến ${d2}/${mo2}`:m)
 .replace(MONTH_SPAN,(m,cue:string,a:string,b:string,y:string)=>+a>0&&+a<+b&&+b<=12?`${cue}${+a} đến tháng ${+b} năm ${y}`:m).replace(MONTHS,'$1 đến ')
 .replace(SCORE,(_,cue:string,a:string,b:string,sets:string)=>`${cue}${a} ${b}${sets.replace(/(?<=\d)[-–—](?=\d)/g,' ')}`).replace(MILLIONS,(_,a?:string,to?:string,b?:string,n?:string)=>n?dots(n):`${dots(a!)}${/\p{L}/u.test(to!)?to:' đến '}${dots(b!)}`);
const WEAK_CUE=/^(?:từ|nghỉ|trong|diễn ra)[ \t]+$/iu;
// A minus typed as U+2212 is a sign wherever a number follows and is a plain dash between two values. A hyphen is one before a currency sign or a level, where the engine drops it, and before other money or a length after a word for a value that can be negative, before money after a mark such as ":" too; elsewhere it is as often the dash of a label ("Nước mắm -500ml", "Phụ kiện gồm: -2m cáp"), so it stays. Of a value that can be negative up to four words may stand before the mark ("Mực nước còn: -5m"), and only after such a value or "là" is the hyphen of a weight or volume a sign ("Chênh lệch: -500ml").
// After a number, with or without its unit, it is a loose range ("5 -10 m", "10 USD -20 USD"), and at the start of a line before a length a list mark. After sea-g2p 20b0720 and df626df (Apache-2.0).
const MEASURE='(?:(?:lỗ|biển|thay đổi|biến động)(?:[ \\t]+|[ \\t]*[:(][ \\t]*)|(?:lệch|độ sâu|độ cao|mực nước|số dư|nhuận|sai số|cân bằng dịch)(?:[ \\t]+|(?:[ \\t]+\\p{L}+){0,4}[ \\t]*[:(][ \\t]*))',BELOW=`(?:(?<![\\p{L}\\p{M}])(?:${MEASURE}|(?:từ|đến|tới|và|hay|là|còn|xuống|bằng)[ \\t]+))`,LOOSE='(?<![\\p{L}\\p{M}\\d.,/_–—)%°²³-])(?<!\\d[ \\t]?(?!(?:đến|tới|và|hay|là|còn)[ \\t])[\\p{L}°%²³$€]{0,4}[ \\t])',SIGN=new RegExp(`(?=[-\\u2212])${LOOSE}(?:\\u2212(?=[$€¥£₩₫₿₹₽]?\\d)|-(?=[$€¥£₩₫₿₹₽]\\d)|(?<=${BELOW}|[([:=,;][ \\t]*)-(?=\\d[\\d.,]*[ \\t]?(?:USD|EUR|euro|VND|VNĐ|JPY|GBP|CNY)(?![\\p{L}\\p{M}\\d²³]))|(?<=${BELOW})-(?=\\d[\\d.,]*[ \\t]?[cdmn]?m(?![\\p{L}\\p{M}\\d²³]))|(?<=(?<![\\p{L}\\p{M}])(?:${MEASURE}|(?:là|xuống|bằng)[ \\t]+))-(?=\\d[\\d.,]*[ \\t]?(?:[km]?g|ml|l|lít)(?![\\p{L}\\p{M}\\d²³]))|(?<!^[ \\t]*)-(?=\\d[\\d.,]*[ \\t]?(?:km/h|m/s|dB)(?![\\p{L}\\p{M}\\d²³])))`,'gimu');
// Spelled out after it, the engine reads the hyphen of a label as a minus ("Gạo -5kg" is right, "Gạo -5 ki lô gam" is "âm năm"). After a mark, a linking word or a value it may be one and stays ("Kết quả: -3kg", "từ -5 kg").
const LABEL_DASH=new RegExp(`(?=-\\d)(?<=\\p{L}[\\p{L}\\p{M}\\d]*[ \\t]+)(?<!(?<![\\p{L}\\p{M}])(?:${MEASURE}|(?:từ|đến|tới|là|còn|xuống|bằng)[ \\t]+))-(?=\\d+\\s*kg\\b(?!${UNIT_TAIL}))`,'giu');
// The marks of an exam question are no money: "mỗi câu 2đ", "Câu 1 (1,5đ)". "Bài 5đ" may be its part đ and stays.
const EXAM_MARK=/(?<![\p{L}\p{M}])((?:mỗi[ \t]+(?:câu|ý|bài)[ \t]+\(?|(?:câu|ý|bài)[ \t]+\d{1,2}[ \t]*[(:][ \t]*)(?:10|\d(?:[.,]\d{1,2})?))[ \t]?đ(?![\p{L}\p{M}\d/])/giu;
function normalizeSpoken(text:string,dictionary:Record<string,string>,codeSwitch=false):string {
 const {re,readings}=compileDictionary(dictionary);
 let out=stripMarkup(text.normalize('NFC'));
 if(re)out=out.replace(re,m=>readings.get(m)!);
 out=readRanges(readNumbers(out.replace(EXAM_MARK,'$1 điểm').replace(LABEL_PRICE,(m,name:string,sure:string|undefined,n:string,price:string,thousands?:string)=>sure||thousands||+price<+n||+price>10*+n?`${name}, `:m).replace(/\u2212(?<=(?:[\d)%°²³][ \t]*|[\p{L}\p{M}])\u2212|[\p{L}\p{M}][ \t]+\u2212(?=[ \t]))/gu,'-'))).replace(SIGN,'âm ').replace(/\b(\d{1,2})\/(\d{1,2})\/(\d{4})\b/g,(_,d,m,y)=>`${dayMonth(+d,+m)} năm ${y}`).replace(RANGE,'$1 đến ').replace(CODE_DASH,'$1 - ').replace(/(\d[\d.,]*)\s*[₫đ](?=\s|[.,;!?]|$)/g,(_,n)=>/\d{7}/.test(n)?`${n}đ`:`${n} đồng`).replace(/(\d\s*)₫/g,'$1đ').replace(LABEL_DASH,'').replace(KG,'$1 ki lô gam').replace(KM,'$1 ki lô mét')
  // An amount keeps its dots: the engine reads "1500000 đồng" digit by digit (but "1500000đ" right), and a negative amount only with "đồng" or "âm".
  // Readings pinned sea-g2p 0.10.0 gets wrong (its issues #20, #21, #22, #25): đ/cp → "địa chỉp", -2,5 loses the sign, 50k → "năm mươi ca", 1.2B → "bê", rate 1.1200 → a date, ₿₹₽¢ dropped.
  .replace(/(?<!\p{L})(\d?)\s*đ\/(c\p{L}+)/gu,(_,d,u)=>u==='cp'?`${d&&d+' '}đồng trên cổ phiếu`:d?`${d} đồng/${u}`:`đồng trên ${u}`).replace(/(?<![\p{L}\d])[-\u2212](?=\d+,\d|\d[\d.,]*\s*đ(?!\p{L}))/gu,'âm ').replace(/(?<![\p{L}\d.,])(\d[\d.,]*)k(?![\p{L}\d])/gu,'$1 nghìn').replace(/(?<![\p{L}\d.,])(\d+)[.,](\d+)B(?![\p{L}\d])/gu,'$1,$2 tỷ')
  .replace(/(?<![\d.,])(\d{1,2})\.(\d{4})(?!\d|[.,]\d)/g,(m,a,b)=>+a>=1&&+a<=12&&(+b<1900||+b>2100)?`${a} chấm ${[...b].join(' ')}`:m).replace(/([₿₹₽¢])\s*(\d(?:[\d.,]*\d)?)|(\d(?:[\d.,]*\d)?)\s*([₿₹₽¢])/gu,(_,s,a,b,t)=>`${a??b} ${CURRENCY[s??t]}`);
 return codeSwitch?tagEnglish(out):out;
}
const SENTENCE_END=/(?<=[.!?…]["'”’)\]]*)\s+/gu;
// A mark such as "[nghỉ 0.5s]" or "[thở dài]" is never cut, although it holds a space. Longer than 60 characters it is an unclosed bracket, not a mark.
const MARK=new RegExp(`(?=\\[[^\\]]{0,60}\\])(?:${PAUSE_MARK.source}|${CUE_MARK.source})`,'giu'),WORD_OR_MARK=new RegExp(`(?:${MARK.source}|\\S)+`,'giu'),CHAR_OR_MARK=new RegExp(`${MARK.source}|\\S`,'giu');
function splitWords(text:string,max:number):string[]{const out:string[]=[];let current='';for(const word of text.match(WORD_OR_MARK)??[]){if(current.length+word.length+1>max&&current){out.push(current);current='';}if(word.length>max){if(current)out.push(current);current='';for(const c of word.match(CHAR_OR_MARK)!){if(current&&current.length+c.length>max){out.push(current);current='';}current+=c;}out.push(current);current='';}else current+=(current?' ':'')+word;}if(current)out.push(current);return out;}
// Each line is its own paragraph; sentences are packed up to max chars and only a single over-long sentence is cut (at word boundaries).
export function splitText(input:string,max=500):string[]{const out:string[]=[];for(const para of input.trim().split(/\n+/)){let current='';for(const sentence of para.trim().replace(/\s+/g,' ').split(SENTENCE_END)){if(!sentence)continue;if(current&&current.length+1+sentence.length<=max){current+=' '+sentence;continue;}if(current)out.push(current);if(sentence.length<=max)current=sentence;else{const parts=splitWords(sentence,max);current=parts.pop()!;out.push(...parts);}}if(current)out.push(current);}return out;}
/** Where to resume when the listener switches take while one plays: the same distance from the start of speech, kept inside the trim window of the take being left and of the one entered (`from` and `to` are their recipes). */
export function switchOffset(playedMs:number,from:Pick<Recipe,'trim_start_ms'|'trim_end_ms'|'duration_ms'>,to:Pick<Recipe,'trim_start_ms'|'trim_end_ms'|'duration_ms'>):number{
 const len=(r:typeof from)=>Math.max(0,(r.trim_end_ms??r.duration_ms)-r.trim_start_ms);
 return Math.round(Math.min(Math.max(playedMs||0,0),len(from),len(to)));
}
/** Trim for a take: its speech edges as the worker found them; the whole take when it has none (older takes) or when the segment's fades (`fade_ms`, in + out) would not fit inside them. */
export function takeTrim(take?:Take,fade_ms=0){const start=take?.speech_start_ms??0,end=take?.speech_end_ms??null;return take&&(end??take.duration_ms)-start>=fade_ms?{trim_start_ms:start,trim_end_ms:end}:{trim_start_ms:0,trim_end_ms:null};}
export function makeSegment(text=''):Segment{return {id:uid(),text,normalized_text:text,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0};}
// ---- Pauses between passages -------------------------------------------------------------------------------------------------------------
// People never rest twice for the same time. Measured in long Vietnamese readings (five recordings, 113 minutes): around its median a pause
// spreads by 0.27 on a log scale, and a paragraph or another speaker's words rest 1.2 to 1.4 times as long as a sentence. The rests at titles,
// scenes and chapters are chosen, since those recordings have too few. `SPREAD` is that spread as 32 equally likely
// steps in thousandths of the median, whole numbers so that src-tauri/src/script.rs, which has the same rule, gives the same gaps.
const SPREAD=[559,636,682,717,748,774,799,822,844,866,887,907,928,948,969,989,1011,1032,1055,1078,1102,1128,1155,1184,1216,1251,1291,1338,1394,1466,1572,1789];
/** The silence a listener hears, in ms (the median): where a sentence had to be cut, after one, after a paragraph or another speaker's words, after a title, at a break between scenes, before a chapter. */
const REST={cut:300,sentence:500,paragraph:700,title:1000,scene:1200,chapter:1500};
export const EDGES_MS=160; // of that silence, what the two takes bring: 80 ms is kept at each speech edge
const ENDED=/[.!?…]["'”’)\]]*$/u,MARK_LAST=/\0[\s.!?…,;:"'”’)\]]*$/u,marksOut=(s:string)=>s.normalize('NFC').replace(PAUSE_MARK,'\0').trim();
interface Said {text:string;speaker:string;chapter?:string|null;scene?:boolean;cue_start_ms?:number|null;goes_on?:boolean}
/** A natural `gap_ms` after each of `rows`, which follow each other. It depends on the words alone, so the same text always rests the same. Two rows are of one paragraph when they would not have fitted into one passage, when they come from subtitles, when the second goes on with a small letter in the middle of a sentence, or when the caller says so (`goes_on`): two sentences of a passage that was split look like two paragraphs later. Next to a pause mark it is 0: the pause is as long as the user wrote. After the last row it is the 300 ms it always was. */
export function naturalGaps(rows:readonly Said[]):number[]{
 let last=-9;const seen=new Map<string,number>();
 return rows.map((a,i)=>{const b=rows[i+1];if(MARK_LAST.test(marksOut(a.text))||b&&marksOut(b.text).startsWith('\0'))return 0;if(!b)return 300;
  const ended=ENDED.test(a.text.trim()),same=a.speaker===b.speaker&&(a.goes_on||a.cue_start_ms!=null||!ended&&/^\s*\p{Ll}/u.test(b.text)||a.text.length+1+b.text.split(SENTENCE_END)[0].length>500);
  const rest=b.chapter?REST.chapter:a.scene?REST.scene:a.chapter&&a.chapter===a.text?REST.title:!same?REST.paragraph:ended?REST.sentence:REST.cut;
  const pair=`${a.text}\n${b.text}`,again=seen.get(pair)??0,key=again?`${pair}\n${again}`:pair;seen.set(pair,again+1); // the same two lines again rest for another time
  let h=0x811c9dc5;for(let k=0;k<key.length;k++)h=Math.imul(h^key.charCodeAt(k),0x01000193);
  let step=(h^(h>>>16))&31;if(Math.abs(step-last)<3)step=(step+11)&31;last=step; // never the same rest twice in a row
  return Math.round(rest*SPREAD[step]/1000)-EDGES_MS;});
}
/** New segments of the chunks of a text, with natural pauses between them, to stand after the segments `old`. */
export function chunkSegments<T extends Said>(chunks:readonly T[],old:readonly Segment[]=[]):Segment[]{const gaps=naturalGaps([...old,...chunks]).slice(old.length);return chunks.map(({scene:_,...c},i)=>({...makeSegment(c.text),...c,gap_ms:gaps[i]}));}
/** `old` and then `added`. The last old segment had nothing after it, so its rest is worked out again, but only when it is still the one it got for that: not one the user typed, nor one that is the same as the rest before it, where the whole text rests evenly. */
export function appendSegments(old:readonly Segment[],added:readonly Segment[]):Segment[]{
 const n=old.length-1,last=old[n],all=[...old,...added];
 if(last&&added.length&&last.gap_ms===naturalGaps([last])[0]&&old[n-1]?.gap_ms!==last.gap_ms)all[n]={...last,gap_ms:naturalGaps(all)[n]};
 return all;
}
// A line "Tên: lời" or "[Tên]: lời" names its speaker. The name is at most 30 characters with no digits or URL (so "8:30" and "http://…" are not labels),
// except the app's own "Người 2: …", which a TXT export of a transcript with speakers writes: in either Unicode spelling and only with a
// space after the colon, so "Người 8:30 sáng" stays text.
const OWN_LABEL=/^\s*\[?Người \d{1,3}\]?\s*[:：]\s/u;
const LABEL=/^\s*(?:\[([^\][:\n]+)\]|([^:[\]\n]{1,30}?))\s*[:：](?!\/\/)\s*(.*)$/u;
// Only with `dash` (the paste preview's opt-in): "Tên - lời", also with – or —. The name starts with a capital and has at most 4 words and no digits, URL or @, so "8 - 10 người" stays text.
const DASH_LABEL=/^\s*(\p{Lu}[^\-–—:\n]{0,29}?)\s+[-–—]\s+(.+)$/u;
const dashLabelOf=(line:string)=>{const m=line.match(DASH_LABEL);return m&&m[1].split(/\s+/).length<=4&&!/\d|www\.|@/i.test(m[1])?{name:m[1],rest:m[2]}:null;};
// A line starting with [P1] (any case, spaces allowed inside) starts a chapter; the rest of the line is ordinary script text.
const CHAPTER=/^\s*\[\s*P(\d+)\s*\](.*)$/i;
// A Markdown heading, which is also how the EPUB reader marks a chapter: the marks are not read, and the first two levels start a chapter of that name.
const HEADING=/^\s*(#{1,6})\s+(.*)$/s,bare=(s:string)=>{let n=s.length;while(n&&/[\s#]/.test(s[n-1]))n--;return s.slice(0,n);}; // a loop, since a pattern for the closing marks takes quadratic time on a long run of them
const labelOf=(line:string)=>{const m=line.trim().match(LABEL),name=(m?.[1]??m?.[2])?.trim();if(!m||!name||name.length>30)return null;if(!/\d|www\.|@/i.test(name))return {name,rest:m[3]};return OWN_LABEL.test(line.normalize('NFC'))?{name:name.normalize('NFC'),rest:m[3]}:null;};
/** Script chunks of pasted text. A cast has at least two labelled lines and, unless `cast` says so, one in four lines labelled, so a "Lưu ý:" here and there in a long text stays text: each label then starts a block (continuing until the next label) spoken by that name. Otherwise, or with `cast` false, one speaker reads everything. */
export function scriptChunks(text:string,{dash=false,cast}:{dash?:boolean;cast?:boolean}={}):{speaker:string;text:string;chapter?:string;/** A break between scenes follows. */scene?:boolean}[]{
 // Lines without words are left out; a pause on a line of its own belongs to the text before it, unless that is a title.
 const rows:string[]=[];let last=-1,title=false;for(const l of text.split(/\r?\n/)){if(!l.trim())rows.push(l);else if(hasWords(l)){last=rows.push(l)-1;title=HEADING.test(l);}else if(l.search(SCENE_BREAK)>=0)rows.push(SCENE);else if(last>=0&&!title)rows[last]+=(l.normalize('NFC').match(PAUSE_MARK)??[]).map(m=>` ${m}`).join('');}
 const lines=rows.map(raw=>{
  // "[P1] text" or "[P1]: text", or the marker right after a speaker label: "Lan: [P1] text"
  const h=raw.match(HEADING);if(h){const name=bare(h[2]);return {line:name,label:null,chapter:h[1].length<3&&name?name:undefined};}
  const m=raw.match(CHAPTER);let line=m?m[2].replace(/^\s*[:：]/,'').trim():raw,label=labelOf(line)??(dash?dashLabelOf(line):null),chapter=m?`P${m[1]}`:undefined;
  const after=!chapter&&label?label.rest.match(CHAPTER):null;
  if(after&&label){chapter=`P${after[1]}`;label={...label,rest:after[2].trim()};line=raw.replace(/\[\s*P\d+\s*\]\s*/i,'');}
  return {line,label,chapter};
 }),labels=lines.filter(l=>l.label).length,labelled=labels>1&&(cast??labels*4>=lines.filter(l=>l.line.trim()&&l.line!==SCENE).length),blocks=[{speaker:'Người dẫn',lines:[] as string[],chapter:undefined as string|undefined}];
 for(const {line,label,chapter} of lines){if(labelled&&label)blocks.push({speaker:label.name,lines:[label.rest],chapter});else if(chapter)blocks.push({speaker:blocks.at(-1)!.speaker,lines:[line],chapter});else blocks.at(-1)!.lines.push(line);}
 let pending:string|undefined;// a marker with no text yet waits for the next chunk
 const out:ReturnType<typeof scriptChunks>=[];
 for(const b of blocks){pending=b.chapter??pending;for(const text of splitText(b.lines.join('\n'))){if(text===SCENE){if(out.length)out[out.length-1].scene=true;continue;}out.push({speaker:b.speaker,text,...(pending&&{chapter:pending})});pending=undefined;}}
 return out;
}
/** A pasted cast: two or more lines in which, with dash labels on, someone other than the narrator speaks. */
export const castLines=(text:string)=>text.trim().includes('\n')&&scriptChunks(text,{dash:true}).some(c=>c.speaker!=='Người dẫn');
/** Chapter label of a segment ('' when it starts none). */
export const chapterOf=(s:Segment)=>s.chapter?.trim()||'';
/** Chapters of a script: a segment belongs to the nearest chapter start at or before it; segments before the first start form `P0`. Empty when no segment starts a chapter. */
export function chapterGroups(segments:Segment[]):{label:string;segments:Segment[]}[]{
 if(!segments.some(chapterOf))return [];
 const groups:{label:string;segments:Segment[]}[]=[];
 for(const s of segments){if(chapterOf(s)||!groups.length)groups.push({label:chapterOf(s)||'P0',segments:[s]});else groups.at(-1)!.segments.push(s);}
 return groups;
}
/** Title and chapters of an M4B export: the first segment and label of each chapter, titles cut to the 512 UTF-8 bytes the backend accepts. */
export function audiobook(name:string,segments:Segment[],format='M4B'):{title?:string;chapters:{index:number;title:string}[]}{
 const cut=(text:string)=>{let out='',size=0;for(const c of text.trim()){size+=new TextEncoder().encode(c).length;if(size>512)break;out+=c;}return out.trimEnd();};
 let index=0;const chapters=chapterGroups(segments).map(g=>{const c={index,title:cut(g.label)};index+=g.segments.length;return c;});
 if(chapters.length>1000)throw Error(`${format} chứa tối đa 1.000 chương, dự án này có ${chapters.length.toLocaleString('vi-VN')}. Gộp bớt chương hoặc chọn định dạng khác.`);
 return {title:cut(name)||undefined,chapters};
}
/** What an MP4 shows above its words: the chapter being read, else the project's name. No name that only repeats the first words, and none for what stands before the first chapter. */
export function videoTitles(name:string,segments:Segment[]):{title?:string;chapters:{index:number;title:string}[]}{
 const {title,chapters}=audiobook(name,segments,'MP4'),head=title?.replace(/…$/,'')??'',opening=spokenText(segments.slice(0,3).map(s=>s.text).join(' ').replace(/<\/?en>/g,''));
 return {title:!head||AUTO_NAMES.includes(head)||opening.startsWith(head)?undefined:title,chapters:chapters.filter(c=>c.index>0||chapterOf(segments[0]))};
}
/** Names a project gets by itself. */
export const AUTO_NAMES=['Dự án mới','Dự án đầu tiên'];
/** Job and file name of the n-th chapter (1-based): `001-P1`. The label is NFC-normalized and keeps letters, digits, `-` and `_` (spaces become `_`), at most 80 characters. */
/** The name a project gets from its first words: at most 40 characters, cut at a word. */
export function titleFrom(text:string):string{
 const all=[...spokenText(text).replace(/<\/?en>/g,'')],head=all.slice(0,40).join(''),cut=all.length>40&&all[40]!==' '?head.replace(/\s+\S*$/u,''):head,title=cut.replace(/[\s.,;:!?…–—-]+$/u,'');
 return title?title+(all.length>40?'…':''):'Dự án mới';
}
/** A project name as a file name Windows accepts; 'vang' when nothing is left of it. */
export const fileName=(name:string)=>[...name.normalize('NFC').replace(/[\\/:*?"<>|\p{Cc}]/gu,' ').replace(/\s+/g,' ').trim()].slice(0,80).join('').replace(/[. ]+$/,'')||'vang';
export function chapterFileName(order:number,label:string):string{const clean=[...label.normalize('NFC').trim().replace(/\s+/g,'_').replace(/[^\p{L}\p{N}_-]/gu,'')].slice(0,80).join('');return String(order).padStart(3,'0')+(clean?`-${clean}`:'');}
export function splitTranscript(row:TranscriptSegment):[TranscriptSegment,TranscriptSegment]{const words=row.text.split(/\s+/);if(words.length<2||row.end_ms-row.start_ms<2)throw Error('Cần ít nhất hai từ để chia đoạn');const n=Math.ceil(words.length/2);const mid=Math.round(row.start_ms+(row.end_ms-row.start_ms)*n/words.length);return [{...row,text:words.slice(0,n).join(' '),end_ms:mid},{id:uid(),start_ms:mid,end_ms:row.end_ms,text:words.slice(n).join(' '),...(row.speaker!==undefined&&{speaker:row.speaker}),...(row.doubt&&{doubt:row.doubt})}];}
export function mergeTranscript(a:TranscriptSegment,b:TranscriptSegment):TranscriptSegment{return {...a,start_ms:Math.min(a.start_ms,b.start_ms),end_ms:Math.max(a.end_ms,b.end_ms),text:a.text+' '+b.text,...((a.doubt||b.doubt)&&{doubt:[...a.doubt??[],...b.doubt??[]]})};}
export interface Recipe {duration_ms:number;trim_start_ms:number;trim_end_ms:number|null;gap_ms:number;fade_in_ms:number;fade_out_ms:number;gain_db:number}
export function validateRecipe(c:Recipe):void {const end=c.trim_end_ms??c.duration_ms;if(![c.duration_ms,c.trim_start_ms,end,c.gap_ms,c.fade_in_ms,c.fade_out_ms,c.gain_db].every(Number.isFinite)||c.trim_start_ms<0||end>c.duration_ms||end<=c.trim_start_ms||c.gap_ms<0)throw Error('Điểm cắt và khoảng nghỉ phải nằm trong thời lượng bản đọc');if(c.fade_in_ms<0||c.fade_out_ms<0||c.fade_in_ms+c.fade_out_ms>end-c.trim_start_ms)throw Error('To dần và nhỏ dần dài hơn đoạn');}
export function clipDuration(c:Recipe):number {validateRecipe(c);return (c.trim_end_ms??c.duration_ms)-c.trim_start_ms+c.gap_ms;}
/** Where a segment can be cut: outside marks, with words on both sides (the worker rejects a segment of nothing but pause marks). */
function cuts(t:string){
 const spoken=t.replace(PAUSE_MARK,m=>' '.repeat(m.length)),first=spoken.search(/\S/),end=spoken.trimEnd().length,marks=[...t.matchAll(MARK)].map(m=>[m.index,m.index+m[0].length]);
 const markAt=(i:number)=>marks.find(([a,b])=>a<i&&i<b),ok=(i:number)=>first>=0&&first<i&&i<end&&!markAt(i);
 return {markAt,ok,at:(re:RegExp)=>[...t.matchAll(re)].map(m=>m.index!).filter(ok)};
}
// Split at the cursor when it is inside the text (a cursor inside a pause mark or cue moves behind it, or before it when no words follow), else at the sentence (then word) boundary closest to the middle. The first half keeps id, takes and recipe.
export function splitSegment(s:Segment,cursor?:number,dictionary:Record<string,string>={}):[Segment,Segment]{
 const t=s.text,mid=t.length/2,closest=(m:number[])=>m.sort((a,b)=>Math.abs(a-mid)-Math.abs(b-mid))[0];
 const c=cuts(t),wanted=(cursor===undefined?[]:[...c.markAt(cursor)??[cursor]].reverse()).find(c.ok);
 const at=wanted??closest(c.at(SENTENCE_END))??closest(c.at(/\s+/g));
 if(at===undefined)throw Error('Đoạn cần ít nhất hai từ để chia');
 const a=t.slice(0,at).trim(),b=t.slice(at).trim(),cut=s.cue_start_ms!=null&&s.cue_end_ms!=null?Math.round(s.cue_start_ms+(s.cue_end_ms-s.cue_start_ms)*a.length/(a.length+b.length)):undefined;
 return [{...s,text:a,normalized_text:normalizeText(a,dictionary),gap_ms:naturalGaps([{...s,text:a,goes_on:true},{...s,chapter:undefined,text:b}])[0],...(cut!==undefined&&{cue_end_ms:cut})},{...s,id:uid(),chapter:undefined,text:b,...(cut!==undefined&&{cue_start_ms:cut}),normalized_text:normalizeText(b,dictionary),takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0}];
}
export function mergeSegments(a:Segment,b:Segment,dictionary:Record<string,string>={}):Segment{const text=[a.text.trim(),b.text.trim()].filter(Boolean).join(' ');return {...a,text,normalized_text:normalizeText(text,dictionary),gap_ms:b.gap_ms,...(a.cue_start_ms!=null&&a.cue_end_ms!=null&&b.cue_start_ms!=null&&b.cue_end_ms!=null&&{cue_start_ms:Math.min(a.cue_start_ms,b.cue_start_ms),cue_end_ms:Math.max(a.cue_end_ms,b.cue_end_ms)})};}
// Takes are append-only and server-owned: restoring an older snapshot must keep every take of the current project, plus new segments that already own takes.
export function restoreSnapshot(snap:Project,cur:Project):Project{
 const byId=new Map(cur.segments.map(s=>[s.id,s]));
 const segments=snap.segments.map(s=>{const c=byId.get(s.id);if(!c)return s;const known=new Set(s.takes.map(t=>t.id));return {...s,takes:[...s.takes,...c.takes.filter(t=>!known.has(t.id))],...(s.selected_take_id==null&&c.selected_take_id!=null&&{selected_take_id:c.selected_take_id,trim_start_ms:c.trim_start_ms,trim_end_ms:c.trim_end_ms})};});
 const ids=new Set(segments.map(s=>s.id));cur.segments.forEach((s,i)=>{if(!ids.has(s.id)&&s.takes.length)segments.splice(Math.min(i,segments.length),0,s);});
 return {...snap,segments,id:cur.id,name:cur.name,revision:cur.revision,updated_at:cur.updated_at};
}
export const validRange=(start:number,end:number)=>Number.isFinite(start)&&Number.isFinite(end)&&start>=0&&end>start;
export function addTranscriptRow(rows:TranscriptSegment[],afterId:string|null):TranscriptSegment[]{const found=rows.findIndex(r=>r.id===afterId),i=found<0?rows.length-1:found,start_ms=rows[i]?.end_ms??0;return [...rows.slice(0,i+1),{id:uid(),start_ms,end_ms:start_ms+1000,text:''},...rows.slice(i+1)];}
/** A row this long with fewer than SUSPECT_MIN_CPS letters and digits per second is usually Whisper making text up over silence. */
export const SUSPECT_SILENT_MS=4000,SUSPECT_MIN_CPS=2;
export type SuspectReason='silence'|'repeat'|'range'|'doubt';
export const suspectLabel:Record<SuspectReason,{short:string;why:string}>={
 silence:{short:'Gần như im lặng',why:'Đoạn dài nhưng gần như không có chữ. Máy hay bịa chữ hoặc bỏ trống ở chỗ im lặng.'},
 repeat:{short:'Lặp dòng trước',why:'Nội dung giống hệt dòng ngay trước. Máy chép lời hay lặp như vậy.'},
 range:{short:'Sai thời gian',why:'Thời gian kết thúc không lớn hơn thời gian bắt đầu.'},
 doubt:{short:'Chưa chắc',why:'Máy nghe chưa chắc các từ này. Nghe lại để kiểm.'}
};
const spoken=(s:string)=>s.normalize('NFC').toLowerCase().match(/[\p{L}\p{N}]+/gu)??[];
/** The words of a row the machine was unsure of, without those corrected since: a word gone from the text is settled. */
export function doubtWords(row:TranscriptSegment):string[]{if(!row.doubt?.length)return [];const left=new Set(spoken(row.text));return [...new Set(row.doubt)].filter(w=>{const parts=spoken(w);return parts.length>0&&parts.every(p=>left.has(p));});}
/** The row with these words confirmed: they are right as they stand. */
export function confirmWords(row:TranscriptSegment,words:string[]):TranscriptSegment{const {doubt,...rest}=row,left=doubt?.filter(w=>!words.includes(w));return left?.length?{...rest,doubt:left}:rest;}
const repeatKey=(s:string)=>s.normalize('NFC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu,' ').trim();
/** Rows that look like Whisper mistakes, by row id. Only flags them: nothing is changed or removed. Two different speakers saying the same short line is a conversation, not a loop. */
export function suspiciousRows(rows:TranscriptSegment[]):Map<string,SuspectReason[]>{
 const out=new Map<string,SuspectReason[]>();let before='';
 rows.forEach((r,i)=>{
  const why:SuspectReason[]=[],ms=r.end_ms-r.start_ms,chars=(r.text.match(/[\p{L}\p{N}]/gu)??[]).length;
  if(!(ms>0))why.push('range');else if(ms>=SUSPECT_SILENT_MS&&chars*1000<SUSPECT_MIN_CPS*ms)why.push('silence');
  const key=repeatKey(r.text),prev=rows[i-1];if(key&&key===before&&!(r.speaker!==undefined&&prev?.speaker!==undefined&&r.speaker!==prev.speaker))why.push('repeat');before=key;
  if(doubtWords(r).length)why.push('doubt');
  if(why.length)out.set(r.id,why);
 });
 return out;
}
// A running job's updated_at is when it started: progress writes do not touch it.
export function progressLabel(progress:number,startedAt:string,now=Date.now()):string{const pct=`${Math.floor(progress*100)} %`;const elapsed=now-Date.parse(startedAt);if(!(progress>=0.15&&progress<1&&elapsed>0))return pct;return `${pct} · còn ~${Math.max(1,Math.round(elapsed*(1-progress)/progress/60000))} phút`;}
/** How much of a running job is done: a tts worker reports 0.1 when it begins to read. */
export const jobPart=({kind,progress}:{kind?:string;progress:number})=>kind==='tts'?Math.max(0,(progress-.1)/.9):progress;
/** Taskbar progress for the job list: nothing while idle, the average of the running jobs (percent) once one reports progress, else indeterminate. */
export function taskbarProgress(jobs:{kind?:string;status:string;progress:number}[]):{status:'none'|'normal'|'indeterminate';progress?:number}{
 const running=jobs.filter(j=>j.status==='running');
 if(!running.length&&!jobs.some(j=>j.status==='queued'))return {status:'none'};
 if(!running.some(j=>j.progress>0))return {status:'indeterminate'};
 return {status:'normal',progress:Math.round(100*running.reduce((n,j)=>n+Math.min(1,Math.max(0,jobPart(j))),0)/running.length)};
}
// A TTS batch marks all its jobs running but reports progress only for the one being synthesized.
export const jobProgressLabel=(kind:string,progress:number,startedAt:string,now=Date.now())=>kind==='tts'&&progress<=0?'Chờ trong lô':progressLabel(jobPart({kind,progress}),startedAt,now);
/** The job of each segment of a project that its row shows, matched on payload.segment_id: running beats queued beats finished (a retry keeps its id and created_at, so it can be older than a job that failed after it, and a segment already running one job keeps showing it when the user queues another), then the newest by created_at; the list comes newest first, so a tie keeps the first. */
const rank=(j:Job)=>j.status==='running'?2:j.status==='queued'?1:0;
export function latestSegmentJobs(jobs:Job[],projectId:string|undefined):Map<string,Job>{
 const out=new Map<string,Job>();
 for(const j of jobs){const id=j.payload.segment_id;if(j.kind!=='tts'||j.project_id!==projectId||typeof id!=='string')continue;const seen=out.get(id);if(!seen||(rank(j)===rank(seen)?j.created_at>seen.created_at:rank(j)>rank(seen)))out.set(id,j);}
 return out;
}
/** The project's segments with text whose newest voice job failed or was interrupted: the ones worth generating again together. */
export const failedSegments=(jobs:Job[],project:Project|null):Segment[]=>{const newest=latestSegmentJobs(jobs,project?.id);return (project?.segments??[]).filter(s=>hasWords(s.text)&&['failed','interrupted'].includes(newest.get(s.id)?.status??''));};
/** What each segment's row shows about its newest tts job, as one string (so a memoized row re-renders only when its own text changes): `queued`, `batch` (running with no progress yet), `running:42`, `failed`, `cancelled`, `interrupted`. A segment whose newest job succeeded (or is in any other state) has no entry. */
export function segmentJobs(jobs:Job[],projectId:string|undefined):Map<string,string>{
 const out=new Map<string,string>();
 for(const [id,j] of latestSegmentJobs(jobs,projectId)){
  const state=j.status==='running'?(j.progress>0?`running:${Math.round(100*Math.min(1,jobPart(j)))}`:'batch'):j.status==='queued'||j.status==='failed'||j.status==='cancelled'||j.status==='interrupted'?j.status:null;
  if(state)out.set(id,state);
 }
 return out;
}
// Readable captions: at most 84 characters per cue in two lines of at most 42 (common subtitle limits).
const CUE_CHARS=84,LINE_CHARS=42;
/** Cut text into pieces of at most `max` characters, after punctuation when that keeps at least half a piece, else at the last space; a longer word stays whole. */
function cuePieces(text:string,max=CUE_CHARS):string[]{
 const out:string[]=[];let rest=text.trim();
 while(rest.length>max){const head=rest.slice(0,max+1),punct=Math.max(...[',',';',':','.','!','?'].map(p=>head.lastIndexOf(p+' ')));let cut=punct>=max/2?punct+1:head.lastIndexOf(' ');if(cut<=0)cut=rest.indexOf(' ',max);if(cut<0)break;out.push(rest.slice(0,cut).trim());rest=rest.slice(cut).trim();}
 return [...out,rest].filter(Boolean);
}
const wrapCue=(cue:string)=>{if(cue.length<=LINE_CHARS)return cue;let best=-1;for(let i=cue.indexOf(' ');i>=0;i=cue.indexOf(' ',i+1))if(best<0||Math.abs(i-cue.length/2)<Math.abs(best-cue.length/2))best=i;return best<0?cue:`${cue.slice(0,best)}\n${cue.slice(best+1)}`;};
// Dubbing on the subtitle timeline (after cit-voice-studio's dubbing.py): a take starts at its cue and is sped up to fit it, at most
// 1.5x; one that still runs over pushes the next take back (at least 50 ms between them). Words are never cut. A segment without a
// cue follows the previous take after that take's gap.
const MAX_FIT_RATE=1.5,DUB_GAP_MS=50;
interface DubCue {cue_start_ms?:number|null;cue_end_ms?:number|null}
/** Where each take starts on the timeline, its speed-up, where it ends and how far it still runs past its cue at 1.5x (`over_ms`); counts of sped-up and pushed takes; the total length (at least the last cue's end). */
export function dubPlan(clips:(Recipe&DubCue)[]):{places:{at_ms:number;rate:number;end_ms:number;over_ms:number}[];sped_up:number;pushed:number;max_push_ms:number;length_ms:number}{
 let cursor=0,gap=0,sped_up=0,pushed=0,max_push_ms=0;
 const places=clips.map((c,i)=>{const audio=clipDuration(c)-c.gap_ms;let at=cursor+(i?gap:0),rate=1,over=0;
  if(c.cue_start_ms!=null&&c.cue_end_ms!=null){const slot=c.cue_end_ms-c.cue_start_ms;if(audio>slot)rate=slot>0?Math.min(MAX_FIT_RATE,audio/slot):MAX_FIT_RATE;at=Math.max(c.cue_start_ms,i?cursor+DUB_GAP_MS:0);over=Math.max(0,Math.round(audio/rate-slot));
   if(rate>1)sped_up++;if(at-c.cue_start_ms>5){pushed++;max_push_ms=Math.max(max_push_ms,at-c.cue_start_ms);}}
  cursor=at+audio/rate;gap=c.gap_ms;return {at_ms:Math.round(at),rate,end_ms:Math.round(cursor),over_ms:over};});
 return {places,sped_up,pushed,max_push_ms:Math.round(max_push_ms),length_ms:Math.round(Math.max(cursor,...clips.map(c=>c.cue_end_ms??0)))};
}
/** The segments with their selected take's length, or null while one has no selected take. */
function dubClips(segments:Segment[]):(Segment&{duration_ms:number})[]|null{const clips=segments.map(s=>{const t=s.takes.find(t=>t.id===s.selected_take_id);return t&&{...s,duration_ms:t.duration_ms};});return clips.length&&clips.every(c=>!!c)?clips as (Segment&{duration_ms:number})[]:null;}
/** One line on how the takes fit their cues, for the export bar; empty when a segment has no selected take yet. It runs while rendering, so a trim or fade being typed in must not throw. */
export function dubSummary(segments:Segment[]):string{
 const clips=dubClips(segments);if(!clips)return '';
 let r:ReturnType<typeof dubPlan>;try{r=dubPlan(clips);}catch(e){return e instanceof Error?e.message:'';}
 const secs=(r.max_push_ms/1000).toLocaleString('vi-VN',{maximumFractionDigits:2});
 return `${r.sped_up} đoạn đọc nhanh hơn · ${r.pushed} đoạn bị lùi${r.pushed?` (tối đa ${secs} s)`:''}`;
}
/** How many ms each take still runs past its cue at 1.5x, by segment id; empty while a take is missing or a recipe is invalid (dubSummary says why). */
export function dubOverruns(segments:Segment[]):Map<string,number>{
 const clips=dubClips(segments),out=new Map<string,number>();if(!clips)return out;
 try{dubPlan(clips).places.forEach((p,i)=>{if(p.over_ms>0)out.set(clips[i].id,p.over_ms);});}catch{/* dubSummary shows the reason */}return out;
}
/** Lowercase words of a script or of what Whisper heard, for matching the two. */
const wordTokens=(text:string)=>text.normalize('NFC').toLowerCase().match(/[\p{L}\p{N}]+/gu)??[];
/** Matches script words to heard words in order (longest common subsequence): for each script word the index of its heard word token, or -1, and every heard token's start (ms). */
export function matchWords(script:string[],heard:{text:string;start_ms:number}[]):{match:number[];starts:number[]}{
 const h=heard.flatMap(w=>wordTokens(w.text).map(t=>[t,w.start_ms] as const)),n=script.length,m=h.length,match:number[]=Array(n).fill(-1),starts=h.map(x=>x[1]);
 if(!n||!m||n*m>4e6)return {match,starts}; // shortcut: a very long segment keeps character-count timing
 const L=new Int32Array((n+1)*(m+1)),at=(i:number,j:number)=>i*(m+1)+j;
 for(let i=n-1;i>=0;i--)for(let j=m-1;j>=0;j--)L[at(i,j)]=script[i]===h[j][0]?L[at(i+1,j+1)]+1:Math.max(L[at(i+1,j)],L[at(i,j+1)]);
 for(let i=0,j=0;i<n&&j<m;)if(script[i]===h[j][0])match[i++]=j++;else if(L[at(i+1,j)]>=L[at(i,j+1)])i++;else j++;
 return {match,starts};
}
const WORD_RE=/[\p{L}\p{N}]+/gu;
/** The words the self-check compares for a sent TTS text: pause marks, cues and <en> tags are not words. Mirrors worker/main.py `words()`, except that its `\w` also matches "_". */
const checkText=(text:string)=>spokenText(text).replace(/<\/?en>/g,' ');
export const checkWords=(text:string)=>wordTokens(checkText(text));
/** The words of a text plus what is spoken without letters: symbols, a minus, the marks inside a number. The dot of an amount below a million does not count: up to v1.0.31 "25.000đ" was sent as "25000 đồng" and read the same. */
const amounts=(text:string)=>text.normalize('NFC').replace(/(?<![\d.,])(\d{1,3})\.(\d{3})(?!\d)/g,'$1$2');
const spokenKey=(text:string)=>(amounts(checkText(text)).toLowerCase().match(/\p{N}+|\p{L}+|[%$€£+&°=/@×]|(?<![\p{L}\d])[-\u2212](?=\d)|(?<=\d)[.,:](?=\d)/gu)??[]).join(' ');
/** The sent text without what must not make a finished take again: spacing, the dot of an amount, and, on purpose, the English tags, so that switching the reading of English words does not make a whole book again (one segment can be made again by hand). Everything else can change the reading: "AI" and "ai", "2,5" and "2, 5", a dash, a bracket. */
export const heardKey=(text:string)=>amounts(text.replace(/<\/?en>/g,'')).replace(/\s+/g,' ').trim();
/** The text every finished tts job sent, by the asset it made (a take keeps only the asset). */
export const sentTexts=(jobs:Job[]):Map<string,string>=>new Map(jobs.flatMap(j=>j.kind==='tts'&&j.status==='succeeded'&&typeof j.payload.text==='string'&&typeof j.result?.asset_id==='string'?[[j.result.asset_id,j.payload.text] as const]:[]));
/** Whether the selected take reads other words than the segment would send now (edited, split, merged, or read by another rule since). Punctuation, pauses and English tags do not count; a take with no known job is never stale. */
export function staleTake(segment:Segment,sent:Map<string,string>,dictionary:Record<string,string>):boolean{
 const take=segment.takes.find(t=>t.id===segment.selected_take_id),text=take&&sent.get(take.asset_id);
 return text!==undefined&&spokenKey(text)!==spokenKey(normalizeText(segment.text,dictionary));
}
/** The voice and speed every finished tts job used, by the asset it made. */
export const madeWith=(jobs:Job[])=>new Map(jobs.flatMap(j=>j.kind==='tts'&&j.status==='succeeded'&&typeof j.result?.asset_id==='string'?[[j.result.asset_id,{voice_id:j.payload.voice_id,speed:j.payload.speed,voice_state:j.result.voice_state}] as const]:[]));
/** Whether the selected take was made with another voice or speed than the segment has now. What the job did not record is not compared; no voice is the same as `standard`, the engine's default one. */
export function otherVoice(segment:Segment,made:ReturnType<typeof madeWith>,standard:string):boolean{
 const take=segment.takes.find(t=>t.id===segment.selected_take_id),m=take&&made.get(take.asset_id);
 return !!m&&(m.voice_id!==undefined&&(m.voice_id??standard)!==(segment.voice_id??standard)||m.speed!==undefined&&m.speed!==(segment.speed??1));
}
/** What one of the user's own voices reads with now: the start of its made voice, or its recording. The desktop keeps the same with every take (`state` in fitted.rs). */
export const voiceState=(v:Voice|undefined)=>v?.kind==='reference'?v.fitted?.data.slice(0,16)??v.reference_asset_id:null;
/** Whether the selected take was read with this voice as it was before its recordings changed or it was made better. A take from before this was kept says nothing. */
export function olderVoice(segment:Segment,made:ReturnType<typeof madeWith>,voices:Voice[]):boolean{
 const take=segment.takes.find(t=>t.id===segment.selected_take_id),m=take&&made.get(take.asset_id);if(typeof m?.voice_state!=='string'||m.voice_id!==segment.voice_id)return false;
 const now=voiceState(voices.find(v=>v.id===segment.voice_id));return !!now&&now!==m.voice_state;
}
/** The voices these segments are read with in more than one state, so that they can sound uneven. */
export function mixedVoices(segments:Segment[],made:ReturnType<typeof madeWith>):Set<string|null>{
 const states=new Map<string|null,Set<unknown>>();
 for(const s of segments){const take=s.takes.find(t=>t.id===s.selected_take_id),m=take&&made.get(take.asset_id);if(typeof m?.voice_state==='string'&&m.voice_id===s.voice_id)states.set(s.voice_id,(states.get(s.voice_id)??new Set()).add(m.voice_state));}
 return new Set([...states].flatMap(([voice,all])=>all.size>1?[voice]:[]));
}
/** The voices that are being made better, or wait for it: readings with them wait too (`CLAIM_NEXT` in store.rs). */
export const voicesInWork=(jobs:Job[])=>new Set(jobs.flatMap(j=>j.kind==='voice_fit'&&(j.status==='queued'||j.status==='running')?[j.payload.voice_id as string]:[]));
/** A take's script set against what Whisper heard. `script` keeps each sent word's own case; a word is marked only when the worker's own comparison
 *  has it in a hard mismatch (`different`: something else was heard there, `missing`: nothing was) and it found no place in this alignment, so a soft
 *  mismatch is never marked. `mismatches` are the hard ones, which are the authority; the alignment is only for display.
 *  shortcut: a segment too long for matchWords (it gives up above 4e6 cells) is shown with no marks, when matchWords can be asked to do it in pieces. */
export function takeDiff(source:string,check:TakeCheck):{script:{word:string;mark:'different'|'missing'|null}[];mismatches:{expected:string;heard:string}[]}{
 const pieces=checkText(source).normalize('NFC').match(WORD_RE)??[],heard=check.words?.length?check.words:wordTokens(check.heard??'').map(text=>({text,start_ms:0}));
 const mismatches=(check.mismatches??[]).filter(m=>!m.soft).map(m=>({expected:m.expected,heard:m.heard}));
 const hard=new Map<string,'different'|'missing'>();for(const m of mismatches)for(const w of wordTokens(m.expected))if(!hard.has(w))hard.set(w,wordTokens(m.heard).length?'different':'missing');
 const skipped=pieces.length*heard.flatMap(w=>wordTokens(w.text)).length>4e6,{match}=matchWords(pieces.map(w=>w.toLowerCase()),heard);
 return {script:pieces.map((word,i)=>({word,mark:skipped||match[i]>=0?null:hard.get(word.toLowerCase())??null})),mismatches};
}
/** The text with pause marks, cues and tags blanked to the same length, so a word's place in it is its place in the script. */
const wordsOnly=(text:string)=>[PAUSE_MARK,CUE_MARK,/<\/?en>/g].reduce((t,mark)=>t.replace(mark,m=>' '.repeat(m.length)),text);
type SpeechPart={text:string;start_ms?:number};
/** A playing take's script for karaoke: estimatedParts, with every word matchWords finds among the heard ones moved to its real start (ms in the take).
 *  The words between two of those (a number heard as digits, a word heard wrong) keep their estimated share of the time there, so the light never stops on one word. */
export function karaokeParts(text:string,words:{text:string;start_ms:number}[],from_ms:number,to_ms:number):SpeechPart[]{
 const parts=estimatedParts(text,from_ms,to_ms),said=parts.filter(p=>p.start_ms!==undefined) as {text:string;start_ms:number}[],{match,starts}=matchWords(said.map(p=>p.text.toLowerCase()),words);
 let last={guess:from_ms,real:from_ms};
 for(let i=0;i<said.length;i++){
  let n=i;while(n<said.length&&match[n]<0)n++;
  const next=n<said.length?{guess:said[n].start_ms,real:starts[match[n]]}:{guess:to_ms,real:to_ms},scale=Math.max(0,next.real-last.real)/Math.max(1,next.guess-last.guess);
  for(;i<n;i++)said[i].start_ms=Math.round(last.real+(said[i].start_ms-last.guess)*scale);
  if(n<said.length)said[n].start_ms=next.real;last=next;
 }
 return parts;
}
// How long a word takes, in Vietnamese syllables: one per vowel group, and a digit is read out as nearly two.
const syllables=(word:string)=>/^\p{N}+$/u.test(word)?1.7*word.length:Math.max(1,word.normalize('NFD').replace(/\p{M}/gu,'').match(/[aeiouy]+/gi)?.length??1);
const pauseMs=(mark:string)=>{const m=/(\d+(?:[.,]\d+)?)\s*(ms)?/.exec(mark);return m?Number(m[1].replace(',','.'))*(m[2]?1:1000):1000;};
/** The script (NFC) cut into its spoken words, each with an estimated start, and the text between them as plain parts (no start_ms); the parts join to the script, so the line can lie exactly over the text box.
 *  The speech between `from_ms` and `to_ms` is shared out by syllables, with a rest after punctuation and the written length of every pause mark. */
export function estimatedParts(text:string,from_ms:number,to_ms:number):SpeechPart[]{
 const src=text.normalize('NFC'),pieces=[...wordsOnly(src).matchAll(WORD_RE)];
 const gaps=pieces.map((m,i)=>i?src.slice(pieces[i-1].index+pieces[i-1][0].length,m.index):''),pauses=gaps.map(g=>(g.match(PAUSE_MARK)??[]).reduce((n,m)=>n+pauseMs(m),0));
 const rests=gaps.map(g=>{const p=g.replace(PAUSE_MARK,'');return /[.!?…\n]/.test(p)?2.2:/[,;:–—]/.test(p)?1:0;}),spoken=pieces.map(m=>syllables(m[0]));
 const sum=(a:number[])=>a.reduce((n,v)=>n+v,0),unit=Math.max(0,to_ms-from_ms-sum(pauses))/Math.max(1,sum(rests)+sum(spoken));let at=from_ms;
 const parts:SpeechPart[]=[];let end=0;
 pieces.forEach((m,i)=>{
  const start=at+pauses[i]+rests[i]*unit;at=start+spoken[i]*unit;
  if(m.index>end)parts.push({text:src.slice(end,m.index)});parts.push({text:m[0],start_ms:Math.round(start)});end=m.index+m[0].length;
 });
 if(end<src.length)parts.push({text:src.slice(end)});return parts;
}
/** The part lit at `ms`: the last word that starts at or before it; -1 before the first. */
export const karaokeAt=(parts:{start_ms?:number}[],ms:number)=>parts.reduce((lit,p,i)=>p.start_ms!==undefined&&p.start_ms<=ms?i:lit,-1);
/** The first whole-word match of `expected` (words of the sent text) in the script, in the script's own spelling: exactly as written first, since dictionary keys are case-sensitive, then ignoring case. Punctuation between its words is fine. Null when the script has no such word (a number, a unit or a dictionary entry turned it into something else). */
export function sourceSpelling(text:string,expected:string):string|null{
 const words=wordTokens(expected);if(!words.length)return null;
 const re=(flags:string)=>new RegExp(`(?<![\\p{L}\\p{N}])${words.map(escapeRegExp).join('[^\\p{L}\\p{N}]+')}(?![\\p{L}\\p{N}])`,flags),src=text.normalize('NFC');
 return re('u').exec(src)?.[0]??re('iu').exec(src)?.[0]??null;
}
/** Why `expected` is in the sent text although the script does not spell it: a dictionary entry whose reading holds it, or the text rules (number, unit, date...) that rewrote a stretch of the script; null when neither explains it.
 *  shortcut: the stretch of script is found by walking the unchanged words in order, so a repeated word before it can shift it; it is only shown in a hint. */
export function readingOrigin(text:string,dictionary:Record<string,string>,expected:string,options:{codeSwitch?:boolean}={}):{kind:'dictionary';key:string}|{kind:'rule';from:string|null}|null{
 const want=wordTokens(expected).join(' ');if(!want)return null;
 const key=Object.keys(dictionary).find(k=>dictionary[k]&&` ${wordTokens(dictionary[k]).join(' ')} `.includes(` ${want} `)&&sourceSpelling(text,k));
 if(key)return {kind:'dictionary',key};
 const src=text.normalize('NFC'),{parts}=normalizedParts(src,dictionary,options);let pos=0;
 const find=(t:string)=>{const s=t.trim();return s?src.indexOf(s,pos):-1;};
 for(let i=0;i<parts.length;i++){
  const p=parts[i];
  if(!p.changed){const at=find(p.text);if(at>=0)pos=at+p.text.trim().length;continue;}
  if(!` ${wordTokens(p.text.replace(/<\/?en>/g,' ')).join(' ')} `.includes(` ${want} `))continue;
  let end=src.length;for(const q of parts.slice(i+1))if(!q.changed){const at=find(q.text);if(at>=0){end=at;break;}}
  return {kind:'rule',from:src.slice(pos,end).trim()||null};
 }
 return null;
}
/** Subtitle rows for the rendered takes: each segment's text in readable cues; a cue starts where the self-check heard its first word (`words`, take time) and the other cue edges share the time between those by character count; with `dub`, at the takes' places on the subtitle timeline, each shown at least as long as its cue. */
export function ttsTranscript(clips:(Recipe&DubCue&{text:string;words?:{text:string;start_ms:number}[]})[],dub=false):TranscriptSegment[]{let time=0;const plan=dub?dubPlan(clips).places:null;return clips.flatMap((c,i)=>{let start=time;time+=clipDuration(c);let end=time-c.gap_ms;if(plan){start=plan[i].at_ms;end=Math.min(plan[i+1]?.at_ms??Infinity,Math.max(plan[i].end_ms,start+(c.cue_end_ms??0)-(c.cue_start_ms??0)));}
 const cues=cuePieces(spokenText(c.text)),total=cues.reduce((n,q)=>n+q.length,0),tokens=cues.map(wordTokens),{match,starts}=matchWords(c.words?.length?tokens.flat():[],c.words??[]),rate=plan?.[i].rate??1,share=(end-start)/total/2;
 // [characters before a cue, its start]: the segment's edges and the measured cue starts. A cue's first word counts only when
 // a neighbouring word matched the neighbouring heard word too (a lone match may be the same word elsewhere), and only when
 // the cues before and after it keep at least half the time their characters would get. A misheard first word ("hy" heard as
 // "hi") is the one unmatched heard word between a matched word and the cue's next two words.
 const anchors:[number,number][]=[[0,start]];let chars=0,k=0;
 cues.forEach((q,n)=>{const f=k,next=match[f+1]??-1,misheard=match[f]<0&&tokens[n].length>2&&next>0&&match[f+2]===next+1&&!match.includes(next-1)&&(next===1||match.includes(next-2)),j=misheard?next-1:match[f];k+=tokens[n].length;
  if(n&&tokens[n].length&&j>=0&&(match[f+1]===j+1||match[f-1]===j-1)){const t=start+(starts[j]-c.trim_start_ms)/rate,[c0,t0]=anchors[anchors.length-1];if(t-t0>=(chars-c0)*share&&end-t>=(total-chars)*share)anchors.push([chars,t]);}
  chars+=q.length;});
 anchors.push([total,end]);
 const timeAt=(ch:number)=>{const z=anchors.findIndex(a=>a[0]>=ch),[c0,t0]=anchors[z-1]??anchors[z],[c1,t1]=anchors[z];return c1===c0?t1:t0+(t1-t0)*(ch-c0)/(c1-c0);};
 let at=start;chars=0;return cues.map(q=>{const start_ms=at;chars+=q.length;at=Math.round(timeAt(chars));return {id:uid(),start_ms,end_ms:at,text:wrapCue(q)};});});}
/** Value equality of JSON data such as IPC answers; key order does not matter. */
export function jsonEqual(a:unknown,b:unknown):boolean{if(a===b)return true;if(typeof a!=='object'||typeof b!=='object'||!a||!b||Array.isArray(a)!==Array.isArray(b))return false;const x=a as Record<string,unknown>,y=b as Record<string,unknown>,keys=Object.keys(x);return keys.length===Object.keys(y).length&&keys.every(k=>Object.hasOwn(y,k)&&jsonEqual(x[k],y[k]));}
