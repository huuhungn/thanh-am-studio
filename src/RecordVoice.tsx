import {useEffect,useId,useRef,useState} from 'react';
import {Mic,Play,Square} from 'lucide-react';
import {Channel} from '@tauri-apps/api/core';
import {call,desktop,playError} from './bridge';
import {ReasonButton,useMediaQuery} from './ui';
import type {Asset} from './types';
/** The longest recording in seconds; keep it equal to LIMIT_S in src-tauri/src/record.rs. */
export const LIMIT_S=30;
/** About 11 seconds aloud, with all six tones and all vowels and diphthongs (checked in RecordVoice.test.ts). */
export const PASSAGE='Buổi sáng, mẹ tôi mở cửa sổ, nắng vàng và gió nhẹ ùa vào nhà. Tôi pha một ấm trà nóng, rồi kể chuyện cũ cho mọi người nghe. Ngoài ngõ, lũ trẻ ríu rít gọi nhau, tiếng cười vang cả con đường.';
type Take={duration_ms:number;problem:string|null;code:string|null};
/** What `record_start` can answer. After the last two the recording is there all the same. */
const PROBLEMS:Record<string,string>={
 none:'Máy chưa có micrô nào. Cắm micrô hoặc tai nghe có micrô rồi thử lại.',
 blocked:'Windows đang chặn micrô. Mở cài đặt micrô, bật quyền dùng micrô cho máy và cho ứng dụng trên máy tính, rồi thử lại.',
 busy:'Một ứng dụng khác đang giữ micrô. Đóng ứng dụng đó rồi thử lại.',
 lost:'Micrô vừa bị ngắt nên bản thu không còn. Cắm lại rồi thu lại.',
 failed:'Không mở được micrô. Rút ra cắm lại, hoặc chọn micrô khác trong cài đặt âm thanh của Windows.',
 hidden:'Đã bỏ bản thu vì cửa sổ Vang bị ẩn hoặc thu nhỏ khi đang thu.',
 silent:'Không nghe thấy gì. Xem micrô có bị tắt tiếng không, rồi thu lại.',
 short:'Bản thu quá ngắn. Hãy đọc ít nhất 5 giây.',
 quiet:'Tiếng hơi nhỏ. Nên ngồi gần micrô hơn rồi thu lại.',
 clipping:'Tiếng to quá nên bị rè. Nên ngồi xa micrô hơn rồi thu lại.'};
/** The level (0 to 1) in words, so it does not hang on the bar alone, and how many of the three steps it fills. */
export const levelWord=(level:number):[string,number]=>level<0.01?['Chưa có tiếng',0]:level<0.05?['Hơi nhỏ',1]:level<0.97?['Vừa',2]:['Quá to',3];
const clock=(ms:number)=>`0:${String(Math.floor(ms/1000)).padStart(2,'0')}`;
/** "Thu giọng" beside the file button: reads a passage into the microphone, which only the start button opens. The host holds the recording in memory;
 *  "Dùng bản thu này" makes it an asset, the same as a picked file, and anything else (closing, leaving the page, recording again) drops it. */
export function RecordVoice({onStart,onUse,onLevel}:{onStart:()=>void;onUse:(a:Asset)=>void;/** How loud the microphone hears you, 0 to 1, and null once it is closed. */onLevel?:(level:number|null)=>void}){
 const [open,setOpen]=useState(false),opener=useRef<HTMLButtonElement>(null),id=useId();
 const close=()=>{setOpen(false);opener.current?.focus();};
 return <><button ref={opener} type="button" className="outlined" disabled={!desktop} aria-expanded={open} aria-controls={id} onClick={()=>setOpen(!open)}><Mic size={16}/>Thu giọng</button>
  <div id={id} className="recorder" hidden={!open}>{open&&<Recorder onStart={onStart} onLevel={onLevel} onUse={a=>{onUse(a);close();}} onClose={close}/>}</div></>;
}
/** The newest recording any form asked for. The host has room for one, so an older one is given up already and must not drop it. */
let newest=0;
function Recorder({onStart,onUse,onClose,onLevel:tell}:{onStart:()=>void;onUse:(a:Asset)=>void;onClose:()=>void;onLevel?:(level:number|null)=>void}){
 const [phase,setPhase]=useState<'idle'|'opening'|'recording'|'done'>('idle'),[ms,setMs]=useState(0),[level,setLevel]=useState(0),[heard,setHeard]=useState(false),[take,setTake]=useState<Take|null>(null),[error,setError]=useState(''),[playing,setPlaying]=useState(false);
 const run=useRef(0),box=useRef<HTMLDivElement>(null),player=useRef<HTMLAudioElement>(null),url=useRef(''),recent=useRef<number[]>([]),steps=useMediaQuery('(prefers-reduced-motion: reduce)');
 const drop=()=>void call('record_drop').catch(()=>{});
 const forget=()=>{player.current?.pause();setPlaying(false);URL.revokeObjectURL(url.current);url.current='';};
 useEffect(()=>()=>{if(run.current++)drop();URL.revokeObjectURL(url.current);},[]);
 useEffect(()=>{if(phase==='recording')return()=>tell?.(null);},[phase==='recording']);
 // The pressed button is replaced by others when a recording starts or ends: the focus goes to the first of them ("Nghe lại", so a second press loses nothing).
 useEffect(()=>{if(!document.activeElement||document.activeElement===document.body)box.current?.querySelector<HTMLElement>('.update-actions button')?.focus();},[phase]);
 async function start(){
  const mine=++run.current,asked=++newest;let over=false;forget();onStart();setTake(null);setError('');setMs(0);setLevel(0);setHeard(false);recent.current=[];setPhase('opening');
  const onLevel=new Channel<{level:number;ms:number}>(v=>{
   if(over)return; // a level can come in after the answer that ends the recording
   if(mine!==run.current){if(asked===newest)drop();return;} // closed while the microphone was being opened: the first drop may have come too early
   recent.current=[...recent.current.slice(-9),v.level];setPhase('recording');setMs(v.ms);tell?.(v.level);setLevel(Math.max(...recent.current));if(v.level>=0.01)setHeard(true);});
  try{const t=await call<Take>('record_start',{onLevel}).finally(()=>{over=true;});if(mine!==run.current)return;setTake(t);setPhase(!t.problem||t.problem==='quiet'||t.problem==='clipping'?'done':'idle');}
  catch(e){if(mine!==run.current)return;setError(String(e instanceof Error?e.message:e));setPhase('idle');}
 }
 async function listen(){
  const a=player.current!;if(playing){a.pause();setPlaying(false);return;}
  try{if(!url.current){const mine=run.current,wav=await call<ArrayBuffer>('record_audio');if(mine!==run.current)return;url.current=URL.createObjectURL(new Blob([wav],{type:'audio/wav'}));a.src=url.current;}
   onStart();a.currentTime=0;setPlaying(true);await a.play();}
  catch(e){setPlaying(false);const m=playError(e);if(m)setError(m);}
 }
 async function use(){const mine=run.current;try{const a=await call<Asset>('record_keep');if(mine!==run.current)return;forget();onUse(a);}catch(e){if(mine===run.current)setError(String(e instanceof Error?e.message:e));}}
 const live=phase==='recording',[word,step]=levelWord(level),why=take?.problem?PROBLEMS[take.problem]??PROBLEMS.failed:'';
 const said=error||(phase==='opening'?'Đang mở micrô…':live?ms>=3000&&!heard?'Chưa nghe thấy tiếng. Xem micrô có bị tắt không.':'Đang thu.':!take?'':(take.duration_ms>=LIMIT_S*1000?`Đã dừng ở ${LIMIT_S} giây. `:'')+(why||'Nghe rõ. Bạn nghe lại thử rồi bấm Dùng bản thu này.')+(take.code&&take.problem==='failed'?` (Mã ${take.code})`:''));
 const bar=steps?step/3:Math.min(1,Math.max(0,1+20*Math.log10(Math.max(level,1e-5))/50)); // 50 dB up to full scale
 return <div ref={box} role="group" aria-label="Thu giọng">
  <p className="hint">Đọc to đoạn này bằng giọng thường ngày, hoặc kể chuyện của bạn, khoảng 10 giây. Vang chỉ nghe micrô khi bạn bấm thu.</p>
  <p className="recorder-text">{PASSAGE}</p>
  {phase!=='idle'&&<div className="recorder-live">{phase!=='done'&&<><div className="recorder-level" role="meter" aria-label="Độ to" aria-valuemin={0} aria-valuemax={3} aria-valuenow={step} aria-valuetext={word}><i style={{width:`${bar*100}%`}}/></div><small className="recorder-word">{word}</small></>}<small role="timer" aria-label="Thời gian thu">{phase==='done'?clock(take?.duration_ms??0):`${clock(ms)} / ${clock(LIMIT_S*1000)}`}</small></div>}
  <p role="status" className={error||why?'recorder-said is-problem':'recorder-said'}>{said}</p>
  <div className="update-actions">
   {phase==='done'?<><button key="listen" type="button" className="outlined" onClick={()=>void listen()}>{playing?<Square size={16}/>:<Play size={16}/>}{playing?'Dừng nghe':'Nghe lại'}</button><button key="again" type="button" className="outlined" onClick={()=>void start()}><Mic size={16}/>Thu lại</button><button key="use" type="button" className="primary" onClick={()=>void use()}>Dùng bản thu này</button></>
    :<ReasonButton key="main" className="primary" blocked={phase==='opening'?'Đang mở micrô…':null} onClick={()=>live?void call('record_stop').catch(e=>setError(String(e))):void start()}>{live?<Square size={16}/>:<Mic size={16}/>}{live?'Dừng thu':take||error?'Thu lại':'Bắt đầu thu'}</ReasonButton>}
   {(take?.problem==='blocked'||take?.problem==='silent')&&phase==='idle'&&<button type="button" className="outlined" onClick={()=>void call('open_mic_settings').catch(e=>setError(String(e instanceof Error?e.message:e)))}>Mở cài đặt micrô</button>}
   <button type="button" className="quiet" onClick={onClose}>Đóng</button></div>
  <audio ref={player} aria-label="Bản thu" hidden onEnded={()=>setPlaying(false)}/>
 </div>;
}
