# VELOCITY

A high-performance download manager for Windows (Linux/macOS later):
segmented and adaptive HTTP/HTTPS transfers, reliable pause/resume and crash
recovery, video extraction through yt-dlp, HLS/DASH and FFmpeg merging, and a
desktop UI built with Tauri 2 + React.

> **Status: pre-release.** The engine, storage, extractor/media integration,
> UI and dev tooling are implemented and tested on Linux. The Windows desktop
> build has **not yet been compiled or run on Windows**. See
> [docs/ROADMAP.md](docs/ROADMAP.md) for what is verified and what is not.

## What it does

* **Parallel range downloads** with *work stealing*: idle connections split
  the largest unfinished range, so there is no slow tail.
* **Adaptive connection count**: an explainable hill climber adds connections
  only while they add measurable throughput, releases them when they do not,
  and halves on HTTP 429/503. Every decision is shown in the Performance view.
* **Integrity first**: `206`/`Content-Range` validation, ETag checks per
  response, fsync-before-checkpoint, coverage verification, optional
  SHA-256, temp-file + atomic rename, never overwrites an existing file.
* **Pause/resume and crash recovery** through the same code path; checkpoints
  are reconciled with the actual partial file and discarded if the source
  changed.
* **Video**: real formats from yt-dlp (DRM formats hidden), presets only when
  achievable, merge/remux without re-encoding; HLS/DASH through yt-dlp with
  concurrent fragments. (A native HLS downloader exists in `velocity-media`
  and is tested, but the app does not use it yet.)
* **Security**: SSRF protection on URL, every redirect and every DNS answer;
  filename sanitization; no shell; downloaded executables are never launched.

## Repository

```
crates/            Rust workspace (engine, network, storage, extractor, media, app core, benchmark)
apps/desktop/      React UI + Tauri shell (src-tauri)
tools/             benchmark/test server, release scripts
docs/              architecture, engine design, API contracts, security, benchmarks, development, roadmap
benchmarks/results raw and summarized benchmark runs
```

## Quick start (development)

```powershell
cargo test --workspace
cd apps/desktop
pnpm install
pnpm tauri dev
```

Full prerequisites and commands: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Benchmarks

Measured, not claimed: [docs/BENCHMARKS.md](docs/BENCHMARKS.md). In short,
when a single link is the bottleneck every tool (including curl) saturates
it and VELOCITY is within ~1–2 %; when servers cap per-connection speed,
VELOCITY's parallel connections were up to 7.6× faster than single-stream
curl in the controlled lab; on links with dropped connections VELOCITY
completed every run while curl/wget failed some.

## Licensing of bundled tools

VELOCITY's own code is MIT. Optional sidecars keep their licenses:
**yt-dlp** (Unlicense) and **FFmpeg** (the release script fetches an **LGPL**
build; if you substitute a GPL build, the distributed bundle must comply with
the GPL). FFmpeg is invoked as a separate process and never linked.

## Responsible use

Download only content you are authorized to access and save. VELOCITY does
not circumvent DRM, paywalls or access controls, and does not bypass rate
limits — it backs off when a server asks it to.
