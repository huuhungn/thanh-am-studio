import {normalizeText,splitText} from './domain';
/** Lines a PDF or an e-mail broke at the page's width, joined again: a line that ends in the middle of a sentence and is followed by a small letter goes on. */
const joinLines=(text:string)=>text.replace(/([\p{L}\p{N},;:])-?[ \t]*\n[ \t]*(?=\p{Ll})/gu,'$1 ');
/** Selected text cut into the parts that are read one by one: a short first one, so the voice starts soon, then up to 220 characters each. */
export function readingParts(text:string):string[]{
 const [first='',...rest]=splitText(joinLines(text),220),[start='',...more]=splitText(first,90);
 return [start,...(more.length?[more.join(' ')]:[]),...rest].filter(p=>/[\p{L}\p{N}]/u.test(p));
}
/** Where the batch that starts at part `from` ends. Every batch loads the voice engine anew, so short lines go together until there is about a minute to hear meanwhile. */
export function batchEnd(parts:string[],from:number):number{let to=from;for(let n=0;to<parts.length&&(to-from<8||n<900);to++)n+=parts[to].length;return to;}
export const spoken=(part:string,dictionary:Record<string,string>,codeSwitch:boolean)=>normalizeText(part,dictionary,{codeSwitch});
