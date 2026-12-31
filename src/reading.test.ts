import {describe,expect,it} from 'vitest';
import {batchEnd,readingParts} from './reading';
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
 it('has nothing to read without letters or digits',()=>{for(const t of ['','  \n ','--- *** ---'])expect(readingParts(t)).toEqual([]);expect(readingParts('***\n7')).toEqual(['7']);});
 it('asks for enough short lines at a time to talk while the engine loads again',()=>{
  const short=Array.from({length:200},(_,i)=>`Mục ${i}`),long=Array(20).fill('x'.repeat(200));
  expect(short.slice(0,batchEnd(short,0)).join('').length).toBeGreaterThanOrEqual(900);expect(batchEnd(long,0)).toBe(8);expect(batchEnd(long,16)).toBe(20);expect(batchEnd([],0)).toBe(0);
 });
});
