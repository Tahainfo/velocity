# Development guide

## Prerequisites (Windows 10/11 x64)

| tool | why | check |
|---|---|---|
| Rust stable (MSVC toolchain) ≥ 1.80 | engine + Tauri shell | `rustc --version` |
| Visual Studio 2022 Build Tools, "Desktop development with C++" | MSVC linker, Windows SDK | `cl` in a Developer prompt |
| WebView2 Runtime | Tauri webview (preinstalled on Windows 11) | Settings → Apps |
| Node.js 22 + pnpm 10 | frontend | `node -v`, `pnpm -v` |
| FFmpeg + FFprobe | merging/remuxing, HLS; integration tests | `ffmpeg -version` |
| yt-dlp | video extraction; integration tests | `yt-dlp --version` |
| Git | | |

Install hints: `winget install Rustlang.Rustup OpenJS.NodeJS.LTS Gyan.FFmpeg yt-dlp.yt-dlp Git.Git`,
`npm i -g pnpm`, and the VS Build Tools installer.

On Linux the desktop shell additionally needs
`libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`.

## Layout

See `ARCHITECTURE.md`. The Rust workspace is the repository root; the Tauri
crate (`apps/desktop/src-tauri`) is a separate Cargo project because it needs
the system webview libraries.

## Everyday commands

```powershell
# Rust: format, lint, test (unit + integration + property tests)
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Frontend
cd apps/desktop
pnpm install
pnpm typecheck
pnpm build

# Run the desktop app (hot reload)
pnpm tauri dev

# Build installers (NSIS + MSI) — unsigned
pnpm tauri build
# ...with bundled yt-dlp/FFmpeg (fetch + verify first)
pwsh ../../tools/release-builder/fetch-sidecars.ps1 -Dest src-tauri/binaries
pnpm tauri build --config src-tauri/tauri.sidecars.conf.json
```

## UI development without Tauri (and e2e tests)

The `velocity-bridge` binary serves the same command/event contract on
localhost, so the real UI can run in any browser against the real engine:

```bash
cargo run -p velocity-app --bin velocity-bridge -- --port 17890 --token dev --data-dir ./.devdata
cd apps/desktop && pnpm dev
# open http://127.0.0.1:1420/?bridge=http://127.0.0.1:17890&token=dev
```

End-to-end tests (Playwright) start the bench server, the bridge and
`vite preview` automatically:

```bash
cargo build -p velocity-app -p velocity-bench-server
cd apps/desktop && pnpm build && pnpm test:e2e
# use an installed Chrome instead of the Playwright download:
PW_CHANNEL=chrome pnpm test:e2e
```

## Benchmarks

```bash
cargo build --release -p velocity-benchmark -p velocity-bench-server
./target/release/velocity-bench-server --addr 127.0.0.1:8090 &
./target/release/velocity-bench --trials 10            # all profiles
./target/release/velocity-bench --only per-conn-capped-12mbit --trials 10
./target/release/velocity-bench --quick --trials 1     # smoke run
```

Results go to `benchmarks/results/run-<unix time>/` (`results.json`,
`trials.csv`, `summary.md`). Do not run benchmarks while compiling or running
other CPU-heavy work; the unthrottled profiles are CPU-bound.

Every tool, VELOCITY included, runs as a separate process
(`velocity-dl`, `curl`, `aria2c`, Chrome via Playwright), so per-tool CPU time
and peak RSS are measured the same way (unix only; on Windows those columns
are empty). Tools that are not installed are skipped and listed as
`unavailable_tools` in `results.json`.

```bash
# competitive lab (comp-* profiles): VELOCITY vs aria2 vs curl vs Chrome
sudo apt-get install -y aria2                # aria2c 1.37
export VELOCITY_CHROME_SCRIPT=$PWD/tools/bench-browser/chrome-download.mjs
./target/release/velocity-bench --only comp-small-1m,comp-home-100m,comp-high-latency,comp-per-conn-capped,comp-single-conn-server,comp-conn-limited,comp-unstable,comp-resume,comp-4-simultaneous,comp-large-1g
# restrict tools
VELOCITY_BENCH_TOOLS=velocity-adaptive,aria2-x16 ./target/release/velocity-bench --only comp-conn-limited
```

### `velocity-dl` (engine CLI)

```bash
./target/release/velocity-dl get  <url> --dir D [--name N] [--conns N|adaptive] [--sha256 HEX] [--allow-private]
./target/release/velocity-dl probe <url>
./target/release/velocity-dl media <url> --dir D [--preset best|p1080|p720|p480|audio_only] [--selector S] [--subs]
```

Progress goes to stderr; one JSON line with the outcome (bytes, sha256,
elapsed, peak rate, connections, retries, controller decisions) to stdout.
Exit code 0 ok, 1 failure, 2 usage. Interrupted downloads resume when the same
command is run again.

## Windows validation

`tools/windows/validate.ps1` (Windows PowerShell 5.1, no admin needed except
for `-InstallPrereqs` installers) runs the whole validation on a real Windows
machine and writes `validation\run-<time>\` (`summary.md`, `summary.json`, one
log per step):

```powershell
powershell -ExecutionPolicy Bypass -File tools\windows\validate.ps1 -InstallPrereqs   # first time
powershell -ExecutionPolicy Bypass -File tools\windows\validate.ps1                   # later runs
# switches: -Quick -SkipTauri -SkipMedia -SkipE2E -SkipInternetBench -InstallApp:$false
```

Steps: prerequisites (Rust MSVC, Node, pnpm, MSVC build tools, WebView2,
FFmpeg, yt-dlp, aria2, curl, browsers, IDM/XDM/Motrix detection) → fmt,
clippy, `cargo test` → local downloads (single stream, parallel, adaptive,
kill -9 and resume, non-ASCII path with spaces, SSRF blocks, HTTPS with an
official SHA-256) → a short internet benchmark against curl/aria2 → media
(YouTube, Vimeo, HLS and DASH public test streams: audio-only, video-only,
merged, subtitles) → frontend typecheck/build and Playwright with the
installed Chrome/Edge → `pnpm tauri build`, silent NSIS install, two app
launches (restart), database and log checks. It never uploads anything.

## Logging

The desktop app writes `velocity.log` in the app log directory
(`%LOCALAPPDATA%\com.velocity.downloader\logs` on Windows). Set
`VELOCITY_LOG=debug` (tracing `EnvFilter` syntax) for more detail. URLs are
redacted in diagnostics exports.

## Conventions

* No `unsafe` outside the benchmark's `getrusage` call.
* Errors carry an `ErrorClass` (transient / rate-limited / permanent); retry
  decisions are made from the class, never by string matching (except
  yt-dlp's stderr, which has no structured form).
* Every user-visible number comes from the backend. No mock data in the UI.
* Commits: one logical change, tests passing, no secrets.
