// The reading key against real applications: node e2e/desktop/hotkey.mjs <vang.exe> <out dir>. It needs the visible desktop and the voice
// pack in the app's data folder, and it types into the windows it opens, so run it only while nobody uses the PC.
import {spawn,execFile} from 'node:child_process';
import {promisify} from 'node:util';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {chromium} from '@playwright/test';
const [exe,out]=process.argv.slice(2),port=9377,ps1=path.join(path.dirname(fileURLToPath(import.meta.url)),'hotkey.ps1');fs.mkdirSync(out,{recursive:true});
const ps=(...args)=>promisify(execFile)('powershell',['-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',ps1,...args]).then(r=>r.stdout.trim());
const wait=ms=>new Promise(r=>setTimeout(r,ms)),until=async(f,ms,what)=>{for(const end=Date.now()+ms;Date.now()<end;await wait(40)){const v=await f();if(v)return v;}throw Error(`timed out: ${what}`);};
const kids=[],start=(cmd,args,opt)=>{const p=spawn(cmd,args,{stdio:'ignore',...opt});kids.push(p);return p;};let failed=0,browser;
const report=(ok,name,detail='')=>{if(!ok)failed++;console.log(`${ok?'PASS':'FAIL'} ${name} ${detail}`);};
const readerPage=()=>browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().includes('reader.html'));
const line=async()=>{try{return await readerPage()?.locator('.reader p').textContent({timeout:300})??'';}catch{return '';}};
// Closed, or hidden until the next press where the voice stays in memory; a reading that begins shows these words for a moment too.
const waits=async()=>!readerPage()||await line()==='Đang lấy chữ…',gone=async()=>await waits()&&(await wait(500),await waits());
const sounding=async()=>{try{return await readerPage()?.getByRole('button',{name:'Tạm dừng'}).isVisible();}catch{return false;}};
const text=name=>`Câu của ${name} rất ngắn. ${'Câu sau dài hơn một chút để giọng đọc còn nói khi bấm phím lần nữa. '.repeat(4)}`.trim();
const file=(name,body)=>{const f=path.join(out,name);fs.writeFileSync(f,body);return f;};
async function check(name,target,select){
 const before=await ps('-Clip');if(select){await ps('-Press',select,...target);await wait(300);}
 const t0=performance.now();await ps('-Press','^%g',...target);
 try{
  await until(async()=>(await line()).startsWith(`Câu của ${name}`),6000,'the words');await until(sounding,45000,'the voice');report(true,`${name}: reads the selection`,`${Math.round(performance.now()-t0)} ms to the voice, PowerShell's start included`);
  await readerPage().screenshot({path:path.join(out,`${name}.png`)});
  report(await ps('-Clip')===before,`${name}: the clipboard is as it was`);
  await ps('-Press','^%g',...target);await until(gone,6000,'the reader to close');report(true,`${name}: the key again stops it`);
  report(await ps('-Clip')===before,`${name}: and still after that press`);
 }catch(e){report(false,name,`${e.message}; shown: ${(await line()).slice(0,80)}`);await readerPage()?.getByRole('button',{name:'Đóng'}).click().catch(()=>{});}
}
try{
 start(exe,[],{env:{...process.env,VANG_E2E_CDP_PORT:String(port)}});
 browser=await until(()=>chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(()=>null),30000,'the app');
 const main=await until(()=>browser.contexts().flatMap(c=>c.pages()).find(p=>!p.url().includes('reader.html')&&p.url().startsWith('http')),10000,'the main window');
 await main.locator('.topbar').first().waitFor();await wait(1500);
 report(await main.evaluate(()=>window.__TAURI_INTERNALS__.invoke('read_active')),'the key is registered');
 const copy=start('powershell',['-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',ps1,'-Target',file('copy.txt',text('CopyOnly'))]);await wait(3000);// Twice: the second time Vang itself was the last to fill the clipboard.
 for(let i=0;i<2;i++)await check('CopyOnly',['-Title','Vang hotkey target']);copy.kill();
 file('vang-hotkey-notepad.txt',text('Notepad'));start('notepad',[path.join(out,'vang-hotkey-notepad.txt')]);await wait(3000);await check('Notepad',['-Title','*vang-hotkey-notepad*'],'^a');
 const edge=['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe','C:/Program Files/Google/Chrome/Application/chrome.exe'].find(f=>fs.existsSync(f)),html=file('page.html',`<meta charset="utf-8"><title>vang-hotkey-edge</title><p>${text('Edge')}</p>`);
 start(edge,[`--user-data-dir=${path.join(out,'edge')}`,'--no-first-run',`--app=${pathToFileURL(html)}`]);await wait(5000);await check('Edge',['-Title','*vang-hotkey-edge*'],'^a');
 // A click-free page with nothing selected.
 file('empty.html','<meta charset="utf-8"><title>vang-hotkey-empty</title>');start(edge,[`--user-data-dir=${path.join(out,'edge')}`,`--app=${pathToFileURL(path.join(out,'empty.html'))}`]);await wait(2500);
 await ps('-Press','^%g','-Title','*vang-hotkey-empty*');await until(async()=>(await line()).startsWith('Không thấy chữ'),6000,'the message').then(()=>report(true,'nothing selected: says so'),e=>report(false,'nothing selected',e.message));
 await until(gone,6000,'the message to go').then(()=>report(true,'the message goes away'),e=>report(false,'the message goes away',e.message));
}catch(e){report(false,'run',String(e));}
finally{
 await promisify(execFile)('powershell',['-NoProfile','-Command',"Get-Process | ? {$_.MainWindowTitle -like '*vang-hotkey-*' -or $_.MainWindowTitle -eq 'Vang hotkey target'} | Stop-Process -Force"]).catch(()=>{});
 for(const k of kids)spawn('taskkill',['/PID',String(k.pid),'/T','/F'],{stdio:'ignore'});await wait(1000);console.log(failed?`${failed} failed`:'all passed');process.exit(failed?1:0);
}
