#!/usr/bin/env python3
"""Draws the VELOCITY logo: five lanes, like parallel connections, that form a
V pointing down. Writes every icon file of the desktop and Android apps.

Needs rsvg-convert, Pillow and `pnpm install` in apps/desktop (for icon.icns).
"""
import shutil
import subprocess
import tempfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
ICONS = ROOT / "apps/desktop/src-tauri/icons"
RES = ROOT / "apps/desktop/src-tauri/gen/android/app/src/main/res"
BLUE, INK, WHITE = "#5CB0FA", "#0D1115", "#FFFFFF"

# x, y, height of each lane on a 512 grid; all are 50 wide
W, R = 50, 11
LANES = [(87, 116, 158), (159, 166, 190), (231, 228, 196), (303, 166, 190), (375, 116, 158)]


def svg(body, view="0 0 512 512"):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}">{body}</svg>\n'


def rects(lanes, w, r, colour):
    return "".join(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{colour}"/>' for x, y, h in lanes)


MARK = rects(LANES, W, R, INK)
TILE = svg(f'<rect x="12" y="12" width="488" height="488" rx="108" fill="{BLUE}"/>{MARK}')
ROUND = svg(f'<circle cx="256" cy="256" r="244" fill="{BLUE}"/><g transform="translate(256 262) scale(.84) translate(-256 -256)">{MARK}</g>')

# Drawn on whole pixels, or the lanes blur into each other.
SMALL = {
    16: (3, 0, [(1, 3, 6), (4, 5, 6), (7, 7, 6), (10, 5, 6), (13, 3, 6)], 2),
    20: (4, 0, [(3, 4, 7), (6, 6, 8), (9, 9, 8), (12, 6, 8), (15, 4, 7)], 2),
    24: (5, 0, [(3, 5, 8), (7, 7, 10), (11, 10, 10), (15, 7, 10), (19, 5, 8)], 2),
    32: (7, 0.5, [(5, 7, 10), (10, 10, 12), (15, 14, 12), (20, 10, 12), (25, 7, 10)], 3),
}


def small(size):
    radius, r, lanes, w = SMALL[size]
    return svg(f'<rect width="{size}" height="{size}" rx="{radius}" fill="{BLUE}"/>{rects(lanes, w, r, INK)}', f"0 0 {size} {size}")


def png(source, size, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), "-o", str(out)], input=source.encode(), check=True)


def any_size(size):
    return small(size) if size in SMALL else TILE


def vector(dp, view, scale, colour):
    """An Android vector of the mark, centred by the middle of its shape."""
    def lane(x, y, h):
        s = scale
        cx = lambda v: round(view / 2 + (v - 256) * s, 2)
        cy = lambda v: round(view / 2 + (v - 270) * s, 2)
        k, a, b, c, d = round(R * s, 2), cx(x), cx(x + W), cy(y), cy(y + h)
        return (f"M{round(a + k, 2)},{c}H{round(b - k, 2)}a{k},{k} 0,0 1,{k} {k}V{round(d - k, 2)}a{k},{k} 0,0 1,-{k} {k}"
                f"H{round(a + k, 2)}a{k},{k} 0,0 1,-{k} -{k}V{round(c + k, 2)}a{k},{k} 0,0 1,{k} -{k}z")
    path = "".join(lane(*lane_) for lane_ in LANES)
    return f'''<?xml version="1.0" encoding="utf-8"?>
<!-- made by tools/brand/make-icons.py -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="{dp}dp" android:height="{dp}dp"
    android:viewportWidth="{view}" android:viewportHeight="{view}">
    <path android:fillColor="{colour}" android:pathData="{path}" />
</vector>
'''


def desktop():
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        png(TILE, 1024, t / "logo.png")
        subprocess.run(["pnpm", "tauri", "icon", str(t / "logo.png"), "-o", str(t / "out")], cwd=ROOT / "apps/desktop", check=True, stdout=subprocess.DEVNULL)
        shutil.copy(t / "out/icon.icns", ICONS / "icon.icns")
        frames = []
        for s in (16, 20, 24, 32, 40, 48, 64, 128, 256):
            png(any_size(s), s, t / f"{s}.png")
            frames.append(Image.open(t / f"{s}.png").convert("RGBA"))
        frames[-1].save(ICONS / "icon.ico", sizes=[f.size for f in frames], append_images=frames[:-1])
    for name, s in {"32x32": 32, "64x64": 64, "128x128": 128, "128x128@2x": 256, "icon": 512, "StoreLogo": 50}.items():
        png(any_size(s), s, ICONS / f"{name}.png")
    for s in (30, 44, 71, 89, 107, 142, 150, 284, 310):
        png(any_size(s), s, ICONS / f"Square{s}x{s}Logo.png")


def android():
    for old in RES.glob("mipmap-*/ic_launcher_foreground.png"):
        old.unlink()
    for density, s in {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}.items():
        png(TILE, s, RES / f"mipmap-{density}/ic_launcher.png")
        png(ROUND, s, RES / f"mipmap-{density}/ic_launcher_round.png")
    # launchers show the middle 72 of 108 and may cut it to a circle
    (RES / "drawable/ic_launcher_foreground.xml").write_text(vector(108, 108, 0.128, INK))
    (RES / "drawable/ic_notification.xml").write_text(vector(24, 24, 0.0585, WHITE))
    (RES / "mipmap-anydpi-v26/ic_launcher.xml").write_text('''<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@color/ic_launcher_background"/>
  <foreground android:drawable="@drawable/ic_launcher_foreground"/>
  <monochrome android:drawable="@drawable/ic_launcher_foreground"/>
</adaptive-icon>
''')
    (RES / "values/ic_launcher_background.xml").write_text(f'''<?xml version="1.0" encoding="utf-8"?>
<resources>
  <color name="ic_launcher_background">{BLUE}</color>
</resources>
''')


if __name__ == "__main__":
    for copy in ("docs/assets/logo.svg", "apps/desktop/public/logo.svg"):
        (ROOT / copy).write_text(TILE)
    desktop()
    android()
