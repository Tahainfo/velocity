<#
.SYNOPSIS
  Download yt-dlp and FFmpeg for bundling, verifying published SHA-256 sums.
.DESCRIPTION
  yt-dlp:  official GitHub release + its SHA2-256SUMS file.
  FFmpeg:  the LGPL Windows build from BtbN/FFmpeg-Builds, verified against
           its checksums.sha256.
  Files are renamed with the Rust target triple as Tauri requires.
  Aborts on any checksum mismatch.
#>
param(
  [Parameter(Mandatory)] [string] $Dest,
  [string] $Triple = "x86_64-pc-windows-msvc"
)
$ErrorActionPreference = "Stop"
# busy servers answer 429 or 503 now and then
$PSDefaultParameterValues["Invoke-WebRequest:MaximumRetryCount"] = 6
$PSDefaultParameterValues["Invoke-WebRequest:RetryIntervalSec"] = 15
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
$tmp = New-Item -ItemType Directory -Force -Path (Join-Path $env:RUNNER_TEMP "velocity-sidecars")

# Sums are downloaded to a file: .Content is byte[] for application/octet-stream.
function Assert-Sha($file, $sumsUrl, $name) {
  $sums = Join-Path $tmp "$name.sums"
  Invoke-WebRequest $sumsUrl -OutFile $sums
  $line = Get-Content $sums | Where-Object { ($_.Trim() -split '\s+')[1] -eq $name } | Select-Object -First 1
  if (-not $line) { throw "no checksum listed for $name" }
  $expected = ($line -split '\s+')[0].ToLower()
  $actual = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
  if ($expected -ne $actual) { throw "checksum mismatch for $name`n expected $expected`n actual   $actual" }
  Write-Host "verified $name $actual"
}

# --- yt-dlp ---
$yt = Join-Path $tmp "yt-dlp.exe"
Invoke-WebRequest "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile $yt
Assert-Sha $yt "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS" "yt-dlp.exe"
Copy-Item $yt (Join-Path $Dest "yt-dlp-$Triple.exe")

# --- FFmpeg (LGPL build, see THIRD_PARTY_NOTICES.md) ---
$zipName = "ffmpeg-n9.1-latest-win64-lgpl-9.1.zip"
$zip = Join-Path $tmp $zipName
Invoke-WebRequest "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/$zipName" -OutFile $zip
Assert-Sha $zip "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256" $zipName
Expand-Archive $zip -DestinationPath $tmp -Force
$bin = Get-ChildItem $tmp -Recurse -Filter ffmpeg.exe | Select-Object -First 1
Copy-Item $bin.FullName (Join-Path $Dest "ffmpeg-$Triple.exe")
Copy-Item (Join-Path $bin.DirectoryName "ffprobe.exe") (Join-Path $Dest "ffprobe-$Triple.exe")

# --- license texts shipped next to the programs ---
$lic = New-Item -ItemType Directory -Force -Path (Join-Path $Dest "licenses")
$ffLic = Get-ChildItem $tmp -Recurse -Filter LICENSE.txt | Select-Object -First 1
if (-not $ffLic) { throw "FFmpeg LICENSE.txt not found in $zipName" }
Copy-Item $ffLic.FullName (Join-Path $lic "FFMPEG-LICENSE.txt")
Invoke-WebRequest "https://raw.githubusercontent.com/yt-dlp/yt-dlp/master/THIRD_PARTY_LICENSES.txt" -OutFile (Join-Path $lic "YT-DLP-THIRD-PARTY-LICENSES.txt")
Write-Host "sidecars ready in $Dest"
