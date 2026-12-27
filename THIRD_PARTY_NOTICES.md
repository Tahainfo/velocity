# Third-party software in the installers and APKs

## Interface

The interface uses the typeface Archivo (SIL Open Font License 1.1,
<https://github.com/Omnibus-Type/Archivo>).

## Web view

VELOCITY is built with Tauri (MIT or Apache 2.0). It contains a copy of its part
`wry` 0.58.2 with one change, described in `apps/desktop/src-tauri/patches/wry`.

## Windows

VELOCITY itself is MIT licensed (see `LICENSE`). The installers published on
GitHub Releases also contain these separate, unmodified programs. VELOCITY
starts them as external processes and does not link to them.

| Program | Files | License | Source code |
|---|---|---|---|
| FFmpeg (LGPL build by BtbN) | `ffmpeg.exe`, `ffprobe.exe` | LGPL v3 or later, text in `licenses/FFMPEG-LICENSE.txt` in the installation folder | <https://github.com/FFmpeg/FFmpeg>, build scripts: <https://github.com/BtbN/FFmpeg-Builds> |
| yt-dlp | `yt-dlp.exe` | Unlicense; the packaged executable includes GPL v3 or later components, text in `licenses/YT-DLP-THIRD-PARTY-LICENSES.txt` in the installation folder | <https://github.com/yt-dlp/yt-dlp> |

The exact versions, with checksums, are listed in the notes of each release.
You can replace any of these programs with your own copy in the installation
folder.

## Android

The APKs contain these separate programs, which VELOCITY starts as external
processes and does not link to. License texts are in `assets/licenses` inside
the APK. `tools/android/build-python.py` and `tools/android/fetch-runtime.py`
show where each comes from.

| Program | License | Source code |
|---|---|---|
| FFmpeg 7.1, built by Termux with x264, x265 and other libraries | GPL v3 or later | <https://github.com/FFmpeg/FFmpeg>, build recipes: <https://github.com/termux/termux-packages> |
| Python 3.14 with OpenSSL 4.1 and other libraries, built for VELOCITY from Termux's recipes | PSF License, Apache 2.0, GPL v3 (gdbm, readline) and others, texts in `assets/licenses/python` | <https://github.com/python/cpython>, <https://github.com/openssl/openssl>; the recipes name the source of each library: <https://github.com/termux/termux-packages> at the commit in `tools/android/build-python.py` |
| PyCryptodome and mutagen (Python packages) | BSD and public domain; GPL v2 or later | <https://github.com/Legrandin/pycryptodome>, <https://github.com/quodlibet/mutagen> |
| QuickJS | MIT | <https://bellard.org/quickjs/> |
| yt-dlp | Unlicense | <https://github.com/yt-dlp/yt-dlp> |

The Android builds of FFmpeg, QuickJS, PyCryptodome and mutagen are taken from
<https://github.com/yausername/youtubedl-android> (GPL v3); VELOCITY does not
use that project's own code.
