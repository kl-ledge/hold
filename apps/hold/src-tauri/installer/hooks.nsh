; What Hold's installer and uninstaller do about hold-mcp.exe, included by Tauri's NSIS script
; (bundle.windows.nsis.installerHooks, tauri.bundle.conf.json).
;
; An agent's client keeps hold-mcp.exe open, starts it again as soon as it is killed, and
; hold-mcp.exe starts the hold.exe beside it when the agent calls. So it is put aside first:
; Windows renames a program that runs, and from then on nothing can start it by its name. Then the
; person's are killed: they keep no data. Its place is free, and no old Hold starts any more.
; One that cannot be killed (an administrator's terminal) runs on from the file put aside, and does
; not hold the installation up.
;
; Tauri's script writes hold.exe first, then the other files, and nothing takes hold.exe back. So
; what could stop it half way is looked for before anything is touched. If the installation gives up
; later, as when Hold cannot be closed, hold-mcp.exe gets its name back.

; Where hold-mcp.exe was put, empty if there was none
Var HoldMcpAside
Var HoldMcpTry
Var HoldMcpKilled
; An open file, the free space, the command line
Var HoldValue

; Stops here, and says why.
!macro HOLD_GIVE_UP why
  ${If} ${Silent}
    !insertmacro WriteErrorToConsole "${why}$\n"
  ${EndIf}
  Abort "${why}"
!macroend

; Gives up if `file`, of the installed Hold, cannot be written within 5 s. It is opened as the
; installation will (NSIS opens both the same way), and is not changed.
!macro HOLD_WRITABLE file
  ${If} ${FileExists} "$INSTDIR\${file}"
    ; (read-only does not stop the installation)
    SetFileAttributes "$INSTDIR\${file}" NORMAL
    StrCpy $HoldMcpTry 0
    ${Do}
      ClearErrors
      FileOpen $HoldValue "$INSTDIR\${file}" a
      ${IfNot} ${Errors}
        FileClose $HoldValue
        ${ExitDo}
      ${EndIf}
      ${If} $HoldMcpTry >= 20
        !insertmacro HOLD_GIVE_UP "${file} est retenu par un autre programme. Rien n'a été installé. Fermez ce programme, puis recommencez."
      ${EndIf}
      Sleep 250
      IntOp $HoldMcpTry $HoldMcpTry + 1
    ${Loop}
  ${EndIf}
!macroend

; Gives up if the person has no room left for all the files (ESTIMATEDSIZE, in KB) and 10 MB more.
!macro HOLD_ROOM
  ; (-1 stays if Windows does not say: then it is tried)
  System::Call 'kernel32::GetDiskFreeSpaceExW(w "$INSTDIR", *l -1s, p 0, p 0)'
  Pop $HoldValue
  IntOp $HoldMcpTry ${ESTIMATEDSIZE} + 10240
  IntOp $HoldMcpTry $HoldMcpTry * 1024
  ${If} $HoldValue L>= 0
  ${AndIf} $HoldValue L< $HoldMcpTry
    !insertmacro HOLD_GIVE_UP "Le disque est presque plein. Rien n'a été installé. Libérez de la place, puis recommencez."
  ${EndIf}
  ClearErrors
!macroend

; Puts hold-mcp.exe aside and ends the person's. Nothing was changed yet: if another program holds
; the file for 5 s, all stops there. `nothing`: what to say of it.
!macro HOLD_MCP_ASIDE nothing
  StrCpy $HoldMcpAside ""
  StrCpy $HoldMcpTry 0
  ${DoWhile} ${FileExists} "$INSTDIR\hold-mcp.exe"
    ${If} $HoldMcpTry >= 20
      !insertmacro HOLD_GIVE_UP "hold-mcp.exe est retenu par un autre programme. ${nothing} Fermez vos agents, puis recommencez."
    ${EndIf}
    IntOp $HoldMcpTry $HoldMcpTry + 1
    ; (another name each time: one of an earlier installation may still run)
    StrCpy $HoldMcpAside "$INSTDIR\hold-mcp.exe.old$HoldMcpTry"
    Delete "$HoldMcpAside"
    ClearErrors
    Rename "$INSTDIR\hold-mcp.exe" "$HoldMcpAside"
    ${If} ${Errors}
      StrCpy $HoldMcpAside ""
      Sleep 250
    ${EndIf}
  ${Loop}

  ; The plugin is Tauri's: this account's processes of that name, no console window. More than once:
  ; one may have been starting.
  StrCpy $HoldMcpTry 0
  ${Do}
    nsis_tauri_utils::KillProcessCurrentUser "hold-mcp.exe"
    Pop $HoldMcpKilled
    ${If} $HoldMcpKilled = 2 ; none is left
      ${ExitDo}
    ${EndIf}
    Sleep 500
    IntOp $HoldMcpTry $HoldMcpTry + 1
  ${LoopUntil} $HoldMcpTry >= 3
  ; (the desktop may still be starting the Hold one asked for: Tauri's check, next, has to see it)
  ${If} $HoldMcpTry > 0
    Sleep 2000
  ${EndIf}
  ClearErrors
!macroend

; Deletes what was put aside, now or by an earlier installation. What still runs stays for the next.
!macro HOLD_MCP_FORGET
  StrCpy $HoldMcpTry 0
  ${Do}
    Delete "$INSTDIR\hold-mcp.exe.old*"
    ${IfNot} ${FileExists} "$INSTDIR\hold-mcp.exe.old*"
      ${ExitDo}
    ${EndIf}
    Sleep 250
    IntOp $HoldMcpTry $HoldMcpTry + 1
  ${LoopUntil} $HoldMcpTry >= 8
  StrCpy $HoldMcpAside ""
  ClearErrors
!macroend

; Gives hold-mcp.exe its name back, unless the new one is there.
!macro HOLD_MCP_BACK
  ${If} $HoldMcpAside != ""
  ${AndIfNot} ${FileExists} "$INSTDIR\hold-mcp.exe"
    Rename "$HoldMcpAside" "$INSTDIR\hold-mcp.exe"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; A file that cannot be written: try again or give up, never go on without it. A silent
  ; installation gives up. hold.exe, which may still run, is the first one written: if it cannot be,
  ; the old Hold is whole. The others are tried now (tools/release/installer.test.mjs compares this
  ; list with the files of the installer).
  AllowSkipFiles off
  !insertmacro HOLD_WRITABLE "LICENSE"
  !insertmacro HOLD_WRITABLE "NOTICE"
  !insertmacro HOLD_WRITABLE "THIRD-PARTY-NOTICES.txt"
  !insertmacro HOLD_WRITABLE "uninstall.exe"
  !insertmacro HOLD_ROOM
  !insertmacro HOLD_MCP_ASIDE "Rien n'a été installé."
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro HOLD_MCP_FORGET
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro HOLD_MCP_ASIDE "Rien n'a été désinstallé."
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro HOLD_MCP_FORGET
  ; (Tauri's script tried while the file put aside was still there)
  RMDir "$INSTDIR"
!macroend

; Silent: at once. With a window: when it is closed.
Function .onInstFailed
  !insertmacro HOLD_MCP_BACK
  ; The updater closed Hold and asked for it back (`/R`, `/ARGS`): the old one comes, as the new one
  ; would have (.onInstSuccess of Tauri's script).
  ${GetParameters} $HoldValue
  ClearErrors
  ${GetOptions} $HoldValue "/R" $HoldMcpTry
  ${IfNot} ${Errors}
    ${GetOptions} $HoldValue "/ARGS" $HoldMcpTry
    nsis_tauri_utils::RunAsUser "$INSTDIR\hold.exe" "$HoldMcpTry"
    Pop $HoldMcpTry
  ${EndIf}
FunctionEnd

Function un.onUninstFailed
  !insertmacro HOLD_MCP_BACK
FunctionEnd
