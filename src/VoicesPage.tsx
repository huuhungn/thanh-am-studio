import {useCallback,useEffect,useId,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {ArrowLeft,BookOpenText,Check,LoaderCircle,Pencil,Play,RotateCcw,Search,Square,Trash2,TriangleAlert,Upload} from 'lucide-react';
import {Channel} from '@tauri-apps/api/core';
import {version} from '../package.json';
import {takePeaks} from './audio';
import {call,desktop,jobError} from './bridge';
import {hasWords,uid} from './domain';
import {VoiceFigure} from './figure';
import {voiceRings} from './mark';
import {spoken} from './reading';
import {RecordVoice} from './RecordVoice';
import {IconButton,ReasonButton} from './ui';
import {DEFAULT_VOICE,searchVoices,voiceAbout,voiceSample} from './voices';
import type {VoiceKind,VoiceSample} from './voices';
import {VoiceGrid} from './VoicePicker';
import type {Asset,Job,Voice} from './types';
/** A voice being made. App keeps it, so getting the voice pack or looking something up on another page loses nothing. */
export type VoiceDraft={name:string;sample:Asset|null;consent:boolean};
export const NEW_VOICE:VoiceDraft={name:'',sample:null,consent:false};
const INTRO='Xin chào, đây là giọng của tôi. Bạn cứ đưa chữ, tôi sẽ đọc.',TRIAL_MAX=300;
/** The key `playing` has while a voice reads the trial sentence. */
const TRIAL='\0trial';
let sentence=INTRO; // the trial sentence outlives the page, not the window
const isPreview=(j:Job,asset:string)=>j.kind==='clone_preview'&&j.payload.asset_id===asset&&j.payload.version===version;
const running=(j?:Job|null)=>j?.status==='queued'||j?.status==='running';
const message=(e:unknown)=>String(e instanceof Error?e.message:e);
type Shared={voices:Voice[];jobs:Job[];/** The voice pack is there. */ready:boolean;/** Why not. */missing:string|null;/** The bar that gets the pack. */pack:React.ReactNode;busy:boolean;playing:string|null;/** How loud the voice being heard is right now, 0 to 1. */level:()=>number;
 hear:(key:string,found:VoiceSample|null,most:number)=>Promise<void>;quiet:()=>void;run:(f:()=>Promise<unknown>)=>Promise<unknown>;refresh:()=>Promise<unknown>};
/** The page of the voices: one of them on stage, drawn large and ready to be heard, renamed or put to work, and all the others beside it. Making one of your own happens on the same stage. */
export function VoicesPage({chosen,draft,setDraft,uses,dictionary,codeSwitch,ask,onPickSample,onSaved,...shared}:Shared&{/** The voice a new reading starts with. */chosen:string;draft:VoiceDraft|null;setDraft:React.Dispatch<React.SetStateAction<VoiceDraft|null>>;
 /** What can be done with a voice, the first one first. */uses:{label:string;run:(id:string)=>void}[];dictionary:Record<string,string>;codeSwitch:boolean;ask:(text:string)=>Promise<boolean>;onPickSample:()=>void;onSaved:(text:string)=>void}){
 const {voices,jobs,ready,missing,pack,busy,playing,level,hear,quiet,run,refresh}=shared;
 const [shownId,setShown]=useState(chosen),[born,setBorn]=useState<string|null>(null),[making,setMaking]=useState(false),[trouble,setTrouble]=useState(''),[mic,setMic]=useState(false),micLevel=useRef(0),turn=useRef(0),made=useRef(new Map<string,string>()),stage=useRef<HTMLElement>(null),kept=useRef(NEW_VOICE);
 const voice=voices.find(v=>v.id===shownId)??voices.find(v=>v.id===chosen)??voices.find(v=>v.id===DEFAULT_VOICE),id=voice?.id??DEFAULT_VOICE,own=voice?.kind==='reference';
 const sound=voice?voiceSample(id,voices,jobs,version):null,speaking=playing===id||playing===TRIAL,clean=draft?.sample?jobs.find(j=>isPreview(j,draft.sample!.id)&&j.status==='succeeded'):undefined;
 const fromMic=useCallback(()=>Math.min(1,micLevel.current*2.4),[]),onMic=useCallback((v:number|null)=>{micLevel.current=v??0;setMic(v!==null);},[]);
 const figure=useMemo(()=>voiceRings(draft?draft.name.trim()||'Vang':voice?.name??DEFAULT_VOICE),[draft?.name,!draft,voice?.name]);
 useEffect(()=>{const urls=made.current;return()=>{turn.current++;for(const u of urls.values())URL.revokeObjectURL(u);urls.clear();};},[]);
 const giveUp=()=>{turn.current++;setMaking(false);setTrouble('');};
 const listen=()=>{giveUp();if(speaking)quiet();else void hear(id,sound,sound?.kind==='clip'?6000:8000);};
 /** The voice reads the sentence: straight from the worker, with no job and nothing kept but the sound, which is there for the next press. */
 async function tryOut(who:string,text:string){
  giveUp();const key=`${who}\0${text}`,there=made.current.get(key);if(there){await hear(TRIAL,{kind:'clip',url:there},120000);return;}
  const mine=turn.current;quiet();setMaking(true);
  const end=(said='')=>{if(mine!==turn.current)return false;setMaking(false);setTrouble(said);return true;};
  const onAudio=new Channel<ArrayBuffer>(wav=>{if(!end(wav.byteLength?'':'Câu này chưa có chữ nào đọc được.')||!wav.byteLength)return;const url=URL.createObjectURL(new Blob([wav],{type:'audio/wav'}));made.current.set(key,url);void hear(TRIAL,{kind:'clip',url},120000);});
  try{await call('read_speak',{texts:[spoken(text,dictionary,codeSwitch)],voiceId:who,onAudio});end();} // the sound can still come in after the answer
  catch(e){const m=message(e);end(m.startsWith('CANCELLED')?'':m.startsWith('MODEL_MISSING')?'Tải gói giọng đọc trước đã.':`Chưa đọc được: ${jobError(m,'tts')}`);}
 }
 function choose(v:Voice){giveUp();setBorn(null);const again=v.id===id&&speaking;setShown(v.id);if(again)quiet();else void hear(v.id,voiceSample(v.id,voices,jobs,version),6000);}
 const remove=()=>void run(async()=>{
  if(!voice||!await ask(`Xóa giọng “${voice.name}”? Bản ghi âm của giọng này cũng bị xóa khỏi Vang và không lấy lại được. Những bản đọc đã tạo vẫn còn.`))return;
  giveUp();quiet();await call('delete_voice',{id});setShown(chosen===id?DEFAULT_VOICE:chosen);await refresh();onSaved(`Đã xóa giọng ${voice.name}.`);stage.current?.querySelector<HTMLElement>('.sound')?.focus();});
 // The two halves of the page replace each other: the focus goes to the heading of the one that came, and back to the card it left from.
 const was=useRef(!!draft);useLayoutEffect(()=>{if(was.current===!!draft)return;was.current=!!draft;if(document.activeElement===document.body||!document.activeElement)document.querySelector<HTMLElement>(draft?'#maker-title':'.voice-new')?.focus();scrollTo(0,0);},[!draft]);
 const saved=(v:Voice)=>{kept.current=NEW_VOICE;setDraft(null);setShown(v.id);setBorn(v.id);onSaved(`Đã thêm giọng ${v.name}.`);requestAnimationFrame(()=>stage.current?.querySelector<HTMLElement>('.sound')?.focus());if(ready)void tryOut(v.id,INTRO);};
 return <div className={`voices${draft?' is-making':''}`}>
  <section ref={stage} className="voice-stage" aria-label={draft?'Hình của giọng mới':'Giọng đang xem'}>
   <button type="button" className="stage-figure" tabIndex={-1} aria-hidden="true" disabled={draft?!clean:!sound} onClick={()=>{if(draft)void hear(draft.sample!.id,{kind:'clean',path:String(clean!.result!.path)},60000);else listen();}}>
    <VoiceFigure rings={figure} ready={draft?!!clean:true} working={making||!!draft?.sample&&jobs.some(j=>isPreview(j,draft.sample!.id)&&running(j))} level={mic?fromMic:draft?draft.sample&&playing===draft.sample.id?level:null:speaking?level:null} className={born===id&&!draft?'is-born':''}/></button>
   {draft?<div className="stage-words"><strong className="stage-name" aria-hidden="true">{draft.name.trim()||'Giọng mới'}</strong><p className="hint">Mỗi cái tên có một hình riêng. Bạn gõ tên, hình đổi theo.</p></div>
   :<><div className="stage-words">{own&&voice?<OwnName key={voice.id} name={voice.name} onRename={name=>void run(async()=>{await call('save_voice',{voice:{...voice,name}});await refresh();})}/>:<h2 className="stage-name">{voice?.name??DEFAULT_VOICE}</h2>}
     <p className="stage-about">{voice?voiceAbout(voice):''}{id===chosen&&<span><Check size={14}/>Dùng cho bài mới</span>}</p></div>
    <div className="stage-actions"><ReasonButton className="sound" blocked={sound?null:'Giọng này chưa có mẫu để nghe'} onClick={listen}>{speaking?<Square size={17} fill="currentColor"/>:<Play size={18} fill="currentColor"/>}{speaking?'Dừng':'Nghe'}</ReasonButton>
     {voice&&uses.map((u,i)=><button key={u.label} type="button" className={i?'quiet':'primary'} disabled={busy} onClick={()=>u.run(id)}>{!i&&<BookOpenText size={16}/>}{u.label}</button>)}
     {own&&<IconButton icon={Trash2} label={`Xóa giọng ${voice!.name}`} disabled={busy} onClick={remove}/>}</div>
    {voice&&<Trial blocked={ready?null:missing} making={making} speaking={playing===TRIAL} trouble={trouble} onTry={text=>{if(speaking)quiet();void tryOut(id,text);}} onQuiet={quiet} onStop={giveUp}/>}</>}
  </section>
  {draft?<Maker {...shared} draft={draft} setDraft={setDraft} onPickSample={onPickSample} onMic={onMic} onSaved={saved} onBack={()=>{quiet();kept.current=draft;setDraft(null);}}/>
  :<section className="voice-library" aria-labelledby="voices-title"><h1 id="voices-title" className="page-title">Giọng</h1>{pack}
   {desktop||voices.length?<Library voices={voices} current={id} playing={playing===TRIAL?id:playing} onPick={choose} onNew={()=>{giveUp();quiet();setDraft(kept.current);}}/>:<p className="hint">Các giọng chỉ có trong bản cài trên Windows.</p>}</section>}
 </div>;
}
/** The name of one of your own voices, which a press turns into a field: Enter or leaving it keeps the new name, Escape and an empty one the old. */
function OwnName({name,onRename}:{name:string;onRename:(name:string)=>void}){
 const [text,setText]=useState<string|null>(null),pencil=useRef<HTMLButtonElement>(null);
 const close=(keep:boolean)=>{const next=text?.trim();setText(null);if(keep&&next&&next!==name)onRename(next);requestAnimationFrame(()=>{if(document.activeElement===document.body)pencil.current?.focus();});};
 return text===null?<div className="stage-own"><h2 className="stage-name">{name}</h2><button ref={pencil} type="button" className="icon-button" aria-label={`Đổi tên giọng ${name}`} title="Đổi tên" onClick={()=>setText(name)}><Pencil size={17}/></button></div>
  :<input className="stage-rename" autoFocus aria-label="Tên mới của giọng" maxLength={170} value={text} onFocus={e=>e.currentTarget.select()} onChange={e=>setText(e.target.value)} onBlur={()=>close(true)} onKeyDown={e=>{if(e.nativeEvent.isComposing)return;if(e.key==='Enter')e.currentTarget.blur();else if(e.key==='Escape'){e.preventDefault();close(false);}}}/>;
}
/** A sentence of the user's own, read by the voice on stage. */
function Trial({blocked,making,speaking,trouble,onTry,onQuiet,onStop}:{blocked:string|null;making:boolean;speaking:boolean;trouble:string;onTry:(text:string)=>void;onQuiet:()=>void;onStop:()=>void}){
 const [text,setText]=useState(sentence),[asked,setAsked]=useState(''),field=useId(),said=text.trim(),stops=speaking&&asked===said; // a changed sentence is read, not only stopped
 return <form className="trial" onSubmit={e=>{e.preventDefault();if(stops)onQuiet();else if(!blocked&&!making&&hasWords(said)){setAsked(said);onTry(said);}}}>
  <label htmlFor={field}>Cho giọng này đọc thử câu của bạn</label>
  <div><textarea id={field} rows={2} maxLength={TRIAL_MAX} value={text} onChange={e=>{sentence=e.target.value;setText(e.target.value);}} onKeyDown={e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.nativeEvent.isComposing){e.preventDefault();e.currentTarget.form!.requestSubmit();}}}/>
   {making?<button type="button" className="outlined" onClick={onStop}><LoaderCircle className="spin" size={16}/>Đang đọc thử… Bỏ</button>
   :<ReasonButton type="submit" className="outlined" blocked={blocked??(hasWords(said)?null:'Gõ một câu trước đã')}>{stops?<Square size={15}/>:<Play size={16}/>}{stops?'Dừng':'Đọc thử'}</ReasonButton>}</div>
  <p role="status" className="is-problem">{trouble}</p></form>;
}
const KINDS:[VoiceKind|null,string][]=[[null,'Tất cả'],['Nữ','Nữ'],['Nam','Nam']];
function Library({voices,current,playing,onPick,onNew}:{voices:Voice[];current:string;playing:string|null;onPick:(v:Voice)=>void;onNew:()=>void}){
 const [query,setQuery]=useState(''),[kind,setKind]=useState<VoiceKind|null>(null),found=useMemo(()=>searchVoices(voices,query,kind),[voices,query,kind]),narrowed=!!query.trim()||!!kind,first=!voices.some(v=>v.kind==='reference');
 return <><div className="voice-tools"><label className="search"><Search size={15}/><input type="search" aria-label="Tìm giọng" placeholder="Tìm theo tên, vùng, phong cách" value={query} onChange={e=>setQuery(e.target.value)} onKeyDown={e=>{if(e.key==='Escape'&&query){e.preventDefault();setQuery('');}}}/></label>
   <div className="voice-kinds" role="group" aria-label="Lọc giọng">{KINDS.map(([k,label])=><button key={label} type="button" aria-pressed={kind===k} onClick={()=>setKind(k)}>{label}</button>)}</div><span className="sr-only" role="status">{narrowed?`${found.length} giọng`:''}</span></div>
  <VoiceGrid heading="h2" voices={found} current={current} playing={playing} onPick={onPick} add={narrowed?undefined:<button type="button" className={`voice-card voice-new${first?' is-first':''}`} onClick={onNew}>
    <svg viewBox="0 0 100 100" width={first?76:44} height={first?76:44} aria-hidden="true"><circle cx={50} cy={50} r={45}/><path d="M50 32v36M32 50h36"/></svg><span><strong>{first?'Tạo giọng của chính bạn':'Tạo giọng mới'}</strong><small>{first?'Chọn một tệp ghi âm có sẵn, hoặc đọc 10 giây vào micrô. Bản ghi chỉ nằm trên máy này.':'Từ tệp có sẵn hoặc thu 10 giây'}</small></span></button>}/>
  {!found.length&&narrowed&&<div className="voice-none"><p>Không có giọng nào khớp.</p><button type="button" className="outlined" onClick={()=>{setQuery('');setKind(null);}}>Xem tất cả giọng</button></div>}</>;
}
/** Making a voice: a recording, a name and the right to use it. The recording is cleaned at once, so a file that is no good says so here and not at the first reading. */
function Maker({jobs,ready,pack,busy,playing,hear,quiet,run,refresh,draft,setDraft,onPickSample,onMic,onSaved,onBack}:Shared&{draft:VoiceDraft;setDraft:React.Dispatch<React.SetStateAction<VoiceDraft|null>>;onPickSample:()=>void;onMic:(level:number|null)=>void;onSaved:(v:Voice)=>void;onBack:()=>void}){
 const {sample,name,consent}=draft,change=(patch:Partial<VoiceDraft>)=>setDraft(d=>d&&{...d,...patch}),field=useId();
 const job=sample?jobs.find(j=>isPreview(j,sample.id)):undefined,clean=job?.status==='succeeded'&&job.result?.path?String(job.result.path):null,on=!!sample&&playing===sample.id,[bars,setBars]=useState<number[]>([]),[trouble,setTrouble]=useState('');
 const broken=job?.status==='failed'?jobError(job.error??'','clone_preview'):'',unusable=/^(SAMPLE_UNREADABLE|INVALID_AUDIO|INPUT_MISSING|WORKER_ERROR: LibsndfileError)/.test(job?.status==='failed'?job.error??'':''),seconds=clean?Number(job?.result?.duration_ms??0)/1000:0;
 const prepare=useCallback(async(a:Asset,again:boolean,still:()=>boolean)=>{
  setTrouble('');
  try{const old=(await call<Job[]>('list_jobs')).find(j=>isPreview(j,a.id));if(!still()||old&&(running(old)||old.status==='succeeded'||old.status==='failed'&&!again))return;await call('enqueue_job',{kind:'clone_preview',projectId:null,payload:{asset_id:a.id,name:a.name,version}});await refresh();}
  catch(e){if(still())setTrouble(message(e));}
 },[refresh]);
 useEffect(()=>{if(!sample||!ready)return;let here=true;void prepare(sample,false,()=>here);return()=>{here=false;};},[sample?.id,ready]);
 useEffect(()=>{setBars([]);if(!clean)return;let here=true;void takePeaks(clean).then(b=>{if(here)setBars(b);},()=>{});return()=>{here=false;};},[clean]);
 const lacks=!sample?'chọn hoặc thu một mẫu giọng':unusable?'chọn một tệp khác':!name.trim()?'đặt tên cho giọng':!consent?'xác nhận bạn có quyền dùng giọng này':null;
 const add=()=>void run(async()=>{const voice:Voice={id:uid(),name:name.trim(),kind:'reference',reference_asset_id:sample!.id,consent:true,engine_voice_id:null};quiet();await call('save_voice',{voice});await refresh();onSaved(voice);});
 const source=<div className="voice-source"><button type="button" className={sample?'outlined':'primary'} disabled={!desktop||busy} onClick={onPickSample}><Upload size={16}/>{sample?'Chọn tệp khác':'Chọn tệp có sẵn'}</button><RecordVoice onStart={quiet} onLevel={onMic} onUse={a=>change({sample:a,consent:false})}/></div>;
 return <section className="voice-maker" aria-labelledby="maker-title"><button type="button" className="quiet back" onClick={onBack}><ArrowLeft size={16}/>Tất cả giọng</button><h1 id="maker-title" className="page-title" tabIndex={-1}>Tạo giọng</h1>{pack}
  <div className={`sample${sample?'':' is-empty'}`}><h2>Mẫu giọng</h2>
   {sample?<><div className="sample-row"><IconButton icon={on?Square:Play} label={on?'Dừng mẫu':clean?'Nghe mẫu đã làm sạch':'Nghe tệp gốc'} onClick={()=>void hear(sample.id,clean?{kind:'clean',path:clean}:{kind:'recording',assetId:sample.id},60000)}/>
     <div><strong title={sample.name}>{sample.name}</strong><p role="status">{running(job)?job!.status==='queued'?'Đang chờ đến lượt làm sạch…':'Đang lọc ồn và chọn đoạn rõ nhất…':clean?`Đã làm sạch · ${seconds.toLocaleString('vi-VN',{maximumFractionDigits:1})} giây dùng làm mẫu`:ready||broken?'':'Mẫu được làm sạch khi có gói giọng đọc.'}</p></div>
     {bars.length>0&&<div className="waveform fit" aria-hidden="true">{bars.map((v,i)=><i key={i} style={{height:`${Math.max(4,v*92)}%`}}/>)}</div>}</div>
    {(broken||trouble)&&<p role="alert" className="is-problem"><TriangleAlert size={16}/><span>{broken||trouble}</span>{!unusable&&<button type="button" className="quiet" onClick={()=>void prepare(sample,true,()=>true)}><RotateCcw size={14}/>Thử lại</button>}</p>}
    {clean&&seconds<3&&<p className="is-problem"><TriangleAlert size={16}/><span>Mẫu chỉ có {seconds.toLocaleString('vi-VN',{maximumFractionDigits:1})} giây tiếng nói nên giọng có thể không giống. Nên dùng mẫu từ 5 giây.</span></p>}</>
   :<p>Thả tệp vào cửa sổ này, hoặc chọn một cách bên dưới. Nhận MP3, M4A, WAV, video và hầu hết tệp ghi âm.</p>}
   {source}<p className="hint">Mẫu nên rõ, chỉ một người nói, ít nhạc nền và tiếng ồn. Vang tự chọn 8 giây to và liền mạch nhất rồi lọc ồn.</p></div>
  <div className="maker-name"><label htmlFor={field}>Tên giọng</label><input id={field} maxLength={170} placeholder="Ví dụ: Giọng kể của tôi" value={name} onChange={e=>change({name:e.target.value})}/></div>
  <label className="check consent"><input type="checkbox" checked={consent} onChange={e=>change({consent:e.target.checked})}/><span>Tôi có quyền dùng giọng trong mẫu này.</span></label>
  <div className="maker-end"><ReasonButton className="primary" blocked={lacks&&`Còn thiếu: ${lacks}`} disabled={busy||!desktop} onClick={add}><Check size={16}/>Thêm giọng</ReasonButton><p className="hint">{lacks?`Còn thiếu: ${lacks}.`:'Xong rồi. Vang sẽ đọc thử ngay bằng giọng này.'}</p></div>
 </section>;
}
