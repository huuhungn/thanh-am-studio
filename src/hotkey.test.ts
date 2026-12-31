import {expect,it} from 'vitest';
import {DEFAULT_HOTKEY,hotkeyFrom,hotkeyLabel} from './hotkey';
const press=(code:string,...held:('ctrlKey'|'altKey'|'shiftKey'|'metaKey')[])=>hotkeyFrom({code,ctrlKey:false,altKey:false,shiftKey:false,metaKey:false,...Object.fromEntries(held.map(k=>[k,true]))});
it('stores the keys the way read.rs reads them',()=>{expect(press('KeyD','ctrlKey','altKey')).toBe(DEFAULT_HOTKEY);expect(press('Digit9','shiftKey','ctrlKey')).toBe('Ctrl+Shift+9');expect(press('F8')).toBe('F8');expect(press('F24','shiftKey')).toBe('Shift+F24');});
it('refuses keys other applications need',()=>{for(const k of [press('KeyC','ctrlKey'),press('KeyD'),press('F12'),press('F4','altKey'),press('Space','ctrlKey','altKey'),press('KeyD','metaKey','altKey','ctrlKey')])expect(k).toBeNull();});
it('is written the way people write it',()=>{expect(hotkeyLabel(DEFAULT_HOTKEY)).toBe('Ctrl + Alt + D');});
