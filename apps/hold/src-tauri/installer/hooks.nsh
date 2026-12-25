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
; If the installation gives up, as when Hold cannot be closed, hold-mcp.exe gets its name back.

; Where hold-mcp.exe was put, empty if there was none
Var HoldMcpAside
Var HoldMcpTry
Var HoldMcpKilled

; Puts hold-mcp.exe aside and ends the person's. Nothing else was touched yet: if another program
; holds the file for 5 s, all stops there. `nothing`: what to say of it.
!macro HOLD_MCP_ASIDE nothing
  StrCpy $HoldMcpAside ""
  StrCpy $HoldMcpTry 0
  ${DoWhile} ${FileExists} "$INSTDIR\hold-mcp.exe"
    ${If} $HoldMcpTry >= 20
      StrCpy $HoldMcpTry "hold-mcp.exe est retenu par un autre programme. ${nothing} Fermez vos agents, puis recommencez."
      ${If} ${Silent}
        !insertmacro WriteErrorToConsole "$HoldMcpTry$\n"
      ${EndIf}
      Abort "$HoldMcpTry"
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
  ; one may have been starting, and a Hold just asked for comes up, for Tauri's check to close it.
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
  ; installation gives up. hold.exe is the first one written: the old Hold is whole.
  AllowSkipFiles off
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

Function .onInstFailed
  !insertmacro HOLD_MCP_BACK
FunctionEnd

Function un.onUninstFailed
  !insertmacro HOLD_MCP_BACK
FunctionEnd
