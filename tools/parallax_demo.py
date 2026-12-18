#!/usr/bin/env python3
"""Generate a synthetic layered scene for parallax_render.py.

Writes sky/mountains/meadow/foreground RGBA layers, a reference composite
(the identity frame the layers must reproduce) and a scene.json into the
given directory. Everything is drawn with numpy, deterministically.

Usage:
  python3 tools/parallax_demo.py out-dir [--preset dolly_zoom]
"""
import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parallax_render as pr  # noqa: E402

W, H = 640, 360


def sky_layer():
    t = (np.linspace(0, 1, H, dtype=np.float32) ** 1.4)[:, None, None]
    top = np.array([27, 42, 82], np.float32)[None, None, :]
    horizon = np.array([232, 160, 106], np.float32)[None, None, :]
    grad = top * (1 - t) + horizon * t
    out = np.zeros((H, W, 4), np.uint8)
    out[:, :, :3] = np.broadcast_to(grad, (H, W, 3))
    out[:, :, 3] = 255
    rng = np.random.default_rng(11)
    for _ in range(90):
        y, x = int(rng.integers(0, 150)), int(rng.integers(0, W))
        out[y:y + 2, x:x + 2, :3] = (240, 245, 255)
    return out


def ridge_fill(peaks, base_y, color):
    xs = np.linspace(0, W, W)
    px = np.array([p[0] for p in peaks], np.float32)
    py = np.array([p[1] for p in peaks], np.float32)
    top = np.interp(xs, px, py).astype(int)
    out = np.zeros((H, W, 4), np.uint8)
    for x in range(W):
        out[top[x]:base_y, x, :3] = color
        out[top[x]:base_y, x, 3] = 255
    return out, top


def mountains_layer():
    peaks = [(0, 210), (90, 120), (170, 185), (260, 95), (340, 175), (430, 130), (520, 195), (640, 150)]
    out, top = ridge_fill(peaks, 300, (58, 63, 102))
    for cx, cy in [(90, 120), (260, 95), (430, 130)]:
        for dy in range(0, 26):
            half = max(1, int(26 * (dy / 26) * 0.9))
            y = cy + dy
            out[y, cx - half:cx + half + 1, :3] = (223, 232, 245)
            out[y, cx - half:cx + half + 1, 3] = 255
    return out


def meadow_sun_layer():
    out = np.zeros((H, W, 4), np.uint8)
    yy, xx = np.mgrid[0:H, 0:W]
    sun = (xx - 440) ** 2 + (yy - 118) ** 2 <= 42 ** 2
    out[sun, :3] = (255, 210, 122)
    out[sun, 3] = 255
    halo = (xx - 440) ** 2 + (yy - 118) ** 2 <= 58 ** 2
    out[halo & ~sun, :3] = (255, 183, 106)
    out[halo & ~sun, 3] = 255
    top = (292 + 8 * np.sin(np.arange(W) * 0.03)).astype(int)
    for x in range(W):
        g = np.linspace(0, 1, H - top[x], dtype=np.float32)[:, None]
        col = (np.array([63, 122, 58], np.float32) * (1 - g) + np.array([39, 77, 38], np.float32) * g)
        out[top[x]:, x, :3] = col.astype(np.uint8)
        out[top[x]:, x, 3] = 255
    return out


def foreground_layer():
    out = np.zeros((H, W, 4), np.uint8)
    top = (322 + 10 * np.sin(np.arange(W) * 0.021 + 1.3)).astype(int)
    for x in range(W):
        out[top[x]:, x, :3] = (20, 34, 15)
        out[top[x]:, x, 3] = 255
    yy, xx = np.mgrid[0:H, 0:W]
    for cx, cy, r in [(80, 318, 26), (560, 330, 34), (300, 338, 20)]:
        bush = (xx - cx) ** 2 + (yy - cy) ** 2 <= r ** 2
        out[bush, :3] = (26, 46, 20)
        out[bush, 3] = 255
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("out_dir")
    ap.add_argument("--preset", default="figure8_loop")
    args = ap.parse_args()
    base = Path(args.out_dir)
    layers_dir = base / "layers"
    layers_dir.mkdir(parents=True, exist_ok=True)
    specs = [
        ("sky.png", 12.0, False, sky_layer()),
        ("mountains.png", 8.0, False, mountains_layer()),
        ("meadow_sun.png", 5.0, True, meadow_sun_layer()),
        ("foreground.png", 2.2, False, foreground_layer()),
    ]
    cfg_layers = []
    loaded = []
    for name, z, subject, img in specs:
        pr.write_png(layers_dir / name, img)
        cfg_layers.append({"file": f"layers/{name}", "z": z, "subject": subject})
        loaded.append({"z": z, "subject": subject, "rgba": pr.to_rgba(img)})
    cfg = {
        "width": W, "height": H, "fps": 30, "duration_s": 3.0,
        "preset": args.preset, "strength": 1.3,
        "layers": cfg_layers,
    }
    loaded.sort(key=lambda l: -l["z"])
    reference = pr.composite(loaded, cfg, W, H, 0.0, identity=True)
    pr.write_png(base / "reference.png", reference)
    (base / "scene.json").write_text(json.dumps(cfg, indent=2) + "\n")
    print(f"wrote {len(specs)} layers, reference.png and scene.json to {base}")
    print("render: python3 tools/parallax_render.py --config "
          f"{base}/scene.json --verify {base}/reference.png --out {base}/parallax.mp4")


if __name__ == "__main__":
    main()
