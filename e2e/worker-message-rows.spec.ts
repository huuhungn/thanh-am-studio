import {test,expect} from '@playwright/test';
// Round 1.0.31 B (audit item 6): English worker messages that reach the queue row are replaced by Vietnamese text, for every job kind.
// Tauri is mocked as in queue-row-errors.spec.ts; the title keeps the raw error.
const AUDIO='Model trả về audio rỗng hoặc toàn im lặng cho đoạn này. Hãy sửa chữ của đoạn (bỏ ký hiệu lạ) rồi tạo lại.';
const VOICE='Không tìm thấy tệp âm thanh mẫu của giọng nhân bản này: tệp đã bị chuyển hoặc xóa. Hãy tạo lại giọng từ một tệp audio mẫu.';
const MEDIA='Không tìm thấy tệp audio/video đã chọn: tệp đã bị chuyển hoặc xóa. Hãy chọn lại tệp rồi thử lại.';
const TEXT='Đoạn này trống hoặc dài quá 100.000 ký tự. Hãy nhập nội dung hoặc chia đoạn ngắn hơn rồi tạo lại.';
const mock=(rows:[string,string][])=>{
 const w=window as any,now=new Date().toISOString();w.isTauri=true;
 const jobs=rows.map(([kind,error],i)=>({id:`j${i}`,kind,project_id:null,payload:{},status:'failed',progress:0,error,result:null,created_at:now,updated_at:now}));
 w.__TAURI_INTERNALS__={convertFileSrc:(p:string)=>p,transformCallback:()=>1,unregisterCallback:()=>{},metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
  invoke:async(cmd:string)=>{switch(cmd){
   case 'list_jobs':return jobs;case 'list_projects':case 'list_voices':case 'list_models':return [];case 'get_settings':return {dictionary:{}};
   case 'runtime_status':return {python_ready:true,ffmpeg_ready:true,worker_ready:true,python_path:null,ffmpeg_path:null,message:''};
   default:return null;}}};
};
const open=async(page:import('@playwright/test').Page,rows:[string,string][])=>{
 await page.addInitScript(mock,rows);await page.goto('/');
 await page.getByRole('navigation',{name:'Điều hướng chính'}).getByRole('button',{name:/^Hàng đợi/}).click();
 return page.locator('.job-error');
};
test('a failed tts job with an English worker message shows the Vietnamese text for its code, not the code',async({page})=>{
 const errors=await open(page,[['tts','INVALID_AUDIO: Engine returned empty, silent or non-finite audio.'],['tts','INPUT_MISSING: Reference voice file is missing.'],
  ['tts','INPUT_MISSING: The selected media file no longer exists.'],['tts','INVALID_TEXT: Supply non-empty text, at most 100,000 characters per segment.']]);
 await expect(errors).toHaveText([AUDIO,VOICE,MEDIA,TEXT]);
 await expect(errors.first()).toHaveAttribute('title','INVALID_AUDIO: Engine returned empty, silent or non-finite audio.');
});
test('a failed transcription with a missing input file shows the media text',async({page})=>{
 const errors=await open(page,[['stt','INPUT_MISSING: Input audio/video is missing.']]);
 await expect(errors).toHaveText([MEDIA]);
});
test('a Vietnamese INVALID_TEXT message keeps showing without its code',async({page})=>{
 const errors=await open(page,[['tts','INVALID_TEXT: Khoảng nghỉ phải từ 0,05 đến 10 giây.']]);
 await expect(errors).toHaveText(['Khoảng nghỉ phải từ 0,05 đến 10 giây.']);
});