"""run_tts.py <q27|q28|c28|n28> [threads] [minutes] : the passages through the real worker. q = quick, c = careful with the pack, n = careful asked for without the pack.
Same seed and same file names in every arm, so both versions draw the same numbers (crc32(seed|name|call)). Goes on where it stopped; ends after [minutes].
Segments lie in takes/<arm>, whole passages (segments cut and spaced as the app does) in full/<arm>."""
import sys,time
from common import *
import numpy as np,soundfile as sf
arm=sys.argv[1];n=int(sys.argv[2]) if len(sys.argv)>2 else 4;end=time.time()+60*float(sys.argv[3] if len(sys.argv)>3 else 1e6);cores(n);v=arm[1:];sys.stdout.reconfigure(encoding='utf8')
P=load(W/f'app/items{v}.json')
if arm[0]!='q':o=load(X/'careful.json');P=sorted((p for p in P if p['id'] in o),key=lambda p:o.index(p['id']))
T=O/'takes'/arm;F=O/'full'/arm;I=R/f'tts-{arm}.jsonl';F.mkdir(parents=True,exist_ok=True);done={r['id'] for r in lines(I)};P=[p for p in P if p['id'] not in done]
size=1 if arm[0]=='c' else 12   # a careful passage is saved as soon as it is made
for b in range(0,len(P),size):
    if time.time()>end:print('time is up');break
    g=P[b:b+size];items=[];own=[]
    for p in g:
        for i,s in enumerate(p['segments']):
            it={'text':s['spoken'],'output_name':f'{p["id"]}-{i:02d}.wav',**voice(p['voice'])}
            if 'reference_path' in it:it['voice_cache']=str(O/'cache'/v/(p['voice']['clone']+'.voice'));(O/'cache'/v).mkdir(parents=True,exist_ok=True)
            if arm[0]!='q':it.update(careful=True,listen_model_path=str(CHECK) if arm[0]=='c' else None)
            items.append(it);own.append((p['id'],i))
    r=worker(v,'tts',{'model_path':str(VIENEU),'items':items},T);res={own[e['index']]:e.get('result') or {'error':e.get('error')} for e in r['items']}
    for p in g:
        q=[res.get((p['id'],i),{'error':r['last']}) for i in range(len(p['segments']))];out=[];marks=[];t=0;sr=48000
        for i,(s,a) in enumerate(zip(p['segments'],q)):
            if 'path' not in a:continue
            x,sr=sf.read(a['path'],dtype='float32');x=x if x.ndim==1 else x.mean(1);x=x[int((a.get('speech_start_ms') or 0)*sr/1000):int(a['speech_end_ms']*sr/1000) if a.get('speech_end_ms') else None]
            marks.append([round(t,3),round(t+len(x)/sr,3)]);z=np.zeros(int(s['gap_ms']*sr/1000) if i+1<len(q) else 0,'float32');out+=[x,z];t+=(len(x)+len(z))/sr
        if out:sf.write(F/f'{p["id"]}.wav',np.concatenate(out),sr,subtype='PCM_16')
        put(I,{'id':p['id'],'kind':p['kind'],'voice':p['voice'],'segments':q,'marks':marks,'batch_seconds':r['seconds'],'batch':len(g),'commit':r['commit'],'ws':r['ws']})
    print(arm,b+len(g),'of',len(P),r['seconds'],'s',r['commit'],'MiB',[q for q in res.values() if 'error' in q][:2],flush=True)
