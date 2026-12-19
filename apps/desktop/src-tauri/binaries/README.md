# Sidecar binaries (not committed)

Optional bundled tools. Tauri expects target-triple suffixed names, e.g.

    yt-dlp-x86_64-pc-windows-msvc.exe
    ffmpeg-x86_64-pc-windows-msvc.exe
    ffprobe-x86_64-pc-windows-msvc.exe

Fetch them with `tools/release-builder/fetch-sidecars.ps1`, which verifies
SHA-256 checksums published by each project, then build with

    pnpm tauri build --config src-tauri/tauri.sidecars.conf.json

Without sidecars VELOCITY uses yt-dlp / FFmpeg from Settings or from PATH.
See docs/SECURITY.md and LICENSE notes in README for licensing obligations
(FFmpeg LGPL/GPL builds, yt-dlp Unlicense).
