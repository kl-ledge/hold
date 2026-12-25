; Takes the place of Tauri's CheckIfAppIsRunning (tauri-cli 2.13.1, includes/process.nsh), which
; Tauri's script calls right after our hooks: it asks the Restart Manager to end every program that
; has hold.exe open, Explorer or a terminal included, not Hold alone. hooks.nsh has closed Hold.
;
; Included from within the hooks, once Tauri's macro exists. If a version of Tauri renames it, or
; changes what it is given, makensis stops: read its script again before touching this.
!macroundef CheckIfAppIsRunning
!macro CheckIfAppIsRunning executablePath productName
  ; (the variables of Tauri's macro: makensis warns of those nobody uses)
  StrCpy $RestartManagerSession ""
!macroend
