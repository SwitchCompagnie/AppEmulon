Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "1.3.3"
!endif

!define APP "AppEmulon"
!define PUBLISHER "Switch Compagnie"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define ROOT ".."

Name "${APP} ${VERSION}"
OutFile "${ROOT}\dist\${APP}-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "Software\${APP}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "The AppEmulon contributors"

!define MUI_ABORTWARNING
!define MUI_ICON "${ROOT}\crates\appemulon\assets\appemulon.ico"
!define MUI_UNICON "${ROOT}\crates\appemulon\assets\appemulon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\appemulon-launcher.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ROOT}\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

LangString CLOSE_APP ${LANG_ENGLISH} "AppEmulon is still running. Close it, then click Retry."
LangString CLOSE_APP ${LANG_FRENCH} "AppEmulon est toujours ouvert. Fermez-le puis cliquez sur Recommencer."

Function WaitForFile
  Exch $0
  Push $1
  Push $2
  StrCpy $1 0
  try:
    IfFileExists "$0" 0 free
    ClearErrors
    FileOpen $2 "$0" a
    IfErrors busy
    FileClose $2
    Goto free
  busy:
    IntOp $1 $1 + 1
    IntCmp $1 40 ask
    Sleep 250
    Goto try
  ask:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CLOSE_APP)" IDRETRY again
    Abort
  again:
    StrCpy $1 0
    Goto try
  free:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Section "${APP}" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  Push "$INSTDIR\appemulon-launcher.exe"
  Call WaitForFile
  Push "$INSTDIR\appemulon.exe"
  Call WaitForFile
  File "${ROOT}\target\release\appemulon.exe"
  File "${ROOT}\target\release\appemulon-launcher.exe"
  File "/oname=README.md" "${ROOT}\README.md"
  File "/oname=GAMES.md" "${ROOT}\GAMES.md"
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  SetOutPath "$INSTDIR\licenses"
  File "/oname=Unicorn-COPYING.txt" "${ROOT}\third_party\unicorn-engine-sys\COPYING"
  File "/oname=OFL-Inter.txt" "${ROOT}\crates\appemulon\assets\OFL-Inter.txt"
  File "/oname=OFL-Orbitron.txt" "${ROOT}\crates\appemulon\assets\OFL-Orbitron.txt"
  File "/oname=OFL-SpaceMono.txt" "${ROOT}\crates\appemulon\assets\OFL-SpaceMono.txt"
  SetOutPath "$INSTDIR"

  CreateDirectory "$SMPROGRAMS\${APP}"
  CreateShortcut "$SMPROGRAMS\${APP}\${APP}.lnk" "$INSTDIR\appemulon-launcher.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\Uninstall ${APP}.lnk" "$INSTDIR\Uninstall.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\appemulon-launcher.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/SwitchCompagnie/AppEmulon"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Desktop shortcut" SecDesktop
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\appemulon-launcher.exe"
SectionEnd

LangString DESC_MAIN ${LANG_ENGLISH} "The AppEmulon launcher and emulator."
LangString DESC_MAIN ${LANG_FRENCH} "Le launcher et l'emulateur AppEmulon."
LangString DESC_DESKTOP ${LANG_ENGLISH} "Put an AppEmulon shortcut on the desktop."
LangString DESC_DESKTOP ${LANG_FRENCH} "Ajoute un raccourci AppEmulon sur le bureau."

Function .onInit
  IfSilent 0 done
  ReadRegStr $0 HKCU "Software\${APP}" "InstallDir"
  StrCmp $0 "" done
  IfFileExists "$DESKTOP\${APP}.lnk" done
  SectionSetFlags ${SecDesktop} 0
  done:
FunctionEnd

Function .onInstSuccess
  IfSilent 0 +2
  Exec '"$INSTDIR\appemulon-launcher.exe"'
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_MAIN)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_DESKTOP)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$INSTDIR\appemulon.exe"
  Delete "$INSTDIR\appemulon-launcher.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\GAMES.md"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\licenses\Unicorn-COPYING.txt"
  Delete "$INSTDIR\licenses\OFL-Inter.txt"
  Delete "$INSTDIR\licenses\OFL-Orbitron.txt"
  Delete "$INSTDIR\licenses\OFL-SpaceMono.txt"
  RMDir "$INSTDIR\licenses"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}\${APP}.lnk"
  Delete "$SMPROGRAMS\${APP}\Uninstall ${APP}.lnk"
  RMDir "$SMPROGRAMS\${APP}"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\${APP}"
SectionEnd
