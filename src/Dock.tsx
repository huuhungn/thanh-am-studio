import {useEffect,useRef,useState} from 'react';
import {ChevronUp,LoaderCircle,Play,Square} from 'lucide-react';
import {clampTrim} from './audio';
import {barState,seconds,takeSummary} from './domain';
import {VoiceMark} from './mark';
import {MenuButton,ReasonButton,rovingKeyDown} from './ui';
import type {Segment,Take} from './types';
type From={t0:number;ms:number}|null;
// The preview position ticks 10 times a second; only the bars re-render, not the app.
// With `onTrim` (the shown take is the selected one) two sliders move the trim edges: each key step commits, a drag shows a draft and commits once on release, Esc drops the draft.
function Waveform({peaks,segment,take,from,rest,onTrim}:{peaks:number[];segment?:Segment;take?:Take;from:{t0:number;ms:number}|null;rest?:number;onTrim?:(patch:Partial<Segment>)=>void}){
 const [tick,setTick]=useState<{from:object;ms:number}|null>(null),playMs=tick&&tick.from===from?tick.ms:rest||null;
 useEffect(()=>{if(!from)return;const timer=setInterval(()=>setTick({from,ms:from.ms+performance.now()-from.t0}),100);return()=>clearInterval(timer);},[from]);
 const [draft,setDraft]=useState<Partial<Segment>|null>(null),[editing,setEditing]=useState(false),drag=useRef<{id:number;dx:number;patch:Partial<Segment>|null}|null>(null);
 const trim=segment&&draft?{...segment,...draft}:segment,bars=peaks.length?peaks.map((v,i)=><i key={i} className={trim&&take?barState(i,peaks.length,take.duration_ms,trim,playMs):''} style={{height:`${Math.max(3,v*90)}%`}}/>):!take&&<span>{from?'Đang đọc…':'Chưa có âm thanh'}</span>;
 if(!onTrim||!segment||!trim||!take||!peaks.length||!(take.duration_ms>0))return <div className={`waveform${peaks.length?' fit':''}`} role="img" aria-label="Dạng sóng âm thanh">{bars}</div>;
 const min=trim.fade_in_ms+trim.fade_out_ms+50,start=trim.trim_start_ms,end=trim.trim_end_ms??take.duration_ms,secs=(ms:number)=>(ms/1000).toLocaleString('vi-VN',{minimumFractionDigits:2,maximumFractionDigits:2});
 const cancel=(el:HTMLElement)=>{const d=drag.current;drag.current=null;setDraft(null);if(d&&el.hasPointerCapture(d.id))el.releasePointerCapture(d.id);};
 return <div className="waveform fit" role="group" aria-label="Cắt bản đọc trên dạng sóng">{bars}{(['start','end'] as const).map(which=>{const key=which==='start'?'trim_start_ms':'trim_end_ms',value=which==='start'?start:end,lo=which==='start'?0:start+min,hi=which==='start'?end-min:take.duration_ms,now=Math.min(hi,Math.max(lo,value)),commit=(p:Partial<Segment>)=>{if(p[key]!==segment[key])onTrim(p);};
  // A stored trim past the take (the number field has no max; the store checks only end > start) is drawn and announced at the take's edge, so the handle never leaves the waveform; the stored value stays.
  return <div key={which} role="slider" tabIndex={0} className="trim-handle" aria-label={which==='start'?'Cắt đầu':'Cắt cuối'} aria-valuemin={lo} aria-valuemax={hi} aria-valuenow={now} aria-valuetext={`${secs(now)} giây`} aria-describedby="trim-keys" style={{left:`calc(12px + (100% - 24px) * ${Math.min(1,Math.max(0,value/take.duration_ms))})`}}
   onFocus={()=>setEditing(true)} onBlur={e=>{cancel(e.currentTarget);setEditing(false);}}
   onKeyDown={e=>{if(e.key==='Escape'&&drag.current){e.preventDefault();e.stopPropagation();cancel(e.currentTarget);return;}const arrow=({ArrowLeft:-1,ArrowDown:-1,ArrowRight:1,ArrowUp:1} as Record<string,number>)[e.key],by=arrow?arrow*(e.shiftKey?100:10):e.key==='PageUp'?500:e.key==='PageDown'?-500:e.key==='Home'?-Infinity:e.key==='End'?Infinity:0;if(!by||drag.current||e.ctrlKey||e.altKey||e.metaKey)return;e.preventDefault();commit(clampTrim(segment,take,which,now+by));}}
   onPointerDown={e=>{if(e.button!==0)return;e.preventDefault();const el=e.currentTarget,r=el.getBoundingClientRect();el.focus();el.setPointerCapture(e.pointerId);drag.current={id:e.pointerId,dx:e.clientX-r.left-r.width/2,patch:null};}}
   onPointerMove={e=>{const d=drag.current,r=e.currentTarget.parentElement!.getBoundingClientRect();if(!d||d.id!==e.pointerId||r.width<=24)return;d.patch=clampTrim(segment,take,which,(e.clientX-d.dx-r.left-12)/(r.width-24)*take.duration_ms);setDraft(d.patch);}} // the bars sit between 12 px insets, so x maps straight to time
   onPointerUp={e=>{const d=drag.current;if(!d||d.id!==e.pointerId)return;drag.current=null;setDraft(null);if(d.patch)commit(d.patch);}} onPointerCancel={e=>cancel(e.currentTarget)}/>;})}
  {editing&&<span className="trim-readout" aria-hidden="true">Giữ từ {secs(start)} đến {secs(end)} giây</span>}<span id="trim-keys" hidden>Mũi tên: 10 ms, Shift + mũi tên: 100 ms, Page Up/Page Down: 0,5 giây, Home/End: đầu hoặc cuối.</span></div>;
}
/** The bar at the bottom of the script: play, whose voice, where it is, keep. `shown` is the take it plays: the one being compared, else the selected one. */
export function Dock({active,shown,peaks,from,resume,trimmed,sounding,waiting,playBlock,status,voice,canPick,saving,saveBlock,busy,saveHint,options,onToggle,onVoice,onAudition,onUse,onTrim,onSave,onStopSave}:{active?:Segment;shown?:Take;peaks:number[];from:From;resume:number;trimmed?:Segment;sounding:boolean;waiting:boolean;playBlock:string|null;status:string;voice:string;canPick:boolean;saving:boolean;saveBlock:string|null;busy:boolean;saveHint:string;options:React.ReactNode;onToggle:()=>void;onVoice:()=>void;onAudition:(t:Take)=>void;onUse:(t:Take)=>void;onTrim?:(patch:Partial<Segment>)=>void;onSave:()=>void;onStopSave:()=>void}){
 const [said,eta]=status.split(/(?=, khoảng )/),[rove,setRove]=useState<string|null>(null),play=useRef<HTMLButtonElement>(null),takes=active?.takes??[],stop=(takes.some(t=>t.id===rove)?rove:shown?.id)??takes[0]?.id,length=shown?.duration_ms??0;
 // The ring around the button swells with the voice; written straight to the element, so the dock does not re-render for it.
 useEffect(()=>{if(!from||!peaks.length||!length)return;const level=(v:number)=>play.current?.style.setProperty('--level',v.toFixed(2)),timer=setInterval(()=>level(peaks[Math.floor((from.ms+performance.now()-from.t0)/length*peaks.length)]??0),90);return()=>{clearInterval(timer);level(0);};},[from,peaks,length]);
 return <section id="audio-dock" className="audio-dock" tabIndex={-1} aria-label="Nghe và lưu">
  {takes.length>1&&<div className="take-strip"><div role="toolbar" aria-label="So sánh bản đọc" onKeyDown={e=>rovingKeyDown(e,e.currentTarget)}>{takes.map((t,i)=>{const c=takeSummary(t);return <button key={t.id} type="button" className="take-pick" aria-pressed={t.id===shown?.id} tabIndex={t.id===stop?0:-1} onFocus={()=>setRove(t.id)} onClick={()=>onAudition(t)}>Bản {i+1} · {seconds(t.duration_ms)}{c&&<span className={`pick-check ${c.tone}`} title={c.detail}>{c.label}</span>}{t.id===active!.selected_take_id&&<span className="take-using">Đang dùng</span>}</button>;})}</div>{shown&&shown.id!==active!.selected_take_id&&<button type="button" className="take-use" onClick={e=>{const bar=e.currentTarget.parentElement!;onUse(shown);requestAnimationFrame(()=>bar.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus());}}>Dùng bản này</button>}</div>}
  <div className="dock-row">
   <ReasonButton ref={play} className={`play-button${waiting?' is-waiting':''}`} aria-label={sounding?'Dừng':resume?'Nghe tiếp':'Nghe'} title={sounding?'Dừng (Space)':resume?`Nghe tiếp từ ${seconds(resume)} (Space)`:'Nghe (Space)'} blocked={sounding?null:playBlock} onClick={onToggle}>{waiting?<LoaderCircle size={24}/>:sounding?<Square size={20} fill="currentColor"/>:<Play size={24} fill="currentColor"/>}</ReasonButton>
   {active&&<button type="button" className="voice-chip" aria-haspopup="dialog" aria-label={`Đổi giọng: ${voice}`} title="Đổi giọng" disabled={!canPick} onClick={onVoice}><VoiceMark name={voice} size={28}/><span>{voice}</span></button>}
   <Waveform key={shown?.id} peaks={peaks} segment={trimmed} take={shown} from={from} rest={!sounding&&resume?resume+(trimmed?.trim_start_ms??0):0} onTrim={onTrim}/>
   <span className="dock-time">{said||(shown?seconds(length):'')}{eta&&<span className="dock-eta">{eta}</span>}</span><span className="sr-only" role="status">{status.replace(/(?<!lúc)(, còn)? \d.*$/,'')}</span>
   <div className="export-controls"><ReasonButton className={saving?'outlined':'primary'} aria-label={saving?'Thôi lưu':'Lưu âm thanh'} title={saving?'Thôi lưu':saveHint||'Lưu âm thanh'} blocked={saving?null:saveBlock} disabled={!saving&&busy} onClick={saving?onStopSave:onSave}>{saving?'Thôi lưu':'Lưu'}</ReasonButton>{!saving&&<MenuButton kind="disclosure" icon={ChevronUp} className="export-more" label="Tùy chọn lưu">{options}</MenuButton>}</div>
  </div>
 </section>;
}
