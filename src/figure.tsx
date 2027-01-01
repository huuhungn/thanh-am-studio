import {useEffect,useRef} from 'react';
import {nest,voiceRings} from './mark';
import type {Ring} from './mark';
const DEPTH=[.05,.12,.2,.45]; // how far each ring swells at full loudness, the core the most
/** The same figure for a page's background: always turned so that its inside stays on the page, whatever the voice. */
export function backdropRings(name:string):Ring[]{
 const rings=voiceRings(name),[a,b]=[rings[0],rings.at(-1)!],deg=(Math.atan2(b.y-a.y,b.x-a.x)*180/Math.PI+360)%360;
 return nest(rings.map(r=>r.r*50/a.r),90+deg/4);
}
/** A voice's figure drawn large. It always has four circles (a figure of three draws its core twice), so that one voice's figure moves into the next one's.
 *  While there is a `level` (0 to 1, asked every frame) the rings swell with it, out from the point where they all touch: that is where the sound starts. */
export function VoiceFigure({rings,flat=false,ready=false,working=false,level,className=''}:{rings:Ring[];/** Filled shapes instead of lines. */flat?:boolean;ready?:boolean;working?:boolean;level?:(()=>number)|null;className?:string}){
 const svg=useRef<SVGSVGElement>(null),[a,b]=[rings[0],rings.at(-1)!],k=a.r/(a.r-b.r),line=flat?0:5;
 useEffect(()=>{
  const el=svg.current;if(!level||!el||matchMedia('(prefers-reduced-motion: reduce)').matches)return;
  let frame=0,now=0;const step=()=>{const to=Math.min(1,level());now+=(to-now)*(to>now?.5:.16);el.style.setProperty('--loud',now.toFixed(3));frame=requestAnimationFrame(step);};step();
  return()=>{cancelAnimationFrame(frame);el.style.removeProperty('--loud');};
 },[level]);
 return <svg ref={svg} className={`voice-figure${flat?' flat':''}${ready?' ready':''}${working?' working':''}${level?' speaking':''} ${className}`} viewBox="0 0 100 100" strokeWidth={line} aria-hidden="true" style={{'--tx':`${a.x+(b.x-a.x)*k}px`,'--ty':`${a.y+(b.y-a.y)*k}px`} as React.CSSProperties}>
  {level&&<circle className="echo" cx={a.x} cy={a.y} r={a.r-line/2} pathLength={1}/>}
  {[0,1,2,3].map(i=>{const at=Math.min(i,rings.length-1),c=rings[at],core=at===rings.length-1;return <circle key={i} pathLength={1} className={`${core?'core':''}${at%2?' odd':''}`} style={{cx:`${c.x}px`,cy:`${c.y}px`,r:`${core&&ready?c.r:c.r-line/2}px`,'--k':DEPTH[core?3:at],'--i':i} as React.CSSProperties}/>;})}</svg>;
}
