import {test,expect} from '@playwright/test';
import type {Page} from '@playwright/test';
// The model cards on "Cài đặt": the download size on the card, and under its "Chi tiết" the size, the RAM and the reason of the recommendation; one recommendation per
// task for the machine's memory (runtime_status.total_memory_mb), the four non-starter cards behind "Thêm gói" and the processor panel behind "Nâng cao". Tauri is mocked like layout.spec.ts.
const IDS=['vieneu-v3','whisper-small','whisper-turbo','diarization','htdemucs','separation-runtime'];
const NAMES:Record<string,string>={'vieneu-v3':'Giọng đọc tiếng Việt','whisper-small':'Chép lời nhanh','whisper-turbo':'Chép lời chính xác','diarization':'Phân biệt người nói','htdemucs':'Tách giọng và nhạc nền','separation-runtime':'Bộ chạy tách nhạc nền'};
const BADGE={recommended:'Đề xuất cho máy bạn',heavy:'Có thể nặng với máy này'};
const mock=({total,names,engines,none}:{total:number|null;names:Record<string,string>;engines:Record<string,string>;none:boolean})=>{
 let settings:any={dictionary:{},worker_engines:engines};
 const w=window as any,models=none?[]:Object.keys(names).map(id=>({id,name:names[id],engine:id.startsWith('whisper')||id==='diarization'?'stt':id==='vieneu-v3'?'tts':id==='htdemucs'?'separation':'runtime',kind:id==='separation-runtime'?'runtime':'model',installed:false,revision:'9f8e7d6c5b4a3921',license:'MIT',description:'Mô tả ngắn của model.'}));
 w.isTauri=true;
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{switch(cmd){
   case 'list_projects':case 'list_jobs':case 'list_voices':return [];case 'list_models':return models;case 'get_settings':return settings;case 'save_settings':settings=args.settings;return settings;
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,native_worker_ready:true,python_path:null,ffmpeg_path:null,native_worker_path:null,fallback_count:0,total_memory_mb:total,message:'Runtime đã tìm thấy.'};
   default:return null;}}};
};
const open=async(page:Page,total:number|null,width=1440,height=1000,engines:Record<string,string>={},none=false)=>{
 await page.setViewportSize({width,height});await page.addInitScript(mock,{total,names:NAMES,engines,none});await page.goto('/');
 await page.getByRole('button',{name:'Cài đặt',exact:true}).click();await expect(page.locator('.model-card')).toHaveCount(none?0:IDS.length);
 if(!none)await page.getByText('Thêm gói',{exact:true}).click(); // opened here so every card is on screen; models-starter.spec.ts covers the closed state
};
const card=(page:Page,id:string)=>page.locator('.model-card').filter({has:page.getByRole('heading',{level:3,name:NAMES[id],exact:true})});
const facts=async(page:Page)=>{for(const s of await page.locator('.model-card>details>summary').all())await s.click();}; // opens "Chi tiết" on every card
const fact=(page:Page,id:string,label:string)=>card(page,id).locator('dt',{hasText:label}).locator('xpath=following-sibling::dd[1]');
const sideways=(page:Page)=>page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth);

test('each card shows its download size, and in its details the measured RAM in binary GB, like the machine total',async({page})=>{
 await open(page,7910);
 await expect(card(page,'vieneu-v3').locator(':scope>p')).toBeVisible();await expect(card(page,'vieneu-v3').locator(':scope>p')).toContainText('637 MB'); // on the card itself, before its details are opened
 await facts(page);
 // 636,939,541 B; 486,212,372 B; 1,621,665,983 B; 34,275,138 B; 84,025,440 B; the pack, 173,988,339 B.
 for(const [id,size] of Object.entries({'vieneu-v3':'637 MB','whisper-small':'486 MB','whisper-turbo':'1,6 GB',diarization:'34 MB',htdemucs:'84 MB','separation-runtime':'174 MB'}))await expect(fact(page,id,'Dung lượng tải'),id).toHaveText(size);
 for(const f of await page.locator('.mc-facts').all())await expect(f).toBeVisible();
 // MODEL_RAM_MB / 1,024: 2,200; 1,400; 1,900; 600; 1,400 MiB. The pack's job is the HTDemucs card's figure.
 await expect(fact(page,'vieneu-v3','RAM khi chạy')).toHaveText('khoảng 1,5 GBChưa tính gói Chép lời nhanh khi bật Tự nghe kiểm');
 for(const [id,ram] of Object.entries({'whisper-small':'khoảng 1,4 GB','whisper-turbo':'khoảng 1,9 GB',htdemucs:'khoảng 1,4 GB'}))await expect(fact(page,id,'RAM khi chạy'),id).toHaveText(ram);
 await expect(fact(page,'diarization','RAM khi chạy')).toHaveText('khoảng 0,6 GBCộng thêm vào RAM của gói chép lời khi bật phân biệt người nói');
 await expect(fact(page,'separation-runtime','RAM khi chạy')).toHaveText('Đã tính trong gói Tách giọng và nhạc nền');
 await expect(page.locator('.model-card .mc-facts')).not.toContainText(['Chưa đo']);
});
// What modelAdvice says per machine (src/models.test.ts has the rules; the Playwright loader cannot import models.json through src/models.ts).
const DEFAULT='Chưa đọc được RAM của máy; đây là lựa chọn mặc định.';
type Pick=[keyof typeof BADGE|null,string|null]; // badge, reason
const ADVICE:[number|null,Pick,Pick,Pick][]=[ // total, voice pack, quick transcription, accurate transcription
 [7910,['recommended','Máy có 7,7 GB RAM, đủ cho gói này.'],['recommended','Cần khoảng 1,4 GB RAM, máy có 7,7 GB.'],[null,null]],
 [15760,['recommended','Máy có 15,4 GB RAM, đủ cho gói này.'],[null,'Cần cho Tự nghe kiểm'],['recommended','Máy có 15,4 GB RAM, đủ cho gói lớn này.']],
 [null,['recommended',DEFAULT],['recommended',DEFAULT],[null,null]],
 [3900,['heavy','Cần khoảng 1,5 GB RAM, máy chỉ có 3,8 GB. Đóng bớt ứng dụng khác trước khi đọc.'],['recommended','Cần khoảng 1,4 GB RAM, máy có 3,8 GB.'],[null,null]],
];
for(const [total,...picks] of ADVICE)test(`the badges and their reasons follow the machine memory (${total??'unknown'} MB)`,async({page})=>{
 await open(page,total);await facts(page);
 for(const [id,[badge,reason]] of [['vieneu-v3',picks[0]],['whisper-small',picks[1]],['whisper-turbo',picks[2]]] as const){
  if(badge)await expect(card(page,id).locator('.mc-badge'),id).toHaveText(BADGE[badge]);else await expect(card(page,id).locator('.mc-badge'),id).toHaveCount(0);
  if(reason)await expect(card(page,id).locator('.mc-reason'),id).toHaveText(reason);else await expect(card(page,id).locator('.mc-reason'),id).toHaveCount(0);
 }
 for(const id of ['diarization','htdemucs','separation-runtime']){await expect(card(page,id).locator('.mc-badge'),id).toHaveCount(0);await expect(card(page,id).locator('.mc-reason'),id).toHaveCount(0);}
 // One STT pick per machine: Small below 16 GB, the measured Turbo from 16 GB; never two STT badges.
 await expect(page.locator('.model-card[data-model^=whisper] .mc-badge')).toHaveCount(1);
});
test('the cards come before the fold with the runtime checks, and the processor selects are reachable only after "Nâng cao"',async({page})=>{
 await open(page,7910);
 const y=async(sel:string)=>(await page.locator(sel).boundingBox())!.y;
 expect(await y('section.first>.model-grid')).toBeLessThan(await y('details.mc-more'));expect(await y('details.mc-more')).toBeLessThan(await y('details.mc-advanced'));
 const select=page.locator('.engine-rows label').filter({hasText:/^Đọc/}).locator('select'),summary=page.getByText('Nâng cao',{exact:true});
 await expect(summary).toBeVisible();await expect(select).toBeHidden();
 await summary.focus();await page.keyboard.press('Enter');await expect(select).toBeVisible();
 await page.keyboard.press('Enter');await expect(select).toBeHidden();
});
for(const width of [800,640])test(`the settings page does not scroll sideways at ${width} px`,async({page})=>{
 await open(page,3900,width,800);
 expect(await sideways(page)).toBeLessThanOrEqual(0);
 await page.getByText('Nâng cao',{exact:true}).click();await expect(page.locator('.engine-rows')).toBeVisible();expect(await sideways(page)).toBeLessThanOrEqual(0);
 const edge=await page.evaluate(()=>[...document.querySelectorAll('.model-card')].filter(c=>c.scrollWidth>c.clientWidth).length);expect(edge).toBe(0);
});
// WCAG AA: 4.5:1 for text under 24 px, in the light and the dark theme, against the first opaque colour behind it.
for(const scheme of ['light','dark'] as const)test(`card text and badges reach 4.5:1 in the ${scheme} theme`,async({page})=>{
 await page.emulateMedia({colorScheme:scheme});await open(page,3900);await facts(page);await expect(page.locator('html')).toHaveAttribute('data-theme',scheme);
 const ratios=await page.evaluate(()=>{
  const rgb=(c:string)=>c.match(/[\d.]+/g)!.slice(0,3).map(Number),lum=([r,g,b]:number[])=>{const f=(v:number)=>{v/=255;return v<=.03928?v/12.92:((v+.055)/1.055)**2.4;};return .2126*f(r)+.7152*f(g)+.0722*f(b);};
  const ratio=(a:string,b:string)=>{const [x,y]=[lum(rgb(a)),lum(rgb(b))];return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);};
  const out:Record<string,number>={},behind=(e:Element|null):string=>{for(;e;e=e.parentElement){const c=getComputedStyle(e).backgroundColor,a=c.match(/[\d.]+/g)!.map(Number)[3]??1;if(a===1)return c;if(a>0)throw Error(`translucent ${c}`);}throw Error('no opaque background');};
  for(const [name,sel] of [['recommended','.mc-badge.recommended'],['heavy','.mc-badge.heavy'],['reason','.mc-reason'],['label','.mc-facts dt'],['value','.mc-facts dd'],['sub','.mc-facts dd small'],['description','.model-card>p'],['details','.model-card summary']] as const){
   const e=document.querySelector(sel)!;out[name]=ratio(getComputedStyle(e).color,behind(e));
  }
  return out;
 });
 for(const [name,r] of Object.entries(ratios))expect(r,name).toBeGreaterThanOrEqual(4.5);
});
test('the cards add no motion when the system asks for reduced motion',async({page})=>{
 await page.emulateMedia({reducedMotion:'reduce'});await open(page,7910);
 const moving=await page.evaluate(()=>[...document.querySelectorAll('.model-card, .model-card *, details.mc-more, details.mc-more *, details.mc-advanced, details.mc-advanced *')].filter(e=>{const s=getComputedStyle(e);return s.animationName!=='none'||s.transitionDuration.split(',').some(d=>parseFloat(d)>0);}).length);
 expect(moving).toBe(0);
});
test('the diagnostics button sits in the "Nâng cao" fold and shows once it is open',async({page})=>{
 await open(page,7910);
 await expect(page.locator('details.mc-advanced')).not.toHaveAttribute('open','');
 const diag=page.locator('button',{hasText:'Lưu nhật ký chẩn đoán'});await expect(diag).toBeHidden();
 expect(await diag.evaluate(b=>!!b.closest('details.mc-advanced'))).toBe(true);
 await page.getByText('Nâng cao',{exact:true}).click();await expect(diag).toBeVisible();
});
test('"Nâng cao" starts open when an engine is set to Python',async({page})=>{
 await open(page,7910,1440,1000,{tts:'python'});
 await expect(page.locator('details.mc-advanced')).toHaveAttribute('open','');
 await expect(page.locator('.engine-rows label').filter({hasText:/^Đọc/}).locator('select')).toHaveValue('python');
});
test('the panel the user opened stays open when the last non-default engine goes back to auto',async({page})=>{
 await open(page,7910);
 await page.getByText('Nâng cao',{exact:true}).click();
 const select=page.locator('.engine-rows label').filter({hasText:/^Đọc/}).locator('select');
 await select.selectOption('python');await expect(select).toHaveValue('python');
 await select.selectOption('auto');await expect(select).toHaveValue('auto');
 await expect(page.locator('details.mc-advanced')).toHaveJSProperty('open',true);await expect(select).toBeVisible(); // focus is not asserted: every select is disabled while a save runs (busy), which drops focus with or without the fold
});
test('before the first list of packs arrives the section says it is looking, with no card and no empty fold',async({page})=>{
 await open(page,null,1440,1000,{},true);
 await expect(page.locator('section.first').getByText('Đang xem máy đã có những gói nào…')).toBeVisible();
 await expect(page.locator('.model-grid')).toHaveCount(0);await expect(page.locator('details.mc-more')).toHaveCount(0);
});
test('the badge comes after the heading in the DOM and sits inside the card, under the name and clear of the button',async({page})=>{
 await open(page,3900);
 const c=card(page,'vieneu-v3'),h=c.getByRole('heading',{level:3}),b=c.locator('.mc-badge');
 await expect(c.locator('h3 ~ .mc-badge')).toHaveCount(1);
 const [cb,hb,bb,gb]=[await c.boundingBox(),await h.boundingBox(),await b.boundingBox(),await c.getByRole('button',{name:'Tải gói',exact:true}).boundingBox()];
 expect(bb!.y).toBeGreaterThanOrEqual(hb!.y+hb!.height);expect(bb!.y+bb!.height).toBeLessThanOrEqual(cb!.y+cb!.height);expect(bb!.x).toBeGreaterThanOrEqual(cb!.x);expect(bb!.x+bb!.width).toBeLessThanOrEqual(gb!.x);
});
