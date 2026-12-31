/** Vang's figure: circles inside each other that all touch at one point, the way a sound leaves its source. The app mark and every voice's own figure are drawn from it. */
export type Ring={x:number;y:number;r:number};
/** Circles of the given radii (largest first, centred in a 100-unit box) that touch at the angle `deg`, 0 pointing right and 90 down. */
export function nest(radii:number[],deg:number):Ring[]{
 const a=deg*Math.PI/180,ux=Math.cos(a),uy=Math.sin(a),R=radii[0];
 return radii.map(r=>({x:50+(R-r)*ux,y:50+(R-r)*uy,r}));
}
/** A small seeded generator (FNV-1a, then an xorshift-multiply mix), so a voice keeps its figure on every machine. */
function seeded(text:string){let x=2166136261;for(const c of text)x=Math.imul(x^c.codePointAt(0)!,16777619);return ()=>{x=Math.imul(x^(x>>>15),2246822507);x=Math.imul(x^(x>>>13),3266489909);return ((x^=x>>>16)>>>0)/4294967296;};}
const figures=new Map<string,Ring[]>();
/** The voice's figure: where its rings touch, how many there are and how they are spaced come from its name. The last ring is the core. */
export function voiceRings(name:string):Ring[]{
 const known=figures.get(name);if(known)return known;
 const next=seeded(name),deg=Math.floor(next()*12)*30,n=3+Math.floor(next()*2),radii=[46];
 for(let i=1;i<n;i++)radii.push(radii[i-1]-(46-11)/(n-1)*(.7+next()*.6));
 radii[n-1]=Math.max(13,Math.min(radii[n-1],19));
 const rings=nest(radii,deg);figures.set(name,rings);return rings;
}
const n=(v:number)=>+v.toFixed(2);
export const Mark=({size=28}:{size?:number})=><svg className="mark" width={size} height={size} viewBox="0 0 100 100" aria-hidden="true">{nest([50,35,18],135).map((c,i)=><circle key={i} cx={n(c.x)} cy={n(c.y)} r={c.r}/>)}</svg>;
/** `ready`: the core is filled, which is the only thing yellow says here: there is sound. `progress` (0-1) draws the outer ring as far as the voice has got. */
export function VoiceMark({name,ready=true,progress,size=30}:{name:string;ready?:boolean;progress?:number;size?:number}){
 const rings=voiceRings(name),core=rings.length-1,w=5,len=2*Math.PI*(rings[0].r-w/2);
 return <svg className={`voice-mark${ready?' ready':''}${progress===undefined?'':' working'}`} width={size} height={size} viewBox="0 0 100 100" fill="none" stroke="currentColor" strokeWidth={w} aria-hidden="true">{rings.map((c,i)=>i===core
  ?<circle key={i} className="core" cx={n(c.x)} cy={n(c.y)} r={n(ready?c.r:c.r-w/2)}/>
  :<circle key={i} cx={n(c.x)} cy={n(c.y)} r={n(c.r-w/2)} {...i===0&&progress!==undefined?{strokeDasharray:`${n(len*Math.max(.04,progress))} ${n(len)}`,transform:'rotate(-90 50 50)'}:{}}/>)}</svg>;
}
