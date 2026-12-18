//! Generic film stage for a `ProjectDocument` (Project IR v2): one stage
//! function reads the installed document and renders whichever shot beat it
//! is given, so a directed or hand-written project needs no Rust code.
//!
//! Characters, clip actions, camera labels and lenses come from the document.
//! Dialogue drives the mouth through the synthesized voice (`crate::voice`),
//! so different speakers move different mouths on the same timeline.
#![allow(dead_code)]

use crate::animation::{Clip, Pose, sample};
use crate::character::{CharacterSpec, Species, draw as draw_character};
use crate::face::Expression;
use crate::film::{Beat, Film, Shot};
use crate::lipsync::Mouth;
use crate::math::*;
use crate::project::{ActionRef, ProjectDocument, ShotDefinition};
use crate::scene::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

const TABLE_TOP: f64 = 0.72;

struct ProjectState {
    doc: ProjectDocument,
    set_faces: Vec<Face>,
    mouths: Mutex<HashMap<String, Vec<Mouth>>>,
}

static CURRENT: OnceLock<RwLock<Option<Arc<ProjectState>>>> = OnceLock::new();
static FPS_HINT: Mutex<u32> = Mutex::new(30);

fn current() -> Option<Arc<ProjectState>> {
    CURRENT
        .get_or_init(|| RwLock::new(None))
        .read()
        .unwrap()
        .clone()
}

fn spec_for(preset: &str) -> CharacterSpec {
    match preset.to_ascii_lowercase().as_str() {
        "marco" => CharacterSpec::marco(),
        "luca" => CharacterSpec::luca(),
        "sofia" | "donna" | "woman" => CharacterSpec::sofia(),
        "nino" | "bambino" | "child" => CharacterSpec::nino(),
        "micio" | "gatto" | "cat" => CharacterSpec::micio(),
        other => {
            // Unknown presets become a deterministic human variant by name hash.
            let h = crate::edit::fnv(other);
            let shirts = [0x2e6fc7, 0xd9a03d, 0xc74b6e, 0x3f8a4d, 0x8a5a9e];
            let mut c = CharacterSpec::actor_with_shirt(shirts[(h % shirts.len() as u64) as usize]);
            c.name = preset.to_string();
            c
        }
    }
}

/// Map an action clip id from the document to a library clip and whether the
/// clip uses the seated pose.
pub fn clip_for(id: &str) -> (Clip, bool) {
    match id.to_ascii_lowercase().as_str() {
        "walk" | "cammina" | "run" | "corre" => (Clip::Walk, false),
        "carry" | "porta" => (Clip::Carry, false),
        "wave" | "saluta" => (Clip::Wave, false),
        "talk" | "parla" | "says" => (Clip::Talk, false),
        "point" | "indica" => (Clip::Point, false),
        "listen" | "ascolta" => (Clip::Idle, true),
        "sit_talk" | "siede" => (Clip::SitTalk, true),
        "reach" | "prende" => (Clip::Reach, true),
        "drink" | "beve" => (Clip::Drink, true),
        "angry_point" | "angry" | "arrabbiato" => (Clip::AngryPoint, true),
        "laugh" | "ride" => (Clip::Laugh, true),
        _ => (Clip::Idle, false),
    }
}

fn expression_for(clip: &str) -> Expression {
    match clip {
        "laugh" => Expression::Happy,
        "angry_point" => Expression::Angry,
        "drink" => Expression::Innocent,
        "wave" => Expression::Happy,
        _ => Expression::Neutral,
    }
}

/// Where each character stands or sits around the cafe table.
fn seat(index: usize, species: Species) -> (V, f64, bool) {
    if species == Species::Cat {
        return (v(0.38, TABLE_TOP, 0.14), 0.25, false);
    }
    match index {
        0 => (v(-1.08, 0.0, 0.25), PI / 2.0, true),
        1 => (v(1.08, 0.0, 0.25), -PI / 2.0, true),
        2 => (v(0.0, 0.0, -0.72), 0.0, false),
        3 => (v(0.0, 0.0, 1.42), PI, false),
        4 => (v(-2.0, 0.0, -0.4), 0.75, false),
        _ => (v(-2.4 + 0.9 * index as f64, 0.0, 1.5), PI, false),
    }
}

fn shoot_shot(doc: &ProjectDocument, abs_s: f64) -> Option<&ShotDefinition> {
    doc.shots
        .iter()
        .find(|s| abs_s >= s.start_s && abs_s < s.end_s)
        .or_else(|| doc.shots.last())
}

#[derive(Clone, Copy)]
struct ActiveAction<'a> {
    clip: &'a str,
    start_s: f64,
    end_s: f64,
    target: Option<&'a str>,
}

fn active_clip<'a>(
    doc: &'a ProjectDocument,
    shot: Option<&'a ShotDefinition>,
    who: &str,
    abs_s: f64,
) -> Option<ActiveAction<'a>> {
    let mut best: Option<&'a ActionRef> = None;
    if let Some(sh) = shot {
        for a in &sh.actions {
            if a.character == who
                && abs_s >= a.start_s - 0.001
                && abs_s < a.end_s
                && best.is_none_or(|b| a.start_s >= b.start_s)
            {
                best = Some(a);
            }
        }
    }
    // Fall back on any action for this character in the whole project.
    if best.is_none() {
        for sh in &doc.shots {
            for a in &sh.actions {
                if a.character == who
                    && abs_s >= a.start_s
                    && abs_s < a.end_s
                    && best.is_none_or(|b| a.start_s >= b.start_s)
                {
                    best = Some(a);
                }
            }
        }
    }
    best.map(|a| ActiveAction {
        clip: a.clip.as_str(),
        start_s: a.start_s,
        end_s: a.end_s,
        target: a.target.as_deref(),
    })
}

fn speaker_mouth(state: &ProjectState, speaker: &str, abs_s: f64) -> Option<(f64, f64)> {
    let mut cache = state.mouths.lock().unwrap();
    if !cache.contains_key(speaker) {
        let curve = crate::voice::character_mouth_curve(
            &state.doc,
            speaker,
            state.doc.duration_s + 0.5,
            state.doc.fps,
        );
        cache.insert(speaker.to_string(), curve);
    }
    let curve = cache.get(speaker)?;
    let frame = (abs_s * state.doc.fps as f64).round().max(0.0) as usize;
    curve.get(frame).map(|m| (m.open, m.wide))
}

fn speeds(index: usize) -> f64 {
    index as f64 * 1.37 + 0.42
}

fn pose_for(clip_id: &str, abs_s: f64, phase: f64, seated: bool) -> Pose {
    let (clip, sits) = clip_for(clip_id);
    let mut pose = if sits || seated {
        match clip {
            Clip::Talk => {
                let p = sample(Clip::Talk, abs_s, phase);
                let mut sit = Pose::sitting();
                sit.mouth = p.mouth;
                sit.head_yaw = p.head_yaw;
                sit.head_pitch = p.head_pitch;
                sit.joints.shoulder_r_pitch = p.joints.shoulder_r_pitch;
                sit.joints.shoulder_r_roll = p.joints.shoulder_r_roll;
                sit.joints.elbow_r = p.joints.elbow_r;
                sit.joints.shoulder_l_pitch = p.joints.shoulder_l_pitch;
                sit.joints.elbow_l = p.joints.elbow_l;
                sit.expression = p.expression;
                sit
            }
            Clip::Wave => {
                let p = sample(Clip::Wave, abs_s, phase);
                let mut sit = Pose::sitting();
                sit.joints.shoulder_r_pitch = p.joints.shoulder_r_pitch;
                sit.joints.shoulder_r_roll = p.joints.shoulder_r_roll;
                sit.joints.elbow_r = p.joints.elbow_r;
                sit.joints.elbow_l = p.joints.elbow_l;
                sit.expression = p.expression;
                sit.mouth = p.mouth;
                sit
            }
            Clip::Walk | Clip::Carry | Clip::Point | Clip::Idle => {
                let mut p = Pose::sitting();
                p.head_yaw = 0.16 * (abs_s * 0.4 + phase).sin();
                p.bob = 0.003 * (abs_s * 0.9 + phase).sin();
                if clip == Clip::Point {
                    p.joints.shoulder_r_pitch = 1.2;
                    p.joints.elbow_r = 0.25;
                }
                p
            }
            _ => sample(clip, abs_s, phase),
        }
    } else if clip == Clip::Walk || clip == Clip::Carry {
        sample(clip, abs_s * 1.1, phase)
    } else {
        sample(clip, abs_s, phase)
    };
    pose.expression = expression_for(clip_id);
    pose
}

fn chair(s: &mut Scene, x: f64, z: f64, yaw: f64) {
    let f = Frame::default().at(v(x, 0.0, z), ry(yaw));
    s.group = SET;
    s.cuboid(f, v(0.0, 0.46, 0.0), v(0.48, 0.05, 0.46), 0x77593d);
    s.cuboid(f, v(0.0, 0.82, -0.24), v(0.48, 0.62, 0.05), 0x8a6f4d);
    for (lx, lz) in [
        (-0.20f64, -0.18f64),
        (0.20, -0.18),
        (-0.20, 0.18),
        (0.20, 0.18),
    ] {
        s.tube(
            f.apply(v(lx, 0.0, lz)),
            f.apply(v(lx, 0.46, lz)),
            0.025,
            0.025,
            0x2e2a33,
            5,
            1.0,
        );
    }
}

/// Built-in props that an `ActionRef.target` can name.
pub fn cup_props() -> [(&'static str, V, u32); 2] {
    [
        ("marco_cup", v(-0.34, TABLE_TOP, 0.32), 0xc74b2e),
        ("luca_cup", v(0.40, TABLE_TOP, 0.16), 0x2e6fc7),
    ]
}

pub fn cup_rest(name: &str) -> Option<V> {
    cup_props()
        .into_iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, pos, _)| pos)
}

fn cup(s: &mut Scene, pos: V, col: u32) {
    s.group = PROP;
    s.tube(
        pos,
        pos + v(0.0, 0.09, 0.0),
        0.045,
        0.038,
        0xf2ead8,
        10,
        1.0,
    );
    s.tube(
        pos + v(0.0, 0.082, 0.0),
        pos + v(0.0, 0.092, 0.0),
        0.037,
        0.037,
        0x4a2c17,
        10,
        1.0,
    );
    s.tube(
        pos + v(0.0, 0.01, 0.0),
        pos + v(0.0, 0.09, 0.0),
        0.047,
        0.047,
        col,
        10,
        1.0,
    );
}

fn cafe_set(s: &mut Scene) {
    s.group = SET;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.05, 0.0),
        v(30.0, 0.1, 30.0),
        0x8a6f4d,
    );
    s.cuboid(
        Frame::default(),
        v(0.0, 2.0, -3.2),
        v(14.0, 4.2, 0.2),
        0x74604a,
    );
    for (y, cols) in [
        (1.9f64, [0xc74b2e, 0xd9a03d, 0x2e6fc7, 0x3f8a4d]),
        (2.35, [0xf2ead8, 0xc74b6e, 0x2ea6a0, 0xd9d9d9]),
    ] {
        s.cuboid(
            Frame::default(),
            v(0.6, y, -3.05),
            v(4.4, 0.06, 0.3),
            0x5d4630,
        );
        for (i, col) in cols.iter().enumerate() {
            let x = -1.2 + i as f64 * 1.2;
            s.tube(
                v(x, y + 0.03, -3.05),
                v(x, y + 0.22, -3.05),
                0.07,
                0.06,
                *col,
                6,
                1.0,
            );
        }
    }
    s.cuboid(
        Frame::default(),
        v(-2.6, 2.1, -3.08),
        v(1.7, 1.3, 0.06),
        0x241d18,
    );
    for i in 0..5 {
        let y = 2.55 - i as f64 * 0.22;
        let w = 1.25 - (i % 3) as f64 * 0.25;
        s.cuboid(
            Frame::default(),
            v(-2.6, y, -3.04),
            v(w, 0.07, 0.02),
            0xf2e3c8,
        );
    }
    for lx in [-1.6f64, 0.0, 1.6] {
        s.tube(
            v(lx, 3.4, 0.2),
            v(lx, 2.55, 0.2),
            0.02,
            0.02,
            0x2e2a33,
            5,
            1.0,
        );
        s.ball(
            Frame::default(),
            v(lx, 2.45, 0.2),
            v(0.16, 0.13, 0.16),
            0xffd9a0,
            Basis::default(),
            8,
        );
        s.tube(
            v(lx, 2.55, 0.2),
            v(lx, 2.62, 0.2),
            0.10,
            0.13,
            0x2e6fc7,
            8,
            1.0,
        );
    }
    s.tube(
        v(-3.2, 0.0, -1.6),
        v(-3.2, 0.7, -1.6),
        0.05,
        0.04,
        0x6b4a2f,
        6,
        1.0,
    );
    for (dx, dy, dz) in [
        (0.0f64, 1.0f64, 0.0f64),
        (-0.25, 0.85, 0.1),
        (0.25, 0.9, -0.08),
    ] {
        s.ball(
            Frame::default(),
            v(-3.2 + dx, dy, -1.6 + dz),
            v(0.32, 0.30, 0.32),
            0x4d7a3a,
            Basis::default(),
            8,
        );
    }
    table_props(s);
}

fn table_props(s: &mut Scene) {
    s.group = PROP;
    s.tube(
        v(0.0, TABLE_TOP - 0.035, 0.25),
        v(0.0, TABLE_TOP, 0.25),
        0.58,
        0.58,
        0x9a7a52,
        18,
        1.0,
    );
    s.tube(
        v(0.0, 0.03, 0.25),
        v(0.0, TABLE_TOP - 0.03, 0.25),
        0.055,
        0.055,
        0x2e2a33,
        8,
        1.0,
    );
    s.tube(
        v(0.0, 0.0, 0.25),
        v(0.0, 0.03, 0.25),
        0.34,
        0.30,
        0x2e2a33,
        12,
        1.0,
    );
    chair(s, -1.08, 0.25, PI / 2.0);
    chair(s, 1.08, 0.25, -PI / 2.0);
}

fn studio_set(s: &mut Scene) {
    s.high = v(188.0, 190.0, 196.0);
    s.low = v(238.0, 238.0, 240.0);
    s.sun = v(0.50, 0.90, 0.45);
    s.far_fog = 45.0;
    s.group = SET;
    // Seamless grey cyclorama: floor, back flat and two side flats.
    s.cuboid(
        Frame::default(),
        v(0.0, -0.05, 0.0),
        v(24.0, 0.1, 24.0),
        0x8e9096,
    );
    s.cuboid(
        Frame::default(),
        v(0.0, 3.0, -4.0),
        v(18.0, 6.0, 0.15),
        0xb8bcc4,
    );
    s.cuboid(
        Frame::default(),
        v(-6.0, 2.5, 0.0),
        v(0.15, 5.0, 10.0),
        0x9fa3aa,
    );
    s.cuboid(
        Frame::default(),
        v(6.0, 2.5, 0.0),
        v(0.15, 5.0, 10.0),
        0x9fa3aa,
    );
    // Softboxes on stands.
    for (x, z) in [(-3.2f64, -1.2f64), (3.2, -1.2)] {
        s.tube(v(x, 0.0, z), v(x, 2.2, z), 0.035, 0.03, 0x2e2a33, 6, 1.0);
        s.cuboid(
            Frame::default(),
            v(x, 2.6, z + 0.2),
            v(1.0, 0.75, 0.12),
            0xfff1d6,
        );
    }
    table_props(s);
}

fn exterior_set(s: &mut Scene) {
    s.high = v(120.0, 170.0, 230.0);
    s.low = v(225.0, 235.0, 245.0);
    s.sun = v(0.35, 0.75, 0.45);
    s.far_fog = 90.0;
    s.group = SET;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.05, 0.0),
        v(40.0, 0.1, 40.0),
        0x5f7f4c,
    );
    s.cuboid(
        Frame::default(),
        v(0.0, 0.02, 4.0),
        v(2.2, 0.04, 18.0),
        0x9b8b72,
    );
    for (x, z, r) in [
        (-12.0f64, -9.0f64, 5.0f64),
        (11.0, -12.0, 7.0),
        (0.0, -16.0, 9.0),
    ] {
        s.ball(
            Frame::default(),
            v(x, -1.0, z),
            v(r * 1.7, r, r * 0.6),
            0x6f8f5e,
            Basis::default(),
            10,
        );
    }
    for (x, z) in [(-4.0f64, -2.4f64), (4.2, -2.6), (-5.6, 1.2)] {
        s.tube(v(x, 0.0, z), v(x, 2.4, z), 0.11, 0.08, 0x5d4630, 6, 1.0);
        s.ball(
            Frame::default(),
            v(x, 2.8, z),
            v(0.95, 0.85, 0.95),
            0x4d7a3a,
            Basis::default(),
            9,
        );
    }
    table_props(s);
}

fn solid_set(s: &mut Scene) {
    s.high = v(42.0, 46.0, 58.0);
    s.low = v(96.0, 106.0, 126.0);
    s.sun = v(0.55, 0.80, 0.35);
    s.far_fog = 30.0;
    s.group = SET;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.05, 0.0),
        v(24.0, 0.1, 24.0),
        0x3f4656,
    );
    s.cuboid(
        Frame::default(),
        v(0.0, 3.0, -4.0),
        v(18.0, 6.0, 0.15),
        0x59627a,
    );
    table_props(s);
}

fn env_set(s: &mut Scene, environment: &str) {
    match environment {
        "studio" => studio_set(s),
        "exterior" => exterior_set(s),
        "solid" => solid_set(s),
        "empty" => {}
        _ => cafe_set(s),
    }
}

fn apply_camera(s: &mut Scene, shot: &ShotDefinition, u: f64, focus: V) {
    let center = v(0.0, 1.0, 0.15);
    let lens = shot.lens_mm;
    match shot.camera.to_ascii_lowercase().as_str() {
        "close" | "close-up" | "close_up" | "primo_piano" | "primo piano" => {
            // Frame one subject at head-and-shoulders distance, from the side
            // facing the table's centre.
            let mut dir = v(center.x - focus.x, 0.0, center.z - focus.z);
            if dir.len() < 0.2 {
                dir = v(0.0, 0.0, 1.0);
            }
            let dir = dir.unit();
            // Head-and-shoulders distance: keeps the face and shoulders in
            // frame without the wide-angle distortion of a very close eye.
            let dist = 2.75;
            let eye = v(focus.x, 1.42, focus.z) + dir * dist;
            s.camera(eye, v(focus.x, 1.14, focus.z), lens.min(60.0));
        }
        "wide" | "campo_largo" | "campo largo" | "establishing" => {
            s.camera(v(0.0, 1.85, 5.4 - 0.3 * u), v(0.0, 0.95, 0.05), lens);
        }
        "dolly_in" | "dolly" | "carrellata" | "push_in" | "push in" => {
            let e = smooth(0.0, 1.0, u);
            s.camera(
                v(-2.55 + 0.55 * e, 1.62, 3.85 - 0.95 * e),
                v(0.0, 1.0, 0.15),
                lens,
            );
        }
        "orbit" | "orbita" => {
            let a = -0.55 + 1.25 * u;
            let r = 4.1;
            s.camera(
                center + v(r * a.sin(), 0.62, r * a.cos()),
                v(0.0, 0.98, 0.15),
                lens,
            );
        }
        "pan" | "panoramica" => {
            s.camera(
                v(-1.6 + 3.2 * u, 1.6, 4.1),
                v(-0.25 + 0.5 * u, 0.98, 0.15),
                lens,
            );
        }
        _ => {
            // Static stays locked; a small breathing drift keeps it alive.
            let drift = (u - 0.5) * 0.04;
            s.camera(v(drift, 1.62, 4.35), v(0.0, 0.95, 0.1), lens);
        }
    }
}

fn focus_point(doc: &ProjectDocument, shot: &ShotDefinition) -> V {
    // Prefer a character doing a non-idle action in this shot, then whoever
    // speaks in the shot, and only then the lead.
    let seat_of = |id: &str| -> Option<V> {
        doc.characters.iter().position(|x| x.id == id).map(|idx| {
            let (pos, _, _) = seat(idx, spec_for(&doc.characters[idx].preset).species);
            pos
        })
    };
    for c in &doc.characters {
        if shot.actions.iter().any(|a| {
            a.character == c.id && !matches!(a.clip.as_str(), "idle" | "sit_talk" | "talk")
        }) {
            if let Some(pos) = seat_of(&c.id) {
                return pos;
            }
        }
    }
    if let Some(line) = doc
        .audio
        .lines
        .iter()
        .find(|l| l.start_s >= shot.start_s && l.start_s < shot.end_s)
    {
        if let Some(pos) = seat_of(&line.speaker) {
            return pos;
        }
    }
    let idx = doc.characters.len().min(1) - 1;
    let (pos, _, _) = seat(idx, spec_for(&doc.characters[idx].preset).species);
    pos
}

/// Resolve a character's external asset: a direct `.glb`/`.gltf` path or an
/// id in `assets/registry.json`.
fn resolve_asset(id: &str) -> Option<String> {
    if (id.ends_with(".glb") || id.ends_with(".gltf")) && std::path::Path::new(id).is_file() {
        return Some(id.to_string());
    }
    let text = std::fs::read_to_string("assets/registry.json").ok()?;
    let reg = crate::assets::AssetRegistry::from_json(&text).ok()?;
    reg.get(id).map(|a| a.path.clone())
}

/// Static `.gltf` character asset: the mesh is normalised to a 1.6 m figure
/// standing on the floor and placed with the character's root transform.
fn draw_static_gltf(s: &mut Scene, frame: Frame, path: &str, col: u32) -> bool {
    let Ok((tris, mats)) = crate::gltf::load_gltf_pbr(path) else {
        return false;
    };
    if tris.is_empty() {
        return false;
    }
    let mut min = v(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = v(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for tri in tris.iter() {
        for p in tri {
            min = v(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = v(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
    }
    let height = max.y - min.y;
    if !height.is_finite() || height <= 1e-9 {
        return false;
    }
    let scale = 1.6 / height;
    let cx = (min.x + max.x) * 0.5;
    let cz = (min.z + max.z) * 0.5;
    s.group = LEAD;
    for (i, tri) in tris.iter().enumerate() {
        let map = |p: V| {
            frame.apply(v(
                (p.x - cx) * scale,
                (p.y - min.y) * scale,
                (p.z - cz) * scale,
            ))
        };
        let mat = mats
            .get(i)
            .map(|m| m.1)
            .filter(|m| *m != MAT_LEGACY)
            .unwrap_or(MAT_LEGACY);
        s.triangles.push(Face {
            a: map(tri[0]),
            b: map(tri[1]),
            c: map(tri[2]),
            col,
            group: LEAD,
            mat,
        });
    }
    true
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    let Some(state) = current() else {
        return;
    };
    let doc = &state.doc;
    let shot = doc.shots.get(t.slot).or_else(|| doc.shots.get(t.shot));
    let Some(shot) = shot else {
        return;
    };
    let len = shot.end_s - shot.start_s;
    let abs_s = shot.start_s + t.local as f64 / doc.fps.max(1) as f64;
    let u = if len > 0.0 {
        ((abs_s - shot.start_s) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    s.high = v(122.0, 106.0, 88.0);
    s.low = v(238.0, 218.0, 186.0);
    s.sun = v(0.45, 0.85, 0.30);
    s.far_fog = 45.0;
    let focus = focus_point(doc, shot);
    apply_camera(s, shot, u, focus);
    env_set(s, &doc.environment);
    if !state.set_faces.is_empty() {
        s.group = SET;
        s.triangles.extend_from_slice(&state.set_faces);
    }
    if s.empty {
        return;
    }
    let shot_ref = shoot_shot(doc, abs_s);
    let mut actor_points: Vec<Option<ActorPoint>> = vec![None; doc.characters.len()];
    for (i, c) in doc.characters.iter().enumerate() {
        let spec = spec_for(&c.preset);
        let (root, yaw, fixed_seat) = seat(i, spec.species);
        let active = active_clip(doc, shot_ref, &c.id, abs_s);
        let clip_id = active.map(|a| a.clip).unwrap_or("idle");
        let clip_t = active
            .map(|a| (abs_s - a.start_s).max(0.0))
            .unwrap_or(abs_s);
        let forward = v(yaw.sin(), 0.0, yaw.cos());
        if let Some(asset_id) = &c.asset {
            match resolve_asset(asset_id) {
                Some(path) => {
                    let frame = Frame::default().at(v(root.x, 0.0, root.z), ry(yaw));
                    actor_points[i] = Some(ActorPoint {
                        hand_r: v(root.x, 0.92, root.z) + forward * 0.32,
                        head: v(root.x, 1.08, root.z),
                        forward,
                    });
                    if path.to_ascii_lowercase().ends_with(".gltf") {
                        draw_static_gltf(s, frame, &path, 0xb9bec4);
                    } else {
                        // Prefer an animation matching the action clip, else "walk".
                        let anim = match clip_id {
                            "walk" | "run" => "walk",
                            "wave" => "wave",
                            other => other,
                        };
                        s.group = LEAD;
                        crate::glb::draw_animated(s, frame, &path, anim, clip_t, &[], 0);
                    }
                }
                None => {
                    if s.empty {
                        continue;
                    }
                    // Fall back to the procedural character so a missing asset
                    // never blanks the frame.
                    let pose = Pose::sitting();
                    let skel = draw_character(s, &spec, root, yaw, &pose, abs_s);
                    actor_points[i] = Some(ActorPoint {
                        hand_r: skel.hand_r,
                        head: skel.head,
                        forward,
                    });
                }
            }
            continue;
        }
        let mut pose = pose_for(clip_id, clip_t, speeds(i), fixed_seat);
        if let Some((open, wide)) = speaker_mouth(&state, &c.id, abs_s) {
            if open > 0.04 {
                pose.mouth = open.clamp(0.0, 1.0);
                // Wide vowels also slightly soften the head yaw.
                pose.head_pitch *= 1.0 - 0.15 * wide;
            }
        }
        // Interaction IK: reach/drink with a named prop target solves the
        // right arm toward the cup or the lips before drawing the character.
        if let Some(act) = active {
            if matches!(act.clip, "reach" | "drink") {
                if let Some(rest) = act.target.and_then(cup_rest) {
                    let body_root = root + v(0.0, pose.bob, 0.0);
                    let base_sk = crate::skeleton::Skeleton::compute(
                        body_root,
                        yaw,
                        spec.height,
                        spec.build,
                        pose.pelvis_h_frac,
                        &pose.joints,
                    );
                    let target = if act.clip == "drink" {
                        base_sk.head + forward * 0.16 + v(0.0, -0.02, 0.0)
                    } else {
                        rest + v(0.0, 0.06, 0.0)
                    };
                    let (p, r, e) = crate::skeleton::solve_right_arm_ik(
                        body_root,
                        yaw,
                        spec.height,
                        spec.build,
                        pose.pelvis_h_frac,
                        &pose.joints,
                        target,
                    );
                    pose.joints.shoulder_r_pitch = p;
                    pose.joints.shoulder_r_roll = r;
                    pose.joints.elbow_r = e;
                }
            }
        }
        let skel = draw_character(s, &spec, root, yaw, &pose, abs_s);
        actor_points[i] = Some(ActorPoint {
            hand_r: skel.hand_r,
            head: skel.head,
            forward,
        });
    }
    // Cups on the table; an active action's `target` moves the named prop to
    // the actor's hand (reach) or lips (drink).
    for (name, rest, col) in cup_props() {
        let mut pos = rest;
        let mut chosen: Option<(u8, f64, ActiveAction, Option<ActorPoint>)> = None;
        for (i, c) in doc.characters.iter().enumerate() {
            let Some(act) = active_clip(doc, shot_ref, &c.id, abs_s) else {
                continue;
            };
            if act.target != Some(name) || !matches!(act.clip, "drink" | "reach") {
                continue;
            }
            let pri = if act.clip == "drink" { 2 } else { 1 };
            let take = match chosen {
                None => true,
                Some((p, s, _, _)) => pri > p || (pri == p && act.start_s >= s),
            };
            if take {
                chosen = Some((pri, act.start_s, act, actor_points[i]));
            }
        }
        if let Some((_, _, act, Some(pt))) = chosen {
            let dur = (act.end_s - act.start_s).max(0.001);
            let ct = (abs_s - act.start_s).clamp(0.0, dur);
            let edge = (dur * 0.25).clamp(0.05, 0.4);
            let lift = if ct < edge {
                smooth(0.0, edge, ct)
            } else if ct > dur - edge {
                1.0 - smooth(dur - edge, dur, ct)
            } else {
                1.0
            };
            let dest = if act.clip == "drink" {
                pt.head + pt.forward * 0.16 + v(0.0, -0.02, 0.0)
            } else {
                pt.hand_r + v(0.0, 0.04, 0.0)
            };
            pos = rest + (dest - rest) * lift;
        }
        cup(s, pos, col);
    }
}

#[derive(Clone, Copy)]
struct ActorPoint {
    hand_r: V,
    head: V,
    forward: V,
}

/// Import a mesh as a static set piece, normalised to two metres on the floor.
fn load_set_faces(path: &str) -> Result<Vec<Face>, String> {
    let (tris, mats) = crate::gltf::load_gltf_pbr(path)?;
    if tris.is_empty() {
        return Err(format!("glTF '{path}' contains no triangles"));
    }
    let mut min = v(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = v(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for tri in tris.iter() {
        for p in tri {
            min = v(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = v(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
    }
    let height = max.y - min.y;
    if !height.is_finite() || height <= 1e-9 {
        return Err(format!("glTF '{path}' has no usable height"));
    }
    let scale = 2.0 / height;
    let cx = (min.x + max.x) * 0.5;
    let cz = (min.z + max.z) * 0.5;
    let faces = tris
        .iter()
        .enumerate()
        .map(|(i, tri): (usize, &[V; 3])| {
            let map = |p: V| {
                v(
                    (p.x - cx) * scale,
                    (p.y - min.y) * scale,
                    (p.z - cz) * scale,
                )
            };
            let mat = mats
                .get(i)
                .map(|m| m.1)
                .filter(|m| *m != MAT_LEGACY)
                .unwrap_or(MAT_LEGACY);
            Face {
                a: map(tri[0]),
                b: map(tri[1]),
                c: map(tri[2]),
                col: 0x9aa0a6,
                group: SET,
                mat,
            }
        })
        .collect::<Vec<_>>();
    let count = faces.len();
    eprintln!("glTF set: {count} triangles from {path}");
    Ok(faces)
}

/// Install a project and build the playable `Film` for it. Calling again
/// replaces the active project (one project per process render).
pub fn film_for(doc: &ProjectDocument) -> Result<Film, String> {
    film_for_with_gltf(doc, None)
}

/// Like `film_for`, with an optional static glTF set piece (`--gltf`).
pub fn film_for_with_gltf(doc: &ProjectDocument, gltf: Option<&str>) -> Result<Film, String> {
    doc.validate()?;
    let set_faces = match gltf {
        Some(path) => load_set_faces(path)?,
        None => Vec::new(),
    };
    let state = Arc::new(ProjectState {
        doc: doc.clone(),
        set_faces,
        mouths: Mutex::new(HashMap::new()),
    });
    *CURRENT.get_or_init(|| RwLock::new(None)).write().unwrap() = Some(state);
    if let Ok(mut f) = FPS_HINT.lock() {
        *f = doc.fps;
    }
    let fps = doc.fps;
    let at = |sec: f64| -> u32 { (sec * fps as f64).round().max(0.0) as u32 };
    let mut shots = Vec::with_capacity(doc.shots.len());
    for (i, sh) in doc.shots.iter().enumerate() {
        let start = at(sh.start_s);
        let end = at(sh.end_s);
        let mut len = end.saturating_sub(start).max(1);
        if i + 1 == doc.shots.len() {
            let total = at(doc.duration_s).max(1);
            let so_far: u32 = shots.iter().map(|s: &Shot| s.length).sum();
            len = total.saturating_sub(so_far).max(1);
        }
        let name: &'static str = Box::leak(sh.name.clone().into_boxed_str());
        shots.push(Shot::new(name, len, stage));
    }
    let film = Film { fps, shots };
    film.validate()?;
    Ok(film)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::director::parse_brief;

    // `film_for` installs the doc in the process-wide `CURRENT` slot; tests
    // that call it (or `stage`) must not overlap each other.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn cafe_project_renders_shots_and_mouths() {
        let _guard = serial();
        let doc = ProjectDocument::cafe_sketch();
        let film = film_for(&doc).unwrap();
        assert_eq!(film.fps, 30);
        assert_eq!(film.shots.len(), 4);
        assert_eq!(film.total(), 600);
        let mut s = Scene::new(false);
        stage(&mut s, &mut film.beat(0).unwrap());
        assert!(!s.triangles.is_empty());
        // Marco speaks at 0.6 s: his mouth must be open somewhere in the first second.
        let mut open = false;
        for f in 18..30 {
            let mut sc = Scene::new(false);
            stage(&mut sc, &mut film.beat(f).unwrap());
            let _ = sc.triangles.len();
            let state = current().unwrap();
            if state
                .mouths
                .lock()
                .unwrap()
                .get("marco")
                .is_some_and(|c| c.get(f as usize).is_some_and(|m| m.open > 0.2))
            {
                open = true;
                break;
            }
        }
        assert!(open, "synthesized voice should open Marco's mouth");
    }

    #[test]
    fn directed_brief_builds_a_renderable_film() {
        let _guard = serial();
        let doc = parse_brief(
            "titolo: Prova\ndurata: 6\npersonaggi: marco, sofia\nMARCO: Ciao Sofia.\nSOFIA: Ciao Marco, come va?\nscena: campo largo, Marco saluta.\n",
        )
        .unwrap();
        let film = film_for(&doc).unwrap();
        assert!(film.total() >= 150);
        for f in [0, film.total() / 2, film.total() - 1] {
            let mut s = Scene::new(false);
            stage(&mut s, &mut film.beat(f).unwrap());
            assert!(!s.triangles.is_empty());
        }
    }

    #[test]
    fn every_camera_label_sets_a_valid_camera() {
        let _guard = serial();
        for cam in ["static", "wide", "close", "dolly_in", "orbit", "pan"] {
            let mut doc = ProjectDocument::cafe_sketch();
            doc.shots[0].camera = cam.to_string();
            let film = film_for(&doc).unwrap();
            let (c, _) = crate::render::sample(
                &film,
                20,
                0,
                false,
                &crate::render::Format::LANDSCAPE,
                crate::render::MAX_TRIANGLES,
            )
            .unwrap();
            assert!(c.focal > 0.0 && c.dist > 0.0, "{cam}");
        }
    }

    #[test]
    fn imported_gltf_actor_renders_from_the_project_document() {
        let _guard = serial();
        let mut doc = ProjectDocument::cafe_sketch();
        doc.characters[0].asset = Some("fixtures/triangle.gltf".to_string());
        doc.characters[0].preset = "gltf".to_string();
        let film = film_for(&doc).unwrap();
        let mut s = Scene::new(false);
        stage(&mut s, &mut film.beat(60).unwrap());
        assert!(
            s.triangles
                .iter()
                .any(|f| f.group == LEAD && f.col == 0xb9bec4)
        );
    }

    #[test]
    fn imported_gltf_keeps_pbr_material_factors() {
        let _guard = serial();
        let mut doc = ProjectDocument::cafe_sketch();
        doc.characters[0].asset = Some("fixtures/triangle.gltf".to_string());
        doc.characters[0].preset = "gltf".to_string();
        let film = film_for(&doc).unwrap();
        let mut s = Scene::new(false);
        stage(&mut s, &mut film.beat(60).unwrap());
        assert!(
            s.triangles
                .iter()
                .any(|f| f.group == LEAD && crate::scene::is_pbr(f.mat)),
            "glTF material factors must reach the face"
        );
    }

    #[test]
    fn imported_gltf_set_piece_is_drawn() {
        let _guard = serial();
        let doc = ProjectDocument::cafe_sketch();
        let film = film_for_with_gltf(&doc, Some("fixtures/triangle.gltf")).unwrap();
        let mut s = Scene::new(false);
        stage(&mut s, &mut film.beat(0).unwrap());
        assert!(
            s.triangles
                .iter()
                .any(|f| f.group == SET && f.col == 0x9aa0a6)
        );
    }

    #[test]
    fn cafe_json_example_parses_and_builds_a_film() {
        let _guard = serial();
        let text = include_str!("../examples/cafe.json");
        let doc = ProjectDocument::from_json(text).unwrap();
        let film = film_for(&doc).unwrap();
        assert_eq!(film.total(), 600);
    }

    #[test]
    fn environments_build_distinct_sets_and_render() {
        let _guard = serial();
        let mut counts = Vec::new();
        for env in crate::project::ENVIRONMENTS {
            let mut doc = ProjectDocument::cafe_sketch();
            doc.environment = env.to_string();
            let film = film_for(&doc).unwrap();
            let mut s = Scene::new(false);
            stage(&mut s, &mut film.beat(0).unwrap());
            let set_tris = s.triangles.iter().filter(|f| f.group == SET).count();
            counts.push((env, set_tris));
        }
        assert_eq!(counts[0].0, "cafe");
        for (env, n) in &counts {
            assert_eq!(
                *env == "empty",
                *n == 0,
                "{env} has {n} set faces: {counts:?}"
            );
        }
        assert_ne!(counts[0].1, counts[1].1);
        let empty_doc = {
            let mut doc = ProjectDocument::cafe_sketch();
            doc.environment = "empty".to_string();
            doc
        };
        let film = film_for(&empty_doc).unwrap();
        let mut s = Scene::new(false);
        stage(&mut s, &mut film.beat(0).unwrap());
        assert_eq!(s.triangles.iter().filter(|f| f.group == SET).count(), 0);
    }

    #[test]
    fn target_moves_the_named_cup_to_the_actor() {
        let _guard = serial();
        let doc = ProjectDocument::cafe_sketch();
        let film = film_for(&doc).unwrap();
        let max_cup_y = |frame: u32| -> f64 {
            let mut s = Scene::new(false);
            stage(&mut s, &mut film.beat(frame).unwrap());
            s.triangles
                .iter()
                .filter(|f| f.group == PROP && f.col == 0xc74b2e)
                .flat_map(|f| [f.a.y, f.b.y, f.c.y])
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let rest_y = max_cup_y(0);
        let raised_y = max_cup_y(13 * 30);
        assert!(
            raised_y > rest_y + 0.25,
            "target cup should rise from {rest_y:.2} to {raised_y:.2}"
        );
    }

    #[test]
    fn glb_animation_time_starts_at_the_action_start() {
        let _guard = serial();
        let mut doc = ProjectDocument::cafe_sketch();
        doc.duration_s = 4.0;
        doc.shots = vec![ShotDefinition {
            name: "Swing".to_string(),
            start_s: 0.0,
            end_s: 4.0,
            camera: "static".to_string(),
            lens_mm: 35.0,
            actions: vec![ActionRef {
                character: "marco".to_string(),
                clip: "swing".to_string(),
                start_s: 1.0,
                end_s: 2.0,
                target: None,
            }],
        }];
        doc.audio.lines.clear();
        doc.characters.truncate(1);
        doc.characters[0].asset = Some("fixtures/rigged-bar-animated.glb".to_string());
        doc.characters[0].preset = "gltf".to_string();
        let film = film_for(&doc).unwrap();
        let mut at_start = Scene::new(false);
        stage(&mut at_start, &mut film.beat(30).unwrap()); // action t = 0
        let lead = |s: &Scene| -> Vec<[f64; 3]> {
            s.triangles
                .iter()
                .filter(|f| f.group == LEAD)
                .map(|f| [f.a.x, f.a.y, f.a.z])
                .collect()
        };
        let start_pose = lead(&at_start);
        assert!(!start_pose.is_empty());
        let mut at_zero = Scene::new(false);
        stage(&mut at_zero, &mut film.beat(0).unwrap());
        // Without an active action the clip falls back to idle; compare with
        // the same action at t=0 in a second document instead.
        let mut doc2 = doc.clone();
        doc2.shots[0].actions[0].start_s = 0.0;
        doc2.shots[0].actions[0].end_s = 1.0;
        let film2 = film_for(&doc2).unwrap();
        let mut at_abs0 = Scene::new(false);
        stage(&mut at_abs0, &mut film2.beat(0).unwrap());
        let p0 = lead(&at_abs0);
        assert_eq!(start_pose.len(), p0.len());
        for (a, b) in start_pose.iter().zip(p0.iter()) {
            for k in 0..3 {
                assert!(
                    (a[k] - b[k]).abs() < 1e-6,
                    "t=0 pose must match relative to action start: {a:?} vs {b:?}"
                );
            }
        }
    }

    #[test]
    fn interaction_ik_reaches_cup_and_drink_mouth() {
        use crate::skeleton::{JointAngles, Skeleton, solve_right_arm_ik};
        let spec = spec_for("luca");
        let (root, yaw, _) = seat(1, spec.species);
        let mut pose = pose_for("reach", 2.0, speeds(1), true);
        let body_root = root + v(0.0, pose.bob, 0.0);
        let base = Skeleton::compute(
            body_root,
            yaw,
            spec.height,
            spec.build,
            pose.pelvis_h_frac,
            &pose.joints,
        );
        let rest = cup_rest("marco_cup").unwrap();
        let target = rest + v(0.0, 0.06, 0.0);
        let before = (base.hand_r - target).len();
        let (p, r, e) = solve_right_arm_ik(
            body_root,
            yaw,
            spec.height,
            spec.build,
            pose.pelvis_h_frac,
            &pose.joints,
            target,
        );
        pose.joints.shoulder_r_pitch = p;
        pose.joints.shoulder_r_roll = r;
        pose.joints.elbow_r = e;
        let reached = Skeleton::compute(
            body_root,
            yaw,
            spec.height,
            spec.build,
            pose.pelvis_h_frac,
            &pose.joints,
        );
        let after = (reached.hand_r - target).len();
        let shoulder_dist = (base.shoulder_r - target).len();
        let arm_len = spec.height * 0.325;
        let residual = (shoulder_dist - arm_len).max(0.0);
        assert!(
            after <= residual + 0.03 && after <= before + 1e-6,
            "IK should reach the limb limit toward cup: {before:.3} -> {after:.3}, limit {residual:.3}"
        );
        // Drink target at the character's own mouth is reachable to centimetres.
        let mut drink = pose_for("drink", 0.5, speeds(1), true);
        let base = Skeleton::compute(
            root,
            yaw,
            spec.height,
            spec.build,
            drink.pelvis_h_frac,
            &drink.joints,
        );
        let forward = v(yaw.sin(), 0.0, yaw.cos());
        let mouth = base.head + forward * 0.16 + v(0.0, -0.02, 0.0);
        let (p, r, e) = solve_right_arm_ik(
            root,
            yaw,
            spec.height,
            spec.build,
            drink.pelvis_h_frac,
            &drink.joints,
            mouth,
        );
        drink.joints.shoulder_r_pitch = p;
        drink.joints.shoulder_r_roll = r;
        drink.joints.elbow_r = e;
        let sk = Skeleton::compute(
            root,
            yaw,
            spec.height,
            spec.build,
            drink.pelvis_h_frac,
            &drink.joints,
        );
        assert!(
            (sk.hand_r - mouth).len() < 0.03,
            "drink hand too far from mouth: {:.3}",
            (sk.hand_r - mouth).len()
        );
        let _ = JointAngles::default();
    }
}
