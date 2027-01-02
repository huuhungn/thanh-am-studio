import {useEffect,useRef,useState} from 'react';
import ReactDOM from 'react-dom/client';
import {Channel,invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {Pause,Play,X} from 'lucide-react';
import {VoiceMark} from './mark';
import {batchEnd,readingParts,readingRests,spoken} from './reading';
import {applyTheme,readTheme} from './theme';
import type {AppSettings,Voice} from './types';
import {DEFAULT_VOICE} from './voices';
import './styles.css';
const pref=(key:string)=>{try{return localStorage.getItem(key);}catch{return null;}};
const dress=()=>applyTheme(document.documentElement,readTheme(),matchMedia('(prefers-color-scheme: dark)').matches);
/** Seconds left to hear when the next batch is asked for: long enough to load the voice engine where it does not stay in memory, and a long text is not synthesized long before anyone hears it. */
const AHEAD=20;
/** Seconds of quiet at the start of a sound, or at its end. */
const quiet=(sound:AudioBuffer,atEnd=false)=>{const x=sound.getChannelData(0),n=x.length;let k=0;while(k<n&&Math.abs(x[atEnd?n-1-k:k])<.01)k++;return k/sound.sampleRate;};
type View={line:string;state:'wait'|'read'|'note';needsVoice?:boolean};
/** One reading: asks for the audio in batches and plays it with `rests` between the parts. `onView` gets what to show, `onEnd` is called when the last word was said. */
function read(parts:string[],rests:number[],voice:string|null,settings:AppSettings,onView:(v:View)=>void,onEnd:()=>void){
 const plan:{at:number;line:string}[]=[],codeSwitch=pref('thanh-am-codeswitch')==='1';
 let live=true,asked=0,got=0,said=-1,busy=false,end=0,hush=0,shown='',decoding=Promise.resolve();
 const stop=()=>{if(!live)return;live=false;clearInterval(timer);void ctx.close();};
 const fail=(e:unknown)=>{if(!live)return;stop();const missing=String(e).startsWith('MODEL_MISSING');onView({state:'note',needsVoice:missing,line:missing?'Cần tải gói giọng đọc trước. Bấm phím lại để mở Vang.':'Chưa đọc được đoạn này. Bấm phím lại để thử lần nữa.'});};
 const fetchBatch=()=>{
  const texts=parts.slice(asked,batchEnd(parts,asked));asked+=texts.length;busy=true;
  // A part comes in any number of sounds, each as soon as it is made, and ends with an empty one.
  const onAudio=new Channel<ArrayBuffer>(wav=>{const i=got;if(!wav.byteLength)got++;decoding=decoding.then(async()=>{
   if(!live||!wav.byteLength)return;
   const sound=await ctx.decodeAudioData(wav);if(!live)return;
   const source=ctx.createBufferSource();source.buffer=sound;source.connect(ctx.destination);
   // A part brings some quiet at both its ends, which is counted in the rest before the next one.
   const lead=quiet(sound);if(i>0&&said!==i)end+=Math.max(0,rests[i-1]-hush-lead);
   const at=Math.max(ctx.currentTime+.02,end);source.start(at);end=at+sound.duration;hush=lead<sound.duration?quiet(sound,true):hush+lead;if(said!==i){said=i;plan.push({at,line:parts[i]});}}).catch(fail);});
  invoke('read_speak',{texts:texts.map(t=>spoken(t,settings.dictionary,codeSwitch)),voiceId:voice,onAudio}).then(()=>decoding).then(()=>{busy=false;},fail); // `end` is right only once all of it is decoded
 };
 // The voice is asked first: opening the sound device takes a moment the first time. 48000 is the rate of the voice: a sound that is played
 // in bits would click between them if each were resampled by itself.
 fetchBatch();const ctx=new AudioContext({sampleRate:48000});
 const timer=setInterval(()=>{
  const now=ctx.currentTime;while(plan.length&&plan[0].at<=now){shown=plan.shift()!.line;onView({state:'read',line:shown});}
  if(!busy&&asked<parts.length&&end-now<AHEAD)fetchBatch();
  // Every part asked for has arrived and been decoded into `end`, and `end` has passed.
  if(!busy&&asked===parts.length&&got===asked&&!plan.length)void decoding.then(()=>{if(live&&!plan.length&&ctx.currentTime>=end){stop();onEnd();}});
 },100);
 return {stop,pause:(on:boolean)=>void(on?ctx.suspend():ctx.resume())};
}
/** The small window over the other applications: whose voice, the words being said, pause and close. */
function Reader(){
 const [view,setView]=useState<View>({line:'',state:'wait'}),[voice,setVoice]=useState(DEFAULT_VOICE),[paused,setPaused]=useState(false),now=useRef<ReturnType<typeof read>>(undefined);
 const close=(openMain=false)=>void invoke('read_close',{openMain});
 useEffect(()=>{
  let turn=0,leave=0,needsVoice=false;
  const start=async()=>{
   const told=needsVoice;needsVoice=false; // this window never has the keyboard, so the key does what its button does: opens Vang for the voice pack
   const mine=++turn;clearTimeout(leave);now.current?.stop();now.current=undefined;setPaused(false);setView({line:'',state:'wait'});
   const [text,settings,voices]=await Promise.all([invoke<string|null>('read_take'),invoke<AppSettings>('get_settings'),invoke<Voice[]>('list_voices')]);if(mine!==turn)return;const done=()=>void(text&&invoke('read_done',{text}));
   const parts=readingParts(text??'');
   if(!parts.length){if(told){close(true);return;}done();setView({line:'Không thấy chữ nào được bôi đen.',state:'note'});leave=window.setTimeout(close,2600);return;}
   const chosen=voices.find(v=>v.id===pref('thanh-am-voice'));setVoice(chosen?.name??DEFAULT_VOICE);setView({line:parts[0],state:'wait'});
   now.current=read(parts,readingRests(text??''),chosen?.id??null,settings,v=>{if(v.needsVoice&&told){close(true);return;}setView(v);if(v.state==='note'){needsVoice=!!v.needsVoice;done();}},()=>{done();leave=window.setTimeout(close,700);});
  };
  // Also without a press: when the window is made before one, and when it is put away.
  const begin=()=>{dress();scale=0;place();start().catch(e=>{if(String(e).startsWith('NOT_ASKED'))return;const kept=String(e).startsWith('CLIPBOARD_KEPT');if(!kept)console.error(e);setView({line:kept?'Clipboard đang giữ thứ Vang không trả lại được. Chép một chữ bất kỳ rồi bấm lại.':'Chưa đọc được. Đóng cửa sổ này rồi thử lại.',state:'note'});if(kept)leave=window.setTimeout(close,6000);});};
  // The window is as big as its content whatever the screen's scale and the text size in Windows.
  let scale=0;const place=()=>{if(devicePixelRatio!==scale){scale=devicePixelRatio;void invoke('read_place',{scale});}};
  const listening=listen('read',begin);void listening.then(begin);window.addEventListener('resize',place);
  return()=>{turn=-1;clearTimeout(leave);now.current?.stop();window.removeEventListener('resize',place);void listening.then(off=>off());};
 },[]);
 const toggle=()=>{now.current?.pause(!paused);setPaused(!paused);};
 return <main className="reader" data-tauri-drag-region>
  <VoiceMark name={voice} ready={view.state==='read'} size={40}/>
  <p role={view.state==='note'?'alert':undefined} className={view.state==='wait'?'waiting':undefined}>{view.line||'Đang lấy chữ…'}</p>
  {view.needsVoice?<button type="button" className="primary" onClick={()=>close(true)}>Mở Vang</button>
   :view.state==='read'&&<button type="button" className="icon-button" aria-label={paused?'Đọc tiếp':'Tạm dừng'} title={paused?'Đọc tiếp':'Tạm dừng'} onClick={toggle}>{paused?<Play size={18}/>:<Pause size={18}/>}</button>}
  <button type="button" className="icon-button" aria-label="Đóng" title="Đóng" onClick={()=>close()}><X size={18}/></button>
 </main>;
}
dress();
ReactDOM.createRoot(document.getElementById('root')!).render(<Reader/>);
