import {test,expect} from '@playwright/test';
import type {Locator,Page} from '@playwright/test';
// Guards of the paste listener of the empty page (Start.tsx): a paste is left to the browser in a field, under a dialog, and on other pages; otherwise it lands in the box.
// Same synthetic paste as smart-paste.spec.ts: dispatchEvent returns false only when the app called preventDefault().
const paste=(target:Locator,text:string)=>target.evaluate((el,text)=>{const dt=new DataTransfer();dt.setData('text/plain',text);return el.dispatchEvent(new ClipboardEvent('paste',{clipboardData:dt,bubbles:true,cancelable:true}));},text);
const box=(page:Page)=>page.getByRole('textbox',{name:'Nội dung cần đọc'}),sheet=(page:Page)=>page.getByRole('dialog',{name:'Phím tắt'});
const CAST='Mai: Chào anh.\nHùng – Chào em.';
const emptyScript=async(page:Page)=>{await page.goto('/');await expect(box(page)).toBeVisible();};

test('on the empty page, a cast pasted into a field is left to the browser',async({page})=>{
 await emptyScript(page);await box(page).fill('Mai - Chào\nHùng - Ừ');
 for(const field of [box(page),page.getByRole('checkbox',{name:'Đọc theo vai, không đọc tên ở đầu dòng'})])expect(await paste(field,CAST)).toBe(true);
 await expect(box(page)).toHaveValue('Mai - Chào\nHùng - Ừ');
});
test('on the empty page, a paste while a dialog is open changes nothing behind it',async({page})=>{
 await emptyScript(page);
 await page.getByRole('button',{name:'Cài đặt',exact:true}).focus();await page.keyboard.press('Shift+Slash');await expect(sheet(page)).toBeVisible();
 expect(await paste(page.locator('body'),CAST)).toBe(true);
 await expect(sheet(page)).toBeVisible();await expect(box(page)).toHaveValue('');
});
test('on another page with no script, a paste outside a field goes nowhere',async({page})=>{
 await emptyScript(page);
 await page.getByRole('button',{name:'Chép lời',exact:true}).click();await expect(page.locator('.topbar [aria-current=page]')).toHaveText('Chép lời');
 expect(await paste(page.locator('body'),CAST)).toBe(true);
 await page.getByRole('button',{name:'Đọc',exact:true}).first().click();await expect(box(page)).toHaveValue('');
});
// An IME can paste a single composed character ("â") outside a field: that is not a script, so it is left alone; two or more words (NBSP included) are.
const compose=(page:Page,type:'compositionstart'|'compositionend')=>page.evaluate(type=>{document.body.dispatchEvent(new CompositionEvent(type,{bubbles:true}));},type);

test('on the empty page, a single composed character pasted outside a field is left alone',async({page})=>{
 await emptyScript(page);
 expect(await paste(page.locator('body'),'â')).toBe(true);
 await expect(box(page)).toHaveValue('');
});
test('on the empty page, a paste during an IME composition is left alone, and one after it ends lands in the box',async({page})=>{
 await emptyScript(page);
 await compose(page,'compositionstart');
 expect(await paste(page.locator('body'),CAST)).toBe(true);await expect(box(page)).toHaveValue('');
 await compose(page,'compositionend');
 expect(await paste(page.locator('body'),CAST)).toBe(false);await expect(box(page)).toHaveValue(CAST);
});
test('on the empty page, two words separated by a no-break space land in the box',async({page})=>{
 await emptyScript(page);
 expect(await paste(page.locator('body'),'Chào\u00a0bạn')).toBe(false);
 await expect(box(page)).toHaveValue('Chào\u00a0bạn');
});
test('on the empty page, one word pasted outside a field is left alone',async({page})=>{
 await emptyScript(page);
 expect(await paste(page.locator('body'),'Chào')).toBe(true);
 await expect(box(page)).toHaveValue('');
});
test('on the empty page, a "Tên - lời" cast pasted outside a field lands in the box',async({page})=>{
 await emptyScript(page);
 expect(await paste(page.locator('body'),'Mai - Chào\nHùng - Ừ')).toBe(false);
 await expect(box(page)).toHaveValue('Mai - Chào\nHùng - Ừ');
});
test('on the empty page, losing window focus mid-composition does not leave pastes blocked',async({page})=>{
 await emptyScript(page);
 await compose(page,'compositionstart');await page.evaluate(()=>{window.dispatchEvent(new Event('blur'));});
 expect(await paste(page.locator('body'),CAST)).toBe(false);await expect(box(page)).toHaveValue(CAST);
});
test('on the empty page, a single word with surrounding whitespace is left alone',async({page})=>{
 await emptyScript(page);
 for(const text of ['â\n',' Chào '])expect(await paste(page.locator('body'),text)).toBe(true);
 await expect(box(page)).toHaveValue('');
});
