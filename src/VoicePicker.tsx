import {X} from 'lucide-react';
import {VoiceMark} from './mark';
import {Modal,useEscape} from './Updates';
import {speedOptions} from './SegmentRow';
import {OWN,railVoices,voiceAbout,voiceGroups} from './voices';
import type {Voice} from './types';
/** Every voice as a card that speaks when pressed. The voice of `current` is the pressed one. `playing` is the voice being heard. `add` is one more card, after your own voices. */
export function VoiceGrid({voices,current,playing,onPick,heading:Heading='h4',add}:{voices:Voice[];current:string|null;playing:string|null;onPick:(v:Voice)=>void;heading?:'h2'|'h4';add?:React.ReactNode}){
 const groups=voiceGroups(voices);if(add&&groups[0]?.label!==OWN)groups.unshift({label:OWN,voices:[]});
 return <>{groups.map(g=><section className="voice-group" key={g.label} aria-label={g.label}><Heading>{g.label}</Heading><div className="voice-grid">{g.voices.map(v=><button type="button" key={v.id} className={`voice-card${playing===v.id?' is-playing':''}`} aria-pressed={current===v.id} onClick={()=>onPick(v)}><VoiceMark name={v.name} size={44} ready={current===v.id||playing===v.id}/><span><strong title={v.name}>{v.name}</strong><small>{voiceAbout(v)}</small></span></button>)}{g.label===OWN&&add}</div></section>)}</>;
}
/** Who reads, chosen before there is anything to read: a few voices that speak when pressed, the way to all the others, and the speed. */
export function VoiceRail({voices,current,playing,speed,onPick,onSpeed,onAll}:{voices:Voice[];current:string;playing:string|null;speed:number;onPick:(v:Voice)=>void;onSpeed:(v:number)=>void;onAll:()=>void}){
 return <section className="voice-rail" aria-labelledby="rail-title"><div className="rail-head"><h3 id="rail-title">Giọng đọc</h3><select aria-label="Tốc độ đọc" title="Cao độ giọng giữ nguyên" value={speed} onChange={e=>onSpeed(Number(e.target.value))}>{speedOptions}</select></div>
  <div className="rail-voices">{railVoices(voices,current).map(v=><button type="button" key={v.id} className={playing===v.id?'is-playing':undefined} aria-pressed={current===v.id} title={`${v.name}: ${voiceAbout(v)}`} onClick={()=>onPick(v)}><VoiceMark name={v.name} size={56} ready={current===v.id||playing===v.id}/><span>{v.name}</span></button>)}
   <button type="button" className="rail-all" aria-haspopup="dialog" onClick={onAll}><strong aria-hidden="true">{voices.length}</strong><span>Tất cả giọng</span></button></div></section>;
}
/** Choosing a voice for one speaker: a press picks it and lets it speak, so choosing is listening. `current` and `speed` are null while the speaker's segments differ. */
export function VoicePicker({speaker,voices,current,speed,playing,onPick,onSpeed,onAdd,onClose}:{speaker:string|null;voices:Voice[];current:string|null;speed:number|null;playing:string|null;onPick:(v:Voice)=>void;onSpeed:(v:number)=>void;onAdd:()=>void;onClose:()=>void}){
 useEscape(onClose);
 return <Modal><section className="modal voice-picker" role="dialog" aria-modal="true" aria-labelledby="picker-title"><div className="panel-toolbar"><h3 id="picker-title">{speaker===null?'Chọn giọng':`Chọn giọng cho ${speaker||'nhân vật chưa đặt tên'}`}</h3><button type="button" className="icon-button" aria-label="Đóng chọn giọng" title="Đóng chọn giọng" autoFocus onClick={onClose}><X size={17}/></button></div>
  <VoiceGrid voices={voices} current={current} playing={playing} onPick={onPick}/>
  <label className="field picker-speed">Tốc độ đọc<select value={speed??''} title="Cao độ giọng giữ nguyên. Đoạn đã có giọng được tạo lại khi nghe hoặc lưu." onChange={e=>onSpeed(Number(e.target.value))}>{speed===null&&<option value="" disabled>Mỗi đoạn một khác</option>}{speedOptions}</select></label>
  <div className="modal-actions"><button className="quiet" onClick={onAdd}>Thêm giọng của bạn…</button><button className="primary" onClick={onClose}>Xong</button></div></section></Modal>;
}
