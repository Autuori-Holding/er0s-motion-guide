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

#[derive(Clone, Debug, Default)]
pub(crate) struct AudioReport {
    pub(crate) present: bool,
    pub(crate) mean_db: Option<f64>,
    pub(crate) max_db: Option<f64>,
    pub(crate) silence: Vec<(f64, f64)>,
}

pub(crate) struct IngestReport {
    pub(crate) fps: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) duration_s: f64,
    pub(crate) cuts_s: Vec<f64>,
    pub(crate) shots: Vec<ShotAnalysis>,
    pub(crate) audio: AudioReport,
}

/// One-line description of what a shot shows and how it moves; feeds the JSON
/// report and VIDEO.md so a reader can rebuild the shot without the footage.
fn shot_description(sh: &ShotAnalysis) -> String {
    let subjects = if sh.subjects.is_empty() {
        "no subject detected".to_string()
    } else {
        let parts: Vec<String> = sh
            .subjects
            .iter()
            .take(4)
            .map(|b| {
                format!(
                    "pos=({:.2}, {:.2}, {:.2})m depth={:.1}m conf={:.2}",
                    b.centre[0], b.centre[1], b.centre[2], b.depth_m, b.conf
                )
            })
            .collect();
        parts.join("; ")
    };
    let palette = sh
        .palette
        .first()
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    format!(
        "{} with {} subject(s), luma {:.0}, lead palette {}, {}",
        sh.motion_label,
        sh.subjects.len(),
        sh.luma,
        palette,
        subjects
    )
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
        if den > 0.0 { num / den } else { 0.0 }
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
        audio: analyze_audio(path),
    })
}

pub(crate) fn report_json(
    source: &str,
    r: &IngestReport,
    template: &str,
    ir_path: &str,
    dry_run: bool,
    storyboard_dir: &str,
) -> String {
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
                "description": shot_description(s),
                "pan_px_s": round2(s.pan_px_s),
                "tilt_px_s": round2(s.tilt_px_s),
                "residual": round2(s.residual),
                "luma": round2(s.luma),
                "qa": s.qa,
                "subjects": s.subjects.iter().map(|b| serde_json::json!({"centre": b.centre, "size": b.size, "depth_m": round2(b.depth_m), "conf": round2(b.conf)})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let audio = json!({
        "present": r.audio.present,
        "mean_db": r.audio.mean_db.map(round2),
        "max_db": r.audio.max_db.map(round2),
        "silence": r.audio.silence.iter().map(|(a, b)| json!([round2(*a), round2(*b)])).collect::<Vec<_>>(),
    });
    let v = json!({
        "source": source,
        "template": template,
        "ir": ir_path,
        "dry_run": dry_run,
        "storyboard": storyboard_dir,
        "duration_s": round2(r.duration_s),
        "fps": round2(r.fps),
        "width": r.width,
        "height": r.height,
        "cuts_s": r.cuts_s.iter().map(|c| round2(*c)).collect::<Vec<_>>(),
        "audio": audio,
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

/// Options for ingest_video_opts. `dry_run` analyzes without writing the
/// template or the IR. `storyboard` writes storyboard.png and per-shot
/// strips under storyboard_dir (default renders/ingest-<stem>/). `tiles`
/// is (start_s, end_s, every_s) for a dense frame grid over one interval.
#[derive(Clone, Debug)]
pub(crate) struct IngestOpts<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) threshold: f64,
    pub(crate) dry_run: bool,
    pub(crate) storyboard: bool,
    pub(crate) storyboard_dir: Option<&'a str>,
    pub(crate) tiles: Option<(f64, f64, f64)>,
    pub(crate) video_md: Option<&'a str>,
}

impl<'a> IngestOpts<'a> {
    pub(crate) fn new(name: Option<&'a str>, threshold: f64) -> Self {
        IngestOpts {
            name,
            threshold,
            dry_run: false,
            storyboard: false,
            storyboard_dir: None,
            tiles: None,
            video_md: None,
        }
    }
}

/// Analyze an example video and write a reusable film template for it.
/// Returns (report JSON, template path), with an empty path on dry runs.
/// The template renders immediately; camera positions are tuned starting
/// points, not a copy of the source look.
pub(crate) fn ingest_video_opts(
    video: &str,
    opts: &IngestOpts,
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
    let stem = template_stem(opts.name, video)?;
    let file = dir.join(format!("{stem}.rs"));
    let ir_file = dir.join(format!("{stem}.ir.json"));
    if !opts.dry_run && (file.exists() || ir_file.exists()) {
        return Err(format!(
            "Template '{stem}' already exists. Pick a new name with --as."
        ));
    }
    let report = analyze_video(video, opts.threshold)?;
    let board_dir = if opts.storyboard || opts.tiles.is_some() {
        let d = match opts.storyboard_dir {
            Some(p) => PathBuf::from(p),
            None => Path::new("renders").join(format!("ingest-{stem}")),
        };
        write_storyboard(video, &report, &d, opts.tiles)?;
        d
    } else {
        PathBuf::new()
    };
    if let Some(md_path) = opts.video_md {
        let template_label = if opts.dry_run {
            "(dry run, no template written)".to_string()
        } else {
            file.display().to_string()
        };
        fs::write(md_path, video_md_report(video, &report, &template_label))
            .map_err(|e| e.to_string())?;
    }
    if opts.dry_run {
        return Ok((
            report_json(
                video,
                &report,
                "",
                "",
                true,
                &board_dir.display().to_string(),
            ),
            String::new(),
        ));
    }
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
            false,
            &board_dir.display().to_string(),
        ),
        file.display().to_string(),
    ))
}

pub(crate) fn ingest_video(
    video: &str,
    requested: Option<&str>,
    threshold: f64,
) -> Result<(String, String), String> {
    ingest_video_opts(video, &IngestOpts::new(requested, threshold))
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

/// True when ffprobe reports at least one audio stream.
pub(crate) fn has_audio_stream(path: &str) -> bool {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_streams",
            "-select_streams",
            "a",
            "-of",
            "json",
            path,
        ])
        .output();
    match out {
        Ok(o) => {
            let v: serde_json::Value =
                serde_json::from_str(&String::from_utf8_lossy(&o.stdout)).unwrap_or_default();
            v["streams"].as_array().is_some_and(|a| !a.is_empty())
        }
        Err(_) => false,
    }
}

pub(crate) fn parse_volumedetect(text: &str) -> (Option<f64>, Option<f64>) {
    let grab = |key: &str| -> Option<f64> {
        text.lines().find_map(|l| {
            let i = l.find(key)?;
            l[i + key.len()..]
                .split_whitespace()
                .next()?
                .parse::<f64>()
                .ok()
        })
    };
    (grab("mean_volume:"), grab("max_volume:"))
}

pub(crate) fn parse_silencedetect(text: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut pending: Option<f64> = None;
    for l in text.lines() {
        if let Some(i) = l.find("silence_start:") {
            if let Some(v) = l[i + 14..]
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
            {
                pending = Some(v);
            }
        } else if let Some(i) = l.find("silence_end:") {
            if let (Some(s), Some(v)) = (
                pending.take(),
                l[i + 12..]
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok()),
            ) {
                out.push((s, v));
            }
        }
    }
    out
}

/// Loudness and silence intervals for the audio track, in one ffmpeg pass.
/// A video without an audio stream reports present=false and no measures.
pub(crate) fn analyze_audio(path: &str) -> AudioReport {
    if !has_audio_stream(path) {
        return AudioReport::default();
    }
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "info",
            "-i",
            path,
            "-af",
            "volumedetect,silencedetect=noise=-50dB:d=0.5",
            "-f",
            "null",
            "-",
        ])
        .output();
    match out {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stderr).to_string();
            let (mean_db, max_db) = parse_volumedetect(&text);
            AudioReport {
                present: true,
                mean_db,
                max_db,
                silence: parse_silencedetect(&text),
            }
        }
        Err(_) => AudioReport {
            present: true,
            ..AudioReport::default()
        },
    }
}

/// Compose equally sized RGB tiles into one grid buffer with a dark gap.
/// Frames are (bytes, height); every frame shares the same width.
pub(crate) fn tile_frames(
    frames: &[(Vec<u8>, u32)],
    tile_w: u32,
    cols: usize,
    gap: u32,
) -> Vec<u8> {
    let cols = cols.max(1);
    let tile_h = frames.first().map(|f| f.1).unwrap_or(0);
    let rows = frames.len().div_ceil(cols).max(1);
    let w = cols as u32 * tile_w + (cols as u32 + 1) * gap;
    let h = rows as u32 * tile_h + (rows as u32 + 1) * gap;
    let mut out = vec![24u8; w as usize * h as usize * 3];
    for (i, (bytes, fh)) in frames.iter().enumerate() {
        let cx = gap + (i % cols) as u32 * (tile_w + gap);
        let cy = gap + (i / cols) as u32 * (tile_h + gap);
        let hh = (*fh).min(tile_h);
        for y in 0..hh {
            let src = y as usize * tile_w as usize * 3;
            let dst = ((cy + y) * w + cx) as usize * 3;
            let n = (tile_w as usize * 3).min(bytes.len().saturating_sub(src));
            if n > 0 && dst + n <= out.len() {
                out[dst..dst + n].copy_from_slice(&bytes[src..src + n]);
            }
        }
    }
    out
}

/// Encode one raw RGB24 buffer as a PNG through ffmpeg (no image crate).
pub(crate) fn encode_png_from_rgb(rgb: &[u8], w: u32, h: u32, out: &Path) -> Result<(), String> {
    use std::io::Write;
    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{w}x{h}"),
            "-i",
            "-",
            "-frames:v",
            "1",
            out.to_str().ok_or("storyboard path is not valid UTF-8")?,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(rgb)
            .map_err(|e| format!("could not write frame to ffmpeg: {e}"))?;
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    if !st.success() {
        return Err(format!("ffmpeg could not encode {}", out.display()));
    }
    Ok(())
}

/// Write storyboard.png (one mid frame per shot), shots/shot_NNN.png (first,
/// middle and last frame of each shot) and, on request, tiles.png (a dense
/// grid over one interval). Returns the directory as a string.
pub(crate) fn write_storyboard(
    path: &str,
    report: &IngestReport,
    out_dir: &Path,
    tiles: Option<(f64, f64, f64)>,
) -> Result<String, String> {
    let shots_dir = out_dir.join("shots");
    fs::create_dir_all(&shots_dir).map_err(|e| e.to_string())?;
    let tile_w = 320u32;
    let last_t = (report.duration_s - 1.0 / report.fps.max(1.0) - 0.01).max(0.0);
    let ct = |x: f64| x.clamp(0.0, last_t);
    let mut mids: Vec<(Vec<u8>, u32)> = Vec::new();
    for s in &report.shots {
        let span = (s.end_s - s.start_s).max(0.02);
        let mut strip: Vec<(Vec<u8>, u32)> = Vec::new();
        for fr in [0.05, 0.5, 0.95] {
            strip.push(grab_frame(
                path,
                ct(s.start_s + span * fr),
                tile_w,
                report.width,
                report.height,
                "rgb24",
            )?);
        }
        let strip_rgb = tile_frames(&strip, tile_w, 3, 4);
        let strip_h = strip.first().map(|f| f.1).unwrap_or(0);
        let strip_w = 3 * tile_w + 4 * 4;
        encode_png_from_rgb(
            &strip_rgb,
            strip_w,
            strip_h + 2 * 4,
            &shots_dir.join(format!("shot_{:03}.png", s.index)),
        )?;
        mids.push(strip[1].clone());
    }
    let cols = (mids.len() as f64).sqrt().ceil().max(1.0) as usize;
    let board_rgb = tile_frames(&mids, tile_w, cols, 6);
    let mid_h = mids.first().map(|f| f.1).unwrap_or(0);
    let rows = mids.len().div_ceil(cols).max(1);
    let board_w = cols as u32 * tile_w + (cols as u32 + 1) * 6;
    let board_h = rows as u32 * mid_h + (rows as u32 + 1) * 6;
    encode_png_from_rgb(
        &board_rgb,
        board_w,
        board_h,
        &out_dir.join("storyboard.png"),
    )?;
    if let Some((a, b, every)) = tiles {
        let mut frames: Vec<(Vec<u8>, u32)> = Vec::new();
        let mut t = a;
        while t <= b && frames.len() < 64 {
            frames.push(grab_frame(
                path,
                ct(t),
                tile_w,
                report.width,
                report.height,
                "rgb24",
            )?);
            t += every;
        }
        if frames.is_empty() {
            return Err("tiles interval produced no frames".into());
        }
        let tiles_rgb = tile_frames(&frames, tile_w, 4, 6);
        let fh = frames.first().map(|f| f.1).unwrap_or(0);
        let trows = frames.len().div_ceil(4).max(1) as u32;
        encode_png_from_rgb(
            &tiles_rgb,
            4 * tile_w + 5 * 6,
            trows * fh + (trows + 1) * 6,
            &out_dir.join("tiles.png"),
        )?;
    }
    Ok(out_dir.display().to_string())
}

/// Open VIDEO.md scaffold for a reference video: measured facts first, then
/// per-shot prompt slots for an agent to fill from the storyboard strips.
pub(crate) fn video_md_report(source: &str, r: &IngestReport, template: &str) -> String {
    let mut s = String::new();
    s.push_str(&format!("# VIDEO.md - {source}\n\n"));
    s.push_str(&format!("Source: `{source}`\n\n"));
    s.push_str(&format!("Template: `{template}`\n\n"));
    s.push_str(&format!(
        "- duration: {:.2} s\n- fps: {:.2}\n- size: {}x{}\n- cuts: {}\n",
        r.duration_s,
        r.fps,
        r.width,
        r.height,
        r.cuts_s.len()
    ));
    s.push_str("\n## Audio\n\n");
    if r.audio.present {
        let mean = r
            .audio
            .mean_db
            .map(|v| format!("{v:.1} dB"))
            .unwrap_or_else(|| "unknown".into());
        let max = r
            .audio
            .max_db
            .map(|v| format!("{v:.1} dB"))
            .unwrap_or_else(|| "unknown".into());
        s.push_str(&format!("- mean volume: {mean}\n- max volume: {max}\n"));
        if r.audio.silence.is_empty() {
            s.push_str("- silence: none at -50 dB for 0.5 s or longer\n");
        } else {
            s.push_str("- silence intervals:\n");
            for (a, b) in &r.audio.silence {
                s.push_str(&format!("  - {a:.2} to {b:.2} s\n"));
            }
        }
    } else {
        s.push_str("- no audio stream\n");
    }
    s.push_str("\n## Shots\n");
    for sh in &r.shots {
        s.push_str(&format!(
            "\n### Shot {} - {:.2} to {:.2} s ({} frames)\n\n",
            sh.index, sh.start_s, sh.end_s, sh.frames
        ));
        s.push_str(&format!("- motion: {}\n", sh.motion_label));
        s.push_str(&format!("- palette: {}\n", sh.palette.join(", ")));
        s.push_str(&format!("- luma: {:.1}\n", sh.luma));
        s.push_str(&format!("- subject estimates: {}\n", sh.subjects.len()));
        s.push_str(&format!("- description: {}\n", shot_description(sh)));
        if !sh.qa.is_empty() {
            s.push_str(&format!("- qa: {}\n", sh.qa.join(", ")));
        }
        s.push_str("- image_prompt: TODO describe the first frame of this shot from shots/shot_");
        s.push_str(&format!("{:03}.png (left strip frame)\n", sh.index));
        s.push_str("- video_prompt: TODO describe the motion across the three strip frames\n");
    }
    s
}
