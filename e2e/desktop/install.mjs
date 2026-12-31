// usage: node e2e/desktop/install.mjs <setup.exe> [phase[:kind] ...]   installs over and uninstalls the packaged app while MCP clients keep vang-cli open.
// The installer writes to the user's registry, shortcuts and install folder, so this runs only on a throwaway CI machine.
import {spawn, spawnSync, execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createInterface} from 'node:readline';
import {appendFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {join, relative} from 'node:path';
import {tmpdir} from 'node:os';

if (process.env.RUNNER_ENVIRONMENT !== 'github-hosted') throw Error('this replaces the installed Vang; run it only on a machine of GitHub Actions');
const [setup, ...only] = process.argv.slice(2);
const dir = join(process.env.LOCALAPPDATA, 'Vang'), cli = join(dir, 'vang-cli.exe'), data = join(process.env.LOCALAPPDATA, 'studio.thanham.desktop');
const tmp = mkdtempSync(join(tmpdir(), 'vang-install-')), sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const UNINSTALL = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Vang';
const LINKS = [join(process.env.APPDATA, 'Microsoft/Windows/Start Menu/Programs/Vang.lnk'), join(process.env.USERPROFILE, 'Desktop/Vang.lnk')];
const walk = (d) => existsSync(d) ? readdirSync(d, {recursive: true, withFileTypes: true}).filter((e) => e.isFile()).map((e) => relative(d, join(e.parentPath, e.name))) : [];
const sha = (f) => createHash('sha256').update(readFileSync(f)).digest('hex');
const running = () => execFileSync('tasklist', ['/fo', 'csv', '/nh']).toString().split(/\r?\n/).map((l) => l.split('","')).filter((c) => /^"vang/i.test(c[0])).map((c) => `${c[0].slice(1)}:${c[1]}`);
const entry = () => spawnSync('reg', ['query', UNINSTALL]).status === 0;
// MiB: what Windows shows as the app's size, and what its folder holds.
const sizes = () => ({shown: Math.round(parseInt(/EstimatedSize\s+REG_DWORD\s+(\S+)/.exec(spawnSync('reg', ['query', UNINSTALL, '/v', 'EstimatedSize']).stdout.toString())?.[1]) / 1024), real: Math.round(walk(dir).reduce((n, f) => n + statSync(join(dir, f)).size, 0) / 2 ** 20)});
const until = async (f, ms) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) if (await f()) return true; return false; };

// What the package holds, taken from the setup itself.
const packed = join(tmp, 'packed');
execFileSync('7z', ['x', '-y', `-o${packed}`, setup], {stdio: 'ignore'});
const want = new Map(walk(packed).filter((f) => !/^(\$PLUGINSDIR|\[|uninstall\.exe)/.test(f)).map((f) => [f, sha(join(packed, f))]));

const run = async (exe, args, ms = 180_000) => {
  const began = Date.now(), p = spawn(exe, args, {stdio: 'ignore'});
  const code = await Promise.race([new Promise((r) => p.on('exit', r)), new Promise((r) => setTimeout(r, ms, 'HUNG').unref())]);
  if (code === 'HUNG') spawnSync('taskkill', ['/f', '/t', '/pid', String(p.pid)]);
  return {code, s: ((Date.now() - began) / 1000).toFixed(1)};
};
// An MCP client: shakes hands, may start a long reading, may start the server again whenever it ends.
const clients = [];
const client = async ({busy = false, respawn = false} = {}) => {
  const c = {starts: 0, closed: false, failed: 0};
  const start = () => new Promise((ready) => {
    if (c.closed) return ready(false);
    c.starts++;
    const again = () => { ready(false); if (respawn) setTimeout(start, 100); }, fail = () => { c.failed++; again(); };
    try { c.p = spawn(cli, ['mcp'], {stdio: ['pipe', 'pipe', 'ignore']}); } catch { return fail(); } // EBUSY while the installer writes it
    c.p.on('error', fail);
    c.p.on('exit', again);
    c.p.stdin.on('error', () => {});
    const send = (m) => c.p.stdin.write(JSON.stringify({jsonrpc: '2.0', ...m}) + '\n');
    createInterface({input: c.p.stdout}).on('line', (l) => { if (JSON.parse(l).id === 1) ready(true); });
    send({id: 1, method: 'initialize', params: {protocolVersion: '2025-06-18', capabilities: {}, clientInfo: {name: 'check', version: '1'}}});
    send({method: 'notifications/initialized'});
    if (busy) send({id: 2, method: 'tools/call', params: {name: 'speak_to_file', arguments: {text: 'Hôm nay trời đẹp, chúng ta cùng đi dạo quanh hồ. '.repeat(400), output_path: join(tmp, 'long.wav'), overwrite: true}}});
  });
  clients.push(c);
  if (!await start()) throw Error('the MCP server did not answer');
  if (busy && !await until(() => running().some((r) => r.startsWith('vang-worker')), 60_000)) throw Error('no worker started');
  return c;
};
const closeClients = () => { for (const c of clients.splice(0)) { c.closed = true; c.p?.kill(); } };

// The installed programs differ from the package by a trailing byte, so an install that skips one shows.
const MARKED = ['vang.exe', 'vang-cli.exe', 'worker/vang-worker.exe', 'worker/onnxruntime.dll'];
const mark = () => MARKED.forEach((f) => appendFileSync(join(dir, f), 'x'));
const compare = () => { const have = new Set(walk(dir)); return {
  missing: [...want.keys()].filter((f) => !have.has(f)),
  stale: [...want].filter(([f, h]) => have.has(f) && sha(join(dir, f)) !== h).map(([f]) => f),
  extra: [...have].filter((f) => !want.has(f) && f !== 'uninstall.exe' && !f.includes('__pycache__'))}; };
// The Restart Manager ends a console program with Ctrl+C, which reaches everything in its console: the agent as well.
let bad = 0, interrupts = 0;
process.on('SIGINT', () => { interrupts++; });
const report = (name, ok, facts) => { ok &&= !interrupts; bad += ok ? 0 : 1; console.log(`${ok ? 'PASS' : 'FAIL'} ${name} ${JSON.stringify({...facts, interrupts})}`); interrupts = 0; };

const small = setup.replace(/-setup\.exe$/, '-update.exe'); // the package without Python and FFmpeg, built beside the full one
const KINDS = {idle: [{}, {}], busy: [{busy: true}], respawn: [{respawn: true}], starting: []}; // starting: no client, the app has just been opened
const install = async (kind, args, before = () => {}, exe = setup) => {
  mark();
  for (const o of KINDS[kind]) await client(o);
  before();
  const mine = clients.slice(), r = await run(exe, args), d = compare(), left = running();
  const starts = mine.map((c) => c.starts), failed = mine.map((c) => c.failed);
  closeClients();
  await sleep(500);
  const fresh = spawnSync(cli, ['status']).status, MiB = sizes();
  report(`install ${exe === small ? 'small ' : ''}${args.join(' ')} over${before.name === 'orphan' ? ' a folder without the app' : ''}, ${kind}`, r.code === 0 && !d.missing.length && !d.stale.length && !d.extra.length && fresh === 0 && entry() && Math.abs(MiB.shown / MiB.real - 1) < 0.1, {...r, ...d, MiB, left, starts, failed, status: fresh});
  if (args.includes('/R')) report('the app is open again', await until(() => running().some((x) => x.startsWith('vang.exe')), 20_000), {});
};
const uninstall = async (kind) => {
  if (!existsSync(cli)) await run(setup, ['/S']);
  for (const o of KINDS[kind]) await client(o);
  if (kind === 'starting') { spawn(join(dir, 'vang.exe'), {stdio: 'ignore', detached: true}).unref(); if (!await until(() => running().some((x) => x.startsWith('vang.exe')), 10_000)) throw Error('the app did not start'); }
  mkdirSync(data, {recursive: true});
  writeFileSync(join(data, 'kept.txt'), 'x');
  const mine = clients.slice(), began = Date.now(), r = await run(join(dir, 'uninstall.exe'), ['/S']);
  const gone = await until(() => !existsSync(dir) && !entry(), 60_000), s = ((Date.now() - began) / 1000).toFixed(1);
  await sleep(1500);
  const left = walk(dir), procs = running();
  closeClients();
  // The Restart Manager waits 30 s for a program that does not end.
  report(`uninstall /S, ${kind}`, gone && +s < 25 && !left.length && !existsSync(dir) && !LINKS.some(existsSync) && existsSync(join(data, 'kept.txt')), {code: r.code, goneAfter: s, folder: existsSync(dir), left: left.slice(0, 8), entry: entry(), links: LINKS.filter(existsSync), procs, starts: mine.map((c) => c.starts)});
};

const first = await run(setup, ['/S']);
report('first install', first.code === 0 && !compare().missing.length, {...first, files: want.size, MiB: Math.round([...want.keys()].reduce((n, f) => n + statSync(join(dir, f)).size, 0) / 2 ** 20)});
const PHASES = {
  silent: (k) => install(k, ['/S']),
  orphan: (k) => install(k, ['/S'], function orphan() { rmSync(join(dir, 'vang.exe')); }), // what an uninstaller up to 2.2.0 can leave
  update: (k) => install(k, ['/P', '/UPDATE', '/R']), // the updater's arguments; from the second on the app is open too
  small: async (k) => {
    if (k === 'hand') {
      // Opened by hand over an install: one message, and the installed Vang stays as it was.
      mark();
      const answer = spawn('powershell', ['-NoProfile', '-Command', `Add-Type -Name W -Namespace N -MemberDefinition '[DllImport("user32",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);'; for ($i = 0; $i -lt 120; $i++) { $h = [N.W]::FindWindow('#32770', 'Vang Setup'); if ($h -ne 0) { [void][N.W]::PostMessage($h, 16, 0, 0) }; Start-Sleep -Milliseconds 500 }`], {stdio: 'ignore'});
      const r = await run(small, [], 60_000), d = compare();
      answer.kill();
      return report('small package opened by hand is refused', r.code === 2 && !d.missing.length && !d.extra.length && d.stale.length === MARKED.length && !!entry(), {...r, ...d});
    }
    if (k !== 'none') return install(k, ['/P', '/UPDATE', '/R'], undefined, small);
    // Without an install that has its runtime it must refuse and leave nothing.
    const r = await run(small, ['/S']);
    report('small package without an install is refused', r.code !== 0 && !existsSync(dir) && !entry(), {...r, folder: existsSync(dir)});
  },
  uninstall,
};
const runs = (only.length ? only : Object.keys(PHASES)).flatMap((p) => { const [phase, kind] = p.split(':'); return (kind ? [kind] : Object.keys(KINDS)).map((k) => [phase, k]); });
if (runs.some(([, k]) => k === 'busy')) {
  const m = spawnSync(cli, ['models', 'install', 'vieneu-v3', '--accept-license']);
  report('voice model', m.status === 0, {err: m.status ? m.stderr.toString().slice(-300) : ''});
}
for (const [phase, k] of runs) {
  try { await PHASES[phase](k); } catch (e) { closeClients(); report(`${phase}, ${k}`, false, {error: String(e)}); }
}
process.exitCode = bad ? 1 : 0;
