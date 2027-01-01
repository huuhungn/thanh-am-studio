import {describe,it,expect} from 'vitest';
import catalog from '../worker/voices.json';
import {makeSegment} from './domain';
import {backdropRings} from './figure';
import {DEFAULT_VOICE,castVoices,railVoices,searchVoices,voiceAbout,voiceGroups,voiceName,voiceSample} from './voices';
import type {Job,Voice} from './types';
const {existsSync}=await import(/* @vite-ignore */ 'node:'+'fs') as {existsSync:(path:string)=>boolean};

const presets=catalog.voices as Voice[],mine:Voice={id:'v-ref',name:'Giọng thu',kind:'reference',reference_asset_id:'a-ref',consent:true,engine_voice_id:null},voices=[...presets,mine];
const clean=(version:string,o:Partial<Job>={}):Job=>({id:version,kind:'clone_preview',project_id:null,payload:{asset_id:'a-ref',version},status:'succeeded',progress:1,error:null,result:{path:'C:\\c1.wav'},created_at:'',updated_at:'',...o});

describe('voices',()=>{
 it('gives each new speaker a voice of its own, a man after a woman, and keeps the ones the project has',()=>{
  const seg=(speaker:string,o={})=>({...makeSegment('A.'),speaker,...o}),made=castVoices(['Mai','Nam','Mai','Lan'].map(s=>seg(s)),[],voices,null),ids=made.map(s=>s.voice_id??DEFAULT_VOICE),man=(id:string)=>/^Nam /.test(voiceAbout(presets.find(v=>v.id===id)!));
  expect(ids[2]).toBe(ids[0]);expect(new Set(ids).size).toBe(3);expect(ids[0]).toBe(DEFAULT_VOICE);expect([man(ids[1]),man(ids[3])]).toEqual([!man(ids[0]),man(ids[0])]);expect(ids).not.toContain('v-ref');
  expect(castVoices([seg('Mai'),seg('Nam')],[seg('Mai',{voice_id:'v-ref',speed:1.2})],voices,'x')[0]).toMatchObject({voice_id:'v-ref',speed:1.2});
  expect(castVoices([seg('Mai')],[],voices,'v-ref')[0].voice_id).toBe('v-ref');expect(castVoices([seg('Mai')],[],voices,'gone')[0].voice_id).toBeNull();
  expect(castVoices(Array.from({length:presets.length+2},(_,i)=>seg(`N${i}`)),[],voices,null).at(-1)!.voice_id).toBeNull();
 });
 it('ships a clip for every preset of the engine, and the default voice is one of them',()=>{
  expect(presets.filter(v=>{const s=voiceSample(v.id,voices,[],'2');return s?.kind!=='clip'||!existsSync(`public${s.url}`);}).map(v=>v.id)).toEqual([]);
  expect(voiceSample(null,voices,[],'2')).toEqual(voiceSample(DEFAULT_VOICE,voices,[],'2'));
 });
 it('lists every voice once: yours first, then Bắc, Trung, Nam',()=>{
  const groups=voiceGroups(voices);
  expect(groups.map(g=>g.label)).toEqual(['Giọng của bạn','Miền Bắc','Miền Trung','Miền Nam']);
  expect(groups.flatMap(g=>g.voices.map(v=>v.id)).sort()).toEqual(voices.map(v=>v.id).sort());
  expect(voiceGroups([{...mine,id:'x',kind:'preset'}])).toMatchObject([{label:'Giọng khác'}]);
 });
 it('finds a voice by name, region or style, with or without accents, and by who speaks',()=>{
  const ids=(q:string,kind:'Nữ'|'Nam'|null=null)=>searchVoices(voices,q,kind).map(v=>v.id);
  expect(ids('')).toEqual(voices.map(v=>v.id));expect(ids('truc ly')).toEqual(['Trúc Ly']);expect(ids('TRÚC')).toEqual(['Trúc Ly']);expect(ids('giong cua ban')).toEqual(['v-ref']);expect(ids('zzz')).toEqual([]);
  const south=ids('mien nam');expect(south.length).toBeGreaterThan(1);expect(south.every(id=>/ · Nam · /.test(catalog.voices.find(v=>v.id===id)!.description))).toBe(true);
  const women=ids('','Nữ');expect([...women,...ids('','Nam')].sort()).toEqual(presets.map(v=>v.id).sort());expect(women.every(id=>/^Nữ/.test(voiceAbout(presets.find(v=>v.id===id)!)))).toBe(true);
 });
 it('offers a few varied voices, yours and the chosen one always among them, and none moves when one of them is chosen',()=>{
  const few=railVoices(voices,DEFAULT_VOICE),ids=few.map(v=>v.id);
  expect(ids.slice(0,2)).toEqual(['v-ref',DEFAULT_VOICE]);expect(new Set(ids).size).toBe(6);expect(railVoices(voices,ids[4])).toEqual(few);
  const other=presets.find(v=>!ids.includes(v.id))!;expect(railVoices(voices,other.id).map(v=>v.id)).toEqual([...ids.slice(0,5),other.id]);
  expect(railVoices([...Array.from({length:5},(_,i)=>({...mine,id:`m${i}`})),...presets],DEFAULT_VOICE).filter(v=>v.kind==='reference').length).toBe(3);expect(railVoices([],DEFAULT_VOICE)).toEqual([]);
  const unknown:Voice={...mine,id:'v1',kind:'preset'};expect(railVoices([unknown],DEFAULT_VOICE)).toEqual([unknown]);
 });
 it('turns every voice\'s background figure towards the page',()=>{
  for(const v of presets){const r=backdropRings(v.id),core=r.at(-1)!;expect(r[0]).toEqual({x:50,y:50,r:50});expect(core.x).toBeLessThanOrEqual(50.001);expect(core.y).toBeGreaterThanOrEqual(49.999);}
 });
 it('names and describes a voice in plain words',()=>{
  expect([voiceName(null,voices),voiceName('v-ref',voices),voiceName('gone',voices),voiceName('gone',[]),voiceName('Trúc Ly',[])]).toEqual([DEFAULT_VOICE,'Giọng thu','Giọng đã gỡ','','Trúc Ly']);
  expect([voiceAbout(presets.find(v=>v.id==='Thiện Minh')!),voiceAbout(mine)]).toEqual(['Nam · kể chuyện','Giọng của bạn']);
 });
 it('plays a recorded voice from its cleaned sample of this version, else from the recording',()=>{
  expect(voiceSample('v-ref',voices,[clean('2')],'2')).toEqual({kind:'clean',path:'C:\\c1.wav'});
  for(const jobs of [[],[clean('1')],[clean('2',{status:'running',result:null})]])expect(voiceSample('v-ref',voices,jobs,'2')).toEqual({kind:'recording',assetId:'a-ref'});
  expect(voiceSample('gone',voices,[],'2')).toBeNull();
 });
});
