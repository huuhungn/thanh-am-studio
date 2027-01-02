import {expect,type Page} from '@playwright/test';
/** Notes what a screen reader says by itself: text that comes into a live region which was there before it. NVDA stays silent when a region arrives with its text in it, or is inert as the text comes. Call it before the page opens. */
export const listen=(page:Page)=>page.addInitScript(()=>{
 const w=window as any;w.__heard=[];
 new MutationObserver(l=>{const hidden=(e:Element|null):boolean=>!!e&&(e.hasAttribute('inert')||l.some(m=>m.type==='attributes'&&m.target===e)||hidden(e.parentElement));
  for(const m of l){const at=m.target instanceof Element?m.target:m.target.parentElement;if(m.type==='attributes'||at?.closest('[aria-live],[role=status]')?.matches('[aria-live=off]')!==false||hidden(at))continue;
  if(m.type==='characterData')w.__heard.push(m.target.textContent);else for(const n of m.addedNodes)w.__heard.push(n.textContent);}}).observe(document,{childList:true,characterData:true,subtree:true,attributeFilter:['inert']});
});
/** Waits until a text was said, this many times. */
export const expectHeard=(page:Page,text:string,times=1)=>expect.poll(()=>page.evaluate(t=>((window as any).__heard as string[]).filter(s=>s.includes(t)).length,text),`said by itself: ${text}`).toBe(times);
