#!/usr/bin/env python3
"""Write five small 1600x1000 UI mockup PNGs for the Shorts screen-block example.
Stdlib only: zlib + struct. The mockups stand in for real full-screen product
screenshots; each has a highlighted region declared in examples/shorts-er0s.json.
"""
import struct
import zlib
from pathlib import Path

W, H = 1600, 1000
BG = (18, 24, 38)
PANEL = (30, 39, 58)
LINE = (62, 78, 105)
ACCENT = (127, 178, 255)
WARM = (255, 210, 74)
INK = (232, 238, 248)
MUTED = (130, 146, 170)


def png(path, rows):
    raw = b"".join(b"\x00" + bytes(row) for row in rows)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    data = b"\x89PNG\r\n\x1a\n"
    data += chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(raw, 9))
    data += chunk(b"IEND", b"")
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_bytes(data)


def rect(rows, x0, y0, x1, y1, color):
    x0, x1 = max(0, x0), min(W, x1)
    y0, y1 = max(0, y0), min(H, y1)
    fill = bytes(color) * (x1 - x0)
    for y in range(y0, y1):
        rows[y][x0 * 3 : x1 * 3] = fill


def frame(index):
    rows = [bytearray(bytes(BG) * W) for _ in range(H)]
    rect(rows, 0, 0, W, 86, PANEL)
    for i in range(4):
        rect(rows, 40 + i * 190, 28, 190 + i * 190, 58, LINE)
    rect(rows, 40, 126, 500, 900, PANEL)
    for i in range(8):
        rect(rows, 70, 170 + i * 84, 450, 216 + i * 84, LINE if i != index else ACCENT)
    rect(rows, 560, 126, 1560, 900, PANEL)
    rect(rows, 590, 150, 1050, 190, LINE)
    rect(rows, 590, 220, 1530, 640, (24, 31, 48))
    for i in range(index + 2):
        rect(rows, 620, 250 + i * 62, 1460, 290 + i * 62, LINE)
    # Highlighted call to action / field in the lower right of the screen.
    hx = 1120 + (index % 2) * 60
    hy = 700 + (index % 3) * 30
    rect(rows, hx, hy, hx + 300, hy + 110, WARM)
    rect(rows, hx + 24, hy + 38, hx + 276, hy + 72, (40, 32, 10))
    for i in range(3):
        rect(rows, 590 + i * 310, 760, 850 + i * 310, 860, INK if i != index % 3 else ACCENT)
    return rows


for n in range(1, 6):
    png(Path(__file__).resolve().parent.parent / f"fixtures/screens/er0s-{n}.png", frame(n - 1))
