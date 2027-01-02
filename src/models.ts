import {models as catalog} from '../worker/models.json';
import type {ModelInfo} from './types';
interface Entry {id:string;artifacts:{size:number}[];pack?:{size:number}}
const entries:Entry[]=catalog;
/** Download size in bytes: the sum of a model's artifacts, or the pack for the separation runtime. */
export const modelSize=(id:string)=>{const m=entries.find(x=>x.id===id);return m?m.pack?.size??m.artifacts.reduce((n,a)=>n+a.size,0):null;};
// What the app calls each download and what it is for, in the words of someone who has never heard of a model. The technical name stays in the row's details.
const PLAIN:Record<string,[name:string,what:string]>={
 'vieneu-v3':['Giọng đọc tiếng Việt','Đọc chữ thành tiếng, 25 giọng ba miền.'],
 'whisper-small':['Chép lời nhanh','Ghi lời nói thành chữ, chạy được trên máy phổ thông.'],
 'whisper-turbo':['Chép lời chính xác','Nghe kỹ hơn, cần máy mạnh hơn.'],
 'zipformer-vi':['Nghe kỹ tiếng Việt','Nghe thêm một lần nữa để chép lời đúng hơn.'],
 'reading-check':['Nghe so bản đọc','Giúp “Đọc kỹ” chọn bản đọc đúng chữ, đúng dấu nhất.'],
 'diarization':['Phân biệt người nói','Ghi ai nói câu nào khi chép lời.'],
 'htdemucs':['Tách giọng và nhạc nền','Giữ nhạc nền của video gốc khi lồng tiếng.'],
 'separation-runtime':['Bộ chạy tách nhạc nền','Cần có để tách giọng và nhạc nền.'],
};
export const plainModel=(m:ModelInfo):ModelInfo=>{const p=PLAIN[m.id];return p?{...m,name:p[0],description:p[1],technical:m.name}:m;};
/** Decimal units, vi-VN separators: 637 MB, 1,6 GB. */
export const formatBytes=(bytes:number)=>{const mb=Math.round(bytes/1e6);return mb>=1000?`${(bytes/1e9).toLocaleString('vi-VN',{maximumFractionDigits:1})} GB`:`${mb.toLocaleString('vi-VN')} MB`;};
/** Peak memory a model needs while it runs, in MiB; null until measured (shown as "Chưa đo"). */
export const MODEL_RAM_MB:Record<string,number|null>={
 'vieneu-v3':1500, // 2026-12-30, preset voices: peak working set 1,317 MiB (native worker, dev machine), 1,289 (native) and 1,452 (Python) for 150 items on CI; a cloned voice took 3,120; STATUS.md
 'whisper-small':1400, // F1 2026-11-25: native STT worker tree peak working set 1,331.3 MiB on a dense 74.5-min talk show (919.6 on the 70.5-min TTS render); STATUS.md "Model RAM measurement (F1)"
 'whisper-turbo':1900, // F1 2026-11-26: native STT worker tree peak working set, max 1,832.7 MiB over 5 valid runs (3 short, 2 long), not measured on dense long speech; STATUS.md "Model RAM measurement (F1)"
 'reading-check':null,
 'diarization':600, // F1 2026-11-26: vang-diarize.exe peak working set 523.7 MiB on the 70.5-min file; the tree peak stays at the STT model's; STATUS.md "Model RAM measurement (F1)"
 'zipformer-vi':700, // 2027-01-02: vang-diarize.exe (hear) peak working set 644 MiB on a 72-min file, 396 on 6 min; it starts after Whisper is let go, so the tree peak stays at the STT model's
 'htdemucs':1400, // F1 2026-11-26: separation job tree (pack Python + FFmpeg) peak working set, max 1,381.4 MiB over 5 valid runs; STATUS.md "Model RAM measurement (F1)"
 'separation-runtime':null, // the htdemucs figure covers the job this pack runs
};
/** Memory the OS, the app and WebView2 keep. A chosen policy margin, not derived from a measurement. */
const HEADROOM_MB=3072;
/** A 16 GB machine reports only about 15,700-15,900 MB of physical memory, so 16,384 would never pass. */
const TURBO_MIN_MB=14336;
export interface Advice {badge:'recommended'|'heavy'|null;note?:string}
/** MiB, shown in binary GB like the machine total and Task Manager: 1,024 MiB per GB, so 8 GB shows as 7,7 GB. */
export const ramText=(mb:number)=>`${(mb/1024).toLocaleString('vi-VN',{maximumFractionDigits:1})} GB`;
/** One recommendation per task for a machine with `totalMb` of physical memory (null: unknown). `ram` is a parameter so a test can pass a measured Turbo. */
export function modelAdvice(id:string,totalMb:number|null|undefined,ram:Record<string,number|null>=MODEL_RAM_MB):Advice{
 const total=totalMb??null,need=ram[id]??null;
 if(id==='vieneu-v3'){
  if(need==null||total==null||need+HEADROOM_MB<=total)return {badge:'recommended',note:total==null?'Chưa đọc được RAM của máy; đây là lựa chọn mặc định.':`Máy có ${ramText(total)} RAM, đủ cho gói này.`};
  return {badge:'heavy',note:`Cần khoảng ${ramText(need)} RAM, máy chỉ có ${ramText(total)}. Đóng bớt ứng dụng khác trước khi đọc.`};
 }
 if(id==='whisper-small'||id==='whisper-turbo'){
  const turbo=ram['whisper-turbo']??null,turboPick=total!=null&&total>=TURBO_MIN_MB&&turbo!=null&&turbo+HEADROOM_MB<=total;
  if(id==='whisper-turbo')return turboPick?{badge:'recommended',note:`Máy có ${ramText(total)} RAM, đủ cho gói lớn này.`}:{badge:null};
  if(turboPick)return {badge:null,note:'Cần cho Tự nghe kiểm'};
  return {badge:'recommended',note:total==null||need==null?'Chưa đọc được RAM của máy; đây là lựa chọn mặc định.':`Cần khoảng ${ramText(need)} RAM, máy có ${ramText(total)}.`};
 }
 return {badge:null};
}
const STT_IDS=['whisper-small','whisper-turbo']; // catalog order
/** The STT model to select: an installed one, the recommended first, then catalog order; with none installed, the recommended one. */
export function sttDefault(installed:string[],totalMb:number|null|undefined):string{
 const recommended=STT_IDS.find(id=>modelAdvice(id,totalMb).badge==='recommended')??STT_IDS[0],have=STT_IDS.filter(id=>installed.includes(id));
 return have.includes(recommended)?recommended:have[0]??recommended;
}
/** The models the page shows first: VieNeu, the reading check, the recommended Whisper for this machine and the second hearing that corrects it. The others sit behind "Thêm gói". */
export const starterIds=(totalMb:number|null|undefined)=>['vieneu-v3','reading-check',sttDefault([],totalMb),'zipformer-vi'];
