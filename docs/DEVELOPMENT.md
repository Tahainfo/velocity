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
