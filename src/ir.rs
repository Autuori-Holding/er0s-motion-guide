//! Versioned intermediate representation (IR) between video analysis and
//! generated Rust film templates. The IR is a plain JSON file a human or an
//! agent can edit; templates are regenerated from it without re-analyzing.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IrDoc {
    pub version: u32,
    pub source: String,
    pub stem: String,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub duration_s: f64,
    pub palette_global: Vec<String>,
    pub shots: Vec<IrShot>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IrShot {
    pub index: usize,
    pub start_s: f64,
    pub end_s: f64,
    pub frames: u32,
    pub palette: Vec<String>,
    pub motion_label: String,
    pub camera: IrCamera,
    pub subjects: Vec<IrSubject>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IrCamera {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub look_from: [f64; 3],
    pub look_to: [f64; 3],
    pub focal_mm: f64,
    pub focal_mm_end: f64,
    pub ease: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IrSubject {
    pub centre: [f64; 3],
    pub size: [f64; 3],
    pub depth_m: f64,
    pub conf: f64,
}

fn camera_for_label(label: &str) -> IrCamera {
    let (from, to, look_from, look_to) = match label {
        "camera pans right" => (
            [0.0, 2.8, 9.0],
            [0.0, 2.8, 9.0],
            [-2.5, 1.0, 0.0],
            [2.5, 1.0, 0.0],
        ),
        "camera pans left" => (
            [0.0, 2.8, 9.0],
            [0.0, 2.8, 9.0],
            [2.5, 1.0, 0.0],
            [-2.5, 1.0, 0.0],
        ),
        "camera tilts up" => (
            [0.0, 2.8, 9.0],
            [0.0, 2.8, 9.0],
            [0.0, 2.2, 0.0],
            [0.0, 0.4, 0.0],
        ),
        "camera tilts down" => (
            [0.0, 2.8, 9.0],
            [0.0, 2.8, 9.0],
            [0.0, 0.4, 0.0],
            [0.0, 2.2, 0.0],
        ),
        "subject motion, camera locked" => (
            [0.0, 2.8, 9.0],
            [0.0, 2.4, 7.2],
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ),
        _ => (
            [0.0, 2.8, 9.0],
            [0.0, 2.8, 9.0],
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ),
    };
    IrCamera {
        from,
        to,
        look_from,
        look_to,
        focal_mm: 35.0,
        focal_mm_end: 35.0,
        ease: "smooth".to_string(),
    }
}

pub fn ir_from_report(stem: &str, source: &str, report: &crate::IngestReport) -> IrDoc {
    let palette_global = report
        .shots
        .first()
        .map(|s| s.palette.clone())
        .unwrap_or_else(|| vec!["#557282".to_string()]);
    let shots = report
        .shots
        .iter()
        .map(|s| IrShot {
            index: s.index,
            start_s: s.start_s,
            end_s: s.end_s,
            frames: s.frames,
            palette: s.palette.clone(),
            motion_label: s.motion_label.clone(),
            camera: camera_for_label(&s.motion_label),
            subjects: s
                .subjects
                .iter()
                .map(|sub| IrSubject {
                    centre: sub.centre,
                    size: sub.size,
                    depth_m: sub.depth_m,
                    conf: sub.conf,
                })
                .collect(),
        })
        .collect();
    IrDoc {
        version: 1,
        source: source.to_string(),
        stem: stem.to_string(),
        fps: report.fps,
        width: report.width,
        height: report.height,
        duration_s: report.duration_s,
        palette_global,
        shots,
    }
}

fn fmt3(v: [f64; 3]) -> String {
    format!("v({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

/// Generate a reusable Rust film template from the IR. Palette and shot
/// lengths are constants at the top; camera keys and subject proxies are
/// literal per-shot code so a human can tune them in place.
pub fn template_from_ir(ir: &IrDoc) -> String {
    let mut palette: Vec<String> = ir.palette_global.clone();
    while palette.len() < 2 {
        let last = palette
            .last()
            .cloned()
            .unwrap_or_else(|| "#557282".to_string());
        palette.push(last);
    }
    palette.truncate(6);
    let pal_const = palette
        .iter()
        .map(|c| format!("0x{}", c.trim_start_matches('#')))
        .collect::<Vec<_>>()
        .join(", ");
    let frames_const = ir
        .shots
        .iter()
        .map(|s| s.frames.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let mut header = String::new();
    header += &format!(
        "// Template generated from IR v{} (source \"{}\").\n",
        ir.version, ir.source
    );
    header += &format!(
        "// {}x{}, {:.2} fps, {} shots. Tune PALETTE, SHOT_FRAMES and per-shot cameras to taste.\n",
        ir.width,
        ir.height,
        ir.fps,
        ir.shots.len()
    );
    for s in &ir.shots {
        header += &format!(
            "// Shot {}: {:.2}-{:.2} s, {} — palette {}\n",
            s.index,
            s.start_s,
            s.end_s,
            s.motion_label,
            s.palette.join(" ")
        );
    }
    let mut arms = String::new();
    for (si, s) in ir.shots.iter().enumerate() {
        let cam = &s.camera;
        let ease_expr = if cam.ease == "smooth" {
            "smooth(0.0, 1.0, t.u)"
        } else {
            "t.u"
        };
        let lens_expr = if (cam.focal_mm_end - cam.focal_mm).abs() < 1e-9 {
            format!("{:.3}", cam.focal_mm)
        } else {
            format!(
                "{:.3} + ({:.3} - {:.3}) * e",
                cam.focal_mm, cam.focal_mm_end, cam.focal_mm
            )
        };
        arms += &format!(
            "        {} => {{\n            let e = {ease_expr};\n            s.camera({}.lerp({}, e), {}.lerp({}, e), {lens_expr});\n",
            si,
            fmt3(cam.from),
            fmt3(cam.to),
            fmt3(cam.look_from),
            fmt3(cam.look_to)
        );
        if !s.subjects.is_empty() {
            arms += "            s.group = LEAD;\n";
        }
        for (k, sub) in s.subjects.iter().enumerate() {
            let (cx, cy, cz) = (sub.centre[0], sub.centre[1], sub.centre[2]);
            let (w, h, d) = (sub.size[0], sub.size[1], sub.size[2]);
            let body_h = h * 0.62;
            let body_cy = cy - h * 0.19;
            let head_h = h * 0.26;
            let head_cy = cy + h * 0.37;
            arms += &format!(
                "            s.cuboid(Frame::default(), v({cx:.3}, {body_cy:.3}, {cz:.3}), v({:.3}, {body_h:.3}, {:.3}), PALETTE[{} % PALETTE.len()]);\n",
                (w * 0.62).max(0.3),
                (d * 0.5).max(0.25),
                (si + k) % palette.len()
            );
            arms += &format!(
                "            s.cuboid(Frame::default(), v({cx:.3}, {head_cy:.3}, {cz:.3}), v({:.3}, {head_h:.3}, {:.3}), 0xd9a066);\n",
                (w * 0.4).max(0.22),
                (d * 0.4).max(0.22)
            );
        }
        arms += "        }\n";
    }
    let mut shot_entries = String::new();
    for s in &ir.shots {
        if !shot_entries.is_empty() {
            shot_entries += ",\n            ";
        }
        shot_entries += &format!(
            "Shot {{ name: \"Shot {}\", length: SHOT_FRAMES[{}], stage }}",
            s.index,
            s.index - 1
        );
    }
    format!(
        "{header}use crate::film::{{Beat, Film, Shot}};\nuse crate::math::*;\nuse crate::scene::*;\n\nconst PALETTE: [u32; {pal_len}] = [{pal_const}];\nconst SHOT_FRAMES: [u32; {shot_count}] = [{frames_const}];\n\nfn set(s: &mut Scene) {{\n    s.group = GROUND;\n    s.cuboid(Frame::default(), v(0.0, -0.1, 0.0), v(60.0, 0.2, 40.0), PALETTE[0]);\n    s.group = SET;\n    for i in 0..7 {{\n        let col = PALETTE[(i as usize) % PALETTE.len()];\n        s.cuboid(Frame::default(), v(-9.0 + i as f64 * 3.0, 1.0, -4.0), v(2.0, 2.0, 1.2), col);\n        s.cuboid(Frame::default(), v(-9.0 + i as f64 * 3.0, 0.75, 3.5), v(2.0, 1.5, 1.2), col);\n    }}\n    s.group = LEAD;\n    s.ball(Frame::default(), v(1.5, 1.35, 0.0), v(0.5, 0.5, 0.5), PALETTE[1 % PALETTE.len()], Basis::default(), 12);\n}}\n\npub fn stage(s: &mut Scene, t: &mut Beat) {{\n    match t.shot {{\n{arms}        _ => s.camera(v(0.0, 2.8, 9.0), v(0.0, 1.0, 0.0), 35.0),\n    }}\n    set(s);\n}}\n\npub fn film() -> Film {{\n    Film {{\n        fps: {fps_int},\n        shots: vec![\n            {shot_entries},\n        ],\n    }}\n}}\n",
        pal_len = palette.len(),
        pal_const = pal_const,
        shot_count = ir.shots.len(),
        frames_const = frames_const,
        header = header,
        arms = arms,
        shot_entries = shot_entries,
        fps_int = ir.fps.round().max(1.0) as u32,
    )
}

pub fn hex_rgb(s: &str) -> (f64, f64, f64) {
    let h = s.trim_start_matches('#');
    let byte = |i: usize| {
        u8::from_str_radix(h.get(i..i + 2).unwrap_or("0"), 16).unwrap_or(0) as f64 / 255.0
    };
    (byte(0), byte(2), byte(4))
}

pub fn palette_distance(a: &str, b: &str) -> f64 {
    let (r1, g1, b1) = hex_rgb(a);
    let (r2, g2, b2) = hex_rgb(b);
    (((r1 - r2).powi(2) + (g1 - g2).powi(2) + (b1 - b2).powi(2)) / 3.0).sqrt()
}

#[derive(Clone, Debug)]
pub struct ReproMetrics {
    pub cut_frames_max: f64,
    pub palette_dist: f64,
    pub subject_norm_max: f64,
    pub label_matches: usize,
    pub label_total: usize,
    pub ssim: f64,
}

pub fn repro_metrics(source: &IrDoc, render: &crate::IngestReport) -> ReproMetrics {
    let fps = source.fps.max(1.0);
    let src_cuts: Vec<f64> = source.shots.iter().skip(1).map(|s| s.start_s).collect();
    // Global nearest cut matching (smallest distance first);
    // each unmatched cut costs one second of frames.
    let mut cut_frames_max = 0.0;
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, &sc) in src_cuts.iter().enumerate() {
        for (j, &rc) in render.cuts_s.iter().enumerate() {
            pairs.push(((sc - rc).abs() * fps, i, j));
        }
    }
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut used_src = vec![false; src_cuts.len()];
    let mut used_rend = vec![false; render.cuts_s.len()];
    for (d, i, j) in pairs {
        if used_src[i] || used_rend[j] {
            continue;
        }
        used_src[i] = true;
        used_rend[j] = true;
        if d > cut_frames_max {
            cut_frames_max = d;
        }
    }
    let unmatched =
        used_src.iter().filter(|&&u| !u).count() + used_rend.iter().filter(|&&u| !u).count();
    if unmatched > 0 {
        cut_frames_max = cut_frames_max.max(unmatched as f64 * fps);
    }
    let pairs = source.shots.len().min(render.shots.len());
    let mut pal_sum = 0f64;
    let mut pal_n = 0usize;
    let mut subj_max = 0f64;
    let mut subj_seen = false;
    let mut label_matches = 0usize;
    for i in 0..pairs {
        let ss = &source.shots[i];
        let rs = &render.shots[i];
        if let (Some(a), Some(b)) = (ss.palette.first(), rs.palette.first()) {
            pal_sum += palette_distance(a, b);
            pal_n += 1;
        }
        if ss.motion_label == rs.motion_label {
            label_matches += 1;
        }
        let npairs = ss.subjects.len().min(rs.subjects.len());
        if ss.subjects.len() != rs.subjects.len() {
            subj_max = subj_max.max(1.0);
            subj_seen = true;
        }
        for j in 0..npairs {
            let a = &ss.subjects[j];
            let b = &rs.subjects[j];
            let dx = a.centre[0] - b.centre[0];
            let dy = a.centre[1] - b.centre[1];
            let dz = a.centre[2] - b.centre[2];
            let dist_m = (dx * dx + dy * dy + dz * dz).sqrt();
            let vis_w = (a.depth_m.max(0.1) * 36.0 / ss.camera.focal_mm.max(1.0)).max(0.1);
            let norm = dist_m / vis_w;
            if norm > subj_max {
                subj_max = norm;
            }
            subj_seen = true;
        }
    }
    ReproMetrics {
        cut_frames_max,
        palette_dist: if pal_n > 0 {
            pal_sum / pal_n as f64
        } else {
            1.0
        },
        subject_norm_max: if subj_seen { subj_max } else { 0.0 },
        label_matches,
        label_total: pairs,
        ssim: 0.0,
    }
}

pub fn diff_score(m: &ReproMetrics) -> f64 {
    m.cut_frames_max * 10.0
        + m.palette_dist * 200.0
        + m.subject_norm_max * 100.0
        + (m.label_total - m.label_matches) as f64 * 5.0
        + (1.0 - m.ssim.clamp(0.0, 1.0)) * 400.0
}

pub fn within_thresholds(m: &ReproMetrics) -> bool {
    m.cut_frames_max <= 2.0 && m.palette_dist <= 0.18 && m.subject_norm_max <= 0.05
}

pub fn plateau(prev: f64, cur: f64) -> bool {
    prev > 0.0 && (prev - cur) / prev < 0.10
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_ir() -> IrDoc {
        IrDoc {
            version: 1,
            source: "clip.mp4".to_string(),
            stem: "demo".to_string(),
            fps: 24.0,
            width: 1920,
            height: 1080,
            duration_s: 2.0,
            palette_global: vec!["#ff0000".to_string(), "#00ff00".to_string()],
            shots: vec![IrShot {
                index: 1,
                start_s: 0.0,
                end_s: 2.0,
                frames: 48,
                palette: vec!["#ff0000".to_string()],
                motion_label: "static, locked-off shot".to_string(),
                camera: camera_for_label("static, locked-off shot"),
                subjects: vec![IrSubject {
                    centre: [1.5, 0.9, 0.0],
                    size: [0.8, 1.8, 0.5],
                    depth_m: 9.0,
                    conf: 0.9,
                }],
            }],
        }
    }

    #[test]
    fn ir_roundtrips_through_json() {
        let ir = demo_ir();
        let text = serde_json::to_string(&ir).unwrap();
        let back: IrDoc = serde_json::from_str(&text).unwrap();
        assert_eq!(back.version, 1);
        assert_eq!(back.shots.len(), 1);
        assert_eq!(back.shots[0].subjects.len(), 1);
    }

    #[test]
    fn template_from_ir_renders_expected_shape() {
        let code = template_from_ir(&demo_ir());
        assert!(code.contains("pub fn film()"), "{code}");
        assert!(code.contains("SHOT_FRAMES: [u32; 1] = [48]"), "{code}");
        assert!(
            code.contains("0xd9a066"),
            "subject head colour missing:\n{code}"
        );
    }

    #[test]
    fn metrics_and_stopping_rules() {
        let m = ReproMetrics {
            cut_frames_max: 1.0,
            palette_dist: 0.1,
            subject_norm_max: 0.03,
            label_matches: 2,
            label_total: 3,
            ssim: 0.9,
        };
        assert!(within_thresholds(&m));
        assert!(
            diff_score(&m)
                < diff_score(&ReproMetrics {
                    cut_frames_max: 40.0,
                    ..m.clone()
                })
        );
        assert!(plateau(100.0, 95.0));
        assert!(!plateau(100.0, 80.0));
        assert!((palette_distance("#ff0000", "#ff0000")).abs() < 1e-9);
        assert!(palette_distance("#ff0000", "#0000ff") > 0.5);
    }
}
