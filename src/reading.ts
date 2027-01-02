import type {Job} from './types';
import {EDGES_MS,naturalGaps,normalizeText,splitText} from './domain';
/** Lines a PDF or an e-mail broke at the page's width, joined again: a line that ends in the middle of a sentence and is followed by a small letter goes on. */
const joinLines=(text:string)=>text.replace(/([\p{L}\p{N},;:])-?[ \t]*\n[ \t]*(?=\p{Ll})/gu,'$1 ');
/** Selected text cut into the parts that are read one by one: a short first one, so the voice starts soon, then up to 220 characters each. */
export const readingParts=(text:string):string[]=>rows(text).map(r=>r.text);
/** The seconds of quiet a listener hears after each of those parts, as between the passages of a project. */
export const readingRests=(text:string):number[]=>naturalGaps(rows(text)).map(ms=>(ms+EDGES_MS)/1000);
function rows(text:string){
 return joinLines(text).trim().split(/\n+/).flatMap((para,i)=>{
  const [first='',...rest]=splitText(para,220),[start='',...more]=i?[first]:splitText(first,90);
  return [start,...(more.length?[more.join(' ')]:[]),...rest].filter(p=>/[\p{L}\p{N}]/u.test(p)).map((text,k,all)=>({text,speaker:'',goes_on:k<all.length-1}));
 });
}
/** Where the batch that starts at part `from` ends. Every batch loads the voice engine anew where it does not stay in memory, so short lines go together until there is about a minute to hear meanwhile. */
export function batchEnd(parts:string[],from:number):number{let to=from;for(let n=0;to<parts.length&&(to-from<8||n<900);to++)n+=parts[to].length;return to;}
export const spoken=(part:string,dictionary:Record<string,string>,codeSwitch:boolean)=>normalizeText(part,dictionary,{codeSwitch});

/** Where the listener left a project: the segment, the take that sounded and where in its audio (ms, so another trim does not move it). Kept on this PC, per project. */
export interface Place {seg:string;take:string|null;ms:number}
const PLACES='vang-places',MOST=200;
const places=():[string,Place][]=>{try{const v=JSON.parse(localStorage.getItem(PLACES)??'[]');return Array.isArray(v)?v.filter(e=>Array.isArray(e)&&!!e[1]&&typeof e[1]==='object'):[];}catch{return [];}};
export const placeOf=(project:string):Place|null=>places().find(([id])=>id===project)?.[1]??null;
/** Newest first; the oldest go once there are too many. `null` forgets the project's place: it was heard to the end. */
export function keepPlace(project:string,place:Place|null){try{const rest=places().filter(([id])=>id!==project);localStorage.setItem(PLACES,JSON.stringify((place?[[project,place],...rest]:rest).slice(0,MOST)));}catch{/* the place just does not persist */}}
/** How far after the trimmed start to go on: 0 when it is not the take that was left, or when so little was heard, or is left, that it reads better from its start. */
export function resumeAt(place:Place|null,seg:string|undefined,take:string|undefined,startMs:number,endMs:number):number{return place&&seg===place.seg&&!!take&&take===place.take&&place.ms-startMs>=1500&&endMs-place.ms>=1000?place.ms-startMs:0;}
// Seconds of work for a second of sound, until this computer has made takes of its own: measured on a PC with 8 cores.
const CAREFUL_PACE=20,QUICK_PACE=.8,CHARS_PER_S=17;
/** About how many minutes it takes to read `chars` aloud, by how long the latest takes read the same way took. The usual pace counts as 90 s of sound among them,
 * and a take as four times faster or slower at most, so that no single odd one (a PC that slept meanwhile) sets the time; loading outweighs the reading of a very short one. */
export function makingMinutes(chars:number,careful:boolean,jobs:Job[]):number{
 const usual=careful?CAREFUL_PACE:QUICK_PACE;let sound=90e3,took=usual*sound;
 for(const {kind,status,result:r} of jobs){if(sound>=690e3)break;const ms=Number(r?.duration_ms),t=Number(r?.took_ms);if(kind==='tts'&&status==='succeeded'&&(r?.careful===true)===careful&&t>0&&ms>=5e3){took+=Math.min(Math.max(t,ms*usual/4),ms*usual*4);sound+=ms;}}
 return chars/CHARS_PER_S*took/sound/60;
}
export const spokenMinutes=(m:number)=>{const n=Math.max(1,Math.round(m<30?m:Math.round(m/5)*5));return n<60?`${n} phút`:`${Math.floor(n/60)} giờ${n%60?` ${n%60} phút`:''}`;};
/** Whole minutes until the rest of the text is made, at the speed so far; null while that is only a guess. */
export function minutesLeft(total:number,left:number,elapsedMs:number):number|null{const done=total-left;return left>0&&done>0&&done/total>=0.02&&elapsedMs>=20e3?Math.max(1,Math.round(elapsedMs*left/done/60e3)):null;}
