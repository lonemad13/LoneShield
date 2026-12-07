; RouteX installer (NSIS, Modern UI 2).
; Build from the repository root:
;   makensis /DVERSION=0.3.0 native\installer\routex.nsi
; Expects native\target\release\routex.exe and native\dist\bin\ (sing-box files).

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!define APPNAME "RouteX"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RouteX"

Name "${APPNAME}"
OutFile "..\dist\RouteX_${VERSION}_x64-setup.exe"
InstallDir "$PROGRAMFILES64\RouteX"
InstallDirRegKey HKLM "Software\RouteX" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
BrandingText "RouteX ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "RouteX"
VIAddVersionKey "FileDescription" "RouteX installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "RouteX contributors"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to RouteX ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "RouteX sends Iranian destinations directly and everything else through your proxy.$\r$\n$\r$\nIf RouteX is running, setup closes it. Your servers, rules and settings are kept."
!define MUI_FINISHPAGE_RUN "$INSTDIR\routex.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start RouteX"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "RouteX" SecMain
  ; A running copy holds routex.exe open. Its next start restores the network if it was connected.
  nsExec::Exec 'taskkill /IM routex.exe /F'
  Sleep 500

  SetOutPath "$INSTDIR"
  File "..\target\release\routex.exe"
  SetOutPath "$INSTDIR\bin"
  File /r "..\dist\bin\*.*"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\RouteX" "InstallDir" "$INSTDIR"

  CreateDirectory "$SMPROGRAMS\RouteX"
  CreateShortcut "$SMPROGRAMS\RouteX\RouteX.lnk" "$INSTDIR\routex.exe" "" "$INSTDIR\routex.exe" 0
  CreateShortcut "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\RouteX.lnk" "$INSTDIR\routex.exe" "" "$INSTDIR\routex.exe" 0

  WriteRegStr HKLM "${UNINSTKEY}" "DisplayName" "RouteX"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINSTKEY}" "Publisher" "RouteX"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\routex.exe"
  WriteRegStr HKLM "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /IM routex.exe /F'
  nsExec::Exec 'schtasks /Delete /TN RouteX-Autostart /F'
  Sleep 500
  Delete "$INSTDIR\routex.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\RouteX\RouteX.lnk"
  Delete "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk"
  RMDir "$SMPROGRAMS\RouteX"
  Delete "$DESKTOP\RouteX.lnk"
  DeleteRegKey HKLM "${UNINSTKEY}"
  DeleteRegKey HKLM "Software\RouteX"
SectionEnd
