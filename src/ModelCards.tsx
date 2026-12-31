import {Check,TriangleAlert} from 'lucide-react';
import type {ReactNode} from 'react';
import {jobProgressLabel} from './domain';
import {MODEL_RAM_MB,formatBytes,modelAdvice,modelSize,ramText} from './models';
import type {Job,ModelInfo} from './types';
/** The download or re-check of this model that is queued or running, if any. */
export const activeDownload=(jobs:Job[],id:string)=>jobs.find(j=>j.kind==='model_download'&&j.payload.model_id===id&&(j.status==='queued'||j.status==='running'));
/** A running download shows its bar and label; a queued one has no progress yet, so only "Đang chờ…" (a 0 % bar would read as running). A job on an installed model (`check`) is a re-check, not a download, so a running one reads "Đang kiểm tra…". */
export const JobProgress=({job,check}:{job:Job;check?:boolean})=>job.status==='queued'?<small className="job-progress">Đang chờ…</small>:<><progress max={1} value={job.progress}/><small className="job-progress">{check?'Đang kiểm tra…':jobProgressLabel(job.kind,job.progress,job.updated_at)}</small></>;
/** One package: what it is for, a recommendation for this machine, its action (children) and its running download (job); what it costs to run is in the details. */
export function ModelCard({m,totalMb,job,check=m.installed,children}:{m:ModelInfo;totalMb:number|null;job?:Job;check?:boolean;children:ReactNode}){
 const size=modelSize(m.id),ram=MODEL_RAM_MB[m.id]??null,advice=modelAdvice(m.id,totalMb),badge=m.installed&&advice.badge!=='heavy'?null:advice.badge;
 return <article className="model-card" data-model={m.id}>
  <h3>{m.name}</h3>
  <p>{m.description}{size!=null&&!m.installed&&` ${formatBytes(size)}.`}</p>
  {badge&&<span className={`mc-badge ${badge}`}>{badge==='heavy'?<TriangleAlert size={14}/>:<Check size={14}/>}{badge==='heavy'?'Có thể nặng với máy này':'Đề xuất cho máy bạn'}</span>}
  {children}
  {job&&<JobProgress job={job} check={check}/>}
  <details><summary>Chi tiết</summary>{advice.note&&<p className="mc-reason">{advice.note}</p>}<dl className="mc-facts"><dt>Tên kỹ thuật</dt><dd>{m.technical??m.name} · {m.engine}</dd><dt>Dung lượng tải</dt><dd>{size==null?'Chưa rõ':formatBytes(size)}</dd><dt>RAM khi chạy</dt><dd>{ram!=null?`khoảng ${ramText(ram)}`:m.id==='separation-runtime'?'Đã tính trong gói Tách giọng và nhạc nền':'Chưa đo'}{m.id==='vieneu-v3'&&<small>Chưa tính gói Chép lời nhanh khi bật Tự nghe kiểm</small>}{m.id==='diarization'&&<small>Cộng thêm vào RAM của gói chép lời khi bật phân biệt người nói</small>}</dd><dt>Giấy phép</dt><dd>{m.license}</dd><dt>Phiên bản</dt><dd title={m.revision}>{m.revision.slice(0,12)}</dd></dl></details>
 </article>;
}
