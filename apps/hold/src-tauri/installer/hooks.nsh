; What Hold's installer and uninstaller do about hold-mcp.exe and hold-s3.exe, included by Tauri's NSIS script
; (bundle.windows.nsis.installerHooks, tauri.bundle.conf.json).
;
; An agent's client keeps hold-mcp.exe open, starts it again as soon as it is killed, and
; hold-mcp.exe starts the hold.exe beside it when the agent calls. So it is put aside first:
; Windows renames a program that runs, and from then on nothing can start it by its name. Then the
; person's are killed: they keep no data. Its place is free, and no old Hold starts any more.
; One that cannot be killed (an administrator's terminal) runs on from the file put aside, and does
; not hold the installation up.
;
; Hold is closed here too, and Hold alone: the processes of this account whose program is the
; hold.exe installed. Any other program that has the file open is waited for, never ended; Tauri's
; own check, which ends them all, is taken out (no-check.nsh).
;
; hold-s3.exe, S3's component, is hold.exe's child: it ends when Hold is closed, as its pipe
; closes. One still ending then is ended, and its file waited for, before anything is written.
;
; Tauri's script writes hold.exe first, then the other files, and nothing takes hold.exe back. So
; what could stop it half way is looked for before anything is touched. If the installation gives up
; later, as when another program keeps hold.exe, hold-mcp.exe gets its name back.

; Where hold-mcp.exe was put, empty if there was none
Var HoldMcpAside
Var HoldMcpTry
Var HoldMcpKilled
; An open file, the free space, the command line
Var HoldValue
; How many processes of the hold.exe installed there are, and how many may not be ended
Var HoldRunning
Var HoldDenied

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
  ; (the desktop may still be starting the Hold one asked for: HOLD_CLOSE, next, has to see it)
  ${If} $HoldMcpTry > 0
    Sleep 2000
  ${EndIf}
  ClearErrors
!macroend

; $0: the path of the file $0 without junctions nor short names, empty if there is none.
!macro HOLD_REAL_PATH
  System::Call 'kernel32::CreateFileW(w r0, i 0, i 7, p 0, i 3, i 0, p 0) p .r8'
  System::Call 'kernel32::GetFinalPathNameByHandleW(p r8, w .r0, i ${NSIS_MAX_STRLEN}, i 0) i .r9'
  ${If} $9 = 0
    StrCpy $0 ""
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r8)'
!macroend

; Puts the account of the process whose handle is `process` in the 256 bytes at `to`; $9: 0 if
; Windows does not say.
!macro HOLD_ACCOUNT process to
  StrCpy $9 0
  System::Call 'advapi32::OpenProcessToken(p ${process}, i 8, *p .r8) i .r7'
  ${If} $7 <> 0
    ; (1: TokenUser, a structure that begins with the address of the SID)
    System::Call 'advapi32::GetTokenInformation(p r8, i 1, p ${to}, i 256, *i 0) i .r9'
    System::Call 'kernel32::CloseHandle(p r8)'
  ${EndIf}
!macroend

; Counts in $HoldRunning the processes whose program is the hold.exe installed, and in $HoldDenied
; those that are another account's, or that Windows does not let us end. `end` at 1: ends the
; others at once, as Tauri's check did in effect: tao leaves by exit() when the Restart Manager
; asks, and nothing of Hold's runs. Its settings are written as they change. Uses $0 to $9.
!macro HOLD_EACH end
  StrCpy $HoldRunning 0
  StrCpy $HoldDenied 0
  StrCpy $0 "$INSTDIR\hold.exe"
  !insertmacro HOLD_REAL_PATH
  StrCpy $1 $0
  ; (up to 4096 processes, then two accounts)
  System::Alloc 16896
  Pop $2
  System::Call 'kernel32::K32EnumProcesses(p r2, i 16384, *i .r3) i .r0'
  ${If} $0 = 0
  ${OrIf} $1 == ""
    StrCpy $3 0
  ${EndIf}
  IntOp $3 $3 / 4
  ${DoWhile} $3 > 0
    IntOp $3 $3 - 1
    IntOp $4 $3 * 4
    IntPtrOp $4 $4 + $2
    System::Call '*$4(i .r4)'
    ; (0x1000: PROCESS_QUERY_LIMITED_INFORMATION)
    System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r4) p .r5'
    ${If} $5 <> 0
      System::Call 'kernel32::QueryFullProcessImageNameW(p r5, i 0, w .r0, *i ${NSIS_MAX_STRLEN}) i .r7'
      ${If} $7 = 0
        StrCpy $0 ""
      ${EndIf}
      ; (its name first: the files of the others are not opened)
      StrCpy $6 $0 "" -9
      ${If} $6 == "\hold.exe"
        !insertmacro HOLD_REAL_PATH
      ${Else}
        StrCpy $0 ""
      ${EndIf}
      ${If} $0 == $1
        IntOp $HoldRunning $HoldRunning + 1
        ; (0x100001: SYNCHRONIZE and PROCESS_TERMINATE)
        System::Call 'kernel32::OpenProcess(i 0x100001, i 0, i r4) p .r6'
        ; $0: whether it is this account's
        StrCpy $0 0
        IntPtrOp $4 $2 + 16384
        !insertmacro HOLD_ACCOUNT r5 r4
        ${If} $9 <> 0
          IntPtrOp $4 $2 + 16640
          !insertmacro HOLD_ACCOUNT -1 r4
          ${If} $9 <> 0
            System::Call '*$4(p .r7)'
            IntPtrOp $4 $2 + 16384
            System::Call '*$4(p .r8)'
            System::Call 'advapi32::EqualSid(p r7, p r8) i .r0'
          ${EndIf}
        ${EndIf}
        ${If} $6 = 0
        ${OrIf} $0 = 0
          IntOp $HoldDenied $HoldDenied + 1
        ${ElseIf} ${end} = 1
          System::Call 'kernel32::TerminateProcess(p r6, i 1)'
          System::Call 'kernel32::WaitForSingleObject(p r6, i 5000)'
        ${EndIf}
        ${If} $6 <> 0
          System::Call 'kernel32::CloseHandle(p r6)'
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p r5)'
    ${EndIf}
  ${Loop}
  System::Free $2
!macroend

; Gives up if a Hold runs that is not ours to end, in Tauri's words.
!macro HOLD_GIVE_UP_DENIED
  ${If} $HoldDenied > 0
    nsis_tauri_utils::StrReplace "$(noPermissionToCloseApp)" "{{product_name}}" "${PRODUCTNAME}"
    Pop $FailedToKillAppMessage
    !insertmacro HOLD_GIVE_UP "$FailedToKillAppMessage"
  ${EndIf}
!macroend

; Hold runs: asks the person first, in Tauri's words, but when silent or passive. Nothing was
; changed yet, no agent cut.
!macro HOLD_ASK
  !insertmacro HOLD_EACH 0
  !insertmacro HOLD_GIVE_UP_DENIED
  ${If} $HoldRunning > 0
  ${AndIfNot} ${Silent}
  ${AndIf} $PassiveMode != 1
    nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
    Pop $AppRunningPrompt
    ${If} ${Cmd} `MessageBox MB_OKCANCEL "$AppRunningPrompt" IDCANCEL`
      nsis_tauri_utils::StrReplace "$(appRunning)" "{{product_name}}" "${PRODUCTNAME}"
      Pop $AppRunningMessage
      Abort "$AppRunningMessage"
    ${EndIf}
  ${EndIf}
!macroend

; Ends Hold, then waits 10 s at most until hold.exe can be written: another program may have it
; open, which keeps its file and its life. A Hold that comes up meanwhile is ended too.
!macro HOLD_CLOSE nothing
  ${If} ${FileExists} "$INSTDIR\hold.exe"
    SetFileAttributes "$INSTDIR\hold.exe" NORMAL
    StrCpy $HoldMcpTry 0
    ${Do}
      !insertmacro HOLD_EACH 1
      !insertmacro HOLD_GIVE_UP_DENIED
      ClearErrors
      FileOpen $HoldValue "$INSTDIR\hold.exe" a
      ${IfNot} ${Errors}
        FileClose $HoldValue
        ${ExitDo}
      ${EndIf}
      ${If} $HoldMcpTry >= 40
        !insertmacro HOLD_GIVE_UP "hold.exe est retenu par un autre programme. ${nothing} Fermez ce programme, puis recommencez."
      ${EndIf}
      Sleep 250
      IntOp $HoldMcpTry $HoldMcpTry + 1
    ${Loop}
  ${EndIf}
!macroend

; Takes Tauri's check out, once for the installer and the uninstaller.
!macro HOLD_NO_CHECK
  !ifndef HOLD_CHECK_IS_OUT
    !define HOLD_CHECK_IS_OUT
    !include "${TAURIDIR}\installer\no-check.nsh"
  !endif
!macroend

; Ends this account's hold-s3.exe, once Hold is closed: each one ends when its hold.exe closes the
; pipe, and keeps no data. More than once: one may have been ending.
!macro HOLD_S3_END
  StrCpy $HoldMcpTry 0
  ${Do}
    nsis_tauri_utils::KillProcessCurrentUser "hold-s3.exe"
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
  ; installation gives up. hold.exe, which may still run, is tried last; it is the first one
  ; written: if it cannot be, the old Hold is whole. The others are tried now
  ; (tools/release/installer.test.mjs compares this list with the files of the installer).
  AllowSkipFiles off
  !insertmacro HOLD_WRITABLE "LICENSE"
  !insertmacro HOLD_WRITABLE "NOTICE"
  !insertmacro HOLD_WRITABLE "THIRD-PARTY-NOTICES.txt"
  !insertmacro HOLD_WRITABLE "uninstall.exe"
  !insertmacro HOLD_ROOM
  !insertmacro HOLD_ASK
  !insertmacro HOLD_MCP_ASIDE "Rien n'a été installé."
  !insertmacro HOLD_CLOSE "Rien n'a été installé."
  ; (after Hold: a hold-s3.exe that runs cannot be written)
  !insertmacro HOLD_S3_END
  !insertmacro HOLD_WRITABLE "hold-s3.exe"
  !insertmacro HOLD_NO_CHECK
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro HOLD_MCP_FORGET
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro HOLD_ASK
  !insertmacro HOLD_MCP_ASIDE "Rien n'a été désinstallé."
  !insertmacro HOLD_CLOSE "Rien n'a été désinstallé."
  !insertmacro HOLD_S3_END
  !insertmacro HOLD_NO_CHECK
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
