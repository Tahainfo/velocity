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
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
$tmp = New-Item -ItemType Directory -Force -Path (Join-Path $env:RUNNER_TEMP "velocity-sidecars")

function Assert-Sha($file, $sumsText, $name) {
  $line = ($sumsText -split "`n") | Where-Object { $_ -match [regex]::Escape($name) } | Select-Object -First 1
  if (-not $line) { throw "no checksum listed for $name" }
  $expected = ($line -split '\s+')[0].ToLower()
  $actual = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
  if ($expected -ne $actual) { throw "checksum mismatch for $name`n expected $expected`n actual   $actual" }
  Write-Host "verified $name $actual"
}

# --- yt-dlp ---
$yt = Join-Path $tmp "yt-dlp.exe"
Invoke-WebRequest "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile $yt
$ytSums = (Invoke-WebRequest "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS").Content
Assert-Sha $yt $ytSums "yt-dlp.exe"
Copy-Item $yt (Join-Path $Dest "yt-dlp-$Triple.exe")

# --- FFmpeg (LGPL build, see README licensing notes) ---
$zipName = "ffmpeg-master-latest-win64-lgpl.zip"
$zip = Join-Path $tmp $zipName
Invoke-WebRequest "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/$zipName" -OutFile $zip
$ffSums = (Invoke-WebRequest "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256").Content
Assert-Sha $zip $ffSums $zipName
Expand-Archive $zip -DestinationPath $tmp -Force
$bin = Get-ChildItem $tmp -Recurse -Filter ffmpeg.exe | Select-Object -First 1
Copy-Item $bin.FullName (Join-Path $Dest "ffmpeg-$Triple.exe")
Copy-Item (Join-Path $bin.DirectoryName "ffprobe.exe") (Join-Path $Dest "ffprobe-$Triple.exe")
Write-Host "sidecars ready in $Dest"
