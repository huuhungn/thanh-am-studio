import {describe,expect,it} from 'vitest';
import {readingParts} from './reading';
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
});
