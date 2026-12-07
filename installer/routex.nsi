; RouteX installer (NSIS, Modern UI 2).
; Build from the repository root:
;   makensis /DVERSION=0.3.0 installer\routex.nsi
; Expects target\release\routex.exe and dist\bin\ (sing-box files).
;
; Upgrades in place: the folder of an earlier RouteX (or SmartRoute) install is reused, and the
; old Apps & Features entries and shortcuts are removed, so only one RouteX remains.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!define APPNAME "RouteX"
!define UNINSTROOT "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define UNINSTKEY "${UNINSTROOT}\RouteX"

Name "${APPNAME}"
OutFile "..\dist\RouteX_${VERSION}_x64-setup.exe"
InstallDir "$PROGRAMFILES64\RouteX"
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
!define MUI_WELCOMEPAGE_TEXT "RouteX sends Iranian destinations directly and everything else through your proxy.$\r$\n$\r$\nIf RouteX is installed, it is updated in place: setup closes it, and your servers, rules and settings are kept."
!define MUI_FINISHPAGE_RUN "$INSTDIR\routex.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start RouteX"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Reads the folder of an earlier install into $0 ("" when there is none). Older builds stored it
; quoted, in the 64-bit or the 32-bit registry view, under RouteX or SmartRoute.
!macro FindPreviousInstall
  StrCpy $0 ""
  ReadRegStr $0 HKLM "Software\RouteX" "InstallDir"
  StrCmp $0 "" 0 +2
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  StrCmp $0 "" 0 +2
    ReadRegStr $0 HKLM "${UNINSTROOT}\SmartRoute" "InstallLocation"
  StrCmp $0 "" 0 +5
    SetRegView 32
    ReadRegStr $0 HKLM "Software\RouteX" "InstallDir"
    StrCmp $0 "" 0 +2
      ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  SetRegView 64
  StrCpy $1 $0 1
  StrCmp $1 '"' 0 +2
    StrCpy $0 $0 -1 1
!macroend

Function .onInit
  SetRegView 64
  SetShellVarContext all
  ; Keep a folder given with /D=; otherwise reuse the folder of the earlier install.
  StrCmp $INSTDIR "$PROGRAMFILES64\RouteX" 0 done
  !insertmacro FindPreviousInstall
  StrCmp $0 "" done
  StrCpy $INSTDIR $0
  done:
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

; Removes entries and shortcuts left by earlier RouteX and SmartRoute builds.
!macro RemoveLegacy
  DeleteRegKey HKLM "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKCU "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKLM "Software\SmartRoute"
  DeleteRegKey HKCU "Software\SmartRoute"
  SetRegView 32
  DeleteRegKey HKLM "${UNINSTKEY}"
  DeleteRegKey HKLM "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKLM "Software\RouteX"
  SetRegView 64

  SetShellVarContext current
  Delete "$SMPROGRAMS\RouteX\RouteX.lnk"
  Delete "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk"
  RMDir "$SMPROGRAMS\RouteX"
  Delete "$SMPROGRAMS\RouteX.lnk"
  Delete "$SMPROGRAMS\SmartRoute.lnk"
  Delete "$DESKTOP\RouteX.lnk"
  Delete "$DESKTOP\SmartRoute.lnk"
  SetShellVarContext all
  Delete "$SMPROGRAMS\RouteX\RouteX.lnk"
  Delete "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk"
  RMDir "$SMPROGRAMS\RouteX"
  Delete "$SMPROGRAMS\SmartRoute.lnk"
  Delete "$DESKTOP\SmartRoute.lnk"

  ; Files only the Tauri builds used.
  Delete "$INSTDIR\smartroute.exe"
  Delete "$INSTDIR\bin\.gitkeep"
!macroend

Section "RouteX" SecMain
  ; A running copy holds routex.exe open. Its next start restores the network if it was connected.
  nsExec::Exec 'taskkill /IM routex.exe /F'
  Sleep 800

  !insertmacro RemoveLegacy

  SetOutPath "$INSTDIR"
  File "..\target\release\routex.exe"
  SetOutPath "$INSTDIR\bin"
  File /r "..\dist\bin\*.*"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\RouteX" "InstallDir" "$INSTDIR"

  CreateShortcut "$SMPROGRAMS\RouteX.lnk" "$INSTDIR\routex.exe" "" "$INSTDIR\routex.exe" 0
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
  Sleep 800
  Delete "$INSTDIR\routex.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\RouteX.lnk"
  Delete "$DESKTOP\RouteX.lnk"
  !insertmacro RemoveLegacy
  DeleteRegKey HKLM "${UNINSTKEY}"
  DeleteRegKey HKLM "Software\RouteX"
SectionEnd
