//! Rust ports of CozyClay's pure export modules (AGPL-3.0-or-later,
//! HaD0Yun/CozyClay): blurmove sizing, depth ramps, export names, aspect
//! presets, keyframe packs, USDA camera, AI reference scene facts and the
//! camera-move vocabulary. Pure functions, no DOM or three.js.

#![allow(dead_code)]

use crate::math::{PI, V, v};

pub const BLURMOVE_CYCLE: u32 = 4;
pub const BLURMOVE_ON: u32 = 1;
pub const BLURMOVE_MOSAIC_COLS: usize = 96;
pub const BLURMOVE_BLUR_COLS: usize = 32;
pub const BLURMOVE_BLUR_SIGMA: f64 = 25.0;
pub const BLURMOVE_BASE_WIDTH: usize = 1280;
pub const REFERENCE_MAX_SECONDS: f64 = 30.0;
pub const DEPTH_NEAR_M: f64 = 0.1;
pub const DEPTH_RANGE_M: f64 = 40.0;
pub const MIN_HEIGHT_SHARE: f64 = 0.05;
const SAMPLES_PER_SECOND: f64 = 6.0;
const MOVE_M: f64 = 0.3;
const TOWARD: f64 = 0.75;
const NEAR: f64 = 0.05;
const SUBJECT_HEIGHT_M: f64 = 1.8;
const FRAMING_PIVOT_Y: f64 = 1.3;
const SENSOR_WIDTH_MM: f64 = 36.0;
const SENSOR_HEIGHT_MM: f64 = 24.0;
const DEFAULT_ASPECT: f64 = 16.0 / 9.0;
const PRIME_SET: [i64; 9] = [14, 18, 24, 28, 35, 50, 85, 100, 135];

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Output size for the reference: 1280 wide, the shot aspect, even height.
pub fn blurmove_ref_size(w: usize, h: usize) -> (usize, usize) {
    let width = BLURMOVE_BASE_WIDTH;
    let ratio = if w > 0 && h > 0 {
        h as f64 / w as f64
    } else {
        9.0 / 16.0
    };
    let height = (((width as f64 * ratio) / 2.0).round() as usize * 2).max(2);
    (width, height)
}

/// Grid rows for `cols` columns on a width x height frame (square cells).
pub fn grid_rows(cols: usize, width: usize, height: usize) -> usize {
    if width == 0 {
        return 1;
    }
    (((cols * height) as f64 / width as f64).round() as usize).max(1)
}

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// The grey (0 far .. 1 near) the depth pass draws for distance `d` over
/// near..far: the shader's ramp in JS. "ratio" shares the linear ramp and is
/// written without sRGB encoding.
pub fn depth_grey(d: f64, near: f64, far: f64, curve: &str) -> f64 {
    match curve {
        "log" => {
            let g = ((d.max(near) / near).ln() / (far / near).ln()).clamp(0.0, 1.0);
            1.0 - g
        }
        "inverse" => ((1.0 / d.max(near) - 1.0 / far) / (1.0 / near - 1.0 / far)).clamp(0.0, 1.0),
        _ => 1.0 - ((d - near) / (far - near).max(0.0001)).clamp(0.0, 1.0),
    }
}

/// The stored byte for a depth ramp value: linear/inverse write linear light
/// into an sRGB target, log/ratio write the grey itself.
pub fn depth_grey_byte(d: f64, near: f64, far: f64, curve: &str) -> u8 {
    let g = depth_grey(d, near, far, curve);
    let out = if curve == "log" || curve == "ratio" {
        g
    } else {
        linear_to_srgb(g)
    };
    (out.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The distance a pre-pass byte stands for, drawn with `curve` over near..far.
pub fn grey_distance(grey: f64, near: f64, far: f64, curve: &str) -> f64 {
    let encoded = grey.clamp(0.0, 255.0) / 255.0;
    if curve == "log" {
        return near * (far / near).powf(1.0 - encoded);
    }
    let linear = srgb_to_linear(encoded);
    if curve == "inverse" {
        1.0 / (linear * (1.0 / near - 1.0 / far) + 1.0 / far)
    } else {
        near + (far - near) * (1.0 - linear)
    }
}

/// Remap the engine's existing inverse depth frame to a CozyClay depth ramp.
/// The old pass wrote k = 1 / (1 + (z / (1.07 * dist))^2.4); recover z and
/// encode it with `curve` over near..far.
pub fn remap_depth_frame(buf: &mut [u8], ch: usize, dist: f64, near: f64, far: f64, curve: &str) {
    let dist = dist.max(1e-6);
    for px in buf.chunks_exact_mut(ch) {
        let k = px[0] as f64 / 255.0;
        let z = if k <= 0.0 {
            f64::INFINITY
        } else if k >= 1.0 {
            0.0
        } else {
            1.07 * dist / (1.0 / k - 1.0).powf(1.0 / 2.4)
        };
        let b = depth_grey_byte(z, near, far, curve);
        px[0] = b;
        if ch >= 3 {
            px[1] = b;
            px[2] = b;
        }
    }
}

const FALLBACK_NAME: &str = "cozyclay-export";
const MAX_NAME_LENGTH: usize = 180;
const MAX_CANDIDATES: usize = 10_000;

/// First free name in an export folder: the sanitized name, then `name (1)`,
/// `name (2)` and so on. Mirrors export-workspace.js findFreeName.
pub fn free_export_name(name: &str, exists: impl Fn(&str) -> bool) -> String {
    let base = sanitize_export_name(name);
    for index in 0..MAX_CANDIDATES {
        let candidate = if index == 0 {
            base.clone()
        } else {
            collision_name(&base, index)
        };
        if !exists(&candidate) {
            return candidate;
        }
    }
    base
}

/// Write bytes to a free name in `dir`, like writeBlobToDirectory: a
/// half-written file is removed on failure.
pub fn write_export_file(
    dir: &std::path::Path,
    name: &str,
    bytes: &[u8],
) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let chosen = free_export_name(name, |candidate| dir.join(candidate).exists());
    let path = dir.join(&chosen);
    if let Err(e) = std::fs::write(&path, bytes) {
        let _ = std::fs::remove_file(&path);
        return Err(e.to_string());
    }
    Ok(chosen)
}

/// Inclusive non-negative frame range from offscreen-export.js.
pub fn normalize_frame_range(start: f64, end: f64) -> Result<(u32, u32, u32), String> {
    if !start.is_finite() || !end.is_finite() {
        return Err(
            "Offscreen export needs an inclusive non-negative range of finite frames".into(),
        );
    }
    let s = start.round();
    let e = end.round();
    if s < 0.0 || e < s {
        return Err(format!(
            "Offscreen export needs an inclusive non-negative range, got {s}..{e}"
        ));
    }
    Ok((s as u32, e as u32, (e - s + 1.0) as u32))
}

/// Scene document constants from scenes.js.
pub const TIMELINE_FRAME_FPS: u32 = 24;
pub const SCENES_VERSION: u32 = 5;
pub const SCENES_STORAGE_KEY: &str = "cozyclay.scenes.v5";
pub const SCENES_QUARANTINE_KEY: &str = "cozyclay.scenes.v5.quarantine";
pub const PREVIOUS_SCENES_STORAGE_KEY: &str = "cozyclay.scenes.v4";
pub const LEGACY_SCENE_STORAGE_KEY: &str = "cozyclay.scene.v1";
pub const CHARACTER_MODEL_IDS: [&str; 2] = ["y-bot-tpose", "x-bot-tpose"];
pub const DEFAULT_CHARACTER_MODEL: &str = "y-bot-tpose";
pub const NEW_CHARACTER_MODEL: &str = "x-bot-tpose";
pub const PROXY_FIGURE_MODEL: &str = "proxy-figure";
pub const POSTURES: [&str; 3] = ["stand", "sit", "lie"];

/// Camera framing presets from stage-startup-defaults.js.
pub struct CameraPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub distance: f64,
    pub azimuth: f64,
    pub elevation: f64,
    pub fov: f64,
    pub target_y: f64,
}

pub const CAMERA_PRESETS: &[CameraPreset] = &[
    CameraPreset {
        key: "medium",
        label: "Medium",
        distance: 2.6,
        azimuth: 22.0,
        elevation: 6.0,
        fov: 45.0,
        target_y: 1.35,
    },
    CameraPreset {
        key: "wide",
        label: "Wide",
        distance: 7.0,
        azimuth: 25.0,
        elevation: 4.0,
        fov: 38.0,
        target_y: 1.2,
    },
    CameraPreset {
        key: "closeup",
        label: "Close-Up",
        distance: 1.3,
        azimuth: 16.0,
        elevation: 2.0,
        fov: 45.0,
        target_y: 1.55,
    },
    CameraPreset {
        key: "low",
        label: "Low Angle",
        distance: 3.5,
        azimuth: 20.0,
        elevation: -14.0,
        fov: 50.0,
        target_y: 1.1,
    },
    CameraPreset {
        key: "high",
        label: "High Angle",
        distance: 4.5,
        azimuth: 20.0,
        elevation: 16.0,
        fov: 45.0,
        target_y: 1.1,
    },
];

pub fn camera_preset(key: &str) -> Option<&'static CameraPreset> {
    CAMERA_PRESETS.iter().find(|p| p.key == key)
}

pub const DEFAULT_CAMERA_POSITION: [f64; 3] = [0.97, 1.62, 2.39];
pub const CAST_COLOURS: [&str; 4] = ["#8fa8c2", "#a9bf98", "#c79aa6", "#c9b7a4"];
pub const CLAY: &str = "#ffffff";
pub const CLAY_B: &str = "#ffffff";
pub const CLAY_X: &str = "#ffffff";
pub const GIZMO_HOTKEYS: [(&str, &str); 3] =
    [("KeyW", "move"), ("KeyE", "rotate"), ("KeyR", "scale")];
pub const WORKSPACE_LAYOUT_KEY: &str = "cozyclay.workspace-layout.v1";

/// Muted clay colour for untinted block figures after the first.
pub fn default_character_colour(model: &str, index: usize) -> Option<&'static str> {
    if model == "x-bot-tpose" && index > 0 {
        Some(CAST_COLOURS[(index - 1) % CAST_COLOURS.len()])
    } else {
        None
    }
}

/// Model/role default tint for a cast member.
pub fn default_character_tint(model: &str, index: usize) -> &'static str {
    if let Some(c) = default_character_colour(model, index) {
        c
    } else if model == "x-bot-tpose" {
        CLAY_X
    } else if index == 0 {
        CLAY
    } else {
        CLAY_B
    }
}

/// First editor view framing around a subject: target and camera position.
pub fn editor_frame_for_subject(x: f64, z: f64, scale: f64) -> ([f64; 3], [f64; 3]) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let distance = (3.5 / scale).clamp(2.8, 4.8);
    let target = [x, 1.05, z];
    let position = [
        x + distance * 0.62,
        target[1] + distance * 0.34,
        z + distance * 0.78,
    ];
    (target, position)
}

/// Sensor gates and aspect ratios from shot.js.
pub struct SensorFormat {
    pub id: &'static str,
    pub label: &'static str,
    pub width_mm: f64,
    pub height_mm: f64,
}

pub const SENSOR_FORMATS: &[SensorFormat] = &[
    SensorFormat {
        id: "super16",
        label: "Super 16",
        width_mm: 12.52,
        height_mm: 7.41,
    },
    SensorFormat {
        id: "super35",
        label: "Super 35",
        width_mm: 24.89,
        height_mm: 18.66,
    },
    SensorFormat {
        id: "fullFrame",
        label: "Full Frame",
        width_mm: 36.0,
        height_mm: 24.0,
    },
    SensorFormat {
        id: "65mm",
        label: "65mm",
        width_mm: 52.63,
        height_mm: 23.01,
    },
];

pub const DEFAULT_SENSOR_FORMAT: &str = "fullFrame";

pub fn sensor_format(id: &str) -> &'static SensorFormat {
    SENSOR_FORMATS
        .iter()
        .find(|s| s.id == id)
        .unwrap_or(&SENSOR_FORMATS[2])
}

pub fn shot_aspect_ratio(key: &str) -> f64 {
    match key {
        "16:9" => 16.0 / 9.0,
        "2.39:1" => 2.39,
        "9:16" => 9.0 / 16.0,
        "1:1" => 1.0,
        "4:3" => 4.0 / 3.0,
        "12:7" => 12.0 / 7.0,
        "fal 480P" => 832.0 / 480.0,
        _ => DEFAULT_ASPECT,
    }
}

/// The burned-in slate line, e.g. "MEDIUM SHOT · FRONT · EYE LEVEL · 45MM".
pub fn slate_line(geom: &ShotGeom) -> String {
    [
        geom.size_label.to_uppercase(),
        geom.view_short.to_uppercase(),
        geom.level_label.to_uppercase(),
        format!("{}mm", geom.focal_mm),
    ]
    .join(" · ")
}

/// Up to n frames spread evenly over [lo, hi], both ends included.
pub fn export_sample_frames(lo: u32, hi: u32, n: usize) -> Vec<u32> {
    if hi <= lo || n < 2 {
        return vec![lo];
    }
    let count = (n as u32).min(hi - lo + 1);
    let mut out: Vec<u32> = (0..count)
        .map(|i| {
            let v = lo as f64 + (i as f64 * (hi - lo) as f64) / ((count - 1) as f64);
            v.round() as u32
        })
        .collect();
    out.dedup();
    out
}

/// [[first, last], ...] of the sampled frames whose flag is set, consecutive
/// samples joined.
pub fn sample_spans(frames: &[u32], flags: &[bool]) -> Vec<[u32; 2]> {
    let mut spans: Vec<[u32; 2]> = Vec::new();
    for (i, &frame) in frames.iter().enumerate() {
        if !flags.get(i).copied().unwrap_or(false) {
            continue;
        }
        if i > 0 && flags[i - 1] {
            if let Some(last) = spans.last_mut() {
                last[1] = frame;
            }
        } else {
            spans.push([frame, frame]);
        }
    }
    spans
}

/// How a set of world points lands in the camera: the projection and how much
/// of its screen box is inside the frame.
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    pub behind: bool,
    pub cut: bool,
    pub fraction: Option<f64>,
    pub screen_fraction: f64,
}

pub fn landing(points: &[V], cam: &ScreenCam) -> Landing {
    if points.is_empty() {
        return Landing {
            behind: false,
            cut: false,
            fraction: Some(0.0),
            screen_fraction: 0.0,
        };
    }
    let behind = points
        .iter()
        .filter(|p| (**p - cam.pos).dot(cam.forward) <= 0.0)
        .count();
    if behind == points.len() {
        return Landing {
            behind: true,
            cut: true,
            fraction: Some(0.0),
            screen_fraction: 0.0,
        };
    }
    let Some(b) = screen_box(cam, points) else {
        return Landing {
            behind: true,
            cut: true,
            fraction: None,
            screen_fraction: 0.0,
        };
    };
    let share = |min: f64, max: f64| -> f64 {
        if max - min > 1e-6 {
            ((max.min(1.0) - min.max(-1.0)).max(0.0)) / (max - min)
        } else if min.abs() <= 1.0 {
            1.0
        } else {
            0.0
        }
    };
    let sx = share(b.x_min, b.x_max);
    let sy = share(b.y_min, b.y_max);
    let screen_fraction = sx * sy;
    if behind > 0 {
        Landing {
            behind: true,
            cut: true,
            fraction: None,
            screen_fraction,
        }
    } else {
        Landing {
            behind: false,
            cut: sx < 1.0 || sy < 1.0,
            fraction: Some(screen_fraction),
            screen_fraction,
        }
    }
}

/// Coverage of one subject across sampled export frames (studio-export-framing.js).
pub struct ExportFraming {
    pub sampled_frames: Vec<u32>,
    pub screen_fraction: [f64; 2],
    pub in_frame: Option<(f64, u32)>,
    pub behind_camera: Vec<[u32; 2]>,
    pub cut: Vec<[u32; 2]>,
}

pub fn export_framing(
    frames: &[u32],
    cameras: &[Option<ScreenCam>],
    points_per_frame: &[Option<Vec<V>>],
) -> ExportFraming {
    let rows: Vec<Landing> = frames
        .iter()
        .enumerate()
        .map(
            |(i, _)| match (cameras.get(i).and_then(|c| *c), points_per_frame.get(i)) {
                (Some(cam), Some(Some(pts))) => landing(pts, &cam),
                _ => Landing {
                    behind: false,
                    cut: false,
                    fraction: None,
                    screen_fraction: 0.0,
                },
            },
        )
        .collect();
    let fractions: Vec<f64> = rows.iter().map(|r| r.screen_fraction).collect();
    let min_f = fractions.iter().copied().fold(f64::INFINITY, f64::min);
    let max_f = fractions.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let in_frame = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.fraction.map(|f| (f, frames[i])))
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let behind_flags: Vec<bool> = rows.iter().map(|r| r.behind).collect();
    let cut_flags: Vec<bool> = rows.iter().map(|r| r.cut).collect();
    ExportFraming {
        sampled_frames: frames.to_vec(),
        screen_fraction: [
            if min_f.is_finite() {
                round2(min_f)
            } else {
                0.0
            },
            if max_f.is_finite() {
                round2(max_f)
            } else {
                0.0
            },
        ],
        in_frame: in_frame.map(|(f, fr)| (round2(f), fr)),
        behind_camera: sample_spans(frames, &behind_flags),
        cut: sample_spans(frames, &cut_flags),
    }
}

fn is_unsafe_export_char(c: char) -> bool {
    let code = c as u32;
    code < 0x20 || code == 0x7f || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    }
}

/// A file name safe for an export folder: last path segment, unsafe chars
/// replaced by '-', leading/trailing dots and spaces trimmed, 180 max.
pub fn sanitize_export_name(name: &str) -> String {
    let segment = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = segment
        .chars()
        .map(|c| if is_unsafe_export_char(c) { '-' } else { c })
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if cleaned.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    if cleaned.chars().count() <= MAX_NAME_LENGTH {
        return cleaned.to_string();
    }
    let (stem, ext) = split_extension(cleaned);
    let ext_len = ext.chars().count();
    let room = MAX_NAME_LENGTH.saturating_sub(ext_len).max(1);
    let stem: String = stem.chars().take(room).collect();
    format!("{stem}{ext}")
}

/// `name (index).ext` for a collision in the export folder.
pub fn collision_name(name: &str, index: usize) -> String {
    let (stem, ext) = split_extension(name);
    format!("{stem} ({index}){ext}")
}

/// Aspect presets from CozyClay's stage startup defaults.
pub struct AspectPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub width: usize,
    pub height: usize,
}

pub const SHOT_ASPECT_PRESETS: &[AspectPreset] = &[
    AspectPreset {
        key: "16:9",
        label: "16:9",
        width: 1920,
        height: 1080,
    },
    AspectPreset {
        key: "2.39:1",
        label: "2.39:1",
        width: 2390,
        height: 1000,
    },
    AspectPreset {
        key: "9:16",
        label: "9:16",
        width: 1080,
        height: 1920,
    },
    AspectPreset {
        key: "1:1",
        label: "1:1",
        width: 1080,
        height: 1080,
    },
    AspectPreset {
        key: "4:3",
        label: "4:3",
        width: 1440,
        height: 1080,
    },
    AspectPreset {
        key: "12:7",
        label: "12:7",
        width: 1536,
        height: 896,
    },
    AspectPreset {
        key: "fal 480P",
        label: "fal 480P",
        width: 1664,
        height: 960,
    },
];

pub fn aspect_preset(key: &str) -> Option<(usize, usize)> {
    SHOT_ASPECT_PRESETS
        .iter()
        .find(|p| p.key == key || p.label == key)
        .map(|p| (p.width, p.height))
}

/// The frame an export writes when it names no size of its own: the AI video
/// reference is 1280 wide at the output's ratio, every other kind is the
/// stage output itself.
pub fn export_output(kind: &str, w: usize, h: usize) -> (usize, usize) {
    if kind == "ai_reference" {
        blurmove_ref_size(w, h)
    } else {
        (w, h)
    }
}

pub type FrameSizes = (String, (usize, usize), (usize, usize), (usize, usize));

/// `(label, video, depth, ai_reference)` sizes for an aspect key.
pub fn export_frame_sizes(key: &str) -> FrameSizes {
    let (w, h) = aspect_preset(key).unwrap_or((1920, 1080));
    let label = SHOT_ASPECT_PRESETS
        .iter()
        .find(|p| p.key == key || p.label == key)
        .map(|p| p.label.to_string())
        .unwrap_or_else(|| "16:9".to_string());
    (
        label,
        export_output("video", w, h),
        export_output("depth_video", w, h),
        export_output("ai_reference", w, h),
    )
}

/// Lowercase slug for a shot title, fallback "shot".
pub fn slugify_title(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "shot".to_string()
    } else {
        out
    }
}

/// ZIP file name for a shot pack: `cozyclay-shot-<index>-<slug>.zip`.
pub fn keyframe_pack_name(index: usize, title: &str) -> String {
    format!("cozyclay-shot-{index}-{}.zip", slugify_title(title))
}

/// Folder inside the zip: `<index>-<slug>`.
pub fn keyframe_pack_folder(index: usize, title: &str) -> String {
    format!("{index}-{}", slugify_title(title))
}

/// README for one shot's keyframe pack.
#[allow(clippy::too_many_arguments)]
pub fn keyframe_pack_readme(
    index: usize,
    title: &str,
    fps: u32,
    start_frame: u32,
    end_frame: u32,
    has_last: bool,
    has_clip: bool,
    ext: &str,
) -> String {
    let mut lines: Vec<String> = vec![
        format!("CozyClay keyframe pack - shot {index}: {title}"),
        format!("Frame range {start_frame}-{end_frame} at {fps} fps."),
        String::new(),
        "This pack is a multi-reference bundle for Seedance-style tools.".to_string(),
        "Each file plays a distinct reference role:".to_string(),
        String::new(),
        "- first.png: identity reference. The first frame defines what the".to_string(),
        "  subject and scene must look like when the shot begins.".to_string(),
    ];
    if has_last {
        lines.push("- last.png: motion endpoint reference. The final frame pins where".to_string());
        lines.push("  the motion should land, constraining the generated trajectory.".to_string());
    } else {
        lines.push("- last.png: not included. Without an endpoint the tool is free to".to_string());
        lines.push("  choose how the motion resolves.".to_string());
    }
    if has_clip {
        lines.push(format!(
            "- clip.{ext}: motion reference. The source clip carries the movement"
        ));
        lines.push("  the generated video should follow.".to_string());
    } else {
        lines.push(format!(
            "- clip.{ext}: not included. Without a motion clip the tool must"
        ));
        lines.push("  invent the movement from the frames and prompt alone.".to_string());
    }
    lines.push("- camera.json: camera reference. The recorded camera move, fps, and".to_string());
    lines.push("  frame range to reproduce the framing over time.".to_string());
    lines.push("- prompt.txt: the text prompt describing the intended action.".to_string());
    lines.push(String::new());
    lines.push("Not in this pack: the shot-wide depth video (blocking-depth.mp4) is a".to_string());
    lines.push("separate export - use Depth (mp4) in the export menu.".to_string());
    lines.join("\n") + "\n"
}

/// One frame of a shot camera for the USDA exporter.
pub struct UsdFrame {
    pub frame: u32,
    pub position: [f64; 3],
    pub focal_mm: f64,
    pub orient: [f64; 4],
}

fn js_number(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    let ax = x.abs();
    if (1e-6..1e21).contains(&ax) {
        format!("{x}")
    } else {
        let s = format!("{x:e}");
        match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        }
    }
}

/// A number as USDA text: 15 significant digits, no trailing zeros, no -0.
pub fn usd_number(value: f64) -> Result<String, String> {
    if !value.is_finite() {
        return Err(format!("USD value {value} must be finite"));
    }
    if value.abs() < 1e-12 {
        return Ok("0".to_string());
    }
    let rounded: f64 = format!("{value:.14e}")
        .parse()
        .map_err(|_| format!("USD value {value} must be finite"))?;
    if rounded == 0.0 {
        Ok("0".to_string())
    } else {
        Ok(js_number(rounded))
    }
}

/// Unit quaternion (w, x, y, z) of an Euler with order YXZ: yaw on Y, pitch
/// on X, roll on Z.
pub fn orient_quaternion(yaw: f64, pitch: f64, roll: f64) -> [f64; 4] {
    let (cx, sx) = ((pitch / 2.0).cos(), (pitch / 2.0).sin());
    let (cy, sy) = ((yaw / 2.0).cos(), (yaw / 2.0).sin());
    let (cz, sz) = ((roll / 2.0).cos(), (roll / 2.0).sin());
    [
        cx * cy * cz + sx * sy * sz,
        sx * cy * cz + cx * sy * sz,
        cx * sy * cz - sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
    ]
}

fn usd_tuple(values: &[f64]) -> Result<String, String> {
    let mut parts = Vec::with_capacity(values.len());
    for &value in values {
        parts.push(usd_number(value)?);
    }
    Ok(format!("({})", parts.join(", ")))
}

fn animated_attribute(
    declaration: &str,
    frames: &[UsdFrame],
    value_of: impl Fn(&UsdFrame) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    let first = frames
        .first()
        .ok_or_else(|| "USD camera needs at least one frame".to_string())?;
    let mut lines = vec![
        format!("    {declaration} = {}", value_of(first)?),
        format!("    {declaration}.timeSamples = {{"),
    ];
    for entry in frames {
        lines.push(format!("        {}: {},", entry.frame, value_of(entry)?));
    }
    lines.push("    }".to_string());
    Ok(lines)
}

/// One shot's camera as a USDA layer: a single animated UsdGeomCamera
/// sampled once per frame. Matches CozyClay's usd-camera.js output.
#[allow(clippy::too_many_arguments)]
pub fn serialize_usd_camera(
    start_frame: u32,
    end_frame: u32,
    fps: u32,
    vertical_aperture_mm: f64,
    horizontal_aperture_mm: f64,
    sensor_id: &str,
    frames: &[UsdFrame],
) -> Result<String, String> {
    if !vertical_aperture_mm.is_finite() {
        return Err("Camera vertical aperture must be finite".to_string());
    }
    let schema_length = |mm: f64| -> Result<String, String> { usd_number(mm / 100.0) };
    let mut lines: Vec<String> = vec![
        "#usda 1.0".to_string(),
        "(".to_string(),
        "    defaultPrim = \"Camera\"".to_string(),
        "    metersPerUnit = 1".to_string(),
        "    upAxis = \"Y\"".to_string(),
        format!("    timeCodesPerSecond = {}", usd_number(fps as f64)?),
        format!("    startTimeCode = {}", usd_number(start_frame as f64)?),
        format!("    endTimeCode = {}", usd_number(end_frame as f64)?),
        ")".to_string(),
        String::new(),
        "# UsdGeomCamera optical lengths are tenths of a stage unit. On this metre".to_string(),
        "# stage the schema values are millimetres / 100; cozyclay:*Mm records the".to_string(),
        "# authored millimetres explicitly.".to_string(),
        "def Camera \"Camera\"".to_string(),
        "{".to_string(),
    ];
    lines.extend(animated_attribute(
        "custom float cozyclay:focalLengthMm",
        frames,
        |e| usd_number(e.focal_mm),
    )?);
    lines.push(format!(
        "    custom float cozyclay:horizontalApertureMm = {}",
        usd_number(horizontal_aperture_mm)?
    ));
    lines.push(format!(
        "    custom string cozyclay:sensorId = {}",
        serde_json::to_string(sensor_id).map_err(|e| e.to_string())?
    ));
    lines.push(format!(
        "    custom float cozyclay:verticalApertureMm = {}",
        usd_number(vertical_aperture_mm)?
    ));
    lines.extend(animated_attribute("float focalLength", frames, |e| {
        schema_length(e.focal_mm)
    })?);
    lines.push(format!(
        "    float horizontalAperture = {}",
        schema_length(horizontal_aperture_mm)?
    ));
    lines.push("    token projection = \"perspective\"".to_string());
    lines.push(format!(
        "    float verticalAperture = {}",
        schema_length(vertical_aperture_mm)?
    ));
    lines.extend(animated_attribute("quatf xformOp:orient", frames, |e| {
        usd_tuple(&e.orient)
    })?);
    lines.extend(animated_attribute(
        "double3 xformOp:translate",
        frames,
        |e| usd_tuple(&e.position),
    )?);
    lines.push(
        "    uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:orient\"]"
            .to_string(),
    );
    lines.push("}".to_string());
    Ok(lines.join("\n") + "\n")
}

/// Camera state used by the screen-box and scene-fact samplers.
#[derive(Clone, Copy, Debug)]
pub struct ScreenCam {
    pub pos: V,
    pub right: V,
    pub up: V,
    pub forward: V,
    pub tan_v: f64,
    pub aspect: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Box2 {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

/// NDC box of world points in the camera picture, or None when a point is
/// behind the lens.
pub fn screen_box(cam: &ScreenCam, points: &[V]) -> Option<Box2> {
    if points.is_empty() {
        return None;
    }
    let mut b = Box2 {
        x_min: f64::INFINITY,
        x_max: f64::NEG_INFINITY,
        y_min: f64::INFINITY,
        y_max: f64::NEG_INFINITY,
    };
    for p in points {
        let d = *p - cam.pos;
        let depth = d.dot(cam.forward);
        if depth <= NEAR {
            return None;
        }
        let sx = d.dot(cam.right) / (depth * cam.tan_v * cam.aspect);
        let sy = d.dot(cam.up) / (depth * cam.tan_v);
        b.x_min = b.x_min.min(sx);
        b.x_max = b.x_max.max(sx);
        b.y_min = b.y_min.min(sy);
        b.y_max = b.y_max.max(sy);
    }
    Some(b)
}

pub struct SceneEntity {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    /// Points per sampled frame, aligned with `frames`.
    pub points: Vec<Option<Vec<V>>>,
}

pub struct SceneSpan {
    pub from_s: f64,
    pub to_s: f64,
    pub enters: Option<String>,
    pub leaves: Option<String>,
    pub from: &'static str,
    pub to: &'static str,
    pub size: &'static str,
    pub moving: bool,
    pub across: Option<&'static str>,
    pub depth: Option<&'static str>,
}

pub struct SceneEntry {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub peak: f64,
    pub spans: Vec<SceneSpan>,
}

struct Sample {
    share: f64,
    x: f64,
    raw_x: f64,
    raw_y: f64,
    distance: f64,
    centre: V,
}

fn sample_one(cam: &ScreenCam, points: &[V]) -> Option<Sample> {
    if points.is_empty() {
        return None;
    }
    let b = screen_box(cam, points)?;
    let x0 = b.x_min.clamp(-1.0, 1.0);
    let x1 = b.x_max.clamp(-1.0, 1.0);
    let y0 = b.y_min.clamp(-1.0, 1.0);
    let y1 = b.y_max.clamp(-1.0, 1.0);
    let share = if x1 > x0 && y1 > y0 {
        (y1 - y0) / 2.0
    } else {
        0.0
    };
    let mut centre = V::default();
    for p in points {
        centre = centre + *p;
    }
    centre = centre * (1.0 / points.len() as f64);
    let distance = (centre - cam.pos).len();
    Some(Sample {
        share,
        x: (x0 + x1) / 2.0,
        raw_x: (b.x_min + b.x_max) / 2.0,
        raw_y: (b.y_min + b.y_max) / 2.0,
        distance,
        centre,
    })
}

fn third(x: f64) -> &'static str {
    if x < -1.0 / 3.0 {
        "left"
    } else if x > 1.0 / 3.0 {
        "right"
    } else {
        "centre"
    }
}

fn size_word(share: f64) -> &'static str {
    if share >= 0.5 {
        "large"
    } else if share >= 0.2 {
        "mid-size"
    } else {
        "small"
    }
}

fn edge_of(sample: Option<&Sample>) -> Option<&'static str> {
    let s = sample?;
    if s.raw_x.abs() >= s.raw_y.abs() {
        Some(if s.raw_x < 0.0 { "left" } else { "right" })
    } else {
        Some(if s.raw_y < 0.0 { "bottom" } else { "top" })
    }
}

/// What each shot's picture holds: who and what is in frame, where in the
/// picture, how big, when it enters or leaves, and which way it moves.
pub fn shot_scene(
    frames: &[u32],
    cameras: &[Option<ScreenCam>],
    entities: &[SceneEntity],
    fps: f64,
    end_frame: u32,
) -> Vec<SceneEntry> {
    let mut seen: Vec<SceneEntry> = Vec::new();
    for entity in entities {
        let samples: Vec<Option<Sample>> = frames
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let cam = cameras.get(i).and_then(|c| *c)?;
                let pts = entity.points.get(i).and_then(|p| p.as_deref())?;
                sample_one(&cam, pts)
            })
            .collect();
        let mut in_frame: Vec<bool> = Vec::with_capacity(samples.len());
        for (index, sample) in samples.iter().enumerate() {
            let keep = match sample {
                Some(s) => {
                    s.share >= MIN_HEIGHT_SHARE
                        || (index > 0 && in_frame[index - 1] && s.share > 0.0)
                }
                None => false,
            };
            in_frame.push(keep);
        }
        if !in_frame.iter().any(|&b| b) {
            continue;
        }
        let mut spans: Vec<SceneSpan> = Vec::new();
        let mut i = 0usize;
        while i < frames.len() {
            if !in_frame[i] {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < frames.len() && in_frame[j + 1] {
                j += 1;
            }
            let first = samples[i].as_ref();
            let last = samples[j].as_ref();
            let (first, last) = match (first, last) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    i = j + 1;
                    continue;
                }
            };
            let travel = (last.centre.x - first.centre.x).hypot(last.centre.z - first.centre.z);
            let moving = travel >= MOVE_M;
            let ratio = if first.distance > 1e-6 {
                last.distance / first.distance
            } else {
                1.0
            };
            let from_s = round2(frames[i] as f64 / fps);
            let to_s = round2(
                (if j + 1 < frames.len() {
                    frames[j + 1]
                } else {
                    end_frame + 1
                }) as f64
                    / fps,
            );
            let enters = if i > 0 {
                Some(
                    edge_of(samples[i - 1].as_ref())
                        .unwrap_or("appears")
                        .to_string(),
                )
            } else {
                None
            };
            let leaves = if j + 1 < frames.len() {
                Some(
                    edge_of(samples[j + 1].as_ref())
                        .unwrap_or("disappears")
                        .to_string(),
                )
            } else {
                None
            };
            let from = third(first.x);
            let to = third(last.x);
            let peak_span = samples[i..=j]
                .iter()
                .filter_map(|s| s.as_ref().map(|x| x.share))
                .fold(0.0_f64, f64::max);
            let across = if moving && from != "centre" && to != "centre" && from != to {
                Some(if last.x > first.x {
                    "left-to-right"
                } else {
                    "right-to-left"
                })
            } else {
                None
            };
            let depth = if moving {
                if ratio <= TOWARD {
                    Some("toward")
                } else if ratio >= 1.0 / TOWARD {
                    Some("away")
                } else {
                    None
                }
            } else {
                None
            };
            spans.push(SceneSpan {
                from_s,
                to_s,
                enters,
                leaves,
                from,
                to,
                size: size_word(peak_span),
                moving,
                across,
                depth,
            });
            i = j + 1;
        }
        let peak = samples
            .iter()
            .filter_map(|s| s.as_ref().map(|x| x.share))
            .fold(0.0_f64, f64::max);
        seen.push(SceneEntry {
            id: entity.id.clone(),
            name: entity.name.clone(),
            kind: entity.kind,
            peak: round2(peak),
            spans,
        });
    }
    seen.sort_by(|a, b| {
        if a.kind == b.kind {
            b.peak
                .partial_cmp(&a.peak)
                .unwrap_or(std::cmp::Ordering::Equal)
        } else if a.kind == "character" {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    seen
}

fn where_phrase(third: &str) -> String {
    if third == "centre" {
        "in the centre of the frame".to_string()
    } else {
        format!("on the {third} of the frame")
    }
}

fn sentence(text: &str) -> String {
    let value = text.trim();
    if value.is_empty() {
        return String::new();
    }
    let mut chars = value.chars();
    let first = chars.next().unwrap_or(' ');
    let rest: String = chars.collect();
    format!("{}{}.", first.to_uppercase(), rest)
}

fn span_clause(name: &str, span: &SceneSpan, whole: bool) -> String {
    let mut verbs: Vec<String> = Vec::new();
    if let Some(enters) = &span.enters {
        if enters == "appears" {
            verbs.push(format!("appears at {} s", seconds_text(span.from_s)));
        } else {
            verbs.push(format!(
                "enters from the {enters} at {} s",
                seconds_text(span.from_s)
            ));
        }
    }
    if let Some(across) = span.across {
        verbs.push(format!(
            "moves across the frame from {}",
            if across == "left-to-right" {
                "left to right"
            } else {
                "right to left"
            }
        ));
    } else if span.moving && span.from != span.to {
        verbs.push(format!(
            "moves from the {} to the {} of the frame",
            span.from, span.to
        ));
    } else if span.enters.is_none() {
        let mut s = format!("is {}", where_phrase(span.from));
        if whole && !span.moving {
            s.push_str(&format!(", {} in frame, for the whole shot", span.size));
        }
        verbs.push(s);
    }
    if let Some(depth) = span.depth {
        verbs.push(
            if depth == "toward" {
                "comes toward the camera"
            } else {
                "moves away from the camera"
            }
            .to_string(),
        );
    }
    if let Some(leaves) = &span.leaves {
        if leaves == "disappears" {
            verbs.push(format!("is gone at {} s", seconds_text(span.to_s)));
        } else {
            verbs.push(format!(
                "leaves on the {leaves} at {} s",
                seconds_text(span.to_s)
            ));
        }
    }
    let body = if verbs.len() > 1 {
        let last = verbs.pop().unwrap_or_default();
        format!("{} and {last}", verbs.join(", "))
    } else {
        verbs.first().cloned().unwrap_or_default()
    };
    format!("{name} {body}")
}

/// The shot's picture in sentences: every character and every moving or
/// entering thing gets its own sentence; things that only stand there are
/// listed once at the end.
pub fn shot_scene_text(scene: &[SceneEntry]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut still: Vec<String> = Vec::new();
    for entry in scene {
        let whole = entry.spans.len() == 1
            && entry.spans[0].enters.is_none()
            && entry.spans[0].leaves.is_none();
        if entry.kind == "object" && whole && !entry.spans[0].moving {
            still.push(entry.name.clone());
            continue;
        }
        for span in &entry.spans {
            lines.push(sentence(&span_clause(&entry.name, span, whole)));
        }
    }
    let mut named: Vec<String> = Vec::new();
    for name in still {
        if !named.contains(&name) {
            named.push(name);
        }
    }
    if !named.is_empty() {
        lines.push(format!("Also in frame: {}.", named.join(", ")));
    }
    lines.join(" ")
}

/// Seconds as a reader writes them: one decimal, no trailing zero.
pub fn seconds_text(value: f64) -> String {
    let r = (value * 10.0).round() / 10.0;
    format!("{r}")
}

pub struct PromptShot {
    pub index: usize,
    pub start_s: f64,
    pub end_s: f64,
    pub focal_mm: Option<f64>,
    pub camera: String,
    pub moving: bool,
    pub action: String,
    pub in_frame_text: String,
}

fn shot_line(shot: &PromptShot, first: bool) -> String {
    let lens = match shot.focal_mm {
        Some(mm) => format!(", {}mm", mm.round() as i64),
        None => String::new(),
    };
    let span = format!(
        " ({}-{} s)",
        seconds_text(shot.start_s),
        seconds_text(shot.end_s)
    );
    let head = if first {
        format!("Shot {}{}{}", shot.index, span, lens)
    } else {
        format!("Cut to shot {}{}{}", shot.index, span, lens)
    };
    let camera = if shot.moving {
        format!("one continuous move: {}", shot.camera)
    } else {
        shot.camera.clone()
    };
    [
        format!("{head}, {camera}."),
        sentence(&shot.action),
        shot.in_frame_text.clone(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// The prompt that goes with the AI video reference, built from facts the
/// engine owns: cuts, camera moves, lens, cast, setting and in-frame facts.
pub fn build_ai_reference_prompt(cast: &[String], setting: &str, shots: &[PromptShot]) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let cast: Vec<&String> = cast.iter().filter(|n| !n.trim().is_empty()).collect();
    if !cast.is_empty() {
        let roles = cast
            .iter()
            .enumerate()
            .map(|(i, n)| format!("@img{} is {}.", i + 1, n.trim()))
            .collect::<Vec<_>>()
            .join(" ");
        blocks.push(format!(
            "{roles} Use these images only for faces and clothes, not their poses or backgrounds."
        ));
    }
    blocks.push("@vid1 is a badly compressed low-resolution copy of the film. Its square pixel blocks and blur are compression damage, not part of the scene. Recover the original film behind it: same camera moves, same cuts, same timing, and the same actions of the people and vehicles. The damage also wiped out most of the place around them, so the buildings, walls and objects in the copy are only rough placeholders; fill the place in fully as a real, lived-in location.".to_string());
    let moving = shots.iter().any(|s| s.moving);
    let count = shots.len();
    let shape = if count > 1 {
        format!(
            "The film has {count} shots{}.",
            if moving {
                ", and the camera keeps moving inside each one"
            } else {
                ""
            }
        )
    } else if moving {
        "The film is one shot, and the camera keeps moving.".to_string()
    } else {
        String::new()
    };
    let place = [sentence(setting), shape]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !place.is_empty() {
        blocks.push(place);
    }
    if !shots.is_empty() {
        blocks.push(
            shots
                .iter()
                .enumerate()
                .map(|(i, s)| shot_line(s, i == 0))
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    blocks.push(
        "Real live-action footage shot on 35mm film, natural light, visible film grain. No on-screen text."
            .to_string(),
    );
    blocks.join("\n\n")
}

/// A camera framing for the move classifier.
#[derive(Clone, Copy, Debug)]
pub struct Framing {
    pub pos: V,
    pub yaw: f64,
    pub pitch: f64,
    pub fov_deg: f64,
}

pub struct ShotGeom {
    pub size_label: &'static str,
    pub level_label: &'static str,
    pub level_phrase: &'static str,
    pub view_short: String,
    pub view_phrase: String,
    pub focal_mm: i64,
    pub exact_focal_mm: f64,
    pub distance: f64,
    pub screen_fraction: f64,
}

pub struct MoveClass {
    pub id: &'static str,
    pub label: &'static str,
    pub phrase: String,
    pub tempo: &'static str,
}

pub fn used_sensor_height_mm(aspect: f64) -> f64 {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        DEFAULT_ASPECT
    };
    SENSOR_HEIGHT_MM.min(SENSOR_WIDTH_MM / aspect)
}

pub fn fov_to_focal_mm(fov_rad: f64, aspect: f64) -> f64 {
    used_sensor_height_mm(aspect) / (2.0 * (fov_rad / 2.0).tan())
}

pub fn focal_mm_to_fov(mm: f64, aspect: f64) -> f64 {
    2.0 * (used_sensor_height_mm(aspect) / (2.0 * mm)).atan()
}

pub fn nearest_prime(fov_rad: f64, aspect: f64) -> i64 {
    let exact = fov_to_focal_mm(fov_rad, aspect);
    PRIME_SET
        .iter()
        .copied()
        .min_by(|a, b| {
            (*a as f64 - exact)
                .abs()
                .partial_cmp(&(*b as f64 - exact).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(35)
}

fn forward(yaw: f64, pitch: f64) -> V {
    let cp = pitch.cos();
    v(-yaw.sin() * cp, pitch.sin(), -yaw.cos() * cp)
}

fn shortest_arc(a: f64, b: f64) -> f64 {
    let two_pi = PI * 2.0;
    let mut delta = (b - a) % two_pi;
    if delta > PI {
        delta -= two_pi;
    }
    if delta <= -PI {
        delta += two_pi;
    }
    delta
}

/// Derive film vocabulary from raw scene geometry (shot.js deriveShot).
#[allow(clippy::too_many_arguments)]
pub fn derive_shot(
    camera_pos: V,
    subject_x: f64,
    subject_z: f64,
    subject_rot_deg: f64,
    fov_rad: f64,
    height: f64,
    aspect: f64,
) -> ShotGeom {
    let dx = camera_pos.x - subject_x;
    let dz = camera_pos.z - subject_z;
    let dy = camera_pos.y - FRAMING_PIVOT_Y;
    let horizontal = dx.hypot(dz);
    let distance = horizontal.hypot(dy).max(1e-6);
    let screen_fraction = height / (2.0 * distance * (fov_rad / 2.0).tan());
    let size_table: [(f64, &'static str); 7] = [
        (2.8, "extreme close-up"),
        (1.6, "close-up"),
        (1.15, "medium close-up"),
        (0.8, "medium shot"),
        (0.52, "medium-wide shot"),
        (0.3, "wide shot"),
        (0.0, "extreme wide shot"),
    ];
    let size_label = size_table
        .iter()
        .find(|(t, _)| screen_fraction >= *t)
        .map(|(_, l)| *l)
        .unwrap_or("extreme wide shot");
    let level_table: [(f64, &'static str, &'static str); 7] = [
        (
            2.5,
            "overhead",
            "a directly overhead bird's-eye view looking down at the subject",
        ),
        (
            1.8,
            "high angle",
            "a high angle looking down at the subject",
        ),
        (1.5, "eye level", "eye level"),
        (1.25, "chest level", "chest level"),
        (0.95, "hip level", "a low hip-level angle"),
        (
            0.45,
            "knee level",
            "a low knee-level angle looking up at the subject",
        ),
        (
            f64::NEG_INFINITY,
            "ground level",
            "a dramatic ground-level angle looking up at the subject",
        ),
    ];
    let (level_label, level_phrase) = level_table
        .iter()
        .find(|(t, _, _)| camera_pos.y >= *t)
        .map(|(_, l, p)| (*l, *p))
        .unwrap_or((
            "ground level",
            "a dramatic ground-level angle looking up at the subject",
        ));
    let facing_rad = subject_rot_deg * PI / 180.0;
    let facing = (facing_rad.sin(), facing_rad.cos());
    let to_camera = (dx / horizontal.max(1e-6), dz / horizontal.max(1e-6));
    let alignment = facing.0 * to_camera.0 + facing.1 * to_camera.1;
    let side = if facing.0 * to_camera.1 - facing.1 * to_camera.0 >= 0.0 {
        "right"
    } else {
        "left"
    };
    let initial = if side == "right" { "R" } else { "L" };
    let (view_short, view_phrase) = if alignment > 0.85 {
        (
            "front".to_string(),
            "seen from the front, the face toward the camera".to_string(),
        )
    } else if alignment < -0.85 {
        (
            "back".to_string(),
            "seen from directly behind, the back of the head toward the camera".to_string(),
        )
    } else if alignment > 0.34 {
        (
            format!("front ¾ {initial}"),
            format!("a three-quarter front view from the {side}"),
        )
    } else if alignment < -0.34 {
        (
            format!("rear ¾ {initial}"),
            format!("a three-quarter rear view from the {side}"),
        )
    } else {
        (
            format!("{side} profile"),
            format!("a {side}-side profile view"),
        )
    };
    ShotGeom {
        size_label,
        level_label,
        level_phrase,
        view_short,
        view_phrase,
        focal_mm: nearest_prime(fov_rad, aspect),
        exact_focal_mm: fov_to_focal_mm(fov_rad, aspect),
        distance,
        screen_fraction,
    }
}

fn decompose(f: &Framing, anchor_x: f64, anchor_z: f64, aspect: f64) -> (f64, f64, f64, V, f64) {
    let dx = f.pos.x - anchor_x;
    let dz = f.pos.z - anchor_z;
    let r = dx.hypot(dz).max(1e-6);
    let azimuth = dx.atan2(dz);
    let range = r.hypot(f.pos.y - FRAMING_PIVOT_Y).max(1e-6);
    let dir = forward(f.yaw, f.pitch);
    let aim = f.pos + dir * range;
    let focal_mm = fov_to_focal_mm(f.fov_deg * PI / 180.0, aspect);
    (r, azimuth, f.pos.y, aim, focal_mm)
}

/// Name the camera move from the geometry (camera-move.js classifyMove).
#[allow(clippy::too_many_arguments)]
pub fn classify_move(
    a: &Framing,
    b: &Framing,
    subject_x: f64,
    subject_z: f64,
    subject_rot_deg: f64,
    duration_s: f64,
    height: f64,
    aspect: f64,
) -> MoveClass {
    const STILL_POS_M: f64 = 0.12;
    const STILL_ANGLE_DEG: f64 = 6.0;
    const DOLLY_M: f64 = 0.3;
    const CRANE_M: f64 = 0.4;
    const ORBIT_DEG: f64 = 20.0;
    const ZOOM_MM: f64 = 10.0;
    const VERTIGO_MM: f64 = 8.0;
    const VERTIGO_SIZE_DRIFT: f64 = 0.15;
    let deg = 180.0 / PI;
    let (ar, aaz, ah, _, afocal) = decompose(a, subject_x, subject_z, aspect);
    let (br, b_az, bh, _, bfocal) = decompose(b, subject_x, subject_z, aspect);
    let shot_a = derive_shot(
        a.pos,
        subject_x,
        subject_z,
        subject_rot_deg,
        a.fov_deg * PI / 180.0,
        height,
        aspect,
    );
    let shot_b = derive_shot(
        b.pos,
        subject_x,
        subject_z,
        subject_rot_deg,
        b.fov_deg * PI / 180.0,
        height,
        aspect,
    );
    let dr = br - ar;
    let d_az_deg = shortest_arc(aaz, b_az) * deg;
    let dh = bh - ah;
    let d_focal = bfocal - afocal;
    let d_focal_24mm = d_focal * 24.0 / used_sensor_height_mm(aspect);
    let d_yaw_deg = shortest_arc(a.yaw, b.yaw) * deg;
    let d_pitch_deg = (b.pitch - a.pitch) * deg;
    let pos_delta = (b.pos - a.pos).len();
    let size_drift =
        (shot_b.screen_fraction - shot_a.screen_fraction).abs() / shot_a.screen_fraction.max(1e-6);
    let travel = dr
        .abs()
        .hypot((d_az_deg.abs() / deg) * ((ar + br) / 2.0))
        .hypot(dh.abs());
    let speed = travel / duration_s.max(0.1);
    let tempo = if travel < STILL_POS_M {
        ""
    } else if speed < 0.35 {
        "slow "
    } else if speed > 1.4 {
        "fast "
    } else {
        ""
    };
    let still = pos_delta < STILL_POS_M;
    let sizes = format!("from a {} to a {}", shot_a.size_label, shot_b.size_label);
    let (id, label, phrase): (&'static str, &'static str, String) = if still
        && d_yaw_deg.abs() < STILL_ANGLE_DEG
        && d_pitch_deg.abs() < STILL_ANGLE_DEG
        && d_focal_24mm.abs() < ZOOM_MM
    {
        (
            "static",
            "Static / locked-off",
            "static, locked-off shot".to_string(),
        )
    } else if still && d_focal_24mm.abs() >= ZOOM_MM {
        if d_focal > 0.0 {
            (
                "zoom-in",
                "Zoom in",
                format!("a {tempo}zoom in, tightening {sizes}"),
            )
        } else {
            (
                "zoom-out",
                "Zoom out",
                format!("a {tempo}zoom out, widening {sizes}"),
            )
        }
    } else if still {
        if d_yaw_deg.abs() >= d_pitch_deg.abs() {
            if d_yaw_deg > 0.0 {
                ("pan-left", "Pan left", format!("a {tempo}pan to the left"))
            } else {
                (
                    "pan-right",
                    "Pan right",
                    format!("a {tempo}pan to the right"),
                )
            }
        } else if d_pitch_deg > 0.0 {
            ("tilt-up", "Tilt up", format!("a {tempo}tilt up"))
        } else {
            ("tilt-down", "Tilt down", format!("a {tempo}tilt down"))
        }
    } else if dr.abs() >= DOLLY_M
        && d_focal_24mm.abs() >= VERTIGO_MM
        && d_focal.signum() == dr.signum()
        && size_drift <= VERTIGO_SIZE_DRIFT
    {
        (
            "dolly-zoom",
            "Dolly-zoom (vertigo)",
            format!(
                "a dolly-zoom (vertigo effect), the camera {} while the lens compensates to hold the subject's size, the background {}",
                if dr < 0.0 {
                    "pushing in"
                } else {
                    "pulling back"
                },
                if dr < 0.0 {
                    "stretching away"
                } else {
                    "compressing in"
                }
            ),
        )
    } else if d_az_deg.abs() >= ORBIT_DEG {
        let radial = if dr <= -DOLLY_M {
            ", closing in as it circles"
        } else if dr >= DOLLY_M {
            ", drifting wider as it circles"
        } else {
            ""
        };
        (
            "orbit",
            "Orbit / arc",
            format!(
                "a {tempo}orbit around the subject, arcing {} degrees{radial}",
                d_az_deg.abs().round() as i64
            ),
        )
    } else if dh.abs() >= CRANE_M && dh.abs() >= dr.abs() * 0.8 {
        if dh > 0.0 {
            (
                "crane-up",
                "Crane up",
                format!(
                    "a {tempo}crane up, the camera rising from {} to {}",
                    shot_a.level_label, shot_b.level_label
                ),
            )
        } else {
            (
                "crane-down",
                "Crane down",
                format!(
                    "a {tempo}crane down, the camera sinking from {} to {}",
                    shot_a.level_label, shot_b.level_label
                ),
            )
        }
    } else if dr <= -DOLLY_M {
        let crane = if dh.abs() >= CRANE_M {
            format!(
                ", craning {} as it moves",
                if dh > 0.0 { "up" } else { "down" }
            )
        } else {
            String::new()
        };
        (
            "push-in",
            "Push-in (dolly in)",
            format!("a {tempo}push-in (dolly in) {sizes}{crane}"),
        )
    } else if dr >= DOLLY_M {
        let crane = if dh.abs() >= CRANE_M {
            format!(
                ", craning {} as it moves",
                if dh > 0.0 { "up" } else { "down" }
            )
        } else {
            String::new()
        };
        (
            "pull-out",
            "Pull-out (dolly out)",
            format!("a {tempo}pull-out (dolly out) {sizes}{crane}"),
        )
    } else {
        (
            "tracking",
            "Tracking / follow",
            format!("a {tempo}tracking move"),
        )
    };
    MoveClass {
        id,
        label,
        phrase,
        tempo: tempo.trim(),
    }
}

/// Generation phrase for a classified segment list: each segment's proven
/// phrase, chained in time order.
pub fn move_sequence_phrase(phrases: &[String]) -> String {
    phrases.join(", then ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurmove_ref_size_is_1280_wide_even_height() {
        assert_eq!(blurmove_ref_size(1920, 1080), (1280, 720));
        assert_eq!(blurmove_ref_size(1080, 1920), (1280, 2276));
        assert_eq!(blurmove_ref_size(0, 0), (1280, 720));
    }

    #[test]
    fn depth_ramps_round_trip() {
        for curve in ["linear", "inverse", "log", "ratio"] {
            for d in [0.1, 0.5, 2.0, 10.0, 40.0] {
                let g = depth_grey(d, 0.1, 40.0, curve);
                assert!((0.0..=1.0).contains(&g), "{curve} {d} {g}");
            }
        }
        assert_eq!(depth_grey(0.1, 0.1, 40.0, "linear"), 1.0);
        assert_eq!(depth_grey(40.0, 0.1, 40.0, "linear"), 0.0);
        assert_eq!(depth_grey_byte(0.1, 0.1, 40.0, "linear"), 255);
        assert_eq!(depth_grey_byte(40.0, 0.1, 40.0, "linear"), 0);
        let b = depth_grey_byte(5.0, 0.1, 40.0, "log");
        let d = grey_distance(b as f64, 0.1, 40.0, "log");
        assert!((d - 5.0).abs() < 0.3, "{d}");
        let b = depth_grey_byte(5.0, 0.1, 40.0, "inverse");
        let d = grey_distance(b as f64, 0.1, 40.0, "inverse");
        assert!((d - 5.0).abs() < 0.3, "{d}");
    }

    #[test]
    fn remap_depth_frame_keeps_near_white_and_far_black() {
        let mut buf = vec![255u8, 255, 255, 255, 0, 0, 0, 255];
        remap_depth_frame(&mut buf, 4, 3.0, 0.1, 40.0, "linear");
        assert_eq!(buf[0], 255);
        assert_eq!(buf[4], 0);
        assert_eq!(buf[3], 255);
    }

    #[test]
    fn export_names_are_sanitized_and_collide() {
        assert_eq!(sanitize_export_name("a/b:c?.mp4"), "b-c-.mp4");
        assert_eq!(sanitize_export_name("  ..hidden.. "), "hidden");
        assert_eq!(sanitize_export_name(""), "cozyclay-export");
        assert_eq!(collision_name("take.mp4", 2), "take (2).mp4");
        assert_eq!(collision_name("noext", 1), "noext (1)");
    }

    #[test]
    fn aspect_presets_match_cozyclay() {
        assert_eq!(aspect_preset("16:9"), Some((1920, 1080)));
        assert_eq!(aspect_preset("2.39:1"), Some((2390, 1000)));
        assert_eq!(aspect_preset("fal 480P"), Some((1664, 960)));
        let (label, video, depth, ai) = export_frame_sizes("16:9");
        assert_eq!(label, "16:9");
        assert_eq!(video, (1920, 1080));
        assert_eq!(depth, (1920, 1080));
        assert_eq!(ai, (1280, 720));
        assert_eq!(export_frame_sizes("nope").1, (1920, 1080));
    }

    #[test]
    fn keyframe_pack_names_and_readme() {
        assert_eq!(
            keyframe_pack_name(2, "Wide Shot!"),
            "cozyclay-shot-2-wide-shot.zip"
        );
        assert_eq!(keyframe_pack_folder(2, "Wide Shot!"), "2-wide-shot");
        assert_eq!(keyframe_pack_name(1, ""), "cozyclay-shot-1-shot.zip");
        let r = keyframe_pack_readme(1, "Wide", 24, 0, 47, true, false, "mp4");
        assert!(r.contains("CozyClay keyframe pack - shot 1: Wide"));
        assert!(r.contains("Frame range 0-47 at 24 fps."));
        assert!(r.contains("last.png: motion endpoint reference"));
        assert!(r.contains("clip.mp4: not included"));
    }

    #[test]
    fn usd_camera_matches_snapshot_shape() {
        let frames = vec![UsdFrame {
            frame: 0,
            position: [1.0, 1.5, 2.0],
            focal_mm: 35.0,
            orient: orient_quaternion(0.0, 0.0, 0.0),
        }];
        let usd = serialize_usd_camera(0, 0, 24, 20.25, 36.0, "fullFrame", &frames).unwrap();
        assert!(usd.starts_with("#usda 1.0\n(\n    defaultPrim = \"Camera\""));
        assert!(usd.contains("timeCodesPerSecond = 24"));
        assert!(usd.contains("custom float cozyclay:focalLengthMm = 35"));
        assert!(usd.contains("float focalLength = 0.35"));
        assert!(usd.contains("custom string cozyclay:sensorId = \"fullFrame\""));
        assert!(usd.contains("0: (1, 1.5, 2),"));
        assert!(usd.contains("0: (1, 0, 0, 0),"));
        assert!(usd.ends_with("}\n"));
        assert_eq!(usd_number(1.0).unwrap(), "1");
        assert_eq!(usd_number(-0.0).unwrap(), "0");
        assert_eq!(usd_number(20.25).unwrap(), "20.25");
    }

    #[test]
    fn screen_box_and_scene_facts() {
        let cam = ScreenCam {
            pos: v(0.0, 1.5, 5.0),
            right: v(1.0, 0.0, 0.0),
            up: v(0.0, 1.0, 0.0),
            forward: v(0.0, 0.0, -1.0),
            tan_v: 0.5,
            aspect: 16.0 / 9.0,
        };
        let b = screen_box(&cam, &[v(0.0, 1.5, 0.0)]).unwrap();
        assert!(b.x_min.abs() < 1e-9 && b.y_min.abs() < 1e-9);
        let frames = [0u32, 24];
        let cams = [Some(cam), Some(cam)];
        let entity = SceneEntity {
            id: "group-4".to_string(),
            name: "Lead".to_string(),
            kind: "character",
            points: vec![
                Some(vec![v(-0.5, 1.0, 0.0), v(0.5, 2.0, 0.0)]),
                Some(vec![v(-0.5, 1.0, 0.0), v(0.5, 2.0, 0.0)]),
            ],
        };
        let scene = shot_scene(&frames, &cams, &[entity], 24.0, 24);
        assert_eq!(scene.len(), 1);
        assert_eq!(scene[0].spans.len(), 1);
        let text = shot_scene_text(&scene);
        assert!(
            text.contains("Lead is in the centre of the frame"),
            "{text}"
        );
    }

    #[test]
    fn camera_move_vocabulary() {
        let a = Framing {
            pos: v(0.0, 1.5, 5.0),
            yaw: 0.0,
            pitch: 0.0,
            fov_deg: 45.0,
        };
        let b = Framing {
            pos: v(0.0, 1.5, 2.0),
            yaw: 0.0,
            pitch: 0.0,
            fov_deg: 45.0,
        };
        let m = classify_move(&a, &b, 0.0, 0.0, 0.0, 2.0, 1.8, 16.0 / 9.0);
        assert_eq!(m.id, "push-in");
        assert!(m.phrase.contains("push-in"));
        let still = classify_move(&a, &a, 0.0, 0.0, 0.0, 2.0, 1.8, 16.0 / 9.0);
        assert_eq!(still.id, "static");
        assert_eq!(still.phrase, "static, locked-off shot");
        let geom = derive_shot(a.pos, 0.0, 0.0, 0.0, 45.0 * PI / 180.0, 1.8, 16.0 / 9.0);
        assert_eq!(geom.level_label, "eye level");
        assert_eq!(geom.view_short, "front");
    }

    #[test]
    fn workspace_names_and_frame_ranges() {
        let used = ["take.mp4".to_string(), "take (1).mp4".to_string()];
        let name = free_export_name("take.mp4", |c| used.iter().any(|u| u == c));
        assert_eq!(name, "take (2).mp4");
        assert_eq!(free_export_name("a/b:c.mp4", |_| false), "b-c.mp4");
        assert_eq!(normalize_frame_range(0.0, 47.0).unwrap(), (0, 47, 48));
        assert_eq!(normalize_frame_range(2.4, 2.4).unwrap(), (2, 2, 1));
        assert!(normalize_frame_range(-1.0, 3.0).is_err());
        assert!(normalize_frame_range(5.0, 3.0).is_err());
    }

    #[test]
    fn startup_defaults_and_sensor_tables() {
        assert_eq!(camera_preset("medium").unwrap().distance, 2.6);
        assert!(camera_preset("nope").is_none());
        assert_eq!(default_character_colour("x-bot-tpose", 0), None);
        assert_eq!(default_character_colour("x-bot-tpose", 1), Some("#8fa8c2"));
        assert_eq!(default_character_tint("x-bot-tpose", 0), "#ffffff");
        assert_eq!(default_character_tint("y-bot-tpose", 0), "#ffffff");
        let (target, pos) = editor_frame_for_subject(1.0, 2.0, 1.0);
        assert_eq!(target, [1.0, 1.05, 2.0]);
        assert!((pos[1] - 2.24).abs() < 1e-9);
        assert_eq!(sensor_format("fullFrame").width_mm, 36.0);
        assert_eq!(sensor_format("nope").id, "fullFrame");
        assert!((shot_aspect_ratio("9:16") - 0.5625).abs() < 1e-9);
        assert_eq!(TIMELINE_FRAME_FPS, 24);
        assert_eq!(SCENES_VERSION, 5);
        assert_eq!(CHARACTER_MODEL_IDS[1], "x-bot-tpose");
        assert_eq!(POSTURES[1], "sit");
        assert!((used_sensor_height_mm(16.0 / 9.0) - 20.25).abs() < 1e-9);
        let f = fov_to_focal_mm(45.0 * PI / 180.0, 16.0 / 9.0);
        let back = focal_mm_to_fov(f, 16.0 / 9.0);
        assert!((back - 45.0 * PI / 180.0).abs() < 1e-9);
        assert_eq!(nearest_prime(45.0 * PI / 180.0, 16.0 / 9.0), 24);
    }

    #[test]
    fn export_framing_samples_and_spans() {
        let frames = export_sample_frames(0, 47, 24);
        assert_eq!(frames.len(), 24);
        assert_eq!(frames[0], 0);
        assert_eq!(*frames.last().unwrap(), 47);
        assert_eq!(export_sample_frames(5, 5, 24), vec![5]);
        let spans = sample_spans(&[0, 1, 2, 3, 4], &[false, true, true, false, true]);
        assert_eq!(spans, vec![[1, 2], [4, 4]]);
        let cam = ScreenCam {
            pos: v(0.0, 1.5, 5.0),
            right: v(1.0, 0.0, 0.0),
            up: v(0.0, 1.0, 0.0),
            forward: v(0.0, 0.0, -1.0),
            tan_v: 0.5,
            aspect: 16.0 / 9.0,
        };
        let pts = vec![v(-0.5, 1.0, 0.0), v(0.5, 2.0, 0.0)];
        let l = landing(&pts, &cam);
        assert!(!l.behind);
        assert!(l.fraction.unwrap() > 0.0);
        let ef = export_framing(
            &[0, 24],
            &[Some(cam), Some(cam)],
            &[Some(pts.clone()), Some(pts)],
        );
        assert_eq!(ef.sampled_frames, vec![0, 24]);
        assert!(ef.in_frame.is_some());
        let behind = landing(&[v(0.0, 1.5, 10.0)], &cam);
        assert!(behind.behind && behind.cut);
    }

    #[test]
    fn prompt_has_roles_cuts_and_in_frame_text() {
        let shots = vec![
            PromptShot {
                index: 1,
                start_s: 0.0,
                end_s: 2.0,
                focal_mm: Some(34.0),
                camera: "static, locked-off shot".to_string(),
                moving: false,
                action: String::new(),
                in_frame_text: "Lead is in the centre of the frame.".to_string(),
            },
            PromptShot {
                index: 2,
                start_s: 2.0,
                end_s: 4.0,
                focal_mm: Some(41.0),
                camera: "a slow push-in (dolly in)".to_string(),
                moving: true,
                action: "walks across the square".to_string(),
                in_frame_text: String::new(),
            },
        ];
        let p = build_ai_reference_prompt(&["Marco".to_string()], "A town square.", &shots);
        assert!(p.contains("@img1 is Marco."));
        assert!(p.contains("@vid1 is a badly compressed"));
        assert!(p.contains("Shot 1 (0-2 s), 34mm"));
        assert!(p.contains("Cut to shot 2 (2-4 s), 41mm"));
        assert!(p.contains("one continuous move: a slow push-in"));
        assert!(p.contains("Walks across the square."));
    }
}
