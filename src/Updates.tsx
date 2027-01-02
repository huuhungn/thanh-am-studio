import {useCallback,useEffect,useRef,useState} from 'react';
import type {ReactNode} from 'react';
import {Download,RefreshCw,X} from 'lucide-react';
import {listen} from '@tauri-apps/api/event';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {call,desktop} from './bridge';
import {CHANGELOG,changesSince,compareVersions} from './changelog';
import type {ChangelogEntry} from './changelog';
import {formatBytes} from './models';
import {ReasonButton} from './ui';

interface Release {version:string;notes:string|null;metered?:boolean;size?:number|null}
/** `available`: found but not downloading, because the connection is billed by volume, the user stopped it, or the download was cut off. */
interface UpdateState {phase:'idle'|'checking'|'available'|'downloading'|'ready'|'failed';version?:string;notes?:string|null;done?:number;total?:number|null;why?:'metered'|'stopped'|'cut';title?:string;error?:string}
/** `newer`: the version that check found. */
export interface LastCheck {at:number;ok:boolean;newer?:string}
interface Trouble {title:string;error:string}
// The keys keep the prefix of the app's first name: a renamed key would lose the user's choice and the last version seen.
const AUTO_KEY='thanh-am-auto-update',SEEN_KEY='thanh-am-seen-version',CHECKED_KEY='vang-last-check',CHECK_EVERY_MS=12*3600e3;
/** After a failed automatic check: 1 min, 5 min, 25 min… up to the usual 12 h. */
export const retryAfter=(failures:number)=>Math.min(CHECK_EVERY_MS,60e3*5**(failures-1));
const pref=(key:string)=>{try{return localStorage.getItem(key);}catch{return null;}};
const setPref=(key:string,value:string)=>{try{localStorage.setItem(key,value);}catch{/* the preference just does not persist */}};
// A package that fails its check is as bad a minute later: no early retry of a download this large.
const BAD_PACKAGE=/signature|signed for/i;
// Plugin errors are English; the common ones get a plain message (an offline check also ends in "Could not fetch a valid release JSON").
const message=(e:unknown)=>{const text=String(e instanceof Error?e.message:e);return /error sending request|connect|dns|timed? ?out|valid release JSON|response body|status: \d/i.test(text)?'Không kết nối được với GitHub. Kiểm tra mạng rồi thử lại.':BAD_PACKAGE.test(text)?'Bản tải về không khớp chữ ký nên đã bị bỏ, không cài.':/os error 112/.test(text)?'Ổ đĩa không đủ chỗ cho bản mới. Dọn bớt rồi thử lại.':/RUNTIME_DAMAGED/.test(text)?'Một số tệp của Vang trên máy bị hỏng nên cần bản cài đầy đủ. Bấm Kiểm tra ngay để tải bản đó.':/os error [23]\b|NO_UPDATE/.test(text)?'Tệp cài đặt không còn trên máy. Vào Cài đặt để tải lại.':`Vang gặp lỗi lạ. Thử lại, hoặc tải bộ cài từ trang phát hành trên GitHub. Chi tiết: ${text}`;};

/** Update feed state: an automatic check shortly after start and every 12 h (unless turned off; sooner after a failure or when the
 * connection is back), a background download of a newer release, and the changes since the version the user last saw. */
export function useUpdates(current:string){
 const [state,setState]=useState<UpdateState>({phase:'idle'}),[auto,setAutoState]=useState(()=>pref(AUTO_KEY)!=='0'),stateRef=useRef(state);stateRef.current=state;
 const [last,setLast]=useState<LastCheck|null>(()=>{try{return JSON.parse(pref(CHECKED_KEY)??'null');}catch{return null;}}),busy=useRef(false),held=useRef(''),lastRef=useRef(last);lastRef.current=last;
 // Whoever started a check, its end sets the time of the next automatic one; `failures` in a row bring that closer.
 const failures=useRef(0),planNext=useRef(()=>{});
 // Kept apart from the feed state, which the next check replaces: it stays until the user closes it.
 const [trouble,setTrouble]=useState<Trouble|null>(null);
 const [whatsNew,setWhatsNew]=useState<ChangelogEntry[]|null>(null);
 /** Looks for a newer version and downloads it. It rejects when either fails; only a check the user asked for also shows the failure.
  * A version already waiting stays ready meanwhile, and an even newer one takes its place, so one install is enough. */
 const check=useCallback(async(manual=false,download=false)=>{
  if(busy.current)return;busy.current=true;let failed=0;
  const before=stateRef.current,kept=before.phase==='ready'?before:null,quiet=!!kept||!manual&&(before.phase==='available'||before.phase==='failed');let reached=false;
  const checked=(ok:boolean,newer?:string)=>{const now={at:Date.now(),ok,newer};setLast(now);setPref(CHECKED_KEY,JSON.stringify(now));};
  if(!quiet)setState({...before,phase:'checking'});
  try{const found=await call<Release|null>('update_check');
   reached=true;checked(true,found?.version);
   if(!found){setState({phase:'idle'});return;}
   if(kept?.version===found.version)return;
   const about={version:found.version,notes:found.notes,total:found.size};
   if(!download&&(found.metered||!manual&&held.current===found.version)){if(!kept)setState({...about,phase:'available',why:found.metered?'metered':'stopped'});return;}
   held.current='';if(!kept)setState({...about,phase:'downloading',done:0});
   await call('update_download');setState({...about,phase:'ready'});
   // Behind the icon beside the clock nobody sees the banner, and Vang may stay there for weeks.
   if(desktop)void getCurrentWindow().isVisible().then(seen=>seen?undefined:call('plugin:notification|notify',{options:{title:`Vang ${found.version} đã tải xong`,body:'Mở Vang để cài bản mới.'}})).catch(()=>{});
  }catch(e){
   failed=BAD_PACKAGE.test(String(e))||String(e).includes('UPDATE_STOPPED')?0:failures.current+1;
   if(String(e).includes('UPDATE_STOPPED')){held.current=stateRef.current.version??'';setState(s=>({...s,phase:'available',why:'stopped'}));return;}
   if(!reached)checked(false,lastRef.current?.newer);
   if(!kept)setState(s=>manual?{...s,phase:'failed',title:reached?'Không tải được bản mới':'Không kiểm tra được bản mới',error:message(e)}
    :reached?{...s,phase:'available',why:'cut',error:BAD_PACKAGE.test(String(e))||/os error 112/.test(String(e))?message(e):undefined}:quiet?s:{phase:'idle'});
   throw e;
  }finally{busy.current=false;failures.current=failed;planNext.current();}
 },[]);
 useEffect(()=>{if(!desktop)return;let off:(()=>void)|undefined,gone=false;void listen<{downloaded:number;total:number|null}>('update-progress',e=>setState(s=>s.phase==='downloading'?{...s,done:e.payload.downloaded,total:e.payload.total}:s)).then(u=>{if(gone)u();else off=u;});return()=>{gone=true;off?.();};},[]);
 useEffect(()=>{if(!auto)return;let timer=0,due=0;
  const next=(ms:number)=>{clearTimeout(timer);due=Date.now()+ms;timer=window.setTimeout(()=>void check().catch(()=>{}),ms);};
  planNext.current=()=>next(failures.current?retryAfter(failures.current):CHECK_EVERY_MS);
  // The network is back, or the PC slept past the time of the next check (timers stand still meanwhile).
  const online=()=>{if(failures.current)next(3000);},focus=()=>{if(Date.now()>due)next(3000);};
  next(3000);window.addEventListener('online',online);window.addEventListener('focus',focus);
  return()=>{planNext.current=()=>{};clearTimeout(timer);window.removeEventListener('online',online);window.removeEventListener('focus',focus);};
 },[auto,check]);
 // The installer runs after the app exits, so a failed install only shows on the next start, as a version older than the one it installed.
 useEffect(()=>{void call<string|null>('update_last_install').then(target=>{if(target&&compareVersions(current,target)<0)setTrouble({title:`Chưa cài được bản ${target}`,error:'Trình cài đặt bị dừng hoặc gặp lỗi; Vang vẫn ở bản cũ và sẽ tải lại bản mới ở lần kiểm tra sau. Có thể tải bộ cài từ trang phát hành trên GitHub.'});}).catch(()=>{});},[current]);
 // 1.0.10 and older did not store the seen version; their theme key marks an earlier install, so this one's changes still show.
 useEffect(()=>{const seen=pref(SEEN_KEY)??(pref('thanh-am-theme')?CHANGELOG.find(e=>compareVersions(e.version,current)<0)?.version??null:null);if(seen&&compareVersions(current,seen)>0){const list=changesSince(seen,current);if(list.length)setWhatsNew(list);}if(!seen||compareVersions(current,seen)>0)setPref(SEEN_KEY,current);},[current]);
 const setAuto=(on:boolean)=>{setAutoState(on);setPref(AUTO_KEY,on?'1':'0');};
 // A failed install (say the kept installer was quarantined) leaves the ready state, so the next check downloads it again.
 const install=(restart:boolean)=>call('update_install',{restart}).catch(e=>{setTrouble({title:'Không chạy được trình cài đặt',error:message(e)});setState(s=>({...s,phase:'available',why:'cut',error:'Trình cài đặt chưa chạy được.'}));});
 const stop=()=>void call('update_stop').catch(()=>{});
 return {state,last,trouble,auto,setAuto,check,stop,install,whatsNew,setWhatsNew,dismiss:()=>{setTrouble(null);setState(s=>s.phase!=='failed'?s:s.version?{...s,phase:'available',why:'cut'}:{phase:'idle'});}};
}

/** The release notes of a downloaded update that is newer than the bundled changelog, as one entry. */
export const feedEntry=(s:UpdateState):ChangelogEntry=>({version:s.version??'',date:'',changes:(s.notes??'').split('\n').map(l=>l.replace(/^[-•*]\s*/,'').trim()).filter(Boolean)});

/** What the bar of a version says; App says it aloud. */
export const updateLine=(s:UpdateState)=>s.phase==='ready'?`Bản ${s.version} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`:s.phase==='available'&&s.why==='metered'?`Có bản ${s.version}${s.total?` (${formatBytes(s.total)})`:''}. Mạng đang dùng tính theo dung lượng nên Vang chưa tự tải.`:null;
/** Only what needs an answer: a download runs quietly, its progress is in Settings. */
export function UpdateBanner({state,trouble,onInstall,onDownload,onShowChanges,onDismiss,onLater}:{state:UpdateState;trouble:Trouble|null;onInstall:()=>void;onDownload:()=>void;onShowChanges:()=>void;onDismiss:()=>void;onLater:()=>void}){
 const bad=trouble??(state.phase==='failed'?state:null);
 if(bad)return <div className="alert error" role="alert"><div><strong>{bad.title}</strong><p>{bad.error}</p></div><button type="button" className="icon-button" aria-label="Đóng lỗi cập nhật" title="Đóng lỗi cập nhật" onClick={onDismiss}><X size={17}/></button></div>;
 const later=<button type="button" className="icon-button" aria-label="Để sau" title="Để sau" onClick={onLater}><X size={17}/></button>;
 if(state.phase==='available'&&state.why==='metered')return <div className="alert update" role="status" aria-live="off"><Download size={18}/><span>{updateLine(state)}</span><button className="quiet" onClick={onShowChanges}>Có gì mới</button><button className="primary" onClick={onDownload}>Tải về</button>{later}</div>;
 if(state.phase==='ready')return <div className="alert update" role="status" aria-live="off"><Download size={18}/><span>{updateLine(state)}</span><button className="quiet" onClick={onShowChanges}>Có gì mới</button><button className="primary" onClick={onInstall}>Cài ngay và mở lại</button>{later}</div>;
 return null;
}

// Escape closes a dialog wherever focus is, also after a click on its text moved focus to the page; `active` is false while it is
// closed or covered. The listener stays put across renders: one re-added while an Escape is being dispatched would miss that key.
export function useEscape(close:()=>void,active=true){const latest=useRef(close);latest.current=close;useEffect(()=>{if(!active)return;const key=(e:KeyboardEvent)=>{if(e.key==='Escape'&&!e.isComposing)latest.current();};window.addEventListener('keydown',key);return()=>window.removeEventListener('keydown',key);},[active]);}

// Open modals, newest last. Which siblings are inert is derived from this list on every change, so dialogs closing in any order, or
// all at once, can never leave the page inert; only the newest dialog stays interactive.
const openModals:HTMLElement[]=[];
// A real modal for the dialog inside it: the rest of the page goes inert, Tab wraps instead of leaving, and focus goes back to what
// opened it (or to <main> when that is gone). The opener is read while rendering because autoFocus has moved focus by the time effects
// run. Focus return runs in a passive effect cleanup, after React has removed the node, so `isConnected` tells a real close from the
// extra mount-unmount-mount of StrictMode, which must not steal focus from the dialog.
export function Modal({children}:{children:ReactNode}){
 const box=useRef<HTMLDivElement>(null),[opener]=useState(()=>document.activeElement);
 useEffect(()=>{
  const el=box.current!,parent=el.parentElement!;
  const sync=()=>{const top=openModals.at(-1);for(const e of parent.children)if(e instanceof HTMLElement&&e.ariaLive!=='polite')e.inert=!!top&&e!==top;}; // not the region that says the notices: it is heard over a dialog
  openModals.push(el);sync();
  const wrap=(ev:KeyboardEvent)=>{
   const items=[...el.querySelectorAll<HTMLElement>('button,input,select,textarea,a[href],[tabindex]')].filter(e=>!e.hasAttribute('disabled')&&e.tabIndex>=0);
   const first=items[0],last=items.at(-1),now=document.activeElement;
   if(ev.key!=='Tab'||!first||!last)return;
   if(now===(ev.shiftKey?first:last)||!el.contains(now)){ev.preventDefault();(ev.shiftKey?last:first).focus();}
  };
  el.addEventListener('keydown',wrap);
  return()=>{
   el.removeEventListener('keydown',wrap);const i=openModals.indexOf(el);if(i>=0)openModals.splice(i,1);sync();
   if(el.isConnected)return;
   if(opener instanceof HTMLElement&&opener!==document.body&&opener.isConnected)opener.focus();
   else if(!openModals.length){const main=document.querySelector<HTMLElement>('main');if(main){main.tabIndex=-1;main.focus();}}
  };
 },[opener]);
 return <div className="modal-backdrop" ref={box}>{children}</div>;
}

export function WhatsNew({entries,onClose}:{entries:ChangelogEntry[];onClose:()=>void}){
 useEscape(onClose);
 return <Modal><section className="modal whats-new" role="dialog" aria-modal="true" aria-labelledby="whats-new-title"><div className="panel-toolbar"><h3 id="whats-new-title">Có gì mới</h3><button type="button" className="icon-button" aria-label="Đóng Có gì mới" title="Đóng Có gì mới" autoFocus onClick={onClose}><X size={17}/></button></div>
  {entries.map(e=><article key={e.version}><h4>Bản {e.version}{e.date&&<span>{e.date.split('-').reverse().join('/')}</span>}</h4><ul>{e.changes.map(c=><li key={c}>{c}</li>)}</ul></article>)}
  <button className="primary" onClick={onClose}>Đã hiểu</button></section></Modal>;
}

export function InstallOnClose({version,onInstall,onLater,onCancel}:{version:string;onInstall:()=>void;onLater:()=>void;onCancel:()=>void}){
 useEscape(onCancel);
 return <Modal><section className="modal" role="dialog" aria-modal="true" aria-labelledby="install-close-title"><div className="panel-toolbar"><h3 id="install-close-title">Cài bản {version} rồi đóng?</h3><button type="button" className="icon-button" aria-label="Quay lại Vang" title="Quay lại Vang" autoFocus onClick={onCancel}><X size={17}/></button></div>
  <p>Bản cập nhật đã tải xong. Trình cài đặt chạy vài giây; dự án, giọng và gói đã tải được giữ nguyên.</p>
  <div className="modal-actions"><button className="outlined" onClick={onLater}>Đóng, để lần sau</button><button className="primary" onClick={onInstall}>Cài và đóng</button></div></section></Modal>;
}

/** "14:05" today, "14:05 ngày 31/12" before that. */
export const checkedAt=(at:number,now=new Date())=>{const d=new Date(at),time=d.toLocaleTimeString('vi-VN',{hour:'2-digit',minute:'2-digit'});return d.toDateString()===now.toDateString()?time:`${time} ngày ${d.getDate()}/${d.getMonth()+1}`;};

export function UpdateSettings({current,auto,state,last,onAuto,onCheck,onDownload,onStop,onInstall,onShowChanges}:{current:string;auto:boolean;state:UpdateState;last:LastCheck|null;onAuto:(on:boolean)=>void;onCheck:()=>void;onDownload:()=>void;onStop:()=>void;onInstall:()=>void;onShowChanges:()=>void}){
 // The button stays focusable while it is blocked (ReasonButton), so a keyboard user who pressed it does not lose the focus.
 const why=state.phase==='checking'?'Đang kiểm tra bản mới':state.phase==='downloading'?'Đang tải bản mới':state.phase==='ready'?'Bản mới đã tải xong và sẽ được cài khi bạn đóng cửa sổ':null;
 const {phase,version,done,total}=state,part=done&&total?done/total:0,newer=last?.newer&&compareVersions(last.newer,current)>0?last.newer:null;
 // The button with the focus goes when a download ends; the first one left takes it, or a keyboard user would start over.
 const box=useRef<HTMLElement>(null),go=useRef<HTMLSpanElement>(null),held=useRef(false);if(go.current)held.current=go.current.contains(document.activeElement);
 useEffect(()=>{if(held.current&&document.activeElement===document.body)box.current?.querySelector<HTMLElement>('.update-actions button')?.focus();},[phase]);
 const status=phase==='ready'?`Bản ${version} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`
  :phase==='available'?`Có bản ${version}${total?` (${formatBytes(total)})`:''}. ${state.why==='metered'?'Mạng đang dùng tính theo dung lượng nên Vang chưa tự tải.':state.why==='stopped'?'Bạn đã dừng tải; phần đã tải được giữ lại.':state.error??`Lần tải vừa rồi bị dở.${auto?' Vang sẽ tự tải tiếp.':''}`}`
  :phase==='downloading'?`Đang tải bản ${version}.`
  :newer?`Bạn đang dùng bản ${current}, đã có bản ${newer}.`:last?.ok&&phase==='idle'?`Bạn đang dùng bản mới nhất (${current}).`:`Bạn đang dùng bản ${current}.`;
 return <section className="update-settings" ref={box}><h2>Cập nhật</h2>
  <p role="status">{status}</p>
  {phase==='downloading'?<div className="update-progress"><progress aria-label={`Tải bản ${version}`} max={1} value={part}/><span>{total?`${formatBytes(done??0)} / ${formatBytes(total)}`:'Đang kết nối…'}</span></div>
   :last&&<p className="checked">{last.ok?`Kiểm tra lần cuối lúc ${checkedAt(last.at)}.`:`Lúc ${checkedAt(last.at)} chưa kết nối được với GitHub.${auto?' Vang sẽ tự thử lại.':''}`}</p>}
  <label className="check"><input type="checkbox" checked={auto} disabled={!desktop} onChange={e=>onAuto(e.target.checked)}/>Tự kiểm tra và tải bản mới</label>
  <div className="update-actions">{phase==='ready'&&<button className="primary" onClick={onInstall}>Cài ngay và mở lại</button>}{version&&(phase==='available'||phase==='checking'||phase==='downloading')&&<span ref={go}><ReasonButton className={phase==='downloading'?'outlined':'primary'} blocked={phase==='checking'?why:null} onClick={phase==='downloading'?onStop:onDownload}>{phase==='downloading'?'Dừng tải':state.why==='metered'?'Tải về':state.error?'Thử lại':'Tải tiếp'}</ReasonButton></span>}<ReasonButton className="outlined" blocked={why} onClick={onCheck}>{phase==='checking'||phase==='downloading'?<><RefreshCw className="spin" size={15}/>{phase==='checking'?'Đang kiểm tra…':'Đang tải bản mới…'}</>:<><RefreshCw size={15}/>Kiểm tra ngay</>}</ReasonButton><button className="quiet" onClick={onShowChanges}>Có gì mới</button></div></section>;
}
