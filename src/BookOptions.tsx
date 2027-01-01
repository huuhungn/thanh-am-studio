import {useEffect,useRef,useState} from 'react';
import {ImagePlus,X} from 'lucide-react';
import {call,mediaUrl,pickFiles} from './bridge';
import {IconButton} from './ui';
import type {Asset,Project} from './types';
/** What an audiobook (M4B) says about itself besides its name and chapters: who wrote it and its cover. Both may stay empty. */
export function BookOptions({project,busy,run,onChange}:{project:Project;busy:boolean;run:(work:()=>Promise<void>)=>void;onChange:(patch:Partial<Project>,key?:string)=>void}){
 const id=project.cover_asset_id??null,[cover,setCover]=useState<Asset|null>(null),pick=useRef<HTMLButtonElement>(null);
 // The picture follows the project, so undo, an older version and a book that brings its own all show the right one.
 useEffect(()=>{setCover(null);if(!id)return;let live=true;call<Asset>('get_asset',{id}).then(a=>{if(live)setCover(a);},()=>{});return()=>{live=false;};},[id]);
 const choose=async()=>{const [path]=await pickFiles('image');if(path)onChange({cover_asset_id:(await call<Asset>('import_cover',{path})).id});};
 return <><label className="field">Tác giả<input value={project.author??''} maxLength={170} placeholder="Không bắt buộc" autoComplete="off" spellCheck={false} onChange={e=>onChange({author:e.target.value||null},'author')}/></label>
  <div className="book-cover">{id&&<span className="cover-thumb">{cover&&<img src={mediaUrl(cover.path)} alt="Ảnh bìa đang dùng"/>}</span>}
   <button ref={pick} type="button" className="outlined" title="Ảnh JPEG hoặc PNG, hiện trong ứng dụng nghe sách" disabled={busy} onClick={()=>run(choose)}><ImagePlus size={16}/>{id?'Đổi ảnh bìa':'Chọn ảnh bìa'}</button>
   {id&&<IconButton icon={X} label="Bỏ ảnh bìa" disabled={busy} onClick={()=>{onChange({cover_asset_id:null});pick.current?.focus();}}/>}</div></>;
}
