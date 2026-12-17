<#
.SYNOPSIS
    Downloads the pinned sing-box Windows amd64 binary into dist/bin for packaging
    and verifies its SHA-256 digest before extracting.
#>
param(
    [string]$Version = "1.14.8",
    [string]$Dest = "dist/bin",
    [string]$ExpectedSha256 = ""
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$PinnedHashes = @{
    "1.14.8" = "2d92eebbfe43cba7830eabac506309a97bf7ba6b2e8ba54543dc49baf3fb84f6"
}

if ([string]::IsNullOrWhiteSpace($ExpectedSha256)) {
    if ($PinnedHashes.ContainsKey($Version)) {
        $ExpectedSha256 = $PinnedHashes[$Version]
    } else {
        throw "No pinned SHA-256 for sing-box v$Version. Pass -ExpectedSha256 explicitly."
    }
}

$tmp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$zip = Join-Path $tmp "sing-box-$Version-windows-amd64.zip"
$extract = Join-Path $tmp "sing-box-extract-$Version"
$url = "https://github.com/SagerNet/sing-box/releases/download/v$Version/sing-box-$Version-windows-amd64.zip"

Write-Host "Fetching sing-box v$Version from $url ..."
$wc = New-Object System.Net.WebClient
try {
    $wc.Headers.Add("User-Agent", "LoneShield-Build/2.0")
    $wc.DownloadFile($url, $zip)

    $actualHash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $expectedNorm = $ExpectedSha256.Trim().ToLowerInvariant()
    if ($actualHash -ne $expectedNorm) {
        throw "SHA-256 mismatch for sing-box v$Version! Expected $expectedNorm, got $actualHash"
    }
    Write-Host "Verified SHA-256: $actualHash"

    if (Test-Path $extract) {
        Remove-Item -Recurse -Force $extract
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zip, $extract)

    $folder = Get-ChildItem -Path $extract -Directory | Select-Object -First 1
    if (-not $folder) {
        throw "Unexpected sing-box archive layout."
    }

    if (Test-Path $Dest) {
        Get-ChildItem -Path $Dest -Force | Remove-Item -Recurse -Force
    } else {
        New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    }
    Copy-Item -Path (Join-Path $folder.FullName "*") -Destination $Dest -Force
} finally {
    $wc.Dispose()
    Remove-Item -Force $zip -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $extract -ErrorAction SilentlyContinue
}

& (Join-Path $Dest "sing-box.exe") version
