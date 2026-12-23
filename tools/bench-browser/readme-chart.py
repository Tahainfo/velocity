#!/usr/bin/env python3
"""Draw the README benchmark chart from the raw results (light + dark SVG).

Usage: python3 tools/bench-browser/readme-chart.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = json.loads((ROOT / "benchmarks/results/phase2-competitive/results.json").read_text())
MED = {s["tool"]: s["median_s"] for s in DATA["summary"] if s["profile"] == "comp-per-conn-capped"}
ROWS = [
    ("aria2, 16 connections", "aria2-x16"),
    ("VELOCITY, 8 connections", "velocity-fixed-8"),
    ("VELOCITY, adaptive", "velocity-adaptive"),
    ("curl", "curl"),
    ("Chrome", "chrome-native"),
]
THEMES = {
    "light": dict(bg="#fcfcfb", ink="#0b0b0b", sub="#52514e", hero="#2a78d6", rest="#a9a79f", axis="#c3c2b7"),
    "dark": dict(bg="#1a1a19", ink="#ffffff", sub="#c3c2b7", hero="#3987e5", rest="#6f6d67", axis="#383835"),
}
W, X0, X1, TOP, STEP, BAR = 860, 220, 780, 92, 42, 22
H = TOP + STEP * len(ROWS) + 34
FONT = "font-family=\"-apple-system,'Segoe UI',Helvetica,Arial,sans-serif\""

for name, c in THEMES.items():
    top = max(MED[k] for _, k in ROWS)
    o = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" {FONT}>',
        "<title>Seconds to download 25 MiB when the server caps each connection at 12 Mbit/s: "
        + ", ".join(f"{l} {MED[k]:.2f}" for l, k in ROWS) + "</title>",
        f'<rect width="{W}" height="{H}" rx="8" fill="{c["bg"]}"/>',
        f'<text x="24" y="36" font-size="18" font-weight="600" fill="{c["ink"]}">'
        "When a server throttles each connection, parallel downloads win</text>",
        f'<text x="24" y="60" font-size="14" fill="{c["sub"]}">'
        "Seconds to download 25 MiB, 12 Mbit/s per connection (median of 6 runs, lower is better)</text>",
        f'<line x1="{X0}" x2="{X0}" y1="{TOP - 6}" y2="{TOP + STEP * len(ROWS) - 14}" stroke="{c["axis"]}"/>',
    ]
    for i, (label, key) in enumerate(ROWS):
        y, w = TOP + i * STEP, (X1 - X0) * MED[key] / top
        hero = key.startswith("velocity")
        fill, weight = (c["hero"], 600) if hero else (c["rest"], 400)
        o += [
            f'<text x="{X0 - 12}" y="{y + 16}" font-size="14" text-anchor="end" font-weight="{weight}" fill="{c["ink"]}">{label}</text>',
            f'<path d="M{X0} {y}h{w - 4:.1f}a4 4 0 0 1 4 4v{BAR - 8}a4 4 0 0 1-4 4h-{w - 4:.1f}z" fill="{fill}"/>',
            f'<text x="{X0 + w + 8:.1f}" y="{y + 16}" font-size="14" font-weight="{weight}" fill="{c["ink"]}">{MED[key]:.2f} s</text>',
        ]
    o += [f'<text x="24" y="{H - 14}" font-size="12" fill="{c["sub"]}">Local lab, not a live website. Raw data: benchmarks/results/phase2-competitive</text>', "</svg>"]
    (ROOT / f"docs/assets/benchmark-{name}.svg").write_text("\n".join(o) + "\n", encoding="utf-8")
