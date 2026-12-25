#!/usr/bin/env python3
"""Prepare the programs that the Android app carries.

Python, FFmpeg and QuickJS for Android come from the youtubedl-android project
(built from Termux packages), at a pinned commit, so git itself checks the
content. yt-dlp is the official release, checked against its SHA2-256SUMS.
Only these programs are used, not the Kotlin library around them.

Android lets an app run programs only from the folder it extracts lib*.so files
to; that is why programs and archives get such names. The archives are written
again without symbolic links, which java.util.zip cannot read; a SYMLINKS file
lists them instead.
"""
import hashlib
import io
import pathlib
import stat
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

REPO = "https://github.com/yausername/youtubedl-android"
COMMIT = "d725d5c9a18c3a99a13ee0308bf78275dc310760"
YTDLP = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/"
ABIS = ("arm64-v8a", "armeabi-v7a", "x86_64")
# not needed at run time: development files and the terminal/GUI parts of Python
SKIP = (".a", ".la", ".pc", ".h")

APP = pathlib.Path(__file__).resolve().parents[2] / "apps/desktop/src-tauri/gen/android/app/src/main"


def get(url: str) -> bytes:
    """Busy servers answer 429 or 503 now and then: wait and ask again."""
    for wait in (10, 20, 40, 80, None):
        try:
            return urllib.request.urlopen(url, timeout=60).read()
        except OSError as e:
            if wait is None:
                raise
            print(f"{url}: {e}, again in {wait} s")
            time.sleep(wait)
    raise AssertionError


def repack(src: pathlib.Path, dst: pathlib.Path) -> None:
    links = []
    with zipfile.ZipFile(src) as zin, zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
        for i in zin.infolist():
            if i.is_dir() or i.filename.endswith(SKIP):
                continue
            data = zin.read(i)
            if stat.S_ISLNK(i.external_attr >> 16):
                links.append(f"{i.filename}\t{data.decode()}")
            else:
                out.writestr(i.filename, data)
        out.writestr("SYMLINKS", "\n".join(links))
    print(f"{dst.relative_to(APP)}: {dst.stat().st_size >> 20} MB, {len(links)} links")


def fetch_native(work: pathlib.Path) -> None:
    git = lambda *a: subprocess.run(["git", "-C", work, *a], check=True)
    git("init", "-q")
    git("fetch", "-q", "--depth", "1", REPO, COMMIT)
    git("checkout", "-q", "FETCH_HEAD")
    for abi in ABIS:
        lib, ff = (work / m / "src/main/jniLibs" / abi for m in ("library", "ffmpeg"))
        out = APP / "jniLibs" / abi
        out.mkdir(parents=True, exist_ok=True)
        for src, name in (
            (lib / "libpython.so", "libvpython.so"),
            (lib / "libqjs.so", "libvqjs.so"),
            (ff / "libffmpeg.so", "libvffmpeg.so"),
            (ff / "libffprobe.so", "libvffprobe.so"),
        ):
            (out / name).write_bytes(src.read_bytes())
        repack(lib / "libpython.zip.so", out / "libvpython.zip.so")
        repack(ff / "libffmpeg.zip.so", out / "libvffmpeg.zip.so")


def licenses(work: pathlib.Path) -> None:
    out = APP / "assets/licenses"
    out.mkdir(parents=True, exist_ok=True)
    root = pathlib.Path(__file__).resolve().parents[2]
    (out / "GPL-3.0.txt").write_bytes((work / "LICENSE").read_bytes())
    for name in ("LICENSE", "THIRD_PARTY_NOTICES.md"):
        (out / name).write_bytes((root / name).read_bytes())
    url = "https://raw.githubusercontent.com/yt-dlp/yt-dlp/master/THIRD_PARTY_LICENSES.txt"
    (out / "YT-DLP-THIRD-PARTY-LICENSES.txt").write_bytes(get(url))


def fetch_ytdlp() -> None:
    data = get(YTDLP + "yt-dlp")
    sums = dict(reversed(line.split()) for line in get(YTDLP + "SHA2-256SUMS").decode().splitlines() if line.strip())
    if hashlib.sha256(data).hexdigest() != sums["yt-dlp"]:
        sys.exit("yt-dlp: checksum mismatch")
    (APP / "assets").mkdir(exist_ok=True)
    # The release is a zip after a "#!" line. Unpacked files start much faster.
    with zipfile.ZipFile(io.BytesIO(data)) as zin, zipfile.ZipFile(APP / "assets/ytdlp.zip", "w", zipfile.ZIP_DEFLATED) as out:
        for i in zin.infolist():
            if not i.is_dir():
                out.writestr(i.filename, zin.read(i))
        version = {}
        exec(zin.read("yt_dlp/version.py"), version)
    print("yt-dlp", version["__version__"], "verified")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as d:
        fetch_native(pathlib.Path(d))
        licenses(pathlib.Path(d))
    fetch_ytdlp()
