; LoneShield Windows Installer (NSIS Modern UI 2)
; Usage: makensis /DVERSION=2.1.1 /DVI_VERSION=2.1.1 installer\loneshield.nsi

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "2.1.1"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "${VERSION}"
!endif

!define APP_NAME "LoneShield"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LoneShield"
!define APP_REG_KEY "Software\LoneShield"

Name "${APP_NAME}"
OutFile "..\dist\LoneShield_${VERSION}_x64-setup.exe"
InstallDir "$PROGRAMFILES64\LoneShield"
InstallDirRegKey HKLM "${APP_REG_KEY}" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${VERSION}"

VIProductVersion "${VI_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} Installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${APP_NAME}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Emad Hosseini"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "sidebar.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to ${APP_NAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "LoneShield routes Iranian traffic directly and international traffic through your proxy with system-wide TUN, Gaming bypass, and local proxy modes.$\r$\n$\r$\nExisting servers, subscriptions, rules, and settings are preserved during upgrades."
!define MUI_FINISHPAGE_RUN "$INSTDIR\loneshield.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Section "Main" SecMain
  ; Gracefully clean up any active tunnel / firewall / WinINET proxy state before replacing binaries.
  IfFileExists "$INSTDIR\loneshield.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\loneshield.exe" --cleanup-network'
  nsExec::Exec 'taskkill /IM loneshield.exe /F'
  ; Only kill sing-box running from our own install directory (never touch unrelated sing-box instances).
  nsExec::Exec 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "Get-CimInstance Win32_Process -Filter \"Name=''sing-box.exe''\" | Where-Object { $_.ExecutablePath -like ''$INSTDIR\bin\*'' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"'
  Sleep 800

  SetOutPath "$INSTDIR"
  File "..\target\release\loneshield.exe"
  File "..\LICENSE"
  File "..\THIRD_PARTY_LICENSES.md"

  SetOutPath "$INSTDIR\bin"
  File /r "..\dist\bin\*.*"

  ; Restore working directory to $INSTDIR so shortcuts start in $INSTDIR (not $INSTDIR\bin).
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "${APP_REG_KEY}" "InstallDir" "$INSTDIR"

  CreateShortcut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\loneshield.exe" "" "$INSTDIR\loneshield.exe" 0
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\loneshield.exe" "" "$INSTDIR\loneshield.exe" 0

  WriteRegStr HKLM "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINST_KEY}" "Publisher" "Emad Hosseini"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\loneshield.exe"
  WriteRegStr HKLM "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ; CRITICAL: Always restore Kill Switch firewall defaults, LAN rules, TUN routes, and WinINET proxy before removing binaries!
  IfFileExists "$INSTDIR\loneshield.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\loneshield.exe" --cleanup-network'
  nsExec::Exec 'taskkill /IM loneshield.exe /F'
  nsExec::Exec 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "Get-CimInstance Win32_Process -Filter \"Name=''sing-box.exe''\" | Where-Object { $_.ExecutablePath -like ''$INSTDIR\bin\*'' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; Get-NetFirewallRule -DisplayName ''LoneShield-*'' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; if (Get-NetFirewallProfile | Where-Object { $_.DefaultOutboundAction -eq ''Block'' }) { $ks = Join-Path $env:APPDATA ''LoneShield\runtime\killswitch.json''; if (Test-Path $ks) { Set-NetFirewallProfile -Profile Domain,Private,Public -DefaultOutboundAction Allow; Remove-Item -Force $ks -ErrorAction SilentlyContinue } }"'
  nsExec::Exec 'schtasks /Delete /TN LoneShield-Autostart /F'
  Sleep 800

  Delete "$INSTDIR\loneshield.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_LICENSES.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKLM "${UNINST_KEY}"
  DeleteRegKey HKLM "${APP_REG_KEY}"
SectionEnd
