import {test,expect} from '@playwright/test';
import {expectHeard,listen} from './heard';
import {readFileSync} from 'node:fs';
const {version}=JSON.parse(readFileSync('package.json','utf8')),next=version.replace(/\d+$/,(n:string)=>String(+n+1));
// A desktop bridge whose update feed the test controls; event callbacks are kept so the test can fire window and progress events.
const mock=(o:{found:any;fail?:string;badPackage?:boolean;cut?:boolean;full?:boolean;noInstaller?:boolean;seen?:string;theme?:boolean;installing?:string;jobs?:any[];project?:boolean;hidden?:boolean})=>{
 const w=window as any,calls:any[]=[],callbacks:any[]=[];w.isTauri=true;w.__calls=calls;
 if(!sessionStorage.getItem('seeded')){if(o.seen)localStorage.setItem('thanh-am-seen-version',o.seen);if(o.theme)localStorage.setItem('thanh-am-theme','light');sessionStorage.setItem('seeded','1');}
 w.__fire=(event:string,payload:any)=>{for(const c of calls)if(c.cmd==='plugin:event|listen'&&c.args.event===event)callbacks[c.args.handler]?.({event,id:1,payload});};
 const seg={id:'1',text:'Xin chào.',normalized_text:'Xin chào.',voice_id:null,speaker:'Người dẫn',gap_ms:300,takes:[],selected_take_id:null,trim_start_ms:0,trim_end_ms:null,fade_in_ms:0,fade_out_ms:0,gain_db:0};
 let project:any={id:'p1',name:'Cập nhật',updated_at:new Date().toISOString(),revision:1,segments:[seg],transcript:[],dictionary:{},source_asset_id:null};
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:(cb:any)=>callbacks.push(cb)-1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string,args:any)=>{calls.push({cmd,args});switch(cmd){
   case 'list_jobs':return o.jobs??[];case 'list_projects':return o.project?[project]:[];case 'load_project':return project;case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   case 'save_project':project={...args.project,revision:args.project.revision+1};return project;
   case 'plugin:window|is_visible':return !o.hidden;
   case 'update_last_install':return o.installing??null;
   case 'update_check':if(w.__holdCheck)await w.__holdCheck;if(w.__fail??o.fail)throw w.__fail??o.fail;return w.__found??o.found;
   case 'update_stop':w.__stop?.('UPDATE_STOPPED');return null;
   case 'update_install':if(o.noInstaller)throw 'The system cannot find the file specified. (os error 2)';return null;
   case 'update_download':if(w.__hold)await w.__hold;if(w.__cut??o.cut)throw 'error decoding response body';if(o.full)throw 'There is not enough space on the disk. (os error 112)';if(o.badPackage)throw 'the signature verification failed: InvalidSignature';return w.__found??o.found;default:return null;}}};
};
const commands=(page:any,cmd:string)=>page.evaluate((c:string)=>(window as any).__calls.filter((x:any)=>x.cmd===c).map((x:any)=>x.args),cmd);
const order=(page:any)=>page.evaluate(()=>(window as any).__calls.map((x:any)=>x.cmd).filter((c:string)=>c==='save_project'||c==='update_install'));

test('what is new opens once after an update and lists only the versions since the last one seen',async({page})=>{
 await page.addInitScript(mock,{found:null,seen:'1.0.9'});await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Có gì mới'});
 await expect(dialog).toBeVisible();await expect(dialog.getByRole('heading',{name:new RegExp(`^Bản ${version.replace(/\./g,'\\.')}`)})).toBeVisible();await expect(dialog.getByRole('heading',{name:/^Bản 1\.0\.10/})).toBeVisible();await expect(dialog.getByRole('heading',{name:/^Bản 1\.0\.9/})).toHaveCount(0);
 await expect(dialog.getByRole('button',{name:'Đóng Có gì mới'})).toBeFocused();await page.keyboard.press('Escape');await expect(dialog).toHaveCount(0);
 await page.reload();await page.waitForTimeout(500);await expect(dialog).toHaveCount(0);
 await page.getByRole('button',{name:'Cài đặt'}).click();await page.getByRole('button',{name:'Có gì mới'}).click();
 await expect(dialog.getByRole('heading',{name:/^Bản 1\.0\.7/})).toBeVisible();await dialog.getByRole('button',{name:'Đã hiểu'}).click();await expect(dialog).toHaveCount(0);
});

test('someone updating from a version that did not record what they saw still gets this version\'s changes',async({page})=>{
 await page.addInitScript(mock,{found:null,theme:true});await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Có gì mới'});await expect(dialog).toBeVisible();
 await expect(dialog.getByRole('heading',{name:/^Bản /})).toHaveCount(1);await expect(dialog.getByRole('heading',{name:new RegExp(`^Bản ${version.replace(/\./g,'\\.')}`)})).toBeVisible();
});

test('a newer release downloads in the background, shows its notes and installs on close',async({page})=>{
 await listen(page);await page.addInitScript(mock,{found:{version:next,notes:'- Sửa lỗi xuất phụ đề\n- Thêm giọng mới',date:null}});await page.goto('/');
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible({timeout:10000});await expectHeard(page,`Bản ${next} đã tải xong.`);
 await page.getByRole('button',{name:'Cài đặt'}).click();await expect(page.locator('.alert.update')).toHaveCount(0);await page.getByRole('button',{name:'Đọc',exact:true}).click();await expect(page.locator('.alert.update')).toBeVisible();await expectHeard(page,'Vang sẽ cài khi bạn đóng cửa sổ.');
 await page.getByRole('button',{name:'Có gì mới'}).click();const dialog=page.getByRole('dialog',{name:'Có gì mới'});
 await expect(dialog.getByText('Sửa lỗi xuất phụ đề')).toBeVisible();await expect(dialog.getByText('Thêm giọng mới')).toBeVisible();await dialog.getByRole('button',{name:'Đã hiểu'}).click();
 // Closing the window asks first; "later" closes without installing, "install" runs the installer without reopening the app.
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));
 const ask=page.getByRole('dialog',{name:`Cài bản ${next} rồi đóng?`});await expect(ask).toBeVisible();await expect(ask.getByRole('button',{name:'Quay lại Vang'})).toBeFocused();
 await page.keyboard.press('Escape');await expect(ask).toHaveCount(0);expect(await commands(page,'plugin:window|destroy')).toHaveLength(0);
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));await ask.getByRole('button',{name:'Đóng, để lần sau'}).click();
 await expect.poll(()=>commands(page,'plugin:window|destroy')).toHaveLength(1);expect(await commands(page,'update_install')).toEqual([]);
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));await ask.getByRole('button',{name:'Cài và đóng'}).click();
 await expect.poll(()=>commands(page,'update_install')).toEqual([{restart:false}]);
});

test('a downloaded release is announced by Windows only while the window is hidden',async({page,browser})=>{
 const found={version:next,notes:'- Sửa lỗi xuất phụ đề',date:null},hidden=await (await browser.newContext()).newPage();
 await page.addInitScript(mock,{found});await hidden.addInitScript(mock,{found,hidden:true});await Promise.all([page.goto('/'),hidden.goto('/')]);
 await expect.poll(async()=>(await commands(hidden,'plugin:notification|notify')).map((a:any)=>a.options.title),{timeout:10000}).toEqual([`Vang ${next} đã tải xong`]);
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong`)).toBeVisible({timeout:10000});await expect.poll(async()=>(await commands(page,'plugin:window|is_visible')).length).toBe(1);expect(await commands(page,'plugin:notification|notify')).toEqual([]);
 await hidden.context().close();
});

test('Escape closes the update dialogs after a click on their text moved focus to the page',async({page})=>{
 await page.addInitScript(mock,{found:{version:next,notes:'- Sửa lỗi xuất phụ đề',date:null},seen:'1.0.9'});await page.goto('/');
 const dialog=page.getByRole('dialog',{name:'Có gì mới'});await expect(dialog).toBeVisible();
 await dialog.getByRole('listitem').first().click();await expect(page.locator('body')).toBeFocused();
 await page.keyboard.press('Escape');await expect(dialog).toHaveCount(0);
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong`)).toBeVisible({timeout:10000});
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));
 const ask=page.getByRole('dialog',{name:`Cài bản ${next} rồi đóng?`});await expect(ask).toBeVisible();
 await ask.getByText('Bản cập nhật đã tải xong').click();await expect(page.locator('body')).toBeFocused();
 await page.keyboard.press('Escape');await expect(ask).toHaveCount(0);expect(await commands(page,'plugin:window|destroy')).toHaveLength(0);expect(await commands(page,'update_install')).toEqual([]);
});

test('Escape closes only the top dialog when the install question opens over the add-content dialog',async({page})=>{
 await page.addInitScript(mock,{found:{version:next,notes:'- Sửa lỗi',date:null},project:true});await page.goto('/');
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong`)).toBeVisible({timeout:10000});
 await page.getByRole('button',{name:'Dán nhiều đoạn',exact:true}).click();const content=page.getByRole('dialog',{name:'Dán nhiều đoạn'});await expect(content).toBeVisible();
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));
 const ask=page.getByRole('dialog',{name:`Cài bản ${next} rồi đóng?`});await expect(ask).toBeVisible();
 await page.keyboard.press('Escape');await expect(ask).toHaveCount(0);await expect(content).toBeVisible();
 await page.keyboard.press('Escape');await expect(content).toHaveCount(0);expect(await commands(page,'update_install')).toEqual([]);
});

test('install now saves the open project first, then restarts into the new version; a background download shows its progress in Settings only',async({page})=>{
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null},project:true});
 await page.addInitScript(()=>{const w=window as any;w.__hold=new Promise(r=>w.__release=r);});
 await page.goto('/');await expect.poll(()=>commands(page,'update_download'),{timeout:10000}).toHaveLength(1);await expect(page.locator('.alert')).toHaveCount(0);
 await page.getByRole('button',{name:'Cài đặt'}).click();await expect(page.getByText(`Đang tải bản ${next}.`)).toBeVisible();
 await page.evaluate(()=>(window as any).__fire('update-progress',{downloaded:84e6,total:212e6}));await expect(page.getByText('84 MB / 212 MB')).toBeVisible();
 expect(Number(await page.getByRole('progressbar',{name:`Tải bản ${next}`}).getAttribute('value'))).toBeCloseTo(84/212);
 await page.getByRole('button',{name:'Thư viện',exact:true}).click();await page.locator('.row-open').click();
 await page.evaluate(()=>(window as any).__release());
 await expect(page.getByRole('main').getByText(new RegExp(`Bản ${next.replace(/\./g,'\\.')} đã tải xong`))).toBeVisible();
 await page.getByRole('textbox',{name:'Nội dung đoạn 1'}).fill('Xin chào, bản mới.');
 await page.getByRole('button',{name:'Cài ngay và mở lại'}).click();
 await expect.poll(()=>commands(page,'update_install')).toEqual([{restart:true}]);
 expect(await order(page)).toEqual(['save_project','update_install']);
});

test('install now asks first while a job runs, and does nothing if the user stays',async({page})=>{
 const now=new Date().toISOString();
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null},jobs:[{id:'j1',kind:'tts',project_id:null,payload:{},status:'running',progress:0.3,error:null,result:null,created_at:now,updated_at:now}]});await page.goto('/');
 await expect(page.getByRole('main').getByText(new RegExp(`Bản ${next.replace(/\./g,'\\.')} đã tải xong`))).toBeVisible({timeout:10000});
 const asked:string[]=[];page.once('dialog',d=>{asked.push(d.message());void d.dismiss();});
 await page.getByRole('button',{name:'Cài ngay và mở lại'}).click();
 await expect.poll(()=>asked.length).toBe(1);expect(asked[0]).toContain('Đang chạy 1 việc');await page.waitForTimeout(300);expect(await commands(page,'update_install')).toEqual([]);
 page.once('dialog',d=>void d.accept());await page.getByRole('button',{name:'Cài ngay và mở lại'}).click();
 await expect.poll(()=>commands(page,'update_install')).toEqual([{restart:true}]);
});

test('settings check reports the newest version, and the automatic check can be turned off',async({page})=>{
 await page.addInitScript(mock,{found:null});await page.goto('/');
 await page.getByRole('button',{name:'Cài đặt'}).click();
 await page.getByRole('button',{name:'Kiểm tra ngay'}).click();await expect(page.getByText(`Bạn đang dùng bản mới nhất (${version}).`)).toBeVisible();await expect(page.getByText(/^Kiểm tra lần cuối lúc \d\d:\d\d\.$/)).toBeVisible();
 const auto=page.getByRole('checkbox',{name:'Tự kiểm tra và tải bản mới'});await expect(auto).toBeChecked();await auto.uncheck();
 await page.reload();await page.waitForTimeout(4000);expect(await commands(page,'update_check')).toEqual([]);
 await page.getByRole('button',{name:'Cài đặt'}).click();await expect(auto).not.toBeChecked();
});

test('a failed manual check says why in plain words, while a failed automatic check stays quiet',async({page})=>{
 await page.addInitScript(mock,{found:null,fail:'Could not fetch a valid release JSON from the remote'});await page.goto('/');
 await expect.poll(()=>commands(page,'update_check'),{timeout:10000}).toHaveLength(1);await expect(page.getByRole('alert')).toHaveCount(0);
 await page.getByRole('button',{name:'Cài đặt'}).click();await page.getByRole('button',{name:'Kiểm tra ngay'}).click();
 const alert=page.getByRole('alert').filter({hasText:'Không kiểm tra được bản mới'});await expect(alert).toContainText('Không kết nối được với GitHub');
 await alert.getByRole('button',{name:'Đóng lỗi cập nhật'}).click();await expect(alert).toHaveCount(0);
});

test('a package that fails its signature check is dropped and never offered for install',async({page})=>{
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null},badPackage:true});await page.goto('/');
 await expect.poll(()=>commands(page,'update_download'),{timeout:10000}).toHaveLength(1);
 await page.getByRole('button',{name:'Cài đặt'}).click();await page.getByRole('button',{name:'Kiểm tra ngay'}).click();
 await expect(page.getByRole('alert').filter({hasText:'Không tải được bản mới'})).toContainText('không khớp chữ ký');
 await expect(page.getByRole('button',{name:'Cài ngay và mở lại'})).toHaveCount(0);
});

test('an install that did not finish is reported on the next start',async({page})=>{
 await page.addInitScript(mock,{found:null,installing:next});await page.goto('/');
 await expect(page.getByRole('alert').filter({hasText:`Chưa cài được bản ${next}`})).toBeVisible();
 expect((await commands(page,'update_last_install')).length).toBeGreaterThan(0);
});

test('an install that finished shows no failure',async({page})=>{
 await page.addInitScript(mock,{found:null,installing:version});await page.goto('/');
 await expect.poll(async()=>(await commands(page,'update_last_install')).length).toBeGreaterThan(0);await page.waitForTimeout(300);await expect(page.getByRole('alert')).toHaveCount(0);
});

test('closing while a job runs asks first',async({page})=>{
 const now=new Date().toISOString();
 await page.addInitScript(mock,{found:null,jobs:[{id:'j1',kind:'tts',project_id:null,payload:{},status:'running',progress:0.3,error:null,result:null,created_at:now,updated_at:now}]});await page.goto('/');
 await expect(page.getByRole('button',{name:'Hàng đợi (1)'})).toBeVisible();
 const asked:string[]=[];page.once('dialog',d=>{asked.push(d.message());void d.dismiss();});
 await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));
 await expect.poll(()=>asked.length).toBe(1);expect(asked[0]).toContain('Đang chạy 1 việc');expect(await commands(page,'plugin:window|destroy')).toHaveLength(0);
 page.once('dialog',d=>void d.accept());await page.evaluate(()=>(window as any).__fire('tauri://close-requested',null));
 await expect.poll(()=>commands(page,'plugin:window|destroy')).toHaveLength(1);
});

test('closing a failed update alert with Enter leaves focus on the page, not on nothing',async({page})=>{
 await page.addInitScript(mock,{found:null,fail:'Could not fetch a valid release JSON from the remote'});await page.goto('/');
 await expect.poll(()=>commands(page,'update_check'),{timeout:10000}).toHaveLength(1);
 await page.getByRole('button',{name:'Cài đặt'}).click();await page.getByRole('button',{name:'Kiểm tra ngay'}).click();
 const alert=page.getByRole('alert').filter({hasText:'Không kiểm tra được bản mới'});await expect(alert).toBeVisible();
 await alert.getByRole('button',{name:'Đóng lỗi cập nhật'}).focus();await page.keyboard.press('Enter');
 await expect(alert).toHaveCount(0);await expect(page.locator('main')).toBeFocused();
});

// Round 1.0.29: the check button stays focusable (aria-disabled, with its reason) instead of being natively disabled, and says what is really running.
const manualOnly=()=>{localStorage.setItem('thanh-am-auto-update','0');};
test('"Kiểm tra ngay" pressed with Enter keeps the focus and reads as blocked while the check runs',async({page})=>{
 await page.addInitScript(manualOnly);await page.addInitScript(()=>{const w=window as any;w.__holdCheck=new Promise(r=>w.__releaseCheck=r);});
 await page.addInitScript(mock,{found:null});await page.goto('/');
 await page.getByRole('button',{name:'Cài đặt'}).click();
 await page.getByRole('button',{name:'Kiểm tra ngay'}).focus();await page.keyboard.press('Enter');
 const busy=page.getByRole('button',{name:'Đang kiểm tra…',exact:true});
 await expect(busy).toBeFocused();await expect(busy).toHaveAttribute('aria-disabled','true');await expect(busy).toHaveAccessibleDescription('Đang kiểm tra bản mới');
 await page.keyboard.press('Enter');expect(await commands(page,'update_check')).toHaveLength(1);
 await page.evaluate(()=>(window as any).__releaseCheck());
 const again=page.getByRole('button',{name:'Kiểm tra ngay',exact:true});await expect(again).toBeFocused();await expect(again).not.toHaveAttribute('aria-disabled','true');
});

test('during the download "Kiểm tra ngay" reads "Đang tải bản mới…", and once it is ready it is blocked with its own reason',async({page})=>{
 await page.addInitScript(manualOnly);await page.addInitScript(()=>{const w=window as any;w.__hold=new Promise(r=>w.__release=r);});
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null}});await page.goto('/');
 await page.getByRole('button',{name:'Cài đặt'}).click();await page.getByRole('button',{name:'Kiểm tra ngay'}).click();
 const downloading=page.getByRole('button',{name:'Đang tải bản mới…',exact:true});
 await expect(downloading).toHaveAttribute('aria-disabled','true');await expect(downloading).toHaveAccessibleDescription('Đang tải bản mới');
 await expect(page.getByRole('button',{name:'Đang kiểm tra…'})).toHaveCount(0);
 await page.evaluate(()=>(window as any).__release());
 const ready=page.getByRole('button',{name:'Kiểm tra ngay',exact:true});
 await expect(ready).toHaveAttribute('aria-disabled','true');await expect(ready).toHaveAccessibleDescription('Bản mới đã tải xong và sẽ được cài khi bạn đóng cửa sổ');
});

// Round 2.3.0: the feed keeps trying, asks before it spends mobile data, and stays out of the way.
const settings=(page:any)=>page.getByRole('button',{name:'Cài đặt'}).click();
test('a failed automatic check says so in Settings and tries again when the network is back',async({page})=>{
 await page.clock.install();await page.addInitScript(mock,{found:null,fail:'error sending request'});await page.goto('/');await page.clock.runFor(3100);
 await expect.poll(()=>commands(page,'update_check')).toHaveLength(1);await settings(page);
 await expect(page.getByText(/^Lúc \d\d:\d\d chưa kết nối được với GitHub\. Vang sẽ tự thử lại\.$/)).toBeVisible();
 await page.clock.runFor(59e3);expect(await commands(page,'update_check')).toHaveLength(1);await page.clock.runFor(2e3);await expect.poll(()=>commands(page,'update_check')).toHaveLength(2);
 await page.evaluate(()=>{(window as any).__fail='';window.dispatchEvent(new Event('online'));});await page.clock.runFor(3100);
 await expect.poll(()=>commands(page,'update_check')).toHaveLength(3);
});

test('on a connection billed by volume the size is shown and nothing downloads until the user says so',async({page})=>{
 await listen(page);await page.addInitScript(mock,{found:{version:next,notes:'- Sửa lỗi',date:null,metered:true,size:212e6}});await page.goto('/');
 const banner=page.locator('.alert.update');await expect(banner).toContainText(`Có bản ${next} (212 MB). Mạng đang dùng tính theo dung lượng nên Vang chưa tự tải.`,{timeout:10000});await expectHeard(page,`Có bản ${next}`);
 expect(await commands(page,'update_download')).toEqual([]);
 await banner.getByRole('button',{name:'Để sau'}).click();await expect(banner).toHaveCount(0);await expect(page.locator('main')).toBeFocused();
 await expect(page.getByRole('button',{name:'Cài đặt'})).toHaveAccessibleDescription(`Cài đặt: có bản ${next}`);await settings(page);await page.getByRole('button',{name:'Tải về'}).click();
 await expect.poll(()=>commands(page,'update_download')).toHaveLength(1);await expect(page.getByRole('button',{name:'Cài ngay và mở lại'})).toBeVisible();
});

test('a stopped download stays stopped until the user continues it',async({page})=>{
 await page.clock.install();await page.addInitScript(()=>{const w=window as any;w.__hold=new Promise((_,no)=>w.__stop=no);});
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null}});await page.goto('/');await page.clock.runFor(3100);await settings(page);
 await page.getByRole('button',{name:'Dừng tải'}).click();await expect(page.getByText(`Có bản ${next}. Bạn đã dừng tải; phần đã tải được giữ lại.`)).toBeVisible();await expect(page.getByRole('alert')).toHaveCount(0);
 await page.clock.runFor(12.1*3600e3);await expect.poll(()=>commands(page,'update_check')).toHaveLength(2);expect(await commands(page,'update_download')).toHaveLength(1);
 await page.evaluate(()=>{(window as any).__hold=null;});await page.getByRole('button',{name:'Tải tiếp'}).click();await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible();
});

test('a download that was cut off is not called up to date',async({page})=>{
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null},cut:true});await page.goto('/');await settings(page);
 await expect(page.getByText(`Có bản ${next}. Lần tải vừa rồi bị dở. Vang sẽ tự tải tiếp.`)).toBeVisible({timeout:10000});await expect(page.getByText(/bản mới nhất/)).toHaveCount(0);
});

test('an even newer version replaces the one that waits, which stays installable meanwhile',async({page})=>{
 const newer=next.replace(/\d+$/,(n:string)=>String(+n+1));
 await page.clock.install();await page.addInitScript(mock,{found:{version:next,notes:null,date:null}});await page.goto('/');await page.clock.runFor(3100);
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible();
 await page.evaluate(v=>{const w=window as any;w.__found={version:v,notes:null,date:null};w.__hold=new Promise(r=>w.__release=r);},newer);await page.clock.runFor(12.1*3600e3);
 await expect.poll(()=>commands(page,'update_download')).toHaveLength(2);await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible();
 await page.evaluate(()=>(window as any).__release());await expect(page.getByText(`Bản ${newer} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible();
});

test('a download the user started and that was cut off is tried again by itself, and at once when the network is back',async({page})=>{
 await page.clock.install();await page.addInitScript(mock,{found:null});await page.goto('/');await page.clock.runFor(3100);
 await expect.poll(()=>commands(page,'update_check')).toHaveLength(1);await settings(page);
 // The next release is out; the user looks for it before the 12 h are over, and the line drops during the download.
 await page.evaluate((v:string)=>{const w=window as any;w.__found={version:v,notes:null,date:null};w.__cut='error decoding response body';},next);
 await page.getByRole('button',{name:'Kiểm tra ngay'}).click();await expect(page.getByRole('alert').filter({hasText:'Không tải được bản mới'})).toBeVisible();
 await page.clock.runFor(61e3);await expect.poll(()=>commands(page,'update_download')).toHaveLength(2);await expect(page.getByRole('button',{name:'Tải tiếp'})).toBeVisible();
 await page.evaluate(()=>{(window as any).__cut='';window.dispatchEvent(new Event('online'));});await page.clock.runFor(3100);
 await expect(page.getByRole('main').getByText(`Bản ${next} đã tải xong. Vang sẽ cài khi bạn đóng cửa sổ.`)).toBeVisible();expect(await commands(page,'update_download')).toHaveLength(3);
});

test('a check that went well is not repeated before its time',async({page})=>{
 await page.clock.install();await page.addInitScript(mock,{found:null});await page.goto('/');await page.clock.runFor(3100);
 await expect.poll(()=>commands(page,'update_check')).toHaveLength(1);await settings(page);await expect(page.getByText(/^Kiểm tra lần cuối lúc/)).toBeVisible();
 await page.clock.runFor(3600e3);expect(await commands(page,'update_check')).toHaveLength(1);
});

test('turning the automatic check off while it downloads leaves no retry behind',async({page})=>{
 await page.clock.install();await page.addInitScript(()=>{const w=window as any;w.__hold=new Promise(r=>w.__release=r);});
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null},cut:true});await page.goto('/');await page.clock.runFor(3100);await settings(page);
 await expect(page.getByText(`Đang tải bản ${next}.`)).toBeVisible();await page.getByRole('checkbox',{name:'Tự kiểm tra và tải bản mới'}).uncheck();
 await page.evaluate(()=>(window as any).__release());await expect(page.getByText(`Có bản ${next}. Lần tải vừa rồi bị dở.`,{exact:true})).toBeVisible();
 await page.clock.runFor(13*3600e3);expect(await commands(page,'update_check')).toHaveLength(1);expect(await commands(page,'update_download')).toHaveLength(1);
});

test('without a connection the known newer version is still named, also after a restart',async({page})=>{
 await page.clock.install();await page.addInitScript(mock,{found:{version:next,notes:null,date:null},cut:true});await page.goto('/');await page.clock.runFor(3100);await settings(page);
 const known=page.getByText(`Có bản ${next}. Lần tải vừa rồi bị dở. Vang sẽ tự tải tiếp.`);await expect(known).toBeVisible();
 await page.evaluate(()=>{(window as any).__fail='error sending request';});await page.clock.runFor(61e3);await expect.poll(()=>commands(page,'update_check')).toHaveLength(2);await expect(known).toBeVisible();
 await page.addInitScript(()=>{(window as any).__fail='error sending request';});await page.reload();await page.clock.runFor(3100);await settings(page);
 await expect(page.getByText(`Bạn đang dùng bản ${version}, đã có bản ${next}.`)).toBeVisible();await expect(page.getByText(/bản mới nhất/)).toHaveCount(0);
});

test('a full disk and a bad package are named as such, not as a lost connection',async({page,browser})=>{
 const other=await (await browser.newContext()).newPage(),found={version:next,notes:null,date:null};
 await page.addInitScript(mock,{found,full:true});await other.addInitScript(mock,{found,badPackage:true});await Promise.all([page.goto('/'),other.goto('/')]);await Promise.all([settings(page),settings(other)]);
 await expect(page.getByText('Ổ đĩa không đủ chỗ cho bản mới.')).toBeVisible({timeout:10000});await expect(other.getByText('Bản tải về không khớp chữ ký nên đã bị bỏ, không cài.')).toBeVisible({timeout:10000});
 await expect(page.getByRole('button',{name:'Thử lại'})).toBeVisible();await expect(page.getByText(/bị dở/)).toHaveCount(0);await other.context().close();
});

test('the keyboard focus stays on the update buttons through stop, continue and ready',async({page})=>{
 await page.addInitScript(manualOnly);await page.addInitScript(()=>{const w=window as any;w.__hold=new Promise((_,no)=>w.__stop=no);});
 await page.addInitScript(mock,{found:{version:next,notes:null,date:null}});await page.goto('/');await settings(page);await page.getByRole('button',{name:'Kiểm tra ngay'}).click();
 await page.getByRole('button',{name:'Dừng tải'}).focus();await page.keyboard.press('Enter');const go=page.getByRole('button',{name:'Tải tiếp'});await expect(go).toBeFocused();
 await page.evaluate(()=>{const w=window as any;w.__hold=new Promise(r=>w.__release=r);});await page.keyboard.press('Enter');await expect(page.getByRole('button',{name:'Dừng tải'})).toBeFocused();
 await page.evaluate(()=>(window as any).__release());await expect(page.getByRole('button',{name:'Cài ngay và mở lại'})).toBeFocused();
});

test('an installer that cannot start says so until it is closed, and the version stays on offer',async({page})=>{
 await page.clock.install();await page.addInitScript(mock,{found:{version:next,notes:null,date:null},noInstaller:true});await page.goto('/');await page.clock.runFor(3100);
 await page.getByRole('button',{name:'Cài ngay và mở lại'}).click();const alert=page.getByRole('alert').filter({hasText:'Không chạy được trình cài đặt'});await expect(alert).toContainText('Tệp cài đặt không còn trên máy. Vào Cài đặt để tải lại.');
 await page.clock.runFor(10e3);await expect(alert).toBeVisible();await alert.getByRole('button',{name:'Đóng lỗi cập nhật'}).click();await expect(alert).toHaveCount(0);
 await settings(page);await expect(page.getByText(`Có bản ${next}. Trình cài đặt chưa chạy được.`)).toBeVisible();
});
