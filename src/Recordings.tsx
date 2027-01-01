import {useEffect,useState} from 'react';
import {Play,Square,X} from 'lucide-react';
import {call} from './bridge';
import {IconButton} from './ui';
import type {Asset} from './types';
/** The most recordings one voice takes; keep it equal to MAX_RECORDINGS in src-tauri/src/store.rs and worker-rs/src/tts/clone.rs. */
export const RECORDINGS=5;
/** The answer of `match_recordings`, in the order asked: which recordings do not sound like the same person or cannot be read, and the one most like all the others. */
export type Match={recordings:{odd:boolean;error:string|null}[];best:number|null};
/** Compares the recordings again whenever the list changes. A comparison that fails gives no match: the first recording leads and nothing is flagged. */
export function useMatch(refs:Asset[],ready:boolean):{match:Match|null;comparing:boolean}{
 const key=ready&&refs.length>1?refs.map(r=>r.id).join():'',[found,setFound]=useState<{key:string;match:Match|null}|null>(null);
 useEffect(()=>{if(!key)return;let live=true;const done=(match:Match|null)=>{if(live)setFound({key,match});};void call<Match>('match_recordings',{assetIds:key.split(',')}).then(done,()=>done(null));return()=>{live=false;};},[key]);
 const current=key&&found?.key===key?found:null;
 return {match:current?.match??null,comparing:!!key&&!current};
}
/** The recordings of one voice: each can be heard and removed. */
export function Recordings({refs,match,comparing,playing,onPlay,onRemove}:{refs:Asset[];match:Match|null;comparing:boolean;playing:string|null;onPlay:(a:Asset)=>void;onRemove:(a:Asset)=>void}){
 return <div className="recordings">{refs.length>0&&<ul aria-label="Các bản thu">{refs.map((a,i)=>{const row=match?.recordings[i],on=playing===a.id;return <li key={a.id}><IconButton label={`${on?'Dừng':'Nghe'} ${a.name}`} icon={on?Square:Play} onClick={()=>onPlay(a)}/>
   <span><strong>{a.name}</strong>{row?.error?<small className="is-problem">Không đọc được bản thu này. Hãy bỏ nó ra.</small>:row?.odd?<small className="is-problem">Nghe không giống người trong {refs.length>2?'các ':''}bản thu kia.</small>:match?.best===i&&<small>Vang đọc theo bản này.</small>}</span>
   <IconButton label={`Bỏ ${a.name}`} icon={X} onClick={()=>onRemove(a)}/></li>;})}</ul>}
  <p className="hint" role="status">{comparing?'Đang so các bản thu…':''}</p></div>;
}
