import type {ComponentProps} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {describe,it,expect} from 'vitest';
import {Dock} from './Dock';
import {makeSegment} from './domain';
// Only the waveform's caption is checked here; the dock's behaviour is covered by the browser tests.
const dock=(shown?:object)=>renderToStaticMarkup(<Dock {...{active:makeSegment('Xin chào.'),shown,peaks:[],from:null,status:'',voice:'Hải Đăng',options:null} as unknown as ComponentProps<typeof Dock>}/>);

describe('dock waveform',()=>{
 it('says there is no audio only without a take, not while the waveform of a take loads',()=>{
  expect(dock()).toContain('Chưa có âm thanh');
  expect(dock({id:'t1',asset_id:'a1',path:'a1.wav',duration_ms:1300,created_at:''})).not.toContain('Chưa có âm thanh');
 });
});
