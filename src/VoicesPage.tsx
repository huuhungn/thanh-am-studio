import {useCallback,useEffect,useId,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {ArrowLeft,BookOpenText,Check,Download,FolderOpen,LoaderCircle,Pencil,Play,Plus,RotateCcw,Search,Square,Trash2,TriangleAlert,Upload} from 'lucide-react';
import {Channel} from '@tauri-apps/api/core';
import {version} from '../package.json';
import {takePeaks} from './audio';
import {call,desktop,jobError,saveVoice,FIT_ENDED} from './bridge';
import {hasWords,uid,voiceState} from './domain';
import {VoiceFigure} from './figure';
import {voiceRings} from './mark';
import {spoken} from './reading';
import {aloneText,LEFT_OUT,RECORDINGS,Recordings,useMatch} from './Recordings';
import type {Match} from './Recordings';
import {RecordVoice} from './RecordVoice';
import {IconButton,ReasonButton} from './ui';
import {DEFAULT_VOICE,searchVoices,voiceAbout,voiceSample} from './voices';
import type {VoiceKind,VoiceSample} from './voices';
import {VoiceGrid} from './VoicePicker';
import type {Asset,Job,Voice} from './types';
/** A voice being made. App keeps it, so getting the voice pack or looking something up on another page loses nothing. */
export type VoiceDraft={/** The voice being made better; none for a new one. */id?:string;name:string;samples:Asset[];/** More than one recording is wanted: the next one joins the others. */several:boolean;consent:boolean};
export const NEW_VOICE:VoiceDraft={name:'',samples:[],several:false,consent:false};
/** The draft with the recordings `got`: beside those it has while several are wanted, else in their place. The agreement covers what was listed when it was given. */
export function withSamples(d:VoiceDraft,got:Asset[]):VoiceDraft{
 const samples=d.several?[...d.samples]:[];for(const a of got)if(samples.length<RECORDINGS&&!samples.some(s=>s.id===a.id))samples.push(a);
 return d.several&&samples.length===d.samples.length?d:{...d,samples,several:d.several||samples.length>1,consent:false};
}
const INTRO='Xin chào, đây là giọng của tôi. Bạn cứ đưa chữ, tôi sẽ đọc.',TRIAL_MAX=300;
/** The keys `playing` has while a voice reads the trial sentence and while the cleaned sample is heard. */
const TRIAL='\0trial',CLEAN='\0clean';
let sentence=INTRO; // the trial sentence outlives the page, not the window
/** The newest job that makes a voice of all its recordings. */
const fitOf=(jobs:Job[],voice:string)=>jobs.find(j=>j.kind==='voice_fit'&&j.payload.voice_id===voice);
const recordingsOf=(v:Voice)=>[v.reference_asset_id!,...v.more_asset_ids??[]];
/** Recordings just added to a voice that is there already are not dropped without a question. */
export const mayDrop=async(d:VoiceDraft|null,voices:Voice[],ask:(text:string)=>Promise<boolean>)=>{const was=voices.find(v=>v.id===d?.id);
 return !was||d!.samples.every(s=>recordingsOf(was).includes(s.id))||await ask(`Phần nâng cấp giọng ${was.name} chưa được lưu và sẽ bị bỏ. Tiếp tục?`);};
const isPreview=(j:Job,asset:string)=>j.kind==='clone_preview'&&j.payload.asset_id===asset&&j.payload.version===version;
const running=(j?:Job|null)=>j?.status==='queued'||j?.status==='running';
const message=(e:unknown)=>String(e instanceof Error?e.message:e);
type Shared={voices:Voice[];jobs:Job[];/** The voice pack is there. */ready:boolean;/** Why not. */missing:string|null;/** The bar that gets the pack. */pack:React.ReactNode;busy:boolean;playing:string|null;/** How loud the voice being heard is right now, 0 to 1. */level:()=>number;
 hear:(key:string,found:VoiceSample|null,most:number)=>Promise<void>;quiet:()=>void;run:(f:()=>Promise<unknown>)=>Promise<unknown>;refresh:()=>Promise<unknown>};
/** The page of the voices: one of them on stage, drawn large and ready to be heard, renamed or put to work, and all the others beside it. Making one of your own happens on the same stage. */
export function VoicesPage({chosen,draft,setDraft,kept,uses,dictionary,codeSwitch,ask,onPickSample,onOpenVoice,onSaved,...shared}:Shared&{/** The voice a new reading starts with. */chosen:string;draft:VoiceDraft|null;setDraft:React.Dispatch<React.SetStateAction<VoiceDraft|null>>;/** The draft as it was left for the list of voices. */kept:React.RefObject<VoiceDraft>;
 /** What can be done with a voice, the first one first. */uses:{label:string;run:(id:string)=>void}[];dictionary:Record<string,string>;codeSwitch:boolean;ask:(text:string)=>Promise<boolean>;onPickSample:()=>void;/** Opens a voice file from another computer. */onOpenVoice:()=>void;onSaved:(text:string)=>void}){
 const {voices,jobs,ready,missing,pack,busy,playing,level,hear,quiet,run,refresh}=shared;
 const [shownId,setShown]=useState(chosen),[born,setBorn]=useState<string|null>(null),[making,setMaking]=useState(false),[trouble,setTrouble]=useState(''),[mic,setMic]=useState(false),micLevel=useRef(0),turn=useRef(0),made=useRef(new Map<string,string>()),stage=useRef<HTMLElement>(null);
 const voice=voices.find(v=>v.id===shownId)??voices.find(v=>v.id===chosen)??voices.find(v=>v.id===DEFAULT_VOICE),id=voice?.id??DEFAULT_VOICE,own=voice?.kind==='reference';
 // The recording the new voice will read from: the one most like the others, the first until that is known.
 const {match,comparing,checking}=useMatch(draft?.samples??NEW_VOICE.samples,ready),lead=draft?.samples[match?.best??0]??null;
 const sound=voice?voiceSample(id,voices,jobs,version):null,speaking=playing===id||playing===TRIAL,clean=lead?jobs.find(j=>isPreview(j,lead.id)&&j.status==='succeeded'):undefined;
 const fromMic=useCallback(()=>Math.min(1,micLevel.current*2.4),[]),onMic=useCallback((v:number|null)=>{micLevel.current=v??0;setMic(v!==null);},[]);
 const shownName=draft?draft.name.trim()||'Giọng mới':voice?.name??DEFAULT_VOICE;
 const figure=useMemo(()=>voiceRings(draft?draft.name.trim()||'Vang':voice?.name??DEFAULT_VOICE),[draft?.name,!draft,voice?.name]);
 useEffect(()=>{const urls=made.current;return()=>{turn.current++;for(const u of urls.values())URL.revokeObjectURL(u);urls.clear();};},[]);
 const giveUp=()=>{turn.current++;setMaking(false);setTrouble('');};
 const listen=()=>{giveUp();if(speaking)quiet();else void hear(id,sound,sound?.kind==='clip'?6000:8000);};
 /** The voice reads the sentence: straight from the worker, with no job and nothing kept but the sound, which is there for the next press. */
 async function tryOut(who:string,text:string){
  giveUp();quiet();const key=`${who}\0${voiceState(voices.find(v=>v.id===who))}\0${text}`,there=made.current.get(key);if(there){await hear(TRIAL,{kind:'clip',url:there},120000);return;}
  const mine=turn.current;setMaking(true);
  const end=(said='')=>{if(mine!==turn.current)return false;setMaking(false);setTrouble(said);return true;};
  const onAudio=new Channel<ArrayBuffer>(wav=>{if(!end(wav.byteLength?'':'Câu này chưa có chữ nào đọc được.')||!wav.byteLength)return;const url=URL.createObjectURL(new Blob([wav],{type:'audio/wav'}));made.current.set(key,url);void hear(TRIAL,{kind:'clip',url},120000);});
  try{await call('read_speak',{texts:[spoken(text,dictionary,codeSwitch)],voiceId:who,onAudio});end();} // the sound can still come in after the answer
  catch(e){const m=message(e);end(m.startsWith('CANCELLED')?'':m.startsWith('MODEL_MISSING')?'Tải gói giọng đọc trước đã.':`Chưa đọc được: ${jobError(m,'tts')}`);}
 }
 function choose(v:Voice){giveUp();setBorn(null);const again=v.id===id&&speaking;setShown(v.id);if(again)quiet();else void hear(v.id,voiceSample(v.id,voices,jobs,version),6000);}
 /** Takes deleted recordings out of the draft that waits. */
 const unkeep=(gone:string[])=>{const left=kept.current.samples.filter(s=>!gone.includes(s.id));if(left.length<kept.current.samples.length)kept.current={...kept.current,samples:left,several:left.length>1,consent:false};};
 /** The recordings that go for good when `v` is saved: no other voice has them. */
 const losing=(v:Voice)=>{const old=voices.find(o=>o.id===v.id);return old?recordingsOf(old).filter(a=>!recordingsOf(v).includes(a)&&!voices.some(o=>o.id!==v.id&&recordingsOf(o).includes(a))):[];};
 const remove=()=>void run(async()=>{
  if(!voice||!await ask(`Xóa giọng “${voice.name}”? Bản ghi âm của giọng này cũng bị xóa khỏi Vang và không lấy lại được. Những bản đọc đã tạo vẫn còn.`))return;
  giveUp();quiet();await call('delete_voice',{id});unkeep(recordingsOf(voice));setShown(chosen===id?DEFAULT_VOICE:chosen);await refresh();onSaved(`Đã xóa giọng ${voice.name}.`);stage.current?.querySelector<HTMLElement>('.sound')?.focus();});
 // The two halves of the page replace each other: the focus goes to the heading of the one that came, and back to the card it left from.
 const was=useRef(!!draft);useLayoutEffect(()=>{if(was.current===!!draft)return;was.current=!!draft;if(draft){giveUp();quiet();}if(document.activeElement===document.body||!document.activeElement)document.querySelector<HTMLElement>(draft?'#maker-title':'.voice-new')?.focus();scrollTo(0,0);},[!draft]);
 /** The voice's recordings on the making page: more of them, or the same ones again, make it better. */
 const improve=()=>void run(async()=>{const samples=await Promise.all(recordingsOf(voice!).map(a=>call<Asset>('get_asset',{id:a})));setDraft({id,name:voice!.name,samples,several:true,consent:true});});
 const stopFit=async(v:string)=>{const fit=fitOf(jobs,v);if(running(fit)){await call('cancel_job',{id:fit!.id}).catch(()=>{});await refresh();}};
 const saved=async(v:Voice)=>{if(draft?.id){const making=running(fitOf(await call<Job[]>('list_jobs'),v.id));unkeep(losing(v));setDraft(null);onSaved(making?`Đang nâng cấp giọng ${v.name}.`:`Đã lưu giọng ${v.name}.`);requestAnimationFrame(()=>stage.current?.querySelector<HTMLElement>('.sound')?.focus());return;}kept.current=NEW_VOICE;setDraft(null);setShown(v.id);setBorn(v.id);onSaved(`Đã thêm giọng ${v.name}.`);requestAnimationFrame(()=>stage.current?.querySelector<HTMLElement>('.sound')?.focus());if(ready)void tryOut(v.id,INTRO);};
 return <div className={`voices${draft?' is-making':''}`}>
  <section ref={stage} className="voice-stage" aria-label={draft?'Hình của giọng mới':'Giọng đang xem'}>
   <button type="button" className="stage-figure" tabIndex={-1} aria-hidden="true" onMouseDown={e=>e.preventDefault()} disabled={draft?!clean:!sound} onClick={()=>{if(draft)void hear(CLEAN,{kind:'clean',path:String(clean!.result!.path)},60000);else listen();}}>
    <VoiceFigure rings={figure} ready={draft?!!clean:true} working={making||comparing||!!lead&&jobs.some(j=>isPreview(j,lead.id)&&running(j))} level={mic?fromMic:draft?playing?level:null:speaking?level:null} className={born===id&&!draft?'is-born':''}/></button>
   {draft?<div className={`stage-words${shownName.length>28?' stage-long':''}`}><strong className="stage-name" aria-hidden="true">{shownName}</strong><p className="hint">Mỗi cái tên có một hình riêng. Bạn gõ tên, hình đổi theo.</p></div>
   :<><div className={`stage-words${shownName.length>28?' stage-long':''}`}>{own&&voice?<OwnName key={voice.id} name={voice.name} onRename={name=>void run(async()=>{await call('save_voice',{voice:{...voice,name}});await refresh();})}/>:<h2 className="stage-name">{shownName}</h2>}
     <p className="stage-about">{voice?voiceAbout(voice):''}{id===chosen&&<span><Check size={14}/>Dùng cho bài mới</span>}{own&&<button type="button" className="quiet" disabled={busy} onClick={()=>void run(async()=>{if(await saveVoice(voice!))onSaved('Tệp này có bản ghi âm giọng thật. Chỉ đưa cho người bạn tin.');})}><Download size={14}/>Lưu ra tệp</button>}</p></div>
    <div className="stage-actions"><ReasonButton className="sound" blocked={sound?null:'Giọng này chưa có mẫu để nghe'} onClick={listen}>{speaking?<Square size={17} fill="currentColor"/>:<Play size={18} fill="currentColor"/>}{speaking?'Dừng':'Nghe'}</ReasonButton>
     {voice&&uses.map((u,i)=><button key={u.label} type="button" className={i?'quiet':'primary'} disabled={busy} onClick={()=>u.run(id)}>{!i&&<BookOpenText size={16}/>}{u.label}</button>)}
     {own&&<IconButton icon={Trash2} label={`Xóa giọng ${voice!.name}`} disabled={busy} onClick={remove}/>}</div>
    {own&&voice&&<Fitted voice={voice} job={fitOf(jobs,id)} blocked={ready?null:missing} busy={busy} onImprove={improve} onCancel={()=>void run(()=>stopFit(id))}/>}
    {voice&&<Trial blocked={ready?null:missing} making={making} speaking={playing===TRIAL} trouble={trouble} onTry={text=>void tryOut(id,text)} onQuiet={quiet} onStop={giveUp}/>}</>}
  </section>
  {draft?<Maker {...shared} sample={lead} match={match} comparing={comparing} checking={checking} draft={draft} setDraft={setDraft} onPickSample={onPickSample} onMic={onMic} mayLose={async v=>{const n=losing(v).length;return !n||await ask(`Bỏ ${n} bản thu khỏi giọng “${v.name}”? Bản ghi âm đó cũng bị xóa khỏi Vang và không lấy lại được, trừ khi một dự án hay bản chép lời còn dùng.`);}} onSaved={saved} onBack={()=>void mayDrop(draft,voices,ask).then(yes=>{if(!yes)return;quiet();if(!draft.id)kept.current=draft;setDraft(null);})}/>
  :<section className="voice-library" aria-labelledby="voices-title"><div className="voices-head"><h1 id="voices-title" className="page-title">Giọng</h1>{desktop&&<button type="button" className="quiet" disabled={busy} onClick={onOpenVoice}><FolderOpen size={16}/>Mở tệp giọng</button>}</div>{pack}
   {desktop||voices.length?<Library voices={voices} current={id} playing={playing===TRIAL?id:playing} onPick={choose} onNew={()=>setDraft(kept.current)}/>:<p className="hint">Các giọng chỉ có trong bản cài trên Windows.</p>}</section>}
 </div>;
}
/** The name of one of your own voices, which a press turns into a field: Enter or leaving it keeps the new name, Escape and an empty one the old. */
function OwnName({name,onRename}:{name:string;onRename:(name:string)=>void}){
 const [text,setText]=useState<string|null>(null),pencil=useRef<HTMLButtonElement>(null);
 const close=(keep:boolean)=>{const next=text?.trim();setText(null);if(keep&&next&&next!==name)onRename(next);requestAnimationFrame(()=>{if(document.activeElement===document.body)pencil.current?.focus();});};
 return text===null?<div className="stage-own"><h2 className="stage-name" title={name}>{name}</h2><button ref={pencil} type="button" className="icon-button" aria-label={`Đổi tên giọng ${name}`} title="Đổi tên" onClick={()=>setText(name)}><Pencil size={17}/></button></div>
  :<input className="stage-rename" autoFocus aria-label="Tên mới của giọng" maxLength={170} value={text} onFocus={e=>e.currentTarget.select()} onChange={e=>setText(e.target.value)} onBlur={()=>close(true)} onKeyDown={e=>{if(e.nativeEvent.isComposing)return;if(e.key==='Enter')e.currentTarget.blur();else if(e.key==='Escape'){e.preventDefault();close(false);}}}/>;
}
/** How one of your own voices was made, and the way to make it better. */
function Fitted({voice,job,blocked,busy,onImprove,onCancel}:{voice:Voice;job?:Job;blocked:string|null;busy:boolean;onImprove:()=>void;onCancel:()=>void}){
 const all=recordingsOf(voice),made=voice.fitted,used=made?.recordings.filter(r=>r.used).length??0,out=Object.entries(LEFT_OUT).flatMap(([why,word])=>{const n=made?.recordings.filter(r=>r.why===why).length;return n?`${n} bản ${word}`:[];}).join(', '),at=running(job),percent=Math.round((job?.progress??0)*100),box=useRef<HTMLDivElement>(null),held=useRef(false);
 // The cancel button goes with the job; whoever stood on it goes on from the button that takes its place.
 useEffect(()=>{if(at||busy||!held.current)return;held.current=false;if(document.activeElement===document.body||!document.activeElement)box.current?.querySelector('button')?.focus();},[at,busy]);
 return <div className="voice-fit" ref={box}><p className="hint" role="status">{at?job!.status==='queued'?'Đang chờ đến lượt nâng cấp giọng.':'Đang nâng cấp giọng. Bài đọc mới bằng giọng này chờ xong rồi mới tạo.':job?.status==='failed'?<span className="is-problem">Chưa nâng cấp được: {jobError(job.error??'','voice_fit')} {FIT_ENDED}</span>:voice.fit_due?'Có gói giọng đọc thì Vang làm giọng từ bản thu của bạn.':made&&all.every(a=>made.recordings.some(r=>r.id===a))?`Làm từ ${used} bản thu${out&&`, bỏ ${out}`}.`:job?.status==='cancelled'?`Đã hủy nâng cấp. ${FIT_ENDED}`:all.length>1?`Giọng này mới dùng ${made?used:1} trong ${all.length} bản thu.`:'Có thêm bản thu của người này thì giọng giống hơn.'}</p>
  {at?<><progress max={100} value={percent} aria-label="Nâng cấp giọng"/><button type="button" className="quiet" onFocus={()=>{held.current=true;}} onBlur={e=>{if(e.relatedTarget)held.current=false;}} onClick={onCancel}>Hủy</button></>:<ReasonButton className="quiet" blocked={blocked} disabled={busy} onClick={onImprove}><Plus size={16}/>Nâng cấp giọng</ReasonButton>}</div>;
}
/** A sentence of the user's own, read by the voice on stage. */
function Trial({blocked,making,speaking,trouble,onTry,onQuiet,onStop}:{blocked:string|null;making:boolean;speaking:boolean;trouble:string;onTry:(text:string)=>void;onQuiet:()=>void;onStop:()=>void}){
 const [text,setText]=useState(sentence),[asked,setAsked]=useState(''),field=useId(),said=text.trim(),stops=speaking&&asked===said; // a changed sentence is read, not only stopped
 return <form className="trial" onSubmit={e=>{e.preventDefault();if(making&&(e.nativeEvent as SubmitEvent).submitter)onStop();else if(stops)onQuiet();else if(!blocked&&!(making&&asked===said)&&hasWords(said)){setAsked(said);onTry(said);}}}>
  <label htmlFor={field}>Cho giọng này đọc thử câu của bạn</label>
  <div><textarea id={field} rows={2} maxLength={TRIAL_MAX} value={text} onChange={e=>{sentence=e.target.value;setText(e.target.value);}} onKeyDown={e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.nativeEvent.isComposing){e.preventDefault();e.currentTarget.form!.requestSubmit();}}}/>
   {/* One button all along, so the focus stays on it. */}<ReasonButton type="submit" className="outlined" blocked={making?null:blocked??(hasWords(said)?null:'Gõ một câu trước đã')}>{making?<LoaderCircle className="spin" size={16}/>:stops?<Square size={15}/>:<Play size={16}/>}{making?'Đang đọc thử… Bỏ':stops?'Dừng':'Đọc thử'}</ReasonButton></div>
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
function Maker({voices,jobs,ready,pack,busy,playing,hear,quiet,run,refresh,sample,match,comparing,checking,draft,setDraft,onPickSample,onMic,mayLose,onSaved,onBack}:Shared&{sample:Asset|null;match:Match|null;comparing:boolean;checking:boolean;draft:VoiceDraft;setDraft:React.Dispatch<React.SetStateAction<VoiceDraft|null>>;onPickSample:()=>void;onMic:(level:number|null)=>void;/** Asks before saving deletes recordings; false when they are to stay. */mayLose:(v:Voice)=>Promise<boolean>;onSaved:(v:Voice)=>Promise<void>;onBack:()=>void}){
 const {samples,several,name,consent}=draft,change=(patch:Partial<VoiceDraft>)=>setDraft(d=>d&&{...d,...patch}),field=useId(),sources=useRef<HTMLDivElement>(null),agree=useRef<HTMLInputElement>(null),full=samples.length===RECORDINGS;
 const job=sample?jobs.find(j=>isPreview(j,sample.id)):undefined,clean=job?.status==='succeeded'&&job.result?.path?String(job.result.path):null,on=playing===CLEAN||!several&&!!sample&&playing===sample.id,[bars,setBars]=useState<number[]>([]),[trouble,setTrouble]=useState(''),warning=several?'':aloneText(match);
 const broken=job?.status==='failed'?jobError(job.error??'','clone_preview'):job?.status==='cancelled'||job?.status==='interrupted'?'Việc làm sạch mẫu đã dừng giữa chừng.':'',unusable=/^(ASSET_NOT_FOUND|SAMPLE_UNREADABLE|INVALID_AUDIO|INPUT_MISSING|WORKER_ERROR: LibsndfileError)/.test(job?.status==='failed'?job.error??'':''),seconds=clean?Number(job?.result?.duration_ms??0)/1000:0;
 const prepare=useCallback(async(a:Asset,again:boolean,still:()=>boolean)=>{
  setTrouble('');
  try{const old=(await call<Job[]>('list_jobs')).find(j=>isPreview(j,a.id));if(!still()||old&&(running(old)||old.status==='succeeded'||old.status==='failed'&&!again))return;await call('enqueue_job',{kind:'clone_preview',projectId:null,payload:{asset_id:a.id,name:a.name,version}});await refresh();}
  catch(e){if(still())setTrouble(message(e));}
 },[refresh]);
 useEffect(()=>{if(!sample||!ready||checking)return;let here=true;void prepare(sample,false,()=>here);return()=>{here=false;};},[sample?.id,ready,checking]);
 useEffect(()=>{setBars([]);if(!clean)return;let here=true;void takePeaks(clean).then(b=>{if(here)setBars(b);},()=>{});return()=>{here=false;};},[clean]);
 const old=draft.id?voices.find(v=>v.id===draft.id):undefined,same=(v:Voice)=>!!old&&recordingsOf(old).sort().join()===recordingsOf(v).sort().join(),lacks=!sample?'chọn hoặc thu một mẫu giọng':old?.fitted&&samples.length<2&&recordingsOf(old).length<2&&old.reference_asset_id===sample.id?'thêm một bản thu khác của người này':several&&match?.recordings.some(r=>r.error)?'bỏ bản thu không đọc được':unusable?'chọn một tệp khác':!name.trim()?'đặt tên cho giọng':!consent?'xác nhận bạn có quyền dùng giọng này':null;
 const add=()=>void run(async()=>{const {more_asset_ids:_,...kept}:Partial<Voice>=old??{},voice:Voice={id:uid(),kind:'reference',engine_voice_id:null,...kept,name:name.trim(),reference_asset_id:sample!.id,...samples.length>1&&{more_asset_ids:samples.filter(s=>s!==sample).map(s=>s.id)},consent:true};if(!await mayLose(voice))return;quiet();
  // Recordings that changed have the voice made without asking (`save_voice_to_make`); the same ones only this button makes again.
  await call('save_voice',{voice});if(ready&&same(voice))await call('enqueue_job',{kind:'voice_fit',projectId:null,payload:{voice_id:voice.id,name:voice.name}});await refresh();await onSaved(voice);});
 const toSources=()=>requestAnimationFrame(()=>sources.current?.querySelector('button')?.focus());
 const drop=(a:Asset)=>{quiet();const left=samples.filter(s=>s!==a);change({samples:left,several:left.length>1});toSources();};
 useEffect(()=>{if(full&&(document.activeElement===document.body||!document.activeElement))agree.current?.focus();},[full]); // the last one takes the buttons that added it away
 const source=!full&&<div className="voice-source" ref={sources}><button type="button" className={sample?'outlined':'primary'} disabled={!desktop||busy} onClick={onPickSample}><Upload size={16}/>{several?'Thêm tệp':sample?'Chọn tệp khác':'Chọn tệp có sẵn'}</button><RecordVoice onStart={quiet} onLevel={onMic} onUse={a=>setDraft(d=>d&&withSamples(d,[a]))}/>
  {sample&&!several&&<button type="button" className="quiet" onClick={()=>{change({several:true});toSources();}}><Plus size={16}/>Thêm bản thu</button>}</div>;
 return <section className="voice-maker" aria-labelledby="maker-title"><button type="button" className="quiet back" onClick={onBack}><ArrowLeft size={16}/>Tất cả giọng</button><h1 id="maker-title" className="page-title" tabIndex={-1}>{old?'Nâng cấp giọng':'Tạo giọng'}</h1>{pack}
  <div className={`sample${sample?'':' is-empty'}`}><h2>Mẫu giọng</h2>
   {sample?<><div className="sample-row"><IconButton icon={on?Square:Play} label={on?'Dừng mẫu':clean?'Nghe mẫu đã làm sạch':'Nghe tệp gốc'} onClick={()=>on?quiet():void(clean?hear(CLEAN,{kind:'clean',path:clean},60000):hear(sample.id,{kind:'recording',assetId:sample.id},60000))}/>
     <div><strong title={sample.name}>{sample.name}</strong><p role="status">{running(job)?job!.status==='queued'?'Đang chờ đến lượt làm sạch…':'Đang lọc ồn và chọn đoạn rõ nhất…':clean?`Đã làm sạch · ${seconds.toLocaleString('vi-VN',{maximumFractionDigits:1})} giây dùng làm mẫu`:broken?'':!ready?'Mẫu được làm sạch khi có gói giọng đọc.':checking&&!several?'Đang chờ đến lượt làm sạch…':''}</p><p role="status" className="is-problem">{warning}</p></div>
     {bars.length>0&&<div className="waveform fit" aria-hidden="true">{bars.map((v,i)=><i key={i} style={{height:`${Math.max(4,v*92)}%`}}/>)}</div>}</div>
    {(broken||trouble)&&<p role="alert" className="is-problem"><TriangleAlert size={16}/><span>{broken||trouble}</span>{!unusable&&<button type="button" className="quiet" onClick={()=>void prepare(sample,true,()=>true)}><RotateCcw size={14}/>Thử lại</button>}</p>}</>
   :<p>Thả tệp vào cửa sổ này, hoặc chọn một cách bên dưới. Nhận MP3, M4A, WAV, video và hầu hết tệp ghi âm.</p>}
   {several&&<Recordings refs={samples} made={old?.fitted?.recordings} match={match} comparing={comparing} playing={playing} onPlay={a=>void hear(a.id,{kind:'recording',assetId:a.id},60000)} onRemove={drop}/>}
   {source}<p className="hint">{several?`Các bản thu phải của cùng một người, tối đa ${RECORDINGS} bản. Vang làm giọng từ tất cả và tự bỏ bản nào nghe khác.`:'Mẫu nên rõ, chỉ một người nói, ít nhạc nền và tiếng ồn. Vang tự chọn 8 giây to và liền mạch nhất rồi lọc ồn.'}</p></div>
  <div className="maker-name"><label htmlFor={field}>Tên giọng</label><input id={field} maxLength={170} placeholder="Ví dụ: Giọng kể của tôi" value={name} onChange={e=>change({name:e.target.value})}/></div>
  <label className="check consent"><input ref={agree} type="checkbox" checked={consent} onChange={e=>change({consent:e.target.checked})}/><span>{several?'Tôi có quyền dùng giọng trong các bản thu này.':'Tôi có quyền dùng giọng trong mẫu này.'}</span></label>
  <div className="maker-end"><ReasonButton className="primary" blocked={comparing?'Đang so các bản thu…':checking?'Đang kiểm tra bản thu…':lacks&&`Hãy ${lacks}`} disabled={busy||!desktop} onClick={add}><Check size={16}/>{old?'Nâng cấp giọng':'Thêm giọng'}</ReasonButton><p className="hint">{lacks?`Hãy ${lacks}.`:old?'Trong lúc nâng cấp, bạn vẫn dùng được giọng này.':'Xong rồi. Vang sẽ đọc thử ngay bằng giọng này.'}</p></div>
 </section>;
}
