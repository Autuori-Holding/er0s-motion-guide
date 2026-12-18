---
modello: auto
tipo: file
file:
  - tools/make_glb_fixture.py
---
GOAL: Create tools/make_glb_fixture.py, a std-only Python script that writes fixtures/rigged-bar.glb: a 3-bone skinned bar for the GLB runtime tests.

1. Create `tools/make_glb_fixture.py` with exactly this code:

```python
#!/usr/bin/env python3
"""Write fixtures/rigged-bar.glb: a 3-bone skinned bar, no dependencies.

Engine space is metres, Y up. The bar stands from y=0 to y=2 with a square
cross-section of 0.30. Rings at y=0, 0.7, 1.4, 2.0 carry joints (0,0,0),
(0,1,0), (1,2,0), (2,0,0) with weights 1, 0.5/0.5, 0.5/0.5, 1, so the bar
bends smoothly at the mid and tip bones.
"""

import json
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "fixtures" / "rigged-bar.glb"

RINGS = (0.0, 0.7, 1.4, 2.0)
HALF = 0.15
JOINTS = ((0, 0, 0, 0), (0, 1, 0, 0), (1, 2, 0, 0), (2, 0, 0, 0))
WEIGHTS = ((1.0, 0.0, 0.0, 0.0), (0.5, 0.5, 0.0, 0.0), (0.5, 0.5, 0.0, 0.0), (1.0, 0.0, 0.0, 0.0))


def vertices():
    out = []
    for y in RINGS:
        out.extend([
            (-HALF, y, -HALF),
            (HALF, y, -HALF),
            (HALF, y, HALF),
            (-HALF, y, HALF),
        ])
    return out


def indices():
    out = []
    for ring in range(len(RINGS) - 1):
        a = ring * 4
        b = (ring + 1) * 4
        for k in range(4):
            k2 = (k + 1) % 4
            out.extend([a + k, b + k, b + k2])
            out.extend([a + k, b + k2, a + k2])
    # Caps: bottom faces down, top faces up.
    out.extend([0, 2, 1, 0, 3, 2])
    top = (len(RINGS) - 1) * 4
    out.extend([top, top + 1, top + 2, top, top + 2, top + 3])
    return out


def inverse_bind(y):
    """Column-major 4x4: translate by -y."""
    return [1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, -y, 0.0, 1.0]


def build():
    pos = vertices()
    idx = indices()
    pos_bytes = b"".join(struct.pack("<3f", *p) for p in pos)
    joint_bytes = b"".join(struct.pack("<4H", *JOINTS[i // 4]) for i in range(len(pos)))
    weight_bytes = b"".join(struct.pack("<4f", *WEIGHTS[i // 4]) for i in range(len(pos)))
    idx_bytes = b"".join(struct.pack("<H", i) for i in idx)
    ibm_bytes = b"".join(struct.pack("<16f", *inverse_bind(y)) for y in (0.0, 0.7, 1.4))

    views = []
    blob = bytearray()
    for data in (pos_bytes, joint_bytes, weight_bytes, idx_bytes, ibm_bytes):
        while len(blob) % 4:
            blob.append(0)
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)})
        blob.extend(data)
    while len(blob) % 4:
        blob.append(0)

    ys = [p[1] for p in pos]
    xs = [p[0] for p in pos]
    zs = [p[2] for p in pos]
    doc = {
        "asset": {"version": "2.0", "generator": "er0s-motion-guide fixture"},
        "scene": 0,
        "scenes": [{"nodes": [0, 3]}],
        "nodes": [
            {"name": "root", "children": [1]},
            {"name": "mid", "translation": [0.0, 0.7, 0.0], "children": [2]},
            {"name": "tip", "translation": [0.0, 0.7, 0.0]},
            {"name": "bar", "mesh": 0, "skin": 0},
        ],
        "skins": [{"joints": [0, 1, 2], "inverseBindMatrices": 4}],
        "meshes": [{
            "name": "bar",
            "primitives": [{
                "attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2},
                "indices": 3,
                "material": 0,
            }],
        }],
        "materials": [{"name": "bar", "pbrMetallicRoughness": {"baseColorFactor": [0.85, 0.55, 0.25, 1.0]}}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(pos), "type": "VEC3",
             "min": [min(xs), min(ys), min(zs)], "max": [max(xs), max(ys), max(zs)]},
            {"bufferView": 1, "componentType": 5123, "count": len(pos), "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": len(pos), "type": "VEC4"},
            {"bufferView": 3, "componentType": 5123, "count": len(idx), "type": "SCALAR"},
            {"bufferView": 4, "componentType": 5126, "count": 3, "type": "MAT4"},
        ],
    }

    text = json.dumps(doc, separators=(",", ":")).encode("utf-8")
    while len(text) % 4:
        text += b" "
    total = 12 + 8 + len(text) + 8 + len(blob)
    out = bytearray()
    out.extend(struct.pack("<III", 0x46546C67, 2, total))
    out.extend(struct.pack("<II", len(text), 0x4E4F534A))
    out.extend(text)
    out.extend(struct.pack("<II", len(blob), 0x004E4942))
    out.extend(blob)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(out)
    print(f"wrote {OUT} ({len(out)} bytes, {len(idx) // 3} triangles)")


if __name__ == "__main__":
    build()
```

2. Do nothing else. Do not create any other file and do not edit any other file.

CHECK:
- `tools/make_glb_fixture.py` exists with the code above
- the only file touched is `tools/make_glb_fixture.py`
