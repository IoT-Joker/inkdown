Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!define APP "Inkdown Rust Beta"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\InkdownRustBeta"
!define BIN "Inkdown-Rust.exe"
!define MUI_ICON "..\build\icon.ico"
!define MUI_UNICON "..\build\icon.ico"
Name "${APP}"
OutFile "..\release\Inkdown-Rust-${VERSION}\Inkdown-Rust-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\Inkdown Rust Beta"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
BrandingText "Inkdown  ${VERSION}"
ShowInstDetails show
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${BIN}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
Var isolated
Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ISOLATED" $R1
  ${IfNot} ${Errors}
    StrCpy $isolated "yes"
  ${EndIf}
FunctionEnd

Section "Inkdown Rust"
  SetShellVarContext current
  IfFileExists "$INSTDIR\Uninstall-Inkdown-Rust.exe" validate
  IfFileExists "$INSTDIR\${BIN}" conflict
  Goto install
validate:
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" install
conflict:
  MessageBox MB_ICONSTOP "该目录已有其他版本，请另选安装目录。" /SD IDOK
  Abort
install:
  SetOutPath "$INSTDIR"
  File "dist\${BIN}"
  StrCmp $isolated "yes" done
  WriteUninstaller "$INSTDIR\Uninstall-Inkdown-Rust.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Inkdown"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${BIN}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall-Inkdown-Rust.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${BIN}"
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${BIN}"
done:
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\${BIN}"
  IfErrors inuse
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 finish
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${KEY}"
finish:
  Delete "$INSTDIR\Uninstall-Inkdown-Rust.exe"
  RMDir "$INSTDIR"
  Goto done
inuse:
  MessageBox MB_ICONSTOP "请先退出 Inkdown Rust 的所有窗口，再运行卸载。" /SD IDOK
  Abort
done:
SectionEnd
