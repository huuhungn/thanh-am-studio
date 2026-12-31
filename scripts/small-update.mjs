// The small update package: Vang without its private Python and FFmpeg (runtime/, 90 % of the installer), which rarely change.
//   node scripts/small-update.mjs manifest    after the runtime is complete, before `tauri build`: lists it in runtime/python/vang-runtime.txt
//   node scripts/small-update.mjs config      after that: writes src-tauri/target/small-update/{tauri.conf.json,hooks.nsh} for `tauri bundle`
// Both print the runtime's id. An installed app takes the package only when latest.json offers one for the id of its own runtime.
import {createHash} from 'node:crypto';
import {mkdirSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';

const LIST = 'runtime/python/vang-runtime.txt';
const sha = (b) => createHash('sha256').update(b).digest('hex');
const id = (list) => list.slice(0, list.indexOf('\n'));

if (process.argv[2] === 'manifest') {
  const files = readdirSync('runtime', {recursive: true, withFileTypes: true}).filter((e) => e.isFile())
    .map((e) => join(e.parentPath, e.name).replaceAll('\\', '/')).filter((f) => f !== LIST).sort();
  const lines = files.map((f) => { const b = readFileSync(f); return `${sha(b)} ${b.length} ${f.slice('runtime/'.length)}\n`; }).join('');
  writeFileSync(LIST, `${sha(lines).slice(0, 16)}\n${lines}`);
} else if (process.argv[2] === 'config') {
  const out = 'src-tauri/target/small-update', runtime = id(readFileSync(LIST, 'utf8'));
  mkdirSync(out, {recursive: true});
  // The byte order mark makes NSIS read the message as UTF-8.
  writeFileSync(join(out, 'hooks.nsh'), `\ufeff!define VANG_RUNTIME "${runtime}"\r\n!define VANG_NEEDS_SETUP "Tệp này chỉ để cập nhật bản Vang gần đây. Hãy tải bộ cài đầy đủ (tên tệp kết thúc bằng -setup.exe)."\r\n!include "${resolve('src-tauri/installer-hooks.nsh')}"\r\n`);
  // A merge patch over tauri.conf.json: null leaves a resource out.
  writeFileSync(join(out, 'tauri.conf.json'), JSON.stringify({bundle: {
    resources: {'../runtime/python/': null, '../runtime/ffmpeg/': null},
    windows: {nsis: {installerHooks: resolve(out, 'hooks.nsh')}}}}));
} else throw Error('usage: small-update.mjs manifest|config');
console.log(id(readFileSync(LIST, 'utf8')));
