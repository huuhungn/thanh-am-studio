# Helpers for hotkey.mjs, which needs the visible desktop: only the desktop that gets the input can have a foreground window.
#   -Target <file>            a window whose only text support is Ctrl+Insert, showing (and copying) the file's text
#   -Press <keys> -Pid <pid>  brings the window of <pid> to the front and sends SendKeys <keys>
#   -Clip                     SHA-256 of the clipboard's text and its formats, never the text itself
param([string]$Target, [string]$Press, [int]$ProcessId, [string]$Title, [switch]$Clip)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
if ($Target) {
    Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System.Windows.Forms;
public class CopyOnly : Form {
    readonly string text;
    public CopyOnly(string t) { text = t; Text = "Vang hotkey target"; Width = 500; Height = 200; }
    protected override bool ProcessCmdKey(ref Message m, Keys k) { if (k == (Keys.Control | Keys.Insert)) { Clipboard.SetText(text); return true; } return base.ProcessCmdKey(ref m, k); }
}
'@
    [System.Windows.Forms.Application]::Run((New-Object CopyOnly ([IO.File]::ReadAllText($Target))))
} elseif ($Press) {
    Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Fg {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
}
'@
    $h = (Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and (($ProcessId -and $_.Id -eq $ProcessId) -or ($Title -and $_.MainWindowTitle -like $Title)) } | Select-Object -First 1).MainWindowHandle
    if (-not $h) { throw "no window for $ProcessId $Title" }
    # A tap of Alt lets this process set the foreground window.
    if ([Fg]::GetForegroundWindow() -ne $h) { [Fg]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Fg]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero); $null = [Fg]::SetForegroundWindow($h); Start-Sleep -Milliseconds 500 }
    if ([Fg]::GetForegroundWindow() -ne $h) { throw 'the window did not come to the front' }
    [System.Windows.Forms.SendKeys]::SendWait($Press)
} elseif ($Clip) {
    $d = [System.Windows.Forms.Clipboard]::GetDataObject(); $t = [string][System.Windows.Forms.Clipboard]::GetText()
    $sha = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($t))).Replace('-', '')
    "$sha $(@($d.GetFormats($false) | Where-Object { $_ -notmatch 'ClipboardHistory|CloudClipboard|MonitorProcessing|DataObject|Ole Private|Locale' } | Sort-Object) -join ',')"
}
