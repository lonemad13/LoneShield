<#
.SYNOPSIS
    Downloads the pinned sing-box Windows amd64 binary into dist/bin for packaging.
#>
param(
    [string]$Version = "1.14.8",
    [string]$Dest = "dist/bin"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$tmp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$zip = Join-Path $tmp "sing-box-$Version-windows-amd64.zip"
$extract = Join-Path $tmp "sing-box-extract-$Version"
$url = "https://github.com/SagerNet/sing-box/releases/download/v$Version/sing-box-$Version-windows-amd64.zip"

Write-Host "Fetching sing-box v$Version from $url ..."
$wc = New-Object System.Net.WebClient
$wc.Headers.Add("User-Agent", "LoneShield-Build/1.0")
$wc.DownloadFile($url, $zip)

if (Test-Path $extract) {
    Remove-Item -Recurse -Force $extract
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::ExtractToDirectory($zip, $extract)

$folder = Get-ChildItem -Path $extract -Directory | Select-Object -First 1
if (-not $folder) {
    throw "Unexpected sing-box archive layout."
}

New-Item -ItemType Directory -Force -Path $Dest | Out-Null
Copy-Item -Path (Join-Path $folder.FullName "*") -Destination $Dest -Force

Remove-Item -Force $zip -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $extract -ErrorAction SilentlyContinue

& (Join-Path $Dest "sing-box.exe") version
