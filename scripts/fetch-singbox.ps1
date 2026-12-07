# Downloads the pinned sing-box release into dist/bin, which the installer packs beside loneshield.exe.
param([string]$Version = "1.14.8", [string]$Dest = "dist/bin")
$ErrorActionPreference = "Stop"
$tmp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$zip = Join-Path $tmp "sing-box.zip"
$extract = Join-Path $tmp "sing-box-extract"
$url = "https://github.com/SagerNet/sing-box/releases/download/v$Version/sing-box-$Version-windows-amd64.zip"
Invoke-WebRequest -Uri $url -OutFile $zip
if (Test-Path $extract) { Remove-Item $extract -Recurse -Force }
Expand-Archive -Path $zip -DestinationPath $extract -Force
$dir = Get-ChildItem $extract -Directory | Select-Object -First 1
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
Copy-Item -Path (Join-Path $dir.FullName "*") -Destination $Dest -Force
& (Join-Path $Dest "sing-box.exe") version
