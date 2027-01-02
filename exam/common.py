"""Shared by the run scripts: places, the worker as the app starts it, its memory with its children, the processor queue."""
import ctypes,ctypes.wintypes as w,json,os,subprocess,threading,time,sys
from pathlib import Path
W=Path('C:/dev-cache/vang28-exam');X=Path('D:/dev-cold/vang-work/round-2.8.0/exam');R=X/'results';TP=Path('D:/dev-cache/vang-test-profile/AppData/Local/studio.thanham.desktop/models')
FAKE=os.environ.get('EXAM_FAKE');O=Path(FAKE) if FAKE else W   # O: what the runs write; a made-up worker writes elsewhere
if FAKE:R=O/'results'
EXE={'27':W/'bin/27/vang-worker.exe','28':W/'bin/28/vang-worker.exe'}
if FAKE:EXE=dict.fromkeys(('27','28'),O/'worker.cmd')
VIENEU=Path(os.environ.get('VIENEU',TP/'vieneu-v3'));CHECK=Path(os.environ.get('CHECK',W/'models/reading-check'));HEAR=Path(os.environ.get('HEAR',W/'models/zipformer-vi'));SMALL=Path(os.environ.get('SMALL',TP/'whisper-small'));TURBO=Path(os.environ.get('TURBO',W/'models/whisper-turbo'))
RUN='C:/Users/User/AppData/Local/Vang/runtime/';SEED=os.environ.get('SEED','2028')
k=ctypes.windll.kernel32;ps=ctypes.windll.psapi;k.OpenProcess.restype=k.CreateToolhelp32Snapshot.restype=k.GetCurrentProcess.restype=ctypes.c_void_p
def cores(n):
    """This process and all it starts stay on n performance cores (the i5-13400F has 12 threads on 6 of them, then 4 small cores), whatever pools they open."""
    if n:assert k.SetProcessAffinityMask(ctypes.c_void_p(k.GetCurrentProcess()),ctypes.c_size_t(sum(1<<2*i for i in range(6)[int(os.environ.get('CORE_AT',0)):][:n])))
def queue():
    o=subprocess.run(['powershell','-NoProfile','-Command',r"(Get-Counter '\System\Processor Queue Length').CounterSamples.CookedValue"],capture_output=True,text=True,creationflags=0x08000000).stdout.strip();return float(o.replace(',','.')) if o else -1
class M(ctypes.Structure):_fields_=[('cb',w.DWORD),('f',w.DWORD)]+[(x,ctypes.c_size_t) for x in 'pw ws qpp qp qnp qn pf ppf'.split()]
class E(ctypes.Structure):_fields_=[('s',w.DWORD),('u',w.DWORD),('pid',w.DWORD),('h',ctypes.c_size_t),('m',w.DWORD),('n',w.DWORD),('par',w.DWORD),('b',ctypes.c_long),('fl',w.DWORD),('exe',ctypes.c_wchar*260)]
def memory(pid):
    h=k.OpenProcess(0x1000,False,pid)
    if not h:return 0,0
    m=M();m.cb=ctypes.sizeof(M);ps.GetProcessMemoryInfo(ctypes.c_void_p(h),ctypes.byref(m),m.cb);k.CloseHandle(ctypes.c_void_p(h));return m.ws,m.pf
def tree(pid):
    s=k.CreateToolhelp32Snapshot(2,0);e=E();e.s=ctypes.sizeof(E);ok=k.Process32FirstW(ctypes.c_void_p(s),ctypes.byref(e));par={}
    while ok:par[e.pid]=e.par;ok=k.Process32NextW(ctypes.c_void_p(s),ctypes.byref(e))
    k.CloseHandle(ctypes.c_void_p(s));own=[pid]
    for p in own:own+=[c for c,q in par.items() if q==p and c not in own]
    return own
def env(seed=SEED,**more):
    p=W/'prof';(p/'t').mkdir(parents=True,exist_ok=True);e={a:b for a,b in os.environ.items() if not a.endswith('_NUM_THREADS') and not a.startswith('VANG_')}
    e.update(USERPROFILE=str(p),LOCALAPPDATA=str(p),APPDATA=str(p),TEMP=str(p/'t'),TMP=str(p/'t'),VANG_PYTHON=RUN+'python/python.exe',VANG_FFMPEG=RUN+'ffmpeg/ffmpeg.exe',VANG_FFPROBE=RUN+'ffmpeg/ffprobe.exe',**more)
    if seed:e['VANG_TTS_SEED']=seed
    return e
def worker(v,op,payload,out,on=None,seed=SEED,limit=None,**more):
    """One request, as the app sends it. Returns the last event, every item event, seconds, peak memory (MiB: working set and commit, worker with children)."""
    out=Path(out);out.mkdir(parents=True,exist_ok=True);err=open(out/'worker.err','a',encoding='utf8');t=time.time()
    c=subprocess.Popen([str(EXE[v])],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=err,env=env(seed,**more),creationflags=0x08000000);peak=[0,0]
    def watch():
        while c.poll() is None:
            z=[memory(p) for p in tree(c.pid)];peak[0]=max(peak[0],sum(a for a,_ in z));peak[1]=max(peak[1],sum(b for _,b in z));time.sleep(.25)
    threading.Thread(target=watch,daemon=True).start()
    c.stdin.write((json.dumps({'protocol':1,'id':'x','operation':op,'payload':payload,'output_dir':str(out),'models_dir':str(W/'models')},ensure_ascii=False)+'\n').encode());c.stdin.close();last=None;items=[]
    for l in c.stdout:
        try:e=json.loads(l)
        except ValueError:continue
        e['t']=round(time.time()-t,3)
        if on:on(e,c)
        if e.get('event')=='item':items.append(e)
        elif e.get('event')!='progress':last=e
        if limit and e['t']>limit:c.kill();last={'event':'error','code':'EXAM_LIMIT'};break
    c.wait();return {'last':last,'items':items,'seconds':round(time.time()-t,2),'exit':c.returncode,'ws':peak[0]>>20,'commit':peak[1]>>20}
load=lambda p:json.load(open(p,encoding='utf8'))
def lines(p):return [json.loads(l) for l in open(p,encoding='utf8')] if Path(p).exists() else []
def put(p,r):
    Path(p).parent.mkdir(parents=True,exist_ok=True)
    with open(p,'a',encoding='utf8') as f:f.write(json.dumps(r,ensure_ascii=False)+'\n')
def voice(v):
    """What the app adds for a voice: a preset by name, a person by the recording the voice was made of."""
    if 'preset' in v:return {'voice_id':v['preset']}
    d=W/'voices'/v['clone'];return {'reference_path':str(d/v.get('rec','rec00.wav'))}
