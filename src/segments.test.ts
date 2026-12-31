import {describe,expect,it} from 'vitest';
import {failedSegments,heardKey,latestSegmentJobs,makeSegment,mergeSegments,normalizeText,segmentJobs,sentTexts,splitSegment,staleTake} from './domain';
import type {Job,Project} from './types';
// What a segment row shows about its newest tts job.
const job=(id:string,segment:string,status:Job['status'],progress=0,created_at='2026-11-22T00:00:00Z',extra:Partial<Job>={}):Job=>({id,kind:'tts',project_id:'p1',payload:{segment_id:segment},status,progress,error:null,result:null,created_at,updated_at:created_at,...extra});
describe('heardKey',()=>{
 it('leaves out spacing, the dot of an amount and English tags, and nothing else',()=>{
  const key=heardKey('Xin chào. [nghỉ 0.5s] Giá 25.000 đồng.');
  for(const other of ['Xin chào.  [nghỉ 0.5s] Giá 25000 đồng. ','<en>Xin</en> chào. [nghỉ 0.5s] Giá 25.000 đồng.'])expect(heardKey(other),other).toBe(key);
  for(const other of ['Xin chào. [nghỉ 2s] Giá 25.000 đồng.','Xin chào. Giá 25.000 đồng.','Xin chào? [nghỉ 0.5s] Giá 25.000 đồng.','Xin chào. [nghỉ 0.5s] [thở dài] Giá 25.000 đồng.','Xin chào. [nghỉ 0.5s] Giá 25,5 đồng.','Xin chào. [nghỉ 0.5s] Giá -25.000 đồng.','Xin chào. [nghỉ 0.5s] giá 25.000 đồng.'])expect(heardKey(other),other).not.toBe(key);
  for(const [a,b] of [['AI','ai'],['thế kỷ XX','thế kỷ xx'],['2,5','2, 5'],['8:30','8: 30'],['10-20','10 20'],['Hà Nội — thủ đô','Hà Nội thủ đô'],['(em)','em'],['#1','1'],['3.1415','31415']])expect(heardKey(a),a).not.toBe(heardKey(b));
 });
});

describe('staleTake',()=>{
 const seg=(text:string)=>({...makeSegment(text),takes:[{id:'t1',asset_id:'x1',path:'x1.wav',duration_ms:1000,sample_rate:48000,created_at:''}],selected_take_id:'t1'});
 const sent=(text:string,extra:Partial<Job>={})=>sentTexts([job('1','a','succeeded',1,undefined,{payload:{segment_id:'a',text},result:{asset_id:'x1'},...extra})]);
 it('is off while the take reads the words the segment would send now',()=>{
  const dict={AI:'ây ai'},text='Dùng AI, giá 50k. [nghỉ 1s] Gửi file.';
  expect(staleTake(seg(text),sent(normalizeText(text,dict,{codeSwitch:true})),dict)).toBe(false);
  expect(staleTake(seg('Dùng AI giá 50k! Gửi file'),sent(normalizeText(text,dict)),dict)).toBe(false); // punctuation and pauses
 });
 it('is on after an edit, a split, a merge or a new reading',()=>{
  const s=seg('Xin chào bạn. Tôi là Lan.'),was=sent(s.text);
  expect(staleTake(s,was,{})).toBe(false);expect(staleTake({...s,text:'Xin chào anh. Tôi là Lan.'},was,{})).toBe(true);
  expect(staleTake(splitSegment(s)[0],was,{})).toBe(true);expect(staleTake(mergeSegments(s,makeSegment('Rất vui.')),was,{})).toBe(true);
  expect(staleTake(s,was,{Lan:'Loan'})).toBe(true);
 });
 it('counts symbols, a minus and the marks inside a number, but not the thousands dot v1.0.31 left out',()=>{
  for(const [was,now] of [['Giảm 50 hôm nay','Giảm 50% hôm nay'],['Lạnh 5 độ','Lạnh -5 độ'],['Giá €50','Giá $50'],['Học C++','Học C'],['Dài 1.500 mét','Dài 1,500 mét'],['Lúc 8:30','Lúc 8 30'],['Từ 5% đến 10','Từ 5 đến 10%'],['a@b','a b']])expect(staleTake(seg(now),sent(normalizeText(was,{})),{}),now).toBe(true);
  expect(staleTake(seg('Giá 25.000đ, giảm - còn 9.000đ.'),sent('Giá 25000 đồng, giảm - còn 9000 đồng.'),{})).toBe(false);
  expect(staleTake(seg('Đi 60 km/h'),sent('Đi 60km/h'),{})).toBe(false);
  expect(staleTake(seg('Giá 1.500.000đ.'),sent('Giá 1500000 đồng.'),{})).toBe(true); // read digit by digit then
 });
 it('says nothing without a take or without the job that made it',()=>{
  const s=seg('Đã sửa.');expect(staleTake({...s,selected_take_id:null},sent('Cũ.'),{})).toBe(false);expect(staleTake(s,new Map(),{})).toBe(false);
  expect(staleTake(s,sent('Cũ.',{kind:'clone_preview'}),{})).toBe(false);expect(staleTake(s,sent('Cũ.',{payload:{}}),{})).toBe(false);
 });
});
describe('segmentJobs',()=>{
 it('is empty without jobs',()=>expect(segmentJobs([],'p1').size).toBe(0));
 it('names each state: queued, batch, running with a percentage, failed, cancelled, interrupted',()=>{
  const m=segmentJobs([job('1','a','queued'),job('2','b','running',0),job('3','c','running',0.424),job('4','d','failed'),job('5','e','cancelled'),job('6','f','interrupted')],'p1');
  expect([...m]).toEqual([['a','queued'],['b','batch'],['c','running:42'],['d','failed'],['e','cancelled'],['f','interrupted']]);
 });
 it('a succeeded newest job has no entry, and progress past 100 % is capped',()=>{
  expect(segmentJobs([job('1','a','succeeded',1)],'p1').has('a')).toBe(false);expect(segmentJobs([job('1','a','running',1.7)],'p1').get('a')).toBe('running:100');
 });
 it('the newest job of a segment wins, whatever the order of the list',()=>{
  const old=job('1','a','failed',0,'2026-11-22T00:00:00Z'),fresh=job('2','a','queued',0,'2026-11-22T00:05:00Z');
  expect(segmentJobs([fresh,old],'p1').get('a')).toBe('queued');expect(segmentJobs([old,fresh],'p1').get('a')).toBe('queued');
  expect(segmentJobs([job('3','a','succeeded',1,'2026-11-22T00:09:00Z'),old],'p1').has('a')).toBe(false);
 });
 it('a job retried in place (same id and created_at, queued again) beats a newer finished job',()=>{
  // store.rs requeues a job under its own id: A failed, B newer and failed, A retried: the segment shows A running again.
  const a=job('A','s','failed',0,'2026-11-22T00:00:00Z'),b=job('B','s','failed',0,'2026-11-22T00:05:00Z');
  expect(segmentJobs([b,a],'p1').get('s')).toBe('failed');
  expect(segmentJobs([b,{...a,status:'queued'}],'p1').get('s')).toBe('queued');expect(segmentJobs([b,{...a,status:'running',progress:0.5}],'p1').get('s')).toBe('running:50');
  expect(latestSegmentJobs([b,{...a,status:'queued'}],'p1').get('s')?.id).toBe('A');
 });
 it('ranks running above queued above finished, then the newest',()=>{
  // A runs while the user queues B: the row keeps showing A's progress.
  const a=job('A','s','running',0.5,'2026-11-22T00:00:00Z'),b=job('B','s','queued',0,'2026-11-22T00:05:00Z');
  expect(segmentJobs([b,a],'p1').get('s')).toBe('running:50');expect(segmentJobs([a,b],'p1').get('s')).toBe('running:50');expect(latestSegmentJobs([b,a],'p1').get('s')?.id).toBe('A');
  expect(segmentJobs([job('C','s','running',0.1,'2026-11-22T00:09:00Z'),a],'p1').get('s')).toBe('running:10'); // same rank: the newest
  expect(segmentJobs([job('D','s','queued',0,'2026-11-22T00:09:00Z'),b],'p1').get('s')).toBe('queued');
 });
 it('a state it does not know shows nothing, not an interruption',()=>expect(segmentJobs([job('1','a','weird' as Job['status'])],'p1').size).toBe(0));
 it('on a tie the first of the list (the newest first) wins',()=>expect(segmentJobs([job('1','a','queued'),job('2','a','failed')],'p1').get('a')).toBe('queued'));
 it('ignores other projects, other kinds and jobs with no segment',()=>{
  const m=segmentJobs([job('1','a','queued',0,undefined,{project_id:'p2'}),job('2','b','queued',0,undefined,{kind:'stt'}),job('3','c','queued',0,undefined,{payload:{}}),job('4','d','queued',0,undefined,{payload:{segment_id:7}})],'p1');
  expect(m.size).toBe(0);
 });
 it('latestSegmentJobs gives the job itself',()=>expect(latestSegmentJobs([job('1','a','queued')],'p1').get('a')?.id).toBe('1'));
});
describe('failedSegments',()=>{
 const project={id:'p1',segments:['a','b','c','d','blank'].map(id=>({...makeSegment(id==='blank'?' ':'x'),id}))} as Project;
 it('gives the segments whose newest job failed or was interrupted, in script order, without blank or removed ones',()=>{
  const jobs=[job('1','a','failed',0,'2026-11-22T00:00:01Z'),job('2','a','succeeded',1,'2026-11-22T00:00:02Z'),job('3','b','interrupted',0,'2026-11-22T00:00:04Z'),job('4','c','failed',0,'2026-11-22T00:00:03Z'),job('5','d','cancelled'),job('6','gone','failed'),job('8','blank','failed'),job('7','b','failed',0,'2026-11-22T00:00:01Z')];
  expect(failedSegments(jobs,project).map(s=>s.id)).toEqual(['b','c']);
 });
 it('is empty without a project',()=>expect(failedSegments([job('1','a','failed')],null)).toEqual([]));
});
