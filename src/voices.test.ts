import {describe,it,expect} from 'vitest';
import catalog from '../worker/voices.json';
import {makeSegment} from './domain';
import {DEFAULT_VOICE,castVoices,voiceAbout,voiceGroups,voiceName,voiceSample} from './voices';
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
