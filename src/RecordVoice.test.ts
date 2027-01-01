import {expect,test} from 'vitest';
import {levelWord,PASSAGE} from './RecordVoice';
test('the passage to read has every tone and vowel and takes about 10 to 12 seconds',()=>{
 const text=PASSAGE.toLowerCase(),plain=text.normalize('NFD').replace(/[\u0300\u0301\u0303\u0309\u0323]/g,'').normalize('NFC'),syllables=text.split(/\s+/);
 for(const [tone,mark] of [['huyền','\u0300'],['sắc','\u0301'],['ngã','\u0303'],['hỏi','\u0309'],['nặng','\u0323']])expect(text.normalize('NFD'),tone).toContain(mark);
 expect(syllables.some(s=>!/[\u0300\u0301\u0303\u0309\u0323]/.test(s.normalize('NFD'))),'ngang').toBe(true);
 for(const v of ['a','ă','â','e','ê','i','o','ô','ơ','u','ư','iê','uô','ươ','uyê'])expect(plain,v).toContain(v);
 expect(syllables.length).toBeGreaterThanOrEqual(40);expect(syllables.length).toBeLessThanOrEqual(48); // read at about 4.5 a second, with pauses
});
test('the level is told in words',()=>{expect([0,0.02,0.3,1].map(v=>levelWord(v)[0])).toEqual(['Chưa có tiếng','Hơi nhỏ','Vừa','Quá to']);});
