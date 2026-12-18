//! Reproduce loop and metrics.
#![allow(unused_imports)]

use crate::*;

pub(crate) fn adjust_ir(doc: &mut ir::IrDoc, render: &IngestReport) {
    for (si, rs) in render.shots.iter().enumerate() {
        let Some(shot) = doc.shots.get_mut(si) else {
            continue;
        };
        if rs.motion_label != shot.motion_label {
            match shot.motion_label.as_str() {
                "camera pans right" => {
                    shot.camera.look_from[0] -= 1.0;
                    shot.camera.look_to[0] += 1.0;
                }
                "camera pans left" => {
                    shot.camera.look_from[0] += 1.0;
                    shot.camera.look_to[0] -= 1.0;
                }
                "camera tilts up" => {
                    shot.camera.look_from[1] -= 0.6;
                    shot.camera.look_to[1] += 0.6;
                }
                "camera tilts down" => {
                    shot.camera.look_from[1] += 0.6;
                    shot.camera.look_to[1] -= 0.6;
                }
                _ => {}
            }
        }
        for (j, sub) in shot.subjects.iter_mut().enumerate() {
            if let Some(rsub) = rs.subjects.get(j) {
                sub.centre[0] -= (rsub.centre[0] - sub.centre[0]) * 0.7;
                sub.centre[2] -= (rsub.centre[2] - sub.centre[2]) * 0.7;
            }
        }
    }
}

/// Rebuild this binary so the freshly written template film is registered
/// (films are compiled in by build.rs). Profile follows the current exe path.
pub(crate) fn rebuild_self(exe: &Path) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.arg("build");
    if exe.to_string_lossy().contains("/release/") {
        cmd.arg("--release");
    }
    cmd.arg("--offline");
    let out = cmd
        .output()
        .map_err(|e| format!("could not run cargo build: {e}"))?;
    if !out.status.success() {
        let tail = String::from_utf8_lossy(&out.stderr)
            .lines()
            .last()
            .unwrap_or("build failed")
            .trim()
            .to_string();
        return Err(format!("rebuild with the new template failed: {tail}"));
    }
    Ok(())
}

/// Eyes loop: analyze a video into IR, generate the template, render it,
/// diff the render against the source IR, adjust, and iterate within caps.
/// Returns the JSON loop report (also written to <out_dir>/reproduce-report.json).
pub(crate) fn reproduce_video(
    video: &str,
    requested: Option<&str>,
    threshold: f64,
    rounds: u32,
) -> Result<String, String> {
    if !Path::new(video).is_file() {
        return Err(format!("Video file not found: {video}"));
    }
    if !have("ffmpeg") || !have("ffprobe") {
        return Err("ffmpeg and ffprobe not found on PATH".into());
    }
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --reproduce from the project root (the folder with Cargo.toml)".into());
    }
    let stem = template_stem(requested, video)?;
    let file = dir.join(format!("{stem}.rs"));
    let ir_file = dir.join(format!("{stem}.ir.json"));
    if file.exists() || ir_file.exists() {
        return Err(format!(
            "Template '{stem}' already exists. Pick a new name with --as."
        ));
    }
    let report = analyze_video(video, threshold)?;
    if report.duration_s > 60.0 {
        return Err(format!(
            "Video is {:.1}s; phase 1 accepts clips up to 60s. Trim it first.",
            report.duration_s
        ));
    }
    let mut doc = ir::ir_from_report(&stem, video, &report);
    let write_both = |doc: &ir::IrDoc| -> Result<(), String> {
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(doc).map_err(|e| e.to_string())?
        );
        fs::write(&ir_file, text).map_err(|e| e.to_string())?;
        fs::write(&file, ir::template_from_ir(doc)).map_err(|e| e.to_string())
    };
    write_both(&doc)?;
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let film_arg = stem.replace('_', "-");
    let out_dir = Path::new("renders").join(format!("{stem}-repro"));
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    // Render at half the source size so portrait sources diff like-for-like
    // instead of being squeezed into the default landscape frame.
    let rw = ((report.width / 2) & !1).max(64);
    let rh = ((report.height / 2) & !1).max(64);
    let size_arg = format!("{rw}x{rh}");
    let max_rounds = rounds.max(1);
    let mut round_records: Vec<serde_json::Value> = Vec::new();
    let mut prev_score: Option<f64> = None;
    let mut stopped = "max-rounds".to_string();
    for round in 1..=max_rounds {
        rebuild_self(&exe)?;
        let mp4 = out_dir.join(format!("round-{round}.mp4"));
        let out = Command::new(&exe)
            .args([
                &film_arg,
                "--size",
                &size_arg,
                "--out",
                &mp4.to_string_lossy(),
            ])
            .output()
            .map_err(|e| format!("round {round} render spawn failed: {e}"))?;
        if !out.status.success() {
            let tail = String::from_utf8_lossy(&out.stderr)
                .lines()
                .last()
                .unwrap_or("render failed")
                .trim()
                .to_string();
            return Err(format!("round {round} render failed: {tail}"));
        }
        let rendered = analyze_video(&mp4.to_string_lossy(), threshold)?;
        let mut metrics = ir::repro_metrics(&doc, &rendered);
        match compute_ssim(video, &mp4.to_string_lossy(), report.width, report.height) {
            Some(v) => metrics.ssim = v,
            None => eprintln!("Note: SSIM unavailable for round {round}; scoring with 0."),
        }
        let score = ir::diff_score(&metrics);
        round_records.push(serde_json::json!({
            "round": round,
            "score": round2(score),
            "cut_frames_max": round2(metrics.cut_frames_max),
            "palette_dist": round2(metrics.palette_dist),
            "subject_norm_max": round2(metrics.subject_norm_max),
            "label_matches": metrics.label_matches,
            "label_total": metrics.label_total,
            "ssim": round2(metrics.ssim),
            "mp4": mp4.display().to_string(),
        }));
        if ir::within_thresholds(&metrics) {
            stopped = "converged".to_string();
            break;
        }
        if let Some(prev) = prev_score {
            if ir::plateau(prev, score) {
                stopped = "plateau".to_string();
                break;
            }
        }
        prev_score = Some(score);
        if round < max_rounds {
            adjust_ir(&mut doc, &rendered);
            write_both(&doc)?;
        }
    }
    let v = serde_json::json!({
        "source": video,
        "stem": stem,
        "template": file.display().to_string(),
        "ir": ir_file.display().to_string(),
        "rounds": round_records,
        "stopped_reason": stopped,
        "thresholds": {"cut_frames_max": 2.0, "palette_dist": 0.18, "subject_norm_max": 0.05},
    });
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
    );
    fs::write(out_dir.join("reproduce-report.json"), &text).map_err(|e| e.to_string())?;
    Ok(text)
}

pub(crate) fn parse_ssim(text: &str) -> Option<f64> {
    let i = text.rfind("All:")?;
    text[i + 4..].split_whitespace().next()?.parse::<f64>().ok()
}

pub(crate) fn compute_ssim(source: &str, render: &str, w: u32, h: u32) -> Option<f64> {
    let filt = format!("[0:v]scale={w}:{h}[a];[1:v]scale={w}:{h}[b];[a][b]ssim");
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "info",
            "-i",
            source,
            "-i",
            render,
            "-filter_complex",
            &filt,
            "-f",
            "null",
            "-",
        ])
        .output()
        .ok()?;
    parse_ssim(&String::from_utf8_lossy(&out.stderr))
}
