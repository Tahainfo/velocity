<div align="center">

<img src="docs/assets/logo.svg" alt="" width="96">

# VELOCITY

**A fast, crash-safe download manager for Windows and Android, with video support built in.**

Rust engine · Tauri 2 + React interface · MIT licensed

[Screenshots](#screenshots) · [Benchmarks](#benchmarks) · [Install](#install) · [Documentation](#documentation) · [Roadmap](docs/ROADMAP.md)

<img src="docs/screenshots/dashboard.png" alt="VELOCITY dashboard on the desktop: 12.2 MB/s over 16 connections, with four downloads running" width="860">

</div>

## Why VELOCITY

A browser downloads a file over one connection. If the server limits the speed of each connection, most of your line sits idle. If the transfer is interrupted, you may have to start again.

VELOCITY opens several connections, keeps adding more only while they make the download faster, and saves its progress four times per second so a crash costs you almost nothing.

| | Browser or curl | VELOCITY |
|---|---|---|
| Server caps each connection | Stuck at that cap | **5.7–7.6× faster** in our lab |
| Crash or forced shutdown | Depends on the tool and server | Resumes from verified data (1.6 % or less re-sent in our last Windows runs) |
| Dropped connections, server errors | curl does not retry by default | Retries only the missing part |
| Server says "too many requests" | – | Backs off automatically |
| File changed on the server mid-download | Not always detected | Detected, download refused |
| Video pages, HLS, DASH | Not supported | Format picker, audio-only, merge without re-encoding |

## Screenshots

### Windows

| Downloads, light theme | Video: choose the quality |
|---|---|
| <img src="docs/screenshots/downloads-light.png" alt="Downloads screen in the light theme with four running and two finished downloads" width="420"> | <img src="docs/screenshots/extractor.png" alt="Video screen with a picture of the video and qualities from 480p to 2160p" width="420"> |

### Android

| Downloads | Light theme | Video |
|---|---|---|
| <img src="docs/screenshots/android-downloads.jpg" alt="Downloads screen on Android with one running download" width="270"> | <img src="docs/screenshots/android-light.jpg" alt="Dashboard on Android in the light theme with finished downloads" width="270"> | <img src="docs/screenshots/android-video.jpg" alt="Video screen on Android with a choice of qualities" width="270"> |

The desktop pictures show the app's interface and engine with demo files from a local server, without the window frame. The Android pictures come from an automated test on an emulator.

## Benchmarks

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/benchmark-dark.svg">
  <img src="docs/assets/benchmark-light.svg" alt="Bar chart, seconds to download 25 MiB with 12 Mbit/s per connection: aria2 2.18, VELOCITY 8 connections 2.30, VELOCITY adaptive 3.06, curl 17.47, Chrome 17.50" width="860">
</picture>

Median time in seconds, lower is better. **Bold** is within 2 % of the fastest.

| Scenario | VELOCITY adaptive | VELOCITY 8 conn. | aria2 16 conn. | curl | Chrome |
|---|--:|--:|--:|--:|--:|
| Server caps each connection at 12 Mbit/s | 3.06 | 2.30 | **2.18** | 17.47 | 17.50 |
| Server refuses more than 4 connections | 5.78 | **4.77** | 4.92 | 17.47 | – |
| 4 downloads at once | 9.39 | **8.76** | **8.71** | 17.71 | – |
| 1 MiB file, 30 ms latency | **0.073** | **0.074** | 0.089 | 0.075 | 0.101 |
| 50 MiB on a 100 Mbit/s line | **4.22** | **4.25** | **4.25** | **4.20** | **4.24** |
| 1 GiB on a 1 Gbit/s line | **8.58** | **8.59** | 8.95 | **8.57** | 8.89 |
| 25 MiB, 200 ms latency, 30 Mbit/s | 7.31 | 7.38 | **7.29** | **7.15** | **7.19** |
| 20 % dropped connections, 5 % errors | **4.23** | **4.27** | **4.27** | **4.20** ¹ | **4.24** |

| Resources | VELOCITY | aria2 16 conn. | curl |
|---|--:|--:|--:|
| Peak memory, 50 MiB download | 9–11 MB | 31 MB | 10 MB |
| Peak memory, 1 GiB download | 21–22 MB | 31 MB | 10 MB |
| Data transferred after a kill and resume | 1.06× ² | 1.48× | 1.00× |

¹ 1 of 6 curl runs failed; its median covers the runs that finished. ² Measured in a later run, after checkpoints became more frequent.

**How to read this**

- **Throttled servers are where a download manager pays off.** VELOCITY and aria2 both leave single-connection tools far behind.
- **When your own line is the limit, every tool is about equal.** Nothing can go faster than a full line.
- **Version 0.4.1 (not published yet) is faster where a server refuses more than 4 connections.** In a later run in the same lab, 25 MiB took the adaptive mode 4.82 s instead of 5.46 s. The table above was measured before that and compares all tools in one session.
- **aria2 is faster than VELOCITY's adaptive mode on throttled servers.** It opens 16 connections at once, while VELOCITY starts at 2 and adds more as they prove useful. The fixed 8-connection mode nearly closes the gap.

These numbers come from a controlled lab: a 2-core Linux VM and a local server that simulates each network, 5 to 10 runs per tool, every file checked with SHA-256. They are not measurements of live websites, where results depend on your line and the server. IDM, XDM and Motrix were not tested. The method, p95 values and raw data are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Features

**Downloads**
- Parallel connections with work stealing: an idle connection takes over half of the largest unfinished part
- Adaptive connection count, with every decision and its reason shown in the Performance screen
- Pause, resume and crash recovery
- Queue, history and simultaneous downloads

**Video**, through [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org)
- Shows only the formats that really exist for a video
- Playlists, channels and podcast feeds: choose the videos and queue them all in one quality
- Explains why a page cannot be downloaded, and what to try next
- Audio-only, video-only or merged output, without re-encoding
- HLS and DASH streams

**Safety**
- Checks server responses, file size and optional SHA-256, and never overwrites an existing file
- Blocks access to local and private network addresses by default, including through redirects and DNS
- Never runs a downloaded file

<img src="docs/screenshots/performance.png" alt="Performance screen showing throughput, connections, CPU, memory and scheduler decisions" width="860">

## Install

> **Status: 0.4.0 is the newest published pre-release.** 0.4.1 is prepared but not published yet. Every change is tested on Windows and Linux, and on Android 14 and 16 emulators.
>
> **Real devices:** test builds made shortly before 0.4.1 were checked on a Windows 10 PC with real HTTPS, YouTube, HLS and DASH downloads ([report](docs/WINDOWS_VALIDATION.md)), and on one Android 12 phone. The last fixes in 0.4.1 (three in the engine, two for Android) have only been tested automatically.

### Windows

1. Open the [Releases page](https://github.com/Tahainfo/velocity/releases) and download the latest `VELOCITY_..._x64-setup.exe`.
2. Run it. No administrator rights are needed, and yt-dlp and FFmpeg are included.

The installer is not code-signed yet, so Windows SmartScreen shows a warning: choose **More info**, then **Run anyway**. Checksums are listed with each release.

### Android

1. Open the [Releases page](https://github.com/Tahainfo/velocity/releases) on your phone and download the APK ending in `arm64-v8a` (`armeabi-v7a` for old 32-bit phones). It needs Android 7 or later.
2. Open the file. Android asks once to allow installs from your browser or file app.
3. Share a link from another app to VELOCITY, or paste it. Files are saved in `Download/VELOCITY`.

If you installed a test build before 0.3.0, uninstall it first: it was signed with a different key. Your downloaded files stay.

### Build from source

You need [Rust](https://rustup.rs) (MSVC), Node.js 22+, pnpm 10 and the Visual Studio C++ Build Tools. Builds from source also need yt-dlp and FFmpeg on your `PATH` for video.

```powershell
cd apps/desktop
pnpm install
pnpm tauri build    # creates the MSI and setup.exe installers
pnpm tauri dev      # or run it in development mode
```

### Command line

```powershell
cargo build --release -p velocity-benchmark
./target/release/velocity-dl get <url> --dir D:\Downloads
./target/release/velocity-dl media <url> --dir D:\Downloads --preset p720
```

## Known limits

- Tested on Windows 10 only. Windows 11 has not been tried.
- On Android, 32-bit phones have not been tried, and YouTube is checked only by hand.
- Some sites accept only browsers. The Windows version can open some of them that the Android version cannot.
- Speeds varied widely between runs on the one real, slow line we tested.
- Playlists list at most 500 items.
- Subtitle download has not been validated.
- Videos that require signing in are not supported.

## Documentation

| | |
|---|---|
| [Architecture](docs/ARCHITECTURE.md) | How the parts fit together |
| [Engine design](docs/ENGINE_DESIGN.md) | Work stealing, adaptive control, resume |
| [Benchmarks](docs/BENCHMARKS.md) | Method, full results, how to reproduce |
| [Security](docs/SECURITY.md) | Threat model and protections |
| [Android](docs/ANDROID.md) | Install, use, build and signing of the Android app |
| [Development](docs/DEVELOPMENT.md) | Setup, tests, Windows validation script |
| [API contracts](docs/API_CONTRACTS.md) | Commands between interface and core |

## Responsible use

Download only content you own or have permission to save, and respect the terms of the website it comes from. VELOCITY does not bypass DRM, paywalls, access controls or rate limits.

## Author

Created by **Taha Ismaili** ([@Tahainfo](https://github.com/Tahainfo)).

## License

[MIT](LICENSE) © 2026 Taha Ismaili. The installers include yt-dlp and FFmpeg, which have [their own licenses](THIRD_PARTY_NOTICES.md).
