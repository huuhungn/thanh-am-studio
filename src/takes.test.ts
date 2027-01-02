import {describe,expect,it} from 'vitest';
import {checkWords,estimatedParts,karaokeAt,karaokeParts,madeWith,makeSegment,mixedVoices,olderVoice,otherVoice,readingOrigin,sourceSpelling,switchOffset,takeDiff} from './domain';
import {clampTrim,endFade} from './audio';
import {validateRecipe} from './domain';
// Offsets are measured from the start of speech, so switching take keeps the same place in the speech.
const r=(trim_start_ms:number,trim_end_ms:number|null,duration_ms:number)=>({trim_start_ms,trim_end_ms,duration_ms});
describe('switchOffset',()=>{
 it('keeps the same distance into the speech',()=>expect(switchOffset(800,r(500,3500,4000),r(1000,5000,6000))).toBe(800));
 it('clamps to the target take trim window',()=>expect(switchOffset(2800,r(500,3500,4000),r(0,1500,2000))).toBe(1500));
 it('clamps to the source take trim window',()=>expect(switchOffset(9000,r(500,3500,4000),r(1000,5000,6000))).toBe(3000));
 it('uses the whole take when it has no trim end',()=>expect(switchOffset(1500,r(0,null,2000),r(0,null,6000))).toBe(1500));
 it('never goes below zero or returns NaN',()=>{expect(switchOffset(-5,r(0,null,2000),r(0,null,2000))).toBe(0);expect(switchOffset(NaN,r(0,null,2000),r(0,null,2000))).toBe(0);});
 it('rounds to whole milliseconds',()=>expect(switchOffset(800.6,r(0,null,2000),r(0,null,2000))).toBe(801));
});

// 5b: the diff dialog's pure parts.
describe('checkWords',()=>{
 it('matches the worker words(): pause marks, cues and <en> tags are not words',()=>expect(checkWords('<en>do it</en> [nghỉ 0.5s] Xin chào')).toEqual(['do','it','xin','chào']));
 it('drops an emotion cue',()=>expect(checkWords('Xin [thở dài] chào')).toEqual(['xin','chào']));
});
describe('sourceSpelling',()=>{
 it('gives the script spelling in its own case',()=>{expect(sourceSpelling('Ký tên vào đây.','ký')).toBe('Ký');expect(sourceSpelling('Phát sóng VTV hôm nay','vtv')).toBe('VTV');});
 it('prefers the spelling exactly as given, since dictionary keys are case-sensitive',()=>expect(sourceSpelling('Ký tên rồi ký tiếp.','ký')).toBe('ký'));
 it('matches whole words only',()=>expect(sourceSpelling('Kýnh thưa','ký')).toBeNull());
 it('is null when a rule or the dictionary rewrote the word',()=>{expect(sourceSpelling('Nặng 12 kg.','ki lô gam')).toBeNull();expect(sourceSpelling('Họp HTX sáng nay','hợp tác xã')).toBeNull();});
 it('finds a phrase across punctuation and ignores regex characters',()=>{expect(sourceSpelling('Xin chào các bạn','chào các')).toBe('chào các');expect(sourceSpelling('Xin chào, các bạn','chào các')).toBe('chào, các');expect(sourceSpelling('a (b)','.*')).toBeNull();});
});
describe('takeDiff',()=>{
 const w=(...t:string[])=>t.map((text,i)=>({text,start_ms:i*100}));
 const marks=(d:ReturnType<typeof takeDiff>)=>d.script.filter(s=>s.mark).map(s=>`${s.word}:${s.mark}`);
 it('an extra heard word marks nothing and has an empty expected',()=>{
  const d=takeDiff('Xin chào các bạn',{model:'m',heard:'xin chào các bạn bạn',words:w('xin','chào','các','bạn','bạn'),mismatches:[{expected:'',heard:'bạn',soft:false}]});
  expect(marks(d)).toEqual([]);expect(d.mismatches).toEqual([{expected:'',heard:'bạn'}]);
 });
 it('a word nothing was heard for reads missing',()=>{
  const d=takeDiff('Xin chào các bạn',{model:'m',heard:'xin chào bạn',words:w('xin','chào','bạn'),mismatches:[{expected:'các',heard:'',soft:false}]});
  expect(marks(d)).toEqual(['các:missing']);
 });
 it('a word something else was heard for reads different',()=>{
  const d=takeDiff('Xin chào các bạn',{model:'m',heard:'xin chao các bạn',words:w('xin','chao','các','bạn'),mismatches:[{expected:'chào',heard:'chao',soft:false}]});
  expect(marks(d)).toEqual(['chào:different']);
 });
 it('a number span: every sent word of the span is marked different',()=>{
  const d=takeDiff('mười hai ki lô gam gạo',{model:'m',heard:'12 kg gạo',words:w('12','kg','gạo'),mismatches:[{expected:'mười hai ki lô gam',heard:'12 kg',soft:false}]});
  expect(marks(d)).toEqual(['mười:different','hai:different','ki:different','lô:different','gam:different']);
 });
 it('a soft mismatch is never marked, and is not listed',()=>{
  const d=takeDiff('Trời hôm nay đẹp.',{model:'m',heard:'chời hôm nay đẹp',words:w('chời','hôm','nay','đẹp'),mismatches:[{expected:'trời',heard:'chời',soft:true}]});
  expect(marks(d)).toEqual([]);expect(d.mismatches).toEqual([]);
 });
 it('keeps the script case, drops tags and marks, and lists only hard mismatches',()=>{
  const d=takeDiff('<en>Do it</en> [nghỉ 1s] Xin chào',{model:'m',heard:'do it xin chao',words:w('do','it','xin','chao'),mismatches:[{expected:'chào',heard:'chao',soft:true},{expected:'x',heard:'y',soft:false}]});
  expect(d.script.map(s=>s.word)).toEqual(['Do','it','Xin','chào']);expect(d.mismatches).toEqual([{expected:'x',heard:'y'}]);
 });
 it('without word times it aligns against the heard text',()=>{
  const d=takeDiff('Xin chào các bạn',{model:'m',heard:'Xin chào, bạn.',mismatches:[{expected:'các',heard:'',soft:false}]});expect(marks(d)).toEqual(['các:missing']);
 });
 it('a segment too long to align is shown with no marks',()=>{
  const text=Array.from({length:2100},(_,i)=>`từ${i}`).join(' '),heard=Array.from({length:2100},(_,i)=>`khác${i}`).join(' ');
  const d=takeDiff(text,{model:'m',heard,mismatches:[{expected:'từ5',heard:'khác5',soft:false}]});expect(d.script.length).toBe(2100);expect(marks(d)).toEqual([]);
 });
});
describe('readingOrigin',()=>{
 it('names the dictionary entry whose reading holds the word',()=>expect(readingOrigin('Họp HTX sáng nay.',{HTX:'hợp tác xã'},'hợp tác xã')).toEqual({kind:'dictionary',key:'HTX'}));
 it('names the stretch of script a text rule rewrote',()=>{const o=readingOrigin('Nặng 12 kg.',{},'ki lô gam');expect(o).toEqual({kind:'rule',from:'kg.'});});
 it('is null when nothing explains the word',()=>expect(readingOrigin('Xin chào.',{},'abc')).toBeNull());
});
// Karaoke: the script words of a playing take with the heard word times, the text between them plain.
describe('karaokeParts',()=>{
 const w=(...t:[string,number][])=>t.map(([text,start_ms])=>({text,start_ms}));
 const words=(parts:ReturnType<typeof karaokeParts>)=>parts.filter(p=>p.start_ms!==undefined);
 it('an exact match times every word, and the parts spell the text',()=>{
  const parts=karaokeParts('Xin chào, bạn.',w(['xin',0],['chào',400],['bạn',800]),0,1200);
  expect(parts).toEqual([{text:'Xin',start_ms:0},{text:' '},{text:'chào',start_ms:400},{text:', '},{text:'bạn',start_ms:800},{text:'.'}]);
  expect(parts.map(p=>p.text).join('')).toBe('Xin chào, bạn.');
 });
 it('a word heard as something else gets its share of the time between its neighbours, so the light keeps moving',()=>{
  const at=(...a:Parameters<typeof karaokeParts>)=>words(karaokeParts(...a)).map(p=>[p.text,p.start_ms]);
  const parts=karaokeParts('Tôi có 12 quả cam',w(['tôi',0],['có',200],['mười',400],['hai',600],['quả',800],['cam',1000]),0,1200),twelve=words(parts)[2].start_ms!;
  expect(words(parts).map(p=>p.text)).toEqual(['Tôi','có','12','quả','cam']);expect([words(parts)[1],words(parts)[3]].map(p=>p.start_ms)).toEqual([200,800]);
  expect(twelve).toBeGreaterThan(200);expect(twelve).toBeLessThan(800);expect(parts[karaokeAt(parts,twelve)].text).toBe('12');expect(karaokeAt(parts,-1)).toBe(-1);
  // "Mười hai nghìn ba trăm" written back as "12.300": five words share the 2 s between "giá" and "đồng", in order.
  expect(at('Giá mười hai nghìn ba trăm đồng',w(['giá',0],['12.300',400],['đồng',2400]),0,2800)).toEqual([['Giá',0],['mười',400],['hai',800],['nghìn',1200],['ba',1600],['trăm',2000],['đồng',2400]]);
  // The first and the last words are shared out up to the edges of the speech; a heard word past its end never turns the time back.
  expect(at('một hai ba bốn',w(['ba',1400]),1000,1800)).toEqual([['một',1000],['hai',1200],['ba',1400],['bốn',1600]]);
  expect(at('một hai ba',w(['hai',900]),0,600)).toEqual([['một',0],['hai',900],['ba',900]]);
 });
 it('keeps <en> tags and pause marks as plain text, and its words are the checkWords of the text',()=>{
  const text='<en>Do it</en> [nghỉ 0.5s] Xin [thở dài] chào',parts=karaokeParts(text,w(['do',0],['it',300],['xin',900],['chào',1200]),0,1500);
  expect(words(parts).map(p=>p.text.toLowerCase())).toEqual(checkWords(text));expect(words(parts).map(p=>p.start_ms)).toEqual([0,300,900,1200]);
  expect(parts.map(p=>p.text).join('')).toBe(text);
 });
 it('punctuation is plain text, never a word',()=>{
  const parts=karaokeParts('“Ừ… được!” — anh nói.',w(['ừ',0],['được',300],['anh',600],['nói',900]),0,1200);
  expect(words(parts).map(p=>p.text)).toEqual(['Ừ','được','anh','nói']);
  expect(parts.filter(p=>p.start_ms===undefined).map(p=>p.text)).toEqual(['“','… ','!” — ',' ','.']);
 });
 it('a segment too long to align keeps the estimated times',()=>{
  const text=Array.from({length:2100},(_,i)=>`từ${i}`).join(' '),parts=karaokeParts(text,Array.from({length:2100},(_,i)=>({text:`từ${i}`,start_ms:i*10})),0,42000);
  expect(words(parts)).toHaveLength(2100);expect(parts).toEqual(estimatedParts(text,0,42000));
 });
});

// A take without word times still lights its words: the time is shared out by syllables.
describe('estimatedParts',()=>{
 const at=(text:string,from:number,to:number)=>estimatedParts(text,from,to).filter(p=>p.start_ms!==undefined).map(p=>[p.text,p.start_ms]);
 it('shares the speech out evenly between words of one syllable and spells the text',()=>{
  expect(at('Trời hôm nay đẹp',500,2500)).toEqual([['Trời',500],['hôm',1000],['nay',1500],['đẹp',2000]]);
  expect(estimatedParts('Xin chào, bạn.',0,900).map(p=>p.text).join('')).toBe('Xin chào, bạn.');
 });
 it('rests after a sentence, longer than after a comma',()=>{
  const [[,,],[,comma]]=at('một, hai',0,3000),[[,,],[,stop]]=at('một. hai',0,3000);expect(comma).toBe(2000);expect(stop as number).toBeGreaterThan(comma as number);
 });
 it('waits out a pause mark for as long as it says, and the mark is not a word',()=>{
  expect(at('một [nghỉ 0,5s] hai',0,2500)).toEqual([['một',0],['hai',1500]]);expect(at('một [nghỉ 300ms] hai',0,2300)).toEqual([['một',0],['hai',1300]]);expect(at('một [nghỉ] hai',0,3000)).toEqual([['một',0],['hai',2000]]);
 });
 it('gives longer words and numbers more time, and survives an empty text or a take shorter than its pauses',()=>{
  expect(at('banana hai',0,4000)).toEqual([['banana',0],['hai',3000]]);expect(at('10 hai',0,4400)[1]).toEqual(['hai',3400]);
  expect(estimatedParts('',0,1000)).toEqual([]);expect(at('một [nghỉ 5s] hai',0,1000).every(([,s])=>Number.isFinite(s))).toBe(true);
 });
});
// Pressing play remakes a take whose voice or speed was changed since; a take with no known job is left alone.
describe('olderVoice',()=>{
 const voice=(data?:string)=>({id:'me',name:'Mẹ',kind:'reference' as const,reference_asset_id:'r1',consent:true,engine_voice_id:null,...data&&{fitted:{from:['r1'],data,recordings:[]}}}),seg=(voice_id:string|null)=>({...makeSegment('Xin chào'),voice_id,selected_take_id:'t',takes:[{id:'t',asset_id:'a',path:'',duration_ms:1,sample_rate:48000,created_at:''}]});
 const made=(voice_id:string,voice_state?:string)=>madeWith([{id:'j',kind:'tts',project_id:null,payload:{voice_id,speed:1},status:'succeeded',progress:1,error:null,result:{asset_id:'a',...voice_state&&{voice_state}},created_at:'',updated_at:''}]);
 const one='0123456789abcdef'.repeat(5),two='fedcba9876543210'.repeat(5);
 it('finds a take read before its voice was made better',()=>{
  expect(olderVoice(seg('me'),made('me','r1'),[voice()])).toBe(false);expect(olderVoice(seg('me'),made('me','r1'),[voice(one)])).toBe(true);
  expect(olderVoice(seg('me'),made('me',one.slice(0,16)),[voice(one)])).toBe(false);expect(olderVoice(seg('me'),made('me',one.slice(0,16)),[voice(two)])).toBe(true);
 });
 it('says nothing of a take from before this was kept, of another voice, or of a voice that is gone',()=>{
  expect(olderVoice(seg('me'),made('me'),[voice(one)])).toBe(false);expect(olderVoice(seg('An'),made('me','r1'),[voice(one)])).toBe(false);expect(olderVoice(seg('me'),made('me','r1'),[])).toBe(false);expect(olderVoice(seg('me'),new Map(),[voice(one)])).toBe(false);
 });
});
describe('mixedVoices',()=>{
 it('names a voice only when these segments were read with it in more than one state',()=>{
  const seg=(n:number,voice_id='me')=>({...makeSegment('Xin chào'),voice_id,selected_take_id:'t',takes:[{id:'t',asset_id:'a'+n,path:'',duration_ms:1,sample_rate:48000,created_at:''}]});
  const made=madeWith((['r1','r1','ab',undefined] as const).map((voice_state,n)=>({id:'j'+n,kind:'tts',project_id:null,payload:{voice_id:'me',speed:1},status:'succeeded',progress:1,error:null,result:{asset_id:'a'+n,voice_state},created_at:'',updated_at:''})));
  expect([...mixedVoices([seg(0),seg(1)],made)]).toEqual([]);expect([...mixedVoices([seg(0),seg(1),seg(2)],made)]).toEqual(['me']);
  expect([...mixedVoices([seg(0),seg(3)],made)],'a take from before this was kept says nothing').toEqual([]);expect([...mixedVoices([seg(0),seg(2,'An')],made)]).toEqual([]);
 });
});
describe('otherVoice',()=>{
 const seg=(voice_id:string|null,speed?:number)=>({...makeSegment('Xin chào'),voice_id,speed,selected_take_id:'t',takes:[{id:'t',asset_id:'a',path:'',duration_ms:1,sample_rate:48000,created_at:''}]});
 const made=(payload:Record<string,unknown>)=>madeWith([{id:'j',kind:'tts',project_id:null,payload,status:'succeeded',progress:1,error:null,result:{asset_id:'a'},created_at:'',updated_at:''}]);
 it('compares the voice and the speed the job recorded',()=>{
  expect(otherVoice(seg('An'),made({voice_id:'An',speed:1}),'An')).toBe(false);expect(otherVoice(seg('Bình'),made({voice_id:'An',speed:1}),'An')).toBe(true);
  expect(otherVoice(seg('An',1.1),made({voice_id:'An',speed:1}),'An')).toBe(true);expect(otherVoice(seg(null),made({voice_id:null}),'An')).toBe(false);expect(otherVoice(seg('An'),made({voice_id:null}),'An')).toBe(false);expect(otherVoice(seg(null),made({voice_id:'Bình'}),'An')).toBe(true);
 });
 it('says nothing about a job that recorded neither, or a take with no job',()=>{expect(otherVoice(seg('An'),made({}),'An')).toBe(false);expect(otherVoice(seg('An'),new Map(),'An')).toBe(false);});
});

// A3: a trim handle's value, clamped inside the take with the fades plus 50 ms between the edges; an end at the take's end is stored as null.
describe('clampTrim',()=>{
 const seg=(trim_start_ms:number,trim_end_ms:number|null,fade_in_ms=0,fade_out_ms=0)=>({trim_start_ms,trim_end_ms,fade_in_ms,fade_out_ms}),take={duration_ms:4000};
 it('keeps the start between 0 and 50 ms before the end',()=>{
  expect(clampTrim(seg(500,3500),take,'start',-200)).toEqual({trim_start_ms:0});
  expect(clampTrim(seg(500,3500),take,'start',1234.4)).toEqual({trim_start_ms:1234});
  expect(clampTrim(seg(500,3500),take,'start',9999)).toEqual({trim_start_ms:3450});
  expect(clampTrim(seg(500,null),take,'start',Infinity)).toEqual({trim_start_ms:3950});
 });
 it('keeps the end between 50 ms after the start and the take end, which is stored as null',()=>{
  expect(clampTrim(seg(500,3500),take,'end',100)).toEqual({trim_end_ms:550});
  expect(clampTrim(seg(500,3500),take,'end',2800.6)).toEqual({trim_end_ms:2801});
  expect(clampTrim(seg(500,3500),take,'end',4000)).toEqual({trim_end_ms:null});
  expect(clampTrim(seg(500,3500),take,'end',3999.6)).toEqual({trim_end_ms:null});
  expect(clampTrim(seg(500,null),take,'end',-Infinity)).toEqual({trim_end_ms:550});
 });
 it('leaves room for the fades, so the store and the render never see end <= start or fades longer than the clip',()=>{
  expect(clampTrim(seg(0,2000,300,200),take,'start',1900)).toEqual({trim_start_ms:1450});
  expect(clampTrim(seg(1000,null,300,200),take,'end',1000)).toEqual({trim_end_ms:1550});
  for(const ms of [-1e9,0,700,1449,1450,1451,5000,1e9]){const p=clampTrim(seg(0,2000,300,200),take,'start',ms),r={...seg(0,2000,300,200),...p,duration_ms:4000,gap_ms:0,gain_db:0};expect(()=>validateRecipe(r)).not.toThrow();}
 });
 it('never leaves the take, even when the fades do not fit in it',()=>{
  expect(clampTrim(seg(0,null,3000,2000),take,'start',800)).toEqual({trim_start_ms:0});
  expect(clampTrim(seg(0,null,3000,2000),take,'end',800)).toEqual({trim_end_ms:null});
 });
 it('changes nothing for a take without a usable length or an `ms` that is NaN, so no NaN reaches the store',()=>{
  for(const duration_ms of [0,NaN,-1])for(const which of ['start','end'] as const)expect(clampTrim(seg(500,null),{duration_ms},which,100)).toEqual({});
  for(const which of ['start','end'] as const)expect(clampTrim(seg(500,3500),take,which,NaN)).toEqual({});
 });
 it('fades a cut end for 5 ms, an end with a fade of its own as it says, and an end of the take not at all',()=>{
  expect([endFade(0,true),endFade(40,true),endFade(40,false),endFade(0,false)]).toEqual([5,40,40,0]);
 });
});
