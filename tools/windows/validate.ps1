<#
.SYNOPSIS
  VELOCITY Windows validation: prerequisites, build, tests, real downloads,
  crash recovery, Unicode paths, media extraction, installer and launch.

.DESCRIPTION
  Run from a normal (non-admin) PowerShell window:

      powershell -ExecutionPolicy Bypass -File tools\windows\validate.ps1

  Every step is recorded in validation\run-<timestamp>\ (summary.json,
  summary.md, one .log per step, transcript.log). Nothing is uploaded.

  What it does to the machine:
    * builds in .\target and .\apps\desktop (node_modules, dist, src-tauri\target)
    * starts local test servers on 127.0.0.1:18090 / 17890 (stopped at the end)
    * downloads a few public test files (GitHub, OVH speed-test file, and the
      media samples listed below) into validation\run-*\
    * with -InstallApp (default on): installs the built VELOCITY installer for
      the current user (no admin), launches it, restarts it, and leaves it open
    * with -InstallPrereqs: installs missing tools with winget (asks UAC for the
      Visual Studio Build Tools); without it, missing tools are only reported

.PARAMETER Quick
  Skip the slow parts: Tauri release build/installer, Playwright, real-internet
  benchmark and media downloads.

.PARAMETER OnlyApp
  Only install, start and restart the app, with the installer that an earlier
  run built. Takes about half a minute.
#>
param(
  [switch]$InstallPrereqs,
  [switch]$Quick,
  [switch]$OnlyApp,
  [switch]$SkipTauri,
  [switch]$SkipMedia,
  [switch]$SkipE2E,
  [switch]$SkipInternetBench,
  [bool]$InstallApp = $true,
  [string[]]$ExtraMediaUrls = @()
)

$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

# A click in a console window with QuickEdit on enters "Select" mode, which
# blocks every write to the console and so freezes this script until Esc is
# pressed. Turn QuickEdit off for this console only (restored on exit by
# Windows when the console closes; the user's default is not changed).
try {
  Add-Type -Namespace VelocityValidate -Name Con -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern System.IntPtr GetStdHandle(int h);
[DllImport("kernel32.dll")] public static extern bool GetConsoleMode(System.IntPtr h, out uint m);
[DllImport("kernel32.dll")] public static extern bool SetConsoleMode(System.IntPtr h, uint m);
'@
  $hIn = [VelocityValidate.Con]::GetStdHandle(-10); $mode = 0
  if ([VelocityValidate.Con]::GetConsoleMode($hIn, [ref]$mode)) {
    # clear ENABLE_QUICK_EDIT_MODE (0x40), keep ENABLE_EXTENDED_FLAGS (0x80)
    [void][VelocityValidate.Con]::SetConsoleMode($hIn, (($mode -band (-bnot 0x40)) -bor 0x80))
  }
} catch { }
if ($Quick) { $SkipTauri = $true; $SkipMedia = $true; $SkipE2E = $true; $SkipInternetBench = $true }

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$Out = Join-Path $Root "validation\run-$Stamp"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Start-Transcript -Path (Join-Path $Out 'transcript.log') | Out-Null

$script:Results = New-Object System.Collections.ArrayList
$script:Facts = [ordered]@{}
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TERM_COLOR = 'never'

function Save-Summary {
  $doc = [ordered]@{ started = $Stamp; root = $Root; facts = $script:Facts; steps = $script:Results }
  $doc | ConvertTo-Json -Depth 8 | Set-Content -Path (Join-Path $Out 'summary.json') -Encoding UTF8
  $md = @("# VELOCITY Windows validation $Stamp", "", "| step | status | seconds | detail |", "|---|---|---|---|")
  foreach ($r in $script:Results) { $md += "| $($r.name) | $($r.status) | $($r.seconds) | $(($r.detail -replace '\|','/' -replace "`r?`n",' ').Substring(0, [Math]::Min(220, ($r.detail -replace "`r?`n",' ').Length))) |" }
  $md | Set-Content -Path (Join-Path $Out 'summary.md') -Encoding UTF8
}

function Record([string]$Name, [string]$Status, [double]$Seconds, [string]$Detail, $Data = $null) {
  $o = [ordered]@{ name = $Name; status = $Status; seconds = [Math]::Round($Seconds, 1); detail = $Detail }
  if ($Data) { $o.data = $Data }
  [void]$script:Results.Add($o)
  $color = @{ pass = 'Green'; fail = 'Red'; skip = 'Yellow'; info = 'Cyan' }[$Status]
  Write-Host ("[{0}] {1} ({2}s) {3}" -f $Status.ToUpper(), $Name, [Math]::Round($Seconds, 1), $Detail) -ForegroundColor $color
  Save-Summary
}

function Quote([string]$a) {
  if ($a -eq '') { return '""' }
  if ($a -match '[\s"]') { return '"' + ($a -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' }
  return $a
}

function Resolve-Exe([string]$name) {
  foreach ($n in @("$name.exe", "$name.cmd", $name)) {
    $c = Get-Command $n -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { return $c.Source }
  }
  return $null
}

# Run a program, capture stdout/stderr to <Name>.log, return exit code + output.
function Invoke-Logged([string]$Name, [string]$Exe, [string[]]$ArgList, [string]$Cwd = $Root, [int]$TimeoutSec = 7200) {
  $log = Join-Path $Out "$Name.log"
  $path = Resolve-Exe $Exe
  if (-not $path) { $path = $Exe }
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = $path
  $psi.Arguments = (($ArgList | ForEach-Object { Quote $_ }) -join ' ')
  $psi.WorkingDirectory = $Cwd
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
  $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8
  try { $p = [System.Diagnostics.Process]::Start($psi) } catch { Set-Content $log "failed to start $path : $_"; return @{ Code = -1; Out = ''; Err = "$_"; Log = $log } }
  $so = $p.StandardOutput.ReadToEndAsync(); $se = $p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit($TimeoutSec * 1000)) { try { $p.Kill() } catch {}; $code = -2 } else { $code = $p.ExitCode }
  $o = $so.Result; $e = $se.Result
  Set-Content -Path $log -Value ("> $path $($psi.Arguments)`r`n$o`r`n--- stderr ---`r`n$e`r`n--- exit $code") -Encoding UTF8
  return @{ Code = $code; Out = $o; Err = $e; Log = $log }
}

function Step([string]$Name, [scriptblock]$Body) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  try {
    $r = & $Body
    if ($r -is [hashtable] -and $r.ContainsKey('status')) { Record $Name $r.status $sw.Elapsed.TotalSeconds $r.detail $r.data }
    else { Record $Name 'pass' $sw.Elapsed.TotalSeconds ("$r") }
  } catch { Record $Name 'fail' $sw.Elapsed.TotalSeconds ("$_") }
}

function Ver([string]$exe, [string]$arg = '--version') {
  $p = Resolve-Exe $exe
  if (-not $p) { return $null }
  # Windows PowerShell 5.1 wraps native stderr lines in ErrorRecords; "$_"
  # turns either kind of line back into its plain text.
  try { return ((& $p $arg 2>&1 | Select-Object -First 1 | ForEach-Object { "$_" }) -join '').Trim() } catch { return "present ($p)" }
}

function Get-Json([string]$text) {
  $line = ($text -split "`r?`n" | Where-Object { $_.Trim().StartsWith('{') } | Select-Object -Last 1)
  if (-not $line) { return $null }
  try { return $line | ConvertFrom-Json } catch { return $null }
}

# ------------------------------------------------------------------ 1. system
Step 'system-info' {
  $os = Get-CimInstance Win32_OperatingSystem
  $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
  $disk = Get-PSDrive -Name ($Root.Substring(0, 1))
  $script:Facts.os = "$($os.Caption) $($os.Version) build $($os.BuildNumber)"
  $script:Facts.cpu = "$($cpu.Name.Trim()) ($($cpu.NumberOfCores) cores / $($cpu.NumberOfLogicalProcessors) threads)"
  $script:Facts.ram_gb = [Math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
  $script:Facts.disk_free_gb = [Math]::Round($disk.Free / 1GB, 1)
  $script:Facts.root = $Root
  "$($script:Facts.os); $($script:Facts.cpu); $($script:Facts.ram_gb) GB RAM; $($script:Facts.disk_free_gb) GB free"
}

# ------------------------------------------------------------------ installed app
$Desk = Join-Path $Root 'apps\desktop'
function Test-InstalledApp {
  Step 'install-launch-restart' {
    $setup = Get-ChildItem (Join-Path $Desk 'src-tauri\target\release\bundle\nsis') -Filter '*-setup.exe' | Select-Object -First 1
    if (-not $setup) { throw 'NSIS installer not found' }
    Get-Process velocity-desktop -ErrorAction SilentlyContinue | Stop-Process -Force
    $p = Start-Process -FilePath $setup.FullName -ArgumentList '/S' -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "installer exit code $($p.ExitCode)" }
    # By name: the folder also holds ffmpeg.exe, ffprobe.exe and yt-dlp.exe.
    $exe = Join-Path $env:LOCALAPPDATA 'VELOCITY\velocity-desktop.exe'
    if (-not (Test-Path $exe)) { throw "$exe is not installed" }
    $runs = @()
    for ($n = 1; $n -le 2; $n++) {
      $app = Start-Process -FilePath $exe -PassThru
      Start-Sleep -Seconds 10
      $app.Refresh()
      $alive = -not $app.HasExited
      $title = $app.MainWindowTitle
      $mem = [Math]::Round($app.WorkingSet64 / 1MB)
      $wv = (Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -gt (Get-Date).AddSeconds(-15) } | Measure-Object WorkingSet64 -Sum).Sum
      $runs += "run$n alive=$alive title='$title' app=${mem}MB webview2(new procs)=$([Math]::Round($wv/1MB))MB"
      if (-not $alive) { throw "$exe exited on launch $n with code $($app.ExitCode)" }
      if ($n -eq 1) { $null = $app.CloseMainWindow(); Start-Sleep -Seconds 4; if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force } }
    }
    $dataDir = Join-Path $env:APPDATA 'com.velocity.downloader'
    $log = Get-ChildItem (Join-Path $env:LOCALAPPDATA 'com.velocity.downloader\logs') -Filter velocity.log -ErrorAction SilentlyContinue | Select-Object -First 1
    $starts = if ($log) { (Select-String -Path $log.FullName -Pattern 'VELOCITY starting').Count } else { 0 }
    @{ status = 'pass'; detail = "installed to $exe; $($runs -join '; '); db=$(Test-Path (Join-Path $dataDir 'velocity.db')); log starts=$starts. App left open for UI checks."; data = @{ exe = $exe } }
  }
}

function Complete-Run {
  if ($Srv) { Stop-Process -Id $Srv.Id -Force -ErrorAction SilentlyContinue }
  Save-Summary
  $fails = @($script:Results | Where-Object { $_.status -eq 'fail' }).Count
  Write-Host "`nDone: $($script:Results.Count) steps, $fails failed. Results: $Out" -ForegroundColor $(if ($fails) { 'Red' } else { 'Green' })
  Stop-Transcript | Out-Null
}

if ($OnlyApp) {
  Test-InstalledApp
  Complete-Run
  if ($script:Results | Where-Object { $_.status -eq 'fail' }) { exit 1 }
  exit 0
}

# ------------------------------------------------------------------ 2. prerequisites
function Find-VS {
  $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
  if (-not (Test-Path $vswhere)) { return $null }
  $p = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
  if ($p) { return $p.Trim() } else { return $null }
}
function Find-WebView2 {
  $id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
  foreach ($k in @("HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$id", "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$id", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$id")) {
    $v = (Get-ItemProperty -Path $k -Name pv -ErrorAction SilentlyContinue).pv
    if ($v -and $v -ne '0.0.0.0') { return $v }
  }
  return $null
}
function Refresh-Path {
  $env:PATH = [Environment]::GetEnvironmentVariable('PATH', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('PATH', 'User') + ";$env:USERPROFILE\.cargo\bin"
}

function Check-Prereqs {
  $f = [ordered]@{
    rustc = Ver rustc; cargo = Ver cargo; rust_host = $null
    node = Ver node; pnpm = Ver pnpm; git = Ver git
    msvc_build_tools = Find-VS; webview2 = Find-WebView2
    ffmpeg = Ver ffmpeg -version; ytdlp = Ver yt-dlp; aria2 = Ver aria2c; curl = Ver curl
  }
  $rv = Resolve-Exe rustc
  if ($rv) { $f.rust_host = ((& $rv -vV) | Where-Object { $_ -like 'host:*' }) -replace 'host:\s*', '' }
  $f.chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe", "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  $f.edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  $f.idm = @("${env:ProgramFiles(x86)}\Internet Download Manager\IDMan.exe", "$env:ProgramFiles\Internet Download Manager\IDMan.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  $f.xdm = @("$env:ProgramFiles\XDM\xdm-app.exe", "$env:ProgramFiles\XDM\XDM.exe", "$env:LOCALAPPDATA\Programs\XDM\xdm-app.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  $f.motrix = @("$env:LOCALAPPDATA\Programs\Motrix\Motrix.exe", "$env:ProgramFiles\Motrix\Motrix.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  return $f
}

$pre = Check-Prereqs
if ($InstallPrereqs) {
  Step 'install-prereqs' {
    $done = @()
    $wg = Resolve-Exe winget
    if (-not $wg) { throw 'winget not available; install the tools listed in docs/DEVELOPMENT.md manually' }
    $map = [ordered]@{ cargo = 'Rustlang.Rustup'; node = 'OpenJS.NodeJS.LTS'; ffmpeg = 'Gyan.FFmpeg'; ytdlp = 'yt-dlp.yt-dlp'; aria2 = 'aria2.aria2'; git = 'Git.Git' }
    foreach ($k in $map.Keys) {
      if (-not $pre[$k]) { $r = Invoke-Logged "winget-$k" $wg @('install', '-e', '--id', $map[$k], '--accept-source-agreements', '--accept-package-agreements', '--silent'); $done += "$k=$($r.Code)" }
    }
    if (-not $pre.msvc_build_tools) {
      $r = Invoke-Logged 'winget-vsbuildtools' $wg @('install', '-e', '--id', 'Microsoft.VisualStudio.2022.BuildTools', '--accept-source-agreements', '--accept-package-agreements', '--override', '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
      $done += "vsbuildtools=$($r.Code)"
    }
    Refresh-Path
    if (-not (Resolve-Exe pnpm)) { $npm = Resolve-Exe npm; if ($npm) { $r = Invoke-Logged 'npm-pnpm' $npm @('install', '-g', 'pnpm@10'); $done += "pnpm=$($r.Code)" } }
    $ru = Resolve-Exe rustup
    if ($ru) { $r = Invoke-Logged 'rustup-msvc' $ru @('default', 'stable-x86_64-pc-windows-msvc'); $done += "rustup=$($r.Code)" }
    Refresh-Path
    "installed/attempted: $($done -join ', ')"
  }
  $pre = Check-Prereqs
}
$script:Facts.prereqs = $pre
$missing = @()
foreach ($k in @('cargo', 'node', 'pnpm', 'msvc_build_tools', 'webview2')) { if (-not $pre[$k]) { $missing += $k } }
if ($pre.rust_host -and $pre.rust_host -notlike '*msvc*') { $missing += "rust toolchain is $($pre.rust_host), needs *-pc-windows-msvc" }
$competitors = @()
foreach ($k in @('aria2', 'idm', 'xdm', 'motrix', 'chrome', 'edge')) { if ($pre[$k]) { $competitors += $k } }
Record 'prerequisites' ($(if ($missing.Count) { 'fail' } else { 'pass' })) 0 ("missing: [$($missing -join ', ')]; competitors found: [$($competitors -join ', ')]; rust=$($pre.rustc) host=$($pre.rust_host) node=$($pre.node) pnpm=$($pre.pnpm) webview2=$($pre.webview2) ffmpeg=$([bool]$pre.ffmpeg) yt-dlp=$($pre.ytdlp)") $pre
if ($missing.Count) {
  Write-Host "`nRequired tools are missing. Re-run with -InstallPrereqs, or install them (see docs\DEVELOPMENT.md)." -ForegroundColor Red
  Stop-Transcript | Out-Null
  exit 1
}

# ------------------------------------------------------------------ 3. Rust workspace
Step 'cargo-fmt-check' { $r = Invoke-Logged 'cargo-fmt' cargo @('fmt', '--all', '--', '--check'); if ($r.Code -ne 0) { throw "formatting differs (see cargo-fmt.log)" }; 'clean' }
Step 'cargo-clippy' { $r = Invoke-Logged 'cargo-clippy' cargo @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings'); if ($r.Code -ne 0) { throw "clippy failed (see cargo-clippy.log)" }; '0 warnings' }
Step 'cargo-test' {
  $r = Invoke-Logged 'cargo-test' cargo @('test', '--workspace', '--no-fail-fast')
  $all = "$($r.Out)`n$($r.Err)"
  $passed = 0; $failed = 0
  foreach ($m in [regex]::Matches($all, 'test result: \w+\. (\d+) passed; (\d+) failed')) { $passed += [int]$m.Groups[1].Value; $failed += [int]$m.Groups[2].Value }
  $failedNames = ([regex]::Matches($all, '(?m)^test (\S+) \.\.\. FAILED') | ForEach-Object { $_.Groups[1].Value }) -join ', '
  $skipped = ([regex]::Matches($all, 'SKIP: [^\r\n]+') | ForEach-Object { $_.Value } | Select-Object -Unique) -join '; '
  @{ status = $(if ($r.Code -eq 0 -and $failed -eq 0) { 'pass' } else { 'fail' }); detail = "passed $passed, failed $failed $failedNames $skipped"; data = @{ passed = $passed; failed = $failed; failed_tests = $failedNames } }
}
Step 'cargo-build-release-tools' {
  $r = Invoke-Logged 'cargo-build-release' cargo @('build', '--release', '-p', 'velocity-benchmark', '-p', 'velocity-bench-server', '-p', 'velocity-app')
  if ($r.Code -ne 0) { throw 'release build failed (see cargo-build-release.log)' }
  'velocity-dl, velocity-bench, velocity-bench-server, velocity-bridge built'
}

$Bin = Join-Path $Root 'target\release'
$Dl = Join-Path $Bin 'velocity-dl.exe'
$Srv = $null
$SrvUrl = 'http://127.0.0.1:18090'
$Static = Join-Path $Out 'static'
New-Item -ItemType Directory -Force -Path $Static | Out-Null

function Start-BenchServer {
  $exe = Join-Path $Bin 'velocity-bench-server.exe'
  $p = Start-Process -FilePath $exe -ArgumentList @('--addr', '127.0.0.1:18090', '--static-root', (Quote $Static)) -WindowStyle Hidden -PassThru
  for ($i = 0; $i -lt 50; $i++) { try { Invoke-WebRequest "$SrvUrl/stats" -UseBasicParsing -TimeoutSec 2 | Out-Null; return $p } catch { Start-Sleep -Milliseconds 200 } }
  throw 'bench server did not start'
}
# Windows PowerShell 5.1 returns .Content as byte[] for non-text content
# types (GitHub serves SHA2-256SUMS as application/octet-stream).
function Web-Text([string]$url) {
  $c = (Invoke-WebRequest $url -UseBasicParsing).Content
  if ($c -is [byte[]]) { return [System.Text.Encoding]::UTF8.GetString($c) }
  return [string]$c
}
function Srv-Get([string]$path) { Web-Text "$SrvUrl$path" }
function Expected-Sha([int64]$size, [int]$seed) { (Srv-Get "/sha256/$size`?seed=$seed").Trim() }
function Sent-Bytes { [int64]((Srv-Get '/stats' | ConvertFrom-Json).bytes_sent) }

function Dl-Get([string]$Name, [string]$Url, [string]$Dir, [string[]]$Extra = @()) {
  $r = Invoke-Logged $Name $Dl (@('get', $Url, '--dir', $Dir) + $Extra) $Root 1800
  $j = Get-Json $r.Out
  return @{ r = $r; j = $j }
}

# ------------------------------------------------------------------ 4. engine on Windows
if (Test-Path $Dl) {
  $Srv = Start-BenchServer
  $T = Join-Path $Out 'downloads'
  Step 'http-single-stream-no-ranges' {
    $size = 50MB; $exp = Expected-Sha $size 11
    $x = Dl-Get 'dl-single' "$SrvUrl/file/$size`?seed=11&ranges=0" "$T\single" @('--allow-private', '--sha256', $exp)
    if (-not $x.j.ok) { throw "failed: $($x.j.error)" }
    if ($x.j.max_connections -ne 1) { throw "expected 1 connection, used $($x.j.max_connections)" }
    "sha256 ok, $([Math]::Round($x.j.avg_mbit_s)) Mbit/s, 1 connection"
  }
  Step 'http-parallel-fixed-8' {
    $size = 100MB; $exp = Expected-Sha $size 12
    $x = Dl-Get 'dl-parallel' "$SrvUrl/file/$size`?seed=12&rate=4000000" "$T\parallel" @('--allow-private', '--conns', '8', '--sha256', $exp)
    if (-not $x.j.ok) { throw "failed: $($x.j.error)" }
    if ($x.j.max_connections -lt 6) { throw "only $($x.j.max_connections) connections" }
    "sha256 ok, $($x.j.max_connections) connections, $([Math]::Round($x.j.avg_mbit_s)) Mbit/s (server caps 32 Mbit/s per connection)"
  }
  Step 'http-adaptive' {
    $size = 50MB; $exp = Expected-Sha $size 13
    $x = Dl-Get 'dl-adaptive' "$SrvUrl/file/$size`?seed=13&rate=2000000&latency_ms=30" "$T\adaptive" @('--allow-private', '--sha256', $exp)
    if (-not $x.j.ok) { throw "failed: $($x.j.error)" }
    "sha256 ok, climbed to $($x.j.max_connections) connections, $([Math]::Round($x.j.avg_mbit_s)) Mbit/s"
  }
  Step 'kill-and-recover' {
    $size = 200MB; $seed = 14; $exp = Expected-Sha $size $seed
    $dir = "$T\recover"; New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $url = "$SrvUrl/file/$size`?seed=$seed&pool=kill&pool_rate=10000000"
    $s0 = Sent-Bytes
    $p = Start-Process -FilePath $Dl -ArgumentList @('get', (Quote $url), '--dir', (Quote $dir), '--name', 'big.bin', '--allow-private') -WindowStyle Hidden -PassThru
    Start-Sleep -Seconds 7
    Stop-Process -Id $p.Id -Force   # hard kill: no pause, no flush, no cleanup
    Start-Sleep -Milliseconds 500
    $part = Test-Path "$dir\big.bin.velocity.part"; $ck = Test-Path "$dir\big.bin.velocity.json"
    if (-not ($part -and $ck)) { throw "after kill: part=$part checkpoint=$ck" }
    $ckJson = Get-Content "$dir\big.bin.velocity.json" -Raw | ConvertFrom-Json
    $saved = ($ckJson.completed.ranges | ForEach-Object { $_.end - $_.start } | Measure-Object -Sum).Sum
    $x = Dl-Get 'dl-recover' $url $dir @('--name', 'big.bin', '--allow-private', '--sha256', $exp)
    if (-not $x.j.ok) { throw "resume failed: $($x.j.error)" }
    $ratio = [Math]::Round(((Sent-Bytes) - $s0) / $size, 3)
    if ($ratio -gt 1.25) { throw "re-downloaded too much: server sent $ratio x the file size" }
    @{ status = 'pass'; detail = "killed after 7 s with $([Math]::Round($saved/1MB)) MiB checkpointed; resumed; sha256 ok; server sent ${ratio}x file size"; data = @{ checkpointed = $saved; ratio = $ratio } }
  }
  Step 'unicode-and-space-paths' {
    $size = 20MB; $exp = Expected-Sha $size 15
    $dir = "$T\dossier élève 测试 ✓ é"
    $x = Dl-Get 'dl-unicode' "$SrvUrl/file/$size`?seed=15&pool=u&pool_rate=8000000" $dir @('--name', 'vidéo test ü ✓.bin', '--allow-private', '--sha256', $exp)
    if (-not $x.j.ok) { throw "failed: $($x.j.error)" }
    $f = Join-Path $dir 'vidéo test ü ✓.bin'
    if (-not (Test-Path -LiteralPath $f)) { throw "file not at expected path: $($x.j.path)" }
    if ((Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLower() -ne $exp) { throw 'Windows hash differs' }
    "saved to $f; sha256 verified independently with Get-FileHash"
  }
  Step 'ssrf-blocked-by-default' {
    $a = Dl-Get 'dl-ssrf-local' "$SrvUrl/file/1000" "$T\ssrf"
    $b = Dl-Get 'dl-ssrf-meta' 'http://169.254.169.254/latest/meta-data/' "$T\ssrf"
    $c = Dl-Get 'dl-ssrf-file' 'file:///C:/Windows/win.ini' "$T\ssrf"
    $bad = @($a, $b, $c) | Where-Object { $_.j.ok -or ($_.j.error -notmatch 'blocked|scheme') }
    if ($bad) { throw "not blocked: $($bad | ForEach-Object { $_.j | ConvertTo-Json -Compress })" }
    'localhost, 169.254.169.254 and file:// refused'
  }
  Step 'https-real-file-official-hash' {
    $sums = Web-Text 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS'
    $line = ($sums -split "`r?`n" | Where-Object { $_ -match '\syt-dlp\.exe\s*$' } | Select-Object -First 1)
    if (-not $line) { throw 'yt-dlp.exe not found in the official SHA2-256SUMS' }
    $exp = ($line -split '\s+')[0].ToLower()
    $x = Dl-Get 'dl-https-github' 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe' "$T\https" @('--sha256', $exp)
    if (-not $x.j.ok) { throw "failed: $($x.j.error)" }
    "yt-dlp.exe via GitHub redirects matched the officially published SHA-256 ($([Math]::Round($x.j.bytes/1MB,1)) MiB, $([Math]::Round($x.j.avg_mbit_s)) Mbit/s, $($x.j.max_connections) connections)"
  }

  # ---- real-internet comparison on this connection (same file, alternating tools)
  if (-not $SkipInternetBench) {
    Step 'internet-benchmark' {
      # PowerShell variable names are case-insensitive: never name a loop
      # variable $t here, it would shadow $T (the downloads folder).
      $candidates = @(
        'https://speed.cloudflare.com/__down?bytes=104857600',
        'https://proof.ovh.net/files/100Mb.dat',
        'http://speedtest.tele2.net/100MB.zip'
      )
      $url = $null
      # Check reachability the way the tools connect (curl, no system proxy,
      # a real GET): Invoke-WebRequest can succeed through the Windows proxy
      # settings while direct connections time out (seen on 2026-12-20).
      foreach ($c in $candidates) {
        $probe = Invoke-Logged "inet-preflight" curl @('-sS', '-o', 'NUL', '-r', '0-0', '--connect-timeout', '10', '--max-time', '20', '-w', '%{http_code}', $c)
        if ($probe.Code -eq 0 -and ($probe.Out -match '^(200|206)')) { $url = $c; break }
      }
      if (-not $url) { return @{ status = 'skip'; detail = "no public test file reachable from this network: $($candidates -join ', ')" } }
      $rows = @(); $hashes = @{}
      $tools = @('velocity', 'curl'); if ($pre.aria2) { $tools += 'aria2' }
      for ($i = 1; $i -le 3; $i++) {
        foreach ($tool in $tools) {
          $d = Join-Path $T "inet\$tool-$i"; New-Item -ItemType Directory -Force -Path $d | Out-Null
          $sw = [Diagnostics.Stopwatch]::StartNew()
          switch ($tool) {
            'velocity' { $r = Invoke-Logged "inet-$tool-$i" $Dl @('get', $url, '--dir', $d, '--name', 'out.bin'); $ok = [bool](Get-Json $r.Out).ok }
            'curl' { $r = Invoke-Logged "inet-$tool-$i" curl @('-sS', '--fail', '-L', '--connect-timeout', '20', '-o', "$d\out.bin", $url); $ok = $r.Code -eq 0 }
            'aria2' { $r = Invoke-Logged "inet-$tool-$i" aria2c @('-x', '16', '-s', '16', '-k', '1M', '--file-allocation=none', '-q', '-d', $d, '-o', 'out.bin', $url); $ok = $r.Code -eq 0 }
          }
          $secs = $sw.Elapsed.TotalSeconds
          $h = if ($ok) { (Get-FileHash "$d\out.bin" -Algorithm SHA256).Hash } else { 'FAILED' }
          if ($ok) { $hashes[$h] = 1 }
          $size = if ($ok) { (Get-Item "$d\out.bin").Length } else { 0 }
          $rows += [ordered]@{ tool = $tool; trial = $i; ok = $ok; seconds = [Math]::Round($secs, 2); mbit_s = $(if ($ok) { [Math]::Round($size * 8 / 1e6 / $secs, 1) } else { 0 }) }
          Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue
        }
      }
      $summary = ($tools | ForEach-Object { $name = $_; $v = @($rows | Where-Object { $_.tool -eq $name -and $_.ok } | ForEach-Object { $_.seconds } | Sort-Object); $med = if ($v.Count) { $v[[int][Math]::Floor($v.Count / 2)] } else { 'n/a' }; "$name median ${med}s ($($v.Count)/3 ok)" }) -join '; '
      $allOk = -not ($rows | Where-Object { -not $_.ok })
      @{ status = $(if ($allOk -and $hashes.Count -eq 1) { 'pass' } else { 'fail' }); detail = "$url : $summary; identical content across tools: $($hashes.Count -eq 1)"; data = $rows }
    }
  }
}

# ------------------------------------------------------------------ 5. media
if (-not $SkipMedia -and (Test-Path $Dl)) {
  if (-not ($pre.ytdlp -and $pre.ffmpeg)) { Record 'media' 'skip' 0 'yt-dlp and/or ffmpeg not installed' }
  else {
    $M = Join-Path $Out 'media'
    # Openly licensed / public test samples:
    #  - Big Buck Bunny (Blender Foundation, CC BY 3.0) on YouTube, Vimeo and
    #    Wikimedia Commons (Vimeo answered "requires signing in" for logged-out
    #    clients on 2026-12-19; that is reported, not worked around)
    #  - Mux public HLS test stream; Akamai public DASH reference stream
    $samples = [ordered]@{
      youtube = 'https://www.youtube.com/watch?v=aqz-KE-bpKQ'
      vimeo   = 'https://vimeo.com/1084537'
      commons = 'https://commons.wikimedia.org/wiki/File:Big_Buck_Bunny_4K.webm'
      hls     = 'https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8'
      dash    = 'https://dash.akamaized.net/akamai/bbb_30fps/bbb_30fps.mpd'
    }
    $i = 0; foreach ($u in $ExtraMediaUrls) { $i++; $samples["extra$i"] = $u }
    foreach ($k in $samples.Keys) {
      Step "media-probe-$k" {
        $r = Invoke-Logged "media-probe-$k" $Dl @('probe', $samples[$k]) $Root 300
        $j = Get-Json $r.Out
        if (-not $j.ok) { throw "probe failed: $($j.error)" }
        @{ status = 'pass'; detail = "'$($j.title)' via $($j.extractor): $($j.formats) formats (max $($j.max_height)p), presets [$($j.presets -join ',')], subtitles [$($j.subtitles -join ',')]"; data = $j }
      }
    }
    Step 'media-playlist-youtube' {
      # Blender's own channel: lists videos without opening each one
      $r = Invoke-Logged 'media-playlist-youtube' $Dl @('probe', 'https://www.youtube.com/@BlenderOfficial/videos') $Root 300
      $j = Get-Json $r.Out
      if (-not $j.ok) { throw "probe failed: $($j.error)" }
      if ($j.kind -ne 'playlist' -or $j.entries -lt 2) { throw "expected a playlist, got $($j.kind) with $($j.entries) entries" }
      @{ status = 'pass'; detail = "'$($j.title)': $($j.entries) videos listed, first '$($j.first.title)'"; data = $j }
    }
    $jobs = @(
      @{ n = 'youtube-audio-only'; u = $samples.youtube; a = @('--preset', 'audio_only') },
      @{ n = 'youtube-480p-merged'; u = $samples.youtube; a = @('--preset', 'p480') },
      @{ n = 'youtube-video-only'; u = $samples.youtube; a = @('--selector', 'bv*[height<=360]') },
      @{ n = 'youtube-subtitles'; u = $samples.youtube; a = @('--preset', 'p480', '--subs') },
      @{ n = 'vimeo-480p'; u = $samples.vimeo; a = @('--preset', 'p480') },
      @{ n = 'commons-480p'; u = $samples.commons; a = @('--preset', 'p480') },
      @{ n = 'hls-480p'; u = $samples.hls; a = @('--preset', 'p480') },
      @{ n = 'dash-480p'; u = $samples.dash; a = @('--preset', 'p480') }
    )
    foreach ($job in $jobs) {
      Step "media-$($job.n)" {
        $r = Invoke-Logged "media-$($job.n)" $Dl (@('media', $job.u, '--dir', "$M\$($job.n)") + $job.a) $Root 1200
        $j = Get-Json $r.Out
        if (-not $j.ok) { throw "download failed: $($j.error)" }
        $kinds = ($j.streams | ForEach-Object { "$($_.type):$($_.codec)$(if ($_.height) { "@$($_.height)p" })" }) -join ' + '
        @{ status = 'pass'; detail = "$([System.IO.Path]::GetFileName($j.path)) $([Math]::Round($j.bytes/1MB,1)) MiB, $($j.container), streams [$kinds], $([Math]::Round($j.duration_secs))s"; data = $j }
      }
    }
  }
}

# ------------------------------------------------------------------ 6. frontend
Step 'pnpm-install' { $r = Invoke-Logged 'pnpm-install' pnpm @('install', '--frozen-lockfile') $Desk; if ($r.Code -ne 0) { throw 'pnpm install failed' }; 'ok' }
Step 'frontend-typecheck' { $r = Invoke-Logged 'pnpm-typecheck' pnpm @('typecheck') $Desk; if ($r.Code -ne 0) { throw 'type errors (see pnpm-typecheck.log)' }; 'ok' }
Step 'frontend-build' { $r = Invoke-Logged 'pnpm-build' pnpm @('build') $Desk; if ($r.Code -ne 0) { throw 'build failed' }; 'ok' }
if (-not $SkipE2E) {
  Step 'playwright-e2e' {
    if ($Srv) { Stop-Process -Id $Srv.Id -Force -ErrorAction SilentlyContinue; $script:Srv = $null }
    $null = Invoke-Logged 'cargo-build-debug-tools' cargo @('build', '-p', 'velocity-app', '-p', 'velocity-bench-server')
    $env:PW_CHANNEL = $(if ($pre.chrome) { 'chrome' } else { 'msedge' })
    $r = Invoke-Logged 'playwright' pnpm @('exec', 'playwright', 'test') $Desk 1200
    $all = "$($r.Out)`n$($r.Err)"
    $passed = ([regex]::Match($all, '(\d+) passed')).Groups[1].Value
    $failed = ([regex]::Match($all, '(\d+) failed')).Groups[1].Value
    $lat = ([regex]::Match($all, 'navigation latency ms \(sorted\): ([\d, ]+)')).Groups[1].Value
    @{ status = $(if ($r.Code -eq 0) { 'pass' } else { 'fail' }); detail = "browser=$($env:PW_CHANNEL) passed=$passed failed=$failed nav latency ms: $lat" }
  }
}

# ------------------------------------------------------------------ 7. desktop app
if (-not $SkipTauri) {
  Step 'tauri-build-installers' {
    $r = Invoke-Logged 'tauri-build' pnpm @('tauri', 'build') $Desk 5400
    if ($r.Code -ne 0) { throw 'tauri build failed (see tauri-build.log)' }
    $b = Join-Path $Desk 'src-tauri\target\release\bundle'
    $files = Get-ChildItem $b -Recurse -Include *.exe, *.msi -ErrorAction SilentlyContinue
    @{ status = 'pass'; detail = ($files | ForEach-Object { "$($_.Name) $([Math]::Round($_.Length/1MB,1)) MiB, signed=$((Get-AuthenticodeSignature $_.FullName).Status)" }) -join '; '; data = @($files | ForEach-Object { $_.FullName }) }
  }
  if ($InstallApp) {
    Test-InstalledApp
  }
}

Complete-Run
