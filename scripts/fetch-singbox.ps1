# Downloads the pinned sing-box release and copies it into resources/bin so the installer
# bundles the core. The version must match SINGBOX_VERSION in the workflow and the docs.
param([string]$Version = "1.14.8")
$ErrorActionPreference = "Stop"
$zip = Join-Path $env:RUNNER_TEMP "sing-box.zip"
$extract = Join-Path $env:RUNNER_TEMP "sing-box-extract"
$url = "https://github.com/SagerNet/sing-box/releases/download/v$Version/sing-box-$Version-windows-amd64.zip"
Invoke-WebRequest -Uri $url -OutFile $zip
if (Test-Path $extract) { Remove-Item $extract -Recurse -Force }
Expand-Archive -Path $zip -DestinationPath $extract -Force
$dir = Get-ChildItem $extract -Directory | Select-Object -First 1
New-Item -ItemType Directory -Force -Path "src-tauri/resources/bin" | Out-Null
Copy-Item -Path (Join-Path $dir.FullName "*") -Destination "src-tauri/resources/bin" -Force
& "src-tauri/resources/bin/sing-box.exe" version
