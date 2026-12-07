; LoneShield installer (NSIS, Modern UI 2).
; Build from the repository root:
;   makensis /DVERSION=1.1.0 installer\loneshield.nsi
; Expects target\release\loneshield.exe and dist\bin\ (sing-box files).
;
; Upgrades in place: the folder of an earlier LoneShield (or SmartRoute) install is reused, and the
; old Apps & Features entries and shortcuts are removed, so only one LoneShield remains.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "1.1.0"
!endif
!define APPNAME "LoneShield"
!define UNINSTROOT "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define UNINSTKEY "${UNINSTROOT}\LoneShield"

Name "${APPNAME}"
OutFile "..\dist\LoneShield_${VERSION}_x64-setup.exe"
InstallDir "$PROGRAMFILES64\LoneShield"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
BrandingText "LoneShield ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "LoneShield"
VIAddVersionKey "FileDescription" "LoneShield installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "LoneShield contributors"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to LoneShield ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "LoneShield sends Iranian destinations directly and everything else through your proxy.$\r$\n$\r$\nIf LoneShield is installed, it is updated in place: setup closes it, and your servers, rules and settings are kept."
!define MUI_FINISHPAGE_RUN "$INSTDIR\loneshield.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start LoneShield"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Reads the folder of an earlier install into $0 ("" when there is none). Older builds stored it
; quoted, in the 64-bit or the 32-bit registry view, under LoneShield, RouteX or SmartRoute.
!macro FindPreviousInstall
  StrCpy $0 ""
  ReadRegStr $0 HKLM "Software\LoneShield" "InstallDir"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "Software\RouteX" "InstallDir"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "${UNINSTROOT}\RouteX" "InstallLocation"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "${UNINSTROOT}\SmartRoute" "InstallLocation"
  StrCmp $0 "" 0 found
  SetRegView 32
  ReadRegStr $0 HKLM "Software\LoneShield" "InstallDir"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "Software\RouteX" "InstallDir"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "${UNINSTROOT}\RouteX" "InstallLocation"
  StrCmp $0 "" 0 found
  ReadRegStr $0 HKLM "${UNINSTROOT}\SmartRoute" "InstallLocation"
  found:
  SetRegView 64
  StrCpy $1 $0 1
  StrCmp $1 '"' 0 +2
    StrCpy $0 $0 -1 1
!macroend

Function .onInit
  SetRegView 64
  SetShellVarContext all
  ; Keep a folder given with /D=; otherwise reuse the folder of the earlier install.
  StrCmp $INSTDIR "$PROGRAMFILES64\LoneShield" 0 done
  !insertmacro FindPreviousInstall
  StrCmp $0 "" done
  StrCpy $INSTDIR $0
  done:
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

; Removes entries and shortcuts left by earlier LoneShield, RouteX and SmartRoute builds.
!macro RemoveLegacy
  DeleteRegKey HKLM "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKLM "${UNINSTROOT}\RouteX"
  DeleteRegKey HKCU "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKCU "${UNINSTROOT}\RouteX"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKLM "Software\SmartRoute"
  DeleteRegKey HKLM "Software\RouteX"
  DeleteRegKey HKCU "Software\SmartRoute"
  DeleteRegKey HKCU "Software\RouteX"
  SetRegView 32
  DeleteRegKey HKLM "${UNINSTKEY}"
  DeleteRegKey HKLM "${UNINSTROOT}\SmartRoute"
  DeleteRegKey HKLM "${UNINSTROOT}\RouteX"
  DeleteRegKey HKLM "Software\LoneShield"
  DeleteRegKey HKLM "Software\RouteX"
  SetRegView 64

  SetShellVarContext current
  Delete "$SMPROGRAMS\LoneShield\LoneShield.lnk"
  Delete "$SMPROGRAMS\LoneShield\Uninstall LoneShield.lnk"
  RMDir "$SMPROGRAMS\LoneShield"
  Delete "$SMPROGRAMS\LoneShield.lnk"
  Delete "$SMPROGRAMS\SmartRoute.lnk"
  Delete "$SMPROGRAMS\RouteX\RouteX.lnk"
  Delete "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk"
  RMDir "$SMPROGRAMS\RouteX"
  Delete "$SMPROGRAMS\RouteX.lnk"
  Delete "$DESKTOP\LoneShield.lnk"
  Delete "$DESKTOP\SmartRoute.lnk"
  SetShellVarContext all
  Delete "$SMPROGRAMS\LoneShield\LoneShield.lnk"
  Delete "$SMPROGRAMS\LoneShield\Uninstall LoneShield.lnk"
  RMDir "$SMPROGRAMS\LoneShield"
  Delete "$SMPROGRAMS\SmartRoute.lnk"
  Delete "$SMPROGRAMS\RouteX\RouteX.lnk"
  Delete "$SMPROGRAMS\RouteX\Uninstall RouteX.lnk"
  RMDir "$SMPROGRAMS\RouteX"
  Delete "$SMPROGRAMS\RouteX.lnk"
  Delete "$DESKTOP\SmartRoute.lnk"

  ; Files only the Tauri builds used.
  Delete "$INSTDIR\smartroute.exe"
  Delete "$INSTDIR\bin\.gitkeep"
!macroend

Section "LoneShield" SecMain
  ; A running copy holds its executable open; it restores network state on the next launch.
  nsExec::Exec 'taskkill /IM loneshield.exe /F'
  nsExec::Exec 'taskkill /IM routex.exe /F'
  Sleep 800

  !insertmacro RemoveLegacy

  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\routex.exe"
  File "..\target\release\loneshield.exe"
  SetOutPath "$INSTDIR\bin"
  File /r "..\dist\bin\*.*"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\LoneShield" "InstallDir" "$INSTDIR"

  CreateShortcut "$SMPROGRAMS\LoneShield.lnk" "$INSTDIR\loneshield.exe" "" "$INSTDIR\loneshield.exe" 0
  CreateShortcut "$DESKTOP\LoneShield.lnk" "$INSTDIR\loneshield.exe" "" "$INSTDIR\loneshield.exe" 0

  WriteRegStr HKLM "${UNINSTKEY}" "DisplayName" "LoneShield"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINSTKEY}" "Publisher" "LoneShield"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\loneshield.exe"
  WriteRegStr HKLM "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /IM loneshield.exe /F'
  nsExec::Exec 'taskkill /IM routex.exe /F'
  nsExec::Exec 'schtasks /Delete /TN LoneShield-Autostart /F'
  nsExec::Exec 'schtasks /Delete /TN RouteX-Autostart /F'
  Sleep 800
  Delete "$INSTDIR\loneshield.exe"
  Delete "$INSTDIR\routex.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\LoneShield.lnk"
  Delete "$DESKTOP\LoneShield.lnk"
  !insertmacro RemoveLegacy
  DeleteRegKey HKLM "${UNINSTKEY}"
  DeleteRegKey HKLM "Software\LoneShield"
SectionEnd
