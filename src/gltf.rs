//! glTF 2.0 static mesh subset: node translation/rotation/scale or matrix
//! transforms, POSITION+indices triangle primitives, `.gltf` buffers as data
//! URIs or external files, and the `.glb` binary container. No skinning, no
//! morph targets, no textures yet. Errors are plain strings, like `mesh.rs`.
#![allow(dead_code)]

use crate::math::{Basis, Frame, V, v};
use crate::mesh::Tris;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Hard limits for untrusted glTF/GLB files so a malformed or hostile asset
/// cannot exhaust memory before rendering starts.
pub const MAX_ASSET_BYTES: usize = 32 * 1024 * 1024;
const MAX_COUNT: usize = 2_000_000;
const MAX_TRIANGLES: usize = 1_000_000;
const MAX_NODE_VISITS: usize = 100_000;
const MAX_BUFFERS: usize = 64;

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
    let b: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if !b.len().is_multiple_of(4) {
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
    if arr.len() > MAX_BUFFERS {
        return Err(format!("glTF has too many buffers ({})", arr.len()));
    }
    let mut total = 0usize;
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
        let added = out.last().map(|v| v.len()).unwrap_or(0);
        total = total
            .checked_add(added)
            .ok_or("glTF buffer size overflow")?;
        if total > MAX_ASSET_BYTES {
            return Err(format!(
                "glTF buffers exceed the {MAX_ASSET_BYTES}-byte limit"
            ));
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
        a[i].as_f64()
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
    let base =
        (bv["byteOffset"].as_u64().unwrap_or(0) + acc["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let stride = bv["byteStride"].as_u64().map(|s| s as usize);
    let comp = acc["componentType"]
        .as_u64()
        .ok_or("accessor without componentType")?;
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
    if count > MAX_COUNT {
        return Err(format!("POSITION accessor count {count} exceeds limit"));
    }
    let stride = if stride0 == 0 { 12 } else { stride0 };
    if stride < 12 {
        return Err("POSITION bufferView stride is smaller than a VEC3".into());
    }
    if count > 0 {
        let need = (count - 1)
            .checked_mul(stride)
            .and_then(|v| v.checked_add(12))
            .and_then(|v| base.checked_add(v))
            .ok_or("POSITION range overflow")?;
        if need > buf.len() {
            return Err("POSITION data out of range".into());
        }
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        let s = buf.get(off..off + 12).ok_or("POSITION data out of range")?;
        let f = |j: usize| {
            f32::from_le_bytes([s[j * 4], s[j * 4 + 1], s[j * 4 + 2], s[j * 4 + 3]]) as f64
        };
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
    if count > MAX_COUNT {
        return Err(format!("index accessor count {count} exceeds limit"));
    }
    let elem = match comp {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => return Err(format!("unsupported index componentType {comp}")),
    };
    let stride = if stride0 == 0 { elem } else { stride0 };
    if stride < elem {
        return Err("index bufferView stride is smaller than one element".into());
    }
    if count > 0 {
        let need = (count - 1)
            .checked_mul(stride)
            .and_then(|v| v.checked_add(elem))
            .and_then(|v| base.checked_add(v))
            .ok_or("index range overflow")?;
        if need > buf.len() {
            return Err("index data out of range".into());
        }
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = base + i * stride;
        let s = buf.get(off..off + elem).ok_or("index data out of range")?;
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
        let a = m.as_array().ok_or("node matrix is not an array")?;
        if a.len() != 16 {
            return Err("node matrix must have 16 components".into());
        }
        let n = |i: usize| {
            a[i].as_f64()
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
            let a = r.as_array().ok_or("node rotation is not an array")?;
            if a.len() != 4 {
                return Err("node rotation must have 4 components".into());
            }
            let n = |i: usize| {
                a[i].as_f64()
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
        x: v(
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ),
        y: v(
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ),
        z: v(
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ),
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

/// Base colour (0 if the material has no explicit factor) and packed PBR
/// parameters for a glTF material index.
fn material_props(doc: &serde_json::Value, index: Option<usize>) -> (u32, u32) {
    let Some(mat) = index.and_then(|i| doc["materials"].as_array().and_then(|m| m.get(i))) else {
        return (0, crate::scene::MAT_LEGACY);
    };
    let pbr = mat.get("pbrMetallicRoughness");
    let col = match pbr
        .and_then(|p| p.get("baseColorFactor"))
        .and_then(|c| c.as_array())
    {
        Some(c) if c.len() >= 3 => {
            let ch = |i: usize, d: f64| {
                ((c.get(i)
                    .and_then(|x| x.as_f64())
                    .unwrap_or(d)
                    .clamp(0.0, 1.0))
                    * 255.0)
                    .round() as u32
            };
            (ch(0, 1.0) << 16) | (ch(1, 1.0) << 8) | ch(2, 1.0)
        }
        _ => 0,
    };
    let f = |v: Option<&serde_json::Value>, d: f64| {
        v.and_then(|x| x.as_f64())
            .filter(|x| x.is_finite())
            .unwrap_or(d)
            .clamp(0.0, 1.0) as f32
    };
    let rough = f(pbr.and_then(|p| p.get("roughnessFactor")), 1.0);
    let metal = f(pbr.and_then(|p| p.get("metallicFactor")), 1.0);
    let emis_v = mat.get("emissiveFactor").and_then(|e| e.as_array());
    let emis_luma = emis_v
        .map(|a| {
            a.iter()
                .take(3)
                .filter_map(|x| x.as_f64())
                .fold(0.0f64, |m, x| m.max(x))
        })
        .unwrap_or(0.0);
    let strength = mat
        .get("extensions")
        .and_then(|e| e.get("KHR_materials_emissive_strength"))
        .and_then(|x| x.get("emissiveStrength"))
        .and_then(|x| x.as_f64())
        .unwrap_or(1.0)
        .clamp(0.0, 80.0);
    let emis = (emis_luma * strength).clamp(0.0, 1.0) as f32;
    (col, crate::scene::pack_material(rough, metal, emis))
}

#[allow(clippy::too_many_arguments)]
fn walk(
    doc: &serde_json::Value,
    buffers: &[Vec<u8>],
    node_idx: usize,
    parent: Frame,
    depth: usize,
    visits: &mut usize,
    out: &mut Vec<[V; 3]>,
    mats: &mut Vec<(u32, u32)>,
) -> Result<(), String> {
    if depth > 64 {
        return Err("glTF node nesting too deep".into());
    }
    *visits += 1;
    if *visits > MAX_NODE_VISITS {
        return Err("glTF node graph is too large or cyclic".into());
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
            if out.len() + indices.len() / 3 > MAX_TRIANGLES {
                return Err("glTF exceeds the triangle budget".into());
            }
            let props = material_props(
                doc,
                prim.get("material")
                    .and_then(|m| m.as_u64())
                    .map(|m| m as usize),
            );
            for tri in indices.chunks(3) {
                out.push([
                    frame.apply(positions[tri[0] as usize]),
                    frame.apply(positions[tri[1] as usize]),
                    frame.apply(positions[tri[2] as usize]),
                ]);
                mats.push(props);
            }
        }
    }
    if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
        for c in children {
            let ci = c.as_u64().ok_or("child node index is not a number")? as usize;
            walk(doc, buffers, ci, frame, depth + 1, visits, out, mats)?;
        }
    }
    Ok(())
}

fn parse_doc_full(
    doc: serde_json::Value,
    buffers: Vec<Vec<u8>>,
) -> Result<(Tris, Vec<(u32, u32)>), String> {
    if let Some(version) = doc["asset"]["version"].as_str() {
        if version != "2.0" {
            return Err(format!("unsupported glTF version '{version}'"));
        }
    }
    let scene_idx = doc.get("scene").and_then(|s| s.as_u64()).unwrap_or(0) as usize;
    let scene = doc["scenes"].get(scene_idx).ok_or("glTF has no scene")?;
    let roots = scene["nodes"].as_array().ok_or("scene has no nodes")?;
    let mut out = Vec::new();
    let mut mats = Vec::new();
    let mut visits = 0usize;
    for r in roots {
        let ri = r.as_u64().ok_or("scene node index is not a number")? as usize;
        walk(
            &doc,
            &buffers,
            ri,
            Frame::default(),
            0,
            &mut visits,
            &mut out,
            &mut mats,
        )?;
    }
    if out.is_empty() {
        return Err("glTF has no triangles".into());
    }
    Ok((Arc::new(out), mats))
}

fn parse_doc(doc: serde_json::Value, buffers: Vec<Vec<u8>>) -> Result<Tris, String> {
    parse_doc_full(doc, buffers).map(|(tris, _)| tris)
}

/// Parse `.gltf` JSON text. External buffers come from `external` by uri;
/// data-URI buffers are decoded here. Bufferless (GLB) documents fail.
pub fn parse_gltf_pbr(
    text: &str,
    external: &HashMap<String, Vec<u8>>,
) -> Result<(Tris, Vec<(u32, u32)>), String> {
    if text.len() > MAX_ASSET_BYTES {
        return Err(format!(
            "glTF text exceeds the {MAX_ASSET_BYTES}-byte limit"
        ));
    }
    let doc: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let buffers = resolve_buffers(&doc, None, external)?;
    parse_doc_full(doc, buffers)
}

pub fn parse_gltf(text: &str, external: &HashMap<String, Vec<u8>>) -> Result<Tris, String> {
    parse_gltf_pbr(text, external).map(|(tris, _)| tris)
}

/// Parse a `.glb` binary container (JSON chunk plus optional BIN chunk).
pub fn parse_glb_pbr(bytes: &[u8]) -> Result<(Tris, Vec<(u32, u32)>), String> {
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(format!("GLB exceeds the {MAX_ASSET_BYTES}-byte limit"));
    }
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
        let end = start.checked_add(clen).ok_or("GLB chunk length overflow")?;
        let chunk = bytes.get(start..end).ok_or("GLB chunk out of range")?;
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
    parse_doc_full(doc, buffers)
}

pub fn parse_glb(bytes: &[u8]) -> Result<Tris, String> {
    parse_glb_pbr(bytes).map(|(tris, _)| tris)
}

/// Read a file while enforcing the asset size cap before allocating.
fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    if meta.len() > MAX_ASSET_BYTES as u64 {
        return Err(format!(
            "{}: file exceeds the {MAX_ASSET_BYTES}-byte asset limit",
            path.display()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(format!(
            "{}: file exceeds the {MAX_ASSET_BYTES}-byte asset limit",
            path.display()
        ));
    }
    Ok(bytes)
}

/// Resolve an external buffer URI next to the `.gltf`, refusing absolute
/// paths, `..` components and symlinks that leave the asset directory.
fn external_buffer_path(dir: &Path, uri: &str) -> Result<std::path::PathBuf, String> {
    if uri.is_empty() || uri.contains('\0') {
        return Err("empty or invalid external buffer URI".into());
    }
    let rel = Path::new(uri);
    if rel.is_absolute() {
        return Err(format!("external buffer '{uri}' must be relative"));
    }
    if rel
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!(
            "external buffer '{uri}' escapes the asset directory"
        ));
    }
    let target = dir.join(rel);
    let dir_canon = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let target_canon = target
        .canonicalize()
        .map_err(|e| format!("{}: {e}", target.display()))?;
    if !target_canon.starts_with(&dir_canon) {
        return Err(format!(
            "external buffer '{uri}' escapes the asset directory"
        ));
    }
    if !target_canon.is_file() {
        return Err(format!("{}: not a regular file", target.display()));
    }
    Ok(target_canon)
}

/// Load a `.gltf` or `.glb` file from disk; external buffers resolve next to it
/// and must stay inside the asset folder.
pub fn load_gltf_pbr(path: &str) -> Result<(Tris, Vec<(u32, u32)>), String> {
    let bytes = read_limited(Path::new(path))?;
    if bytes.starts_with(b"glTF") {
        return parse_glb_pbr(&bytes);
    }
    let text = String::from_utf8(bytes).map_err(|e| format!("{path}: not utf8: {e}"))?;
    let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let mut external: HashMap<String, Vec<u8>> = HashMap::new();
    if let Some(arr) = doc["buffers"].as_array() {
        if arr.len() > MAX_BUFFERS {
            return Err(format!("glTF has too many buffers ({})", arr.len()));
        }
        let dir = Path::new(path).parent().unwrap_or(Path::new(""));
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        let mut total = 0usize;
        for b in arr {
            if let Some(uri) = b.get("uri").and_then(|u| u.as_str()) {
                if !uri.starts_with("data:") {
                    let p = external_buffer_path(dir, uri)?;
                    let data = read_limited(&p)?;
                    total = total
                        .checked_add(data.len())
                        .ok_or("external buffer size overflow")?;
                    if total > MAX_ASSET_BYTES {
                        return Err(format!(
                            "external glTF buffers exceed the {MAX_ASSET_BYTES}-byte limit"
                        ));
                    }
                    external.insert(uri.to_string(), data);
                }
            }
        }
    }
    parse_gltf_pbr(&text, &external)
}

pub fn load_gltf(path: &str) -> Result<Tris, String> {
    load_gltf_pbr(path).map(|(tris, _)| tris)
}

#[cfg(test)]
#[allow(clippy::approx_constant)]
mod tests {
    use super::*;

    const TRI_B64: &str = "AAAAvwAAAAAAAAC/AAAAPwAAAAAAAAC/AAAAAAAAgD8AAAA/AAABAAIA";
    const TRI_JSON: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"name":"triangle"}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],"materials":[{"name":"red"}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],"buffers":[{"byteLength":42,"uri":"data:application/octet-stream;base64,AAAAvwAAAAAAAAC/AAAAPwAAAAAAAAC/AAAAAAAAgD8AAAA/AAABAAIA"}]}"#;

    fn near(a: V, b: V) {
        assert!(
            (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6,
            "{a:?} != {b:?}"
        );
    }

    #[test]
    fn triangle_fixture_parses() {
        let tris = parse_gltf(TRI_JSON, &HashMap::new()).unwrap();
        assert_eq!(tris.len(), 1);
        near(tris[0][0], v(-0.5, 0.0, -0.5));
        near(tris[0][1], v(0.5, 0.0, -0.5));
        near(tris[0][2], v(0.0, 1.0, 0.5));
    }

    #[test]
    fn material_factors_parse_into_packed_pbr() {
        let doc = TRI_JSON.replace(
            "\"name\":\"red\"",
            "\"name\":\"red\",\"pbrMetallicRoughness\":{\"baseColorFactor\":[0.8,0.2,0.1,1],\"metallicFactor\":0.75,\"roughnessFactor\":0.25},\"emissiveFactor\":[0.1,0.2,0.3]",
        );
        let (tris, mats) = parse_gltf_pbr(&doc, &HashMap::new()).unwrap();
        assert_eq!(tris.len(), 1);
        assert_eq!(mats.len(), 1);
        assert_eq!(mats[0].0, (204 << 16) | (51 << 8) | 26);
        assert!(crate::scene::is_pbr(mats[0].1));
        assert!((crate::scene::material_metallic(mats[0].1) - 0.75).abs() < 0.01);
        assert!((crate::scene::material_roughness(mats[0].1) - 0.25).abs() < 0.01);
        assert!((crate::scene::material_emissive(mats[0].1) - 0.3).abs() < 0.01);
    }

    #[test]
    fn node_transform_applies() {
        let doc = TRI_JSON.replace(
            "\"mesh\":0",
            "\"mesh\":0,\"translation\":[1,2,3],\"scale\":[2,1,1]",
        );
        let tris = parse_gltf(&doc, &HashMap::new()).unwrap();
        near(tris[0][0], v(0.0, 2.0, 2.5));
        near(tris[0][1], v(2.0, 2.0, 2.5));
        near(tris[0][2], v(1.0, 3.0, 3.5));
    }

    #[test]
    fn missing_position_and_external_buffer_fail() {
        let doc = TRI_JSON.replace("\"POSITION\":0", "\"NORMAL\":0");
        assert!(
            parse_gltf(&doc, &HashMap::new())
                .unwrap_err()
                .contains("POSITION")
        );
        let ext = TRI_JSON.replace(
            &format!("\"uri\":\"data:application/octet-stream;base64,{TRI_B64}\""),
            "\"uri\":\"buf.bin\"",
        );
        assert!(
            parse_gltf(&ext, &HashMap::new())
                .unwrap_err()
                .contains("not supplied")
        );
        assert!(decode_base64("!!==").is_err());
    }

    #[test]
    fn glb_roundtrip() {
        fn chunk(out: &mut Vec<u8>, typ: &[u8; 4], data: &[u8], pad: u8) {
            // The declared chunk length includes padding to a 4-byte boundary.
            let padded = data.len().div_ceil(4) * 4;
            out.extend_from_slice(&(padded as u32).to_le_bytes());
            out.extend_from_slice(typ);
            out.extend_from_slice(data);
            while !out.len().is_multiple_of(4) {
                out.push(pad);
            }
        }
        let json = TRI_JSON.replace(
            &format!(",\"uri\":\"data:application/octet-stream;base64,{TRI_B64}\""),
            "",
        );
        let mut bin: Vec<u8> = Vec::new();
        for f in [-0.5f32, 0.0, -0.5, 0.5, 0.0, -0.5, 0.0, 1.0, 0.5] {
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
        near(tris[0][0], v(-0.5, 0.0, -0.5));
        near(tris[0][2], v(0.0, 1.0, 0.5));
    }

    #[test]
    fn hostile_accessor_counts_and_paths_are_rejected() {
        // Huge accessor count must fail on bounds before allocating.
        let huge = TRI_JSON.replace(
            "\"componentType\":5126,\"count\":3",
            "\"componentType\":5126,\"count\":2000000000",
        );
        assert!(parse_gltf(&huge, &HashMap::new()).is_err());
        let huge_idx = TRI_JSON.replace(
            "\"componentType\":5123,\"count\":3",
            "\"componentType\":5123,\"count\":2000000000",
        );
        assert!(parse_gltf(&huge_idx, &HashMap::new()).is_err());
        // Node cycles are stopped by the depth and visit caps.
        let cyclic = TRI_JSON.replace(
            "\"mesh\":0,\"name\":\"triangle\"",
            "\"mesh\":0,\"name\":\"triangle\",\"children\":[0]",
        );
        assert!(parse_gltf(&cyclic, &HashMap::new()).is_err());
        // Oversized text is rejected before JSON parsing.
        let big = " ".repeat(MAX_ASSET_BYTES + 1);
        assert!(parse_gltf(&big, &HashMap::new()).is_err());
        // External buffers cannot traverse outside the glTF directory.
        let dir = Path::new("target/gltf-sandbox-test");
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("ok.bin"), decode_base64(TRI_B64).unwrap()).unwrap();
        std::fs::write(
            "target/gltf-outside-test.bin",
            decode_base64(TRI_B64).unwrap(),
        )
        .unwrap();
        let base = TRI_JSON.replace(
            &format!("\"uri\":\"data:application/octet-stream;base64,{TRI_B64}\""),
            "\"uri\":\"ok.bin\"",
        );
        let gltf = dir.join("ok.gltf");
        std::fs::write(&gltf, &base).unwrap();
        assert_eq!(load_gltf(gltf.to_str().unwrap()).unwrap().len(), 1);
        for bad in ["../gltf-outside-test.bin", "/etc/passwd", "sub/../ok.bin"] {
            let doc = base.replace("\"uri\":\"ok.bin\"", &format!("\"uri\":\"{bad}\""));
            std::fs::write(&gltf, &doc).unwrap();
            let err = load_gltf(gltf.to_str().unwrap()).unwrap_err();
            assert!(
                err.contains("escapes") || err.contains("relative"),
                "{bad}: {err}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file("target/gltf-outside-test.bin");
    }
}
