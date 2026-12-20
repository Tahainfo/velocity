# VELOCITY

A high-performance download manager for Windows (Linux/macOS later):
segmented and adaptive HTTP/HTTPS transfers, reliable pause/resume and crash
recovery, video extraction through yt-dlp, HLS/DASH and FFmpeg merging, and a
desktop UI built with Tauri 2 + React.

> **Status: pre-release (0.1.0).** Built, tested and installed on a real
> Windows 10 PC: 84/84 Rust tests, 7/7 UI end-to-end tests, MSI and NSIS
> installers, real HTTPS and YouTube/HLS/DASH downloads
> ([docs/WINDOWS_VALIDATION.md](docs/WINDOWS_VALIDATION.md)). Installers are
> **not code-signed** yet, so Windows SmartScreen will warn on first run.

![Downloads](docs/screenshots/downloads.png)

## What it does

* **Parallel range downloads** with *work stealing*: idle connections split
  the largest unfinished range, so there is no slow tail.
* **Adaptive connection count**: an explainable hill climber adds connections
  only while they add measurable throughput, releases them when they do not,
  and backs off on HTTP 429/503. Every decision is shown in the Performance view.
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

Real measurements, including where VELOCITY is **not** the fastest. Lab:
2-vCPU Linux VM, local test server simulating each network condition, every
file SHA-256 checked, medians of 5–10 runs. Full method, p95, CPU and raw
data: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

| scenario (seconds, lower is better) | VELOCITY adaptive | VELOCITY 8 conns | aria2 16 conns | curl | Chrome |
|---|---|---|---|---|---|
| 1 MiB file, 30 ms latency | **0.07** | **0.07** | 0.09 | 0.08 | 0.10 |
| 50 MiB, 100 Mbit/s home line | **4.22** | 4.25 | 4.25 | **4.20** | 4.24 |
| server caps each connection at 12 Mbit/s | 3.06 | 2.30 | **2.18** | 17.47 | 17.50 |
| server rejects > 4 connections (HTTP 429) | 5.78 | **4.77** | 4.92 | 17.47 | – |
| 20 % dropped connections + 5 % errors | **4.23** | 4.27 | 4.27 | **4.20** (1/6 failed) | 4.24 |
| 1 GiB, 1 Gbit/s | **8.58** | **8.59** | 8.95 | **8.57** | 8.89 |

| | VELOCITY | aria2 | curl |
|---|---|---|---|
| memory, 1 GiB download | 21 MB | 31 MB | 10 MB |
| data re-sent after a crash + resume | 1.06× | 1.48× | 1.00× ¹ |

What this shows:

* On servers that throttle each connection, VELOCITY (like aria2) is **5–8×
  faster than curl or a browser**.
* When your line is the limit, every tool is within ~2 %: no download
  manager can beat a full pipe, and VELOCITY does not pretend to.
* VELOCITY's adaptive mode is **slower than aria2 with 16 connections** on
  throttling servers (3.06 vs 2.18 s): it starts at 2 connections and only
  adds more when it measures a gain, to avoid hammering servers that don't
  need it. The fixed 8-connection mode is close to aria2.
* Resume re-sends little data while trusting only bytes that were safely
  written to disk. ¹ curl resumes from the file size, which is faster but
  can keep corrupt bytes after a crash.

On a real 4–6 Mbit/s Windows line, a 22.6 MiB GitHub download took 34 s at 6
Mbit/s; repeated runs on that line varied widely with network conditions.
IDM, XDM and Motrix were not benchmarked: they have no unattended command
line for repeatable timed runs.

## Licensing of bundled tools

VELOCITY's own code is MIT. Optional sidecars keep their licenses:
**yt-dlp** (Unlicense) and **FFmpeg** (the release script fetches an **LGPL**
build; if you substitute a GPL build, the distributed bundle must comply with
the GPL). FFmpeg is invoked as a separate process and never linked.

## Responsible use

Download only content you are authorized to access and save. VELOCITY does
not circumvent DRM, paywalls or access controls, and does not bypass rate
limits — it backs off when a server asks it to.
