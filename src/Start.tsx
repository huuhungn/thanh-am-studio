import {useDeferredValue,useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {Download,Play,RefreshCw} from 'lucide-react';
import {castLines,hasWords,jsonEqual,scriptChunks} from './domain';
import {JobProgress} from './ModelCards';
import {formatBytes,modelSize} from './models';
import {backdropRings,VoiceFigure} from './figure';
import {nest} from './mark';
import {ReasonButton} from './ui';
import type {Job,ProjectSummary} from './types';
const DRAFT='thanh-am-draft'; // the app's first name on purpose: a renamed key would lose the user's draft
const readDraft=()=>{try{return localStorage.getItem(DRAFT)??'';}catch{return '';}};
const keepDraft=(text:string)=>{try{if(text)localStorage.setItem(DRAFT,text);else localStorage.removeItem(DRAFT);}catch{/* the draft just does not outlive the window */}};
/** The first page: one box to put words in, and one button that reads them. What is typed is kept until it is read. `action` is what that button does on this machine now. */
export function Start({voice,level,rail,hotkey,action,demo,busy,recent,onRead,onFile,onTranscribe,onDemo,onOpen}:{/** Who will read, drawn behind the page; null while there are no voices. */voice:string|null;/** How loud that voice is now, while it speaks. */level:(()=>number)|null;/** Choosing who reads. */rail:React.ReactNode;/** The key that reads any selected text, '' when there is none. */hotkey:string;action:string;demo:string;busy:boolean;recent:ProjectSummary[];onRead:(chunks:ReturnType<typeof scriptChunks>)=>Promise<void>;onFile:()=>void;onTranscribe:()=>void;onDemo:()=>void;onOpen:(id:string,byKey:boolean)=>void}){
 const [text,setText]=useState(readDraft),[touched,setTouched]=useState(false),[cast,setCast]=useState<boolean|null>(null),box=useRef<HTMLTextAreaElement>(null),later=useDeferredValue(text);
 const split=useMemo(()=>{const plain=scriptChunks(later,{cast:false}),parts=scriptChunks(later,{dash:true,cast:true});return {plain,parts,differs:!jsonEqual(plain,parts),auto:castLines(later)};},[later]);
 const asCast=split.differs&&(cast??split.auto),chunks=asCast?split.parts:split.plain,speakers=new Set(chunks.map(c=>c.speaker)).size;
 useEffect(()=>{keepDraft(text);},[text]);
 // Text pasted anywhere on this page lands in the box. Not while an input method composes, and only two words or more: Vietnamese keyboards type a letter with its mark by pasting it.
 useEffect(()=>{let composing=false;const compose=(e:Event)=>{composing=e.type==='compositionstart';},paste=(e:ClipboardEvent)=>{const t=(e.clipboardData?.getData('text/plain')??'').replace(/\r\n?/g,'\n'),el=e.target instanceof Element?e.target:document.body;if(composing||t.trim().split(/\s+/u).length<2||el.closest('input,textarea,select,[contenteditable]')||document.querySelector('[aria-modal="true"]'))return;e.preventDefault();setText(was=>was.trim()?`${was}\n${t}`:t);box.current?.focus();};const ime=['compositionstart','compositionend','blur'];window.addEventListener('paste',paste);ime.forEach(n=>window.addEventListener(n,compose,true));return()=>{window.removeEventListener('paste',paste);ime.forEach(n=>window.removeEventListener(n,compose,true));};},[]);
 const read=()=>{const now=scriptChunks(text,{dash:asCast,cast:asCast});if(now.length&&!busy)void onRead(now).then(()=>keepDraft(''),()=>{});};
 const rings=useMemo(()=>voice?backdropRings(voice):nest([50,39,28,16.5],135),[voice]);
 return <section className="start"><VoiceFigure className="start-figure" flat rings={rings} level={level}/>
  <h2>Cho chữ<br/>vang lên</h2>
  <div className="composer"><textarea id="composer" ref={box} autoFocus aria-label="Nội dung cần đọc" placeholder="Dán hoặc gõ chữ vào đây" value={text} data-untouched={touched?undefined:''} onChange={e=>{setTouched(true);setText(e.target.value);}} onKeyDown={e=>{if((e.ctrlKey||e.metaKey)&&e.key==='Enter'&&!e.nativeEvent.isComposing){e.preventDefault();read();}}}/>
   <div className="composer-foot"><span className="hint" role="status">{chunks.length>1?`${chunks.length} đoạn${speakers>1?` · ${speakers} nhân vật`:''}`:''}</span><ReasonButton className="sound" blocked={hasWords(text)?null:'Dán hoặc gõ chữ trước đã'} disabled={busy} onClick={read}><Play size={18} fill="currentColor"/>{action}</ReasonButton></div></div>
  {rail}
  {split.differs&&<label className="check"><input type="checkbox" checked={asCast} onChange={e=>setCast(e.target.checked)}/>Đọc theo vai, không đọc tên ở đầu dòng</label>}
  <div className="start-links"><button className="link" onClick={onFile}>Mở tệp chữ</button><button className="link" onClick={onTranscribe}>Chép lời từ âm thanh</button><button className="link" disabled={busy} onClick={onDemo}>{demo}</button></div>
  {hotkey&&<p className="start-hotkey hint">Đang ở ứng dụng khác? Bôi đen chữ rồi bấm <kbd>{hotkey}</kbd> để nghe ngay.</p>}
  {recent.length>0&&<div className="recent"><h3>Gần đây</h3><div className="rows">{recent.map(p=><button key={p.id} className="row-open" aria-label={`Mở ${p.name}`} onClick={e=>onOpen(p.id,e.detail===0)}><strong>{p.name}</strong><small>{new Date(p.updated_at).toLocaleDateString('vi-VN')}</small></button>)}</div></div>}
 </section>;
}
/** A package this page cannot work without: what it is for, how big it is, and the button that gets it. `job` is its newest download; one that ended early is taken up again from where it stopped. */
export function NeedModel({id,model,want,then,job,busy,onGet}:{id?:string;model:string;want:string;then:string;job?:Job;busy:boolean;onGet:()=>void}){
 const bar=useRef<HTMLElement>(null),live=job&&(job.status==='queued'||job.status==='running'),broken=job&&['failed','cancelled','interrupted'].includes(job.status)?job:null,size=modelSize(model);
 // The bar goes away when the package is there: a focus still on it moves to the first thing the page can now do.
 useLayoutEffect(()=>{const b=bar.current!,page=b.closest('main');return()=>{if(b.contains(document.activeElement))requestAnimationFrame(()=>page?.querySelector<HTMLElement>('textarea,button:not(:disabled)')?.focus({preventScroll:true}));};},[]);
 return <section ref={bar} tabIndex={-1} className="need-model" aria-label={want}><div><strong>{live?`Đang tải ${want.toLowerCase()}`:broken?'Tải chưa xong':want}</strong><p id={id}>{live?`${then} khi tải xong. Cứ làm việc khác trong lúc chờ.`:broken?'Bấm để tải tiếp phần còn lại.':`Tải một lần${size?`, ${formatBytes(size)}`:''}. Sau đó dùng không cần mạng.`}</p>{live&&<JobProgress job={job}/>}</div>
  {!live&&<button className="primary" disabled={busy} onClick={()=>{bar.current?.focus({preventScroll:true});onGet();}}>{broken?<><RefreshCw size={16}/>Tải tiếp</>:<><Download size={16}/>Tải{size?` (${formatBytes(size)})`:''}</>}</button>}</section>;
}
