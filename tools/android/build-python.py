#!/usr/bin/env python3
"""Build Python for Android from source: build-python.py <abi> <output folder>

Uses the package recipes of Termux at a pinned commit, in its build container at
a pinned digest. Each recipe names the exact version of its source and the
checksum, and stops if they differ. Needs Linux with Docker; takes a while.

The result, <abi>.tar.xz, holds usr/ with Python and its libraries, and
licenses/ with the license of every package in it. fetch-runtime.py puts the
needed part into the app.
"""
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

RECIPES = "https://github.com/termux/termux-packages"
COMMIT = "6f33d420d7071d3ae03abe24ceaba20b5535b69d"
IMAGE = "ghcr.io/termux/package-builder@sha256:670ab362bcc1d35872370544e2df3d413fb227c9ac15bbb28caa88eb65938dd8"
# libc++ is for FFmpeg, which finds some of its libraries in the folder of Python
PACKAGES = ["python", "libc++"]
# what the pinned recipes must say; the site in handoff section 7 refuses older ones
EXPECTED = {"python": "3.14.11", "openssl": "1:4.1.1"}
ARCH = {"arm64-v8a": "aarch64", "armeabi-v7a": "arm", "x86_64": "x86_64"}
PREFIX = "data/data/com.termux/files/usr"


def run(*args, **kw):
    print("+", *args, flush=True)
    return subprocess.run([str(a) for a in args], check=True, **kw)


def package_files(debs: pathlib.Path) -> dict[str, pathlib.Path]:
    return {f.name.split("_")[0]: f for f in sorted(debs.glob("*.deb"))}


def depends(deb: pathlib.Path) -> list[str]:
    out = subprocess.run(["dpkg-deb", "-f", str(deb), "Depends"], check=True, capture_output=True, text=True).stdout
    return [m[0] for part in out.split(",") if (m := re.match(r"[^\s(|]+", part.strip()))]


def main(abi: str, out: pathlib.Path) -> None:
    arch = ARCH[abi]
    out.mkdir(parents=True, exist_ok=True)
    work = pathlib.Path(tempfile.mkdtemp(prefix="velocity-python-"))
    recipes = work / "recipes"
    recipes.mkdir()
    git = lambda *a: run("git", "-C", recipes, *a)
    git("init", "-q")
    git("fetch", "-q", "--depth", "1", RECIPES, COMMIT)
    git("checkout", "-q", "FETCH_HEAD")
    for name, want in EXPECTED.items():
        text = (recipes / "packages" / name / "build.sh").read_text()
        got = re.search(r'^TERMUX_PKG_VERSION=\(?\s*"?([^"\s)]+)', text, re.M)[1]
        if got != want:
            sys.exit(f"{name}: the recipe builds {got}, expected {want}")

    run("docker", "pull", "-q", IMAGE)
    # no -I: every dependency is built here too, not downloaded ready-made
    run("./scripts/run-docker.sh", "./build-package.sh", "-a", arch, *PACKAGES, cwd=recipes,
        env=os.environ | {"TERMUX_BUILDER_IMAGE_NAME": IMAGE})

    files = package_files(recipes / "output")
    tree, queue, used = work / "tree", [*PACKAGES], {}
    while queue:
        name = queue.pop()
        if name in used:
            continue
        if name not in files:
            sys.exit(f"{name}: needed, but not built")
        used[name] = files[name]
        queue += depends(files[name])
        run("dpkg-deb", "-x", files[name], tree)
    print("packages:", *sorted(f.name for f in used.values()), sep="\n  ")

    usr = tree / PREFIX
    # common licenses are links into a package that Python does not depend on
    shutil.copytree(recipes / "packages/termux-licenses/LICENSES", usr / "share/LICENSES", dirs_exist_ok=True)
    result = out / f"{abi}.tar.xz"
    with tarfile.open(result, "w:xz") as tar:
        for part in ("bin/python3.14", "lib", "etc/tls"):
            tar.add(usr / part, f"usr/{part}")
        for name in sorted(used):
            texts = [f for f in sorted((usr / "share/doc" / name).glob("*")) if f.is_file()]
            texts = [f for f in texts if re.match(r"copyright|licen[cs]e|copying", f.name, re.I)] or texts
            # a part of another package is covered by the license of that package
            whole = next((f.parent.name for f in recipes.glob(f"packages/*/{name}.subpackage.sh")), None)
            if not texts and whole not in used:
                sys.exit(f"{name}: no license text found")
            for f in texts:
                tar.add(f.resolve(), f"licenses/{name}-{f.name}")
                print("license:", name, f.name)
    print(f"{result}: {result.stat().st_size / 1e6:.1f} MB")
    shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ARCH:
        sys.exit(__doc__)
    main(sys.argv[1], pathlib.Path(sys.argv[2]))
