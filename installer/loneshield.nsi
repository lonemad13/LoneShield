; LoneShield Windows Installer (NSIS Modern UI 2)
; Usage: makensis /DVERSION=1.0.0 /DVI_VERSION=1.0.0 installer\loneshield.nsi

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "1.0.0"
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
  ; Stop running LoneShield first so it cannot recreate session/firewall markers during cleanup.
  nsExec::Exec '"$SYSDIR\taskkill.exe" /IM loneshield.exe /F'
  Pop $0
  Sleep 400
  ; Clean up any active tunnel / firewall / WinINET proxy state before replacing binaries.
  ${If} ${FileExists} "$INSTDIR\loneshield.exe"
    nsExec::ExecToLog '"$INSTDIR\loneshield.exe" --cleanup-network'
    Pop $0
  ${EndIf}
  ; Only kill sing-box running from our own install directory (never touch unrelated sing-box instances).
  ; Pass $INSTDIR via environment variable so quotes/apostrophes/special chars cannot inject PowerShell.
  System::Call 'Kernel32::SetEnvironmentVariableW(w "LONESHIELD_INSTDIR", w "$INSTDIR")'
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$dir = (Join-Path $env:LONESHIELD_INSTDIR 'bin') + '\'; Get-CimInstance Win32_Process -Filter \"Name='sing-box.exe'\" | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"`
  Pop $0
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
  ; CRITICAL: Stop running UI first, then restore Kill Switch firewall defaults, LAN rules, TUN routes, and WinINET proxy!
  nsExec::Exec '"$SYSDIR\taskkill.exe" /IM loneshield.exe /F'
  Pop $0
  Sleep 400
  ${If} ${FileExists} "$INSTDIR\loneshield.exe"
    nsExec::ExecToLog '"$INSTDIR\loneshield.exe" --cleanup-network'
    Pop $0
  ${EndIf}
  System::Call 'Kernel32::SetEnvironmentVariableW(w "LONESHIELD_INSTDIR", w "$INSTDIR")'
  ; Split into 3 short PowerShell calls (<450 chars each) to stay well within NSIS 1024-char string limit.
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$d=(Join-Path $env:LONESHIELD_INSTDIR 'bin')+'\'; Get-CimInstance Win32_Process -Filter \"Name='sing-box.exe'\" | Where-Object {$_.ExecutablePath -and $_.ExecutablePath.StartsWith($d,[System.StringComparison]::OrdinalIgnoreCase)} | ForEach-Object {Stop-Process -Id $_.ProcessId -Force -EA 0}"`
  Pop $0
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$legacy=[bool](Get-NetFirewallRule -DisplayName 'LoneShield-KillSwitch*' -EA 0); $fs=@(Join-Path $env:APPDATA 'LoneShield\runtime\killswitch.json'); $pd=Join-Path $env:ProgramData 'LoneShield\users'; if(Test-Path -LiteralPath $pd){$fs+=(Get-ChildItem -LiteralPath $pd -Dir -EA 0|%{Join-Path $_.FullName 'runtime\killswitch.json'})}; foreach($f in $fs){if(Test-Path -LiteralPath $f){if((Get-Content -Raw -LiteralPath $f -EA 0) -match 'profiles'){$legacy=$true}; Remove-Item -Force -LiteralPath $f -EA 0}}; if($legacy){Set-NetFirewallProfile -Profile Domain,Private,Public -DefaultOutboundAction Allow -EA 0}"`
  Pop $0
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "Get-NetFirewallRule -DisplayName 'LoneShield-*' -EA 0 | Remove-NetFirewallRule -EA 0"`
  Pop $0
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN LoneShield-Autostart /F'
  Pop $0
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
