import {useEffect,useRef,useState} from 'react';
import {Play,Square,X} from 'lucide-react';
import {call} from './bridge';
import {IconButton} from './ui';
import type {Asset} from './types';
/** The most recordings one voice takes; keep it equal to MAX_RECORDINGS in src-tauri/src/store.rs and worker-rs/src/tts/clone.rs. */
export const RECORDINGS=20;
/** The answer of `match_recordings`, in the order asked: which recordings do not sound like the same person, cannot be read or make a worse voice, and the one to read from. */
export type Match={recordings:{odd:boolean;error:string|null;problem:string|null}[];best:number|null};
/** What is wrong with a recording and what to do: beside it, and short for the line about all of them. */
const PROBLEMS:Record<string,[string,string]>={
 quiet:['Bản thu này rất nhỏ, hãy nói gần micrô hơn rồi thu lại hoặc chọn tệp khác.','rất nhỏ'],
 clipped:['Bản thu này bị rè vì tiếng quá to, hãy giảm âm lượng micrô rồi thu lại hoặc chọn tệp khác.','bị rè'],
 short:['Bản thu này có dưới 3 giây tiếng nói, hãy dùng bản từ 5 giây trở lên.','quá ngắn'],
 noisy:['Bản thu này có nhiều tiếng ồn, hãy thu lại ở nơi yên tĩnh hơn hoặc chọn tệp khác.','có nhiều tiếng ồn']};
export const problemText=(match:Match|null,i:number)=>PROBLEMS[match?.recordings[i]?.problem??'']?.[0]??'';
/** The same for a voice of one recording. A silent one has an error as well as a problem; one that cannot be read has only the error, which the cleaning tells. */
export const aloneText=(match:Match|null)=>{const row=match?.recordings[0];return row?.error&&row.problem?'Không nghe thấy tiếng nói trong bản thu này, hãy thu lại hoặc chọn tệp khác.':problemText(match,0);};
/** Looks at the recordings again whenever the list changes, and ends a running comparison that nobody waits for. One alone is only checked, which needs no voice pack; only the cleaning waits for that (`checking`), as both read the whole file. A comparison that fails gives no match: the first recording leads and nothing is flagged. */
export function useMatch(refs:Asset[],ready:boolean):{match:Match|null;comparing:boolean;checking:boolean}{
 const key=ready||refs.length===1?refs.map(r=>r.id).join():'',[found,setFound]=useState<{key:string;match:Match|null}|null>(null),running=useRef(false);
 useEffect(()=>{if(!key){if(running.current)void call('match_recordings',{assetIds:[]}).catch(()=>{});running.current=false;return;}running.current=true;let live=true;const done=(match:Match|null)=>{if(live){running.current=false;setFound({key,match});}};void call<Match>('match_recordings',{assetIds:key.split(',')}).then(done,()=>done(null));return()=>{live=false;};},[key]);
 const current=key&&found?.key===key?found:null;
 const checking=!!key&&!current;return {match:current?.match??null,comparing:refs.length>1&&checking,checking};
}
/** What the check of `n` recordings says in one line, for the eye and the screen reader. */
export function matchNote(n:number,match:Match|null,comparing:boolean):string{
 if(comparing)return 'Đang so các bản thu…';if(n>1&&!match)return 'Chưa so được các bản thu.';
 const rows=match?.recordings??[],bad=rows.filter(r=>r.error).length,odd=rows.filter(r=>!r.error&&r.odd).length,poor=Object.entries(PROBLEMS).map(([p,[,word]])=>[rows.filter(r=>!r.error&&r.problem===p).length,word] as const);
 return [bad&&`${bad} bản thu không đọc được.`,odd&&`${odd} bản thu nghe không giống ${n-bad>2?'các ':''}bản kia.`,...poor.map(([k,word])=>k&&`${k} bản thu ${word}.`)].filter(Boolean).join(' ')||(n>1?'Các bản thu nghe giống nhau.':'');
}
/** Why the last making of a voice left a recording out. */
export const LEFT_OUT={unreadable:'không mở được',silent:'không có tiếng',other:'nghe như người khác'};
type Left={id:string;why:keyof typeof LEFT_OUT|null}[];
/** The recordings of one voice: each can be heard and removed. `made` is what the voice was made of last. */
export function Recordings({refs,made,match,comparing,playing,onPlay,onRemove}:{refs:Asset[];made?:Left;match:Match|null;comparing:boolean;playing:string|null;onPlay:(a:Asset)=>void;onRemove:(a:Asset)=>void}){
 return <div className="recordings">{refs.length>0&&<ul aria-label="Các bản thu">{refs.map((a,i)=>{const row=match?.recordings[i],problem=problemText(match,i),why=made?.find(r=>r.id===a.id)?.why,on=playing===a.id;return <li key={a.id}><IconButton label={`${on?'Dừng':'Nghe'} ${a.name}`} icon={on?Square:Play} onClick={()=>onPlay(a)}/>
   <span><strong>{a.name}</strong>{row?.error?<small className="is-problem">Không đọc được bản thu này. Hãy bỏ nó ra.</small>:<>{row?.odd?<small className="is-problem">Nghe không giống người trong {refs.length>2?'các ':''}bản thu kia.</small>:null}{problem&&<small className="is-problem">{problem}</small>}{why&&!row?.odd&&!problem&&<small>Giọng này không dùng bản này: {LEFT_OUT[why]}.</small>}</>}</span>
   <IconButton label={`Bỏ ${a.name}`} icon={X} onClick={()=>onRemove(a)}/></li>;})}</ul>}
  <p className="hint" role="status">{matchNote(refs.length,match,comparing)}</p></div>;
}
