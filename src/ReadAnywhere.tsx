import {useState} from 'react';
import {desktop} from './bridge';
import {DEFAULT_HOTKEY,hotkeyFrom,hotkeyLabel} from './hotkey';
/** Settings of the key that reads the selected text in any application. */
export function ReadAnywhere({hotkey,background,autostart,ready,active,onChange}:{hotkey:string;background:boolean;autostart:boolean;/** The voice stays in memory while Vang runs. */ready:boolean;/** The key is Vang's: no other application holds it. */active:boolean;onChange:(patch:{hotkey?:string;background?:boolean;autostart?:boolean;keep_reader?:boolean})=>Promise<unknown>}){
 const [picking,setPicking]=useState(false),[refused,setRefused]=useState(false),on=!!hotkey;
 const problem=refused?'Phím này dễ trùng với việc gõ chữ. Bấm một phím kèm hai trong ba phím Ctrl, Alt, Shift, hoặc một phím F.':on&&!active?'Phím này đang được ứng dụng khác dùng. Chọn phím khác.':'';
 return <section className="read-anywhere"><h2>Đọc ở mọi nơi</h2>
  <label className="check"><input type="checkbox" checked={on} disabled={!desktop} onChange={e=>void onChange({hotkey:e.target.checked?DEFAULT_HOTKEY:''})}/>Bôi đen chữ ở bất kỳ ứng dụng nào rồi bấm phím để nghe</label>
  {on&&<><div className="hotkey-row"><button type="button" className="outlined" disabled={!desktop} aria-label={picking?'Bấm phím mới, hoặc Esc để thôi':`Đổi phím đọc, đang là ${hotkeyLabel(hotkey)}`} aria-describedby={problem?'hotkey-problem':undefined}
    onClick={()=>{setPicking(true);setRefused(false);}} onBlur={()=>setPicking(false)}
    onKeyDown={e=>{if(!picking||e.key==='Tab')return;e.preventDefault();e.stopPropagation();if(e.key==='Escape'){setPicking(false);return;}if(['Control','Alt','Shift','Meta'].includes(e.key))return;const next=hotkeyFrom(e.nativeEvent);setRefused(!next);if(next){setPicking(false);void onChange({hotkey:next});}}}
    >{picking?'Bấm phím mới…':hotkeyLabel(hotkey)}</button><span className="hint">Bấm lại phím này để dừng.</span></div>
   {problem&&<p id="hotkey-problem" className="hint" role="alert">{problem}</p>}
   <label className="check"><input type="checkbox" checked={ready} disabled={!desktop} onChange={e=>void onChange({keep_reader:e.target.checked})}/>Giữ sẵn giọng đọc trong bộ nhớ, bấm là nghe ngay</label>
   <label className="check"><input type="checkbox" checked={background} disabled={!desktop} onChange={e=>void onChange({background:e.target.checked})}/>Đóng cửa sổ thì Vang vẫn chạy cạnh đồng hồ, để phím này luôn dùng được</label>
   {background&&<label className="check"><input type="checkbox" checked={autostart} disabled={!desktop} onChange={e=>void onChange({autostart:e.target.checked})}/>Mở cùng Windows, không hiện cửa sổ</label>}</>}
 </section>;
}
