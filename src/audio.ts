import {mediaUrl} from './bridge';
import {validateRecipe} from './domain';
import type {Recipe} from './domain';
import type {Segment,Take} from './types';
/** How long an end of a clip fades: as its passage says, and 5 ms at a cut, which would click if it stopped in the middle of a wave (`end_fade` in runtime.rs). */
export const endFade=(own:number,cut:boolean):number=>own||(cut?5:0);
let context:AudioContext|undefined;let source:{stop():void}|undefined;
// Every stop and every new preview bumps `generation`: a source or a load that belongs to an older one must not touch the dock or start sound.
let generation=0;
export function stopPreview(){generation++;source?.stop();source=undefined;}
/** Plays a take with its recipe, from `fromMs` after the recipe's start. Resolves with the waveform peaks, or null when a newer preview or a stop overtook this one while it loaded (nothing was started). */
export async function preview(path:string,recipe:Recipe,onEnded:()=>void,fromMs=0):Promise<number[]|null>{
 stopPreview();const gen=generation;
 try{validateRecipe(recipe);context??=new AudioContext({sampleRate:48000});await context.resume();if(gen!==generation)return null;
 const response=await fetch(mediaUrl(path));if(gen!==generation)return null;if(!response.ok)throw Error('Không đọc được tệp âm thanh.');const bytes=await response.arrayBuffer();if(gen!==generation)return null;const buffer=await context.decodeAudioData(bytes);if(gen!==generation)return null;
 const start=recipe.trim_start_ms/1000+fromMs/1000,end=(recipe.trim_end_ms??recipe.duration_ms)/1000,duration=Math.max(0,end-start);
 const fadeIn=endFade(recipe.fade_in_ms,recipe.trim_start_ms>0),fadeOut=endFade(recipe.fade_out_ms,recipe.trim_end_ms!=null);
 const gain=context.createGain();const value=10**(recipe.gain_db/20),now=context.currentTime;
 gain.gain.setValueAtTime(fadeIn&&!fromMs?0:value,now);if(fadeIn&&!fromMs)gain.gain.linearRampToValueAtTime(value,now+fadeIn/1000);
 if(fadeOut){gain.gain.setValueAtTime(value,now+Math.max(0,duration-fadeOut/1000));gain.gain.linearRampToValueAtTime(0,now+duration);}
 gain.connect(context.destination);const node=context.createBufferSource();source=node;node.buffer=buffer;node.connect(gain);node.onended=()=>{gain.disconnect();if(gen===generation)onEnded();};node.start(now,start,duration);
 return keepPeaks(path,peaksOf(buffer));
 }catch(e){if(gen!==generation)return null;throw e;} // an overtaken load that fails must not stop the dock or raise an alert
}
/** Plays a take while it is made, `wait` ms from now at the earliest: the result takes its sound bit by bit, and an empty bit after the last. `sound` says that it is heard, from how many ms in; `short` that it stops there because the next bit has not come; `end` that all of it was heard. None is called once a newer preview or a stop came. */
export function previewComing(gainDb:number,wait:number,on:{sound:(ms:number)=>void;short:(ms:number)=>void;end:()=>void}):(wav:ArrayBuffer)=>void{
 stopPreview();const gen=generation,ctx=context??=new AudioContext({sampleRate:48000}),gain=ctx.createGain(),live=()=>gen===generation;gain.gain.value=10**(gainDb/20);gain.connect(ctx.destination);source={stop:()=>gain.disconnect()};
 let at=0,said=0,all=false,last:AudioBufferSourceNode|undefined,turn=ctx.resume().then(()=>{at=ctx.currentTime+wait/1000;});
 const add=async(wav:ArrayBuffer)=>{
  if(!live())return;if(!wav.byteLength){all=true;if(!last&&said)on.end();return;}
  const buffer=await ctx.decodeAudioData(wav);if(!live())return;
  const node=ctx.createBufferSource(),from=said;node.buffer=buffer;node.connect(gain);at=Math.max(at,ctx.currentTime+.02);node.start(at);
  if(!last)setTimeout(()=>{if(live())on.sound(from*1000);},(at-ctx.currentTime)*1000);
  last=node;at+=buffer.duration;said+=buffer.duration;
  node.onended=()=>{if(last!==node||!live())return;last=undefined;if(all)on.end();else on.short(said*1000);};
 };
 return wav=>{turn=turn.then(()=>add(wav)).catch(()=>{if(live()){stopPreview();on.short(said*1000);}});}; // a bit that cannot be played: the finished take goes on from here
}
/** 100 waveform bars: the loudest sampled point of each hundredth of the audio. */
function peaksOf(buffer:AudioBuffer):number[]{const data=buffer.getChannelData(0);const peaks:number[]=[];const stride=Math.max(1,Math.floor(data.length/100));for(let i=0;i<100;i++){let max=0;for(let j=i*stride;j<Math.min((i+1)*stride,data.length);j+=Math.max(1,Math.floor(stride/100)))max=Math.max(max,Math.abs(data[j]));peaks.push(max);}return peaks;}
// Bars by take path (a take's file never changes), shared with preview() so the bars do not shift when the shown take starts playing; at most 20, oldest out first.
const peakCache=new Map<string,number[]>();
function keepPeaks(path:string,peaks:number[]){if(!peakCache.has(path)){peakCache.set(path,peaks);if(peakCache.size>20)peakCache.delete(peakCache.keys().next().value!);}return peakCache.get(path)!;}
/** The bars of a take without playing it. An OfflineAudioContext decodes, so the playback AudioContext is never created or resumed before a user gesture. */
export async function takePeaks(path:string):Promise<number[]>{
 const hit=peakCache.get(path);if(hit)return hit;
 const response=await fetch(mediaUrl(path));if(!response.ok)throw Error('Không đọc được tệp âm thanh.');
 return keepPeaks(path,peaksOf(await new OfflineAudioContext(1,1,8000).decodeAudioData(await response.arrayBuffer())));
}
/** How many levels a second loudness() gives. */
export const LEVELS=30;
/** How loud a short sound is at every thirtieth of a second, 0 to 1 against its own loudest moment. */
export async function loudness(url:string):Promise<number[]>{
 const response=await fetch(url);if(!response.ok)throw Error('Không đọc được tệp âm thanh.');
 const data=(await new OfflineAudioContext(1,1,8000).decodeAudioData(await response.arrayBuffer())).getChannelData(0);
 const step=8000/LEVELS,levels=Array.from({length:Math.ceil(data.length/step)},(_,i)=>{const part=data.subarray(Math.floor(i*step),Math.floor((i+1)*step));let sum=0;for(const v of part)sum+=v*v;return Math.sqrt(sum/Math.max(1,part.length));}),top=Math.max(...levels)||1;
 return levels.map(v=>v/top);
}
/** A trim edge moved to `ms`: kept inside the take, with the fades plus 50 ms between the edges (the store and validateRecipe reject less); an end at the take's end is stored as null. A take without a usable length, or an `ms` that is NaN, changes nothing. */
export function clampTrim(segment:Pick<Segment,'trim_start_ms'|'trim_end_ms'|'fade_in_ms'|'fade_out_ms'>,take:Pick<Take,'duration_ms'>,which:'start'|'end',ms:number):Pick<Partial<Segment>,'trim_start_ms'|'trim_end_ms'>{
 if(!(take.duration_ms>0)||Number.isNaN(ms))return {};
 const min=segment.fade_in_ms+segment.fade_out_ms+50,end=segment.trim_end_ms??take.duration_ms;
 if(which==='start')return {trim_start_ms:Math.round(Math.max(0,Math.min(ms,end-min)))};
 const at=Math.round(Math.min(take.duration_ms,Math.max(ms,segment.trim_start_ms+min)));return {trim_end_ms:at>=take.duration_ms?null:at};
}
