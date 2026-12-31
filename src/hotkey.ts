/** The key that reads the selected text in any application, unless the settings say otherwise; `DEFAULT_HOTKEY` in read.rs is the same. */
export const DEFAULT_HOTKEY='Ctrl+Alt+G';
type Press=Pick<KeyboardEvent,'code'|'ctrlKey'|'altKey'|'shiftKey'|'metaKey'>;
/** The pressed keys as the setting stores them (`Ctrl+Alt+G`), null when Vang must not take that key from every application. `parse_hotkey` in read.rs decides the same way. */
export function hotkeyFrom(e:Press):string|null{
 const mods=[e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift'].filter(Boolean),fn=/^F([1-9]|1\d|2[0-4])$/.test(e.code),key=fn?e.code:/^(?:Key|Digit)([A-Z0-9])$/.exec(e.code)?.[1];
 if(!key||e.metaKey||(fn?key==='F12'||key==='F4'&&e.altKey:mods.length<2))return null;
 return [...mods,key].join('+');
}
/** `Ctrl+Alt+G` as people write it. */
export const hotkeyLabel=(key:string)=>key.replaceAll('+',' + ');
