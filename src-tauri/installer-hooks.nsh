; Files that earlier versions installed and later versions no longer ship: Intel's OpenMP stub library (Intel EULA), NVIDIA
; cuDNN, and (since the separation runtime became a download) PyTorch, Demucs and their helpers. The updater installs over
; the old version without uninstalling it, so they would otherwise stay behind.
; Removes site-packages\<package> and site-packages\<package>-*.dist-info, only inside an installation of this app
; (its private python.exe is there) and only with a non-empty $INSTDIR.
!macro VangRemovePackage package
  Push $R0
  Push $R1
  ${If} $INSTDIR != ""
  ${AndIf} ${FileExists} "$INSTDIR\runtime\python\python.exe"
    RMDir /r "$INSTDIR\runtime\python\Lib\site-packages\${package}"
    FindFirst $R0 $R1 "$INSTDIR\runtime\python\Lib\site-packages\${package}-*.dist-info"
    ${While} $R1 != ""
      RMDir /r "$INSTDIR\runtime\python\Lib\site-packages\$R1"
      FindNext $R0 $R1
    ${EndWhile}
    FindClose $R0
  ${EndIf}
  Pop $R1
  Pop $R0
!macroend

; Before 2.0.0 the app had two other product names: VANG_OLD1 (1.0.26 to 1.0.32) and VANG_OLD2 (up to 1.0.25, A with circumflex,
; precomposed U+00C2), both with the exe VANG_OLDEXE. The product name names the install folder, the uninstall entry, the
; location key and the shortcuts, so the hooks below move such an install to the new name: an old install in a folder the user
; chose is updated in place, the old default folders lose only what this app put there, and the old keys and shortcuts go once
; that install is gone or reused. They are macros, not Functions, because the uninstall section cannot call installer
; Functions. Every hook leaves $0-$9 and $R0-$R9 as it found them (System::Store); the template's macros use $0-$5.
!define VANG_OLDEXE "thanh-am-studio.exe"
!define VANG_OLD1 "Thanh Am Studio"
!define VANG_OLD2 "Thanh ${U+00C2}m Studio"
!define VANG_UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define VANG_PINS "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
Var VangOwned

; result = 1 when $INSTDIR is dir or lies inside it. `==` ignores case, so dir in another case still counts; the trailing
; backslashes keep a sibling with a longer name (dir2) outside.
!macro VangInside result dir
  StrLen $R8 "${dir}\"
  StrCpy $R9 "$INSTDIR\" $R8
  StrCpy ${result} 0
  ${If} $R9 == "${dir}\"
    StrCpy ${result} 1
  ${EndIf}
!macroend

; $R7 = the folder of an install of the old name: its location key, else its uninstall entry's InstallLocation (stored in
; quotes), else empty.
!macro VangReadOldDir name
  ReadRegStr $R7 HKCU "${MANUKEY}\${name}" ""
  ${If} $R7 == ""
    ReadRegStr $R7 HKCU "${VANG_UNINST}\${name}" "InstallLocation"
    StrCpy $R4 $R7 1
    ${If} $R4 == "$\""
      StrCpy $R7 $R7 -1 1
    ${EndIf}
  ${EndIf}
!macroend

; $R7 = the folder that holds the old name's exe, else empty (an uninstall leaves the location key behind).
!macro VangFindOld name
  !insertmacro VangReadOldDir "${name}"
  ${If} $R7 == ""
    StrCpy $R7 "$LOCALAPPDATA\${name}"
  ${EndIf}
  ${IfNot} ${FileExists} "$R7\${VANG_OLDEXE}"
    StrCpy $R7 ""
  ${EndIf}
!macroend

; Ends vang-cli, which AI agents keep open as an MCP server. It has no window to ask and nothing to save, and the Restart Manager
; would wait 30 seconds for it. Its workers end with it; the pause lets Windows release their files. The plugin goes by the name
; alone, so it is asked only when dir has one. An agent may start it again at once, which locks the file, and the Restart Manager's
; Ctrl+C then ends the agent too, in the console they share: so its name goes first (Windows renames a running program), and comes
; back with the last program file of an install. One that cannot be ended (an elevated one) gets its name back and is left to
; the checks after this. Changes $R9.
!macro VangCloseCli dir
  ${If} ${FileExists} "${dir}\vang-cli.exe"
    Delete "${dir}\vang-cli.old.exe"
    Rename "${dir}\vang-cli.exe" "${dir}\vang-cli.old.exe"
    nsis_tauri_utils::KillProcessCurrentUser "vang-cli.exe"
    Pop $R9
    ${If} $R9 <> 2 ; 2: none runs
      Sleep 1000
    ${EndIf}
    Delete "${dir}\vang-cli.old.exe"
    ${If} ${FileExists} "${dir}\vang-cli.old.exe"
      Rename "${dir}\vang-cli.old.exe" "${dir}\vang-cli.exe"
    ${EndIf}
  ${EndIf}
!macroend

; Closes the app exe in dir and what runs from that install, the app first so that it starts no other worker. The template checks
; only the new exe in $INSTDIR, and only after the pre-install hook; a process that holds python.exe or a worker would stop `File`
; on an Abort/Retry/Ignore box, which hangs a passive install, or keep a file that has to go. The prompt names the app by title,
; its window title.
!macro VangCloseApp dir exe title
  ${If} ${FileExists} "${dir}\${exe}"
    !insertmacro CheckIfAppIsRunning "${dir}\${exe}" "${title}"
    !insertmacro VangCloseCli "${dir}"
    !insertmacro CheckIfAppIsRunning "${dir}\runtime\python\python.exe" "${title}"
    !insertmacro CheckIfAppIsRunning "${dir}\vang-cli.exe" "${title}"
    !insertmacro CheckIfAppIsRunning "${dir}\worker\vang-worker.exe" "${title}"
    !insertmacro CheckIfAppIsRunning "${dir}\worker\vang-diarize.exe" "${title}"
    !insertmacro CheckIfAppIsRunning "${dir}\worker\thanham-worker.exe" "${title}"
    !insertmacro CheckIfAppIsRunning "${dir}\worker\thanham-diarize.exe" "${title}"
  ${EndIf}
!macroend

; The names of the native worker and its speaker child up to 2.0.0. An update writes the new ones next to them.
!macro VangDeleteOldWorkers
  Delete "$INSTDIR\worker\thanham-worker.exe"
  Delete "$INSTDIR\worker\thanham-diarize.exe"
!macroend

; Removes what this app put in the old name's default folder, only when $INSTDIR is neither that folder nor inside it and the
; folder holds a part of this app (runtime or worker left by an interrupted removal counts). Two phases: if runtime or worker
; cannot go, the exe and uninstall.exe stay, so the old entry still works and the next install tries again. An exe that cannot
; be written is still open: then nothing is removed, or the app that runs from it would lose its parts. A file of the user's
; keeps the folder.
!macro VangRemoveOld name
  !insertmacro VangInside $R6 "$LOCALAPPDATA\${name}"
  ${If} $R6 = 0
    ${If} ${FileExists} "$LOCALAPPDATA\${name}\${VANG_OLDEXE}"
    ${OrIf} ${FileExists} "$LOCALAPPDATA\${name}\uninstall.exe"
    ${OrIf} ${FileExists} "$LOCALAPPDATA\${name}\runtime\*.*"
    ${OrIf} ${FileExists} "$LOCALAPPDATA\${name}\worker\*.*"
      ClearErrors
      ${If} ${FileExists} "$LOCALAPPDATA\${name}\${VANG_OLDEXE}"
        FileOpen $R6 "$LOCALAPPDATA\${name}\${VANG_OLDEXE}" a
        FileClose $R6
      ${EndIf}
      ${IfNot} ${Errors}
        RMDir /r "$LOCALAPPDATA\${name}\runtime"
        RMDir /r "$LOCALAPPDATA\${name}\worker"
        ${IfNot} ${Errors}
          Delete "$LOCALAPPDATA\${name}\${VANG_OLDEXE}"
          Delete "$LOCALAPPDATA\${name}\uninstall.exe"
          Delete "$LOCALAPPDATA\${name}\LICENSE.txt"
          Delete "$LOCALAPPDATA\${name}\THIRD-PARTY-NOTICES.txt"
          RMDir "$LOCALAPPDATA\${name}"
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; The old name's entry and location key go only when that install is gone or reused: its folder is $INSTDIR, or its exe is gone
; (removed above, or a custom folder removed by hand), or there is no old key and the old default folder has no exe.
; Otherwise (a third folder, or $INSTDIR inside the old default folder) both entries stay.
!macro VangDeleteOldKeys name
  !insertmacro VangReadOldDir "${name}"
  StrCpy $R6 0
  ${If} $R7 == ""
    ${IfNot} ${FileExists} "$LOCALAPPDATA\${name}\${VANG_OLDEXE}"
      StrCpy $R6 1
    ${EndIf}
  ${ElseIf} $R7 == $INSTDIR
    StrCpy $R6 1
  ${ElseIfNot} ${FileExists} "$R7\${VANG_OLDEXE}"
    StrCpy $R6 1
  ${EndIf}
  ${If} $R6 = 1
    DeleteRegKey HKCU "${VANG_UNINST}\${name}"
    DeleteRegKey HKCU "${MANUKEY}\${name}"
  ${EndIf}
!macroend

; $R5 = 1 when the shortcut exists and opens the old exe in an old default folder or in $INSTDIR.
!macro VangOldLnk lnk
  StrCpy $R5 0
  ${If} ${FileExists} "${lnk}"
    !insertmacro IsShortcutTarget "${lnk}" "$LOCALAPPDATA\${VANG_OLD1}\${VANG_OLDEXE}"
    Pop $R5
    ${If} $R5 = 0
      !insertmacro IsShortcutTarget "${lnk}" "$LOCALAPPDATA\${VANG_OLD2}\${VANG_OLDEXE}"
      Pop $R5
    ${EndIf}
    ${If} $R5 = 0
      !insertmacro IsShortcutTarget "${lnk}" "$INSTDIR\${VANG_OLDEXE}"
      Pop $R5
    ${EndIf}
  ${EndIf}
!macroend

; Deletes the old name's shortcut in dir when it opens this app; $R5 = 1 when it did.
!macro VangDeleteOldLnk dir name
  !insertmacro VangOldLnk "${dir}\${name}.lnk"
  ${If} $R5 = 1
    Delete "${dir}\${name}.lnk"
  ${EndIf}
!macroend

; Replaces the old name's shortcut in dir with one of the new name (the template creates none in update mode), unless /NS.
!macro VangSwapLnk dir name
  !insertmacro VangDeleteOldLnk "${dir}" "${name}"
  ${If} $R5 = 1
  ${AndIf} $NoShortcutMode <> 1
    CreateShortcut "${dir}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "${dir}\${PRODUCTNAME}.lnk"
  ${EndIf}
!macroend

; Points every shortcut in dir that opens the old exe at the new exe and folder (SetShortcutTarget plus the working directory).
!macro VangRepointLnks dir
  FindFirst $R0 $R1 "${dir}\*.lnk"
  ${While} $R1 != ""
    !insertmacro VangOldLnk "${dir}\$R1"
    ${If} $R5 = 1
      !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
      ${If} $0 P<> 0
        ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
        ${If} $1 P<> 0
          Push "${dir}\$R1"
          ${IPersistFile::Load} $1 '(s, ${STGM_READWRITE})'
          ${IShellLink::SetPath} $0 '(w "$INSTDIR\${MAINBINARYNAME}.exe")'
          ${IShellLink::SetWorkingDirectory} $0 '(w "$INSTDIR")'
          Push "${dir}\$R1"
          ${IPersistFile::Save} $1 '(s,1)'
          ${IUnknown::Release} $1 ""
        ${EndIf}
        ${IUnknown::Release} $0 ""
      ${EndIf}
    ${EndIf}
    FindNext $R0 $R1
  ${EndWhile}
  FindClose $R0
!macroend

!ifdef VANG_RUNTIME
  ; Opened by hand, the small update package would show the page that uninstalls the old Vang first, and only then find that it
  ; does not fit. It has no wizard: only the app starts it, with /UPDATE. A silent run (/S) meets the check below instead.
  !define MUI_CUSTOMFUNCTION_GUIINIT VangOnlyFromTheApp
  Function VangOnlyFromTheApp
    Push $R0
    Push $R1
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/UPDATE" $R1
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONSTOP "${VANG_NEEDS_SETUP}"
      SetErrorLevel 2
      Quit
    ${EndIf}
    Pop $R1
    Pop $R0
  FunctionEnd
!endif

!macro NSIS_HOOK_PREINSTALL
  System::Store "s"
  !ifdef VANG_RUNTIME
    ; The small update package (scripts/small-update.mjs) has no Python and FFmpeg: it only fits over an install with the same ones.
    ClearErrors
    FileOpen $R0 "$INSTDIR\runtime\python\vang-runtime.txt" r
    FileRead $R0 $R1 16
    FileClose $R0
    ${If} $R1 != "${VANG_RUNTIME}"
      MessageBox MB_OK|MB_ICONSTOP "${VANG_NEEDS_SETUP}" /SD IDOK
      SetOutPath $TEMP
      RMDir "$INSTDIR"
      SetErrorLevel 2
      Quit
    ${EndIf}
  !endif
  ; The newest old install decides the folder: one in a folder of the user's choice is updated there, unless this run was given
  ; a folder of its own or the new name is already installed.
  ${If} $INSTDIR == "$LOCALAPPDATA\${PRODUCTNAME}"
  ${AndIfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro VangFindOld "${VANG_OLD1}"
    ${If} $R7 == ""
      !insertmacro VangFindOld "${VANG_OLD2}"
    ${EndIf}
    ${If} $R7 != ""
    ${AndIf} $R7 != "$LOCALAPPDATA\${VANG_OLD1}"
    ${AndIf} $R7 != "$LOCALAPPDATA\${VANG_OLD2}"
      StrCpy $INSTDIR $R7
      SetOutPath $INSTDIR
      RMDir "$LOCALAPPDATA\${PRODUCTNAME}"
    ${EndIf}
  ${EndIf}
  !insertmacro VangCloseApp "$INSTDIR" "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ; The uninstaller of 2.2.0 can leave a vang-cli.exe that an agent keeps running, without the app.
  !insertmacro VangCloseCli "$INSTDIR"
  !insertmacro VangCloseApp "$INSTDIR" "${VANG_OLDEXE}" "${VANG_OLD2}"
  !insertmacro VangCloseApp "$LOCALAPPDATA\${VANG_OLD1}" "${VANG_OLDEXE}" "${VANG_OLD2}"
  !insertmacro VangCloseApp "$LOCALAPPDATA\${VANG_OLD2}" "${VANG_OLDEXE}" "${VANG_OLD2}"
  System::Store "l"
  !insertmacro VangDeleteOldWorkers
  Delete "$INSTDIR\runtime\python\Lib\site-packages\torch\lib\libiompstubs5md.dll"
  Delete "$INSTDIR\runtime\python\Lib\site-packages\ctranslate2\cudnn64_9.dll"
  !insertmacro VangRemovePackage "torch"
  !insertmacro VangRemovePackage "demucs"
  !insertmacro VangRemovePackage "julius"
  !insertmacro VangRemovePackage "einops"
  !insertmacro VangRemovePackage "safetensors"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  System::Store "s"
  ; The template removes a renamed exe only when the new name's uninstall entry recorded it, which the first install of the new
  ; name in a reused folder has not.
  Delete "$INSTDIR\${VANG_OLDEXE}"
  ; Again, for a file that something (a virus scanner) held open before the copy.
  !insertmacro VangDeleteOldWorkers
  Delete "$INSTDIR\vang-cli.old.exe"
  !insertmacro VangSwapLnk "$SMPROGRAMS" "${VANG_OLD1}"
  !insertmacro VangSwapLnk "$SMPROGRAMS" "${VANG_OLD2}"
  !insertmacro VangSwapLnk "$DESKTOP" "${VANG_OLD1}"
  !insertmacro VangSwapLnk "$DESKTOP" "${VANG_OLD2}"
  ; A pin, a renamed shortcut or one the user made keeps its file name (Windows also numbers some).
  !insertmacro VangRepointLnks "${VANG_PINS}"
  !insertmacro VangRepointLnks "$DESKTOP"
  !insertmacro VangRepointLnks "$SMPROGRAMS"
  !insertmacro VangRepointLnks "$SMSTARTUP"
  !insertmacro VangRemoveOld "${VANG_OLD1}"
  !insertmacro VangRemoveOld "${VANG_OLD2}"
  !insertmacro VangDeleteOldKeys "${VANG_OLD1}"
  !insertmacro VangDeleteOldKeys "${VANG_OLD2}"
  !ifdef VANG_RUNTIME
    ; The template counted only what this package brings; Windows shows the size of the whole app.
    ${GetSize} "$INSTDIR" "/S=0K" $R0 $R1 $R2
    WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" $R0
  !endif
  System::Store "l"
!macroend

; What an uninstall does about an old name: the remains of a removed install go. An old install whose exe is there was put back
; by the user (to return to an earlier version) and is left alone, with its entry and shortcuts.
!macro VangForgetOld name
  ${IfNot} ${FileExists} "$LOCALAPPDATA\${name}\${VANG_OLDEXE}"
    !insertmacro VangRemoveOld "${name}"
    !insertmacro VangDeleteOldKeys "${name}"
    !insertmacro VangDeleteOldLnk "$SMPROGRAMS" "${name}"
    !insertmacro VangDeleteOldLnk "$DESKTOP" "${name}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Read before the template deletes the files.
  StrCpy $VangOwned 0
  ${If} $INSTDIR != ""
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
  ${AndIf} ${FileExists} "$INSTDIR\runtime\python\python.exe"
    StrCpy $VangOwned 1
  ${EndIf}
  ; The template closes the app alone, and a file in use would stay behind with its folder. The app is asked first: whoever
  ; cancels there keeps what vang-cli is doing too.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  Push $R9
  !insertmacro VangCloseCli "$INSTDIR"
  Pop $R9
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    System::Store "s"
    ; Python writes __pycache__ folders the template's file list does not cover. Only names this app owns go recursively,
    ; so a folder shared with other files keeps them.
    ${If} $VangOwned = 1
      RMDir /r "$INSTDIR\runtime\python"
      RMDir /r "$INSTDIR\runtime\ffmpeg"
      RMDir "$INSTDIR\runtime"
      RMDir /r "$INSTDIR\worker\__pycache__"
      !insertmacro VangDeleteOldWorkers
      RMDir "$INSTDIR\worker"
      Delete "$INSTDIR\vang-cli.old.exe"
      RMDir "$INSTDIR"
    ${EndIf}
    !insertmacro VangForgetOld "${VANG_OLD1}"
    !insertmacro VangForgetOld "${VANG_OLD2}"
    System::Store "l"
  ${EndIf}
!macroend
