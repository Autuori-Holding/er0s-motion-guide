//! Minimal glTF 2.0 runtime: GLB container, accessors, skinned meshes and
//! linear blend skinning. Enough for a rigged prop in a film, no extra crates.
#![allow(dead_code)]

use crate::math::{Basis, Frame, O, V, v};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Hard limits for untrusted GLB/glTF files.
pub const MAX_ASSET_BYTES: usize = 32 * 1024 * 1024;
const MAX_BUFFERS: usize = 64;
const MAX_NODES: usize = 10_000;
const MAX_ACCESSOR_VALUES: usize = 4_000_000;
const MAX_ANIMATIONS: usize = 256;
const MAX_CHANNELS: usize = 10_000;
const MAX_TRIANGLES: usize = 1_000_000;

/// Column-major 4x4, like glTF.
pub type Mat4 = [f64; 16];

pub const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + r] * b[c * 4 + k];
            }
            o[c * 4 + r] = s;
        }
    }
    o
}

pub fn apply(m: &Mat4, p: V) -> V {
    v(
        m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
        m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
        m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
    )
}

fn quat(q: [f64; 4]) -> Mat4 {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

fn compose(t: V, q: [f64; 4], s: V) -> Mat4 {
    let mut m = quat(q);
    for c in 0..3 {
        m[c * 4] *= s.x;
        m[c * 4 + 1] *= s.y;
        m[c * 4 + 2] *= s.z;
    }
    m[12] = t.x;
    m[13] = t.y;
    m[14] = t.z;
    m
}

fn b64(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let val = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        } as u32;
        acc = (acc << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[derive(Clone)]
pub struct Primitive {
    pub positions: Vec<V>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub col: u32,
    pub mat: u32,
}

pub struct Mesh {
    pub primitives: Vec<Primitive>,
}

pub struct Node {
    pub name: String,
    pub children: Vec<usize>,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
    pub t: V,
    pub q: [f64; 4],
    pub s: V,
    pub matrix: Option<Mat4>,
}

pub struct Skin {
    pub joints: Vec<usize>,
    pub ibm: Vec<Mat4>,
}

pub struct Channel {
    pub node: usize,
    /// `translation`, `rotation`, `scale` or `weights`.
    pub path: String,
    pub times: Vec<f64>,
    pub values: Vec<f64>,
    pub comps: usize,
    pub step: bool,
}

pub struct Animation {
    pub name: String,
    pub channels: Vec<Channel>,
}

struct Accessor {
    view: usize,
    offset: usize,
    count: usize,
    comps: usize,
    ctype: u32,
}

pub struct Asset {
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub skins: Vec<Skin>,
    pub animations: Vec<Animation>,
    pub roots: Vec<usize>,
    buffers: Vec<Vec<u8>>,
    views: Vec<(usize, usize, usize)>,
    accessors: Vec<Accessor>,
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(|x| x.as_f64()).unwrap_or(0.0)
}

fn idx(v: &Value, key: &str) -> Option<usize> {
    v.get(key).and_then(|x| x.as_u64()).map(|x| x as usize)
}

fn arr(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default()
}

impl Asset {
    /// Read a `.glb` (or a `.gltf` with embedded buffers) once per process.
    pub fn load_cached(path: &str) -> Result<Arc<Asset>, String> {
        static CACHE: OnceLock<Mutex<HashMap<String, Arc<Asset>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(hit) = cache.lock().unwrap().get(path).cloned() {
            return Ok(hit);
        }
        let meta = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        if !meta.is_file() {
            return Err(format!("{path}: not a regular file"));
        }
        if meta.len() > MAX_ASSET_BYTES as u64 {
            return Err(format!(
                "{path}: file exceeds the {MAX_ASSET_BYTES}-byte asset limit"
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(format!(
                "{path}: file exceeds the {MAX_ASSET_BYTES}-byte asset limit"
            ));
        }
        let asset = Arc::new(Asset::parse(&bytes)?);
        cache
            .lock()
            .unwrap()
            .insert(path.to_string(), Arc::clone(&asset));
        Ok(asset)
    }

    pub fn parse(bytes: &[u8]) -> Result<Asset, String> {
        if bytes.len() > MAX_ASSET_BYTES {
            return Err(format!(
                "file exceeds the {MAX_ASSET_BYTES}-byte asset limit"
            ));
        }
        let (doc, bin) = container(bytes)?;
        let mut buffers = Vec::new();
        let mut total_buffer_bytes = 0usize;
        let buffer_defs = doc
            .get("buffers")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if buffer_defs.len() > MAX_BUFFERS {
            return Err(format!("too many buffers ({})", buffer_defs.len()));
        }
        for b in buffer_defs {
            let uri = b.get("uri").and_then(|x| x.as_str()).unwrap_or("");
            let data = if uri.is_empty() {
                bin.clone()
            } else if let Some(rest) = uri.strip_prefix("data:") {
                let data = rest.split_once(',').map(|(_, d)| d).unwrap_or("");
                b64(data)
            } else {
                return Err(format!("external buffer not supported: {uri}"));
            };
            total_buffer_bytes = total_buffer_bytes
                .checked_add(data.len())
                .ok_or("buffer size overflow")?;
            if total_buffer_bytes > MAX_ASSET_BYTES {
                return Err(format!(
                    "buffers exceed the {MAX_ASSET_BYTES}-byte asset limit"
                ));
            }
            buffers.push(data);
        }
        let mut views = Vec::new();
        for view in doc
            .get("bufferViews")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
            views.push((
                idx(&view, "buffer").unwrap_or(0),
                idx(&view, "byteOffset").unwrap_or(0),
                idx(&view, "byteStride").unwrap_or(0),
            ));
        }
        let mut accessors = Vec::new();
        for acc in doc
            .get("accessors")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let comps = match acc.get("type").and_then(|x| x.as_str()).unwrap_or("SCALAR") {
                "VEC2" => 2,
                "VEC3" => 3,
                "VEC4" => 4,
                "MAT4" => 16,
                _ => 1,
            };
            accessors.push(Accessor {
                view: idx(&acc, "bufferView").ok_or("accessor without bufferView")?,
                offset: idx(&acc, "byteOffset").unwrap_or(0),
                count: idx(&acc, "count").unwrap_or(0),
                comps,
                ctype: idx(&acc, "componentType").unwrap_or(5126) as u32,
            });
        }
        let asset = Asset {
            nodes: Vec::new(),
            meshes: Vec::new(),
            skins: Vec::new(),
            animations: Vec::new(),
            roots: Vec::new(),
            buffers,
            views,
            accessors,
        };
        let mut asset = asset;
        asset.nodes = asset.read_nodes(&doc)?;
        asset.meshes = asset.read_meshes(&doc)?;
        asset.skins = asset.read_skins(&doc)?;
        asset.animations = asset.read_animations(&doc)?;
        asset.roots = doc
            .get("scenes")
            .and_then(|s| s.as_array())
            .and_then(|s| s.first())
            .and_then(|s| s.get("nodes"))
            .and_then(|n| n.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64())
                    .map(|x| x as usize)
                    .collect()
            })
            .unwrap_or_else(|| (0..asset.nodes.len()).collect());
        Ok(asset)
    }

    fn read_nodes(&self, doc: &Value) -> Result<Vec<Node>, String> {
        let mut out = Vec::new();
        let nodes = doc
            .get("nodes")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if nodes.len() > MAX_NODES {
            return Err(format!("too many nodes ({})", nodes.len()));
        }
        for n in nodes {
            let t = arr(&n["translation"]);
            let q = arr(&n["rotation"]);
            let s = arr(&n["scale"]);
            let matrix = n.get("matrix").map(|m| {
                let mut out = IDENTITY;
                for (i, x) in arr(m).iter().take(16).enumerate() {
                    out[i] = *x;
                }
                out
            });
            out.push(Node {
                name: n
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                children: n
                    .get("children")
                    .and_then(|x| x.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_u64())
                            .map(|x| x as usize)
                            .collect()
                    })
                    .unwrap_or_default(),
                mesh: idx(&n, "mesh"),
                skin: idx(&n, "skin"),
                t: v(
                    t.first().copied().unwrap_or(0.0),
                    t.get(1).copied().unwrap_or(0.0),
                    t.get(2).copied().unwrap_or(0.0),
                ),
                q: [
                    q.first().copied().unwrap_or(0.0),
                    q.get(1).copied().unwrap_or(0.0),
                    q.get(2).copied().unwrap_or(0.0),
                    q.get(3).copied().unwrap_or(1.0),
                ],
                s: v(
                    s.first().copied().unwrap_or(1.0),
                    s.get(1).copied().unwrap_or(1.0),
                    s.get(2).copied().unwrap_or(1.0),
                ),
                matrix,
            });
        }
        for n in &out {
            if n.children.iter().any(|c| *c >= out.len()) {
                return Err("node child index out of range".into());
            }
        }
        Ok(out)
    }

    /// Base colour plus packed PBR material for a glTF material index.
    /// Missing materials keep the legacy stylised shading.
    fn material_pbr(&self, doc: &Value, index: Option<usize>) -> (u32, u32) {
        let Some(mat) = index.and_then(|i| {
            doc.get("materials")
                .and_then(|m| m.as_array())
                .and_then(|m| m.get(i))
        }) else {
            return (0xcccccc, crate::scene::MAT_LEGACY);
        };
        let pbr = mat.get("pbrMetallicRoughness");
        let c = pbr
            .and_then(|p| p.get("baseColorFactor"))
            .map(arr)
            .unwrap_or_default();
        let ch = |i: usize, d: f64| {
            ((c.get(i).copied().unwrap_or(d).clamp(0.0, 1.0)) * 255.0).round() as u32
        };
        let col = (ch(0, 0.8) << 16) | (ch(1, 0.8) << 8) | ch(2, 0.8);
        let f = |v: Option<&Value>, d: f64| {
            v.and_then(|x| x.as_f64())
                .filter(|x| x.is_finite())
                .unwrap_or(d)
                .clamp(0.0, 1.0) as f32
        };
        let rough = f(pbr.and_then(|p| p.get("roughnessFactor")), 1.0);
        let metal = f(pbr.and_then(|p| p.get("metallicFactor")), 1.0);
        let emis_v = mat.get("emissiveFactor").map(arr).unwrap_or_default();
        let emis_luma = emis_v.iter().take(3).fold(0.0f64, |m, x| m.max(*x));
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

    fn read_meshes(&self, doc: &Value) -> Result<Vec<Mesh>, String> {
        let mut out = Vec::new();
        let meshes = doc
            .get("meshes")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if meshes.len() > MAX_NODES {
            return Err(format!("too many meshes ({})", meshes.len()));
        }
        for m in meshes {
            let mut mesh = Mesh {
                primitives: Vec::new(),
            };
            let prims = m
                .get("primitives")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();
            if prims.len() > 1024 {
                return Err(format!("mesh has too many primitives ({})", prims.len()));
            }
            for p in prims {
                let attrs = p.get("attributes").cloned().unwrap_or(Value::Null);
                let count = attrs
                    .get("POSITION")
                    .and_then(|x| x.as_u64())
                    .and_then(|i| self.accessors.get(i as usize))
                    .map(|a| a.count)
                    .unwrap_or(0);
                let flat = |name: &str| -> Result<Vec<f64>, String> {
                    match attrs.get(name).and_then(|x| x.as_u64()) {
                        Some(i) => self.read(i as usize),
                        None => Ok(Vec::new()),
                    }
                };
                let pos = flat("POSITION")?;
                let joints = flat("JOINTS_0")?;
                let weights = flat("WEIGHTS_0")?;
                let indices = match p.get("indices").and_then(|x| x.as_u64()) {
                    Some(i) => self.read(i as usize)?.iter().map(|x| *x as u32).collect(),
                    None => (0..count as u32).collect(),
                };
                let (col, mat) = self.material_pbr(doc, idx(&p, "material"));
                let mut primitive = Primitive {
                    positions: pos.chunks(3).map(|c| v(c[0], c[1], c[2])).collect(),
                    joints: vec![[0, 0, 0, 0]; count],
                    weights: vec![[1.0, 0.0, 0.0, 0.0]; count],
                    indices,
                    col,
                    mat,
                };
                for i in 0..count {
                    if joints.len() >= i * 4 + 4 {
                        let j = &joints[i * 4..i * 4 + 4];
                        primitive.joints[i] = [j[0] as u16, j[1] as u16, j[2] as u16, j[3] as u16];
                    }
                    if weights.len() >= i * 4 + 4 {
                        let w = &weights[i * 4..i * 4 + 4];
                        let sum: f64 = w.iter().sum();
                        let k = if sum > 1e-9 { 1.0 / sum } else { 0.0 };
                        primitive.weights[i] = [
                            (w[0] * k) as f32,
                            (w[1] * k) as f32,
                            (w[2] * k) as f32,
                            (w[3] * k) as f32,
                        ];
                    }
                }
                mesh.primitives.push(primitive);
            }
            out.push(mesh);
        }
        Ok(out)
    }

    fn read_skins(&self, doc: &Value) -> Result<Vec<Skin>, String> {
        let mut out = Vec::new();
        let skins = doc
            .get("skins")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if skins.len() > 1024 {
            return Err(format!("too many skins ({})", skins.len()));
        }
        for s in skins {
            let joints = s
                .get("joints")
                .and_then(|x| x.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64())
                        .map(|x| x as usize)
                        .collect::<Vec<usize>>()
                })
                .unwrap_or_default();
            if joints.len() > 2048 {
                return Err(format!("skin has too many joints ({})", joints.len()));
            }
            if joints.iter().any(|j| *j >= self.nodes.len()) {
                return Err("skin joint index out of range".into());
            }
            let ibm = match idx(&s, "inverseBindMatrices") {
                Some(i) => self
                    .read(i)?
                    .chunks_exact(16)
                    .map(|c| {
                        let mut m = IDENTITY;
                        m.copy_from_slice(c);
                        m
                    })
                    .collect(),
                None => vec![IDENTITY; joints.len()],
            };
            out.push(Skin { joints, ibm });
        }
        Ok(out)
    }

    fn accessor_comps(&self, index: usize) -> usize {
        self.accessors.get(index).map(|a| a.comps).unwrap_or(0)
    }

    fn read_animations(&self, doc: &Value) -> Result<Vec<Animation>, String> {
        let mut out = Vec::new();
        let animations = doc
            .get("animations")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if animations.len() > MAX_ANIMATIONS {
            return Err(format!("too many animations ({})", animations.len()));
        }
        for (ai, a) in animations.iter().enumerate() {
            let samplers = a
                .get("samplers")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();
            let mut channels = Vec::new();
            let channel_defs = a
                .get("channels")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default();
            if channel_defs.len() > MAX_CHANNELS {
                return Err(format!(
                    "animation {ai} has too many channels ({})",
                    channel_defs.len()
                ));
            }
            for ch in channel_defs {
                let Some(si) = idx(&ch, "sampler") else {
                    continue;
                };
                let Some(samp) = samplers.get(si) else {
                    continue;
                };
                let target = ch.get("target").cloned().unwrap_or(Value::Null);
                let Some(node) = idx(&target, "node") else {
                    continue;
                };
                if node >= self.nodes.len() {
                    return Err("animation target node out of range".into());
                }
                let path = target
                    .get("path")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if !matches!(path.as_str(), "translation" | "rotation" | "scale") {
                    continue;
                }
                let (Some(in_i), Some(out_i)) = (idx(samp, "input"), idx(samp, "output")) else {
                    continue;
                };
                let times = self.read(in_i)?;
                let values = self.read(out_i)?;
                let comps = self.accessor_comps(out_i).max(1);
                if times.is_empty() || values.len() < comps {
                    continue;
                }
                channels.push(Channel {
                    node,
                    path,
                    times,
                    values,
                    comps,
                    step: samp
                        .get("interpolation")
                        .and_then(|x| x.as_str())
                        .is_some_and(|i| i.eq_ignore_ascii_case("step")),
                });
            }
            let name = a
                .get("name")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("animation_{ai}"));
            out.push(Animation { name, channels });
        }
        Ok(out)
    }

    fn read(&self, index: usize) -> Result<Vec<f64>, String> {
        let acc = self
            .accessors
            .get(index)
            .ok_or(format!("accessor {index} missing"))?;
        let (buffer, offset, stride) = *self
            .views
            .get(acc.view)
            .ok_or(format!("bufferView {} missing", acc.view))?;
        let data = self
            .buffers
            .get(buffer)
            .ok_or(format!("buffer {buffer} missing"))?;
        if acc.count > MAX_ACCESSOR_VALUES {
            return Err(format!(
                "accessor {index} count {} exceeds limit",
                acc.count
            ));
        }
        let values = acc
            .count
            .checked_mul(acc.comps)
            .ok_or(format!("accessor {index} value count overflow"))?;
        if values > MAX_ACCESSOR_VALUES {
            return Err(format!("accessor {index} has too many values ({values})"));
        }
        let unit: usize = match acc.ctype {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(format!("component type {} not supported", acc.ctype)),
        };
        let elem = unit
            .checked_mul(acc.comps)
            .ok_or(format!("accessor {index} element size overflow"))?;
        if stride > 0 && stride < elem {
            return Err(format!("accessor {index} stride smaller than element"));
        }
        let step = if stride > 0 { stride } else { elem };
        let start = offset
            .checked_add(acc.offset)
            .ok_or(format!("accessor {index} offset overflow"))?;
        let need = if acc.count == 0 {
            0
        } else {
            (acc.count - 1)
                .checked_mul(step)
                .and_then(|v| v.checked_add(elem))
                .ok_or(format!("accessor {index} size overflow"))?
        };
        let end = start
            .checked_add(need)
            .ok_or(format!("accessor {index} range overflow"))?;
        if end > data.len() {
            return Err(format!("accessor {index} runs past its buffer"));
        }
        let mut out = Vec::with_capacity(values);
        for i in 0..acc.count {
            let base = start + i * step;
            for c in 0..acc.comps {
                let at = base + c * unit;
                let x = match acc.ctype {
                    5120 => data[at] as i8 as f64,
                    5121 => data[at] as f64,
                    5122 => i16::from_le_bytes([data[at], data[at + 1]]) as f64,
                    5123 => u16::from_le_bytes([data[at], data[at + 1]]) as f64,
                    5125 => {
                        u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
                            as f64
                    }
                    _ => f32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
                        as f64,
                };
                out.push(x);
            }
        }
        Ok(out)
    }

    pub fn bones(&self) -> usize {
        self.skins.first().map(|s| s.joints.len()).unwrap_or(0)
    }

    /// Local matrix of every node, with `rotations[i]` (XYZ Euler, radians)
    /// replacing the rotation of node i. Missing entries keep the file's pose.
    pub fn locals(&self, rotations: &[[f64; 3]]) -> Vec<Mat4> {
        self.locals_at(rotations, None)
    }

    /// Local matrices with an animation sampled at `anim_t` seconds and
    /// optional manual Euler overrides on top.
    pub fn locals_at(&self, rotations: &[[f64; 3]], anim: Option<(usize, f64)>) -> Vec<Mat4> {
        let mut t: Vec<V> = self.nodes.iter().map(|n| n.t).collect();
        let mut q: Vec<[f64; 4]> = self.nodes.iter().map(|n| n.q).collect();
        let mut sc: Vec<V> = self.nodes.iter().map(|n| n.s).collect();
        let mut animated = vec![false; self.nodes.len()];
        if let Some((ai, at)) = anim {
            if let Some(animation) = self.animations.get(ai) {
                for ch in &animation.channels {
                    let Some(node) = self.nodes.get(ch.node) else {
                        continue;
                    };
                    let _ = node;
                    let val = sample_channel(ch, at);
                    match ch.path.as_str() {
                        "translation" if val.len() >= 3 => {
                            t[ch.node] = v(val[0], val[1], val[2]);
                            animated[ch.node] = true;
                        }
                        "scale" if val.len() >= 3 => {
                            sc[ch.node] = v(val[0], val[1], val[2]);
                            animated[ch.node] = true;
                        }
                        "rotation" if val.len() >= 4 => {
                            let len = (val[0] * val[0]
                                + val[1] * val[1]
                                + val[2] * val[2]
                                + val[3] * val[3])
                                .sqrt();
                            if len > 1e-12 {
                                q[ch.node] =
                                    [val[0] / len, val[1] / len, val[2] / len, val[3] / len];
                                animated[ch.node] = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if let Some(m) = n.matrix {
                    if !animated[i] && rotations.get(i).is_none() {
                        return m;
                    }
                }
                let qi = match rotations.get(i) {
                    Some(r) => euler(r[0], r[1], r[2]),
                    None => q[i],
                };
                compose(t[i], qi, sc[i])
            })
            .collect()
    }

    pub fn animation_names(&self) -> Vec<&str> {
        self.animations.iter().map(|a| a.name.as_str()).collect()
    }

    pub fn animation_duration(&self, index: usize) -> f64 {
        self.animations
            .get(index)
            .map(|a| {
                a.channels
                    .iter()
                    .filter_map(|c| c.times.last().copied())
                    .fold(0.0f64, f64::max)
            })
            .unwrap_or(0.0)
    }

    fn world(&self, local: &[Mat4]) -> Vec<Mat4> {
        let mut out = vec![IDENTITY; self.nodes.len()];
        let mut stack: Vec<(usize, Mat4)> = self.roots.iter().map(|r| (*r, IDENTITY)).collect();
        let mut guard = 0;
        while let Some((i, parent)) = stack.pop() {
            guard += 1;
            if guard > 100_000 || i >= self.nodes.len() {
                break;
            }
            let m = mul(&parent, &local[i]);
            out[i] = m;
            for c in &self.nodes[i].children {
                stack.push((*c, m));
            }
        }
        out
    }

    /// Every skinned triangle in world space, with its material colour.
    pub fn triangles(&self, rotations: &[[f64; 3]]) -> Vec<(u32, [V; 3])> {
        let local = self.locals(rotations);
        self.triangles_from_locals(&local)
    }

    /// Skinned triangles at an animation time, with optional Euler overrides.
    pub fn triangles_animated(
        &self,
        anim: usize,
        t: f64,
        rotations: &[[f64; 3]],
    ) -> Vec<(u32, [V; 3])> {
        let local = self.locals_at(rotations, Some((anim, t)));
        self.triangles_from_locals(&local)
    }

    /// PBR variant: (base colour, packed material, triangle).
    pub fn pbr_triangles(&self, rotations: &[[f64; 3]]) -> Vec<(u32, u32, [V; 3])> {
        let local = self.locals(rotations);
        self.triangles_from_locals_pbr(&local)
    }

    pub fn pbr_triangles_animated(
        &self,
        anim: usize,
        t: f64,
        rotations: &[[f64; 3]],
    ) -> Vec<(u32, u32, [V; 3])> {
        let local = self.locals_at(rotations, Some((anim, t)));
        self.triangles_from_locals_pbr(&local)
    }

    fn triangles_from_locals(&self, local: &[Mat4]) -> Vec<(u32, [V; 3])> {
        self.triangles_from_locals_pbr(local)
            .into_iter()
            .map(|(c, _, p)| (c, p))
            .collect()
    }

    fn triangles_from_locals_pbr(&self, local: &[Mat4]) -> Vec<(u32, u32, [V; 3])> {
        let world = self.world(local);
        let mut out = Vec::new();
        for (ni, node) in self.nodes.iter().enumerate() {
            let Some(mi) = node.mesh else {
                continue;
            };
            let Some(mesh) = self.meshes.get(mi) else {
                continue;
            };
            let skin = node.skin.and_then(|si| self.skins.get(si));
            let joint: Vec<Mat4> = skin
                .map(|skin| {
                    skin.joints
                        .iter()
                        .enumerate()
                        .map(|(j, n)| {
                            let ibm = skin.ibm.get(j).copied().unwrap_or(IDENTITY);
                            mul(world.get(*n).unwrap_or(&IDENTITY), &ibm)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let node_world = world.get(ni).copied().unwrap_or(IDENTITY);
            for p in &mesh.primitives {
                for tri in p.indices.chunks(3) {
                    if tri.len() < 3 {
                        continue;
                    }
                    if out.len() >= MAX_TRIANGLES {
                        break;
                    }
                    let mut pts = [O; 3];
                    for (k, vi) in tri.iter().enumerate() {
                        let vi = *vi as usize;
                        let Some(pos) = p.positions.get(vi) else {
                            continue;
                        };
                        if skin.is_some() {
                            let (Some(jrow), Some(wrow)) = (p.joints.get(vi), p.weights.get(vi))
                            else {
                                continue;
                            };
                            let mut acc = O;
                            let mut sum = 0.0;
                            for (j, w) in jrow.iter().zip(wrow.iter()) {
                                let w = *w as f64;
                                if w <= 0.0 {
                                    continue;
                                }
                                let m = joint.get(*j as usize).unwrap_or(&IDENTITY);
                                acc = acc + apply(m, *pos) * w;
                                sum += w;
                            }
                            pts[k] = if sum > 1e-9 { acc * (1.0 / sum) } else { *pos };
                        } else {
                            pts[k] = apply(&node_world, *pos);
                        }
                    }
                    out.push((p.col, p.mat, pts));
                }
            }
        }
        out
    }

    /// World-space bounds of the rest pose, for framing a camera.
    pub fn bounds(&self) -> (V, V) {
        let (mut lo, mut hi) = (
            v(f64::MAX, f64::MAX, f64::MAX),
            v(f64::MIN, f64::MIN, f64::MIN),
        );
        for (_, [a, b, c]) in self.triangles(&[]) {
            for p in [a, b, c] {
                lo = v(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                hi = v(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
            }
        }
        (lo, hi)
    }
}

fn sample_channel(ch: &Channel, t: f64) -> Vec<f64> {
    let n = ch.times.len();
    let c = ch.comps.max(1);
    if n == 0 || ch.values.len() < c {
        return Vec::new();
    }
    let at = |i: usize| -> Vec<f64> {
        let s = i * c;
        ch.values
            .get(s..s + c)
            .map(|x| x.to_vec())
            .unwrap_or_default()
    };
    if t <= ch.times[0] {
        return at(0);
    }
    if t >= ch.times[n - 1] {
        return at(n - 1);
    }
    let mut i = 0usize;
    while i + 1 < n && ch.times[i + 1] <= t {
        i += 1;
    }
    let a = at(i);
    if ch.step || i + 1 >= n || a.is_empty() {
        return a;
    }
    let b = at(i + 1);
    let span = ch.times[i + 1] - ch.times[i];
    let u = if span.abs() > 1e-12 {
        ((t - ch.times[i]) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if c == 4 {
        // Normalized quaternion interpolation (nlerp is exact enough for the
        // small steps between glTF samples and stays stable at opposite signs).
        let mut bb = b.clone();
        let dot: f64 = a.iter().zip(bb.iter()).map(|(x, y)| x * y).sum();
        if dot < 0.0 {
            for y in &mut bb {
                *y = -*y;
            }
        }
        let mut out: Vec<f64> = a
            .iter()
            .zip(bb.iter())
            .map(|(x, y)| x + (y - x) * u)
            .collect();
        let len = out.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len > 1e-12 {
            for x in &mut out {
                *x /= len;
            }
        }
        return out;
    }
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| x + (y - x) * u)
        .collect()
}

/// XYZ Euler (radians) to a glTF quaternion (x, y, z, w).
pub fn euler(rx: f64, ry: f64, rz: f64) -> [f64; 4] {
    let (sx, cx) = (rx * 0.5).sin_cos();
    let (sy, cy) = (ry * 0.5).sin_cos();
    let (sz, cz) = (rz * 0.5).sin_cos();
    [
        sx * cy * cz + cx * sy * sz,
        cx * sy * cz - sx * cy * sz,
        cx * cy * sz + sx * sy * cz,
        cx * cy * cz - sx * sy * sz,
    ]
}

fn container(bytes: &[u8]) -> Result<(Value, Vec<u8>), String> {
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(format!("GLB exceeds the {MAX_ASSET_BYTES}-byte limit"));
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"glTF" {
        if bytes.len() < 20 {
            return Err("truncated GLB".into());
        }
        let len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if bytes.len() < len || len < 20 {
            return Err("truncated GLB".into());
        }
        let mut at = 12usize;
        let mut doc = Value::Null;
        let mut bin = Vec::new();
        while at.checked_add(8).is_some_and(|end| end <= len) {
            let clen = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                as usize;
            let kind =
                u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]);
            let body = at + 8;
            let end = body.checked_add(clen).ok_or("GLB chunk length overflow")?;
            if end > bytes.len() || end > len {
                return Err("GLB chunk past the file".into());
            }
            match kind {
                0x4E4F534A => {
                    doc = serde_json::from_slice(&bytes[body..end])
                        .map_err(|e| format!("GLB JSON: {e}"))?
                }
                0x004E4942 => bin = bytes[body..end].to_vec(),
                _ => {}
            }
            at = end;
        }
        if doc.is_null() {
            return Err("GLB without JSON chunk".into());
        }
        return Ok((doc, bin));
    }
    Err("not a GLB container".into())
}

pub fn draw(
    scene: &mut crate::scene::Scene,
    t: Frame,
    path: &str,
    rotations: &[[f64; 3]],
    col: u32,
) {
    match Asset::load_cached(path) {
        Ok(asset) => {
            let f = t.at(O, Basis::default());
            for (c, m, [a, b, d]) in asset.pbr_triangles(rotations) {
                scene.tri_mat(
                    f.apply(a),
                    f.apply(b),
                    f.apply(d),
                    if col == 0 { c } else { col },
                    if col == 0 {
                        m
                    } else {
                        crate::scene::MAT_LEGACY
                    },
                );
            }
        }
        Err(e) => {
            if crate::glb::warn_once(path) {
                eprintln!("glb: {e}");
            }
            scene.cuboid(t, O, v(1.0, 1.0, 1.0), 0xff00ff);
        }
    }
}

/// Draw a skinned glTF/GLB at `anim_t` seconds of the named animation.
/// Falls back to the rest pose when the animation name is absent.
pub fn draw_animated(
    scene: &mut crate::scene::Scene,
    t: Frame,
    path: &str,
    animation: &str,
    anim_t: f64,
    rotations: &[[f64; 3]],
    col: u32,
) {
    match Asset::load_cached(path) {
        Ok(asset) => {
            let index = asset
                .animations
                .iter()
                .position(|a| a.name.eq_ignore_ascii_case(animation))
                .or_else(|| {
                    asset.animations.iter().position(|a| {
                        a.name
                            .to_ascii_lowercase()
                            .contains(&animation.to_ascii_lowercase())
                    })
                });
            let tris = match index {
                Some(i) => asset.pbr_triangles_animated(i, anim_t, rotations),
                None => asset.pbr_triangles(rotations),
            };
            let f = t.at(O, Basis::default());
            for (c, m, [a, b, d]) in tris {
                scene.tri_mat(
                    f.apply(a),
                    f.apply(b),
                    f.apply(d),
                    if col == 0 { c } else { col },
                    if col == 0 {
                        m
                    } else {
                        crate::scene::MAT_LEGACY
                    },
                );
            }
        }
        Err(e) => {
            if crate::glb::warn_once(path) {
                eprintln!("glb: {e}");
            }
            scene.cuboid(t, O, v(1.0, 1.0, 1.0), 0xff00ff);
        }
    }
}

fn warn_once(path: &str) -> bool {
    static SEEN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
    seen.lock().unwrap().insert(path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_samples_and_moves_the_skinned_bar() {
        let asset = Asset::load_cached("fixtures/rigged-bar-animated.glb").unwrap();
        assert_eq!(asset.animation_names(), vec!["swing"]);
        assert!((asset.animation_duration(0) - 1.0).abs() < 1e-6);
        let rest = asset.triangles(&[]);
        let at0 = asset.triangles_animated(0, 0.0, &[]);
        let moved = asset.triangles_animated(0, 0.5, &[]);
        assert_eq!(rest.len(), moved.len());
        let mut max_rest = 0.0f64;
        let mut max_move = 0.0f64;
        for ((_, a), (_, b)) in rest.iter().zip(at0.iter()) {
            for k in 0..3 {
                max_rest = max_rest.max((a[k] - b[k]).len());
            }
        }
        for ((_, a), (_, b)) in rest.iter().zip(moved.iter()) {
            for k in 0..3 {
                max_move = max_move.max((a[k] - b[k]).len());
            }
        }
        assert!(max_rest < 1e-6, "t=0 must match rest pose: {max_rest}");
        assert!(max_move > 0.05, "mid-animation pose must move: {max_move}");
        let mut scene = crate::scene::Scene::new(false);
        draw_animated(
            &mut scene,
            Frame::default(),
            "fixtures/rigged-bar-animated.glb",
            "swing",
            0.5,
            &[],
            0,
        );
        assert_eq!(scene.triangles.len(), 28);
    }

    #[test]
    fn loads_the_rigged_bar_fixture() {
        let asset = Asset::load_cached("fixtures/rigged-bar.glb").unwrap();
        assert_eq!(asset.bones(), 3);
        let tris = asset.triangles(&[]);
        assert_eq!(tris.len(), 28);
        let (lo, hi) = asset.bounds();
        assert!((lo.y - 0.0).abs() < 1e-6, "lo.y {}", lo.y);
        assert!((hi.y - 2.0).abs() < 1e-6, "hi.y {}", hi.y);
        assert!((hi.x - 0.15).abs() < 1e-6, "hi.x {}", hi.x);
    }

    #[test]
    fn bending_the_mid_bone_moves_the_top() {
        let asset = Asset::load_cached("fixtures/rigged-bar.glb").unwrap();
        let rest = asset.bounds().1;
        let bent = asset.triangles(&[[0.0, 0.0, 0.0], [0.0, 0.0, 1.2], [0.0, 0.0, 0.0]]);
        let top = bent
            .iter()
            .flat_map(|(_, p)| p.iter())
            .fold(0.0f64, |m, p| m.max(p.x.abs()));
        assert!(top > rest.x + 0.4, "top x {top} rest {}", rest.x);
    }

    #[test]
    fn euler_and_matrix_helpers_agree() {
        let q = euler(0.0, 0.0, std::f64::consts::FRAC_PI_2);
        let m = compose(O, q, v(1.0, 1.0, 1.0));
        let p = apply(&m, v(1.0, 0.0, 0.0));
        assert!(
            (p.x - 0.0).abs() < 1e-9 && (p.y - 1.0).abs() < 1e-9,
            "{p:?}"
        );
        let twice = mul(&m, &m);
        let p = apply(&twice, v(1.0, 0.0, 0.0));
        assert!((p.x + 1.0).abs() < 1e-9, "{p:?}");
    }

    fn glb_from_json(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, data, pad) in [
            (*b"JSON", json.as_bytes().to_vec(), b' '),
            (*b"BIN\0", bin.to_vec(), 0),
        ] {
            let mut padded = data;
            while !padded.len().is_multiple_of(4) {
                padded.push(pad);
            }
            body.extend_from_slice(&(padded.len() as u32).to_le_bytes());
            body.extend_from_slice(&kind);
            body.extend_from_slice(&padded);
        }
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&((12 + body.len()) as u32).to_le_bytes());
        glb.extend_from_slice(&body);
        glb
    }

    #[test]
    fn glb_material_factors_become_pbr_triangles() {
        let doc = serde_json::json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
            "materials": [{
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.8, 0.2, 0.2, 1.0],
                    "metallicFactor": 0.6,
                    "roughnessFactor": 0.3
                },
                "emissiveFactor": [0.0, 0.5, 0.0]
            }],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 6}
            ],
            "buffers": [{"byteLength": 42}]
        });
        let mut bin = vec![0u8; 42];
        for (i, x) in [-0.5f32, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .enumerate()
        {
            bin[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }
        for (i, x) in [0u16, 1, 2].iter().enumerate() {
            bin[36 + i * 2..38 + i * 2].copy_from_slice(&x.to_le_bytes());
        }
        let glb = glb_from_json(&doc.to_string(), &bin);
        let asset = Asset::parse(&glb).unwrap();
        let tris = asset.pbr_triangles(&[]);
        assert_eq!(tris.len(), 1);
        let (col, mat, _) = tris[0];
        assert_eq!(col, (204 << 16) | (51 << 8) | 51);
        assert!((crate::scene::material_metallic(mat) - 0.6).abs() < 0.01);
        assert!((crate::scene::material_roughness(mat) - 0.3).abs() < 0.01);
        assert!((crate::scene::material_emissive(mat) - 0.5).abs() < 0.01);
    }

    #[test]
    fn hostile_counts_and_sizes_are_rejected() {
        let huge = serde_json::json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "accessors": [{
                "bufferView": 0,
                "componentType": 5126,
                "count": 2000000000u64,
                "type": "VEC3"
            }],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
            "buffers": [{"byteLength": 36}]
        });
        let glb = glb_from_json(&huge.to_string(), &[0u8; 36]);
        let err = Asset::parse(&glb).err().expect("huge accessor must fail");
        assert!(err.contains("exceeds limit"), "{err}");
        let truncated = glb_from_json("{}", &[]);
        let bad_len = &truncated[..8];
        assert!(Asset::parse(bad_len).is_err());
        let mut cut = truncated.clone();
        let len = cut.len() as u32;
        cut[8..12].copy_from_slice(&(len + 100).to_le_bytes());
        assert!(Asset::parse(&cut).is_err());
        let path = "target/glb-size-limit-test.glb";
        let _ = std::fs::remove_file(path);
        let f = std::fs::File::create(path).unwrap();
        f.set_len((MAX_ASSET_BYTES + 1) as u64).unwrap();
        let err = Asset::load_cached(path)
            .err()
            .expect("oversized file must fail");
        assert!(err.contains("asset limit"), "{err}");
        let _ = std::fs::remove_file(path);
    }
}
