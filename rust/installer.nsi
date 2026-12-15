Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WordFunc.nsh"
!insertmacro VersionCompare
; This is the appId-derived identifier in all original Windows builds.
!define GUID "84f533c5-0ea7-5053-b9c8-1d7a8b528103"
!ifdef QA_ID
  !define BASE "Software\InkdownUpgradeTests\${QA_ID}"
  OutFile "..\release\Inkdown-${VERSION}\qa-${QA_ID}.exe"
!else
  !define BASE "Software"
  OutFile "..\release\Inkdown-${VERSION}\Inkdown-Setup-${VERSION}.exe"
!endif
!define KEY "${BASE}\${GUID}"
!define UNKEY "${BASE}\Microsoft\Windows\CurrentVersion\Uninstall\${GUID}"
!define CLASSES "${BASE}\Classes"
!define APP "Inkdown.exe"
!define REMOVE "Uninstall Inkdown.exe"
!define TYPE "Inkdown.Markdown"
!define MUI_ICON "..\build\icon.ico"
!define MUI_UNICON "..\build\icon.ico"
Name "Inkdown"
BrandingText "Inkdown  ${VERSION}"
InstallDir "$LOCALAPPDATA\Programs\Inkdown"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Inkdown"
VIAddVersionKey "FileDescription" "Inkdown Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Inkdown contributors"
Var previous
Var isolated
Var forceRun
Var machine
Var newApp
Var newUninstall
Var backupApp
Var backupUninstall
!define MUI_PAGE_CUSTOMFUNCTION_PRE chooseDirectory
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION launch
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Function chooseDirectory
  ; A recognized installation must not leave existing shortcuts pointing at a second copy.
  StrCmp $previous "" +2
  Abort
FunctionEnd
Function launch
  StrCmp $isolated "yes" done
  StrCmp $machine "yes" done
  Exec '"$INSTDIR\${APP}"'
done:
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Inkdown requires Windows x64." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext current
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ISOLATED" $R1
  ${IfNot} ${Errors}
    StrCpy $isolated "yes"
    Return
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "--force-run" $R1
  ${IfNot} ${Errors}
    StrCpy $forceRun "yes"
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/allusers" $R1
  IfErrors userInstall allInstall
userInstall:
  ReadRegStr $previous HKCU "${KEY}" "InstallLocation"
  StrCmp $previous "" 0 known
  ReadRegStr $previous HKLM "${KEY}" "InstallLocation"
  StrCmp $previous "" fresh
allInstall:
  ; Never use a user-writable registry path for a machine-wide upgrade.
  ReadRegStr $previous HKLM "${KEY}" "InstallLocation"
  StrCmp $previous "" failure
  UserInfo::GetAccountType
  Pop $0
  StrCmp $0 "Admin" elevated
  ClearErrors
  ExecShell "runas" "$EXEPATH" "/allusers --updated"
  IfErrors failure
  Quit
elevated:
  SetShellVarContext all
  StrCpy $machine "yes"
known:
  StrCpy $INSTDIR "$previous"
  ReadRegStr $0 SHCTX "${UNKEY}" "DisplayVersion"
  StrCmp $0 "" fresh
  ${VersionCompare} $0 "${VERSION}" $1
  StrCmp $1 1 failure
fresh:
  Return
failure:
  MessageBox MB_ICONSTOP "无法升级现有安装，请确认权限及版本。不会覆盖较新的版本。" /SD IDOK
  Abort
FunctionEnd

!macro associate EXT
  ; Never override an existing per-user default or Windows UserChoice.
  WriteRegNone SHCTX "${CLASSES}\.${EXT}\OpenWithProgids" "${TYPE}"
  !if "${EXT}" != "txt"
    ReadRegStr $0 SHCTX "${CLASSES}\.${EXT}" ""
    StrCmp $0 "" 0 +4
    ReadRegStr $0 HKCR ".${EXT}" ""
    StrCmp $0 "" 0 +2
    WriteRegStr SHCTX "${CLASSES}\.${EXT}" "" "${TYPE}"
  !endif
!macroend
!macro refreshOldClass PROG
  ReadRegStr $0 SHCTX "${CLASSES}\${PROG}\shell\open\command" ""
  StrCmp $0 '$INSTDIR\${APP} "%1"' +2
  StrCmp $0 '"$INSTDIR\${APP}" "%1"' 0 +3
  WriteRegStr SHCTX "${CLASSES}\${PROG}\shell\open\command" "" '"$INSTDIR\${APP}" "%1"'
  WriteRegStr SHCTX "${CLASSES}\${PROG}\DefaultIcon" "" '"$INSTDIR\${APP}",0'
!macroend

Section "Inkdown"
  ${GetRoot} "$INSTDIR" $0
  StrCmp "$0\" "$INSTDIR" conflict
  StrCmp "$0" "$INSTDIR" conflict
  StrCmp $isolated "yes" isolated
  StrCmp $previous "" checkFresh
  IfFileExists "$INSTDIR\${APP}" checkRegistered stage
checkRegistered:
  IfFileExists "$INSTDIR\${REMOVE}" waitForExit conflict
isolated:
  ; QA runs the exact replacement code against an isolated copy of 1.x.
  IfFileExists "$INSTDIR\${APP}" 0 checkFresh
  IfFileExists "$INSTDIR\resources\app.asar" waitForExit conflict
checkFresh:
  IfFileExists "$INSTDIR\${APP}" conflict
  IfFileExists "$INSTDIR\${REMOVE}" conflict stage
conflict:
  MessageBox MB_ICONSTOP "目标目录中有其他程序，请选择独立目录。" /SD IDOK
  Abort
waitForExit:
  StrCpy $1 0
retry:
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${APP}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r2'
  StrCmp $2 -1 busy
  System::Call 'kernel32::CloseHandle(p r2)'
  Goto stage
busy:
  Sleep 250
  IntOp $1 $1 + 1
  IntCmp $1 40 ask retry ask
ask:
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "请先保存并退出所有 Inkdown 窗口，然后点重试。" /SD IDCANCEL IDRETRY waitForExit
  Abort
stage:
  SetOutPath "$INSTDIR"
  ; Keep old binaries until both new files have been written on the same volume.
  ClearErrors
  GetTempFileName $newApp "$INSTDIR"
  GetTempFileName $newUninstall "$INSTDIR"
  GetTempFileName $backupApp "$INSTDIR"
  GetTempFileName $backupUninstall "$INSTDIR"
  IfErrors failed
  Delete "$backupApp"
  Delete "$backupUninstall"
  File "/oname=$newApp" "dist\Inkdown.exe"
  WriteUninstaller "$newUninstall"
  IfErrors failed
  IfFileExists "$INSTDIR\${APP}" 0 +2
  Rename "$INSTDIR\${APP}" "$backupApp"
  IfErrors failed
  IfFileExists "$INSTDIR\${REMOVE}" 0 +2
  Rename "$INSTDIR\${REMOVE}" "$backupUninstall"
  IfErrors restore
  Rename "$newApp" "$INSTDIR\${APP}"
  IfErrors restore
  Rename "$newUninstall" "$INSTDIR\${REMOVE}"
  IfErrors revertApp
  Delete "$backupApp"
  Delete "$backupUninstall"
  StrCmp $isolated "yes" done
  WriteRegStr SHCTX "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${KEY}" "ShortcutName" "Inkdown"
  WriteRegStr SHCTX "${KEY}" "KeepShortcuts" "true"
  WriteRegStr SHCTX "${UNKEY}" "DisplayName" "Inkdown ${VERSION}"
  WriteRegStr SHCTX "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNKEY}" "Publisher" "Inkdown"
  WriteRegStr SHCTX "${UNKEY}" "DisplayIcon" "$INSTDIR\${APP},0"
  WriteRegStr SHCTX "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${UNKEY}" "UninstallString" '"$INSTDIR\${REMOVE}"'
  WriteRegStr SHCTX "${UNKEY}" "QuietUninstallString" '"$INSTDIR\${REMOVE}" /S'
  WriteRegDWORD SHCTX "${UNKEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNKEY}" "NoRepair" 1
  DeleteRegValue SHCTX "${UNKEY}" "EstimatedSize"
  WriteRegStr SHCTX "${CLASSES}\${TYPE}" "" "Inkdown Markdown"
  WriteRegStr SHCTX "${CLASSES}\${TYPE}\DefaultIcon" "" '"$INSTDIR\${APP}",0'
  WriteRegStr SHCTX "${CLASSES}\${TYPE}\shell\open\command" "" '"$INSTDIR\${APP}" "%1"'
  WriteRegStr SHCTX "${CLASSES}\Applications\${APP}\shell\open\command" "" '"$INSTDIR\${APP}" "%1"'
  !insertmacro refreshOldClass "Markdown Document"
  !insertmacro refreshOldClass "Text Document"
  !insertmacro associate "md"
  !insertmacro associate "markdown"
  !insertmacro associate "mdown"
  !insertmacro associate "mkd"
  !insertmacro associate "mkdn"
  !insertmacro associate "mdx"
  !insertmacro associate "txt"
  !ifndef QA_ID
    StrCmp $previous "" 0 +3
    CreateShortcut "$SMPROGRAMS\Inkdown.lnk" "$INSTDIR\${APP}"
    CreateShortcut "$DESKTOP\Inkdown.lnk" "$INSTDIR\${APP}"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
    IfSilent 0 done
    StrCmp $forceRun "yes" 0 done
    Call launch
  !endif
  Goto done
revertApp:
  Delete "$INSTDIR\${APP}"
restore:
  IfFileExists "$backupUninstall" 0 +2
  Rename "$backupUninstall" "$INSTDIR\${REMOVE}"
  IfFileExists "$backupApp" 0 +2
  Rename "$backupApp" "$INSTDIR\${APP}"
failed:
  Delete "$newApp"
  Delete "$newUninstall"
  MessageBox MB_ICONSTOP "替换程序失败，请检查空间和目录权限。" /SD IDOK
  Abort
done:
SectionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext current
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  StrCmp "$0" "$INSTDIR" done
  ReadRegStr $0 HKLM "${KEY}" "InstallLocation"
  StrCmp "$0" "$INSTDIR" 0 reject
  UserInfo::GetAccountType
  Pop $0
  StrCmp $0 "Admin" elevated
  ReadRegStr $0 HKLM "${KEY}" "InstallLocation"
  ExecShell "runas" "$0\${REMOVE}"
  Quit
elevated:
  SetShellVarContext all
done:
  Return
reject:
  Abort
FunctionEnd

!macro unassociate EXT
  DeleteRegValue SHCTX "${CLASSES}\.${EXT}\OpenWithProgids" "${TYPE}"
  ReadRegStr $0 SHCTX "${CLASSES}\.${EXT}" ""
  StrCmp $0 "${TYPE}" 0 +2
  DeleteRegValue SHCTX "${CLASSES}\.${EXT}" ""
!macroend
!macro removeCommand PROG
  ReadRegStr $0 SHCTX "${CLASSES}\${PROG}\shell\open\command" ""
  StrCmp $0 '"$INSTDIR\${APP}" "%1"' 0 +2
  DeleteRegValue SHCTX "${CLASSES}\${PROG}\shell\open\command" ""
  ReadRegStr $0 SHCTX "${CLASSES}\${PROG}\DefaultIcon" ""
  StrCmp $0 '"$INSTDIR\${APP}",0' 0 +2
  DeleteRegValue SHCTX "${CLASSES}\${PROG}\DefaultIcon" ""
!macroend
Section "Uninstall"
  ClearErrors
  Delete "$INSTDIR\${APP}"
  IfErrors inuse
  !insertmacro unassociate "md"
  !insertmacro unassociate "markdown"
  !insertmacro unassociate "mdown"
  !insertmacro unassociate "mkd"
  !insertmacro unassociate "mkdn"
  !insertmacro unassociate "mdx"
  !insertmacro unassociate "txt"
  !insertmacro removeCommand "Markdown Document"
  !insertmacro removeCommand "Text Document"
  !insertmacro removeCommand "Applications\${APP}"
  DeleteRegKey SHCTX "${CLASSES}\${TYPE}"
  DeleteRegKey SHCTX "${UNKEY}"
  DeleteRegKey SHCTX "${KEY}"
  !ifndef QA_ID
    Delete "$SMPROGRAMS\Inkdown.lnk"
    Delete "$DESKTOP\Inkdown.lnk"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  !endif
  Delete "$INSTDIR\${REMOVE}"
  RMDir "$INSTDIR"
  Goto done
inuse:
  MessageBox MB_ICONSTOP "请先退出 Inkdown 的所有窗口，再运行卸载。" /SD IDOK
  Abort
done:
SectionEnd
