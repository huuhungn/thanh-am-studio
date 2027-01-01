/// <reference types="vite/client" />
import {describe,it,expect} from 'vitest';
import conf from '../src-tauri/tauri.conf.json';
import capability from '../src-tauri/capabilities/default.json';
import hooks from '../src-tauri/installer-hooks.nsh?raw';
// productName names the install folder, its registry keys, the Start Menu shortcut and the updater's temp copies. The identifier names the
// data folder: it keeps the first name's value, or an updated app would open without the user's projects, voices and models.
describe('app config',()=>{
 it('is named Vang and keeps the data folder of the app it replaces',()=>{
  expect(conf.productName).toBe('Vang');
  expect(conf.app.windows[0].title).toBe('Vang');
  expect(conf.identifier).toBe('studio.thanham.desktop');
 });
 // A window command that is not allowed is refused at run time only, and the browser tests answer every one of them.
 it('allows every window command the page calls',()=>{
  const code=Object.values(import.meta.glob('./*.{ts,tsx}',{query:'?raw',import:'default',eager:true}) as Record<string,string>).join('\n'),asked=new Set([...code.matchAll(/getCurrentWindow\(\)\.(\w+)\(/g)].map(m=>m[1]));
  for(const own of ['onCloseRequested','listen'])asked.delete(own); // events, in core:default
  expect(asked.has('close')).toBe(true);for(const c of asked)expect(capability.permissions).toContain(`core:window:allow-${c.replace(/[A-Z]/g,x=>`-${x.toLowerCase()}`)}`);
 });
 // The figure of a voice moves with its sound, which the page fetches to measure: the clips of the app, a trial sentence (blob:) and the samples (asset:). The browser tests run without this policy.
 it('lets the page fetch every sound it plays',()=>{
  const allowed=(name:string)=>conf.app.security.csp.split('; ').find(d=>d.startsWith(name+' '))!.split(' ').slice(1);
  for(const from of allowed('media-src'))expect(allowed('connect-src')).toContain(from);
 });
 // The dialog plugin replaces window.confirm with an async one that calls its message command: a prompt that is not awaited, or not allowed, never asks.
 it('asks only through askUser, awaits every answer and allows the command behind it',()=>{
  const files=import.meta.glob<string>(['./*.ts','./*.tsx','!./*.test.ts'],{query:'?raw',import:'default',eager:true}),code=Object.values(files).join('\n');
  expect(code.match(/\b(?:confirm|alert|prompt)\(/g)).toEqual(['confirm(']);
  const asks=code.match(/.*?\bask(?:User)?\(/g)!;expect(asks.length).toBeGreaterThan(4);expect(asks.filter(a=>!/await ask(?:User)?\($/.test(a))).toEqual([]);
  expect(capability.permissions).toContain('dialog:allow-message');
 });
 // An agent keeps `vang-cli mcp` open. The Restart Manager waits 30 s for a program without a window, and the template's uninstaller never looks for it.
 it('ends vang-cli before its files are replaced or removed',()=>{
  const macro=(name:string)=>hooks.split(`!macro ${name}`)[1].split('!macroend')[0];
  expect(macro('VangCloseCli dir')).toMatch(/FileExists} "\${dir}\\vang-cli\.exe"\s+Delete "\${dir}\\vang-cli\.old\.exe"\s+Rename "\${dir}\\vang-cli\.exe" "\${dir}\\vang-cli\.old\.exe"\s+nsis_tauri_utils::KillProcessCurrentUser "vang-cli\.exe"\s+Pop \$R9\s/);
  const close=macro('VangCloseApp'),at=(s:string)=>{expect(close).toContain(s);return close.indexOf(s);};
  expect(at('"${dir}\\${exe}" "${title}"')).toBeLessThan(at('VangCloseCli'));for(const f of ['runtime\\python\\python.exe','vang-cli.exe','worker\\vang-worker.exe'])expect(at('VangCloseCli')).toBeLessThan(at(f));
  expect(macro('NSIS_HOOK_PREINSTALL')).toMatch(/VangCloseApp "\$INSTDIR"[^]*VangCloseCli "\$INSTDIR"/);expect(macro('NSIS_HOOK_PREUNINSTALL')).toContain('VangCloseCli "$INSTDIR"');
  for(const hook of ['VangCloseCli dir','NSIS_HOOK_POSTINSTALL','NSIS_HOOK_POSTUNINSTALL'])expect(macro(hook)).toMatch(/Delete "[^"]+\\vang-cli\.old\.exe"/);
 });
});
