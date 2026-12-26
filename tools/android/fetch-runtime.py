#!/usr/bin/env python3
"""Prepare the programs that the Android app carries.

Python is built from source by build-python.py; its results are expected in
tools/android/python/<abi>.tar.xz (CI builds them, or run that script).

FFmpeg, QuickJS and the Python packages Cryptodome and mutagen come from the
youtubedl-android project (built from Termux packages), at a pinned commit, so
git itself checks the content. yt-dlp is the official release, checked against
its SHA2-256SUMS. Only these programs are used, not the Kotlin library around them.

Android lets an app run programs only from the folder it extracts lib*.so files
to; that is why programs and archives get such names. The archives are written
again without symbolic links, which java.util.zip cannot read; a SYMLINKS file
lists them instead.
"""
import hashlib
import io
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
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
PYTHON = "python3.14"
SKIP_PYTHON = {"test", "idlelib", "tkinter", "turtledemo", "ensurepip", "pydoc_data", "debpython", "__pycache__"}
# parts of Android itself
SYSTEM = {"libc.so", "libm.so", "libdl.so", "liblog.so", "libandroid.so"}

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


def needed(file: pathlib.Path) -> set[str]:
    """Libraries that a program or library asks for."""
    out = subprocess.run(["readelf", "-dW", file], check=True, capture_output=True, text=True).stdout
    return set(re.findall(r"\(NEEDED\).*\[(.+)\]", out))


def is_elf(file: pathlib.Path) -> bool:
    with file.open("rb") as f:
        return f.read(4) == b"\x7fELF"


def python_files(abi: str, work: pathlib.Path, old_zip: pathlib.Path, ffmpeg: list[pathlib.Path]) -> pathlib.Path:
    """Unpack the Python that was built for `abi` and keep what the app needs."""
    built, tree = work / f"built-{abi}", work / f"python-{abi}"
    archive = pathlib.Path(__file__).resolve().parent / "python" / f"{abi}.tar.xz"
    if not archive.is_file():
        sys.exit(f"{archive} is missing: run tools/android/build-python.py {abi} tools/android/python")
    with tarfile.open(archive) as tar:
        tar.extractall(built, filter="tar")
    skip = lambda _, names: [n for n in names if n in SKIP_PYTHON or n.startswith("config-") or n.endswith(SKIP)]
    lib = tree / "usr/lib"
    shutil.copytree(built / "usr/lib" / PYTHON, lib / PYTHON, ignore=skip)
    shutil.copytree(built / "usr/etc/tls", tree / "usr/etc/tls")
    shutil.copy(built / "usr/bin" / PYTHON, tree / "python")

    # Cryptodome and mutagen do not depend on the version of Python
    site = lib / PYTHON / "site-packages"
    old_libs = set()
    with zipfile.ZipFile(old_zip) as z:
        for i in z.infolist():
            _, found, name = i.filename.partition("/site-packages/")
            if found and name and not i.is_dir() and not name.endswith(SKIP):
                (site / name).parent.mkdir(parents=True, exist_ok=True)
                (site / name).write_bytes(z.read(i))
            if re.fullmatch(r"usr/lib/[^/]+", i.filename):
                old_libs.add(i.filename.rsplit("/", 1)[1])

    # Only the libraries that something asks for, each under the name asked for.
    # FFmpeg finds some of its libraries in the folder of Python.
    own = {f.name for f in ffmpeg}
    queue = set().union(*(needed(f) for f in ffmpeg if is_elf(f))) & old_libs - own
    queue |= needed(tree / "python").union(*(needed(f) for f in tree.rglob("*.so")))
    while queue:
        name = queue.pop()
        if name in SYSTEM or (lib / name).exists():
            continue
        source = built / "usr/lib" / name
        if not source.exists():
            sys.exit(f"{abi}: library {name} is missing")
        shutil.copy(source.resolve(), lib / name)
        queue |= needed(source)
    if abi == ABIS[0]:
        shutil.copytree(built / "licenses", APP / "assets/licenses/python", dirs_exist_ok=True)
    return tree


def pack(tree: pathlib.Path, dst: pathlib.Path) -> None:
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
        for f in sorted((tree / "usr").rglob("*")):
            if f.is_symlink():
                sys.exit(f"{f}: unexpected link")
            if f.is_file():
                out.write(f, f.relative_to(tree))
    print(f"{dst.relative_to(APP)}: {dst.stat().st_size / 1e6:.1f} MB")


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
            (lib / "libqjs.so", "libvqjs.so"),
            (ff / "libffmpeg.so", "libvffmpeg.so"),
            (ff / "libffprobe.so", "libvffprobe.so"),
        ):
            (out / name).write_bytes(src.read_bytes())
        repack(ff / "libffmpeg.zip.so", out / "libvffmpeg.zip.so")
        libs = work / f"ffmpeg-{abi}"
        with zipfile.ZipFile(out / "libvffmpeg.zip.so") as z:
            z.extractall(libs)
        ffmpeg = [ff / "libffmpeg.so", ff / "libffprobe.so", *(f for f in (libs / "usr/lib").iterdir() if f.is_file())]
        tree = python_files(abi, work, lib / "libpython.zip.so", ffmpeg)
        shutil.copy(tree / "python", out / "libvpython.so")
        pack(tree, out / "libvpython.zip.so")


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
