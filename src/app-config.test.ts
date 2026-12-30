/// <reference types="vite/client" />
import {describe,it,expect} from 'vitest';
import conf from '../src-tauri/tauri.conf.json';
import capability from '../src-tauri/capabilities/default.json';
// productName names the install folder, its registry keys, the Start Menu shortcut and the updater's temp copies, where a
// non-ASCII name breaks tools that read paths through the ANSI code page; the window title keeps the Vietnamese name.
describe('app config',()=>{
 it('has an ASCII product name and keeps the accented window title',()=>{
  expect(conf.productName).toBe('Thanh Am Studio');
  expect(conf.app.windows[0].title).toBe('Thanh Âm Studio');
 });
 // The dialog plugin replaces window.confirm with an async one that calls its message command: a prompt that is not awaited, or not allowed, never asks.
 it('asks only through askUser, awaits every answer and allows the command behind it',()=>{
  const files=import.meta.glob<string>(['./*.ts','./*.tsx','!./*.test.ts'],{query:'?raw',import:'default',eager:true}),code=Object.values(files).join('\n');
  expect(code.match(/\b(?:confirm|alert|prompt)\(/g)).toEqual(['confirm(']);
  const asks=code.match(/.*?\bask(?:User)?\(/g)!;expect(asks.length).toBeGreaterThan(4);expect(asks.filter(a=>!/await ask(?:User)?\($/.test(a))).toEqual([]);
  expect(capability.permissions).toContain('dialog:allow-message');
 });
});
