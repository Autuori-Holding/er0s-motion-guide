//! Video ingest: cuts, palette, motion, templates.
#![allow(unused_imports)]

use crate::*;

#[derive(Clone, Debug)]
pub(crate) struct SubjectEst {
    pub(crate) centre: [f64; 3],
    pub(crate) size: [f64; 3],
    pub(crate) depth_m: f64,
    pub(crate) conf: f64,
}

pub(crate) struct ShotAnalysis {
    pub(crate) index: usize,
    pub(crate) start_s: f64,
    pub(crate) end_s: f64,
    pub(crate) frames: u32,
    pub(crate) palette: Vec<String>,
    pub(crate) motion_label: String,
    pub(crate) pan_px_s: f64,
    pub(crate) tilt_px_s: f64,
    pub(crate) residual: f64,
    pub(crate) luma: f64,
    pub(crate) subjects: Vec<SubjectEst>,
    pub(crate) qa: Vec<String>,
}

pub(crate) struct IngestReport {
    pub(crate) fps: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) duration_s: f64,
    pub(crate) cuts_s: Vec<f64>,
    pub(crate) shots: Vec<ShotAnalysis>,
}

pub(crate) fn probe_video(path: &str) -> Result<(f64, u32, u32, f64), String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
            path,
        ])
        .output()
        .map_err(|e| format!("could not run ffprobe: {e}"))?;
    if !out.status.success() {
        return Err(format!("ffprobe failed on {path}"));
    }
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).map_err(|e| e.to_string())?;
    let stream = v["streams"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["codec_type"] == "video"))
        .ok_or("no video stream found")?;
    let w = stream["width"].as_u64().unwrap_or(0) as u32;
    let h = stream["height"].as_u64().unwrap_or(0) as u32;
    let parse_rate = |key: &str| -> f64 {
        let s = stream[key].as_str().unwrap_or("");
        let mut it = s.split('/');
        let num: f64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        let den: f64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(1.0);
        if den > 0.0 {
            num / den
        } else {
            0.0
        }
    };
    let mut fps = parse_rate("avg_frame_rate");
    if fps <= 0.0 {
        fps = parse_rate("r_frame_rate");
    }
    let dur = v["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    if w == 0 || h == 0 || dur <= 0.0 || fps <= 0.0 {
        return Err(format!("could not probe size, fps or duration of {path}"));
    }
    Ok((fps, w, h, dur))
}

pub(crate) fn parse_showinfo_cuts(text: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|l| {
            let i = l.find("pts_time:")?;
            l[i + 9..].split_whitespace().next()?.parse::<f64>().ok()
        })
        .collect()
}

pub(crate) fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let mut sum = 0f64;
    for i in 0..n {
        sum += (a[i] as f64 - b[i] as f64).abs();
    }
    sum / n as f64
}

/// Group diff spikes within 0.5 s and keep the strongest time in each group.
pub(crate) fn diff_cuts(times: &[f64], diffs: &[f64], thresh: f64) -> Vec<f64> {
    let cand: Vec<usize> = (1..times.len())
        .filter(|&i| diffs.get(i).copied().unwrap_or(0.0) > thresh)
        .collect();
    let mut out: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < cand.len() {
        let mut best = cand[i];
        let mut j = i + 1;
        while j < cand.len() && times[cand[j]] - times[best] <= 0.5 {
            if diffs[cand[j]] > diffs[best] {
                best = cand[j];
            }
            j += 1;
        }
        out.push((times[best] + times[best - 1]) / 2.0);
        i = j;
    }
    out.retain(|&t| t > 0.25);
    out
}

/// Cut detection: sampled frame differences first (deterministic), with the
/// ffmpeg scene-score selection as a fallback when no cut crosses the bar.
pub(crate) fn detect_cuts(
    path: &str,
    threshold: f64,
    duration: f64,
    src_w: u32,
    src_h: u32,
) -> Result<Vec<f64>, String> {
    let step = (duration / 600.0).max(0.25);
    let mut times: Vec<f64> = Vec::new();
    let mut samples: Vec<Vec<u8>> = Vec::new();
    let mut t = step / 2.0;
    while t < duration - step * 0.75 {
        let (bytes, _) = grab_frame(path, t, 160, src_w, src_h, "gray")?;
        times.push(t);
        samples.push(bytes);
        t += step;
    }
    let mut diffs: Vec<f64> = vec![0.0];
    for w in samples.windows(2) {
        diffs.push(mean_abs_diff(&w[0], &w[1]));
    }
    let thresh = 6.0 + threshold * 45.0;
    let cuts = diff_cuts(&times, &diffs, thresh);
    if !cuts.is_empty() {
        return Ok(cuts);
    }
    let filt = format!("select='gt(scene\\,{threshold})',showinfo");
    let out = Command::new("ffmpeg")
        .args([
            "-y", "-v", "info", "-i", path, "-vf", &filt, "-f", "null", "-",
        ])
        .output()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    let err_text = String::from_utf8_lossy(&out.stderr).to_string();
    let times = parse_showinfo_cuts(&err_text);
    if !out.status.success() && times.is_empty() {
        return Err(format!("scene detection failed on {path}"));
    }
    let mut cuts: Vec<f64> = Vec::new();
    for t in times {
        if t > 0.3 && cuts.last().is_none_or(|&last| t - last >= 0.3) {
            cuts.push(t);
        }
    }
    Ok(cuts)
}

pub(crate) fn grab_frame(
    path: &str,
    at: f64,
    width: u32,
    src_w: u32,
    src_h: u32,
    fmt: &str,
) -> Result<(Vec<u8>, u32), String> {
    match grab_frame_at(path, at, width, src_w, src_h, fmt) {
        Ok(v) => Ok(v),
        Err(e) => {
            if at > 0.25 {
                // Seeking at/after the final frame can yield no output; step back once.
                grab_frame_at(path, at - 0.1, width, src_w, src_h, fmt).map_err(|_| e)
            } else {
                Err(e)
            }
        }
    }
}

pub(crate) fn grab_frame_at(
    path: &str,
    at: f64,
    width: u32,
    src_w: u32,
    src_h: u32,
    fmt: &str,
) -> Result<(Vec<u8>, u32), String> {
    let mut hh = ((width as f64 * src_h as f64 / src_w.max(1) as f64) / 2.0).round() * 2.0;
    if hh < 2.0 {
        hh = 2.0;
    }
    let hh = hh as u32;
    let filt = format!("scale={width}:{hh},format={fmt}");
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-ss",
            &format!("{at:.3}"),
            "-i",
            path,
            "-frames:v",
            "1",
            "-vf",
            &filt,
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    let channels = if fmt == "gray" { 1 } else { 3 };
    if !out.status.success() || out.stdout.len() < width as usize * hh as usize * channels {
        return Err(format!("could not sample frame at {at:.2}s of {path}"));
    }
    Ok((out.stdout, hh))
}

pub(crate) fn dominant_palette(rgb: &[u8], count: usize) -> Vec<String> {
    let mut counts = [0u32; 4096];
    let mut sums = [[0u64; 3]; 4096];
    for p in rgb.chunks_exact(3) {
        let bi = ((p[0] >> 4) as usize) * 256 + ((p[1] >> 4) as usize) * 16 + (p[2] >> 4) as usize;
        counts[bi] += 1;
        for k in 0..3 {
            sums[bi][k] += p[k] as u64;
        }
    }
    let mut bins: Vec<usize> = (0..4096).filter(|&b| counts[b] > 0).collect();
    bins.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then_with(|| a.cmp(&b)));
    bins.iter()
        .take(count)
        .map(|&b| {
            let n = counts[b].max(1) as u64;
            format!(
                "#{:02x}{:02x}{:02x}",
                sums[b][0] / n,
                sums[b][1] / n,
                sums[b][2] / n
            )
        })
        .collect()
}

pub(crate) fn luma_mean(rgb: &[u8]) -> f64 {
    if rgb.is_empty() {
        return 0.0;
    }
    let mut sum = 0f64;
    let mut n = 0f64;
    for p in rgb.chunks_exact(3) {
        sum += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
        n += 1.0;
    }
    sum / n.max(1.0)
}

/// Block-match shift from frame `a` to frame `b` (content motion), with mean abs residual.
pub(crate) fn estimate_shift(a: &[u8], b: &[u8], w: usize, h: usize) -> (i32, i32, f64) {
    let maxs = 12i32;
    let margin = (maxs + 2) as usize;
    if w <= 2 * margin || h <= 2 * margin || a.len() < w * h || b.len() < w * h {
        return (0, 0, 0.0);
    }
    let mut best = (0i32, 0i32, f64::INFINITY);
    for dy in -maxs..=maxs {
        for dx in -maxs..=maxs {
            let mut sum = 0f64;
            let mut n = 0f64;
            for y in margin..h - margin {
                for x in margin..w - margin {
                    let av = a[y * w + x] as f64;
                    let bv = b[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize] as f64;
                    sum += (av - bv).abs();
                    n += 1.0;
                }
            }
            let mean = sum / n.max(1.0);
            if mean < best.2 {
                best = (dx, dy, mean);
            }
        }
    }
    best
}

pub(crate) fn camera_label(pan: f64, tilt: f64, residual: f64) -> &'static str {
    if pan.abs() >= 8.0 && pan.abs() >= tilt.abs() {
        if pan > 0.0 {
            "camera pans left"
        } else {
            "camera pans right"
        }
    } else if tilt.abs() >= 8.0 {
        if tilt > 0.0 {
            "camera tilts up"
        } else {
            "camera tilts down"
        }
    } else if residual >= 7.0 {
        "subject motion, camera locked"
    } else {
        "static, locked-off shot"
    }
}

pub(crate) fn analyze_video(path: &str, threshold: f64) -> Result<IngestReport, String> {
    let (fps, w, h, dur) = probe_video(path)?;
    let mut cuts = detect_cuts(path, threshold, dur, w, h)?;
    cuts.retain(|&t| t < dur - 0.25);
    let mut bounds: Vec<f64> = vec![0.0];
    for &c in &cuts {
        if c - bounds.last().copied().unwrap_or(0.0) >= 0.2 {
            bounds.push(c);
        }
    }
    bounds.push(dur);
    let last_t = (dur - 1.0 / fps - 0.01).max(0.0);
    let ct = |x: f64| x.min(last_t);
    let black_ranges = detect_black_ranges(path);
    let mut shots = Vec::new();
    for i in 0..bounds.len().saturating_sub(1) {
        let (s, e) = (bounds[i], bounds[i + 1]);
        let mid = (s + e) / 2.0;
        let span = e - s;
        // Palette from three spread samples: a single mid frame misreads long
        // shots whose graphic content changes over time.
        let mut rgb_all: Vec<u8> = Vec::new();
        for fr in [0.2, 0.5, 0.8] {
            let (f, _rh) = grab_frame(path, ct(s + span * fr), 64, w, h, "rgb24")?;
            rgb_all.extend_from_slice(&f);
        }
        let palette = dominant_palette(&rgb_all, 4);
        let luma = luma_mean(&rgb_all);
        // Motion is measured in a short window around the shot centre (at most
        // +/-0.75 s): comparing frames minutes apart segments content changes,
        // not subjects.
        let half_win = (span * 0.25).clamp(0.05, 0.75);
        let t0 = ct((mid - half_win).max(s));
        let mut t1 = (mid + half_win).min(e);
        if t1 <= t0 {
            t1 = (e - 0.05).max(t0 + 0.01);
        }
        let t1 = ct(t1);
        let (ga, gh) = grab_frame(path, t0, 160, w, h, "gray")?;
        let (gb, _) = grab_frame(path, t1, 160, w, h, "gray")?;
        let (dx, dy, resid) = estimate_shift(&ga, &gb, 160, gh as usize);
        let dt = (t1 - t0).max(0.01);
        let scale = w as f64 / 160.0;
        let pan = dx as f64 * scale / dt;
        let tilt = dy as f64 * scale / dt;
        let tm = ct((s + e) / 2.0);
        let (gm, _) = grab_frame(path, tm, 160, w, h, "gray")?;
        let blobs = eyes::segment_subjects(&[ga, gm, gb], 160, gh as usize, 24, 40);
        let subjects: Vec<SubjectEst> = eyes::blobs_to_world(&blobs, 160.0, gh as f64)
            .into_iter()
            .take(6)
            .map(|b| SubjectEst {
                centre: b.centre,
                size: b.size,
                depth_m: b.depth_m,
                conf: b.conf,
            })
            .collect();
        let mut qa: Vec<String> = Vec::new();
        let black_overlap: f64 = black_ranges
            .iter()
            .map(|&(bs, be)| (e.min(be) - s.max(bs)).max(0.0))
            .sum();
        if e > s && black_overlap > 0.5 * (e - s) {
            qa.push("black-segment".to_string());
        }
        shots.push(ShotAnalysis {
            index: i + 1,
            start_s: s,
            end_s: e,
            frames: (((e - s) * fps).round() as u32).max(1),
            palette,
            motion_label: camera_label(pan, tilt, resid).to_string(),
            pan_px_s: pan,
            tilt_px_s: tilt,
            residual: resid,
            luma,
            subjects,
            qa,
        });
    }
    if shots.is_empty() {
        return Err(format!("no shots detected in {path}"));
    }
    Ok(IngestReport {
        fps,
        width: w,
        height: h,
        duration_s: dur,
        cuts_s: cuts,
        shots,
    })
}

pub(crate) fn report_json(source: &str, r: &IngestReport, template: &str, ir_path: &str) -> String {
    use serde_json::json;
    let shots: Vec<serde_json::Value> = r
        .shots
        .iter()
        .map(|s| {
            json!({
                "index": s.index,
                "start_s": round2(s.start_s),
                "end_s": round2(s.end_s),
                "frames": s.frames,
                "palette": s.palette,
                "motion": s.motion_label,
                "pan_px_s": round2(s.pan_px_s),
                "tilt_px_s": round2(s.tilt_px_s),
                "residual": round2(s.residual),
                "luma": round2(s.luma),
                "qa": s.qa,
                "subjects": s.subjects.iter().map(|b| serde_json::json!({"centre": b.centre, "size": b.size, "depth_m": round2(b.depth_m), "conf": round2(b.conf)})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let v = json!({
        "source": source,
        "template": template,
        "ir": ir_path,
        "duration_s": round2(r.duration_s),
        "fps": round2(r.fps),
        "width": r.width,
        "height": r.height,
        "cuts_s": r.cuts_s.iter().map(|c| round2(*c)).collect::<Vec<_>>(),
        "shots": shots,
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
    )
}

pub(crate) fn template_stem(requested: Option<&str>, video_path: &str) -> Result<String, String> {
    if let Some(r) = requested {
        return film_name_stem(r);
    }
    let stem_raw = Path::new(video_path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut cleaned = String::new();
    for c in stem_raw.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            cleaned.push(c.to_ascii_lowercase());
        } else {
            cleaned.push('-');
        }
    }
    let cleaned = cleaned.trim_matches('-').to_string();
    if cleaned.is_empty() {
        return Err(
            "Could not derive a template name from the video file name; pass --as <name>.".into(),
        );
    }
    let candidate = if cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("template-{cleaned}")
    } else {
        cleaned
    };
    film_name_stem(&candidate)
}

/// Analyze an example video and write a reusable film template for it.
/// Returns (report JSON, template path). The template renders immediately;
/// camera positions are tuned starting points, not a copy of the source look.
pub(crate) fn ingest_video(
    video: &str,
    requested: Option<&str>,
    threshold: f64,
) -> Result<(String, String), String> {
    if !Path::new(video).is_file() {
        return Err(format!("Video file not found: {video}"));
    }
    if !have("ffmpeg") || !have("ffprobe") {
        return Err("ffmpeg and ffprobe not found on PATH".into());
    }
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --ingest from the project root (the folder with Cargo.toml)".into());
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
    let ir = ir::ir_from_report(&stem, video, &report);
    let ir_text = format!(
        "{}\n",
        serde_json::to_string_pretty(&ir).map_err(|e| e.to_string())?
    );
    fs::write(&ir_file, ir_text).map_err(|e| e.to_string())?;
    if let Err(e) = fs::write(&file, ir::template_from_ir(&ir)) {
        let _ = fs::remove_file(&ir_file);
        return Err(e.to_string());
    }
    Ok((
        report_json(
            video,
            &report,
            &file.display().to_string(),
            &ir_file.display().to_string(),
        ),
        file.display().to_string(),
    ))
}

pub(crate) fn write_template_from_ir(
    ir_path: &str,
    requested: Option<&str>,
) -> Result<String, String> {
    let text =
        fs::read_to_string(ir_path).map_err(|e| format!("could not read IR {ir_path}: {e}"))?;
    let doc: ir::IrDoc =
        serde_json::from_str(&text).map_err(|e| format!("bad IR {ir_path}: {e}"))?;
    if doc.version != 1 {
        return Err(format!(
            "unsupported IR version {} (expected 1)",
            doc.version
        ));
    }
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --from-ir from the project root (the folder with Cargo.toml)".into());
    }
    let stem = match requested {
        Some(r) => film_name_stem(r)?,
        None => film_name_stem(&doc.stem)?,
    };
    let file = dir.join(format!("{stem}.rs"));
    if file.exists() {
        return Err(format!(
            "Template '{stem}' already exists. Pick a new name with --as."
        ));
    }
    fs::write(&file, ir::template_from_ir(&doc)).map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

pub(crate) fn parse_blackdetect(text: &str) -> Vec<(f64, f64)> {
    text.lines()
        .filter_map(|l| {
            let s = l.find("black_start:")?;
            let e = l.find("black_end:")?;
            let sv: f64 = l[s + 12..].split_whitespace().next()?.parse().ok()?;
            let ev: f64 = l[e + 10..].split_whitespace().next()?.parse().ok()?;
            Some((sv, ev))
        })
        .collect()
}

pub(crate) fn detect_black_ranges(path: &str) -> Vec<(f64, f64)> {
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "info",
            "-i",
            path,
            "-vf",
            "blackdetect=d=0.5:pix_th=0.10",
            "-f",
            "null",
            "-",
        ])
        .output();
    match out {
        Ok(o) => parse_blackdetect(&String::from_utf8_lossy(&o.stderr)),
        Err(_) => Vec::new(),
    }
}
