//! Minimal glTF 2.0 runtime: GLB container, accessors, skinned meshes and
//! linear blend skinning. Enough for a rigged prop in a film, no extra crates.
#![allow(dead_code)]

use crate::math::{Basis, Frame, O, V, v};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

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
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let asset = Arc::new(Asset::parse(&bytes)?);
        cache
            .lock()
            .unwrap()
            .insert(path.to_string(), Arc::clone(&asset));
        Ok(asset)
    }

    pub fn parse(bytes: &[u8]) -> Result<Asset, String> {
        let (doc, bin) = container(bytes)?;
        let mut buffers = Vec::new();
        for b in doc
            .get("buffers")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let uri = b.get("uri").and_then(|x| x.as_str()).unwrap_or("");
            if uri.is_empty() {
                buffers.push(bin.clone());
            } else if let Some(rest) = uri.strip_prefix("data:") {
                let data = rest.split_once(',').map(|(_, d)| d).unwrap_or("");
                buffers.push(b64(data));
            } else {
                return Err(format!("external buffer not supported: {uri}"));
            }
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
            roots: Vec::new(),
            buffers,
            views,
            accessors,
        };
        let mut asset = asset;
        asset.nodes = asset.read_nodes(&doc)?;
        asset.meshes = asset.read_meshes(&doc)?;
        asset.skins = asset.read_skins(&doc)?;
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
        for n in doc
            .get("nodes")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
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
        Ok(out)
    }

    fn material_col(&self, doc: &Value, index: Option<usize>) -> u32 {
        let mat = index.and_then(|i| {
            doc.get("materials")
                .and_then(|m| m.as_array())
                .and_then(|m| m.get(i))
        });
        let c = mat
            .and_then(|m| m.get("pbrMetallicRoughness"))
            .and_then(|p| p.get("baseColorFactor"))
            .map(arr)
            .unwrap_or_default();
        let ch = |i: usize, d: f64| {
            ((c.get(i).copied().unwrap_or(d).clamp(0.0, 1.0)) * 255.0).round() as u32
        };
        (ch(0, 0.8) << 16) | (ch(1, 0.8) << 8) | ch(2, 0.8)
    }

    fn read_meshes(&self, doc: &Value) -> Result<Vec<Mesh>, String> {
        let mut out = Vec::new();
        for m in doc
            .get("meshes")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let mut mesh = Mesh {
                primitives: Vec::new(),
            };
            for p in m
                .get("primitives")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default()
            {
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
                let mut primitive = Primitive {
                    positions: pos.chunks(3).map(|c| v(c[0], c[1], c[2])).collect(),
                    joints: vec![[0, 0, 0, 0]; count],
                    weights: vec![[1.0, 0.0, 0.0, 0.0]; count],
                    indices,
                    col: self.material_col(doc, idx(&p, "material")),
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
        for s in doc
            .get("skins")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
        {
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
            let ibm = match idx(&s, "inverseBindMatrices") {
                Some(i) => self
                    .read(i)?
                    .chunks(16)
                    .map(|c| {
                        let mut m = IDENTITY;
                        m.copy_from_slice(&c[..16]);
                        m
                    })
                    .collect(),
                None => vec![IDENTITY; joints.len()],
            };
            out.push(Skin { joints, ibm });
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
        let unit = match acc.ctype {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(format!("component type {} not supported", acc.ctype)),
        };
        let elem = unit * acc.comps;
        let step = if stride > 0 { stride } else { elem };
        let start = offset + acc.offset;
        let need = if acc.count == 0 {
            0
        } else {
            (acc.count - 1) * step + elem
        };
        if start + need > data.len() {
            return Err(format!("accessor {index} runs past its buffer"));
        }
        let mut out = Vec::with_capacity(acc.count * acc.comps);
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
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if let Some(m) = n.matrix {
                    return m;
                }
                let q = match rotations.get(i) {
                    Some(r) => euler(r[0], r[1], r[2]),
                    None => n.q,
                };
                compose(n.t, q, n.s)
            })
            .collect()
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
        let world = self.world(&local);
        let mut out = Vec::new();
        for (ni, node) in self.nodes.iter().enumerate() {
            let (Some(mi), Some(si)) = (node.mesh, node.skin) else {
                continue;
            };
            let (Some(mesh), Some(skin)) = (self.meshes.get(mi), self.skins.get(si)) else {
                continue;
            };
            let joint: Vec<Mat4> = skin
                .joints
                .iter()
                .enumerate()
                .map(|(j, n)| {
                    let ibm = skin.ibm.get(j).copied().unwrap_or(IDENTITY);
                    mul(world.get(*n).unwrap_or(&IDENTITY), &ibm)
                })
                .collect();
            let _ = ni;
            for p in &mesh.primitives {
                for tri in p.indices.chunks(3) {
                    if tri.len() < 3 {
                        continue;
                    }
                    let mut pts = [O; 3];
                    for (k, vi) in tri.iter().enumerate() {
                        let vi = *vi as usize;
                        let Some(pos) = p.positions.get(vi) else {
                            continue;
                        };
                        let mut acc = O;
                        let mut sum = 0.0;
                        for (j, w) in p.joints[vi].iter().zip(p.weights[vi].iter()) {
                            let w = *w as f64;
                            if w <= 0.0 {
                                continue;
                            }
                            let m = joint.get(*j as usize).unwrap_or(&IDENTITY);
                            acc = acc + apply(m, *pos) * w;
                            sum += w;
                        }
                        pts[k] = if sum > 1e-9 { acc * (1.0 / sum) } else { *pos };
                    }
                    out.push((p.col, pts));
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
    if bytes.len() >= 4 && &bytes[0..4] == b"glTF" {
        let len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if bytes.len() < len || len < 20 {
            return Err("truncated GLB".into());
        }
        let mut at = 12;
        let mut doc = Value::Null;
        let mut bin = Vec::new();
        while at + 8 <= len {
            let clen = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                as usize;
            let kind =
                u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]);
            let body = at + 8;
            if body + clen > bytes.len() {
                return Err("GLB chunk past the file".into());
            }
            match kind {
                0x4E4F534A => {
                    doc = serde_json::from_slice(&bytes[body..body + clen])
                        .map_err(|e| format!("GLB JSON: {e}"))?
                }
                0x004E4942 => bin = bytes[body..body + clen].to_vec(),
                _ => {}
            }
            at = body + clen;
        }
        if doc.is_null() {
            return Err("GLB without a JSON chunk".into());
        }
        Ok((doc, bin))
    } else {
        let doc: Value = serde_json::from_slice(bytes).map_err(|e| format!("glTF JSON: {e}"))?;
        Ok((doc, Vec::new()))
    }
}

/// Draw a skinned glTF/GLB at `t`, bending the bones by `rotations`
/// (XYZ Euler radians per joint). Colour 0 keeps the material colour.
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
            for (c, [a, b, d]) in asset.triangles(rotations) {
                scene.tri(
                    f.apply(a),
                    f.apply(b),
                    f.apply(d),
                    if col == 0 { c } else { col },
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
}
