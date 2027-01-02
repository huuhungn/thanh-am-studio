import {describe,expect,it,vi} from 'vitest';
import {batchEnd,keepPlace,makingMinutes,minutesLeft,placeOf,readingParts,readingRests,resumeAt,spokenMinutes} from './reading';
import type {Job} from './types';
describe('readingParts',()=>{
 it('starts with a short part and keeps every word in order',()=>{
  const text='Câu đầu ngắn thôi. '+'Câu này dài hơn một chút để đầy phần tiếp theo. '.repeat(12)+'\nĐoạn hai.',parts=readingParts(text);
  expect(parts[0].length).toBeLessThanOrEqual(90);expect(parts.every(p=>p.length<=220)).toBe(true);
  expect(parts.join(' ').split(/\s+/)).toEqual(text.trim().split(/\s+/));expect(parts.at(-1)).toBe('Đoạn hai.');
 });
 it('joins the lines a PDF broke in the middle of a sentence, and only those',()=>{
  expect(readingParts('Một câu bị ngắt\nở giữa dòng.\nDòng mới')).toEqual(['Một câu bị ngắt ở giữa dòng.','Dòng mới']);
  expect(readingParts('Mục lục\nChương một')).toEqual(['Mục lục','Chương một']);
 });
 it('rests after each part as its place asks, never twice alike, and not for marks it does not read',()=>{
  const text='\n'+Array.from({length:60},(_,i)=>`Câu thứ ${i} vừa đủ dài để hai câu đầy một phần của bài đọc này thôi nhé, cả nhà ơi.`).join(' ')+'\n***\n'+Array.from({length:40},(_,i)=>`Dòng thứ ${i} của bài.`).join('\n'),parts=readingParts(text),rests=readingRests(text);
  expect(parts[0].length).toBeLessThanOrEqual(90);expect(rests.length).toBe(parts.length);expect(rests.every((r,i)=>r!==rests[i+1])).toBe(true);
  const median=(l:number[])=>[...l].sort((a,b)=>a-b)[l.length>>1],lines=parts.findIndex(p=>p.startsWith('Dòng'));
  expect(median(rests.slice(0,lines-1))).toBeGreaterThan(.4);expect(median(rests.slice(0,lines-1))).toBeLessThan(.6);expect(median(rests.slice(lines))).toBeGreaterThan(.6);
  expect(readingRests('Câu đang đọc [nghỉ 2s]\nCâu sau.')[0]).toBeCloseTo(.16); // the mark has its own length
 });
 it('has nothing to read without letters or digits',()=>{for(const t of ['','  \n ','--- *** ---'])expect(readingParts(t)).toEqual([]);expect(readingParts('***\n7')).toEqual(['7']);});
 it('asks for enough short lines at a time to talk while the engine loads again',()=>{
  const short=Array.from({length:200},(_,i)=>`Mục ${i}`),long=Array(20).fill('x'.repeat(200));
  expect(short.slice(0,batchEnd(short,0)).join('').length).toBeGreaterThanOrEqual(900);expect(batchEnd(long,0)).toBe(8);expect(batchEnd(long,16)).toBe(20);expect(batchEnd([],0)).toBe(0);
 });
});

describe('the place in a project',()=>{
 it('is taken up again only in the take that was left, away from its two ends',()=>{const p={seg:'a',take:'t',ms:4000};
  expect(resumeAt(p,'a','t',0,9000)).toBe(4000);expect(resumeAt(p,'b','t',0,9000)).toBe(0);expect(resumeAt(p,'a','u',0,9000)).toBe(0);expect(resumeAt(p,'a','t',0,4500)).toBe(0);expect(resumeAt({...p,ms:900},'a','t',0,9000)).toBe(0);expect(resumeAt({...p,take:null},'a',undefined,0,9000)).toBe(0);expect(resumeAt(null,'a','t',0,9000)).toBe(0);
  expect(resumeAt(p,'a','t',2000,9000),'the start was trimmed since').toBe(2000);expect(resumeAt(p,'a','t',5000,9000)).toBe(0);});
 it('is kept per project, newest first and at most 200, and survives a broken store',()=>{const store=new Map<string,string>();vi.stubGlobal('localStorage',{getItem:(k:string)=>store.get(k)??null,setItem:(k:string,v:string)=>void store.set(k,v)});
  for(let i=0;i<205;i++)keepPlace(`p${i}`,{seg:'s',take:null,ms:i});expect(placeOf('p204')?.ms).toBe(204);expect(placeOf('p0')).toBeNull();expect(placeOf('p5')?.ms).toBe(5);keepPlace('p204',null);expect(placeOf('p204')).toBeNull();
  for(const bad of ['{oops','[null,7,["p5"]]']){store.set('vang-places',bad);expect(placeOf('p5')).toBeNull();}keepPlace('p5',{seg:'s',take:null,ms:1});expect(placeOf('p5')?.ms).toBe(1);vi.unstubAllGlobals();});
});
it('judges how long a text takes by the latest takes read the same way, and by a usual pace before there are any',()=>{
 const job=(careful:boolean,took_ms:number,duration_ms=60e3)=>({kind:'tts',status:'succeeded',result:{careful,took_ms,duration_ms}}) as unknown as Job;
 expect(makingMinutes(1020,true,[])).toBe(20);expect(makingMinutes(1020,false,[])).toBeCloseTo(.8);
 expect(makingMinutes(1020,true,[job(false,30e3),job(true,600e3)]),'only the careful takes count').toBe(16);expect(makingMinutes(1020,false,[job(false,30e3),job(true,600e3)])).toBeCloseTo(.68);
 expect(makingMinutes(1020,true,[...Array<Job>(10).fill(job(true,600e3)),job(true,9e6)]),'ten minutes of sound are enough').toBeCloseTo(11.3,1);
 expect(makingMinutes(1020,true,[job(true,60e3,1e3)]),'a heading says nothing of the pace').toBe(20);
 expect(makingMinutes(1020,true,[job(true,8*3600e3,10e3)]),'the PC slept while it was made').toBe(26);expect(makingMinutes(1020,true,[job(true,1,10e3)])).toBe(18.5);
 expect(makingMinutes(1020,true,[{...job(true,1),status:'failed'} as Job,{kind:'tts',status:'succeeded',result:{careful:true,duration_ms:5}} as unknown as Job])).toBe(20);
 expect([.2,7.4,42,58,61,130].map(spokenMinutes)).toEqual(['1 phút','7 phút','40 phút','1 giờ','1 giờ','2 giờ 10 phút']);
});
it('says how long the rest takes only once the speed is known',()=>{expect(minutesLeft(1000,900,60e3)).toBe(9);expect(minutesLeft(1000,1000,60e3)).toBeNull();expect(minutesLeft(1000,995,60e3)).toBeNull();expect(minutesLeft(1000,500,5e3)).toBeNull();expect(minutesLeft(1000,0,60e3)).toBeNull();expect(minutesLeft(1000,10,60e3)).toBe(1);});
