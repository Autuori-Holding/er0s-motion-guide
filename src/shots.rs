//! Shot facts and timing helpers.
#![allow(unused_imports)]

use crate::*;

pub(crate) fn shot_starts(film: &film::Film) -> Vec<u32> {
    let mut starts = Vec::with_capacity(film.shots.len());
    let mut at = 0u32;
    for s in &film.shots {
        starts.push(at);
        at += s.length;
    }
    starts
}

/// Index of `frame` inside its shot segment (segments start at each shot's first frame).
pub(crate) fn segment_local_frame(frame: u32, starts: &[u32]) -> u32 {
    let mut start = 0u32;
    for &s in starts {
        if s <= frame && s >= start {
            start = s;
        }
    }
    frame - start
}

pub(crate) fn lens_word(mm: f64) -> &'static str {
    if mm <= 18.0 {
        "ultra-wide angle"
    } else if mm <= 24.0 {
        "wide-angle"
    } else if mm <= 35.0 {
        "wide"
    } else if mm <= 50.0 {
        "normal"
    } else if mm <= 85.0 {
        "short telephoto"
    } else {
        "telephoto"
    }
}

pub(crate) struct ShotFacts {
    pub(crate) index: usize,
    pub(crate) title: String,
    pub(crate) start_frame: u32,
    pub(crate) end_frame: u32, // inclusive
    pub(crate) focal_mm: f64,
    pub(crate) focal_mm_end: f64,
    pub(crate) lens_word: String,
    pub(crate) camera_phrase: String,
    pub(crate) camera_move_id: &'static str,
    pub(crate) camera_label: &'static str,
    pub(crate) moving: bool,
    pub(crate) in_frame: Vec<cozy::SceneEntry>,
    pub(crate) export_framing: cozy::ExportFraming,
    pub(crate) eye: [f64; 3],
    pub(crate) camera_to: [f64; 3],
    pub(crate) size_name: String,
    pub(crate) view: String,
    pub(crate) level: &'static str,
    pub(crate) distance_m: f64,
    pub(crate) subject_fill: f64,
    /// Subject screen box in normalized frame coords [min_x, min_y, max_x, max_y].
    pub(crate) subject_box: [f64; 4],
    pub(crate) subject_center: [f64; 3],
    pub(crate) groups: Vec<u32>,
    pub(crate) qa: Vec<String>,
}

/// Readcheck-style QA flags from the normalized subject box. The unsafe
/// bands mirror safe_overlay in postfx.rs: top 6 percent, bottom from 87
/// percent, right rail from 88 percent right and 45 percent down. Clipping
/// and unsafe-zone flags apply only when a LEAD subject group defines the
/// box; without one the box covers the whole scene and would always flag.
pub(crate) fn readcheck_flags(
    subject_box: &[f64; 4],
    portrait: bool,
    has_lead: bool,
    moving: bool,
    shot_frames: u32,
    fps: u32,
) -> Vec<String> {
    let mut qa: Vec<String> = Vec::new();
    if has_lead && subject_box[2] > subject_box[0] {
        if subject_box[0] < -0.01
            || subject_box[1] < -0.01
            || subject_box[2] > 1.01
            || subject_box[3] > 1.01
        {
            qa.push("subject-clipped".to_string());
        }
        if portrait
            && (subject_box[1] < 0.06
                || subject_box[3] > 0.87
                || (subject_box[2] > 0.88 && subject_box[3] > 0.45))
        {
            qa.push("subject-in-unsafe-zone".to_string());
        }
    }
    if !moving && fps > 0 && shot_frames > 5 * fps {
        qa.push("long-static-shot".to_string());
    }
    qa
}

/// Per-shot facts read from the sampler itself: camera at the first and last
/// frame of each shot, moving detection, and the groups present at shot start.
pub(crate) fn shot_facts(
    film: &film::Film,
    fmt: &render::Format,
) -> Result<Vec<ShotFacts>, String> {
    let starts = shot_starts(film);
    let mut out = Vec::with_capacity(film.shots.len());
    for (i, shot) in film.shots.iter().enumerate() {
        let start = starts[i];
        let end = start + shot.length;
        let (cam0, faces0) = render::sample(film, start, 0, false, fmt, render::MAX_TRIANGLES)?;
        let (cam1, _) = render::sample(film, end - 1, 0, false, fmt, render::MAX_TRIANGLES)?;
        let focal_mm = cam0.focal * 36.0 / fmt.w.max(fmt.h) as f64;
        let framing = |cam: &render::Cam| cozy::Framing {
            pos: cam.eye,
            yaw: (-cam.forward.x).atan2(-cam.forward.z),
            pitch: cam.forward.y.clamp(-1.0, 1.0).asin(),
            fov_deg: 2.0 * ((fmt.h as f64 * 0.5) / cam.focal).atan() * 180.0 / math::PI,
        };
        let mut groups: Vec<u32> = faces0.iter().map(|f| f.group).collect();
        groups.sort_unstable();
        groups.dedup();
        // Subject box: LEAD faces when present, else the whole frame.
        let has_lead = groups.contains(&scene::LEAD);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for f in &faces0 {
            if !has_lead || f.group == scene::LEAD {
                for p in [f.a, f.b, f.c] {
                    lo = [lo[0].min(p.x), lo[1].min(p.y), lo[2].min(p.z)];
                    hi = [hi[0].max(p.x), hi[1].max(p.y), hi[2].max(p.z)];
                }
            }
        }
        if !lo[0].is_finite() {
            lo = [0.0; 3];
            hi = [0.0; 3];
        }
        let centre = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let subj_h = (hi[1] - lo[1]).max(0.0);
        let dist = cam0.dist.max(1e-6);
        let fill = subj_h * cam0.focal / (dist * fmt.h as f64);
        let aspect = fmt.w as f64 / fmt.h as f64;
        let height = if subj_h > 0.1 { subj_h } else { 1.8 };
        let move_class = cozy::classify_move(
            &framing(&cam0),
            &framing(&cam1),
            centre[0],
            centre[2],
            0.0,
            shot.length as f64 / film.fps as f64,
            height,
            aspect,
        );
        let camera_phrase = move_class.phrase.clone();
        let moving = move_class.id != "static";
        let in_frame = shot_scene_entries(film, fmt, start, end - 1, film.fps)?;
        let export_framing = shot_export_framing(film, fmt, start, end - 1)?;
        let azimuth =
            (cam0.eye.x - centre[0]).atan2(cam0.eye.z - centre[2]) * 180.0 / std::f64::consts::PI;
        let mut qa: Vec<String> = Vec::new();
        if cam0.eye.y < 0.05 {
            qa.push("camera-below-ground".to_string());
        }
        if cam0.forward.y < -0.94 {
            qa.push("steep-down-angle".to_string());
        }
        if shotqa::occluded(cam0.eye, math::v(centre[0], centre[1], centre[2]), &faces0) {
            qa.push("subject-occluded".to_string());
        }
        if faces0.len() > 4_000_000 {
            qa.push("heavy-frame".to_string());
        }
        // Screen-space subject box (readcheck): project the subject faces with
        // the same camera math as the rasteriser, then flag clipping, unsafe
        // zones on portrait frames, and long static shots.
        let mut bx0 = f64::INFINITY;
        let mut by0 = f64::INFINITY;
        let mut bx1 = f64::NEG_INFINITY;
        let mut by1 = f64::NEG_INFINITY;
        for f in &faces0 {
            if !has_lead || f.group == scene::LEAD {
                for p in [f.a, f.b, f.c] {
                    let rel = p - cam0.eye;
                    let cz = rel.dot(cam0.forward);
                    if cz <= 0.05 {
                        continue;
                    }
                    let sx = (fmt.w as f64 * 0.5 + rel.dot(cam0.right) * cam0.focal / cz)
                        / fmt.w.max(1) as f64;
                    let sy = (fmt.h as f64 * 0.5 - rel.dot(cam0.up) * cam0.focal / cz)
                        / fmt.h.max(1) as f64;
                    bx0 = bx0.min(sx);
                    by0 = by0.min(sy);
                    bx1 = bx1.max(sx);
                    by1 = by1.max(sy);
                }
            }
        }
        let subject_box = if bx0.is_finite() {
            [bx0, by0, bx1, by1]
        } else {
            [0.0; 4]
        };
        qa.extend(readcheck_flags(
            &subject_box,
            fmt.h > fmt.w,
            has_lead,
            moving,
            shot.length,
            film.fps,
        ));
        out.push(ShotFacts {
            index: i + 1,
            title: shot.name.to_string(),
            start_frame: start,
            end_frame: end - 1,
            focal_mm,
            focal_mm_end: cam1.focal * 36.0 / fmt.w.max(fmt.h) as f64,
            lens_word: lens_word(focal_mm).to_string(),
            camera_phrase,
            camera_move_id: move_class.id,
            camera_label: move_class.label,
            moving,
            in_frame,
            export_framing,
            eye: [cam0.eye.x, cam0.eye.y, cam0.eye.z],
            camera_to: [cam1.eye.x, cam1.eye.y, cam1.eye.z],
            size_name: shotqa::classify_size(fill).to_string(),
            view: shotqa::classify_view(azimuth),
            level: shotqa::classify_level(cam0.eye.y - centre[1]),
            distance_m: dist,
            subject_fill: fill,
            subject_box,
            subject_center: centre,
            groups,
            qa,
        });
    }
    Ok(out)
}

/// Sample a shot at CozyClay's 6 fps and read what each group does in frame.
fn shot_scene_entries(
    film: &film::Film,
    fmt: &render::Format,
    start: u32,
    end_incl: u32,
    fps: u32,
) -> Result<Vec<cozy::SceneEntry>, String> {
    let step = ((fps as f64 / 6.0).round() as u32).max(1);
    let mut frames: Vec<u32> = Vec::new();
    let mut f = start;
    while f < end_incl {
        frames.push(f);
        f += step;
    }
    frames.push(end_incl);
    let mut cameras: Vec<Option<cozy::ScreenCam>> = Vec::with_capacity(frames.len());
    let mut per_frame: Vec<std::collections::BTreeMap<u32, Vec<math::V>>> =
        Vec::with_capacity(frames.len());
    for &fr in &frames {
        let (cam, faces) = render::sample(film, fr, 0, false, fmt, render::MAX_TRIANGLES)?;
        let tan_v = (fmt.h as f64 * 0.5) / cam.focal;
        cameras.push(Some(cozy::ScreenCam {
            pos: cam.eye,
            right: cam.right,
            up: cam.up,
            forward: cam.forward,
            tan_v,
            aspect: fmt.w as f64 / fmt.h as f64,
        }));
        let mut map: std::collections::BTreeMap<u32, Vec<math::V>> =
            std::collections::BTreeMap::new();
        for face in &faces {
            if matches!(
                face.group,
                scene::PROP | scene::LEAD | scene::SECOND | scene::CROWD | scene::FX
            ) {
                let pts = map.entry(face.group).or_default();
                pts.push(face.a);
                pts.push(face.b);
                pts.push(face.c);
            }
        }
        per_frame.push(map);
    }
    let mut groups: Vec<u32> = per_frame.iter().flat_map(|m| m.keys().copied()).collect();
    groups.sort_unstable();
    groups.dedup();
    let entities: Vec<cozy::SceneEntity> = groups
        .iter()
        .map(|&g| {
            let (name, kind) = match g {
                scene::LEAD => ("Lead".to_string(), "character"),
                scene::SECOND => ("Second".to_string(), "character"),
                scene::CROWD => ("Crowd".to_string(), "character"),
                scene::PROP => ("Prop".to_string(), "object"),
                scene::FX => ("Effect".to_string(), "object"),
                _ => (format!("Group {g}"), "object"),
            };
            let points = per_frame.iter().map(|m| m.get(&g).cloned()).collect();
            cozy::SceneEntity {
                id: format!("group-{g}"),
                name,
                kind,
                points,
            }
        })
        .collect();
    Ok(cozy::shot_scene(
        &frames, &cameras, &entities, fps as f64, end_incl,
    ))
}

/// Coverage of the lead subject across 24 evenly sampled export frames.
fn shot_export_framing(
    film: &film::Film,
    fmt: &render::Format,
    start: u32,
    end_incl: u32,
) -> Result<cozy::ExportFraming, String> {
    let frames = cozy::export_sample_frames(start, end_incl, 24);
    let mut cameras: Vec<Option<cozy::ScreenCam>> = Vec::with_capacity(frames.len());
    let mut points: Vec<Option<Vec<math::V>>> = Vec::with_capacity(frames.len());
    for &fr in &frames {
        let (cam, faces) = render::sample(film, fr, 0, false, fmt, render::MAX_TRIANGLES)?;
        let tan_v = (fmt.h as f64 * 0.5) / cam.focal;
        cameras.push(Some(cozy::ScreenCam {
            pos: cam.eye,
            right: cam.right,
            up: cam.up,
            forward: cam.forward,
            tan_v,
            aspect: fmt.w as f64 / fmt.h as f64,
        }));
        let mut pts: Vec<math::V> = Vec::new();
        for face in &faces {
            if face.group == scene::LEAD {
                pts.push(face.a);
                pts.push(face.b);
                pts.push(face.c);
            }
        }
        points.push(if pts.is_empty() { None } else { Some(pts) });
    }
    Ok(cozy::export_framing(&frames, &cameras, &points))
}

fn export_framing_json(ef: &cozy::ExportFraming) -> serde_json::Value {
    use serde_json::json;
    json!({
        "sampled_frames": ef.sampled_frames,
        "screen_fraction": ef.screen_fraction,
        "in_frame": ef.in_frame.map(|(f, fr)| json!({"fraction": f, "frame": fr})),
        "behind_camera": ef.behind_camera,
        "cut": ef.cut,
    })
}

fn scene_entries_json(entries: &[cozy::SceneEntry]) -> serde_json::Value {
    use serde_json::json;
    entries
        .iter()
        .map(|e| {
            let spans: Vec<serde_json::Value> = e
                .spans
                .iter()
                .map(|s| {
                    json!({
                        "from_s": s.from_s,
                        "to_s": s.to_s,
                        "enters": s.enters,
                        "leaves": s.leaves,
                        "from": s.from,
                        "to": s.to,
                        "size": s.size,
                        "moving": s.moving,
                        "across": s.across,
                        "depth": s.depth,
                    })
                })
                .collect();
            json!({
                "id": e.id,
                "name": e.name,
                "kind": e.kind,
                "peak": e.peak,
                "spans": spans,
            })
        })
        .collect()
}

pub(crate) fn facts_json(
    film_name: &str,
    film: &film::Film,
    facts: &[ShotFacts],
    style: &str,
) -> String {
    use serde_json::json;
    let fps = film.fps as f64;
    let shots: Vec<serde_json::Value> = facts
        .iter()
        .map(|f| {
            json!({
                "index": f.index,
                "title": f.title,
                "start_frame": f.start_frame,
                "end_frame": f.end_frame,
                "start_s": round2(f.start_frame as f64 / fps),
                "end_s": round2((f.end_frame + 1) as f64 / fps),
                "focal_mm": f.focal_mm.round(),
                "lens": f.lens_word,
                "camera": f.camera_phrase,
                "camera_move": f.camera_move_id,
                "camera_label": f.camera_label,
                "moving": f.moving,
                "in_frame": scene_entries_json(&f.in_frame),
                "export_framing": export_framing_json(&f.export_framing),
                "eye": [f.eye[0], f.eye[1], f.eye[2]],
                "camera_to": [f.camera_to[0], f.camera_to[1], f.camera_to[2]],
                "groups": f.groups,
                "size": f.size_name,
                "view": f.view,
                "level": f.level,
                "distance_m": round2(f.distance_m),
                "focus_m": round2(f.distance_m),
                "subject_fill_pct": round2(f.subject_fill * 100.0),
                "subject_box": f.subject_box.iter().map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
                "subject_center": [f.subject_center[0], f.subject_center[1], f.subject_center[2]],
                "focal_mm_end": f.focal_mm_end.round(),
                "qa": f.qa,
            })
        })
        .collect();
    let cuts: Vec<f64> = facts
        .iter()
        .skip(1)
        .map(|f| round2(f.start_frame as f64 / fps))
        .collect();
    let v = json!({
        "film": film_name,
        "style": style,
        "fps": film.fps,
        "duration_s": round2(film.total() as f64 / fps),
        "cuts_s": cuts,
        "shots": shots,
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
    )
}

/// Prompt text built only from facts the engine owns (times, lens, camera
/// moves, in-frame facts). Wording follows CozyClay's ai-reference-prompt.js.
pub(crate) fn prompt_text(facts: &[ShotFacts], fps: u32, style: Option<&str>) -> String {
    let fps = fps as f64;
    let shots: Vec<cozy::PromptShot> = facts
        .iter()
        .map(|f| cozy::PromptShot {
            index: f.index,
            start_s: round2(f.start_frame as f64 / fps),
            end_s: round2((f.end_frame + 1) as f64 / fps),
            focal_mm: Some(f.focal_mm.round()),
            camera: f.camera_phrase.clone(),
            moving: f.moving,
            action: String::new(),
            in_frame_text: cozy::shot_scene_text(&f.in_frame),
        })
        .collect();
    let mut prompt = cozy::build_ai_reference_prompt(&[], "", &shots);
    if let Some(st) = style {
        prompt.push_str(&format!("\n\nStyle: {st}."));
    }
    prompt
}

pub(crate) fn compare_facts(a: &[ShotFacts], b: &[ShotFacts]) -> Vec<String> {
    let mut diffs = Vec::new();
    if a.len() != b.len() {
        diffs.push(format!("shot count {} vs {}", a.len(), b.len()));
    }
    for (x, y) in a.iter().zip(b.iter()) {
        if (x.focal_mm - y.focal_mm).abs() > 0.5 {
            diffs.push(format!(
                "shot {}: focal_mm {} vs {}",
                x.index,
                x.focal_mm.round() as i64,
                y.focal_mm.round() as i64
            ));
        }
        if x.size_name != y.size_name {
            diffs.push(format!(
                "shot {}: size {} vs {}",
                x.index, x.size_name, y.size_name
            ));
        }
        if x.moving != y.moving {
            diffs.push(format!(
                "shot {}: camera moving {} vs {}",
                x.index, x.moving, y.moving
            ));
        }
    }
    diffs
}

pub(crate) fn compare_json(
    an: &str,
    fa: &film::Film,
    xa: &[ShotFacts],
    bn: &str,
    fb: &film::Film,
    xb: &[ShotFacts],
) -> String {
    let va: serde_json::Value = serde_json::from_str(&facts_json(an, fa, xa, "none"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let vb: serde_json::Value = serde_json::from_str(&facts_json(bn, fb, xb, "none"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let v = serde_json::json!({"a": va, "b": vb, "diffs": compare_facts(xa, xb)});
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
}
