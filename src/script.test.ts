import {expect,it} from 'vitest';
import cases from '../src-tauri/tests/fixtures/script.json';
import {exportSubtitles,hasWords,karaokeParts,naturalGaps,normalizeText,scriptChunks,titleFrom} from './domain';
import type {TranscriptSegment} from './types';
// `vang-cli` applies the same rules from src-tauri/src/script.rs, checked against this file by src-tauri/tests/script.rs. A change here that
// fails this test needs the same change there; then put the new answers into the file.
it('treats every shared text as the command line does',()=>{
 for(const {text,...app} of cases.texts)expect({normalized:normalizeText(text,cases.dictionary),words:hasWords(text),title:titleFrom(text),chunks:scriptChunks(text),book:scriptChunks(text,{cast:false})},text).toEqual(app);
});
it('rests between the passages of every shared text as the command line does',()=>{
 for(const {text,gaps} of cases.gaps)expect(naturalGaps(scriptChunks(text)),text).toEqual(gaps);
});
it('times the words of every shared take as a video does',()=>{
 for(const {text,words,from,to,parts} of cases.karaoke)expect(karaokeParts(text,words,from,to).map(p=>[p.text,p.start_ms??null]),text).toEqual(parts);
});
it('writes every shared transcript as the command line does',()=>{
 for(const {rows,...app} of cases.transcripts){const as=(f:'txt'|'srt'|'vtt')=>exportSubtitles(rows as TranscriptSegment[],f);expect({txt:as('txt'),srt:as('srt'),vtt:as('vtt')}).toEqual(app);}
});
