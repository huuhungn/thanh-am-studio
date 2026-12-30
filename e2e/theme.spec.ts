import {test,expect,type Page} from '@playwright/test';
import {readFileSync} from 'node:fs';
// A stored theme marks a user of an earlier version, who first gets the changelog; here that version has been seen.
const VERSION=JSON.parse(readFileSync('package.json','utf8')).version;
test.beforeEach(({page})=>page.addInitScript(v=>localStorage.setItem('thanh-am-seen-version',v),VERSION));
// The choice is made in the settings; each test starts on the start page, so it goes there first (and again after a reload).
const settings=(page:Page)=>page.getByRole('button',{name:'Cài đặt',exact:true}).click();
const choice=(page:Page,name:'Theo hệ thống'|'Sáng'|'Tối'|'Tương phản cao')=>page.getByRole('group',{name:'Giao diện'}).getByRole('button',{name,exact:true});
test('the theme follows the system live until a fixed choice is made, and the choice persists',async({page})=>{
 await page.emulateMedia({colorScheme:'dark'});await page.goto('/');await settings(page);
 const system=choice(page,'Theo hệ thống'),light=choice(page,'Sáng'),dark=choice(page,'Tối');
 await expect(page.locator('html')).toHaveAttribute('data-theme','dark');await expect(system).toHaveAttribute('aria-pressed','true');
 await page.emulateMedia({colorScheme:'light'});await expect(page.locator('html')).toHaveAttribute('data-theme','light');
 await page.emulateMedia({colorScheme:'dark'});await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 await light.click();await expect(page.locator('html')).toHaveAttribute('data-theme','light');await expect(light).toHaveAttribute('aria-pressed','true');await expect(system).toHaveAttribute('aria-pressed','false');
 await page.reload();await expect(page.locator('html')).toHaveAttribute('data-theme','light');await settings(page);await expect(light).toHaveAttribute('aria-pressed','true');
 await page.emulateMedia({colorScheme:'light'});await dark.click();await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 await page.emulateMedia({colorScheme:'dark'});await page.emulateMedia({colorScheme:'light'});await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 await page.reload();await expect(page.locator('html')).toHaveAttribute('data-theme','dark');await settings(page);await expect(dark).toHaveAttribute('aria-pressed','true');
 await system.click();await expect(page.locator('html')).toHaveAttribute('data-theme','light');await page.emulateMedia({colorScheme:'dark'});await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 await page.reload();await settings(page);await expect(system).toHaveAttribute('aria-pressed','true');await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
});
for(const [stored,os,name] of [['dark','light','Tối'],['light','dark','Sáng']] as const)test(`a stored ${stored} choice from before the system option keeps working against a ${os} system`,async({page})=>{
 await page.emulateMedia({colorScheme:os});await page.addInitScript(v=>localStorage.setItem('thanh-am-theme',v),stored);await page.goto('/');
 await expect(page.locator('html')).toHaveAttribute('data-theme',stored);await settings(page);await expect(choice(page,name)).toHaveAttribute('aria-pressed','true');
});
test('the four theme buttons fit a narrow window and work there',async({page})=>{
 await page.setViewportSize({width:640,height:800});await page.goto('/');await settings(page);await choice(page,'Tối').scrollIntoViewIfNeeded();
 for(const name of ['Theo hệ thống','Sáng','Tối','Tương phản cao'] as const){const b=await choice(page,name).boundingBox();expect(b).not.toBeNull();expect(b!.x).toBeGreaterThanOrEqual(0);expect(b!.x+b!.width).toBeLessThanOrEqual(640);expect(b!.y+b!.height).toBeLessThanOrEqual(800);}
 await choice(page,'Tối').click();await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 expect(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);
});
test('a stored dark choice is on the root before the first frame, even against a light system',async({page})=>{
 await page.emulateMedia({colorScheme:'light'});
 await page.addInitScript(()=>{localStorage.setItem('thanh-am-theme','dark');const w=window as unknown as Record<string,unknown>,theme=()=>document.documentElement.dataset.theme??'none';document.addEventListener('DOMContentLoaded',()=>{w.atLoaded=theme();});const frame=()=>{if(document.body?.querySelector('#root > *'))w.atFirstPaint=theme();else requestAnimationFrame(frame);};requestAnimationFrame(frame);});
 await page.goto('/');await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 expect(await page.evaluate(()=>{const w=window as unknown as Record<string,unknown>;return [w.atLoaded,w.atFirstPaint];})).toEqual(['dark','dark']);
});
for(const stored of ['system','bogus'])test(`a stored "${stored}" value follows the system from the first frame`,async({page})=>{
 await page.emulateMedia({colorScheme:'dark'});
 await page.addInitScript(v=>{localStorage.setItem('thanh-am-theme',v);const w=window as unknown as Record<string,unknown>;document.addEventListener('DOMContentLoaded',()=>{w.atLoaded=document.documentElement.dataset.theme??'none';});},stored);
 await page.goto('/');await expect(page.locator('html')).toHaveAttribute('data-theme','dark');expect(await page.evaluate(()=>(window as unknown as Record<string,unknown>).atLoaded)).toBe('dark');
 await settings(page);await expect(choice(page,'Theo hệ thống')).toHaveAttribute('aria-pressed','true');
 await page.emulateMedia({colorScheme:'light'});await expect(page.locator('html')).toHaveAttribute('data-theme','light');
});
