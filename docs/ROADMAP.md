# Roadmap

Status legend: ✅ implemented and tested · 🟡 implemented, not fully tested ·
🔶 partial · ⛔ not implemented · 🚫 blocked externally

## Release candidate gaps (priority order)

1. 🟡 **Build and run on Windows.** First real run passed (tests, build,
   installer, launch, downloads, media): see WINDOWS_VALIDATION.md. Phase-2
   engine changes still need a re-run. `tools/windows/validate.ps1` automates
   the full check; see the latest `validation/run-*/summary.md` for what has
   actually passed on a real machine. Before phase 2: All code targets Windows, but this
   session had no Windows machine and could not download the Windows Rust
   standard library. The Tauri shell **was** compiled (0 warnings) and
   launched on Linux/WebKitGTK: UI rendered, IPC + events worked, SSRF
   blocking and a real download were exercised through the native window. First run on Windows: `cargo test --workspace`,
   `pnpm tauri dev`, `pnpm tauri build`. Windows-only code paths to watch:
   positioned writes (`seek_write`), `CREATE_NO_WINDOW`, `opener::reveal`.
2. 🚫 **Verify real platform extraction** (YouTube, TikTok, Instagram,
   Facebook, X, Vimeo, Reddit, Dailymotion, Twitch) with content you are
   authorized to download. Only the generic extractor was verified here.
3. 🔶 **Benchmark against IDM, XDM, Motrix, aria2 and browsers.** Phase 2
   lab compares VELOCITY with aria2 1.37, curl and headless Chrome on Linux
   (BENCHMARKS.md §8). IDM/XDM/Motrix have no command-line interface for
   unattended runs and were not installed; Edge was not available. The
   Windows script benchmarks curl and aria2 against one public file.
4. ✅ **Probe-connection reuse** (phase 2): inspection requests `bytes=0-`
   and the body becomes worker #1's stream. 1 MiB at 30 ms TTFB: 0.10 s →
   0.07 s (see BENCHMARKS.md §7).
5. ⛔ **Browser extensions** (`extensions/browser/{chromium,firefox}`):
   capture download links / media pages and hand them to the app via native
   messaging (no local HTTP port).
6. ⛔ **Credentials/cookies for authorized sites**: import from browser
   with explicit consent, store in Windows Credential Manager (`keyring`),
   pass to yt-dlp via a temp cookie file with restrictive ACLs, delete after.
7. ⛔ **Scheduling** (start/stop windows, bandwidth limits by time of day).
8. ⛔ **Global bandwidth limiter** (token bucket shared by all downloads).
9. 🔶 **Native DASH**: DASH works through yt-dlp; the native fragment
   downloader handles HLS only.
10. 🟡 **Playlists / batch import**: playlists, channels and podcast feeds are
   done in 0.2.0 (up to 500 items). Pasting many URLs at once is still open.
11. ⛔ **Code signing and auto-update** (requires a certificate and an update
    endpoint the project owner controls).
12. ⛔ macOS/Linux packaging (the core already builds and is tested on Linux).

## Engine ideas to evaluate with the benchmark lab (do not merge unmeasured)

* HTTP/2 multiplexing on servers that support it (fewer TCP connections).
* Larger initial step for transfers known to be long (size × observed rate).
* `FILE_FLAG_SEQUENTIAL_SCAN` / unbuffered I/O on Windows for very fast disks.
* Mirror support (same file from several URLs).
