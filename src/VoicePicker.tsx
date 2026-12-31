import {X} from 'lucide-react';
import {VoiceMark} from './mark';
import {Modal,useEscape} from './Updates';
import {speedOptions} from './SegmentRow';
import {voiceAbout,voiceGroups} from './voices';
import type {Voice} from './types';
/** Every voice as a card that speaks when pressed. With `current` the cards also choose: that voice is the pressed one. `playing` is the voice being heard. */
export function VoiceGrid({voices,current,playing,onPick}:{voices:Voice[];current?:string|null;playing:string|null;onPick:(v:Voice)=>void}){
 return <>{voiceGroups(voices).map(g=><section className="voice-group" key={g.label} aria-label={g.label}><h4>{g.label}</h4><div className="voice-grid">{g.voices.map(v=><button type="button" key={v.id} className={`voice-card${playing===v.id?' is-playing':''}`} aria-pressed={current===undefined?undefined:current===v.id} title={current===undefined?`Nghe giọng ${v.name}`:undefined} onClick={()=>onPick(v)}><VoiceMark name={v.name} size={44} ready={current===v.id||playing===v.id}/><span><strong>{v.name}</strong><small>{voiceAbout(v)}</small></span></button>)}</div></section>)}</>;
}
/** Choosing a voice for one speaker: a press picks it and lets it speak, so choosing is listening. `current` and `speed` are null while the speaker's segments differ. */
export function VoicePicker({speaker,voices,current,speed,playing,onPick,onSpeed,onAdd,onClose}:{speaker:string|null;voices:Voice[];current:string|null;speed:number|null;playing:string|null;onPick:(v:Voice)=>void;onSpeed:(v:number)=>void;onAdd:()=>void;onClose:()=>void}){
 useEscape(onClose);
 return <Modal><section className="modal voice-picker" role="dialog" aria-modal="true" aria-labelledby="picker-title"><div className="panel-toolbar"><h3 id="picker-title">{speaker===null?'Chọn giọng':`Chọn giọng cho ${speaker||'nhân vật chưa đặt tên'}`}</h3><button type="button" className="icon-button" aria-label="Đóng chọn giọng" title="Đóng chọn giọng" autoFocus onClick={onClose}><X size={17}/></button></div>
  <VoiceGrid voices={voices} current={current} playing={playing} onPick={onPick}/>
  <label className="field picker-speed">Tốc độ đọc<select value={speed??''} title="Cao độ giọng giữ nguyên. Đoạn đã có giọng được tạo lại khi nghe hoặc lưu." onChange={e=>onSpeed(Number(e.target.value))}>{speed===null&&<option value="" disabled>Mỗi đoạn một khác</option>}{speedOptions}</select></label>
  <div className="modal-actions"><button className="quiet" onClick={onAdd}>Thêm giọng của bạn…</button><button className="primary" onClick={onClose}>Xong</button></div></section></Modal>;
}
