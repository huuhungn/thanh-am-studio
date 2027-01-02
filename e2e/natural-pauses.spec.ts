import {test,expect} from '@playwright/test';
// New passages rest for lengths of their own; one button gives a whole project natural pauses and one an even pause, each with an Undo.
const gaps=(page:import('@playwright/test').Page)=>page.evaluate(()=>(JSON.parse(localStorage.getItem('thanh-am-preview-projects-v1')??'[]')[0]?.segments??[]).map((s:{gap_ms:number})=>s.gap_ms));
test('new passages get natural pauses, and the whole text can rest evenly and naturally again',async({page})=>{
 await page.goto('/');await page.getByRole('textbox',{name:'Nội dung cần đọc'}).fill('Câu một.\nCâu hai.\n***\nCâu ba.\nCâu bốn.');await page.getByRole('button',{name:'Thêm vào bài'}).click();
 await expect(page.getByRole('textbox',{name:'Nội dung đoạn 4'})).toHaveValue('Câu bốn.');await expect.poll(async()=>(await gaps(page)).length).toBe(4);
 const natural=await gaps(page);expect(natural.every((g:number,i:number)=>g!==natural[i+1])).toBe(true);expect(Math.max(...natural)).toBe(natural[1]); // the scene break rests longest
 await page.getByText('Chỉnh âm',{exact:true}).click();const gap=page.getByLabel('Nghỉ sau (ms)'),all=page.getByRole('group',{name:'Nghỉ giữa các đoạn của cả bài'}),toast=page.locator('.toast');
 // The panel moves with the width, and a number half typed would go with it: wait until it is there.
 const resize=async(width:number)=>{await page.setViewportSize({width,height:900});await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));await expect(gap).toBeVisible();};
 for(const width of [1440,320]){await resize(width);const [a,b]=await Promise.all(['Tự nhiên','Đều như đoạn này'].map(async name=>(await all.getByRole('button',{name}).boundingBox())!));expect(a.x+a.width<=b.x||a.y+a.height<=b.y,`the two buttons lie apart at ${width} px: ${JSON.stringify([a,b])}`).toBe(true);}
 await resize(1280);
 await gap.fill('450');await gap.press('Enter');await all.getByRole('button',{name:'Đều như đoạn này'}).click();
 await expect.poll(()=>gaps(page)).toEqual([450,450,450,450]);
 await toast.getByRole('button',{name:'Hoàn tác',exact:true}).click();await expect.poll(async()=>new Set(await gaps(page)).size).toBeGreaterThan(1);
 await all.getByRole('button',{name:'Tự nhiên'}).click();await expect(toast).toContainText('nghỉ tự nhiên');
 await expect.poll(async()=>{const now=await gaps(page);return now.length===4&&natural.every((g:number,i:number)=>i===1||now[i]===g)&&now[1]!==450;}).toBe(true); // a project does not keep where a scene ended, so that one rests as a paragraph
});
