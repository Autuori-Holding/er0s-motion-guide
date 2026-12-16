//! Minimal Rust port of CozyClay's motion3 take creator: a motion spec
//! (cozyclay.motion-spec.v1) with keyed channels is baked per frame on the
//! X Bot / Y Bot rig and written as a cozyclay.take.v3 (local quaternions per
//! bone per frame plus the hips position). Pure math, no DOM or three.js.
//!
//! Ported from src/motion3/compiler/{math,skeleton,channels,pose,limbs}.js
//! and src/motion3/take.js. Not yet ported: skills, anchors, props, fits,
//! objects, generators, flow/overlap, idle, auto rules, fixes and QA.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};

type V3 = [f64; 3];
type M3 = [[f64; 3]; 3];

const PI: f64 = std::f64::consts::PI;

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn norm(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-12 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 0.0]
    }
}
fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    x.min(hi).max(lo)
}
fn mul(a: M3, b: M3) -> M3 {
    let mut c = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    c
}
fn apply(r: M3, v: V3) -> V3 {
    [
        r[0][0] * v[0] + r[0][1] * v[1] + r[0][2] * v[2],
        r[1][0] * v[0] + r[1][1] * v[1] + r[1][2] * v[2],
        r[2][0] * v[0] + r[2][1] * v[1] + r[2][2] * v[2],
    ]
}
fn transpose(r: M3) -> M3 {
    [
        [r[0][0], r[1][0], r[2][0]],
        [r[0][1], r[1][1], r[2][1]],
        [r[0][2], r[1][2], r[2][2]],
    ]
}
fn rx(deg: f64) -> M3 {
    let t = deg * PI / 180.0;
    let (c, s) = (t.cos(), t.sin());
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}
fn ry(deg: f64) -> M3 {
    let t = deg * PI / 180.0;
    let (c, s) = (t.cos(), t.sin());
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}
fn rz(deg: f64) -> M3 {
    let t = deg * PI / 180.0;
    let (c, s) = (t.cos(), t.sin());
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}
fn axis_rot(axis: V3, deg: f64) -> M3 {
    let [x, y, z] = norm(axis);
    let t = deg * PI / 180.0;
    let (c, s) = (t.cos(), t.sin());
    let k = 1.0 - c;
    [
        [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
        [y * x * k + z * s, c + y * y * k, y * z * k - x * s],
        [z * x * k - y * s, z * y * k + x * s, c + z * z * k],
    ]
}
fn frame(d: V3, p: V3) -> M3 {
    let a = norm(d);
    let mut b = sub(p, scale(a, dot(p, a)));
    if len(b) < 1e-9 {
        b = sub([0.0, 1.0, 0.0], scale(a, a[1]));
        if len(b) < 1e-9 {
            b = sub([1.0, 0.0, 0.0], scale(a, a[0]));
        }
    }
    b = norm(b);
    let c = cross(a, b);
    [[a[0], b[0], c[0]], [a[1], b[1], c[1]], [a[2], b[2], c[2]]]
}
fn align(d0: V3, p0: V3, d1: V3, p1: V3) -> M3 {
    mul(frame(d1, p1), transpose(frame(d0, p0)))
}
fn quat_from_mat(r: M3) -> [f64; 4] {
    let (m00, m11, m22) = (r[0][0], r[1][1], r[2][2]);
    let tr = m00 + m11 + m22;
    let (mut x, mut y, mut z, mut w);
    if tr > 0.0 {
        let s = 0.5 / (tr + 1.0).sqrt();
        w = 0.25 / s;
        x = (r[2][1] - r[1][2]) * s;
        y = (r[0][2] - r[2][0]) * s;
        z = (r[1][0] - r[0][1]) * s;
    } else if m00 > m11 && m00 > m22 {
        let s = 2.0 * (1.0 + m00 - m11 - m22).sqrt();
        w = (r[2][1] - r[1][2]) / s;
        x = 0.25 * s;
        y = (r[0][1] + r[1][0]) / s;
        z = (r[0][2] + r[2][0]) / s;
    } else if m11 > m22 {
        let s = 2.0 * (1.0 + m11 - m00 - m22).sqrt();
        w = (r[0][2] - r[2][0]) / s;
        x = (r[0][1] + r[1][0]) / s;
        y = 0.25 * s;
        z = (r[1][2] + r[2][1]) / s;
    } else {
        let s = 2.0 * (1.0 + m22 - m00 - m11).sqrt();
        w = (r[1][0] - r[0][1]) / s;
        x = (r[0][2] + r[2][0]) / s;
        y = (r[1][2] + r[2][1]) / s;
        z = 0.25 * s;
    }
    let l = (x * x + y * y + z * z + w * w).sqrt();
    if l > 1e-12 {
        x /= l;
        y /= l;
        z /= l;
        w /= l;
    } else {
        x = 0.0;
        y = 0.0;
        z = 0.0;
        w = 1.0;
    }
    [x, y, z, w]
}
fn mat_from_quat(q: [f64; 4]) -> M3 {
    let [x, y, z, w] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

#[derive(serde::Deserialize)]
struct RigJson {
    model: String,
    bones: Vec<BoneJson>,
    landmarks: LandmarksJson,
}
#[derive(serde::Deserialize)]
struct BoneJson {
    name: String,
    parent: i32,
    #[serde(rename = "localPos")]
    local_pos: [f64; 3],
    #[serde(rename = "localQuat")]
    local_quat: [f64; 4],
    #[serde(rename = "worldPos")]
    world_pos: [f64; 3],
    #[serde(rename = "worldQuat")]
    world_quat: [f64; 4],
}
#[derive(serde::Deserialize)]
struct LandmarksJson {
    mouth: [f64; 3],
    #[serde(rename = "headEllipsoid")]
    head_ellipsoid: HeadEllipsoidJson,
    #[serde(rename = "headJoint")]
    head_joint: Option<[f64; 3]>,
    #[serde(rename = "headTop")]
    head_top: Option<[f64; 3]>,
    sole: SoleJson,
}
#[derive(serde::Deserialize)]
struct HeadEllipsoidJson {
    centre: [f64; 3],
    radii: [f64; 3],
}
#[derive(serde::Deserialize)]
struct SoleJson {
    #[serde(default)]
    ball: f64,
    #[serde(default)]
    tip: f64,
    heel: Option<[f64; 3]>,
}

pub struct Landmarks {
    pub mouth: V3,
    pub head_centre: V3,
    pub head_radii: V3,
    pub sole_ball: f64,
    pub sole_tip: f64,
    pub sole_heel: Option<V3>,
}

pub struct Skeleton {
    pub model: String,
    pub names: Vec<String>,
    pub index: HashMap<String, usize>,
    pub parent: Vec<i32>,
    pub subtree: Vec<Vec<usize>>,
    pub rest_local_pos: Vec<V3>,
    pub rest_local_rot: Vec<M3>,
    pub rest_world_pos: Vec<V3>,
    pub rest_world_rot: Vec<M3>,
    pub landmarks: Landmarks,
}

impl Skeleton {
    pub fn from_json(text: &str) -> Result<Skeleton, String> {
        let rig: RigJson = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();
        let index: HashMap<String, usize> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), i))
            .collect();
        let parent: Vec<i32> = rig.bones.iter().map(|b| b.parent).collect();
        let n = names.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, &p) in parent.iter().enumerate() {
            if p >= 0 && (p as usize) < n {
                children[p as usize].push(i);
            }
        }
        let mut subtree: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, sub) in subtree.iter_mut().enumerate() {
            let mut stack = vec![i];
            let mut out = Vec::new();
            while let Some(j) = stack.pop() {
                out.push(j);
                for &c in &children[j] {
                    stack.push(c);
                }
            }
            *sub = out;
        }
        let cm = 0.01;
        let rest_local_pos: Vec<V3> = rig.bones.iter().map(|b| scale(b.local_pos, cm)).collect();
        let rest_local_rot: Vec<M3> = rig
            .bones
            .iter()
            .map(|b| mat_from_quat(b.local_quat))
            .collect();
        let rest_world_pos: Vec<V3> = rig.bones.iter().map(|b| scale(b.world_pos, cm)).collect();
        let rest_world_rot: Vec<M3> = rig
            .bones
            .iter()
            .map(|b| mat_from_quat(b.world_quat))
            .collect();
        let l = &rig.landmarks;
        let landmarks = Landmarks {
            mouth: scale(l.mouth, cm),
            head_centre: scale(l.head_ellipsoid.centre, cm),
            head_radii: scale(l.head_ellipsoid.radii, cm),
            sole_ball: l.sole.ball * cm,
            sole_tip: l.sole.tip * cm,
            sole_heel: l.sole.heel.map(|h| scale(h, cm)),
        };
        Ok(Skeleton {
            model: rig.model,
            names,
            index,
            parent,
            subtree,
            rest_local_pos,
            rest_local_rot,
            rest_world_pos,
            rest_world_rot,
            landmarks,
        })
    }

    fn idx(&self, name: &str) -> Result<usize, String> {
        self.index
            .get(name)
            .copied()
            .ok_or_else(|| format!("rig {} has no bone {name}", self.model))
    }
}

/// Skeleton for a shipped rig id: x-bot-tpose or y-bot-tpose.
pub fn skeleton_for(model: &str) -> Result<Skeleton, String> {
    let text = match model {
        "x-bot-tpose" => include_str!("../assets/motion3/x-bot-tpose.json"),
        "y-bot-tpose" => include_str!("../assets/motion3/y-bot-tpose.json"),
        other => return Err(format!("Unknown rig '{other}' (x-bot-tpose, y-bot-tpose)")),
    };
    Skeleton::from_json(text)
}

#[derive(Clone)]
pub struct State {
    pub p: Vec<V3>,
    pub r: Vec<M3>,
}

fn rest_state(sk: &Skeleton) -> State {
    State {
        p: sk.rest_world_pos.clone(),
        r: sk.rest_world_rot.clone(),
    }
}

fn rotate_subtree(sk: &Skeleton, s: &mut State, b: usize, pivot: V3, r: M3) {
    for &j in &sk.subtree[b] {
        s.p[j] = add(pivot, apply(r, sub(s.p[j], pivot)));
        s.r[j] = mul(r, s.r[j]);
    }
}

// ---- channels ----

#[derive(Clone, Debug)]
pub enum ChanVal {
    Num(f64),
    Vec(V3),
    Map(BTreeMap<String, f64>),
}

#[derive(Clone)]
pub struct Key {
    pub f: i64,
    pub set: HashMap<String, ChanVal>,
    pub step: Vec<String>,
}

pub struct Spec {
    pub fps: u32,
    pub frames: usize,
    pub keys: Vec<Key>,
    pub label: Option<String>,
}

fn parse_vec3(v: &serde_json::Value) -> Option<V3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

fn parse_chan_val(v: &serde_json::Value) -> Result<ChanVal, String> {
    if let Some(n) = v.as_f64() {
        return Ok(ChanVal::Num(n));
    }
    if let Some(a) = v.as_array() {
        if let Some(vec) = parse_vec3(&serde_json::Value::Array(a.clone())) {
            return Ok(ChanVal::Vec(vec));
        }
        return Err("channel array must be [x, y, z]".into());
    }
    if let Some(o) = v.as_object() {
        let mut m = BTreeMap::new();
        for (k, x) in o {
            m.insert(
                k.clone(),
                x.as_f64().ok_or("map channel value must be a number")?,
            );
        }
        return Ok(ChanVal::Map(m));
    }
    Err("channel value must be a number, [x, y, z] or { preset: weight }".into())
}

pub fn parse_spec(v: &serde_json::Value) -> Result<Spec, String> {
    let schema = v
        .get("schema")
        .and_then(|s| s.as_str())
        .ok_or("spec.schema must be \"cozyclay.motion-spec.v1\"")?;
    if schema != "cozyclay.motion-spec.v1" {
        return Err(format!(
            "spec.schema must be \"cozyclay.motion-spec.v1\", got \"{schema}\""
        ));
    }
    let fps = v.get("fps").and_then(|x| x.as_u64()).unwrap_or(24) as u32;
    if fps == 0 || fps > 240 {
        return Err("spec.fps must be 1..240".into());
    }
    let keys_v = v
        .get("keys")
        .and_then(|k| k.as_array())
        .ok_or("spec.keys must be an array of { f, set, step? }")?;
    let mut keys = Vec::with_capacity(keys_v.len());
    let mut max_f: i64 = 0;
    for (i, kv) in keys_v.iter().enumerate() {
        let f = kv
            .get("f")
            .and_then(|x| x.as_i64())
            .ok_or_else(|| format!("keys[{i}].f must be an integer frame"))?;
        if f < 0 {
            return Err(format!("keys[{i}].f = {f} is outside 0..frames-1"));
        }
        max_f = max_f.max(f);
        let set_v = kv
            .get("set")
            .and_then(|x| x.as_object())
            .ok_or_else(|| format!("keys[{i}] needs set: {{ channel: value }}"))?;
        let mut set = HashMap::new();
        for (ch, val) in set_v {
            set.insert(ch.clone(), parse_chan_val(val)?);
        }
        let step = kv
            .get("step")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        keys.push(Key { f, set, step });
    }
    let frames = match v.get("frames") {
        Some(serde_json::Value::String(s)) if s == "auto" => (max_f + 1).max(1) as usize,
        Some(x) => {
            let n = x
                .as_i64()
                .ok_or("spec.frames must be an integer or \"auto\"")?;
            if !(1..=20000).contains(&n) {
                return Err("spec.frames must be 1..20000".into());
            }
            n as usize
        }
        None => return Err("spec.frames is required".into()),
    };
    for (i, k) in keys.iter().enumerate() {
        if k.f >= frames as i64 {
            return Err(format!(
                "keys[{i}].f = {} is outside 0..{} (spec.frames {frames})",
                k.f,
                frames - 1
            ));
        }
    }
    let label = v
        .get("label")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    Ok(Spec {
        fps,
        frames,
        keys,
        label,
    })
}

#[derive(Clone)]
pub enum BakedChannel {
    Num(Vec<f64>),
    Vec(Vec<V3>),
    Map(Vec<BTreeMap<String, f64>>),
}

fn pchip_slopes(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = y.len();
    let mut m = vec![0.0; n];
    for i in 1..n.saturating_sub(1) {
        let h0 = x[i] - x[i - 1];
        let h1 = x[i + 1] - x[i];
        let d0 = (y[i] - y[i - 1]) / h0;
        let d1 = (y[i + 1] - y[i]) / h1;
        if d0 * d1 > 0.0 {
            let w1 = 2.0 * h1 + h0;
            let w2 = h1 + 2.0 * h0;
            m[i] = (w1 + w2) / (w1 / d0 + w2 / d1);
        }
    }
    m
}

fn pchip_eval(x: &[f64], y: &[f64], m: &[f64], q: f64) -> f64 {
    if x.len() == 1 || q <= x[0] {
        return y[0];
    }
    if q >= x[x.len() - 1] {
        return y[y.len() - 1];
    }
    let mut i = 0usize;
    while i + 1 < x.len() && q > x[i + 1] {
        i += 1;
    }
    if i + 1 >= x.len() {
        return y[y.len() - 1];
    }
    let h = x[i + 1] - x[i];
    let t = (q - x[i]) / h;
    let t2 = t * t;
    let t3 = t2 * t;
    (2.0 * t3 - 3.0 * t2 + 1.0) * y[i]
        + (t3 - 2.0 * t2 + t) * h * m[i]
        + (-2.0 * t3 + 3.0 * t2) * y[i + 1]
        + (t3 - t2) * h * m[i + 1]
}

fn bake_series(x: &[f64], y: &[f64], steps: &[bool], frames: usize) -> Vec<f64> {
    let m = pchip_slopes(x, y);
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let q = f as f64;
        let mut v = pchip_eval(x, y, &m, q);
        for i in 1..x.len() {
            if steps[i] && q >= x[i - 1] && q < x[i] {
                v = y[i - 1];
                break;
            }
        }
        out.push(v);
    }
    out
}

pub fn bake_channels(keys: &[Key], frames: usize) -> HashMap<String, BakedChannel> {
    let mut by_channel: HashMap<String, Vec<(i64, ChanVal, bool)>> = HashMap::new();
    let mut sorted: Vec<&Key> = keys.iter().collect();
    sorted.sort_by_key(|k| k.f);
    for key in sorted {
        for (ch, val) in &key.set {
            let step = key.step.iter().any(|s| s == ch);
            by_channel
                .entry(ch.clone())
                .or_default()
                .push((key.f, val.clone(), step));
        }
    }
    let mut out = HashMap::new();
    for (ch, list) in by_channel {
        // later keys at the same frame win
        let mut dedup: Vec<(i64, ChanVal, bool)> = Vec::new();
        for item in list {
            if let Some(last) = dedup.last_mut() {
                if last.0 == item.0 {
                    *last = item;
                    continue;
                }
            }
            dedup.push(item);
        }
        let x: Vec<f64> = dedup.iter().map(|k| k.0 as f64).collect();
        let steps: Vec<bool> = dedup.iter().map(|k| k.2).collect();
        let baked = match &dedup[0].1 {
            ChanVal::Num(_) => {
                let y: Vec<f64> = dedup
                    .iter()
                    .map(|k| match &k.1 {
                        ChanVal::Num(v) => *v,
                        _ => 0.0,
                    })
                    .collect();
                BakedChannel::Num(bake_series(&x, &y, &steps, frames))
            }
            ChanVal::Vec(_) => {
                let mut comps: Vec<Vec<f64>> = vec![Vec::new(); 3];
                for k in &dedup {
                    let v = match &k.1 {
                        ChanVal::Vec(v) => *v,
                        _ => [0.0; 3],
                    };
                    for c in 0..3 {
                        comps[c].push(v[c]);
                    }
                }
                let baked: Vec<Vec<f64>> = comps
                    .iter()
                    .map(|y| bake_series(&x, y, &steps, frames))
                    .collect();
                let frames_v: Vec<V3> = baked[0]
                    .iter()
                    .zip(&baked[1])
                    .zip(&baked[2])
                    .map(|((a, b), c)| [*a, *b, *c])
                    .collect();
                BakedChannel::Vec(frames_v)
            }
            ChanVal::Map(_) => {
                let mut names: Vec<String> = Vec::new();
                for k in &dedup {
                    if let ChanVal::Map(m) = &k.1 {
                        for n in m.keys() {
                            if !names.contains(n) {
                                names.push(n.clone());
                            }
                        }
                    }
                }
                names.sort();
                let series: Vec<Vec<f64>> = names
                    .iter()
                    .map(|name| {
                        let y: Vec<f64> = dedup
                            .iter()
                            .map(|k| match &k.1 {
                                ChanVal::Map(m) => *m.get(name).unwrap_or(&0.0),
                                _ => 0.0,
                            })
                            .collect();
                        bake_series(&x, &y, &steps, frames)
                    })
                    .collect();
                let mut frames_v = Vec::with_capacity(frames);
                for f in 0..frames {
                    let mut m = BTreeMap::new();
                    for (name, s) in names.iter().zip(&series) {
                        m.insert(name.clone(), s[f]);
                    }
                    frames_v.push(m);
                }
                BakedChannel::Map(frames_v)
            }
        };
        out.insert(ch, baked);
    }
    out
}

struct Channels<'a> {
    baked: &'a HashMap<String, BakedChannel>,
    f: usize,
}

impl<'a> Channels<'a> {
    fn num(&self, ch: &str, default: f64) -> f64 {
        match self.baked.get(ch) {
            Some(BakedChannel::Num(v)) => v.get(self.f).copied().unwrap_or(default),
            _ => default,
        }
    }
    fn vec3(&self, ch: &str) -> Option<V3> {
        match self.baked.get(ch) {
            Some(BakedChannel::Vec(v)) => v.get(self.f).copied(),
            _ => None,
        }
    }
    fn map(&self, ch: &str) -> Option<&BTreeMap<String, f64>> {
        match self.baked.get(ch) {
            Some(BakedChannel::Map(v)) => v.get(self.f),
            _ => None,
        }
    }
}

// ---- limbs ----

const ELBOW_FOLD: f64 = 145.0;
const ELBOW_STOP: f64 = 150.0;
const KNEE_FOLD: f64 = 150.0;
const KNEE_STOP: f64 = 160.0;
const ELBOW_REST: V3 = [0.0, 0.0, -1.0];
const KNEE_REST: V3 = [0.0, 0.0, 1.0];

fn carried(sk: &Skeleton, s: &State, b: usize, rest_dir: V3) -> V3 {
    apply(s.r[b], apply(transpose(sk.rest_world_rot[b]), rest_dir))
}
fn reach_at(a: f64, b: f64, deg: f64) -> f64 {
    (a * a + b * b + 2.0 * a * b * (deg * PI / 180.0).cos()).sqrt()
}
fn flexion_at(a: f64, b: f64, d: f64) -> f64 {
    (((d * d - a * a - b * b) / (2.0 * a * b)).clamp(-1.0, 1.0)).acos() * 180.0 / PI
}
fn arm_reach(a: f64, b: f64, d: f64, fold: f64, stop: f64) -> f64 {
    let k = reach_at(a, b, fold);
    if d >= k {
        return d;
    }
    let w = k - reach_at(a, b, stop);
    if d > k - 2.0 * w {
        d + (k - d) * (k - d) / (4.0 * w)
    } else {
        k - w
    }
}
fn fold_point(s: V3, t: V3, a: f64, b: f64, back: V3, fold: f64, stop: f64) -> V3 {
    let k = reach_at(a, b, fold);
    let d = len(sub(t, s));
    if d >= k {
        return t;
    }
    let r = arm_reach(a, b, d, fold, stop);
    let m = scale(back, reach_at(a, b, stop));
    let c = add(s, m);
    let e = sub(t, c);
    let u = if len(e) > 1e-9 {
        norm(e)
    } else {
        scale(back, -1.0)
    };
    let em = dot(u, m);
    add(
        c,
        scale(u, -em + (em * em - dot(m, m) + r * r).max(0.0).sqrt()),
    )
}
fn back_of(sk: &Skeleton, s: &State) -> V3 {
    let b = sk
        .index
        .get("Spine2")
        .or_else(|| sk.index.get("Hips"))
        .copied()
        .unwrap_or(0);
    carried(sk, s, b, [0.0, 0.0, -1.0])
}
fn up_of(sk: &Skeleton, s: &State) -> V3 {
    let b = sk.index.get("Hips").copied().unwrap_or(0);
    carried(sk, s, b, [0.0, 1.0, 0.0])
}
fn elbow_fold(a: f64, b: f64, deg: f64) -> f64 {
    flexion_at(
        a,
        b,
        arm_reach(a, b, reach_at(a, b, deg), ELBOW_FOLD, ELBOW_STOP),
    )
}
fn limit_fold(sk: &Skeleton, s: &mut State, side: &str) {
    let a = sk.idx(&format!("{side}Arm")).unwrap_or(0);
    let fa = sk.idx(&format!("{side}ForeArm")).unwrap_or(0);
    let h = sk.idx(&format!("{side}Hand")).unwrap_or(0);
    let up = sub(s.p[fa], s.p[a]);
    let down = sub(s.p[h], s.p[fa]);
    let deg = dot(norm(up), norm(down)).clamp(-1.0, 1.0).acos() * 180.0 / PI;
    let n = cross(up, down);
    if deg > ELBOW_FOLD && len(n) > 1e-12 {
        let turn = elbow_fold(len(up), len(down), deg) - deg;
        rotate_subtree(sk, s, fa, s.p[fa], axis_rot(n, turn));
    }
}
#[allow(clippy::too_many_arguments)]
fn two_bone(
    sk: &Skeleton,
    s: &mut State,
    root: usize,
    mid: usize,
    end: usize,
    target: V3,
    pole: V3,
    rest_bend: V3,
    stop: Option<&str>,
) -> f64 {
    let rt = s.p[root];
    let m = s.p[mid];
    let e = s.p[end];
    let a = len(sub(m, rt));
    let b = len(sub(e, m));
    let (w, inside) = match stop {
        Some("elbow") => {
            let wp = fold_point(rt, target, a, b, back_of(sk, s), ELBOW_FOLD, ELBOW_STOP);
            let inside = if wp == target {
                0.0
            } else {
                len(sub(wp, target))
            };
            (wp, inside)
        }
        Some("knee") => {
            let wp = fold_point(rt, target, a, b, up_of(sk, s), KNEE_FOLD, KNEE_STOP);
            let inside = if wp == target {
                0.0
            } else {
                len(sub(wp, target))
            };
            (wp, inside)
        }
        _ => (target, 0.0),
    };
    let v = sub(w, rt);
    let d = len(v);
    let u = scale(v, 1.0 / d.max(1e-9));
    let dc = clamp(d, (a - b).abs() + 1e-4, (a + b) * 0.9995);
    let l = (a * a - b * b + dc * dc) / (2.0 * dc);
    let h = (a * a - l * l).max(0.0).sqrt();
    let pv = norm(sub(pole, scale(u, dot(pole, u))));
    let mn = add(rt, add(scale(u, l), scale(pv, h)));
    let p0 = carried(sk, s, root, rest_bend);
    rotate_subtree(sk, s, root, rt, align(sub(m, rt), p0, sub(mn, rt), pv));
    let p1 = carried(sk, s, mid, rest_bend);
    let tn = add(rt, scale(u, dc));
    let pivot = s.p[mid];
    let cur = sub(s.p[end], s.p[mid]);
    let turn = align(cur, p1, sub(tn, s.p[mid]), pv);
    rotate_subtree(sk, s, mid, pivot, turn);
    if inside != 0.0 { inside } else { d - dc }
}
fn orient_foot(
    sk: &Skeleton,
    s: &mut State,
    side: &str,
    yaw_deg: f64,
    pitch_deg: f64,
    tilt: Option<(f64, M3)>,
) {
    let foot = sk.idx(&format!("{side}Foot")).unwrap_or(0);
    let toe = sk.idx(&format!("{side}ToeBase")).unwrap_or(0);
    let rest = sub(sk.rest_world_pos[toe], sk.rest_world_pos[foot]);
    let want = match tilt {
        Some((tyaw, r)) => apply(r, apply(ry(yaw_deg - tyaw), apply(rx(pitch_deg), rest))),
        None => apply(ry(yaw_deg), apply(rx(pitch_deg), rest)),
    };
    let up = match tilt {
        Some((_, r)) => apply(r, [0.0, 1.0, 0.0]),
        None => [0.0, 1.0, 0.0],
    };
    let pivot = s.p[foot];
    let cur = sub(s.p[toe], s.p[foot]);
    let carried_up = carried(sk, s, foot, [0.0, 1.0, 0.0]);
    let turn = align(cur, carried_up, want, up);
    rotate_subtree(sk, s, foot, pivot, turn);
    if let Some(tip) = sk.index.get(&format!("{side}Toe_End")).copied() {
        if tilt.is_none() && pitch_deg > 0.0 {
            let seg = sub(s.p[tip], s.p[toe]);
            let flat = [seg[0], 0.0, seg[2]];
            if len(flat) > 1e-6 {
                let pivot = s.p[toe];
                let turn = align(seg, [0.0, 1.0, 0.0], flat, [0.0, 1.0, 0.0]);
                rotate_subtree(sk, s, toe, pivot, turn);
            }
        }
    }
}
fn palm_axes(sk: &Skeleton, s: &State, side: &str) -> (V3, V3, V3) {
    let h = sk.idx(&format!("{side}Hand")).unwrap_or(0);
    let m1 = sk.idx(&format!("{side}HandMiddle1")).unwrap_or(0);
    let d = norm(sub(s.p[m1], s.p[h]));
    let i1 = sk.idx(&format!("{side}HandIndex1")).unwrap_or(0);
    let p1 = sk.idx(&format!("{side}HandPinky1")).unwrap_or(0);
    let l = sub(s.p[i1], s.p[p1]);
    let l = norm(sub(l, scale(d, dot(l, d))));
    (d, l, cross(d, l))
}
fn wrist(sk: &Skeleton, s: &mut State, side: &str, twist_deg: f64, flex_deg: f64) {
    if twist_deg == 0.0 && flex_deg == 0.0 {
        return;
    }
    let h = sk.idx(&format!("{side}Hand")).unwrap_or(0);
    let fa = sk.idx(&format!("{side}ForeArm")).unwrap_or(0);
    let ax_t = norm(sub(s.p[h], s.p[fa]));
    let (_, l, _) = palm_axes(sk, s, side);
    let ax_f = norm(sub(l, scale(ax_t, dot(l, ax_t))));
    let pivot = s.p[h];
    rotate_subtree(
        sk,
        s,
        h,
        pivot,
        axis_rot(ax_f, clamp(flex_deg, -70.0, 70.0)),
    );
    rotate_subtree(
        sk,
        s,
        h,
        pivot,
        axis_rot(ax_t, clamp(twist_deg, -85.0, 85.0)),
    );
}

fn preset_curl(preset: &str, f: usize, k: usize) -> Option<f64> {
    let table: [f64; 15] = match preset {
        "relaxed" => [
            12., 18., 10., 15., 20., 12., 18., 22., 12., 20., 24., 14., 15., 10., 8.,
        ],
        "fist" => [
            80., 95., 60., 85., 95., 60., 85., 95., 60., 85., 95., 60., 15., 10., 8.,
        ],
        "grip" => [
            55., 60., 35., 60., 62., 35., 62., 62., 35., 65., 62., 35., 15., 10., 8.,
        ],
        "cigarette" => [
            8., 10., 6., 10., 12., 8., 60., 75., 45., 65., 80., 45., 35., 25., 20.,
        ],
        "point" => [
            0., 0., 0., 80., 95., 60., 85., 95., 60., 85., 95., 60., 40., 30., 30.,
        ],
        "spherical" => [
            35., 40., 25., 38., 42., 25., 40., 42., 25., 42., 44., 25., 15., 10., 8.,
        ],
        "flat" => [3., 4., 2., 3., 4., 2., 3., 4., 2., 3., 4., 2., 55., 3., 2.],
        "hook" => [
            5., 85., 25., 5., 88., 25., 5., 88., 25., 5., 85., 25., 55., 5., 3.,
        ],
        _ => return None,
    };
    Some(table[f * 3 + k])
}
fn spread_of(preset: &str, f: usize) -> f64 {
    if preset != "spherical" {
        return 0.0;
    }
    [9.0, 2.0, -5.0, -12.0][f]
}
fn thumb_wrap(preset: &str) -> Option<[f64; 4]> {
    match preset {
        "fist" => Some([-70.0, -5.0, 5.0, 80.0]),
        "grip" => Some([-30.0, -30.0, 30.0, 10.0]),
        "spherical" => Some([-40.0, -20.0, 20.0, 10.0]),
        _ => None,
    }
}
fn shares(weights: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
    let sum: f64 = weights
        .iter()
        .filter(|(p, _)| p.as_str() != "relaxed")
        .map(|(_, w)| *w)
        .sum();
    if sum > 1.0 {
        weights
            .iter()
            .map(|(p, w)| (p.clone(), if p == "relaxed" { *w } else { *w / sum }))
            .collect()
    } else {
        weights.clone()
    }
}
fn finger_curl(weights: &BTreeMap<String, f64>, f: usize, k: usize) -> f64 {
    let base = preset_curl("relaxed", f, k).unwrap_or(0.0);
    let mut out = base;
    for (p, w) in weights {
        if let Some(v) = preset_curl(p, f, k) {
            out += w * (v - base);
        }
    }
    out
}
fn wrap_thumb(sk: &Skeleton, s: &mut State, side: &str, wrap: [f64; 4]) {
    let sign = if side == "Left" { -1.0 } else { 1.0 };
    let j = |k: usize| sk.index.get(&format!("{side}HandThumb{k}")).copied();
    let Some(j1) = j(1) else { return };
    let (d, _, n) = palm_axes(sk, s, side);
    rotate_subtree(sk, s, j1, s.p[j1], axis_rot(d, sign * wrap[0]));
    rotate_subtree(sk, s, j1, s.p[j1], axis_rot(n, wrap[1]));
    for (k, deg) in [(2usize, wrap[2]), (3usize, wrap[3])] {
        if let (Some(jk), Some(jk1)) = (j(k), j(k + 1)) {
            let ax = norm(cross(norm(sub(s.p[jk1], s.p[jk])), n));
            rotate_subtree(sk, s, jk, s.p[jk], axis_rot(ax, sign * deg));
        }
    }
}
fn fingers(sk: &Skeleton, s: &mut State, side: &str, given: Option<&BTreeMap<String, f64>>) {
    let empty = BTreeMap::new();
    let weights = shares(given.unwrap_or(&empty));
    let sign = if side == "Left" { -1.0 } else { 1.0 };
    let names = ["Index", "Middle", "Ring", "Pinky"];
    for (fi, f) in names.iter().enumerate() {
        let spread: f64 = weights.iter().map(|(p, w)| w * spread_of(p, fi)).sum();
        if spread != 0.0 {
            if let Some(j) = sk.index.get(&format!("{side}Hand{f}1")).copied() {
                let (_, _, n) = palm_axes(sk, s, side);
                rotate_subtree(sk, s, j, s.p[j], axis_rot(n, spread));
            }
        }
    }
    let all = ["Index", "Middle", "Ring", "Pinky", "Thumb"];
    for (fi, f) in all.iter().enumerate() {
        for k in 0..3 {
            if let Some(j) = sk.index.get(&format!("{side}Hand{f}{}", k + 1)).copied() {
                let (d, l, _) = palm_axes(sk, s, side);
                let ax = if *f == "Thumb" && k == 0 { d } else { l };
                let pivot = s.p[j];
                let turn = axis_rot(ax, sign * finger_curl(&weights, fi, k));
                rotate_subtree(sk, s, j, pivot, turn);
            }
        }
    }
    let mut wrap = [0.0; 4];
    for (p, w) in &weights {
        if let Some(t) = thumb_wrap(p) {
            for i in 0..4 {
                wrap[i] += w * t[i];
            }
        }
    }
    if wrap.iter().any(|v| *v != 0.0) {
        wrap_thumb(sk, s, side, wrap);
    }
}

// ---- pose ----

fn spread(sk: &Skeleton, s: &mut State, bones: &[&str], yaw: f64, pitch: f64, roll: f64, k: usize) {
    let k = k.max(1) as f64;
    let r = mul(ry(yaw / k), mul(rx(pitch / k), rz(roll / k)));
    for name in bones {
        if let Some(b) = sk.index.get(*name).copied() {
            rotate_subtree(sk, s, b, s.p[b], r);
        }
    }
}

fn wrap180(a: f64) -> f64 {
    a - 360.0 * (a / 360.0).round()
}
fn tilt_frame(yaw: f64, pitch: f64, roll: f64) -> Option<(f64, M3)> {
    let p = wrap180(pitch);
    let r = wrap180(roll);
    let u = (p.abs().max(r.abs()) - 60.0) / (120.0 - 60.0);
    if u <= 0.0 {
        return None;
    }
    let w = if u >= 1.0 {
        1.0
    } else {
        u * u * (3.0 - 2.0 * u)
    };
    Some((yaw, mul(ry(yaw), mul(rx(p * w), rz(r * w)))))
}

fn pose(sk: &Skeleton, c: &Channels) -> State {
    let mut s = rest_state(sk);
    let down = c.num("arm_rest", 72.0);
    let arm_hang = c.num("arm_hang", 0.0);
    let full_hang = (90.0 - down) * clamp((down - 45.0) / 27.0, 0.0, 1.0);
    let hang = arm_hang * full_hang;
    for (side, sg, k) in [("Left", -1.0, "l"), ("Right", 1.0, "r")] {
        let a = sk.idx(&format!("{side}Arm")).unwrap_or(0);
        let fa = sk.idx(&format!("{side}ForeArm")).unwrap_or(0);
        let h = hang
            * (1.0
                - clamp(
                    c.num(&format!("armw_{k}"), 0.0) + c.num(&format!("hangoff_{k}"), 0.0),
                    0.0,
                    1.0,
                ));
        let pivot = s.p[a];
        rotate_subtree(sk, &mut s, a, pivot, rz(sg * down));
        if h != 0.0 {
            let pivot = s.p[fa];
            rotate_subtree(sk, &mut s, fa, pivot, rz(sg * h));
        }
    }
    for (k, side) in [("l", "Left"), ("r", "Right")] {
        let bd = c.num(&format!("abend_{k}"), 0.0);
        let sw = c.num(&format!("aswing_{k}"), 0.0);
        let fa = sk.idx(&format!("{side}ForeArm")).unwrap_or(0);
        let a = sk.idx(&format!("{side}Arm")).unwrap_or(0);
        if bd != 0.0 {
            let pivot = s.p[fa];
            rotate_subtree(sk, &mut s, fa, pivot, rx(-bd));
            limit_fold(sk, &mut s, side);
        }
        if sw != 0.0 {
            let pivot = s.p[a];
            rotate_subtree(sk, &mut s, a, pivot, rx(-sw));
        }
    }
    spread(
        sk,
        &mut s,
        &["Neck", "Head"],
        c.num("head_yaw", 0.0),
        c.num("head_pitch", 0.0),
        c.num("head_roll", 0.0),
        2,
    );
    let sy = c.num("spine_yaw", 0.0);
    let sp = c.num("spine_pitch", 0.0);
    let sr = c.num("spine_roll", 0.0);
    spread(sk, &mut s, &["Spine", "Spine1"], sy, sp, sr, 3);
    spread(
        sk,
        &mut s,
        &["Spine2"],
        c.num("chest_yaw", sy),
        c.num("chest_pitch", sp),
        c.num("chest_roll", sr),
        3,
    );
    let hips = sk.idx("Hips").unwrap_or(0);
    let yaw = c.num("yaw", 0.0);
    let pitch = c.num("pitch", 0.0);
    let roll = c.num("roll", 0.0);
    let pivot = s.p[hips];
    rotate_subtree(
        sk,
        &mut s,
        hips,
        pivot,
        mul(ry(yaw), mul(rx(pitch), rz(roll))),
    );
    let root = c.vec3("root").unwrap_or(s.p[hips]);
    let shift = sub(root, s.p[hips]);
    for p in &mut s.p {
        *p = add(*p, shift);
    }
    let tilt = tilt_frame(yaw, pitch, roll);
    let body = tilt.map(|(_, r)| r).unwrap_or_else(|| ry(yaw));
    for (k, side) in [("l", "Left"), ("r", "Right")] {
        if let Some(target) = c.vec3(&format!("foot_{k}")) {
            let knee = c.vec3(&format!("knee_{k}")).unwrap_or(KNEE_REST);
            let up = sk.idx(&format!("{side}UpLeg")).unwrap_or(0);
            let leg = sk.idx(&format!("{side}Leg")).unwrap_or(0);
            let foot = sk.idx(&format!("{side}Foot")).unwrap_or(0);
            two_bone(
                sk,
                &mut s,
                up,
                leg,
                foot,
                target,
                apply(body, knee),
                KNEE_REST,
                Some("knee"),
            );
            orient_foot(
                sk,
                &mut s,
                side,
                c.num(&format!("fyaw_{k}"), yaw),
                c.num(&format!("fpitch_{k}"), 0.0),
                tilt,
            );
        }
    }
    for k in ["r", "l"] {
        let side = if k == "r" { "Right" } else { "Left" };
        let w = c.num(&format!("armw_{k}"), 0.0);
        let a = sk.idx(&format!("{side}Arm")).unwrap_or(0);
        let fa = sk.idx(&format!("{side}ForeArm")).unwrap_or(0);
        let h = sk.idx(&format!("{side}Hand")).unwrap_or(0);
        let pole_ik = norm(apply(
            body,
            c.vec3(&format!("elbow_{k}")).unwrap_or([0.0, -1.0, -0.3]),
        ));
        if w > 1e-4 {
            let fk_hand = s.p[h];
            let goal = c.vec3(&format!("hand_{k}")).unwrap_or(fk_hand);
            let target = add(fk_hand, scale(sub(goal, fk_hand), w));
            let pole_fk = norm(sub(s.p[fa], scale(add(s.p[a], fk_hand), 0.5)));
            let pole = add(scale(pole_fk, 1.0 - w), scale(pole_ik, w));
            two_bone(
                sk,
                &mut s,
                a,
                fa,
                h,
                target,
                pole,
                ELBOW_REST,
                Some("elbow"),
            );
        }
        wrist(
            sk,
            &mut s,
            side,
            c.num(&format!("wtwist_{k}"), 0.0),
            c.num(&format!("wflex_{k}"), 0.0),
        );
        fingers(sk, &mut s, side, c.map(&format!("fingers_{k}")));
    }
    s
}

// ---- take v3 ----

#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub position: [f64; 3],
    pub yaw: f64,
}

fn to_local(sk: &Skeleton, s: &State) -> (Vec<[f64; 4]>, V3) {
    let mut quats = Vec::with_capacity(sk.names.len());
    for j in 0..sk.names.len() {
        let p = sk.parent[j];
        let local = if p < 0 {
            s.r[j]
        } else {
            mul(transpose(s.r[p as usize]), s.r[j])
        };
        quats.push(quat_from_mat(local));
    }
    let hips = s.p[sk.idx("Hips").unwrap_or(0)];
    (quats, hips)
}

/// Compile a motion spec into a cozyclay.take.v3 JSON object.
pub fn compile_take(
    spec_json: &serde_json::Value,
    rig: &str,
    placement: Placement,
) -> Result<serde_json::Value, String> {
    let spec = parse_spec(spec_json)?;
    let sk = skeleton_for(rig)?;
    let baked = bake_channels(&spec.keys, spec.frames);
    let b = sk.names.len();
    let f_count = spec.frames;
    let mut rot: Vec<f64> = Vec::with_capacity(f_count * b * 4);
    let mut hips: Vec<f64> = Vec::with_capacity(f_count * 3);
    let un_yaw = ry(-placement.yaw);
    for f in 0..f_count {
        let c = Channels { baked: &baked, f };
        let s = pose(&sk, &c);
        let local_p: Vec<V3> =
            s.p.iter()
                .map(|p| apply(un_yaw, sub(*p, placement.position)))
                .collect();
        let local_r: Vec<M3> = s.r.iter().map(|r| mul(un_yaw, *r)).collect();
        let local = State {
            p: local_p,
            r: local_r,
        };
        let (quats, h) = to_local(&sk, &local);
        for q in quats {
            for v in q {
                rot.push(v as f32 as f64);
            }
        }
        for v in h {
            hips.push(v as f32 as f64);
        }
    }
    let mut obj = serde_json::Map::new();
    obj.insert("schema".into(), "cozyclay.take.v3".into());
    obj.insert("fps".into(), spec.fps.into());
    obj.insert("frameCount".into(), f_count.into());
    obj.insert("rig".into(), sk.model.clone().into());
    obj.insert(
        "bones".into(),
        serde_json::Value::Array(sk.names.iter().map(|n| n.clone().into()).collect()),
    );
    obj.insert(
        "rot".into(),
        serde_json::Value::Array(rot.into_iter().map(Into::into).collect()),
    );
    obj.insert(
        "hips".into(),
        serde_json::Value::Array(hips.into_iter().map(Into::into).collect()),
    );
    obj.insert(
        "objects".into(),
        serde_json::Value::Object(Default::default()),
    );
    obj.insert(
        "placement".into(),
        serde_json::json!({"position": placement.position, "yaw": placement.yaw}),
    );
    obj.insert(
        "prompt".into(),
        spec.label.clone().unwrap_or_default().into(),
    );
    Ok(serde_json::Value::Object(obj))
}

/// Parse `x,y,z,yaw` placement text (default 0,0,0,0).
pub fn parse_placement(text: &str) -> Result<Placement, String> {
    let parts: Vec<&str> = text.split(',').map(|s| s.trim()).collect();
    if parts.len() != 4 {
        return Err("--placement must look like x,y,z,yaw".into());
    }
    let mut v = [0.0; 4];
    for (i, p) in parts.iter().enumerate() {
        v[i] = p
            .parse()
            .map_err(|_| "--placement must look like x,y,z,yaw")?;
    }
    Ok(Placement {
        position: [v[0], v[1], v[2]],
        yaw: v[3],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple_spec() -> serde_json::Value {
        serde_json::json!({
            "schema": "cozyclay.motion-spec.v1",
            "fps": 24,
            "frames": 3,
            "label": "test",
            "keys": [
                {"f": 0, "set": {"root": [0.0, 1.03, 0.0], "yaw": 0.0, "foot_l": [0.1, 0.087, 0.0], "foot_r": [-0.1, 0.087, 0.0], "arm_rest": 72.0}},
                {"f": 2, "set": {"yaw": 30.0}}
            ]
        })
    }

    #[test]
    fn rigs_load_with_bones() {
        let sk = skeleton_for("x-bot-tpose").unwrap();
        assert_eq!(sk.names.len(), 65);
        assert_eq!(sk.names[0], "Hips");
        assert!(sk.index.contains_key("RightHand"));
        assert!(skeleton_for("y-bot-tpose").is_ok());
        assert!(skeleton_for("nope").is_err());
    }

    #[test]
    fn spec_parses_and_bakes_channels() {
        let spec = parse_spec(&simple_spec()).unwrap();
        assert_eq!(spec.frames, 3);
        let baked = bake_channels(&spec.keys, spec.frames);
        let yaw = match baked.get("yaw").unwrap() {
            BakedChannel::Num(v) => v.clone(),
            _ => panic!("yaw should be numeric"),
        };
        assert_eq!(yaw.len(), 3);
        assert!((yaw[0] - 0.0).abs() < 1e-9);
        assert!((yaw[2] - 30.0).abs() < 1e-9);
        let root = match baked.get("root").unwrap() {
            BakedChannel::Vec(v) => v.clone(),
            _ => panic!("root should be vec"),
        };
        assert!((root[0][1] - 1.03).abs() < 1e-9);
        assert!((root[2][1] - 1.03).abs() < 1e-9);
    }

    #[test]
    fn compile_take_writes_v3_arrays() {
        let take = compile_take(
            &simple_spec(),
            "x-bot-tpose",
            Placement {
                position: [0.0; 3],
                yaw: 0.0,
            },
        )
        .unwrap();
        assert_eq!(take["schema"], "cozyclay.take.v3");
        assert_eq!(take["fps"], 24);
        assert_eq!(take["frameCount"], 3);
        assert_eq!(take["rig"], "x-bot-tpose");
        let bones = take["bones"].as_array().unwrap();
        assert_eq!(bones.len(), 65);
        let rot = take["rot"].as_array().unwrap();
        assert_eq!(rot.len(), 3 * 65 * 4);
        let hips = take["hips"].as_array().unwrap();
        assert_eq!(hips.len(), 3 * 3);
        assert!(rot.iter().all(|v| v.as_f64().unwrap().is_finite()));
        assert!(hips.iter().all(|v| v.as_f64().unwrap().is_finite()));
        assert_eq!(take["prompt"], "test");
    }

    #[test]
    fn placement_unyaws_the_take() {
        let a = compile_take(
            &simple_spec(),
            "x-bot-tpose",
            Placement {
                position: [0.0; 3],
                yaw: 0.0,
            },
        )
        .unwrap();
        let b = compile_take(
            &simple_spec(),
            "x-bot-tpose",
            Placement {
                position: [1.0, 0.0, 2.0],
                yaw: 90.0,
            },
        )
        .unwrap();
        let ha = a["hips"].as_array().unwrap();
        let hb = b["hips"].as_array().unwrap();
        assert!((ha[0].as_f64().unwrap() - 0.0).abs() < 1e-6);
        assert!((hb[0].as_f64().unwrap() - 2.0).abs() < 1e-6);
        assert!((hb[1].as_f64().unwrap() - 1.03).abs() < 1e-6);
        assert!((hb[2].as_f64().unwrap() - (-1.0)).abs() < 1e-6);
    }

    #[test]
    fn example_spec_compiles() {
        let text = include_str!("../examples/motion-spec.json");
        let spec: serde_json::Value = serde_json::from_str(text).unwrap();
        let take = compile_take(
            &spec,
            "x-bot-tpose",
            Placement {
                position: [0.0; 3],
                yaw: 0.0,
            },
        )
        .unwrap();
        assert_eq!(take["schema"], "cozyclay.take.v3");
        assert_eq!(take["frameCount"], 48);
        assert_eq!(take["rot"].as_array().unwrap().len(), 48 * 65 * 4);
    }

    #[test]
    fn placement_text_parses() {
        let p = parse_placement("1, 2, 3, 45").unwrap();
        assert_eq!(p.position, [1.0, 2.0, 3.0]);
        assert_eq!(p.yaw, 45.0);
        assert!(parse_placement("1,2,3").is_err());
    }
}
