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
