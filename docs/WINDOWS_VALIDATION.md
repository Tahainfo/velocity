# Windows validation — first real run

Machine: Windows 10 Pro 22H2 (build 19045), Intel i5-1035G1 (4C/8T), 23.8 GB RAM,
WebView2 159.0.4402.55. Toolchain installed by `validate.ps1 -InstallPrereqs`:
rustc 1.100.1 `x86_64-pc-windows-msvc`, VS 2022 Build Tools (VCTools), Node
24.15, pnpm 10.34, yt-dlp 2026.12.12, FFmpeg (Gyan / yt-dlp builds), aria2 1.37.
Run `validation/run-20261219-225711` on the user's PC, code at commit `06d4db7`.

| step | result |
|---|---|
| cargo fmt --check / clippy -D warnings | pass / pass (0 warnings) |
| cargo test --workspace | **pass, 76/76** |
| release build of tools | pass |
| HTTP single stream, no ranges (50 MB) | pass, SHA-256 ok |
| parallel fixed-8 / adaptive | pass, SHA-256 ok (adaptive climbed to 16 connections) |
| kill -9 (Stop-Process -Force) after 7 s, resume | pass, 58 MiB kept, SHA-256 ok, 1.044× bytes sent |
| path `dossier élève 测试 ✓ é\vidéo test ü ✓.bin` | pass, verified with Get-FileHash |
| SSRF: localhost, 169.254.169.254, file:// | pass, all refused |
| HTTPS file vs official SHA-256 | **fail — script bug** (PowerShell 5.1 returns GitHub's `application/octet-stream` checksum file as bytes); fixed afterwards, not re-run |
| internet benchmark (proof.ovh.net) | **fail — host unreachable from this network** (curl and aria2 could not connect either) plus a script variable clash; script now picks the first reachable public test file; not re-run |
| yt-dlp probe: YouTube, Mux HLS, Akamai DASH | pass (57 / 5 / 11 formats) |
| YouTube audio-only, 480p merged, 360p video-only | pass (aac; av1+aac; av1), ffprobe-verified |
| subtitles job | pass, but the sample has no subtitles — subtitle download is **not** validated |
| Mux HLS → 480p, Akamai DASH → 432p | pass (h264+aac remuxed to mp4) |
| Vimeo 1084537 | fail: Vimeo answered "requires signing in" for logged-out clients; reported correctly, not worked around |
| pnpm install / typecheck / build | pass |
| Playwright e2e (installed Chrome) | **pass, 7/7**, screen switches 64–77 ms |
| `pnpm tauri build` | pass: MSI 5.4 MiB, NSIS 4.1 MiB, **unsigned** |
| silent NSIS install, launch twice (restart) | pass: window "VELOCITY", database created, 2 starts logged; app process 27–36 MB |

WebView2 memory was reported as 350–369 MB, but that number sums every
`msedgewebview2` process started after launch and may include other apps; it
is not a clean measurement of VELOCITY's WebView.

Not yet re-validated on Windows: the phase-2 engine changes made after
`06d4db7` (probe reuse, rate-aware splitting, 429 handling, 250 ms
checkpoints, stale-connection resend, media path form). Run
`tools\windows\validate.ps1` again to cover them.

## Second run — phase-2 engine (`4a7b215`), 2026-12-20

`validation/run-20261220-022741`: **33 steps, 30 passed, 3 failed.**

* cargo test **83/83**, clippy 0 warnings, release build, Playwright 7/7
  (screen switches 48–68 ms), MSI + NSIS built (unsigned), installed,
  launched twice, database ok.
* Downloads: single stream, fixed-8, adaptive, kill -9 + resume (66 MiB
  kept, **1.007×** bytes sent, was 1.044× with 1 s checkpoints), non-ASCII
  path, SSRF blocks: all pass.
* **HTTPS from GitHub vs official SHA-256: pass** (22.6 MiB) — but only
  1.1 Mbit/s average, with the controller logging 0.0 Mbit/s and climbing
  to 15 connections. That exposed the slow-line measurement bug fixed in
  the next commit (BENCHMARKS.md §7).
* Media: YouTube (audio-only, 480p merged, video-only), **Wikimedia
  Commons** (vp9+opus webm, 31 subtitle languages listed), Mux HLS, Akamai
  DASH: all pass. Vimeo again "requires signing in" (2 failures, expected).
* Internet benchmark: **fail, network** — proof.ovh.net timed out for
  VELOCITY, curl and aria2 alike, although PowerShell's HEAD check reached
  it (likely through the Windows proxy settings). The script now checks
  reachability with a real curl request.

Not yet run on Windows: the slow-line measurement fix.

## Third run — slow-line fix (`d1c56f7`), 2026-12-20

`validation/run-20261220-122745`: 33 steps, 29 passed, 4 failed.

* **HTTPS from GitHub: 34 s at 6 Mbit/s with 4 connections** (second run:
  174 s at 1.1 Mbit/s with 15). The slow-line fix works on a real line.
* Kill + resume: 1.016× bytes sent. Media, e2e 7/7, installers, install and
  restart: pass. Vimeo: 2 expected failures (sign-in required).
* Internet benchmark: the curl preflight reached proof.ovh.net, but full
  100 MB downloads failed for curl (0/3) and aria2 (0/3); VELOCITY finished
  1/3 (260 s). Network/server problem, reported as a failure.
* **cargo test: 82/84** — `pause_and_resume_without_redownloading` and
  `truncated_partial_file_is_not_trusted` failed on Windows only: the
  download finished before the pause took effect (the whole test file took
  ~0.7 s). Pause latency on Linux is ~5 ms. Both tests now use ~4 s downloads
  and assert that a pause takes < 1 s, so a slow pause on Windows would be
  reported as such. Not yet re-run on Windows.

## Fourth run — `1e2b41c`, 2026-12-20

`validation/run-20261220-133723`: 33 steps, 30 passed, 3 failed.

* **cargo test 84/84 on Windows** (pause tests fixed), clippy 0 warnings,
  e2e 7/7, installers, install + restart, all local download tests
  (resume 1.012×), all media except Vimeo (sign-in required, 2 failures).
* HTTPS from GitHub: SHA-256 ok but 1.05 Mbit/s average (34 s at 6 Mbit/s in
  the third run). Time to first byte was 2.9 s, and the measured rate swung
  between 0.4 and 4 Mbit/s with the number of connections unchanged; curl
  could not even connect to proof.ovh.net in the same run. The controller
  logged real (non-zero) rates and stepped between 2 and 8 connections;
  its "back to N" decisions in this run follow that noise. Not enough
  evidence to call this an engine regression or to rule one out: it needs
  back-to-back VELOCITY vs curl runs on the same line.
* Internet benchmark: proof.ovh.net unreachable for all three tools
  (network).

## After the fourth run: two interface bugs (2026-12-23)

Found through intermittent end-to-end failures on slower machines, fixed, and
covered by a test that failed before each fix. Not yet re-run on the Windows
PC used above.

* A URL typed while the previous one was still being added was erased.
* A download could stay displayed as "queued" while it was running, because a
  late answer to "add" overwrote newer events.

## 0.2.0 on the same Windows 10 PC (2026-12-23)

Released installer, installed over 0.1.0 (settings and history kept), tested by
hand in the app:

* `youtube.com/@BlenderStudio/playlists` listed 15 playlists; "Project Gold"
  opened from there with 7 videos.
* All 7 queued at 480p into one folder, three at a time: **7 completed, 0
  failed**, 189.9 MB in about 6 minutes. One file was copied off the PC and
  decoded from start to end without errors; the other six were only checked by
  the app's own result and their size.
* Found: the average speed shown for finished videos was far too high, and rows
  of a playlist could be out of order. Both fixed in 0.2.1.

### Known defect in the 0.2.0 installer (fixed in 0.2.1)

On Windows, a video whose file name contains a character outside the system
code page (Arabic or Chinese letters on a Western system, or the `？` that
yt-dlp writes in place of `?`) is downloaded, but VELOCITY then reports it as
failed because it cannot find the file. Reproduced on a GitHub Windows runner.
The path is now passed as ASCII JSON; the test
`titles_in_any_language_are_downloaded` covers it and passes on Windows.

## 0.2.1 on the same Windows 10 PC (2026-12-23)

- The published `setup.exe` was installed over 0.2.0; the download history was
  kept and Diagnostics shows 0.2.1.
- "What is Creative Commons?" (Wikimedia Commons, CC BY-SA, 480p, 13.3 MB)
  completed. The file is saved with `？` in its name and the app opens it in
  its folder. The average speed shown was 306.7 KB/s, in line with the live
  speed.
- Not repeated on this PC: a title in Arabic or Chinese (covered by the
  automated test on a Windows runner) and the full playlist download.

## Fifth run: 0.4.0 and the branch `android-impersonation` (`f50d5a3`), 2026-12-26

Same PC, `validation/run-20261226-223421`, built from zero in a new folder: 34
steps, 30 passed, 4 failed.

- **cargo test 96/96**, clippy 0 warnings, Playwright 13/13 (screen switches 53 to
  90 ms), MSI and NSIS installers built (unsigned).
- Local downloads: single stream, fixed 8, adaptive, kill and resume (66 MiB kept,
  1.008x bytes sent), a path with accents and Chinese letters, blocked private
  addresses: all pass.
- HTTPS from GitHub: SHA-256 correct, but 161 s for 22.6 MiB (about 1 Mbit/s).
  Without curl on the same line at the same time this says nothing about VELOCITY.
- Media: YouTube (sound only, 480p merged, video only, 500 videos of a channel),
  Wikimedia Commons, HLS and DASH: all pass. Vimeo: 2 expected failures (sign-in).
- Internet benchmark: **fail, network**. proof.ovh.net answered the first small
  request, then curl timed out after 20 s while connecting, 3 of 3; VELOCITY and
  aria2 also failed 3 of 3.
- Start of the installed app: **fail, script error**. The script took the first
  program in the folder, which is `ffmpeg.exe` since 0.2.0 brought its own tools, so
  VELOCITY was installed but never started (its log has no entry). Fixed in
  `62d7f13`; the step passes on a GitHub Windows runner (run 52026975714) and on this
  PC, repeated on 27 December with `validate.ps1 -OnlyApp`
  (`validation/run-20261227-014749`): installed, started twice, window "VELOCITY",
  database present, 28 to 35 MB for the app process. The installer was the one built
  from `f50d5a3`.
