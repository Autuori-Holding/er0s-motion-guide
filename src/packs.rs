//! Shot packs, contact sheets, top-down maps.
#![allow(unused_imports)]

use crate::*;

pub(crate) fn pack_readme(
    film_name: &str,
    seconds: f64,
    shot_count: usize,
    w: usize,
    h: usize,
) -> String {
    let mut lines: Vec<String> = vec![
        "AI video reference pack".to_string(),
        format!(
            "{film_name}: {shot_count} shot{}, {seconds:.2} s, {w}x{h}.",
            if shot_count == 1 { "" } else { "s" }
        ),
        String::new(),
        "- reference.mp4: put this in your video tool's Video Reference slot".to_string(),
        "  (Seedance 2.5 on Krea, Artlist, fal, BytePlus...). It is your previs".to_string(),
        "  with most detail taken out on purpose:".to_string(),
        format!(
            "  in every {} frames, {} frame is a light mosaic and the rest keep playing",
            cozy::BLURMOVE_CYCLE, cozy::BLURMOVE_ON
        ),
        "  under a heavy blur. The model keeps the camera, the cuts and the".to_string(),
        "  blocking, and fills the look and the in-between motion itself, so the".to_string(),
        "  grey mannequins and their stiff poses do not come back.".to_string(),
        String::new(),
        "Do not sharpen or replace it with the plain previs export: the model".to_string(),
        "copies whatever the reference shows frame by frame.".to_string(),
        String::new(),
        "- prompt.txt: paste it as the prompt. It names each shot's camera move,".to_string(),
        "  the cuts and the cast, and who and what is in frame: where, how big,".to_string(),
        "  when it enters or leaves and which way it moves, all read from your".to_string(),
        "  scene. @vid1 is this video.".to_string(),
        "- scene-facts.json: the same facts as data (cuts, camera, cast and what is in frame per shot).".to_string(),
    ];
    if seconds > cozy::REFERENCE_MAX_SECONDS {
        lines.push(format!(
            "\nNote: the timeline is longer than {} s, the Seedance 2.5 reference limit. Trim it before uploading.",
            cozy::REFERENCE_MAX_SECONDS
        ));
    }
    lines.join("\n") + "\n"
}

/// OpenTimelineIO cut list as plain JSON (no OTIO library). Shots are
/// contiguous in this engine, so gaps cannot occur; overlap is an error.
pub(crate) fn build_otio(
    film_name: &str,
    film: &film::Film,
    fmt: &render::Format,
) -> Result<String, String> {
    use serde_json::json;
    let fps = film.fps;
    let starts = shot_starts(film);
    let mut children: Vec<serde_json::Value> = Vec::new();
    let mut reached: u32 = 0;
    for (i, shot) in film.shots.iter().enumerate() {
        let start = starts[i];
        let end = start + shot.length;
        if start < reached {
            return Err(format!("Shot {} overlaps an earlier shot", shot.name));
        }
        if start > reached {
            children.push(json!({
                "OTIO_SCHEMA": "Gap.1", "effects": [], "markers": [], "enabled": true,
                "metadata": {}, "name": format!("Gap {}-{}", reached, start - 1),
                "source_range": {"OTIO_SCHEMA": "TimeRange.1",
                    "duration": {"OTIO_SCHEMA": "RationalTime.1", "rate": fps, "value": start - reached},
                    "start_time": {"OTIO_SCHEMA": "RationalTime.1", "rate": fps, "value": 0}},
            }));
        }
        let (cam, faces) = render::sample(film, start, 0, false, fmt, render::MAX_TRIANGLES)?;
        let focal_mm = cam.focal * 36.0 / fmt.w.max(fmt.h) as f64;
        let vert_ap = 36.0 * fmt.h as f64 / fmt.w.max(fmt.h) as f64;
        let mut groups: Vec<(u32, [f64; 3], [f64; 3])> = Vec::new();
        for f in &faces {
            for p in [f.a, f.b, f.c] {
                match groups.iter_mut().find(|g| g.0 == f.group) {
                    Some(g) => {
                        g.1 = [g.1[0].min(p.x), g.1[1].min(p.y), g.1[2].min(p.z)];
                        g.2 = [g.2[0].max(p.x), g.2[1].max(p.y), g.2[2].max(p.z)];
                    }
                    None => groups.push((f.group, [p.x, p.y, p.z], [p.x, p.y, p.z])),
                }
            }
        }
        groups.sort_by_key(|g| g.0);
        let groups_v: Vec<serde_json::Value> = groups.iter()
            .map(|g| json!({"group": g.0, "min": [g.1[0], g.1[1], g.1[2]], "max": [g.2[0], g.2[1], g.2[2]]}))
            .collect();
        children.push(json!({
            "OTIO_SCHEMA": "Clip.1", "effects": [], "markers": [], "enabled": true, "name": shot.name,
            "source_range": {"OTIO_SCHEMA": "TimeRange.1",
                "duration": {"OTIO_SCHEMA": "RationalTime.1", "rate": fps, "value": shot.length},
                "start_time": {"OTIO_SCHEMA": "RationalTime.1", "rate": fps, "value": 0}},
            "media_reference": {"OTIO_SCHEMA": "MissingReference.1", "available_range": null, "metadata": {}, "name": null},
            "metadata": {"er0s-motion-guide": {
                "camera": {"eye": [cam.eye.x, cam.eye.y, cam.eye.z], "focal_mm": focal_mm},
                "lens": {"focal_mm": focal_mm, "vertical_aperture_mm": vert_ap},
                "range": {"start_frame": start, "end_frame": end - 1, "fps": fps},
                "blocking": {"groups": groups_v},
            }},
        }));
        reached = end;
    }
    let timeline = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": format!("{film_name} Cut List"),
        "metadata": {"er0s-motion-guide": {"metersPerUnit": 1, "upAxis": "Y", "fps": fps, "startTimecode": "00:00:00:00"}},
        "global_start_time": {"OTIO_SCHEMA": "RationalTime.1", "rate": fps, "value": 0},
        "tracks": {"OTIO_SCHEMA": "Stack.1", "effects": [], "markers": [], "enabled": true,
            "metadata": {}, "name": "tracks", "source_range": null, "children": [{
            "OTIO_SCHEMA": "Track.1", "name": "Shots", "kind": "Video", "enabled": true,
            "effects": [], "markers": [], "metadata": {}, "source_range": null, "children": children,
        }]},
    });
    Ok(format!(
        "{}\n",
        serde_json::to_string_pretty(&timeline).map_err(|e| e.to_string())?
    ))
}

/// Extract first/last PNG stills per shot from the rendered MP4 (ffmpeg select filter).
pub(crate) fn extract_stills(
    film: &film::Film,
    fmt: &render::Format,
    movie: &str,
    first: u32,
    count: u32,
) -> Result<(), String> {
    let starts = shot_starts(film);
    let dir = Path::new(movie)
        .parent()
        .map(|p| p.join("stills"))
        .unwrap_or_else(|| PathBuf::from("stills"));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let range_end = first + count;
    for (i, shot) in film.shots.iter().enumerate() {
        let s0 = starts[i];
        let s1 = s0 + shot.length;
        if s1 <= first || s0 >= range_end {
            continue;
        }
        let lo = s0.max(first);
        let hi = (s1 - 1).min(range_end - 1);
        for (label, frame) in [("first", lo), ("last", hi)] {
            let rel = frame - first;
            let file = dir.join(format!("shot-{}-{label}.png", i + 1));
            let filt = format!("select='eq(n\\,{rel})'");
            let st = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    movie,
                    "-vf",
                    &filt,
                    "-frames:v",
                    "1",
                    "-fps_mode",
                    "vfr",
                ])
                .arg(&file)
                .status()
                .map_err(|e| e.to_string())?;
            if !st.success() {
                return Err(format!("stills extraction failed at frame {frame}"));
            }
        }
        let (cam, _) = render::sample(film, lo, 0, false, fmt, render::MAX_TRIANGLES)?;
        let focal = cam.focal * 36.0 / fmt.w.max(fmt.h) as f64;
        let cj = format!(
            "{{\n  \"shot\": {},\n  \"title\": \"{}\",\n  \"frame\": {},\n  \"fps\": {},\n  \"eye\": [{:.3}, {:.3}, {:.3}],\n  \"focal_mm\": {:.2}\n}}\n",
            i + 1,
            json_escape(shot.name),
            lo,
            film.fps,
            cam.eye.x,
            cam.eye.y,
            cam.eye.z,
            focal
        );
        fs::write(dir.join(format!("shot-{}-camera.json", i + 1)), cj)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Top-down SVG map: camera paths per shot over the plaza grid.
pub(crate) fn build_svg_map(film: &film::Film, fmt: &render::Format) -> Result<String, String> {
    let facts = shot_facts(film, fmt)?;
    let (hx, hz) = (20.0f64, 16.0f64);
    let (sw, sh, m) = (880.0f64, 720.0f64, 40.0f64);
    let px = |x: f64| m + (x + hx) / (2.0 * hx) * (sw - 2.0 * m);
    let pz = |z: f64| m + (z + hz) / (2.0 * hz) * (sh - 2.0 * m);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{sw}\" height=\"{sh}\" viewBox=\"0 0 {sw} {sh}\">\n"
    );
    s += "<rect width=\"100%\" height=\"100%\" fill=\"#20242a\"/>\n";
    let mut gx = -16.0;
    while gx <= 16.0 {
        s += &format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#39414d\" stroke-width=\"1\"/>\n",
            px(gx),
            pz(-hz),
            px(gx),
            pz(hz)
        );
        gx += 4.0;
    }
    let mut gz = -12.0;
    while gz <= 12.0 {
        s += &format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#39414d\" stroke-width=\"1\"/>\n",
            px(-hx),
            pz(gz),
            px(hx),
            pz(gz)
        );
        gz += 4.0;
    }
    s += &format!(
        "<ellipse cx=\"{:.1}\" cy=\"{:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" fill=\"none\" stroke=\"#8a93a3\" stroke-width=\"2\"/>\n",
        px(0.0),
        pz(0.0),
        (px(3.4) - px(0.0)).abs(),
        (pz(3.4) - pz(0.0)).abs()
    );
    let palette = ["#e75a27", "#2ea6a0", "#f2b33d", "#7ac74f", "#c74b9e"];
    let starts = shot_starts(film);
    for (i, shot) in film.shots.iter().enumerate() {
        let col = palette[i % palette.len()];
        let mut pts = String::new();
        for k in 0..5 {
            let fr = starts[i] + (shot.length.saturating_sub(1) * k / 4);
            let (cam, _) = render::sample(film, fr, 0, false, fmt, render::MAX_TRIANGLES)?;
            pts += &format!("{:.1},{:.1} ", px(cam.eye.x), pz(cam.eye.z));
        }
        s += &format!(
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"3\"/>\n",
            pts.trim(),
            col
        );
        let f = &facts[i];
        s += &format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"10\" height=\"10\" fill=\"{}\" stroke=\"#f5f2ea\" stroke-width=\"1.5\"/>\n",
            px(f.subject_center[0]) - 5.0,
            pz(f.subject_center[2]) - 5.0,
            col
        );
        s += &format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"#f5f2ea\" font-family=\"monospace\" font-size=\"15\">{}. {}</text>\n",
            px(f.eye[0]) + 8.0,
            pz(f.eye[2]) - 8.0,
            i + 1,
            xml_escape(&f.title)
        );
    }
    s += "</svg>\n";
    Ok(s)
}

/// Per-shot reference packs: first/last PNG, camera.json, prompt.txt, README.txt and a stored zip.
pub(crate) fn extract_shot_packs(
    film: &film::Film,
    fmt: &render::Format,
    movie: &str,
    first: u32,
    count: u32,
    style: Option<&str>,
) -> Result<(), String> {
    let starts = shot_starts(film);
    let base = Path::new(movie)
        .parent()
        .map(|p| p.join("shot-packs"))
        .unwrap_or_else(|| PathBuf::from("shot-packs"));
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let range_end = first + count;
    let facts = shot_facts(film, fmt)?;
    for (i, shot) in film.shots.iter().enumerate() {
        let s0 = starts[i];
        let s1 = s0 + shot.length;
        if s1 <= first || s0 >= range_end {
            continue;
        }
        let lo = s0.max(first);
        let hi = (s1 - 1).min(range_end - 1);
        let folder = cozy::keyframe_pack_folder(i + 1, shot.name);
        let dir = base.join(&folder);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (label, frame) in [("first", lo), ("last", hi)] {
            let rel = frame - first;
            let filt = format!("select='eq(n\\,{rel})'");
            let file = dir.join(format!("{label}.png"));
            let st = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    movie,
                    "-vf",
                    &filt,
                    "-frames:v",
                    "1",
                    "-fps_mode",
                    "vfr",
                ])
                .arg(&file)
                .status()
                .map_err(|e| e.to_string())?;
            if !st.success() {
                return Err(format!(
                    "shot-pack still extraction failed at frame {frame}"
                ));
            }
        }
        let f = &facts[i];
        let cj = format!(
            "{{\n  \"shot\": {},\n  \"title\": \"{}\",\n  \"startFrame\": {},\n  \"endFrame\": {},\n  \"frame\": {},\n  \"fps\": {},\n  \"eye\": [{:.3}, {:.3}, {:.3}],\n  \"focal_mm\": {:.2},\n  \"size\": \"{}\",\n  \"view\": \"{}\",\n  \"level\": \"{}\"\n}}\n",
            f.index,
            json_escape(&f.title),
            s0,
            s1 - 1,
            lo,
            film.fps,
            f.eye[0],
            f.eye[1],
            f.eye[2],
            f.focal_mm,
            json_escape(&f.size_name),
            json_escape(&f.view),
            f.level
        );
        fs::write(dir.join("camera.json"), cj).map_err(|e| e.to_string())?;
        fs::write(
            dir.join("prompt.txt"),
            format!(
                "{}\n",
                prompt_text(std::slice::from_ref(f), film.fps, style)
            ),
        )
        .map_err(|e| e.to_string())?;
        let rd =
            cozy::keyframe_pack_readme(i + 1, shot.name, film.fps, s0, s1 - 1, true, false, "mp4");
        fs::write(dir.join("README.txt"), rd).map_err(|e| e.to_string())?;
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for name in [
            "first.png",
            "last.png",
            "camera.json",
            "prompt.txt",
            "README.txt",
        ] {
            let data = fs::read(dir.join(name)).map_err(|e| e.to_string())?;
            entries.push((format!("{folder}/{name}"), data));
        }
        fs::write(
            base.join(cozy::keyframe_pack_name(i + 1, shot.name)),
            stored_zip(&entries),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Tile the per-shot first-frame stills into one contact-sheet PNG (640x360 cells, 3 columns).
pub(crate) fn make_contact_sheet(
    film: &film::Film,
    movie: &str,
    first: u32,
    count: u32,
) -> Result<(), String> {
    let starts = shot_starts(film);
    let dir = Path::new(movie)
        .parent()
        .map(|p| p.join("stills"))
        .unwrap_or_else(|| PathBuf::from("stills"));
    let range_end = first + count;
    let mut pngs: Vec<PathBuf> = Vec::new();
    for (i, shot) in film.shots.iter().enumerate() {
        let s0 = starts[i];
        let s1 = s0 + shot.length;
        if s1 <= first || s0 >= range_end {
            continue;
        }
        pngs.push(dir.join(format!("shot-{}-first.png", i + 1)));
    }
    if pngs.is_empty() {
        return Err("contact sheet: no stills".into());
    }
    let cols = 3usize;
    let rows = pngs.len().div_ceil(cols);
    let total = rows * cols;
    let mut args: Vec<String> = vec!["-y".into(), "-v".into(), "error".into()];
    for p in &pngs {
        args.push("-i".into());
        args.push(p.to_string_lossy().to_string());
    }
    for _ in pngs.len()..total {
        args.push("-f".into());
        args.push("lavfi".into());
        args.push("-i".into());
        args.push("color=c=black:s=640x360".into());
    }
    let mut filt = String::new();
    for i in 0..total {
        filt += &format!("[{i}:v]scale=640:360[v{i}];");
    }
    if rows == 1 {
        for i in 0..total {
            filt += &format!("[v{i}]");
        }
        filt += &format!("hstack=inputs={total}[out]");
    } else {
        for r in 0..rows {
            for c in 0..cols {
                filt += &format!("[v{}]", r * cols + c);
            }
            filt += &format!("hstack=inputs={cols}[row{r}];");
        }
        for r in 0..rows {
            filt += &format!("[row{r}]");
        }
        filt += &format!("vstack=inputs={rows}[out]");
    }
    let out_path = Path::new(movie)
        .parent()
        .map(|p| p.join("contact-sheet.png"))
        .unwrap_or_else(|| PathBuf::from("contact-sheet.png"));
    args.push("-filter_complex".into());
    args.push(filt);
    args.push("-map".into());
    args.push("[out]".into());
    args.push("-frames:v".into());
    args.push("1".into());
    args.push(out_path.to_string_lossy().to_string());
    let st = Command::new("ffmpeg")
        .args(&args)
        .status()
        .map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("contact sheet generation failed".into());
    }
    Ok(())
}
