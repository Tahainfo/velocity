# Third-party software in the Windows installers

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
