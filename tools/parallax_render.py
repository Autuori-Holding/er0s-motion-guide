#!/usr/bin/env python3
"""2.5D parallax renderer: pre-split RGBA layers -> one moving-camera MP4.

Port of the banana3-25d-parallax renderer idea to this repo, trimmed to what
runs here: numpy plus the standard library only (no OpenCV, no Pillow).
Layers must already be aligned to the reference frame; layer generation
(Nano Banana 3 inside Antigravity) and ECC re-alignment stay outside.

Config (scene.json):
  width, height   output size in pixels (even numbers, for yuv420p)
  fps, duration_s frame rate and length in seconds
  preset          push_in | pull_out | pan_drift | figure8_loop |
                  aerial_roll | dolly_zoom
  strength        camera travel scale (default 1.0)
  ping_pong       for push_in/pull_out/dolly_zoom: travel out and back
  layers          [{file, z, subject?}] with z = depth in metres from the
                  camera at rest; larger z is farther away. The layer with
                  the largest z is the opaque background. Exactly one layer
                  may carry subject=true (used by dolly_zoom); default is
                  the nearest layer.

Usage:
  python3 tools/parallax_render.py --config scene.json --out out.mp4
  python3 tools/parallax_render.py --config scene.json --out out.mp4 \
      --verify reference.png [--min-psnr 25]
  python3 tools/parallax_render.py --self-test
"""
import argparse
import binascii
import json
import math
import multiprocessing as mp
import struct
import subprocess
import sys
import zlib
from pathlib import Path

import numpy as np

PNG_SIG = b"\x89PNG\r\n\x1a\n"
CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}


def _chunk(ctype: bytes, data: bytes) -> bytes:
    crc = binascii.crc32(ctype + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)


def write_png(path, arr: np.ndarray) -> None:
    """Write a uint8 HxWx3 or HxWx4 array as PNG (filter 0 rows)."""
    if arr.dtype != np.uint8 or arr.ndim != 3 or arr.shape[2] not in (3, 4):
        raise ValueError("write_png needs uint8 HxWx3 or HxWx4")
    h, w, ch = arr.shape
    ctype = 2 if ch == 3 else 6
    ihdr = struct.pack(">IIBBBBB", w, h, 8, ctype, 0, 0, 0)
    raw = b"".join(b"\x00" + arr[y].tobytes() for y in range(h))
    blob = PNG_SIG + _chunk(b"IHDR", ihdr) + _chunk(b"IDAT", zlib.compress(raw, 6)) + _chunk(b"IEND", b"")
    Path(path).write_bytes(blob)


def read_png(path) -> np.ndarray:
    """Read an 8-bit non-interlaced PNG into a uint8 HxWxC array."""
    data = Path(path).read_bytes()
    if data[:8] != PNG_SIG:
        raise ValueError(f"{path}: not a PNG file")
    pos = 8
    idat = bytearray()
    palette = None
    w = h = bitdepth = ctype = interlace = None
    while pos + 8 <= len(data):
        (length,) = struct.unpack(">I", data[pos:pos + 4])
        kind = data[pos + 4:pos + 8]
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            w, h, bitdepth, ctype, _comp, _filt, interlace = struct.unpack(">IIBBBBB", body)
        elif kind == b"PLTE":
            palette = np.frombuffer(body, dtype=np.uint8).reshape(-1, 3)
        elif kind == b"IDAT":
            idat += body
        elif kind == b"IEND":
            break
        pos += 12 + length
    if bitdepth != 8 or interlace != 0 or ctype not in CHANNELS:
        raise ValueError(f"{path}: unsupported PNG (bitdepth={bitdepth}, colortype={ctype}, interlace={interlace})")
    ch = CHANNELS[ctype]
    bpp = ch
    stride = w * ch
    raw = zlib.decompress(bytes(idat))
    out = np.zeros((h, w, ch), dtype=np.uint8)
    prev = np.zeros(stride, dtype=np.uint8)
    off = 0
    for y in range(h):
        f = raw[off]
        off += 1
        line = np.frombuffer(raw[off:off + stride], dtype=np.uint8).astype(np.int32)
        off += stride
        if f == 0:
            rec = line
        elif f == 1:
            rec = line.reshape(w, bpp).cumsum(axis=0) % 256
            rec = rec.reshape(stride).astype(np.int32)
        elif f == 2:
            rec = (line + prev.astype(np.int32)) % 256
        elif f in (3, 4):
            rec = np.zeros(stride, dtype=np.int32)
            for i in range(stride):
                left = int(rec[i - bpp]) if i >= bpp else 0
                up = int(prev[i])
                if f == 3:
                    pred = (left + up) // 2
                else:
                    upleft = int(prev[i - bpp]) if i >= bpp else 0
                    p = left + up - upleft
                    pa, pb, pc = abs(p - left), abs(p - up), abs(p - upleft)
                    pred = left if (pa <= pb and pa <= pc) else (up if pb <= pc else upleft)
                rec[i] = (int(line[i]) + pred) % 256
        else:
            raise ValueError(f"{path}: bad PNG filter {f}")
        prev = rec.astype(np.uint8)
        out[y] = prev.reshape(w, ch)
    if ctype == 3:
        if palette is None:
            raise ValueError(f"{path}: palette PNG without PLTE")
        return palette[out[:, :, 0].astype(int)]
    return out


def to_rgba(arr: np.ndarray) -> np.ndarray:
    """Normalize a gray/rgb/rgba uint8 image to float32 HxWx4 in 0..255."""
    if arr.ndim == 2:
        arr = arr[:, :, None]
    ch = arr.shape[2]
    f = arr.astype(np.float32)
    if ch == 1:
        rgb = np.repeat(f, 3, axis=2)
        return np.concatenate([rgb, np.full(f.shape[:2] + (1,), 255.0, np.float32)], axis=2)
    if ch == 2:
        rgb = np.repeat(f[:, :, :1], 3, axis=2)
        return np.concatenate([rgb, f[:, :, 1:2]], axis=2)
    if ch == 3:
        return np.concatenate([f, np.full(f.shape[:2] + (1,), 255.0, np.float32)], axis=2)
    return f


def sample_bilinear(img: np.ndarray, tx: np.ndarray, ty: np.ndarray, wrap: str) -> np.ndarray:
    """Sample float32 HxWx4 image at float pixel coords tx, ty (same shape)."""
    h, w = img.shape[:2]
    x0 = np.floor(tx).astype(np.int32)
    y0 = np.floor(ty).astype(np.int32)
    fx = (tx - x0)[..., None].astype(np.float32)
    fy = (ty - y0)[..., None].astype(np.float32)
    valid = (tx >= 0) & (tx <= w - 1) & (ty >= 0) & (ty <= h - 1)
    x0c = np.clip(x0, 0, w - 1)
    x1c = np.clip(x0 + 1, 0, w - 1)
    y0c = np.clip(y0, 0, h - 1)
    y1c = np.clip(y0 + 1, 0, h - 1)
    top = img[y0c, x0c] * (1 - fx) + img[y0c, x1c] * fx
    bot = img[y1c, x0c] * (1 - fx) + img[y1c, x1c] * fx
    out = top * (1 - fy) + bot * fy
    if wrap == "transparent":
        out[~valid] = 0.0
    return out


def camera_at(u: float, cfg: dict, width: int, height: int, z_subject: float):
    """Camera state at normalized time u in [0, 1].

    Returns (cx, cy, cz, focal_scale, roll_rad). Translations are metres;
    preset amplitudes are authored in pixels at the subject plane and
    converted with the subject depth, so strength=1 means the same screen
    travel for any scene scale.
    """
    strength = float(cfg.get("strength", 1.0))
    focal0 = float(max(width, height)) * float(cfg.get("fov_factor", 1.0))
    px = lambda v: v * strength * z_subject / focal0
    preset = cfg.get("preset", "figure8_loop")
    pingpong = bool(cfg.get("ping_pong", False))
    ramp = math.sin(math.pi * u) if pingpong else u
    cx = cy = cz = roll = 0.0
    fscale = 1.0
    if preset == "push_in":
        cz = 0.25 * ramp * z_subject
    elif preset == "pull_out":
        cz = 0.25 * (1.0 - ramp) * z_subject
    elif preset == "pan_drift":
        cx = px(42.0) * math.sin(2 * math.pi * u)
        cy = px(10.0) * math.sin(2 * math.pi * u + 0.7)
    elif preset == "figure8_loop":
        cx = px(34.0) * math.sin(2 * math.pi * u)
        cy = px(20.0) * math.sin(4 * math.pi * u)
    elif preset == "aerial_roll":
        cx = px(30.0) * math.sin(2 * math.pi * u)
        cy = px(18.0) * (1.0 - math.cos(2 * math.pi * u))
        roll = 0.55 * strength * math.sin(2 * math.pi * u)
    elif preset == "dolly_zoom":
        cz = 0.35 * ramp * z_subject
        fscale = max(0.05, (z_subject - cz) / z_subject)
    else:
        raise ValueError(f"unknown camera preset {preset!r}")
    return cx, cy, cz, fscale, roll


def composite(layers_f, cfg, width, height, u, identity=False):
    """Composite float RGBA layers (far to near) at normalized time u."""
    focal0 = float(max(width, height)) * float(cfg.get("fov_factor", 1.0))
    subj = next((i for i, l in enumerate(layers_f) if l["subject"]), 0)
    z_subject = layers_f[subj]["z"]
    if identity:
        cx = cy = cz = roll = 0.0
        fscale = 1.0
    else:
        cx, cy, cz, fscale, roll = camera_at(u, cfg, width, height, z_subject)
    focal = focal0 * fscale
    xs = np.arange(width, dtype=np.float32) - width / 2.0
    ys = np.arange(height, dtype=np.float32) - height / 2.0
    gx, gy = np.meshgrid(xs, ys)
    if roll:
        c, s = math.cos(roll), math.sin(roll)
        xr = gx * c - gy * s
        yr = gx * s + gy * c
    else:
        xr, yr = gx, gy
    out = np.zeros((height, width, 3), dtype=np.float32)
    for li, layer in enumerate(layers_f):
        d = layer["z"]
        tx = (cx + (d - cz) * xr / focal) * focal0 / d + width / 2.0
        ty = (cy + (d - cz) * yr / focal) * focal0 / d + height / 2.0
        img = layer["rgba"]
        sx = tx * (img.shape[1] / width)
        sy = ty * (img.shape[0] / height)
        wrap = "clamp" if li == 0 else "transparent"
        sampled = sample_bilinear(img, sx, sy, wrap)
        a = sampled[:, :, 3:4] / 255.0
        if li == 0:
            a = np.ones_like(a)
        out = sampled[:, :, :3] * a + out * (1.0 - a)
    return np.clip(out, 0, 255).astype(np.uint8)


def image_metrics(a_uint8: np.ndarray, b_uint8: np.ndarray) -> dict:
    """MAE, PSNR and single-window SSIM on luminance, inputs equal shape."""
    x = a_uint8.astype(np.float64)
    y = b_uint8.astype(np.float64)
    mae = float(np.abs(x - y).mean())
    mse = float(((x - y) ** 2).mean())
    psnr = 60.0 if mse == 0 else float(10 * math.log10(255.0 * 255.0 / mse))
    lx = 0.2126 * x[:, :, 0] + 0.7152 * x[:, :, 1] + 0.0722 * x[:, :, 2] if x.ndim == 3 else x
    ly = 0.2126 * y[:, :, 0] + 0.7152 * y[:, :, 1] + 0.0722 * y[:, :, 2] if y.ndim == 3 else y
    mx, my = lx.mean(), ly.mean()
    vx = float(((lx - mx) ** 2).mean())
    vy = float(((ly - my) ** 2).mean())
    cov = float(((lx - mx) * (ly - my)).mean())
    c1 = (0.01 * 255) ** 2
    c2 = (0.03 * 255) ** 2
    ssim = float(((2 * mx * my + c1) * (2 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2)))
    return {"mae": mae, "psnr_db": psnr, "ssim_global": ssim}


def load_layers(cfg: dict, base: Path) -> list:
    layers = []
    for spec in cfg["layers"]:
        p = base / spec["file"]
        if not p.is_file():
            raise ValueError(f"layer file not found: {p}")
        layers.append({
            "file": spec["file"],
            "z": float(spec["z"]),
            "subject": bool(spec.get("subject", False)),
            "rgba": to_rgba(read_png(p)),
        })
    layers.sort(key=lambda l: -l["z"])
    if sum(1 for l in layers if l["subject"]) > 1:
        raise ValueError("at most one layer may be marked subject")
    if layers and not any(l["subject"] for l in layers):
        layers[-1]["subject"] = True
    return layers


_STATE = {}


def _init_worker(layers_f, cfg, width, height, total):
    _STATE.update(layers=layers_f, cfg=cfg, w=width, h=height, total=total)


def _render_one(idx: int) -> bytes:
    u = idx / max(1, _STATE["total"] - 1)
    frame = composite(_STATE["layers"], _STATE["cfg"], _STATE["w"], _STATE["h"], u)
    return frame.tobytes()


def render(cfg: dict, base: Path, out_path: Path, workers: int) -> dict:
    width = int(cfg.get("width", 0))
    height = int(cfg.get("height", 0))
    fps = int(cfg.get("fps", 30))
    duration = float(cfg.get("duration_s", 0))
    if width <= 0 or height <= 0 or width % 2 or height % 2:
        raise ValueError("width/height must be positive even numbers (yuv420p)")
    if fps <= 0 or duration <= 0:
        raise ValueError("fps and duration_s must be positive")
    total = max(1, round(fps * duration))
    layers = load_layers(cfg, base)
    if not layers:
        raise ValueError("config has no layers")
    cmd = [
        "ffmpeg", "-y", "-v", "error",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{width}x{height}",
        "-r", str(fps), "-i", "-",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
        str(out_path),
    ]
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    try:
        if workers > 1:
            ctx = mp.get_context("fork")
            with ctx.Pool(workers, initializer=_init_worker, initargs=(layers, cfg, width, height, total)) as pool:
                for blob in pool.imap(_render_one, range(total), chunksize=4):
                    proc.stdin.write(blob)
        else:
            _init_worker(layers, cfg, width, height, total)
            for idx in range(total):
                proc.stdin.write(_render_one(idx))
        proc.stdin.close()
    except BrokenPipeError:
        pass
    err = proc.stderr.read() if proc.stderr else b""
    code = proc.wait()
    if code != 0:
        raise RuntimeError(f"ffmpeg encode failed ({code}): {err.decode(errors='replace')[-600:]}")
    return {"frames": total, "fps": fps, "width": width, "height": height, "out": str(out_path)}


def verify_against(cfg: dict, base: Path, reference: Path) -> dict:
    width = int(cfg["width"])
    height = int(cfg["height"])
    layers = load_layers(cfg, base)
    mine = composite(layers, cfg, width, height, 0.0, identity=True)
    ref = read_png(reference)
    if ref.shape[:2] != (height, width):
        ref_rgba = to_rgba(ref)
        xs = np.linspace(0, ref.shape[1] - 1, width, dtype=np.float32)
        ys = np.linspace(0, ref.shape[0] - 1, height, dtype=np.float32)
        gx, gy = np.meshgrid(xs, ys)
        ref = sample_bilinear(ref_rgba, gx, gy, "clamp")[:, :, :3].astype(np.uint8)
    else:
        ref = to_rgba(ref)[:, :, :3].astype(np.uint8)
    return image_metrics(mine, ref)


def self_test() -> None:
    rng = np.random.default_rng(7)
    arr = rng.integers(0, 256, (37, 53, 4), dtype=np.uint8)
    tmp = Path("/tmp/parallax-selftest.png")
    write_png(tmp, arr)
    back = read_png(tmp)
    assert back.shape == arr.shape and np.array_equal(back, arr), "PNG roundtrip failed"
    # Identity composite of two layers must equal plain alpha-over.
    bg = np.full((20, 30, 4), (10, 20, 30, 255), dtype=np.uint8)
    fg = np.full((20, 30, 4), (200, 100, 50, 128), dtype=np.uint8)
    layers = [
        {"z": 10.0, "subject": False, "rgba": to_rgba(bg)},
        {"z": 4.0, "subject": True, "rgba": to_rgba(fg)},
    ]
    cfg = {"preset": "figure8_loop", "width": 30, "height": 20}
    ident = composite(layers, cfg, 30, 20, 0.0, identity=True)
    expect = (np.array([200, 100, 50], np.float32) * (128 / 255) + np.array([10, 20, 30], np.float32) * (1 - 128 / 255))
    assert np.allclose(ident[10, 15].astype(np.float32), expect, atol=1.0), (ident[10, 15], expect)
    # figure8 loop closes, dolly zoom narrows the focal scale.
    c0 = camera_at(0.0, cfg, 30, 20, 4.0)
    c1 = camera_at(1.0, cfg, 30, 20, 4.0)
    assert abs(c0[0] - c1[0]) < 1e-9 and abs(c0[1] - c1[1]) < 1e-9
    dz = camera_at(1.0, {"preset": "dolly_zoom"}, 30, 20, 4.0)
    assert dz[3] < 0.7, dz
    same = image_metrics(ident, ident)
    assert same["mae"] == 0.0 and same["ssim_global"] > 0.999
    print("self-test ok: png roundtrip, identity composite, loop closure, dolly zoom, metrics")


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--config", help="scene.json with layers and camera preset")
    ap.add_argument("--out", help="output MP4 path")
    ap.add_argument("--workers", type=int, default=min(4, mp.cpu_count() or 1))
    ap.add_argument("--verify", help="reference PNG: composite at rest must match it")
    ap.add_argument("--min-psnr", type=float, default=20.0, help="abort before render below this PSNR (default 20)")
    ap.add_argument("--self-test", action="store_true", help="run built-in checks and exit")
    args = ap.parse_args(argv)
    if args.self_test:
        self_test()
        return 0
    if not args.config or not args.out:
        ap.error("--config and --out are required (or use --self-test)")
    cfg_path = Path(args.config)
    cfg = json.loads(cfg_path.read_text())
    base = cfg_path.parent
    if args.verify:
        stats = verify_against(cfg, base, Path(args.verify))
        print("verify:", json.dumps(stats))
        if stats["psnr_db"] < args.min_psnr:
            print(f"error: PSNR {stats['psnr_db']:.1f} dB below --min-psnr {args.min_psnr}; fix the layers before rendering", file=sys.stderr)
            return 2
    info = render(cfg, base, Path(args.out), max(1, args.workers))
    print(json.dumps(info))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
