/// <reference types="vite/client" />
import {describe,it,expect} from 'vitest';
import app from './App.tsx?raw';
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
 it('awaits every prompt and allows the command behind it',()=>{
  const uses=app.match(/.{6}window\.confirm\(/g)??[];
  expect(uses.length).toBeGreaterThan(0);expect(uses.filter(u=>!u.startsWith('await '))).toEqual([]);
  expect(capability.permissions).toContain('dialog:allow-message');
 });
});
