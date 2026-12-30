import {expect,test} from 'vitest';
import data from '../worker/voices.json';
import {nest,voiceRings} from './mark';
const voices=data.voices;
test('nested circles share one touching point and stay inside the outer one',()=>{
 const rings=nest([40,25,10],135),p={x:50+40*Math.cos(Math.PI*.75),y:50+40*Math.sin(Math.PI*.75)};
 for(const c of rings)expect(Math.hypot(c.x-p.x,c.y-p.y)).toBeCloseTo(c.r,6);
});
test('a voice keeps its figure, and no two built-in voices share one',()=>{
 expect(voiceRings('Trúc Ly')).toEqual(voiceRings('Trúc Ly'));
 expect(new Set(voices.map(v=>JSON.stringify(voiceRings(v.name)))).size).toBe(voices.length);
});
test('every figure has 3 or 4 rings, largest first, with a core that stays visible',()=>{
 for(const v of voices){const r=voiceRings(v.name).map(c=>c.r);expect(r.length).toBeGreaterThanOrEqual(3);expect(r.length).toBeLessThanOrEqual(4);expect([...r].sort((a,b)=>b-a)).toEqual(r);expect(r.at(-1)).toBeGreaterThanOrEqual(13);}
});
