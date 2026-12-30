import {test,expect,type Locator,type Page} from '@playwright/test';
// Two segments (the first with a voice) and two transcript lines, kept by the browser preview.
const PROJECT=()=>{const now=new Date().toISOString(),take={id:'t1',asset_id:'a1',path:'t1.wav',duration_ms:4100,sample_rate:44100,created_at:now};
 const segment=(id:string,takes:object[])=>({id,text:`Câu ${id}.`,normalized_text:`Câu ${id}.`,voice_id:null,speaker:'Người dẫn',gap_ms:300,takes,selected_take_id:takes.length?'t1':null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0});
 return {id:'p1',name:'Dấu phẩy',updated_at:now,revision:1,segments:[segment('1',[take]),segment('2',[])],transcript:[{id:'r1',start_ms:1250,end_ms:3500,text:'Xin chào'},{id:'r2',start_ms:9200,end_ms:10000,text:'Tạm biệt'}],dictionary:{},source_asset_id:null};};
const openProject=async(page:Page)=>{
 await page.goto('/');await page.evaluate(p=>localStorage.setItem('thanh-am-preview-projects-v1',JSON.stringify([p])),PROJECT());await page.reload();
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();await expect(page.getByRole('textbox',{name:'Nội dung đoạn 1',exact:true})).toBeVisible();
};
const dark=async(page:Page)=>{await page.locator('.topbar').getByRole('button',{name:'Cài đặt',exact:true}).click();await page.getByRole('group',{name:'Giao diện'}).getByRole('button',{name:'Tối',exact:true}).click();await expect(page.locator('html')).toHaveAttribute('data-theme','dark');};
// WCAG contrast of two computed colours; a missing token resolves to the inherited colour, so callers first check that it is defined.
const ratio=(a:string,b:string)=>{const lum=(c:string)=>{const [r,g,b]=c.match(/[\d.]+/g)!.slice(0,3).map(v=>{const x=Number(v)/255;return x<=0.03928?x/12.92:((x+0.055)/1.055)**2.4;});return 0.2126*r+0.7152*g+0.0722*b;};const [x,y]=[lum(a),lum(b)].sort((p,q)=>q-p);return (x+0.05)/(y+0.05);};
const tokens=(page:Page,names:string[])=>page.evaluate(names=>{const probe=document.createElement('i');document.body.append(probe);const root=getComputedStyle(document.documentElement);
 const out=Object.fromEntries(names.map(n=>{probe.style.color=`var(${n})`;return [n,root.getPropertyValue(n).trim()?getComputedStyle(probe).color:''];}));probe.remove();return out;},names);
// The colours an element draws its outline and border with, and what is behind it: the first ancestor with a visible background.
const colours=(target:Locator)=>target.evaluate(el=>{let p=el.parentElement;while(p&&/^rgba\(.*,\s*0\)$|^transparent$/.test(getComputedStyle(p).backgroundColor))p=p.parentElement;const s=getComputedStyle(el);
 return {outline:`${s.outlineStyle} ${s.outlineWidth}`,outlineColor:s.outlineColor,border:s.borderTopColor,background:s.backgroundColor,behind:getComputedStyle(p??document.documentElement).backgroundColor};});
test('the top bar of a narrow window names every page, marks the current one and leads to the theme choice',async({page})=>{
 await page.setViewportSize({width:800,height:700});await page.goto('/');
 const nav=page.locator('.topbar');
 for(const name of ['Đọc','Chép lời']){const button=nav.getByRole('button',{name,exact:true});await expect(button).toBeVisible();const word=await button.getByText(name,{exact:true}).boundingBox();expect(word!.width,`${name} is written out`).toBeGreaterThan(20);}
 for(const name of ['Thư viện','Cài đặt','Hàng đợi']){const button=nav.getByRole('button',{name,exact:true});await expect(button).toBeVisible();await expect(button).toHaveAttribute('title',name);} // icons only at this width
 await expect(nav.getByRole('button',{name:'Đọc',exact:true})).toHaveAttribute('aria-current','page');
 for(const name of ['Chép lời','Thư viện','Cài đặt']){await nav.getByRole('button',{name,exact:true}).click();await expect(nav.getByRole('button',{name,exact:true})).toHaveAttribute('aria-current','page');await expect(nav.locator('[aria-current]')).toHaveCount(1);}
 await dark(page);
});
test('muted text, success text, error text, input borders and the focus ring keep AA contrast in both themes',async({page})=>{
 await openProject(page);await page.getByText('Chỉnh âm',{exact:true}).click();
 const bgs=['--bg','--paper','--surface','--sound-soft'],input=page.getByLabel('Nghỉ sau (ms)');
 for(const theme of ['light','dark']){
  await expect(page.locator('html')).toHaveAttribute('data-theme',theme);
  const c=await tokens(page,['--muted','--ok','--danger','--danger-soft',...bgs]);for(const [n,v] of Object.entries(c))expect(v,`${n} is defined, ${theme}`).not.toBe('');
  for(const [fg,on] of [['--muted',bgs],['--ok',bgs],['--danger',['--bg','--paper','--surface','--danger-soft']]] as const)for(const bg of on)expect(ratio(c[fg],c[bg]),`${fg} on ${bg}, ${theme}`).toBeGreaterThanOrEqual(4.5);
  const box=await colours(input);expect(Math.min(ratio(box.border,box.background),ratio(box.border,box.behind)),`input border ${box.border} in ${box.background} on ${box.behind}, ${theme}`).toBeGreaterThanOrEqual(3);
  // After a Tab the keyboard is the input mode, so moving focus by script still shows :focus-visible: once in the top bar, once on the page.
  await page.keyboard.press('Tab');
  for(const target of [page.getByRole('button',{name:'Đọc',exact:true}),page.getByRole('button',{name:'Dán nhiều đoạn',exact:true})]){
   await target.focus();const ring=await colours(target);expect(ring.outline,`focus ring style, ${theme}`).toBe('solid 2px');
   expect(ratio(ring.outlineColor,ring.behind),`focus ring ${ring.outlineColor} on ${ring.behind}, ${theme}`).toBeGreaterThanOrEqual(3);
  }
  if(theme==='light'){await dark(page);await page.getByRole('button',{name:'Đọc',exact:true}).click();}
 }
});
test('each speaker colour keeps AA contrast on its tint and, as the colour of a name, on the page and on a hovered row, in both themes',async({page})=>{
 await page.goto('/');
 const slots=[0,1,2,3,4,5,6,7],names=['--bg','--surface',...slots.flatMap(n=>[`--spk-${n}`,`--spk-${n}-soft`])];
 for(const theme of ['light','dark']){
  await expect(page.locator('html')).toHaveAttribute('data-theme',theme);
  const c=await tokens(page,names);for(const [n,v] of Object.entries(c))expect(v,`${n} is defined, ${theme}`).not.toBe('');
  for(const n of slots){expect(ratio(c[`--spk-${n}`],c[`--spk-${n}-soft`]),`--spk-${n} on its tint, ${theme}`).toBeGreaterThanOrEqual(4.5);for(const bg of ['--bg','--surface'])expect(ratio(c[`--spk-${n}`],c[bg]),`--spk-${n} on ${bg}, ${theme}`).toBeGreaterThanOrEqual(4.5);}
  if(theme==='light')await dark(page);
 }
});
test('lengths and times use the Vietnamese decimal comma and transcript play buttons say what they do',async({page})=>{
 await openProject(page);
 await expect(page.locator('.dock-time')).toHaveText('4,1 giây');
 await expect(page.getByRole('combobox',{name:'Bản đọc đang dùng'}).locator('option',{hasText:'Bản 1'})).toHaveText('Bản 1 · 4,1 giây');
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();
 const play=page.getByRole('button',{name:/^Phát từ /});await expect(play).toHaveCount(2);
 await expect(play.nth(0)).toHaveAccessibleName('Phát từ 00:00:01,250');const times=page.locator('.tr-time');await expect(times.nth(0)).toHaveText('0:01');await expect(times.nth(0)).toHaveAccessibleName('0:01,250 – 0:03,500');await expect(times.nth(1)).toHaveText('0:09');await expect(times.nth(1)).toHaveAccessibleName('0:09,200 – 0:10,000');
});
test('the add-content dialog keeps Tab inside, makes the page inert and gives focus back to its opener',async({page})=>{
 await openProject(page);
 const opener=page.getByRole('button',{name:'Dán nhiều đoạn',exact:true});await opener.click();
 const dialog=page.getByRole('dialog',{name:'Dán nhiều đoạn'});await expect(dialog.getByRole('textbox',{name:'Nội dung cần thêm'})).toBeFocused();
 await expect(page.locator('.topbar')).toHaveJSProperty('inert',true);
 const inside=()=>page.evaluate(()=>!!document.activeElement?.closest('[role=dialog]'));
 for(let i=0;i<6;i++){await page.keyboard.press('Tab');expect(await inside(),`Tab ${i+1}`).toBe(true);}
 for(let i=0;i<6;i++){await page.keyboard.press('Shift+Tab');expect(await inside(),`Shift+Tab ${i+1}`).toBe(true);}
 await page.keyboard.press('Escape');
 await expect(dialog).toHaveCount(0);await expect(opener).toBeFocused();await expect(page.locator('.topbar')).toHaveJSProperty('inert',false);
 // The close button returns focus the same way.
 await opener.click();await dialog.getByRole('button',{name:'Đóng dán nhiều đoạn'}).click();await expect(dialog).toHaveCount(0);await expect(opener).toBeFocused();
});
