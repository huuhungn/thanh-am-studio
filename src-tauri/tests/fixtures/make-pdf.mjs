// Makes the PDF files of tests/pdf.rs: `node src-tauri/tests/fixtures/make-pdf.mjs` from the root of the repository, with a headless Chromium.
// The only font in them is Be Vietnam Pro (SIL Open Font License 1.1). The text is written for these tests.
import {readFileSync,writeFileSync} from 'node:fs';
import {chromium} from '@playwright/test';
const font=part=>`url(data:font/woff2;base64,${readFileSync(`node_modules/@fontsource/be-vietnam-pro/files/be-vietnam-pro-${part}-400-normal.woff2`).toString('base64')})`;
const faces=`@font-face{font-family:B;src:${font('latin')};unicode-range:U+0000-00FF,U+2000-206F}@font-face{font-family:B;src:${font('vietnamese')};unicode-range:U+0102-0103,U+0110-0111,U+0128-0129,U+0168-0169,U+01A0-01A1,U+01AF-01B0,U+0300-0301,U+0303-0304,U+0308-0309,U+0323,U+1EA0-1EF9}`;
const stories=['Mẹ tôi kể rằng ngày xưa, ở một làng nhỏ ven sông, có hai anh em sống với nhau rất hòa thuận. Người anh chăm chỉ cày ruộng, người em thì thích thổi sáo dưới gốc đa đầu làng mỗi khi chiều xuống.','“Em ơi, về ăn cơm!” – người anh gọi. Tiếng sáo bay qua những cánh đồng lúa chín, vượt cả con đê, rồi tan vào làn khói bếp.','Quỹ đất ở Đắk Lắk và Bà Rịa – Vũng Tàu tăng 12,5% trong năm 2026. Những hộ nghèo sẽ được hưởng ưu đãi trước ngày 30/6.'];
const p=list=>list.map(t=>`<p>${t}</p>`).join('');
const browser=await chromium.launch();
async function make(name,css,body,margin='20mm 18mm'){
 const page=await browser.newPage();
 await page.setContent(`<!doctype html><html lang="vi"><style>${faces}@page{size:A5;margin:${margin}}body{margin:0;font:11pt/1.4 B}h1{font-size:17pt}${css}</style><body>${body}</body></html>`);await page.evaluate(()=>document.fonts.ready);
 writeFileSync(new URL(`${name}.pdf`,import.meta.url),await page.pdf({preferCSSPageSize:true,tagged:false}));await page.close();
}
// A header and a page number on each page, drawn as part of it so that nothing but their places tells what they are.
await make('book','p{text-align:justify;margin:0;text-indent:8mm}section{box-sizing:border-box;height:209mm;padding:20mm 18mm;break-inside:avoid;position:relative}header,footer{position:absolute;font-size:8pt;left:0;right:0;text-align:center}header{top:9mm}footer{bottom:9mm}',
 [1,2,3,4].map(n=>`<section><header>Truyện kể ven sông</header>${n%2?`<h1>Chương ${(n+1)/2}</h1>`:''}${p([...stories.slice(n%3),...stories,...stories.slice(0,n%3)])}<footer>Trang ${n}</footer></section>`).join(''),'0');
await make('columns','main{columns:2;column-gap:8mm;text-align:justify;font-size:9pt}p{margin:0 0 6pt}',`<h1>Bản tin làng</h1><main>${p([...stories,...stories])}</main><ul style="list-style:none;padding:0"><li>Gạo nếp hai cân</li><li>Đậu xanh nửa cân</li><li>Lá dong, lạt giang</li></ul>`);
await make('old-font','',`<p>Céng hßa x· héi chñ nghÜa ViÖt Nam. MÑ t«i kÓ r»ng ngµy x­a, ë mét lµng nhá ven s«ng, cã hai anh em sèng víi nhau rÊt hßa thuËn.</p>`);
// Too short to tell from the text alone; tests/pdf.rs gives its font the name of an old one.
await make('old-name','',`<p>KÝnh göi b¹n, mïa xu©n t­¬i.</p>`);
await browser.close();
