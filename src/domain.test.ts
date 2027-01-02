import {describe,it,expect} from 'vitest';
import {confirmWords,doubtWords,fileName,titleFrom,jsonEqual,matchWords,audiobook,videoTitles,chapterFileName,chapterGroups,dubPlan,dubSummary,dubOverruns,takeTrim,progressLabel,jobProgressLabel,taskbarProgress,parseSubtitles,exportSubtitles,normalizeText,splitText,splitTranscript,mergeTranscript,clipDuration,validateRecipe,ttsTranscript,makeSegment,splitSegment,mergeSegments,restoreSnapshot,addTranscriptRow,validRange,replaceInTranscript,searchParts,suspiciousRows,rowAt,spokenText,wordIn,insertAtCursor,checkSummary,normalizedParts,transcriptToScript,barState,speakerSlots,scriptChunks,seconds,timestamp} from './domain';
import {acceptTake,appendSegments,chunkSegments,fuzzyRank,hasWords,naturalGaps,takeSummary} from './domain';
import type {Project,Segment,Take} from './types';
describe('subtitle and text contracts',()=>{
 it('reads BOM SRT and multiline Vietnamese',()=>{expect(parseSubtitles('\uFEFF1\r\n00:00:01,250 --> 00:00:03,500\r\nXin chào\r\nViệt Nam\r\n')).toMatchObject([{start_ms:1250,end_ms:3500,text:'Xin chào\nViệt Nam'}]);});
 it('drops the time tags of automatic captions and decodes entities once, so neither is read aloud',()=>{
  const cue=(text:string)=>parseSubtitles('WEBVTT\n\n00:01.000 --> 00:02.000\n'+text+'\n\n00:03.000 --> 00:04.000\nHết')[0].text;
  expect(cue('hôm<00:00:01.400><c> nay</c><01:20.5> đẹp')).toBe('hôm<c> nay</c> đẹp');
  expect(cue('Xin chào&nbsp;các bạn &amp; mọi người &#39;nhé&#39; &quot;ạ&quot;')).toBe('Xin chào các bạn & mọi người \'nhé\' "ạ"');
  expect(cue('a &lt; b, a < b, &amp;lt; và R&D lúc 10:30')).toBe('a < b, a < b, &lt; và R&D lúc 10:30');
 });
 it('leaves out a cue with nothing to read and says so when no cue is left',()=>{
  expect(parseSubtitles('00:01.000 --> 00:02.000\n&nbsp;\n\n00:03.000 --> 00:04.000\nHết').map(r=>r.text)).toEqual(['Hết']);
  expect(()=>parseSubtitles('00:01.000 --> 00:02.000\n&nbsp;')).toThrow('Không tìm thấy đoạn phụ đề hợp lệ');
 });
 it('reads VTT settings without treating header as dialogue',()=>{expect(parseSubtitles('WEBVTT\n\n00:01.000 --> 00:02.000 align:start\nChào bạn')).toMatchObject([{start_ms:1000,end_ms:2000,text:'Chào bạn'}]);});
 it('shows take lengths and timestamps with a Vietnamese decimal comma',()=>{expect(seconds(4100)).toBe('4,1 giây');expect(seconds(4000)).toBe('4,0 giây');expect(seconds(1234560)).toBe('1.234,6 giây');expect(timestamp(9200)).toBe('00:00:09,200');});
 it('a TXT export with speakers joins each turn into one "Người N: lời" paragraph that the script import reads back',()=>{
  const r=(id:string,text:string,speaker?:number)=>({id,start_ms:0,end_ms:1000,text,...(speaker!==undefined&&{speaker})});
  const txt=exportSubtitles([r('a','Chào anh.',0),r('b','Anh khỏe không?',0),r('c',' ',0),r('d','Khỏe,\ncảm ơn.',1),r('e','Tốt quá.',0)],'txt');
  expect(txt).toBe('Người 1: Chào anh. Anh khỏe không?\n\nNgười 2: Khỏe, cảm ơn.\n\nNgười 1: Tốt quá.');
  expect(scriptChunks(txt)).toEqual([{speaker:'Người 1',text:'Chào anh. Anh khỏe không?'},{speaker:'Người 2',text:'Khỏe, cảm ơn.'},{speaker:'Người 1',text:'Tốt quá.'}]);
  // A row without a speaker stays its own paragraph; a transcript without speakers exports exactly as before.
  expect(exportSubtitles([r('a','X.',0),r('b','Y.'),r('c','Z.',0)],'txt')).toBe('Người 1: X.\n\nY.\n\nNgười 1: Z.');
  expect(exportSubtitles([r('a','Một.'),r('b','Hai\nba.'),r('c','')],'txt')).toBe('Một.\n\nHai\nba.\n\n');
 });
 it('reads "Người N:" as a label only with a space after the colon, in either Unicode spelling',()=>{
  expect(scriptChunks('Người 8:30 sáng đi học.\nNgười 9:15 về nhà.').every(c=>c.speaker==='Người dẫn')).toBe(true);
  expect(scriptChunks('Người 1: Chào.\nNgười 2: Khỏe.'.normalize('NFD'))).toEqual([{speaker:'Người 1',text:'Chào.'.normalize('NFD')},{speaker:'Người 2',text:'Khỏe.'.normalize('NFD')}]);
 });
 it('a TXT export with a single speaker turn stays as before, so the import never reads "Người 1:" aloud',()=>{
  const r=(id:string,text:string)=>({id,start_ms:0,end_ms:1000,text,speaker:0});
  const txt=exportSubtitles([r('a','Chào anh.'),r('b','Anh khỏe không?')],'txt');
  expect(txt).toBe('Chào anh.\n\nAnh khỏe không?');expect(scriptChunks(txt)).toEqual([{speaker:'Người dẫn',text:'Chào anh.'},{speaker:'Người dẫn',text:'Anh khỏe không?'}]);
 });
 it('rejects reversed subtitle ranges',()=>{expect(()=>parseSubtitles('1\n00:00:02,000 --> 00:00:01,000\nSai')).toThrow('thời gian');});
 it('roundtrips SRT and VTT with millisecond precision',()=>{const rows=[{id:'a',start_ms:1234,end_ms:5678,text:'Tiếng Việt'}]; for(const ext of ['srt','vtt'] as const)expect(parseSubtitles(exportSubtitles(rows,ext))).toMatchObject([{start_ms:1234,end_ms:5678,text:'Tiếng Việt'}]);});
 it('normalizes dictionary literally and prefers longer keys',()=>{expect(normalizeText('TP.HCM dùng AI.',{'TP.HCM':'Thành phố Hồ Chí Minh','AI':'ây ai'})).toBe('Thành phố Hồ Chí Minh dùng ây ai.');});
 it('applies dictionary keys to whole words only',()=>{expect(normalizeText('OpenAI và AI, AIDS, 60kmh và 5 km, TP.HCM',{AI:'ây ai',km:'ki lô mét','TP.':'thành phố '})).toBe('OpenAI và ây ai, AIDS, 60kmh và 5 ki lô mét, thành phố HCM');});
 it('does not read Markdown, HTML or subtitle markup aloud but keeps our English tags',()=>{const out=normalizeText('**Chú ý:** xem [trang này](https://x.com).\n# Tiêu đề\n> Trích dẫn\n<i>Xin chào</i> {\\an8}các bạn ♪ hạng #1, 5 * 3, <font color="red">đỏ</font>',{});expect(out).not.toMatch(/\*\*|^#|^>|<\/?i>|<\/?font|\{\\|♪|https/m);for(const kept of ['Chú ý:','trang này','Tiêu đề','Trích dẫn','Xin chào','hạng #1','5 * 3','đỏ'])expect(out).toContain(kept);expect(normalizeText('Cứ do <en>it</en> đi',{})).toBe('Cứ do <en>it</en> đi');});
 it('normalizes dates and currency without deleting original punctuation',()=>{expect(normalizeText('Ngày 10/11/2026, giá 20.000đ.',{})).toContain('tháng');});
 it('sends amounts with their dots and compound units as typed',()=>{
  // Pinned sea-g2p 0.10.0: "1500000 đồng" is read digit by digit, "20.000-30.000đ" and "-20.000đ" are garbled without "đồng", "60 ki lô mét/h" is read "trên hát", "25.000₫/kg" as noise.
  expect(normalizeText('Giá 1.500.000đ, 1.5đ, 20.000-30.000₫, -20.000 đ.',{})).toBe('Giá 1.500.000 đồng, 1.5 đồng, 20.000 đến 30.000 đồng, -20.000 đồng.');
  expect(normalizeText('Giá 1500000 đ.',{})).toBe('Giá 1500000đ.');
  expect(normalizeText('Từ 100.000-200.000đ một suất',{})).toBe('Từ 100.000 đến 200.000 đồng một suất');
  expect(normalizeText('Số dư là -50.000đ hôm nay',{})).toBe('Số dư là -50.000 đồng hôm nay');
  // The dash the engine drops or reads "trừ", and a minus it drops before "đ".
  for(const [t,to] of [['Giá 500.000-1.000.000đ','Giá 500.000 đến 1.000.000 đồng'],['chạy 60 - 80km/h','chạy 60 đến 80km/h'],['chạy 60–80 km/h','chạy 60 đến 80 km/h'],['bón 200-300kg/ha','bón 200 đến 300kg/ha'],['rộng 5-10km²','rộng 5 đến 10km²'],['nặng 5-10kg','nặng 5-10 ki lô gam'],['mua 2 -3 suất','mua 2 -3 suất'],
   ['Tổng: -1500000đ.','Tổng: âm 1500000đ.'],['Giá (-20.000 ₫) rẻ','Giá (âm 20.000 đ) rẻ'],['Thuê -20.000 ₫/tháng','Thuê âm 20.000 đ/tháng']] as const)expect(normalizeText(t,{})).toBe(to);
  // A label or code before a price is no range.
  for(const [t,to] of [['Combo 2 - 50.000đ','Combo 2, 50.000 đồng'],['Gói 6 - 1.200.000đ/tháng','Gói 6, 1.200.000đ/tháng'],['Combo 3 - 99.000 đồng','Combo 3, 99.000 đồng'],['Gói 3 - 199k','Gói 3, 199 nghìn'],['Mẫu số 5 – 150 nghìn','Mẫu số 5, 150 nghìn'],['👉 Phòng 2 - 500k/đêm','👉 Phòng 2, 500 nghìn/đêm'],['Lấy size 38 - 250k','Lấy size 38, 250 nghìn'],['Căn 5 - 2,5 tỷ','Căn 5, 2,5 tỷ'],['Gói 2 - 3 triệu','Gói 2 - 3 triệu'],['Set 200 - 300k','Set 200 - 300 nghìn'],['Giá 20 - 300k','Giá 20 - 300 nghìn'],['Phòng 2 - 20 người','Phòng 2 - 20 người'],['Tìm iPhone 20 - 25 triệu','Tìm iPhone 20 - 25 triệu'],['Thuê văn phòng 5 - 60 triệu','Thuê văn phòng 5 - 60 triệu'],['Mỗi gói 1 - 20 triệu đồng','Mỗi gói 1 - 20 triệu đồng'],['Phạt cán bộ 5 - 60 triệu đồng','Phạt cán bộ 5 - 60 triệu đồng'],['Giá vé 10 - 100 nghìn','Giá vé 10 - 100 nghìn'],['Số dư tháng 5 -20.000đ','Số dư tháng 5 -20.000 đồng'],['Chi tháng 5\n- 500.000đ','Chi tháng 5\n- 500.000 đồng'],['Giá 20.000\n- 500.000đ','Giá 20.000\n- 500.000 đồng'],['Gọi 0901 234 567 - 20.000đ','Gọi 0901 234 567 - 20.000 đồng'],
   ['Mã SP01-250.000đ','Mã SP01 - 250.000 đồng'],['size L-35.000đ','size L - 35.000 đồng'],['Combo A.50.000đ','Combo A - 50.000 đồng'],['chỉ còn1.200.000đ','chỉ còn1.200.000 đồng'],['Ngày 10/11-50.000đ','Ngày 10/11-50.000 đồng'],['Gọi 0901234567-20.000đ','Gọi 0901234567-20.000 đồng'],['Giá 20-30.000đ','Giá 20 đến 30.000 đồng'],['Giá 20.000 – 30.000₫/suất','Giá 20.000 đến 30.000đ/suất']] as const)expect(normalizeText(t,{})).toBe(to);
  for(const t of ['5 kg/hộp','5 kg/người','5 kg/lần'])expect(normalizeText(t,{})).toBe(t.replace('kg','ki lô gam'));
  expect(normalizeText('Lan<lan@x.vn> gửi thư<https://x.vn> nhé',{}).replace(/\s+/g,' ')).toBe('Lan gửi thư nhé');
  for(const t of ['chạy 60 km/h','bón 5 kg/ha','nặng 5 kg/m³','bay 7,9 km/s','rộng 5 km² đất','nén 5 kg/cm²'])expect(normalizeText(t,{})).toBe(t);
  expect(normalizeText('Giá 1.500.000₫, 25.000 ₫/kg, 25.000₫/cp',{})).toBe('Giá 1.500.000 đồng, 25.000 đ/kg, 25.000 đồng trên cổ phiếu');
  expect(normalizeText('bay 7,9 km, nặng 12 KG, 2,5 kg/con, 30 km/ngày.',{})).toBe('bay 7,9 ki lô mét, nặng 12 ki lô gam, 2,5 ki lô gam/con, 30 ki lô mét/ngày.');
 });
 it('removes tags but never a comparison',()=>{
  for(const [t,to] of [['Điều kiện:\n> 18 tuổi\n  > 1,5 triệu','Điều kiện:\nlớn hơn 18 tuổi\nlớn hơn 1,5 triệu'],['> 50%','lớn hơn 50%'],['> 18 tuổi em đi làm','18 tuổi em đi làm'],['> Trích dẫn','Trích dẫn'],['> 2026','2026']] as const)expect(normalizeText(t,{})).toBe(to);
  for(const t of ['nếu x<y và y>z thì','nếu a<b và b>c thì','nếu u<v và v>t thì','nếu p<q=r và s>t','a<p q=3 và r>2'])expect(normalizeText(t,{})).toBe(t);
  expect(normalizeText('<b>Đậm</b><br/><font color="red">đỏ</font> <a href="https://x.vn">đây</a> <c.vang>vàng</c> <v Lan>Chào</v>',{}).replace(/\s+/g,' ').trim()).toBe('Đậm đỏ đây vàng Chào');
  expect(normalizeText('<section>Mua<br>ngay</section> <td nowrap>nhé <https://x.com> xem<img src="a b.png" alt=x/> <break time="1s"/>thôi',{}).replace(/\s+/g,' ').trim()).toBe('Mua ngay nhé xem thôi');
  const t0=performance.now();normalizeText('x<b a='+' '.repeat(100_000),{});normalizeText('x<b '.repeat(25_000),{});expect(performance.now()-t0).toBeLessThan(2000);
 });
 it('matches a decomposed dictionary key, and names it in the highlight',()=>{
  const dict={['Đặng'.normalize('NFD')]:'đặng đọc'};expect(normalizeText('Anh Đặng đến.',dict)).toBe('Anh đặng đọc đến.');
  for(const both of [{['Đặng'.normalize('NFD')]:'sai','Đặng':'đúng'},{'Đặng':'đúng',['Đặng'.normalize('NFD')]:'sai'}])expect(normalizeText('Đặng',both)).toBe('đúng');
  expect(normalizedParts('Anh Đặng đến.',dict).parts.find(p=>p.changed)).toEqual({text:'đặng đọc',changed:true,rule:'“Đặng” → “đặng đọc”'});
 });
 it('a blank line inside a row does not cut the exported cue',()=>{
  const rows=[{id:'a',start_ms:0,end_ms:1000,text:'\nMột\n\nhai\r\n \r\nba\n'},{id:'b',start_ms:1000,end_ms:2000,text:'Bốn'}];
  for(const ext of ['srt','vtt'] as const)expect(parseSubtitles(exportSubtitles(rows,ext)).map(r=>r.text)).toEqual(['Một\nhai\nba','Bốn']);
 });
 it('writes đ/c… units with đồng but leaves the bare đ/c to the worker',()=>{expect(normalizeText('giá 25.000đ/cp, vàng 7.500.000 đ/cây',{})).toBe('giá 25.000 đồng trên cổ phiếu, vàng 7.500.000 đồng/cây');expect(normalizeText('đ/c Lan, 25.000 đ/kg',{})).toBe('đ/c Lan, 25.000 đ/kg');});
 it('keeps the minus sign of comma decimals but not of ranges',()=>{expect(normalizeText('-2,5°C, nhiệt độ −0,5 độ',{})).toBe('âm 2,5°C, nhiệt độ âm 0,5 độ');expect(normalizeText('từ 1,5-2,5 độ, -2.5, -3',{})).toBe('từ 1,5-2,5 độ, -2.5, -3');});
 it('reads a lowercase k after a number as nghìn',()=>{expect(normalizeText('Cà phê 50k, trà 1,5k, 100k/tháng',{})).toBe('Cà phê 50 nghìn, trà 1,5 nghìn, 100 nghìn/tháng');expect(normalizeText('màn hình 4K, 5kg, 3km, mã ak47k',{})).toBe('màn hình 4K, 5 ki lô gam, 3 ki lô mét, mã ak47k');});
 it('reads a decimal B as tỷ but leaves class names',()=>{expect(normalizeText('doanh thu 1.2B, 0,5B',{})).toBe('doanh thu 1,2 tỷ, 0,5 tỷ');expect(normalizeText('lớp 12B, tầng 3B',{})).toBe('lớp 12B, tầng 3B');});
 it('reads 1.xxxx exchange rates as decimals, not dates',()=>{expect(normalizeText('tỷ giá từ 1.1200 về 1.0850.',{})).toBe('tỷ giá từ 1 chấm 1 2 0 0 về 1 chấm 0 8 5 0.');expect(normalizeText('ngày 1.2026, giá 13.1200, 1.120.000 người',{})).toBe('ngày 1.2026, giá 13.1200, 1.120.000 người');});
 it('reads a range with "đến" where the pinned normaliser made a date, a minus or nothing of the dash',()=>{
  for(const [text,read] of [
   ['Giao hàng mất 3-5 ngày.','Giao hàng mất 3 đến 5 ngày.'],['nghỉ 1–2 tuần, rồi đi làm','nghỉ 1 đến 2 tuần, rồi đi làm'],['bảo hành 3-6 tháng','bảo hành 3 đến 6 tháng'],['kinh nghiệm 5-10 năm','kinh nghiệm 5 đến 10 năm'],['10-12 ngày tới','10 đến 12 ngày tới'],
   ['tăng 10%-20%','tăng 10% đến 20%'],['giảm 10% - 20%','giảm 10% đến 20%'],['Nhiệt độ 20°C-25°C.','Nhiệt độ 20°C đến 25°C.'],['nhiệt độ -5°C-3°C','nhiệt độ -5°C đến 3°C'],['cao 1,5m-2m','cao 1,5m đến 2m'],['rộng 100m²-200m²','rộng 100m² đến 200m²'],['chạy 50km/h-60km/h','chạy 50km/h đến 60km/h'],['giá 5tr-10tr','giá 5tr đến 10tr'],['nặng 5kg-10kg','nặng 5 ki lô gam đến 10 ki lô gam'],['giá 100k-200k','giá 100 nghìn đến 200 nghìn'],['giá 5 triệu-10 triệu','giá 5 triệu đến 10 triệu'],['giá $5-$10','giá $5 đến $10'],
   ['mở cửa 8h30-17h','mở cửa 8h30 đến 17h'],['mở cửa 8:30 - 17:00','mở cửa 8:30 đến 17:00'],['trong 24-48h','trong 24 đến 48h'],
  ])expect(normalizeText(text,{})).toBe(read);
 });
 it('keeps dates, arithmetic, codes and mixed units as they are written',()=>{
  for(const text of ['ngày 2-9','Lễ 2-9 năm nay','dịp 2-9 năm nay','2-9 năm nay','2-9 năm 1945','nghỉ 30-4 năm sau','lịch 1-5 tuần này','ngày 5-7 năm nay','100%-30% = 70%','5kg-10cm','mã A5m-6m','SP5-10 năm','ngày 5 - 17h','tỷ số 2-1'])expect(normalizeText(text,{})).toBe(text.replace('5kg','5 ki lô gam'));
 });
 it('reads a slash between alternatives as a pause, never "trên", and leaves ratios, rates, codes and links',()=>{
  expect(normalizeText('Kính gửi anh/chị, Ông/Bà/Cô và/hoặc bạn.',{})).toBe('Kính gửi anh chị, Ông Bà Cô và hoặc bạn.');
  for(const text of ['nợ/vốn','8 giờ/ngày','CI/CD','xem tep.vn/anh/chị','anh/chị/2','anh/phố'])expect(normalizeText(text,{})).toBe(text);
  expect(normalizeText('anh/chị',{'anh/chị':'quý khách'})).toBe('quý khách');
 });
 it('drops the stars of *italic* text and bullets but not of a product, and spaces the groups of a +84 number',()=>{
  expect(normalizeText('* Mục một\n* trời *rất đẹp*, **thật** nhé',{})).toBe('Mục một\ntrời rất đẹp, thật nhé');
  for(const text of ['5*3','2 * 3 * 4','a*b*c'])expect(normalizeText(text,{})).toBe(text);
  expect(normalizeText('Gọi +84.28.1234.5678 hoặc +84-912-345-678.',{})).toBe('Gọi +84 28 1234 5678 hoặc +84 912 345 678.');
 });
 // Each reading on the right was heard back from pinned sea-g2p 0.10.0 as plain words: "28/4 đến 3/5" as "ngày hai mươi tám tháng tư đến ngày ba tháng năm", "(0912) 345 678" digit by digit after "hotline".
 const reads=(rows:readonly (readonly [string,string])[])=>{for(const [text,read] of rows)expect(normalizeText(text,{}),text).toBe(read);},keeps=(texts:readonly string[])=>reads(texts.map(t=>[t,t]));
 it('groups an amount of seven digits or more before đồng, which the engine reads digit by digit',()=>{
  reads([['Giá 1500000 đồng.','Giá 1.500.000 đồng.'],['Giá 1500000 Đồng Việt Nam','Giá 1.500.000 Đồng Việt Nam'],['Giá 5000000 Đô La','Giá 5.000.000 Đô La'],['Nộp 5000000 đồng kiểm tra','Nộp 5.000.000 đồng kiểm tra'],['Vốn 150000000000 đồng','Vốn 150.000.000.000 đồng'],['Giá 1500000 đô la','Giá 1.500.000 đô la'],['Giá 1000000-1500000 đồng','Giá 1.000.000 đến 1.500.000 đồng'],['Từ 1000000 đến 1500000đ','Từ 1.000.000 đến 1.500.000 đồng'],['Phạt 1.000.000-3.000.000 đồng','Phạt 1.000.000 đến 3.000.000 đồng'],['Chọn 1000000 hoặc 1500000 đồng','Chọn 1.000.000 hoặc 1.500.000 đồng'],['HỌC PHÍ 1500000 ĐỒNG','HỌC PHÍ 1.500.000 ĐỒNG'],['1500000 đồng giá trị','1.500.000 đồng giá trị']]);
  keeps(['Giá 150000 đồng','Số 0012345678 đồng','Khách hàng 1234567 đồng ý','Đơn 20240927 đồng thời giao','Mã 1234567','Mã 1234567 Đồng Nai','Tài khoản 1234567 đồng sở hữu','Có 1500000 người']);
 });
 it('reads a Latin eth typed for Đ as Đ, for the dictionary too, but leaves Icelandic names',()=>{
  reads([['\u00d0ƯỜNG TU, \u00f0ẹp, \u00d0à Nẵng','ĐƯỜNG TU, đẹp, Đà Nẵng'],['H\u00d0ND, 12/Q\u00d0-UBND, L\u00d0L\u00d0','HĐND, 12/QĐ-UBND, LĐLĐ']]);keeps(['Daví\u00f0, Sigur\u00f0ur','NOR\u00d0UR','/\u00f0ə/']);
  for(const key of ['Đức','\u00d0ức'])for(const text of ['Anh Đức','Anh \u00d0ức'])expect(normalizeText(text,{[key]:'đức đọc'})).toBe('Anh đức đọc');
  expect(normalizedParts('Anh \u00d0ức đến.',{'Đức':'đức đọc'}).parts.find(p=>p.changed)).toEqual({text:'đức đọc',changed:true,rule:'“Đức” → “đức đọc”'});
 });
 it('reads a minus before money, lengths and any number after U+2212, never one of a range, code or list',()=>{
  reads([['Nhiệt độ \u221210°C','Nhiệt độ âm 10°C'],['lỗ -10 USD','lỗ âm 10 USD'],['Độ sâu: -15 m','Độ sâu: âm 15 m'],['mực nước biển -50 m','mực nước biển âm 50 m'],['từ -5 m đến -2 m','từ âm 5 m đến âm 2 m'],['tín hiệu -70 dB','tín hiệu âm 70 dB'],['lỗ -$5, \u2212€3','lỗ âm $5, âm €3'],['(-5.000 VND)','(âm 5.000 VND)'],['lệch -5 cm','lệch âm 5 cm'],['từ \u22125 đến \u22122 kg','từ âm 5 đến âm 2 ki lô gam'],['7\u221210 = \u22123','7-10 = âm 3'],['\u22125°C\u22123°C','âm 5°C đến 3°C'],['từ 5\u221210kg','từ 5-10 ki lô gam']]);
  reads([['Độ sâu (-5 m)','Độ sâu (âm 5 m)'],['Số dư: -5 USD','Số dư: âm 5 USD'],['Chi phí, -10 USD','Chi phí, âm 10 USD']]);keeps(['Kho còn: -5m dây','Cáp mạng, -5m, bấm sẵn.','Phụ kiện gồm: -5m cáp mạng, -2m dây loa','Vải lụa (-5m).','- 5 cm','-5 cm vải','AB-2,5','X-10 USD','3m -5m','10 USD -20 USD','$5 -$10','Nước mắm -500ml','Cáp sạc -2m','Ống nhựa Tiền Phong -27mm','Tủ lạnh -170 cm','Áo sơ mi -15 USD','Phở bò -45.000 VND','phiên bản 1-5 cm','\u2212 5 g']);
 });
 it('reads the days before a month, and numbers right after a month or week, as a range',()=>{
  reads([['ngày 5-7 tháng 3','ngày 5 đến 7 tháng 3'],['Từ ngày 28–30 tháng 4 năm 2026','Từ ngày 28 đến 30 tháng 4 năm 2026'],['ngày 5-7 tháng này','ngày 5 đến 7 tháng này'],['mùng 5-7 tháng Giêng','mùng 5 đến 7 tháng Giêng'],['mùng 1-3 Tết','mùng 1 đến 3 Tết'],['nghỉ Tết 7-9 ngày','nghỉ Tết 7 đến 9 ngày'],['mưa nhiều vào tháng 5-10','mưa nhiều vào tháng 5 đến 10'],['Từ tháng 11-2 năm sau','Từ tháng 11 đến tháng 2 năm sau'],['mỗi tháng 3-5 lần','mỗi tháng 3 đến 5 lần'],['mỗi tuần 3-5 buổi','mỗi tuần 3 đến 5 buổi'],['Ngày 05-07 tháng 3','Ngày 5 đến 7 tháng 3']]);
  keeps(['ngày 5-7 năm nay','ngày 30-4 tháng này','Tết 5-5 năm nay','Ngày 1-6 Tết Thiếu nhi','Ngày 2-9 Tết Độc lập','tháng 3-2026','tháng 3-3','cuối tháng 2-9 rơi vào thứ tư','tuần 30-4','tuần 5-6/7 ngày']);
 });
 it('reads a minus after a value with words before its mark, and before a weight or volume only there',()=>{
  reads([['Mực nước còn: -5m','Mực nước còn: âm 5m'],['Mực nước sông Hồng hiện tại (-1,5 m)','Mực nước sông Hồng hiện tại (âm 1,5 m)'],['Chênh lệch: -500ml','Chênh lệch: âm 500ml'],['Cân nặng thay đổi: -2kg','Cân nặng thay đổi: âm 2 ki lô gam'],['kết quả là -3,5 g','kết quả là âm 3,5 g'],['Gạo ST25 -5kg và -10kg','Gạo ST25 5 ki lô gam và 10 ki lô gam'],['5kg -10kg','5 ki lô gam 10 ki lô gam'],['-2,5 km','âm 2,5 ki lô mét'],['Độ sâu: -11 km','Độ sâu: -11 ki lô mét'],['Từ -5 kg đến 5 kg','Từ -5 ki lô gam đến 5 ki lô gam'],['Cân nặng sau 1 tháng: -5kg','Cân nặng sau 1 tháng: -5 ki lô gam'],['tuần này (-1kg)','tuần này (-1 ki lô gam)'],['Chênh lệch kho số 2: -12kg','Chênh lệch kho số 2: -12 ki lô gam']]);
  keeps(['-500ml','Thể tích: -500ml','Nước mắm còn -500ml','Kho còn: -5m dây','Biển quảng cáo: -2m','Thay đổi quy cách đóng gói: -500ml']);
 });
 it('reads every set after a score',()=>{
  reads([['tỷ số 2-1 (6-4, 3-6, 7-5)','tỷ số 2 1 (6 4, 3 6, 7 5)'],['Tỷ số 25-20, 25-18 và 15-10.','Tỷ số 25 20, 25 18 và 15 10.'],['Tỷ số là 3-1, 5-6 ngày nữa đá tiếp','Tỷ số là 3 1, 5 đến 6 ngày nữa đá tiếp'],['tỷ số 1-1 (5-4 sau luân lưu)','tỷ số 1 1 (5 4 sau luân lưu)']]);keeps(['tỷ số 2-1, ngày 5-6 đá tiếp']);for(const t of ['Tỷ số 1-0, 20-30 nghìn khán giả ra về','Tỷ số 2-0, 8-10 điểm cho thủ môn'])expect(normalizeText(t,{})).toMatch(/20-30|8-10/);
 });
 it('reads days of one month whatever follows, unless it counts them',()=>{
  for(const after of [' với nhiều hoạt động',' theo lịch',' cho học sinh',' trên cả nước',' hằng năm',' năm nay',' tháng này',' người dân được nghỉ',' em nghỉ học','.'])reads([[`Hội chợ diễn ra từ 20-25/12${after}`,`Hội chợ diễn ra từ 20 đến 25 tháng 12${after}`]]);
  reads([['Tuần 20-26/5 học online','Tuần 20 đến 26 tháng 5 học online']]);
  for(const text of ['từ 25-30/1 lớp','từ 25-30/1 người','trong 8-10/7 ngày','trong 10-15/1 phút','Tỉ lệ: từ 25-30/1','Tỷ lệ : từ 25-30/1','từ 3-5/10 điểm','mỗi tuần 5-6/7 ngày','Tuần 8-9/10 điểm'])expect(normalizeText(text,{}),text).not.toContain('tháng');
 });
 it('reads a two-digit year after a word for a day',()=>{
  reads([['ngày 2/9/45','ngày 2 tháng 9 năm 1945'],['Sáng 30.4.75.','Sáng ngày 30 tháng tư năm 1975.'],['sinh 1/5/09','sinh ngày 1 tháng 5 năm 2009'],['Hạn sử dụng đến ngày 31/12/30','Hạn sử dụng đến ngày 31 tháng 12 năm 30'],['Ngày 3/2/30 Đảng ra đời.','Ngày 3 tháng 2 năm 30 Đảng ra đời.'],['Ngày 1/9/39','Ngày 1 tháng 9 năm 39'],['sinh 1/9/39','sinh ngày 1 tháng 9 năm 1939'],['ngày 1/9/29','ngày 1 tháng 9 năm 2029'],['ngày 1/9/40','ngày 1 tháng 9 năm 1940'],['từ ngày 1/1/27 đến 1/1/32','từ ngày 1 tháng 1 năm 2027 đến ngày 1 tháng 1 năm 32'],['từ ngày 2/9/45 đến 30/4/75','từ ngày 2 tháng 9 năm 1945 đến ngày 30 tháng tư năm 1975']]);
  const born=(new Date().getFullYear()+1)%100;reads([[`Sinh ngày 12/3/${born}`,`Sinh ngày 12 tháng 3 năm ${1900+born}`],[`sinh 12/3/${born-1}`,`sinh ngày 12 tháng 3 năm ${1999+born}`]]); // nobody is born next year
  keeps(['phiên bản 30.4.75','bản 2/9/45','ngày 30/2/45','mỗi ngày 1.5 lít','ngày 192.168.1.1']);
 });
 it('reads a score with words before it, not a ratio',()=>{
  reads([['Tỷ số trận đấu là 2-1','Tỷ số trận đấu là 2 1'],['tỉ số chung cuộc đang là 3 – 0, hết giờ','tỉ số chung cuộc đang là 3 0, hết giờ'],['Tỷ số: 2-1','Tỷ số: 2 1']]);
  keeps(['tỷ số nợ trên vốn là 2-3 lần','tỷ số là 2-3 lần','tỷ số là 10-15%','tỷ số trận đấu là 2-1-3']);
 });
 it('reads a year-first date, not a house number, path or impossible day',()=>{
  reads([['Hạn 2024/09/27.','Hạn ngày 27 tháng 9 năm 2024.'],['Hạn 2024-3-8.','Hạn ngày 8 tháng 3 năm 2024.'],['Ngày 2024/4/30 thống nhất','Ngày 30 tháng tư năm 2024 thống nhất'],['Ngày 2025/12/5 Công ty họp','Ngày 5 tháng 12 năm 2025 Công ty họp'],['2024-09-01 - 2024-09-05','ngày 1 tháng 9 năm 2024 đến ngày 5 tháng 9 năm 2024']]);
  reads([['Ngày 2024/05/12 đường ngập','Ngày 12 tháng 5 năm 2024 đường ngập'],['2024-05-12 đường ngập','ngày 12 tháng 5 năm 2024 đường ngập']]);keeps(['Hạn 2024/13/27','Hạn 2024-02-30','số 1979/2/12','1979/2/12 Huỳnh Tấn Phát','Nhà em ở 1979/2/12 đường Huỳnh Tấn Phát','1806/12/17 đường Huỳnh Tấn Phát','Kho tại 1806/12/17 Huỳnh Tấn Phát','Giao đến 1806/12/7 Huỳnh Tấn Phát','2012/10/5 Phạm Thế Hiển','x.vn/2024/09/27','2024/09/27/','log-2024-09-27.txt','2024.09.27']);
 });
 it('reads a range of days or months, not fractions, marks or ratios',()=>{
  reads([['Từ ngày 10-15/3.','Từ ngày 10 đến 15 tháng 3.'],['từ 10 – 15/4','từ 10 đến 15 tháng tư'],['nghỉ 10-15/3 vì bão','nghỉ 10 đến 15 tháng 3 vì bão'],['từ 10-15/3 năm 2026','từ 10 đến 15 tháng 3 năm 2026'],['tuần 3-9/12','tuần 3 đến 9 tháng 12'],['Từ ngày 10-15/3 chúng tôi nghỉ','Từ ngày 10 đến 15 tháng 3 chúng tôi nghỉ'],['Nghỉ lễ 28/4-3/5.','Nghỉ lễ ngày 28 tháng tư đến ngày 3 tháng 5.'],['Lịch trực: 28/12 - 3/1','Lịch trực: ngày 28 tháng 12 đến ngày 3 tháng 1'],['28/4-3/5/2024','ngày 28 tháng tư đến ngày 3 tháng 5 năm 2024'],['Từ tháng 3-5/2024.','Từ tháng 3 đến tháng 5 năm 2024.'],['từ 3/2024–5/2024','từ 3/2024 đến 5/2024']]);
  keeps(['từ 3-5/10 điểm','Sĩ số từ 25-30/1 lớp','Tỷ lệ từ 10-15/2 giáo viên','Mỗi tuần 5-6/7 ngày làm việc','trong tuần 5-6/7 ngày','từ 1/2-2/3 dân số','1/3-1/2 chén','nhịp 3/4-6/8','mỗi ngày 1-3/4 cốc','Tỷ lệ:từ 25-30/1','ngày 30-31/2','năm học 2023/2024-2024/2025','từ 15-10/3']);
 });
 it('gives a phone number the groups the engine reads digit by digit',()=>{
  reads([['Hotline 0912 345 678.','Hotline (0912) 345 678.'],['0912-345-678','0912 345 678'],['Gọi 0912.345.678','Gọi 0912 345 678'],['0912 34 56 78','0912 345 678'],['(024) 3825 1234','024 3825 1234'],['Hotline 028-3825-1234','Hotline (028) 3825 1234'],['0243.8251234','024 3825 1234'],['0243-825-1234','0243 825 1234'],['091-234-5678','091 234 5678'],['Hotline 091 234 5678','Hotline (091) 234 5678'],['(+84) 912.345.678','+84 912 345 678'],['+84 (0)912 345 678','+84 912 345 678'],['0912 345 678/0987.654.321','0912 345 678, 0987 654 321'],['Hotline: 1900 1234','Hotline: 19001234'],['tổng đài 1800-6789','tổng đài 18006789'],['gọi 1900 54 54 54','gọi 1900545454']]);
  keeps(['0912345678','+84912345678','0912 345 67','0912 345 6789','0381 000 123 456','05 12 23 34 41 45','0.912 345 678','giai đoạn 1900-1945','mã 8934 5678 9012','0912 345 678 100']);
 });
 it('lets the dictionary win over the date and phone rules',()=>{expect(normalizeText('Gọi 0912-345-678 ngày 2/9/45',{'0912-345-678':'số của Lan','2/9/45':'Quốc khánh'})).toBe('Gọi số của Lan ngày Quốc khánh');});
 it('normalizes long made-up runs of numbers and dashes in linear time',()=>{
  const t0=performance.now();for(const run of ['1','0 ','09 ','1-','1-1/','2024-1-','ngày 1/','tỷ số trận ','lễ a ','\u2212 ','-1.','\u00d0','+84 9 '])normalizeText('ngày 1 '+run.repeat(20_000),{});expect(performance.now()-t0).toBeLessThan(5000);
 });
 it('names currency symbols the engine would drop',()=>{expect(normalizeText('0,5₿, ₹50, 100₽ và 50¢.',{})).toBe('0,5 bitcoin, 50 rupi, 100 rúp và 50 xu.');expect(normalizeText('giá ₫ thấp, €10',{})).toBe('giá ₫ thấp, €10');});
 it('wraps English-only words in <en> only when code-switching is on',()=>{const cs={codeSwitch:true};expect(normalizeText('Cứ do it đi, gửi file cho team rồi push code.',{},cs)).toBe('Cứ do <en>it</en> đi, gửi <en>file</en> cho team rồi <en>push</en> code.');expect(normalizeText('Let it go là bài hát hay.',{},cs)).toBe('<en>Let it</en> go là bài hát hay.');expect(normalizeText('Gửi file nhé.',{})).toBe('Gửi file nhé.');});
 it('code-switching leaves Vietnamese, acronyms, links, cues and the dictionary alone',()=>{const cs={codeSwitch:true};for(const t of ['Hom nay troi dep, minh hoc bai.','Hôm nay minh di choi.','UBND và THPT ở điểm A, giá theo kg.','Tải https://x.vn/file.pdf và report.docx [chuckle] <en>do it</en> nhé.'])expect(normalizeText(t,{},cs)).toBe(t);expect(normalizeText('Họp meeting với Facebook. [nghỉ 0,5s] Gửi file đi.',{'meeting':'mít tinh'},cs)).toBe('Họp mít tinh với <en>Facebook</en>. [nghỉ 0,5s] Gửi <en>file</en> đi.');});
 it('reads the same with a dictionary compiled once as with a fresh copy of it, and recompiles a changed dictionary',()=>{const dict={'TP.HCM':'Thành phố Hồ Chí Minh','TP.':'thành phố ',AI:'ây ai',km:'ki lô mét','50k':'năm chục nghìn','đ/cp':'đồng một cổ phiếu'};
  for(const t of ['TP.HCM dùng AI, OpenAI và AIDS.','Giá 50k [nghỉ 0,5s] đi 5 km, TP. Huế, 25.000đ/cp','AI AI [thở dài] AI do it đi','Không có từ nào trong từ điển.'])for(const cs of [{},{codeSwitch:true}]){const first=normalizeText(t,dict,cs);expect(normalizeText(t,dict,cs)).toBe(first);expect(normalizeText(t,{...dict},cs)).toBe(first);}
  expect(normalizeText('AI và km',{...dict,AI:'trí tuệ nhân tạo'})).toBe('trí tuệ nhân tạo và ki lô mét');expect(normalizeText('AI và km',dict)).toBe('ây ai và ki lô mét');expect(normalizeText('AI và km',{})).toBe('AI và km');});
 it('compares poll answers by value',()=>{const jobs=[{id:'j1',status:'running',progress:0.5,error:null,result:{take:{id:'t1',words:[{text:'a',start_ms:0}]}}}];
  expect(jsonEqual(jobs,JSON.parse(JSON.stringify(jobs)))).toBe(true);expect(jsonEqual({a:1,b:[1,2]},{b:[1,2],a:1})).toBe(true);
  for(const other of [[{...jobs[0],progress:0.6}],[...jobs,jobs[0]],[],[{...jobs[0],result:{take:{id:'t1',words:[{text:'b',start_ms:0}]}}}],{0:jobs[0]},null,undefined])expect(jsonEqual(jobs,other)).toBe(false);
  expect(jsonEqual({error:null},{})).toBe(false);expect(jsonEqual({a:1},{b:1})).toBe(false);expect(jsonEqual(undefined,[])).toBe(false);expect(jsonEqual(0,'0')).toBe(false);});
 it('lets the dictionary win over number rules and keeps pause marks',()=>{expect(normalizeText('Giá 50k [nghỉ 0,5s] đ/cp',{'50k':'năm chục nghìn','đ/cp':'đồng một cổ phiếu'})).toBe('Giá năm chục nghìn [nghỉ 0,5s] đồng một cổ phiếu');expect(normalizeText('-2,5 [nghỉ 1s] 50k',{})).toBe('âm 2,5 [nghỉ 1s] 50 nghìn');});
 it('splits long prose without losing words',()=>{const x=Array.from({length:1000},()=> 'xin').join(' '); const parts=splitText(x);expect(parts.length).toBeGreaterThan(1);expect(parts.join(' ')).toBe(x);expect(parts.every(p=>p.length<=500)).toBe(true);});
 it('both halves of a split row keep its speaker, so a TXT export still joins them into one turn',()=>{
  const [a,b]=splitTranscript({id:'a',start_ms:0,end_ms:2000,text:'Xin chào bạn thân',speaker:1});expect([a.speaker,b.speaker]).toEqual([1,1]);
  expect(exportSubtitles([a,b,{id:'c',start_ms:2000,end_ms:3000,text:'Chào.',speaker:0}],'txt')).toBe('Người 2: Xin chào bạn thân\n\nNgười 1: Chào.');
  expect('speaker' in splitTranscript({id:'b',start_ms:0,end_ms:2000,text:'Một hai'})[1]).toBe(false);
 });
 it('splits and merges transcript preserving endpoints',()=>{const x={id:'a',start_ms:1000,end_ms:5000,text:'Xin chào bạn thân'};const parts=splitTranscript(x);expect(parts[0].start_ms).toBe(1000);expect(parts[1].end_ms).toBe(5000);expect(mergeTranscript(parts[0],parts[1]).text).toBe(x.text);});
});
describe('preview/export recipe invariants',()=>{
 const clip={duration_ms:5000,trim_start_ms:1000,trim_end_ms:4000,gap_ms:250,fade_in_ms:100,fade_out_ms:200,gain_db:0};
 it('uses same trimmed duration with gap',()=>expect(clipDuration(clip)).toBe(3250));
 it('rejects out-of-range trim',()=>expect(()=>validateRecipe({...clip,trim_end_ms:6000})).toThrow('Điểm cắt'));
 it('rejects overlapping fades',()=>expect(()=>validateRecipe({...clip,fade_in_ms:2000,fade_out_ms:2000})).toThrow('To dần và nhỏ dần'));
 it('splits a long TTS segment into readable cues that share its time',()=>{const text='Hôm nay trời Hà Nội trong xanh, gió nhẹ và nắng vàng trải dài khắp các con phố cổ. '.repeat(6)+'[nghỉ 0.5s] Hết.';const rows=ttsTranscript([{...clip,trim_start_ms:0,trim_end_ms:null,text,duration_ms:20000}]);expect(rows.length).toBeGreaterThan(5);expect(rows[0].start_ms).toBe(0);expect(rows.at(-1)!.end_ms).toBe(20000);for(const [i,r] of rows.entries()){expect(r.text.replace('\n',' ').length).toBeLessThanOrEqual(84);expect(r.text.split('\n').length).toBeLessThanOrEqual(2);for(const line of r.text.split('\n'))expect(line.length).toBeLessThanOrEqual(42);expect(r.end_ms).toBeGreaterThan(r.start_ms);if(i)expect(r.start_ms).toBe(rows[i-1].end_ms);}expect(rows.map(r=>r.text.replace('\n',' ')).join(' ')).toBe(spokenText(text));expect(exportSubtitles(rows,'srt')).not.toContain('nghỉ');});
 it('selecting a take trims to its speech edges, and a take without them plays whole',()=>{const take={id:'t',asset_id:'a',path:'a.wav',duration_ms:1600,sample_rate:48000,created_at:''};expect(takeTrim({...take,speech_start_ms:120,speech_end_ms:1480})).toEqual({trim_start_ms:120,trim_end_ms:1480});expect(takeTrim({...take,speech_start_ms:0,speech_end_ms:null})).toEqual({trim_start_ms:0,trim_end_ms:null});expect(takeTrim(take)).toEqual({trim_start_ms:0,trim_end_ms:null});expect(takeTrim(undefined)).toEqual({trim_start_ms:0,trim_end_ms:null});expect(takeTrim({...take,speech_start_ms:120,speech_end_ms:480},600)).toEqual({trim_start_ms:0,trim_end_ms:null});expect(takeTrim({...take,speech_start_ms:120,speech_end_ms:null},600)).toEqual({trim_start_ms:120,trim_end_ms:null});});
 it('exports TTS subtitles based on rendered clip positions',()=>expect(ttsTranscript([{...clip,text:'Một'},{...clip,text:'Hai'}])).toMatchObject([{start_ms:0,end_ms:3000,text:'Một'},{start_ms:3250,end_ms:6250,text:'Hai'}]));
});
describe('sentence-aware text import',()=>{
 // A search that tries every split of the gap takes seconds here.
 it('reads a line with a very long gap at once',()=>{
  const line='a'+' '.repeat(100_000)+'b',began=performance.now();
  expect(scriptChunks(line).map(c=>c.speaker)).toEqual(['Người dẫn']);expect(performance.now()-began).toBeLessThan(1000);
 });
 it('packs whole sentences up to the limit and never cuts a word',()=>{const sentence='Đây là một câu khá dài để kiểm tra việc gom câu.';const text=Array.from({length:30},()=>sentence).join(' ');const parts=splitText(text,200);expect(parts.length).toBeGreaterThan(1);expect(parts.every(p=>p.length<=200&&p.endsWith('.'))).toBe(true);expect(parts.join(' ')).toBe(text);});
 it('keeps abbreviations with dots inside words and treats newlines as boundaries',()=>{expect(splitText('Xin chào TP.HCM! Hôm nay 3.5 kg?\nDòng hai…  Dòng ba.')).toEqual(['Xin chào TP.HCM! Hôm nay 3.5 kg?','Dòng hai… Dòng ba.']);});
 it('falls back to word cuts only for a single oversized sentence',()=>{const long=Array.from({length:100},()=>'xin').join(' ');const parts=splitText(`Ngắn. ${long}. Cuối.`,50);expect(parts[0]).toBe('Ngắn.');expect(parts.every(p=>p.length<=50)).toBe(true);expect(parts.join(' ')).toBe(`Ngắn. ${long}. Cuối.`);});
});
const take=(id:string):Take=>({id,asset_id:'a'+id,path:id+'.wav',duration_ms:1000,sample_rate:48000,created_at:'t'});
describe('segment split and merge',()=>{
 it('never cuts a pause mark or cue in half',()=>{
  const halves=(t:string,cursor?:number)=>splitSegment(makeSegment(t),cursor).map(s=>s.text);
  expect(halves('một [nghỉ 0.5s] hai',9)).toEqual(['một [nghỉ 0.5s]','hai']);
  expect(halves('Một. Hai ba bốn [thở dài]',20)).toEqual(['Một. Hai ba bốn','[thở dài]']); // nothing follows the mark: split before it
  expect(halves('một hai [nghỉ 0.5s] ba',9)).toEqual(['một hai [nghỉ 0.5s]','ba']); // the space inside the mark is the closest to the middle
  expect(halves('một [nghỉ 0.5s] ba')).toEqual(['một','[nghỉ 0.5s] ba']);
  // Never a half of nothing but a pause mark: the worker rejects it.
  for(const [t,c] of [['chào [nghỉ 0.5s]',8],['chào [nghỉ 0.5s]',5],['[nghỉ 0.5s] hai',4],['[nghỉ 0.5s] hai',undefined],['[thở dài]',3],['[nghỉ 1s] [thở dài]',12]] as const)expect(()=>splitSegment(makeSegment(t),c)).toThrow('Đoạn');
  expect(halves('[nghỉ 0.5s] hai ba',4)).toEqual(['[nghỉ 0.5s] hai','ba']);
  // A run without spaces is cut at the limit, still around its marks.
  const run='ba,[nghỉ 0.5s]'.repeat(60),pieces=splitText(run);expect(pieces.join('')).toBe(run);expect(pieces.length).toBeGreaterThan(1);expect(pieces.every(p=>p.length<=500&&!/^[^[]*\]/.test(p)&&p.split('[').length===p.split(']').length)).toBe(true);
  const t0=performance.now();splitText('[nghỉ '.repeat(17_000));halves('một [nghỉ 0.5s] hai. '.repeat(1000));expect(performance.now()-t0).toBeLessThan(2000);
  const parts=splitText(Array(20).fill('xin [nghỉ 0.5s] chào').join(' '),30);
  expect(parts.join(' ')).toBe(Array(20).fill('xin [nghỉ 0.5s] chào').join(' '));expect(parts.every(p=>p.length<=30&&p.split('[').length===p.split(']').length&&!/\[nghỉ$|^0\.5s/.test(p))).toBe(true);
 });
 const seg={...makeSegment('Xin chào bạn. Tôi là Lan. Rất vui.'),takes:[take('t1')],selected_take_id:'t1',trim_end_ms:500};
 it('splits at the cursor: first keeps id and takes, second is fresh',()=>{const [a,b]=splitSegment(seg,'Xin chào bạn. Tôi là'.length);expect(a).toMatchObject({id:seg.id,text:'Xin chào bạn. Tôi là',takes:[take('t1')],selected_take_id:'t1'});expect(b.text).toBe('Lan. Rất vui.');expect(b.id).not.toBe(seg.id);expect(b).toMatchObject({takes:[],selected_take_id:null,trim_end_ms:null,speaker:seg.speaker,gap_ms:seg.gap_ms});expect(a.gap_ms).toBeLessThan(400);}); // cut inside a sentence: a short rest between the halves, the old one after them
 it('splits at the sentence boundary closest to the middle without a usable cursor',()=>{for(const c of [undefined,0,seg.text.length]){const [a,b]=splitSegment(seg,c);expect(a.text).toBe('Xin chào bạn.');expect(b.text).toBe('Tôi là Lan. Rất vui.');}});
 it('falls back to a word boundary and refuses one-word text',()=>{const [a,b]=splitSegment(makeSegment('một hai ba bốn'));expect([a.text,b.text]).toEqual(['một hai','ba bốn']);expect(()=>splitSegment(makeSegment('một'))).toThrow('Đoạn');});
 it('normalizes both halves with the dictionary',()=>{const [a,b]=splitSegment(makeSegment('Xin chào. TP.HCM đẹp.'),undefined,{'TP.HCM':'Thành phố'});expect(b.normalized_text).toBe('Thành phố đẹp.');expect(a.normalized_text).toBe('Xin chào.');});
 it('merges keeping the first id, takes and the second gap',()=>{const second={...makeSegment('Hai.'),takes:[take('t2')],gap_ms:700};const m=mergeSegments(seg,second);expect(m).toMatchObject({id:seg.id,text:seg.text+' Hai.',takes:[take('t1')],selected_take_id:'t1',gap_ms:700});});
});
describe('natural pauses',()=>{
 const heard=(rows:Parameters<typeof naturalGaps>[0])=>naturalGaps([...rows,{text:'Hết.',speaker:rows.at(-1)!.speaker}]).slice(0,-1).map(g=>g+160),middle=(a:number[])=>[...a].sort((x,y)=>x-y)[a.length>>1],lines=(f:(i:number)=>string,more={})=>Array.from({length:400},(_,i)=>({text:f(i),speaker:'Người dẫn',...more}));
 it('spread around their median as a person\'s do and never repeat',()=>{const rests=heard(lines(i=>`Đoạn số ${i}.`)),logs=rests.map(r=>Math.log(r/700)),mean=logs.reduce((a,b)=>a+b)/logs.length,spread=Math.sqrt(logs.reduce((a,b)=>a+(b-mean)**2,0)/logs.length);
  expect(Math.abs(mean)).toBeLessThan(0.05);expect(spread).toBeGreaterThan(0.22);expect(spread).toBeLessThan(0.32);
  for(let i=1;i<rests.length;i++)expect(Math.abs(rests[i]-rests[i-1]),`${i}`).toBeGreaterThan(10);
  const yes=(n:number)=>Array.from({length:n},()=>({text:'Vâng.',speaker:'Lan'}));expect(new Set(heard(yes(12))).size).toBeGreaterThan(5);
  const talk=lines(i=>i%10<4?'Vâng.':`Câu ${i}.`);expect(heard([...talk.slice(0,20),{text:'Câu mới.',speaker:'Người dẫn'},...talk.slice(20)]).slice(22).filter((r,i)=>r!==heard(talk)[i+21]).length,'an inserted line moves few of the later rests').toBeLessThan(8);});
 it('fit the place they stand at',()=>{const cue={cue_start_ms:0},cut=middle(heard(lines(i=>`câu còn dở ${i}`,cue))),sentence=middle(heard(lines(i=>`Câu ${i}.`,cue))),paragraph=middle(heard(lines(i=>`Câu ${i}.`))),scene=middle(heard(lines(i=>`Câu ${i}.`,{scene:true}))),chapter=middle(heard(lines(i=>`Câu ${i}.`,{chapter:'P1'})));
  expect([cut,sentence,paragraph,scene,chapter]).toEqual([cut,sentence,paragraph,scene,chapter].sort((a,b)=>a-b));expect(chapter/cut).toBeGreaterThan(3);
  const long=`${'từ '.repeat(150)}hết.`;expect(middle(heard(lines(i=>`${i} ${long}`)))).toBeLessThan(600);}); // passages too long to share one are of one paragraph
 it('leave a pause the user wrote as long as it says',()=>{expect(naturalGaps([{text:'Chờ. [nghỉ 2s]',speaker:'A'},{text:'Xong.',speaker:'A'},{text:'[nghỉ 1s] Đi.',speaker:'A'}]).slice(0,2)).toEqual([0,0]);});
 it('go on with a sentence that was split as with one sentence',()=>{const whole={...makeSegment('Hôm qua tôi đi chợ mua rau về nấu canh cho cả nhà cùng ăn.'),gap_ms:300},[a,b]=splitSegment(whole,'Hôm qua tôi đi chợ'.length);expect(naturalGaps([a,b])).toEqual([a.gap_ms,300]);expect(a.gap_ms).toBeLessThan(400);});
 it('make the old last rest anew when text follows, unless the user set it',()=>{
  const old=chunkSegments(scriptChunks('# Một\nCâu một.\nCâu hai.')),more=chunkSegments(scriptChunks('# Hai\nCâu ba.'),old),all=appendSegments(old,more),last=(gap_ms:number,before=old)=>appendSegments([...before.slice(0,-1),{...old.at(-1)!,gap_ms}],more)[before.length-1].gap_ms;
  expect(old.at(-1)!.gap_ms).toBe(300);expect(all.map(s=>s.gap_ms)).toEqual(naturalGaps(all));expect(all[2].gap_ms).toBeGreaterThan(600);expect(all.slice(0,2)).toEqual(old.slice(0,2));
  for(const set of [0,299,450,2000])expect(last(set)).toBe(set);
  expect(last(300,old.map(s=>({...s,gap_ms:300})))).toBe(300); // the whole text rests evenly
  expect(appendSegments([],more)).toEqual(more);expect(appendSegments(old,[])).toEqual(old);});
 it('come with the new segments, which keep nothing of a break between scenes',()=>{const [a]=chunkSegments(scriptChunks('Hết cảnh.\n***\nCảnh mới.'));expect('scene' in a).toBe(false);expect(a.gap_ms).toBe(naturalGaps(scriptChunks('Hết cảnh.\n***\nCảnh mới.'))[0]);});
});
describe('undo restore',()=>{
 const proj=(segments:Project['segments'],revision=0):Project=>({id:'p',name:'n',updated_at:`r${revision}`,revision,segments,transcript:[],dictionary:{},source_asset_id:null});
 it('keeps takes that landed after the snapshot and the current revision',()=>{const s0=makeSegment('a');const snap=proj([s0],1);const cur=proj([{...s0,text:'b',takes:[take('t1')],selected_take_id:'t1'}],3);const r=restoreSnapshot(snap,cur);expect(r).toMatchObject({revision:3,updated_at:'r3'});expect(r.segments[0]).toMatchObject({text:'a',takes:[take('t1')],selected_take_id:'t1'});});
 it('restores detached takes from the snapshot and keeps new segments that own takes',()=>{const a={...makeSegment('a'),takes:[take('t1')]},b=makeSegment('b');const fresh={...makeSegment('c'),takes:[take('t9')]},empty=makeSegment('d');const r=restoreSnapshot(proj([a,b]),proj([b,fresh,empty]));expect(r.segments.map(s=>s.id)).toEqual([a.id,fresh.id,b.id]);expect(r.segments[0].takes).toEqual([take('t1')]);});
 it('undo keeps the trim the server set with the take it selected',()=>{const s0=makeSegment('a');const snap=proj([s0],1);const cur=proj([{...s0,text:'b',takes:[take('t1')],selected_take_id:'t1',trim_start_ms:120,trim_end_ms:1480}],2);expect(restoreSnapshot(snap,cur).segments[0]).toMatchObject({text:'a',selected_take_id:'t1',trim_start_ms:120,trim_end_ms:1480});const chosen=proj([{...s0,takes:[take('t1')],selected_take_id:'t1',trim_start_ms:0,trim_end_ms:null}],1);expect(restoreSnapshot(chosen,cur).segments[0]).toMatchObject({trim_start_ms:0,trim_end_ms:null});});
});
describe('transcript rows',()=>{
 const rows=[{id:'a',start_ms:0,end_ms:2000,text:'x'},{id:'b',start_ms:2000,end_ms:3000,text:'y'}];
 it('inserts a one second row after the active row, or at the end',()=>{const r=addTranscriptRow(rows,'a');expect(r.map(x=>x.id)[0]).toBe('a');expect(r[1]).toMatchObject({start_ms:2000,end_ms:3000,text:''});expect(r).toHaveLength(3);const e=addTranscriptRow(rows,null);expect(e[2]).toMatchObject({start_ms:3000,end_ms:4000});expect(addTranscriptRow([],null)[0]).toMatchObject({start_ms:0,end_ms:1000});});
 it('labels job progress with a remaining-time estimate once it is meaningful',()=>{const start='2026-11-11T06:00:00Z',t=Date.parse(start);expect(progressLabel(0.05,start,t+60000)).toBe('5 %');expect(progressLabel(0.5,start,t+20*60000)).toBe('50 % · còn ~20 phút');expect(progressLabel(0.999,start,t+60000)).toBe('99 % · còn ~1 phút');expect(progressLabel(0.5,'bad',t)).toBe('50 %');});
 it('maps the job list to taskbar progress: none when idle, average of running jobs, indeterminate when unknown',()=>{
  const j=(status:string,progress=0)=>({status,progress});
  expect(taskbarProgress([])).toEqual({status:'none'});expect(taskbarProgress([j('succeeded',1),j('failed'),j('cancelled')])).toEqual({status:'none'});
  expect(taskbarProgress([j('running',0.5),j('running',0.3),j('succeeded',1)])).toEqual({status:'normal',progress:40});
  expect(taskbarProgress([j('running',1),j('queued')])).toEqual({status:'normal',progress:100});
  expect(taskbarProgress([j('running',2),j('running',0)])).toEqual({status:'normal',progress:50});expect(taskbarProgress([j('running',0.5),j('running',-1)])).toEqual({status:'normal',progress:25});
  expect(taskbarProgress([j('running')])).toEqual({status:'indeterminate'});expect(taskbarProgress([j('queued'),j('queued')])).toEqual({status:'indeterminate'});
 });
 it('marks batched TTS jobs that have not started as waiting',()=>{const start='2026-11-11T06:00:00Z',t=Date.parse(start);expect(jobProgressLabel('tts',0,start,t)).toBe('Chờ trong lô');expect(jobProgressLabel('tts',0.1,start,t+60000),'0.1 is where the reading begins').toBe('0 %');expect(jobProgressLabel('tts',0.28,start,t+10*60000)).toBe('20 % · còn ~40 phút');expect(jobProgressLabel('stt',0.5,start,t+60000)).toBe('50 % · còn ~1 phút');expect(jobProgressLabel('stt',0,start,t)).toBe('0 %');});
 it('searches ignoring case, tone marks and the stroke of đ, and maps hits back to the original text',()=>{
  const hits=(t:string,q:string)=>searchParts(t,q).filter(p=>p.hit).map(p=>p.text);
  expect(hits('Mua cá thu và Cá Thu.','ca thu')).toEqual(['cá thu','Cá Thu']);
  expect(hits('Đường đi','duong DI')).toEqual(['Đường đi']);
  expect(hits('cá','cá')).toEqual(['cá']);expect(hits('ca','cá')).toEqual(['ca']);
  expect(hits('cá thu','ca')).toEqual(['cá']);
  expect(hits('Xin chào','xyz')).toEqual([]);expect(hits('Xin chào','́')).toEqual([]);expect(hits('Xin chào','')).toEqual([]);
  expect(searchParts('a ế b','e').map(p=>p.text).join('')).toBe('a ế b');
  expect(searchParts('Xin chào','xyz')).toEqual([{text:'Xin chào',hit:false}]);expect(searchParts('Xin chào','́')).toEqual([{text:'Xin chào',hit:false}]);
  expect(searchParts('aa','a')).toEqual([{text:'a',hit:true},{text:'a',hit:true}]);
 });
 it('ranks quick-open names: 0 when every typed word is in the name, 1 when the typed letters appear in order, else null, ignoring case, tone marks and đ',()=>{
  expect(fuzzyRank('Làng chài · dự án mẫu','lang chai')).toBe(0);expect(fuzzyRank('Làng chài · dự án mẫu','CHAI  lang')).toBe(0);expect(fuzzyRank('Đường làng','duong')).toBe(0);expect(fuzzyRank('Làng chài','')).toBe(0);
  expect(fuzzyRank('Làng chài · dự án mẫu','lgch')).toBe(1);expect(fuzzyRank('Làng chài · dự án mẫu','lg ch')).toBe(1);expect(fuzzyRank('Làngchài','lg ch')).toBe(1);
  expect(fuzzyRank('Làng chài · dự án mẫu','xyz')).toBeNull();expect(fuzzyRank('Làng chài','chl')).toBeNull();expect(fuzzyRank('Làng chài','lang chai x')).toBeNull();
  // Ordering: a name holding the typed word ranks above one that only holds its letters in order, whatever the list order.
  expect(['Lớp anh ngữ Giang','Làng chài','Bản tin sáng','Làng nghề'].map(n=>fuzzyRank(n,'lang'))).toEqual([1,0,null,0]);
 });
 it('replaces text case-insensitively across rows and counts each match',()=>{const rows=[{id:'a',start_ms:0,end_ms:1000,text:'Chợ biến thành, biến thành'},{id:'b',start_ms:1000,end_ms:2000,text:'không đổi'}];const r=replaceInTranscript(rows,'BIẾN thành','Bến Thành');expect(r.count).toBe(2);expect(r.rows[0].text).toBe('Chợ Bến Thành, Bến Thành');expect(r.rows[1]).toBe(rows[1]);expect(replaceInTranscript(rows,'',"x")).toEqual({rows,count:0});expect(replaceInTranscript(rows,'a.b','x').count).toBe(0);});
 it('finds the row being heard at a playback position',()=>{const rows=[{id:'a',start_ms:0,end_ms:1000,text:''},{id:'b',start_ms:1500,end_ms:2000,text:''}];expect(rowAt(rows,999)).toBe('a');expect(rowAt(rows,1000)).toBeNull();expect(rowAt(rows,1500)).toBe('b');expect(rowAt(rows,2000)).toBeNull();});
 it('treats every spelling of a pause mark alike and leaves it alone with the English-word switch on',()=>{const cs={codeSwitch:true};for(const m of ['[nghỉ]','[nghi]','[pause]','[PAUSE]','[Nghi 2s]','[pause 2 sec]','[pause 1,5 seconds]','[nghỉ 2 giay]','[nghỉ abc]','[nghi 2 phút]','[pause 2 phút]','[ nghỉ 300 ms ]']){expect(normalizeText(`Họp Facebook ${m} gửi file đi.`,{},cs)).toBe(`Họp <en>Facebook</en> ${m} gửi <en>file</en> đi.`);expect(spokenText(`A ${m}  B`)).toBe('A B');}for(const t of ['[nghi ngờ]','[Nghi vấn]','[nghi lễ]']){expect(spokenText(`A ${t} B`)).toBe(`A ${t} B`);expect(normalizeText(`Họp Facebook ${t} gửi file đi.`,{},{codeSwitch:true})).toBe(`Họp <en>Facebook</en> ${t} gửi <en>file</en> đi.`);}expect(spokenText('Nghỉ ngơi [pausex] [nghỉngơi] nhé')).toBe('Nghỉ ngơi [pausex] [nghỉngơi] nhé');});
 it('keeps emotion cues away from every text rule and out of subtitles',()=>{const cs={codeSwitch:true},dict={'cười':'CƯỜI','Hay':'Hay'};for(const c of ['[cười]','[thở dài]','[hắng giọng]','[chuckle]','[Sigh]','[clear throat]','[cuoi]','[tho dai]','[hang giong]','[ cười ]']){expect(normalizeText(`Họp Facebook ${c} gửi file 50k.`,dict,cs)).toBe(`Họp <en>Facebook</en> ${c} gửi <en>file</en> 50 nghìn.`);expect(spokenText(`A ${c} B`)).toBe('A B');}expect(normalizeText('Nghe hay quá [cười].',dict)).toBe('Nghe hay quá [cười].');expect(spokenText('Nghe [ghi chú] [thở  dài]')).toBe('Nghe [ghi chú] [thở dài]');});
 it('inserts a tag at the cursor with spaces only where it would touch a word',()=>{expect(insertAtCursor('chào bạn',4,4,'[cười]')).toEqual({text:'chào [cười] bạn',caret:11});expect(insertAtCursor('chào bạn',8,8,'[cười]')).toEqual({text:'chào bạn [cười] ',caret:16});expect(insertAtCursor('chào bạn',0,0,'[cười]')).toEqual({text:'[cười] chào bạn',caret:7});expect(insertAtCursor('chào hay bạn',5,8,'[thở dài]')).toEqual({text:'chào [thở dài] bạn',caret:14});expect(insertAtCursor('chào bạn',3,3,'[cười]')).toEqual({text:'chà [cười] o bạn',caret:11});expect(insertAtCursor('',0,0,'[cười]')).toEqual({text:'[cười] ',caret:7});expect(insertAtCursor('ab',9,1,'[x]').text).toBe('ab [x] ');});
 it('keeps pause marks out of dictionary rules and out of subtitles',()=>{expect(normalizeText('Nghỉ ngơi [nghỉ 0,5s] rồi đi',{'nghỉ':'NGHỈ','Nghỉ':'Ngơi'})).toBe('Ngơi ngơi [nghỉ 0,5s] rồi đi');expect(spokenText('A [nghỉ 1s]  B [NGHỈ 200ms]')).toBe('A B');expect(spokenText('giữ [ghi chú]')).toBe('giữ [ghi chú]');});
 it('summarizes a Whisper take check and ignores soft mismatches',()=>{expect(checkSummary(undefined)).toBeNull();expect(checkSummary({model:'whisper-small',error:'x'})).toBeNull();expect(checkSummary({model:'whisper-small',heard:'chợ',mismatches:[{expected:'chợ',heard:'trợ',soft:true}]})?.tone).toBe('ok');const w=checkSummary({model:'whisper-small',heard:'h',mismatches:[{expected:'bến',heard:'biến',soft:false},{expected:'a',heard:'',soft:false},{expected:'b',heard:'c',soft:false}]})!;expect(w.tone).toBe('warn');expect(w.label).toBe('Có thể đọc sai: “bến” → “biến”, “a” → “…” +1');});
 it('names the words the voice said again, wherever they are, and keeps other extra words apart',()=>{
  // Mismatches as worker/main.py compare_words (difflib) reports them.
  const sum=(heard:string,...extra:string[])=>checkSummary({model:'whisper-small',heard,mismatches:extra.map(e=>({expected:'',heard:e,soft:false}))})!;
  expect(sum('Hãy chủ động thay đổi. Chủ động thay đổi.','chủ động thay đổi')).toEqual({tone:'warn',label:'Giọng lặp lại “chủ động thay đổi”: nên tạo lại',detail:'Nghe lại thấy: “Hãy chủ động thay đổi. Chủ động thay đổi.” Bấm “Tạo bản đọc mới” để đọc lại đoạn này.'});
  for(const [heard,extra] of [['Hãy chủ động thay đổi. Chủ động thay đổi. Chủ động thay đổi.','chủ động thay đổi chủ động thay đổi'],['Hãy chủ động thay đổi. Thay đổi. Thay đổi. Thay đổi.','thay đổi thay đổi thay đổi'],['Ta đi thôi thôi thôi.','thôi thôi'],['Hôm nay trời rất rất đẹp.','rất'],['Đi, đi, đi, đi, đi.','đi']])expect(sum(heard,extra).label).toBe(`Giọng lặp lại “${extra}”: nên tạo lại`);
  expect(sum('a b c b c d','b c','d').label).toBe('Giọng lặp lại “b c”: nên tạo lại');
  expect(sum('Hãy chủ động nhé','nhé').label).toBe('Có thể đọc sai: “…” → “nhé”');
  // The same words far from each other are not a repeat.
  expect(sum('Anh đi chợ rồi anh về','anh').label).toBe('Có thể đọc sai: “…” → “anh”');
 });
 it('shows the doubt of the engine when the check has no warning, and ignores a check that heard more words than anyone can say',()=>{
  const take=(t:object)=>takeSummary({id:'t',asset_id:'a',path:'a.wav',duration_ms:600,created_at:'',...t} as Take),ok={model:'whisper-small',heard:'Thật sao',mismatches:[]};
  expect(takeSummary(undefined)).toBeNull();expect(take({})).toBeNull();expect(take({reread:1})).toBeNull();expect(take({check:ok})?.tone).toBe('ok');
  const doubt={tone:'warn',label:'Có thể lặp chữ',detail:'Nghe như có tiếng thừa ở: “Xa xa, xa xa.”.',again:true};
  expect(take({doubtful:['Xa xa, xa xa.']})).toEqual(doubt);expect(take({doubtful:['Xa xa, xa xa.'],check:ok}),'the check heard the right words').toEqual(take({check:ok}));
  const wrong={...ok,heard:'Xa xa xa',mismatches:[{expected:'',heard:'xa',soft:false}]};expect(take({doubtful:['Xa xa.'],check:wrong})?.label).toBe('Giọng lặp lại “xa”: nên tạo lại');
  expect(take({careful:true})).toBeNull();expect(take({careful:true,misread:['chiếu','ngả','cột']})).toEqual({tone:'warn',label:'Có thể đọc sai “chiếu”, “ngả” +1',detail:'Đã đọc nhiều lần mà chỗ này vẫn nghe chưa rõ.',again:true});
  expect(take({careful:true,misread:['chiếu'],check:ok}),'the check heard the right words').toEqual(take({check:ok}));
  for(const [text,word,found] of [['Chiều nay ngồi chiếu.','chiều','Chiều'],['Anh ngã xuống.','ngả',null],['Có 15 người.','mười lăm',null],['Ba người.','ngườ',null],['Giá 5 (năm) xu.','(năm','(năm'],['Nhà TP. Huế.','huế','Huế']] as const)expect(wordIn(text,word),word).toBe(found);
  for(const reading_check of [undefined,'missing','damaged','failed'] as const)expect(take({careful:false,reading_check}),'read once is no doubt').toBeNull();expect(take({careful:false,reading_check:'missing',doubtful:['x y']})?.tone).toBe('warn');
  const marked=(id:string)=>({id,misread:['bã'],doubtful:['a a'],careful:true,path:`${id}.wav`}) as unknown as Take,row=acceptTake({id:'s',selected_take_id:'t',takes:[marked('t'),marked('u')]} as unknown as Segment);
  expect(row.takes[0],'only the marks go').toEqual({id:'t',careful:true,path:'t.wav'});expect(takeSummary(row.takes[0])).toBeNull();expect(row.takes[1]).toEqual(marked('u'));
  // What whisper-small heard in a 0.6 s take of "Thật sao?".
  const heard='Hãy subscribe cho kênh Ghiền Mì Gõ Để không bỏ lỡ những video hấp dẫn',madeUp={...ok,heard,mismatches:[{expected:'thật sao',heard:heard.toLowerCase(),soft:false}]};
  expect(take({check:madeUp})).toBeNull();expect(take({duration_ms:6000,check:madeUp})?.tone).toBe('warn');expect(take({duration_ms:1000,speed:2,check:madeUp})?.tone,'two seconds of speech before the speed').toBe('warn');
 });
 it('a script made from the transcript keeps the time span of the rows it joins',()=>{const r=(text:string,start_ms:number,end_ms:number,speaker:number)=>({id:text,start_ms,end_ms,text,speaker});expect(transcriptToScript([r('Chào.',1000,2000,0),r('Khỏe không?',2100,3500,0),r('Khỏe.',3600,4200,1)])).toEqual([{speaker:'Người 1',text:'Chào. Khỏe không?',cue_start_ms:1000,cue_end_ms:3500},{speaker:'Người 2',text:'Khỏe.',cue_start_ms:3600,cue_end_ms:4200}]);});
 it('split shares a cue by text length and merge spans both cues',()=>{const s={...makeSegment('Một hai ba. Bốn năm sáu bảy tám.'),cue_start_ms:1000,cue_end_ms:4200};const [a,b]=splitSegment(s);expect([a.cue_start_ms,a.cue_end_ms,b.cue_start_ms,b.cue_end_ms]).toEqual([1000,2135,2135,4200]);expect(mergeSegments(a,b)).toMatchObject({cue_start_ms:1000,cue_end_ms:4200});expect(mergeSegments({...a,cue_start_ms:5000,cue_end_ms:6000},b)).toMatchObject({cue_start_ms:2135,cue_end_ms:6000});const [c,d]=splitSegment(makeSegment('Một hai ba. Bốn năm.'));expect([c.cue_start_ms,d.cue_start_ms,mergeSegments(c,d).cue_end_ms]).toEqual([undefined,undefined,undefined]);});
 it('dub plan places takes at their cues, speeds up at most 1.5x and pushes the next take back',()=>{const c=(duration_ms:number,cue_start_ms:number|null,cue_end_ms:number|null)=>({duration_ms,trim_start_ms:0,trim_end_ms:null,gap_ms:300,fade_in_ms:0,fade_out_ms:0,gain_db:0,cue_start_ms,cue_end_ms});
  // 1.2 s in a 2 s cue: as is. 3 s in a 2.5 s cue: 1.2x. 4 s in a 2 s cue: capped at 1.5x, runs 667 ms over and pushes the next take (50 ms gap). No cue: after the previous gap.
  const r=dubPlan([c(1200,500,2500),c(3000,3000,5500),c(4000,6000,8000),c(1000,8500,10000),c(500,null,null)]);
  expect(r.places.map(p=>[p.at_ms,Number(p.rate.toFixed(3))])).toEqual([[500,1],[3000,1.2],[6000,1.5],[8717,1],[10017,1]]);
  expect([r.sped_up,r.pushed,r.max_push_ms,r.length_ms]).toEqual([2,1,217,10517]);
  expect(dubPlan([c(1000,3000,5000)]).places[0].at_ms).toBe(3000);expect(dubPlan([c(1000,0,0)]).places[0].rate).toBe(1.5);expect(dubPlan([c(1000,0,4000)]).length_ms).toBe(4000);
 });
 it('timeline subtitles follow the dub plan and show each take at least as long as its cue',()=>{const c=(text:string,duration_ms:number,cue_start_ms:number,cue_end_ms:number)=>({text,duration_ms,trim_start_ms:0,trim_end_ms:null,gap_ms:300,fade_in_ms:0,fade_out_ms:0,gain_db:0,cue_start_ms,cue_end_ms});
  const clips=[c('Một.',1000,500,2500),c('Hai.',4000,2600,4600)];expect(ttsTranscript(clips,true).map(r=>[r.start_ms,r.end_ms])).toEqual([[500,2500],[2600,5267]]);expect(ttsTranscript(clips).map(r=>[r.start_ms,r.end_ms])).toEqual([[0,1000],[1300,5300]]);
 });
 it('matches script words to the words Whisper heard, in order',()=>{
  expect(matchWords(['xin','chào','các','bạn'],[{text:'Xin',start_ms:100},{text:'chào, à',start_ms:300},{text:'cả',start_ms:500},{text:'bạn.',start_ms:700}])).toEqual({match:[0,1,-1,4],starts:[100,300,300,500,700]});
  expect(matchWords(['một'],[]).match).toEqual([-1]);
 });
 it('starts a TTS subtitle cue where the self-check heard its first word',()=>{
  const text='Hôm nay trời Hà Nội trong xanh, gió nhẹ và nắng vàng. Chúng tôi kiểm tra giọng đọc tiếng Việt trên máy tính.';
  const heard=(chung:number,word='Chúng')=>[{text:'Hôm',start_ms:250},{text:'nay',start_ms:420},{text:'vàng.',start_ms:2900},{text:word,start_ms:chung},{text:'tôi',start_ms:3600},{text:'tính.',start_ms:5600}];
  const c={text,duration_ms:6000,trim_start_ms:200,trim_end_ms:null,gap_ms:0,fade_in_ms:0,fade_out_ms:0,gain_db:0};
  const edges=(clip:typeof c&{words?:{text:string;start_ms:number}[];cue_start_ms?:number;cue_end_ms?:number},dub=false)=>ttsTranscript([clip],dub).map(r=>[r.start_ms,r.end_ms]);
  const byChars=edges(c);expect(byChars.length).toBe(2);expect(byChars[0][1]).not.toBe(3200);
  // 'Chúng' at 3400 ms in the take, 200 ms trimmed off: the second cue starts at 3200 ms.
  expect(edges({...c,words:heard(3400)})).toEqual([[0,3200],[3200,5800]]);
  // Placed at 1000 ms and sped up 1.5x on the subtitle timeline: 1000 + 3200 / 1.5.
  expect(edges({...c,words:heard(3400),cue_start_ms:1000,cue_end_ms:4000},true)).toEqual([[1000,3133],[3133,4867]]);
  // A misheard first word, or a time before the trim, keeps the character count.
  expect(edges({...c,words:heard(3400,'Trúng')})).toEqual(byChars);expect(edges({...c,words:heard(100)})).toEqual(byChars);
  // The same misheard word between a matched word ('vàng') and the cue's next two words ('tôi kiểm') times the cue.
  const misheard=heard(3400,'Trúng');misheard.splice(5,0,{text:'kiểm',start_ms:3800});expect(edges({...c,words:misheard})).toEqual([[0,3200],[3200,5800]]);
 });
 it('ignores a heard word that matches the same word elsewhere, or squeezes a cue',()=>{
  const at=(text:string,words:[string,number][],duration_ms=12000)=>ttsTranscript([{text,duration_ms,trim_start_ms:0,trim_end_ms:null,gap_ms:0,fade_in_ms:0,fade_out_ms:0,gain_db:0,words:words.map(([text,start_ms])=>({text,start_ms}))}]).map(r=>[r.start_ms,r.end_ms]);
  // Whisper spells the prices out and drops the second cue's first word 'Là'; the 'là' of the first cue must not start the second.
  const price='Giá bán là 1.234.567 VNĐ/m2; 2.345.678 VNĐ/m2; 3.456.789 VNĐ/m2; 4.567.890 VNĐ/m2. Là con số rất cao so với mặt bằng chung của thị trường hiện nay.';
  expect(at(price,[['Giá',0],['bàn',200],['là',400],['một',600],['triệu',900],['hai',2500],['ba',4000],['bốn',4500],['con',7900],['số',8100]])).toEqual(at(price,[]));
  // Word times that collapse (3000, 3010, 3020 ms) keep the first cue start and leave the next cue its share of the time.
  const rain='Câu thứ nhất nói về trời mưa to suốt cả buổi sáng nay. Xin mọi người mang theo áo mưa khi ra đường nhé. Chúng tôi sẽ cập nhật thời tiết vào buổi chiều.';
  const rows=at(rain,[['Câu',0],['thứ',200],['Xin',3000],['mọi',3010],['Chúng',3020],['tôi',3030]],9000);
  expect(rows.length).toBe(3);expect(rows[1][0]).toBe(3000);expect(rows[2][0]-rows[1][0]).toBeGreaterThan(1000);
 });
 it('dub overruns name the takes that still run past their cue at 1.5x and by how much, not the ones only pushed back',()=>{const t=(id:string,duration_ms:number)=>({id,asset_id:'a',path:'a.wav',duration_ms,sample_rate:48000,created_at:''}),s=(id:string,ms:number,cue_start_ms:number,cue_end_ms:number)=>({...makeSegment('Câu.'),id,cue_start_ms,cue_end_ms,takes:[t('t'+id,ms)],selected_take_id:'t'+id});
  expect([...dubOverruns([s('a',4000,0,2000),s('b',3000,2100,4100),s('c',1000,5000,7000)])]).toEqual([['a',667]]);
  expect(dubOverruns([{...s('a',4000,0,2000),selected_take_id:null}]).size).toBe(0);expect(dubOverruns([{...s('a',4000,0,2000),trim_start_ms:5000}]).size).toBe(0);
  expect(dubPlan([{...s('a',3000,0,2000),duration_ms:3000}]).places[0].over_ms).toBe(0);expect(dubPlan([{...s('a',1000,0,0),duration_ms:1000}]).places[0].over_ms).toBe(667);});
 it('dub summary counts the fit or waits for every take',()=>{const t={id:'t',asset_id:'a',path:'a.wav',duration_ms:4000,sample_rate:48000,created_at:''};const s={...makeSegment('Hai.'),cue_start_ms:0,cue_end_ms:2000,takes:[t],selected_take_id:'t'};expect(dubSummary([s,{...s,id:'b',cue_start_ms:2100,cue_end_ms:5000}])).toBe('2 đoạn đọc nhanh hơn · 1 đoạn bị lùi (tối đa 0,62 s)');expect(dubSummary([{...s,selected_take_id:null}])).toBe('');expect(dubSummary([{...s,trim_start_ms:5000}])).toBe('Điểm cắt và khoảng nghỉ phải nằm trong thời lượng bản đọc');});
 it('turns a diarized transcript into one script line per speaker turn',()=>{const r=(id:string,text:string,speaker?:number)=>({id,start_ms:0,end_ms:1,text,speaker});expect(transcriptToScript([r('a','Chào bạn.',0),r('b','Hôm nay thế nào?',0),r('c','Ổn.',1),r('d','  ',1),r('e','Tốt.',0)])).toMatchObject([{speaker:'Người 1',text:'Chào bạn. Hôm nay thế nào?'},{speaker:'Người 2',text:'Ổn.'},{speaker:'Người 1',text:'Tốt.'}]);expect(transcriptToScript([r('a','x'),r('b','y')])).toMatchObject([{speaker:'Người dẫn',text:'x y'}]);expect(transcriptToScript([r('a','aaaa',0),r('b','bbbb',0)],6)).toHaveLength(2);});
 it('marks waveform bars as trimmed or played',()=>{const trim={trim_start_ms:1000,trim_end_ms:3000};expect(barState(0,10,4000,trim,null)).toBe('trimmed');expect(barState(9,10,4000,trim,null)).toBe('trimmed');expect(barState(3,10,4000,trim,null)).toBe('');expect(barState(3,10,4000,trim,1500)).toBe('played');expect(barState(5,10,4000,trim,1500)).toBe('');expect(barState(9,10,4000,{trim_start_ms:0,trim_end_ms:null},null)).toBe('');});
 it('offers every transcript speaker plus one new one',()=>{const r=(speaker?:number)=>({id:'x',start_ms:0,end_ms:1,text:'a',speaker});expect(speakerSlots([r(0),r(2),r()])).toBe(4);expect(speakerSlots([r()])).toBe(1);expect(speakerSlots([])).toBe(1);expect(speakerSlots(Array.from({length:200_000},(_,i)=>r(i%3)))).toBe(4);});
 it('validates ranges the way the backend does',()=>{expect(validRange(0,1)).toBe(true);for(const [a,b] of [[5,5],[6,5],[-1,5],[0,NaN]])expect(validRange(a,b)).toBe(false);});

 it('splits a pasted script by "Tên:" and "[Tên]:" labels and keeps a label running until the next one',()=>{
  expect(scriptChunks('Mai: Chào anh.\nAnh vẫn khỏe chứ?\n[Nam]: Khỏe, cảm ơn.\nMai: Hẹn gặp lại.')).toEqual([{speaker:'Mai',text:'Chào anh.'},{speaker:'Mai',text:'Anh vẫn khỏe chứ?'},{speaker:'Nam',text:'Khỏe, cảm ơn.'},{speaker:'Mai',text:'Hẹn gặp lại.'}]);
  expect(scriptChunks('Lời dẫn đầu.\nMai: A.\nNam: B.')).toEqual([{speaker:'Người dẫn',text:'Lời dẫn đầu.'},{speaker:'Mai',text:'A.'},{speaker:'Nam',text:'B.'}]);
 });
 it('treats a single label, times, URLs and long or numbered names as plain text',()=>{
  const plain=(t:string)=>expect(scriptChunks(t).every(c=>c.speaker==='Người dẫn')).toBe(true);
  plain('Lưu ý: đọc chậm.\nCâu thứ hai.');plain('Lúc 8:30 sáng.\nHết giờ 9:45 rồi.');plain('Xem http://a.vn/x\nhttps://b.vn/y');plain(`${'a'.repeat(31)}: một\nMai2: hai\nlink www.x.vn: ba`);
  expect(scriptChunks('Lưu ý: đọc chậm.\nCâu thứ hai.').map(c=>c.text)).toEqual(['Lưu ý: đọc chậm.','Câu thứ hai.']);
 });
});
describe('normalization highlights',()=>{
 const dict={'TP.HCM':'Thành phố Hồ Chí Minh',AI:'ây ai',km:'ki lô mét'};
 it('the highlighted parts join back to exactly what is sent to TTS, for every rule the normalization tests cover',()=>{
  const inputs=['TP.HCM dùng AI.','OpenAI và AI, AIDS, 60kmh và 5 km, TP.HCM','**Chú ý:** xem [trang này](https://x.com).\n# Tiêu đề\n> Trích dẫn\n<i>Xin chào</i> {\an8}các bạn ♪ hạng #1, 5 * 3, <font color="red">đỏ</font>','Cứ do <en>it</en> đi','Ngày 10/11/2026, giá 20.000đ.','giá 25.000đ/cp, vàng 7.500.000 đ/cây','đ/c Lan, 25.000 đ/kg','-2,5°C, nhiệt độ −0,5 độ','từ 1,5-2,5 độ, -2.5, -3','Cà phê 50k, trà 1,5k, 100k/tháng','màn hình 4K, 5kg, 3km, mã ak47k','doanh thu 1.2B, 0,5B','lớp 12B, tầng 3B','tỷ giá từ 1.1200 về 1.0850.','ngày 1.2026, giá 13.1200, 1.120.000 người','0,5₿, ₹50, 100₽ và 50¢.','giá ₫ thấp, €10','Cứ do it đi, gửi file cho team rồi push code.','Let it go là bài hát hay.','Họp meeting với Facebook. [nghỉ 0,5s] Gửi file đi.','Giá 50k [nghỉ 0,5s] đ/cp','-2,5 [nghỉ 1s] 50k','Nghe hay quá [cười].','Nghỉ ngơi [nghỉ 0,5s] rồi đi','Ông nói thế.[1] Rồi đi[12], về nhà.','Chú thích¹ ở đây²³ và năm 2020⁴.','[nghỉ 1s]¹ [cười]²','Hết cảnh.\n***\nCảnh mới.','3.5*2 = 7 và *nghiêng* --- dài','  hai  khoảng   trắng  ',''];
  for(const text of inputs)for(const d of [{},dict])for(const codeSwitch of [false,true])expect(normalizedParts(text,d,{codeSwitch}).parts.map(p=>p.text).join('')).toBe(normalizeText(text,d,{codeSwitch}));
 });
 it('marks what a dictionary rule changed with its key, and what a text rule changed without one',()=>{
  expect(normalizedParts('TP.HCM dùng AI.',dict).parts).toEqual([{text:'Thành phố Hồ Chí Minh',changed:true,rule:'“TP.HCM” → “Thành phố Hồ Chí Minh”'},{text:' dùng ',changed:false},{text:'ây ai.',changed:true,rule:'“AI” → “ây ai”'}]);
  expect(normalizedParts('Giá 50k ngày 1/2/2024 [nghỉ 0,5s] xong',{}).parts).toEqual([{text:'Giá ',changed:false},{text:'50 nghìn',changed:true},{text:' ngày ',changed:false},{text:'1 tháng 2 năm 2024',changed:true},{text:' [nghỉ 0,5s] xong',changed:false}]);
  expect(normalizedParts('Không có gì đổi.',dict).parts).toEqual([{text:'Không có gì đổi.',changed:false}]);
  expect(normalizedParts('',dict).parts).toEqual([]);
 });
 it('keeps marking a long segment whose changes sit near one end',()=>{
  const long=Array(2500).fill('chữ').join(' ');
  for(const text of [`${long} dùng AI`,`AI ${long}`]){const marked=normalizedParts(text,dict).parts.filter(p=>p.changed);expect(marked).toEqual([{text:'ây ai',changed:true,rule:'“AI” → “ây ai”'}]);}
  // Changes at both ends of so many words are too much to align: the text is shown unmarked and the inspector says why.
  const both=normalizedParts(`AI ${long} AI`,dict);expect(both.tooLong).toBe(true);expect(both.parts).toEqual([{text:normalizeText(`AI ${long} AI`,dict),changed:false}]);
  expect(normalizedParts(`${long} dùng AI`,dict).tooLong).toBe(false);
 });
});
describe('chapters',()=>{
 const segs=(...ch:(string|null)[])=>ch.map((chapter,i)=>({...makeSegment(`Câu ${i+1}.`),chapter}));
 it('a [P<digits>] line starts a chapter; a marker alone or with text on its line both work and are never spoken',()=>{
  expect(scriptChunks('[P1]\nMột.\nHai.\n[ p2 ] Ba.\nBốn.')).toEqual([{speaker:'Người dẫn',text:'Một.',chapter:'P1'},{speaker:'Người dẫn',text:'Hai.'},{speaker:'Người dẫn',text:'Ba.',chapter:'P2'},{speaker:'Người dẫn',text:'Bốn.'}]);
  expect(scriptChunks('[P01] Mở đầu.').map(c=>c.chapter)).toEqual(['P01']);
 });
 it('only a marker at the start of a line counts, and text without markers is unchanged',()=>{
  expect(scriptChunks('Xem [P1] ở trên.\n[Mục P1] khác.\n[P1x] không phải.')).toEqual([{speaker:'Người dẫn',text:'Xem [P1] ở trên.'},{speaker:'Người dẫn',text:'[Mục P1] khác.'},{speaker:'Người dẫn',text:'[P1x] không phải.'}]);
  expect(scriptChunks('Một.\nHai.').some(c=>'chapter' in c)).toBe(false);
 });
 it('a marker keeps the current speaker, can carry a "Tên: lời" line, and waits for the next text when empty',()=>{
  expect(scriptChunks('Mai: Chào.\n[P1]\nAnh khỏe chứ?\n[P2] Nam: Khỏe.\n[P3]\n[P4]\nHết.')).toEqual([
   {speaker:'Mai',text:'Chào.'},{speaker:'Mai',text:'Anh khỏe chứ?',chapter:'P1'},{speaker:'Nam',text:'Khỏe.',chapter:'P2'},{speaker:'Nam',text:'Hết.',chapter:'P4'}]);
 });
 it('groups segments by their nearest chapter start, with the lead-in as P0, and none without markers',()=>{
  expect(chapterGroups(segs(null,null))).toEqual([]);
  expect(chapterGroups(segs(null,'P1',null,'P2')).map(g=>[g.label,g.segments.length])).toEqual([['P0',1],['P1',2],['P2',1]]);
  expect(chapterGroups(segs('P1',null,'  ')).map(g=>[g.label,g.segments.length])).toEqual([['P1',3]]);
 });
 it('an audiobook names the first segment of each chapter, cuts long titles between characters and refuses over 1,000 chapters',()=>{
  expect(audiobook(' Truyện ',segs(null,' P1 ',null,'P2'))).toEqual({title:'Truyện',chapters:[{index:0,title:'P0'},{index:1,title:'P1'},{index:3,title:'P2'}]});
  expect(audiobook('  ',segs(null,null))).toEqual({title:undefined,chapters:[]});
  expect(audiobook('ạ'.repeat(171),segs('😀'.repeat(129)))).toEqual({title:'ạ'.repeat(170),chapters:[{index:0,title:'😀'.repeat(128)}]});
  expect(audiobook('x',segs(...Array(1000).fill('P'))).chapters).toHaveLength(1000);
  expect(()=>audiobook('x',segs(...Array(1001).fill('P')))).toThrow('tối đa 1.000 chương');
 });
 it('a video shows chapter names or the project name, but no name that repeats the text and none before the first chapter',()=>{
  const text=(t:string,...chapters:(string|null)[])=>segs(...chapters).map(s=>({...s,text:t}));
  expect(videoTitles('Dế Mèn phiêu lưu ký',text('Tôi sống độc lập.',null))).toEqual({title:'Dế Mèn phiêu lưu ký',chapters:[]});
  for(const name of ['Tôi sống…','Dự án mới',' '])expect(videoTitles(name,text('Tôi sống độc lập.',null)).title,name).toBeUndefined();
  expect(videoTitles('x',text('a',null,'P1','P2')).chapters).toEqual([{index:1,title:'P1'},{index:2,title:'P2'}]);
  expect(videoTitles('x',text('a','P1',null)).chapters).toEqual([{index:0,title:'P1'}]);
  expect(()=>videoTitles('x',segs(...Array(1001).fill('P')))).toThrow('MP4 chứa tối đa');
 });
 it('names chapter files with a 3-digit order and a sanitized label',()=>{
  expect([chapterFileName(1,'P1'),chapterFileName(12,'Chương 3: Mở/đầu?'),chapterFileName(2,'***'),chapterFileName(3,'a_b-c')]).toEqual(['001-P1','012-Chương_3_Mởđầu','002','003-a_b-c']);
 });
 it('file names compose decomposed labels and cap the label part',()=>{
  const nfd='Chương Mở đầu'.normalize('NFD');expect(nfd).not.toBe(nfd.normalize('NFC'));
  expect(chapterFileName(1,nfd)).toBe('001-Chương_Mở_đầu');
  expect(chapterFileName(1,'x'.repeat(300))).toBe('001-'+'x'.repeat(80));
 });
 it('a marker right after a speaker label, or followed by a colon, is stripped and never spoken',()=>{
  expect(scriptChunks('Lan: [P1] Xin chào.\nMai: Chào.')).toEqual([{speaker:'Lan',text:'Xin chào.',chapter:'P1'},{speaker:'Mai',text:'Chào.'}]);
  expect(scriptChunks('[P1]: Xin chào.')).toEqual([{speaker:'Người dẫn',text:'Xin chào.',chapter:'P1'}]);
  expect(scriptChunks('[P2]：Hai.')).toEqual([{speaker:'Người dẫn',text:'Hai.',chapter:'P2'}]);
  // a lone label stays text (needs two labels), but the marker still goes
  expect(scriptChunks('Lan: [P3] Xin chào.')).toEqual([{speaker:'Người dẫn',text:'Lan: Xin chào.',chapter:'P3'}]);
  // a marker later in the text is still just text
  expect(scriptChunks('Lan: Xem [P1] ở trên.\nMai: Vâng.')).toEqual([{speaker:'Lan',text:'Xem [P1] ở trên.'},{speaker:'Mai',text:'Vâng.'}]);
 });
 it('split gives the chapter to the first half only; merge keeps the first chapter',()=>{
  const s={...makeSegment('Xin chào bạn. Tôi là Mai.'),chapter:'P2'};const [a,b]=splitSegment(s,'Xin chào bạn.'.length);
  expect(a.chapter).toBe('P2');expect(b.chapter).toBeUndefined();
  expect(mergeSegments(a,{...b,chapter:'P3'}).chapter).toBe('P2');
 });
 it('reads a raised 2 or 3 of a calculation and drops the one of a footnote',()=>{
  for(const [t,to] of [['5² = 25','5 bình phương = 25'],['Ta có 3² + 4² = 5².','Ta có 3 bình phương + 4 bình phương = 5 bình phương.'],['2x² - 5x + 3 = 0','2x bình phương - 5x + 3 = 0'],['x³ + x²y','x mũ ba + x bình phương y'],['E = mc²','E = m c bình phương'],['AB² + AC² = BC²','AB bình phương + AC bình phương = BC bình phương'],['(a + b)² = 4','(a + b) bình phương = 4'],['Gia tốc 9,8 m/s².','Gia tốc 9,8 m/s bình phương.'],
   ['Năm 1945² là mốc.','Năm 1945 là mốc.'],['GDP 2019² = 200 tỷ','GDP 2019 = 200 tỷ'],['Doanh thu = 500²','Doanh thu = 500'],['Hà Nội² + Huế³','Hà Nội + Huế'],['Ông A² nói 3 + 5 = 8','Ông A nói 3 + 5 = 8'],['x²³ + 1','x + 1'],['Cạnh a²','Cạnh a'],['S = 5 m² + 3 cm²','S = 5 m² + 3 cm²']])expect(normalizeText(t,{}),t).toBe(to);
 });
 it('reads the marks of an exam question as marks',()=>{for(const [t,to] of [['Mỗi câu 2đ.','Mỗi câu 2 điểm.'],['Câu 1 (1,5đ): Tính','Câu 1 (1,5 điểm): Tính'],['Làm bài 5đ','Làm bài 5 đồng'],['Mỗi bài 20.000đ','Mỗi bài 20.000 đồng']])expect(normalizeText(t,{}),t).toBe(to);});
 it('drops footnote markers and superscript digits the engine would read aloud',()=>{expect(normalizeText('Ông nói thế.[1] Rồi đi[12], về nhà.',{})).toBe('Ông nói thế. Rồi đi, về nhà.');expect(normalizeText('Từ khóa[3] và "trích"[2].',{})).toBe('Từ khóa và "trích".');expect(normalizeText('Chú thích¹ ở đây²³ và năm 2020⁴.',{})).toBe('Chú thích ở đây và năm 2020.');expect(normalizeText('Nhà rộng 50 m² và 3 dm², thể tích 5 cm³.',{})).toBe('Nhà rộng 50 m² và 3 dm², thể tích 5 cm³.');for(const t of ['[1]','Mục [1] là số','Giá 3.5*2 và (12)','Mua [12 cái] nhé'])expect(normalizeText(t,{})).toBe(t);});
 it('starts a chapter at a heading of the first two levels and never reads the marks',()=>{
  expect(scriptChunks('# Chương 1: Cơn bão\nMột.\n### Mục nhỏ\nHai.\n## Chương 2 ##\nBa.')).toEqual([{speaker:'Người dẫn',text:'Chương 1: Cơn bão',chapter:'Chương 1: Cơn bão'},{speaker:'Người dẫn',text:'Một.'},{speaker:'Người dẫn',text:'Mục nhỏ'},{speaker:'Người dẫn',text:'Hai.'},{speaker:'Người dẫn',text:'Chương 2',chapter:'Chương 2'},{speaker:'Người dẫn',text:'Ba.'}]);
  const slow=performance.now();for(const line of [' '.repeat(20000),`# ${'# '.repeat(20000)}x`])scriptChunks(line);expect(performance.now()-slow).toBeLessThan(1000);
  expect(scriptChunks('#hashtag ở đầu.\nBài hát # 1.').map(c=>[c.text,c.chapter])).toEqual([['#hashtag ở đầu.',undefined],['Bài hát # 1.',undefined]]);
 });
 it('takes labels for a cast only when they are a good part of the text, or when told to',()=>{
  const notes=['Lưu ý: đọc kỹ trước khi dùng.',...Array.from({length:7},(_,i)=>`Bước ${i+1} của bài.`),'Ví dụ: hai muỗng.'].join('\n');
  expect(new Set(scriptChunks(notes).map(c=>c.speaker))).toEqual(new Set(['Người dẫn']));expect(scriptChunks(notes)[0].text).toBe('Lưu ý: đọc kỹ trước khi dùng.');
  expect(scriptChunks(notes,{cast:true}).map(c=>c.speaker)).toContain('Lưu ý');
  expect(scriptChunks('Lan nói: Đi thôi.\nMinh đáp: Ừ.',{cast:false}).map(c=>c.text)).toEqual(['Lan nói: Đi thôi.','Minh đáp: Ừ.']);
 });
 it('keeps chapter markers, pause marks and emotion cues away from the footnote and superscript rules',()=>{const t='[P1] Mở đầu[nghỉ 1s]xong.[cười] Rồi[nghi 2s]đi[pause 2s]về[thở dài] ừ[hắng giọng].[1]';expect(normalizeText(t,{})).toBe('[P1] Mở đầu[nghỉ 1s]xong.[cười] Rồi[nghi 2s]đi[pause 2s]về[thở dài] ừ[hắng giọng].');expect(normalizeText('[nghỉ 1s]¹ [cười]²',{})).toBe('[nghỉ 1s] [cười]');expect(scriptChunks('[P1] Chương một[1]')).toEqual([{speaker:'Người dẫn',text:'Chương một[1]',chapter:'P1'}]);});
 it('drops lines of marks alone, which the engine makes no sound of',()=>{for(const t of ['❦','◆ ◆ ◆','•','—','…','**','# ◆','?!'])expect(scriptChunks(`Hết cảnh.\n${t}\nCảnh mới.`).map(c=>c.text)).toEqual(['Hết cảnh.','Cảnh mới.']);expect(['…','','❦ —','<br>','<i>♪</i>','[nghỉ 1s]','… [pause]','a','5','ạ','“Ừ.”','<i>Ừ</i>','[cười]'].map(hasWords)).toEqual([false,false,false,false,false,false,false,true,true,true,true,true,true]);});
 it('takes no long time on a script made to be slow',()=>{for(const bad of ['['.repeat(200000),' **a'.repeat(100000),'[pause'.repeat(50000),'<a '.repeat(100000),'a\n'+'[nghỉ 1s]\n'.repeat(50000),'… '.repeat(200000)]){const t=performance.now();scriptChunks(bad);expect(performance.now()-t,bad.slice(0,12)).toBeLessThan(4000);}});
 it('keeps a pause on a line of its own with the text before it',()=>{expect(scriptChunks('[nghỉ 2s]\nCâu một.\n\n[nghỉ 1s]\n<br>\nCâu hai.').map(c=>c.text)).toEqual(['Câu một. [nghỉ 1s]','Câu hai.']);expect(scriptChunks('# Một\n[nghỉ 1s]\nLời.').map(c=>[c.chapter,c.text])).toEqual([['Một','Một'],[undefined,'Lời.']]);});
 it('does not speak lines that are only a scene break',()=>{for(const t of ['***','* * *','⁂','---','- - -','___','  ***  ']){expect(normalizeText(`Hết cảnh.\n${t}\nCảnh mới.`,{})).toBe('Hết cảnh.\n\nCảnh mới.');expect(scriptChunks(`Hết cảnh.\n${t}\nCảnh mới.`)).toEqual([{speaker:'Người dẫn',text:'Hết cảnh.',scene:true},{speaker:'Người dẫn',text:'Cảnh mới.'}]);}expect(normalizeText('3.5*2 = 7 và *nghiêng* --- dài',{})).toBe('3.5*2 = 7 và nghiêng --- dài');expect(scriptChunks('[P2]\n***\nLời đầu.')).toEqual([{speaker:'Người dẫn',text:'Lời đầu.',chapter:'P2'}]);});
});
describe('suspiciousRows',()=>{
 const row=(id:string,start_ms:number,end_ms:number,text:string)=>({id,start_ms,end_ms,text});
 it('flags a long row with almost no text, on both sides of the duration and rate thresholds',()=>{
  const ok=(ms:number,text:string)=>suspiciousRows([row('a',0,ms,text)]).get('a');
  expect(ok(4000,'abcdefg')).toEqual(['silence']);// 7 chars in 4 s = 1.75 per second
  expect(ok(4000,'abcdefgh')).toBeUndefined();// 8 chars in 4 s = exactly 2 per second
  expect(ok(3999,'')).toBeUndefined();// just under the minimum length
  expect(ok(4000,'')).toEqual(['silence']);
  expect(ok(10000,'... , !')).toEqual(['silence']);// punctuation and spaces are not text
  expect(ok(10000,'Một câu bình thường đủ dài.')).toBeUndefined();
 });
 it('flags a row identical to the one before it after trimming, case and punctuation folding',()=>{
  const m=suspiciousRows([row('a',0,2000,'Cảm ơn các bạn đã xem.'),row('b',2000,4000,'  cảm ơn các bạn đã xem  '),row('c',4000,6000,'Cảm ơn các bạn đã xem!'),row('d',6000,8000,'Cảm ơn các bạn đã xem video')]);
  expect(m.has('a')).toBe(false);expect(m.get('b')).toEqual(['repeat']);expect(m.get('c')).toEqual(['repeat']);expect(m.has('d')).toBe(false);
 });
 it('keeps tone marks and does not call two empty rows a repeat or a row after a gap one',()=>{
  expect(suspiciousRows([row('a',0,1000,'ma'),row('b',1000,2000,'má')]).size).toBe(0);
  expect(suspiciousRows([row('a',0,1000,''),row('b',1000,2000,' ')]).size).toBe(0);
  expect(suspiciousRows([row('a',0,1000,'Xin chào'),row('b',1000,2000,'Tạm biệt'),row('c',2000,3000,'Xin chào')]).size).toBe(0);
 });
 it('flags a row whose end is not after its start',()=>{
  const m=suspiciousRows([row('a',1000,1000,'Có chữ'),row('b',2000,1500,'Có chữ khác'),row('c',2000,2001,'Ngắn'),row('d',0,Number.NaN,'Lỗi')]);
  expect(m.get('a')).toEqual(['range']);expect(m.get('b')).toEqual(['range']);expect(m.has('c')).toBe(false);expect(m.get('d')).toEqual(['range']);
 });
 it('flags a row with doubtful words until they are corrected, through a split and a merge',()=>{
  const doubtful={...row('a',0,4000,'Sau khi cấy quê tránh thai, bác sĩ dặn'),doubt:['quê','bác']};
  expect(doubtWords(doubtful)).toEqual(['quê','bác']);expect(suspiciousRows([doubtful]).get('a')).toEqual(['doubt']);
  expect(doubtWords({...doubtful,text:'Sau khi cấy que tránh thai, Bác sĩ dặn'})).toEqual(['bác']);
  expect(suspiciousRows([{...doubtful,text:'Sau khi cấy que'}]).size).toBe(0);
  const [a,b]=splitTranscript(doubtful);expect([doubtWords(a),doubtWords(b)]).toEqual([['quê'],['bác']]);expect(doubtWords(mergeTranscript(a,b))).toEqual(['quê','bác']);
  expect(doubtWords(row('b',0,1,'quê'))).toEqual([]);expect(mergeTranscript(row('a',0,1,'x'),row('b',1,2,'y'))).not.toHaveProperty('doubt');
 });
 it('lets a doubtful word be confirmed, one at a time or all',()=>{
  const doubtful={...row('a',0,4000,'Bác nói với mẹ, bác sĩ về'),doubt:['Bác','bác','mẹ']};
  expect(doubtWords(confirmWords(doubtful,['Bác']))).toEqual(['bác','mẹ']);expect(doubtful.doubt).toHaveLength(3);
  const done=confirmWords(doubtful,doubtWords(doubtful));expect(done).not.toHaveProperty('doubt');expect(done.text).toBe(doubtful.text);expect(suspiciousRows([done]).size).toBe(0);
 });
 it('reports several reasons for one row and leaves the rows untouched',()=>{
  const rows=[row('a',0,5000,'Xin chào'),row('b',5000,10000,'xin chào')],before=JSON.stringify(rows);
  expect(suspiciousRows(rows).get('b')).toEqual(['silence','repeat']);expect(JSON.stringify(rows)).toBe(before);
 });

 it('does not call the same line from two different speakers a repeat, but does when the speaker is the same or unknown',()=>{
  const r=(id:string,start_ms:number,text:string,speaker?:number)=>({id,start_ms,end_ms:start_ms+1000,text,...(speaker===undefined?{}:{speaker})});
  expect(suspiciousRows([r('a',0,'Vâng.',0),r('b',1000,'Vâng.',1)]).size).toBe(0);
  expect(suspiciousRows([r('a',0,'Vâng.',1),r('b',1000,'vâng',1)]).get('b')).toEqual(['repeat']);
  expect(suspiciousRows([r('a',0,'Vâng.'),r('b',1000,'Vâng.')]).get('b')).toEqual(['repeat']);
  expect(suspiciousRows([r('a',0,'Vâng.',0),r('b',1000,'Vâng.')]).get('b')).toEqual(['repeat']);
 });
});
describe('names made from the text',()=>{
 it('titles a project with its first words, cut at a word',()=>{
  expect(titleFrom('Chào buổi sáng.')).toBe('Chào buổi sáng');
  expect(titleFrom('[thở dài] Ngày xưa, ở một làng chài nhỏ ven biển miền Trung, có một ông lão.')).toBe('Ngày xưa, ở một làng chài nhỏ ven biển…');
  expect(titleFrom('a'.repeat(50))).toBe('a'.repeat(40)+'…');
  expect(titleFrom(' [nghỉ 1s] … ')).toBe('Dự án mới');
 });
 it('makes a project name safe as a file name',()=>{
  expect(fileName('Tập 1: “Mở đầu” / bản *2*?')).toBe('Tập 1 “Mở đầu” bản 2');
  expect(fileName('Kết...')).toBe('Kết');expect(fileName('???')).toBe('vang');expect([...fileName('ộ'.repeat(200))]).toHaveLength(80);
 });
});
