import catalog from '../worker/voices.json';
import clips from './voice-clips.json';
import type {Job,Voice} from './types';
/** The voice the engine reads with when a segment names none. */
export const DEFAULT_VOICE=catalog.default_voice;
const presets=new Map(catalog.voices.map(v=>[v.id,v.description.split(' · ')] as const)),clipOf=new Map(clips.map(c=>[c.id,`/voices/${c.file}`]));
/** The name to show for a segment's voice; '' while the voices are still loading. */
export const voiceName=(id:string|null|undefined,voices:Voice[])=>!id?DEFAULT_VOICE:voices.find(v=>v.id===id)?.name??(presets.has(id)?id:voices.length?'Giọng đã gỡ':'');
/** "Nữ · kể chuyện", or whose voice it is. */
export const voiceAbout=(v:Voice)=>{const d=presets.get(v.id);return d?`${d[0]} · ${d[2].replace(/^(Phong cách|Giọng đọc) /,'')}`:v.kind==='reference'?'Giọng của bạn':'';};
const REGIONS=[['Bắc','Miền Bắc'],['Trung','Miền Trung'],['Nam','Miền Nam']];
/** The voices as the picker lists them: your own, then by region, then any preset the catalog does not know. */
export function voiceGroups(voices:Voice[]):{label:string;voices:Voice[]}[]{
 const region=(v:Voice)=>v.kind==='reference'?'own':presets.get(v.id)?.[1]??'other';
 return [['own','Giọng của bạn'],...REGIONS,['other','Giọng khác']].map(([key,label])=>({label,voices:voices.filter(v=>region(v)===key)})).filter(g=>g.voices.length);
}
/** What a voice's "Nghe" plays: the clip that ships with a preset (the default voice's for null), or for a recorded voice its cleaned sample of this app version, else the recording itself. Null: nothing to play. */
export type VoiceSample={kind:'clip';url:string}|{kind:'clean';path:string}|{kind:'recording';assetId:string};
export function voiceSample(id:string|null,voices:Voice[],jobs:Job[],version:string):VoiceSample|null{
 const ref=voices.find(v=>v.id===id&&v.kind==='reference')?.reference_asset_id,url=clipOf.get(id??DEFAULT_VOICE);
 if(!ref)return url?{kind:'clip',url}:null;
 const clean=jobs.find(j=>j.kind==='clone_preview'&&j.status==='succeeded'&&j.payload.asset_id===ref&&j.payload.version===version&&j.result?.path);
 return clean?{kind:'clean',path:String(clean.result!.path)}:{kind:'recording',assetId:ref};
}
