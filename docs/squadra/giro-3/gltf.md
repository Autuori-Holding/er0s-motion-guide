---
modello: auto
file:
  - src/gltf.rs
---
GOAL: Create src/gltf.rs, a std-only glTF 2.0 static-mesh loader (node TRS/matrix transforms, POSITION+indices primitives, .gltf data-URI/external buffers, .glb container) with tests.

1. Create `src/gltf.rs` with exactly this code:

```rust
//! glTF 2.0 static mesh subset: node translation/rotation/scale or matrix
//! transforms, POSITION+indices triangle primitives, `.gltf` buffers as data
//! URIs or external files, and the `.glb` binary container. No skinning, no
//! morph targets, no textures yet. Errors are plain strings, like `mesh.rs`.
#![allow(dead_code)]

use crate::math::{Basis, Frame, V, v};
use crate::mesh::Tris;
use std::collections::HashMap;
use std::sync::Arc;

fn decode_base64(s: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Result<u32, String> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            b'=' => Ok(0),
            _ => Err(format!("invalid base64 byte {c}")),
        }
    }
    let b: Vec<u8> = s
        .bytes()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if b.len() % 4 != 0 {
        return Err("base64 length is not a multiple of 4".into());
    }
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    for ch in b.chunks(4) {
        let n = (val(ch[0])? << 18) | (val(ch[1])? << 12) | (val(ch[2])? << 6) | val(ch[3])?;
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
    }
    let pad = b.iter().rev().take_while(|&&c| c == b'=').count();
    for _ in 0..pad {
        out.pop();
    }
    Ok(out)
}

fn rd_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let s = bytes
        .get(off..off + 4)
        .ok_or_else(|| "unexpected end of GLB data".to_string())?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn resolve_buffers(
    doc: &serde_json::Value,
    bin: Option<&[u8]>,
    external: &HashMap<String, Vec<u8>>,
) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Vec::new();
    let Some(arr) = doc.get("buffers").and_then(|b| b.as_array()) else {
        return Ok(out);
    };
    for (i, b) in arr.iter().enumerate() {
        match b.get("uri").and_then(|u| u.as_str()) {
            None => {
                let Some(bin) = bin else {
                    return Err("buffer without uri and no GLB binary chunk".into());
                };
                if i != 0 {
                    return Err("GLB binary chunk is only valid for buffer 0".into());
                }
                out.push(bin.to_vec());
            }
            Some(uri) if uri.starts_with("data:") => {
                let b64 = uri
                    .split_once(',')
                    .map(|x| x.1)
                    .ok_or("bad data uri in glTF buffer")?;
                out.push(decode_base64(b64)?);
            }
            Some(uri) => {
                out.push(
                    external
                        .get(uri)
                        .cloned()
                        .ok_or_else(|| format!("external buffer '{uri}' not supplied"))?,
                );
            }
        }
    }
    Ok(out)
}

fn vec3(value: Option<&serde_json::Value>, what: &str) -> Result<V, String> {
    let a = value
        .ok_or_else(|| format!("missing {what}"))?
        .as_array()
        .ok_or_else(|| format!("{what} is not an array"))?;
    if a.len() != 3 {
        return Err(format!("{what} must have 3 components"));
    }
    let n = |i: usize| {
        a[i]
            .as_f64()
            .ok_or_else(|| format!("{what} component is not a number"))
    };
    Ok(v(n(0)?, n(1)?, n(2)?))
}

fn accessor(
    doc: &serde_json::Value,
    buffers: &[Vec<u8>],
    idx: usize,
) -> Result<(Vec<u8>, usize, usize, u64, usize), String> {
    // Returns (buffer bytes cloned by range check, base offset, stride, componentType, count).
    let acc = doc["accessors"]
        .get(idx)
        .ok_or("accessor index out of range")?;
    let bv_idx = acc["bufferView"]
        .as_u64()
        .ok_or("accessor without bufferView")? as usize;
    let bv = doc["bufferViews"]
        .get(bv_idx)
        .ok_or("bufferView index out of range")?;
    let buf_idx = bv["buffer"].as_u64().unwrap_or(0) as usize;
    let buf = buffers
        .get(buf_idx)
        .ok_or("bufferView points past the buffers")?;
    let base = (bv["byteOffset"].as_u64().unwrap_or(0) + acc["byteOffset"].as_u64().unwrap_or(0))
        as usize;
    let stride = bv["byteStride"].as_u64().map(|s| s as usize);
    let comp = acc["componentType"].as_u64().ok_or("accessor without componentType")?;
    let count = acc["count"].as_u64().ok_or("accessor without count")? as usize;
    Ok((buf.clone(), base, stride.unwrap_or(0), comp, count))
}

fn accessor_positions(
    doc: &serde_json::Value,
    buffers: &[Vec<u8>],
    idx: usize,
) -> Result<Vec<V>, String> {
    let acc = doc["accessors"]
        .get(idx)
        .ok_or("POSITION accessor index out of range")?;
    if acc["type"] != "VEC3" {
        return Err("POSITION accessor is not VEC3".into());
    }
    if acc["componentType"].as_u64() != Some(5126) {
        return Err("POSITION accessor is not float32".into());
    }
    let (buf, base, stride0, _, count) = accessor(doc, buffers, idx)?;
    let stride = if stride0 == 0 { 12 } else { stride0 };
    if stride < 12 {
        return Err("POSITION bufferView stride is smaller than a VEC3".into());
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        let s = buf
            .get(off..off + 12)
            .ok_or("POSITION data out of range")?;
        let f = |j: usize| f32::from_le_bytes([s[j * 4], s[j * 4 + 1], s[j * 4 + 2], s[j * 4 + 3]]) as f64;
        out.push(v(f(0), f(1), f(2)));
    }
    Ok(out)
}

fn accessor_indices(
    doc: &serde_json::Value,
    buffers: &[Vec<u8>],
    idx: usize,
    vertex_count: usize,
) -> Result<Vec<u32>, String> {
    let (buf, base, stride0, comp, count) = accessor(doc, buffers, idx)?;
    let elem = match comp {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => return Err(format!("unsupported index componentType {comp}")),
    };
    let stride = if stride0 == 0 { elem } else { stride0 };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        let s = buf
            .get(off..off + elem)
            .ok_or("index data out of range")?;
        let idxv = match elem {
            1 => s[0] as u32,
            2 => u16::from_le_bytes([s[0], s[1]]) as u32,
            _ => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        };
        if idxv as usize >= vertex_count {
            return Err(format!("vertex index {idxv} out of range"));
        }
        out.push(idxv);
    }
    Ok(out)
}

fn node_frame(node: &serde_json::Value, parent: Frame) -> Result<Frame, String> {
    if let Some(m) = node.get("matrix") {
        let a = m
            .as_array()
            .ok_or("node matrix is not an array")?;
        if a.len() != 16 {
            return Err("node matrix must have 16 components".into());
        }
        let n = |i: usize| {
            a[i]
                .as_f64()
                .ok_or_else(|| "node matrix component is not a number".to_string())
        };
        let b = Basis {
            x: v(n(0)?, n(1)?, n(2)?),
            y: v(n(4)?, n(5)?, n(6)?),
            z: v(n(8)?, n(9)?, n(10)?),
        };
        let o = v(n(12)?, n(13)?, n(14)?);
        return Ok(Frame {
            o: parent.apply(o),
            b: parent.b.compose(b),
        });
    }
    let t = match node.get("translation") {
        None => v(0.0, 0.0, 0.0),
        Some(x) => vec3(Some(x), "node translation")?,
    };
    let s = match node.get("scale") {
        None => v(1.0, 1.0, 1.0),
        Some(x) => vec3(Some(x), "node scale")?,
    };
    let (qx, qy, qz, qw) = match node.get("rotation") {
        None => (0.0, 0.0, 0.0, 1.0),
        Some(r) => {
            let a = r
                .as_array()
                .ok_or("node rotation is not an array")?;
            if a.len() != 4 {
                return Err("node rotation must have 4 components".into());
            }
            let n = |i: usize| {
                a[i]
                    .as_f64()
                    .ok_or_else(|| "node rotation component is not a number".to_string())
            };
            (n(0)?, n(1)?, n(2)?, n(3)?)
        }
    };
    let len = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    if len < 1e-12 {
        return Err("node rotation quaternion is zero".into());
    }
    let (x, y, z, w) = (qx / len, qy / len, qz / len, qw / len);
    let rot = Basis {
        x: v(1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)),
        y: v(2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)),
        z: v(2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)),
    };
    let scaled = Basis {
        x: rot.x * s.x,
        y: rot.y * s.y,
        z: rot.z * s.z,
    };
    Ok(Frame {
        o: parent.apply(t),
        b: parent.b.compose(scaled),
    })
}

fn walk(
    doc: &serde_json::Value,
    buffers: &[Vec<u8>],
    node_idx: usize,
    parent: Frame,
    depth: usize,
    out: &mut Vec<[V; 3]>,
) -> Result<(), String> {
    if depth > 64 {
        return Err("glTF node nesting too deep".into());
    }
    let node = doc["nodes"]
        .get(node_idx)
        .ok_or("node index out of range")?;
    let frame = node_frame(node, parent)?;
    if let Some(mesh_idx) = node.get("mesh").and_then(|m| m.as_u64()) {
        let mesh = doc["meshes"]
            .get(mesh_idx as usize)
            .ok_or("mesh index out of range")?;
        let prims = mesh["primitives"]
            .as_array()
            .ok_or("mesh without primitives array")?;
        for prim in prims {
            let mode = prim.get("mode").and_then(|m| m.as_u64()).unwrap_or(4);
            if mode != 4 {
                return Err(format!("unsupported primitive mode {mode}"));
            }
            let pos_idx = prim["attributes"]["POSITION"]
                .as_u64()
                .ok_or("primitive without POSITION")? as usize;
            let positions = accessor_positions(doc, buffers, pos_idx)?;
            let indices = match prim.get("indices").and_then(|i| i.as_u64()) {
                None => (0..positions.len() as u32).collect(),
                Some(i) => accessor_indices(doc, buffers, i as usize, positions.len())?,
            };
            if indices.len() % 3 != 0 {
                return Err("index count is not a multiple of 3".into());
            }
            for tri in indices.chunks(3) {
                out.push([
                    frame.apply(positions[tri[0] as usize]),
                    frame.apply(positions[tri[1] as usize]),
                    frame.apply(positions[tri[2] as usize]),
                ]);
            }
        }
    }
    if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
        for c in children {
            let ci = c.as_u64().ok_or("child node index is not a number")? as usize;
            walk(doc, buffers, ci, frame, depth + 1, out)?;
        }
    }
    Ok(())
}

fn parse_doc(doc: serde_json::Value, buffers: Vec<Vec<u8>>) -> Result<Tris, String> {
    if let Some(version) = doc["asset"]["version"].as_str() {
        if version != "2.0" {
            return Err(format!("unsupported glTF version '{version}'"));
        }
    }
    let scene_idx = doc.get("scene").and_then(|s| s.as_u64()).unwrap_or(0) as usize;
    let scene = doc["scenes"]
        .get(scene_idx)
        .ok_or("glTF has no scene")?;
    let roots = scene["nodes"]
        .as_array()
        .ok_or("scene has no nodes")?;
    let mut out = Vec::new();
    for r in roots {
        let ri = r.as_u64().ok_or("scene node index is not a number")? as usize;
        walk(&doc, &buffers, ri, Frame::default(), 0, &mut out)?;
    }
    if out.is_empty() {
        return Err("glTF has no triangles".into());
    }
    Ok(Arc::new(out))
}

/// Parse `.gltf` JSON text. External buffers come from `external` by uri;
/// data-URI buffers are decoded here. Bufferless (GLB) documents fail.
pub fn parse_gltf(text: &str, external: &HashMap<String, Vec<u8>>) -> Result<Tris, String> {
    let doc: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let buffers = resolve_buffers(&doc, None, external)?;
    parse_doc(doc, buffers)
}

/// Parse a `.glb` binary container (JSON chunk plus optional BIN chunk).
pub fn parse_glb(bytes: &[u8]) -> Result<Tris, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return Err("not a GLB file".into());
    }
    if rd_u32(bytes, 4)? != 2 {
        return Err("unsupported GLB version".into());
    }
    if rd_u32(bytes, 8)? as usize > bytes.len() {
        return Err("GLB declared length exceeds file size".into());
    }
    let mut off = 12usize;
    let mut json: Option<String> = None;
    let mut bin: Vec<u8> = Vec::new();
    while off + 8 <= bytes.len() {
        let clen = rd_u32(bytes, off)? as usize;
        let ctype = &bytes[off + 4..off + 8];
        let start = off + 8;
        let end = start
            .checked_add(clen)
            .ok_or("GLB chunk length overflow")?;
        let chunk = bytes
            .get(start..end)
            .ok_or("GLB chunk out of range")?;
        if ctype == b"JSON" {
            json = Some(String::from_utf8_lossy(chunk).into_owned());
        } else if ctype == b"BIN\x00" {
            bin = chunk.to_vec();
        }
        off = end;
    }
    let text = json.ok_or("GLB without JSON chunk")?;
    let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let buffers = resolve_buffers(&doc, Some(&bin), &HashMap::new())?;
    parse_doc(doc, buffers)
}

/// Load a `.gltf` or `.glb` file from disk; external buffers resolve next to it.
pub fn load_gltf(path: &str) -> Result<Tris, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if bytes.starts_with(b"glTF") {
        return parse_glb(&bytes);
    }
    let text = String::from_utf8(bytes).map_err(|e| format!("{path}: not utf8: {e}"))?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let mut external: HashMap<String, Vec<u8>> = HashMap::new();
    if let Some(arr) = doc["buffers"].as_array() {
        let dir = std::path::Path::new(path)
            .parent()
            .unwrap_or(std::path::Path::new(""));
        for b in arr {
            if let Some(uri) = b.get("uri").and_then(|u| u.as_str()) {
                if !uri.starts_with("data:") {
                    let p = dir.join(uri);
                    let data = std::fs::read(&p)
                        .map_err(|e| format!("{}: {e}", p.display()))?;
                    external.insert(uri.to_string(), data);
                }
            }
        }
    }
    parse_gltf(&text, &external)
}

#[cfg(test)]
#[allow(clippy::approx_constant)]
mod tests {
    use super::*;

    const TRI_B64: &str = "AAAAvwAAAAAAAAC/AAAAPwAAAAAAAAC/AAAAAAAAgD8AAAA/AAABAAIA";
    const TRI_JSON: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"name":"triangle"}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],"materials":[{"name":"red"}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],"buffers":[{"byteLength":42,"uri":"data:application/octet-stream;base64,AAAAvwAAAAAAAAC/AAAAPwAAAAAAAAC/AAAAAAAAgD8AAAA/AAABAAIA"}]}"#;

    fn near(a: V, b: V) {
        assert!((a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6, "{a:?} != {b:?}");
    }

    #[test]
    fn triangle_fixture_parses() {
        let tris = parse_gltf(TRI_JSON, &HashMap::new()).unwrap();
        assert_eq!(tris.len(), 1);
        near(tris[0][0], v(-0.5, 0.0, 0.0));
        near(tris[0][1], v(0.5, 0.0, 0.0));
        near(tris[0][2], v(0.5, 0.0, -0.5));
    }

    #[test]
    fn node_transform_applies() {
        let doc = TRI_JSON.replace("\"mesh\":0", "\"mesh\":0,\"translation\":[1,2,3],\"scale\":[2,1,1]");
        let tris = parse_gltf(&doc, &HashMap::new()).unwrap();
        near(tris[0][0], v(0.0, 2.0, 3.0));
        near(tris[0][1], v(2.0, 2.0, 3.0));
        near(tris[0][2], v(2.0, 2.0, 2.5));
    }

    #[test]
    fn missing_position_and_external_buffer_fail() {
        let doc = TRI_JSON.replace("\"POSITION\":0", "\"NORMAL\":0");
        assert!(parse_gltf(&doc, &HashMap::new()).unwrap_err().contains("POSITION"));
        let ext = TRI_JSON.replace(&format!("\"uri\":\"data:application/octet-stream;base64,{TRI_B64}\""), "\"uri\":\"buf.bin\"");
        assert!(parse_gltf(&ext, &HashMap::new()).unwrap_err().contains("not supplied"));
        assert!(decode_base64("!!==").is_err());
    }

    #[test]
    fn glb_roundtrip() {
        fn chunk(out: &mut Vec<u8>, typ: &[u8; 4], data: &[u8], pad: u8) {
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(typ);
            out.extend_from_slice(data);
            while out.len() % 4 != 0 {
                out.push(pad);
            }
        }
        let json = TRI_JSON.replace(&format!(",\"uri\":\"data:application/octet-stream;base64,{TRI_B64}\""), "");
        let mut bin: Vec<u8> = Vec::new();
        for f in [-0.5f32, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, 0.0, -0.5] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        for i in [0u16, 1, 2] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let mut body: Vec<u8> = Vec::new();
        chunk(&mut body, b"JSON", json.as_bytes(), b' ');
        chunk(&mut body, b"BIN\x00", &bin, 0);
        let mut glb: Vec<u8> = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&((12 + body.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&body);
        let tris = parse_glb(&glb).unwrap();
        assert_eq!(tris.len(), 1);
        near(tris[0][0], v(-0.5, 0.0, 0.0));
        near(tris[0][2], v(0.5, 0.0, -0.5));
    }
}
```

2. Touch no other file. Do not add `mod gltf;` yourself: the coordinator already added it.

CHECK:
- `src/gltf.rs` exists with `load_gltf`, `parse_gltf`, `parse_glb` and the four tests above
- the only file touched is `src/gltf.rs`
- no new dependency in Cargo.toml
