//! Command-line parsing and the run() orchestration.
#![allow(unused_imports)]

use crate::*;

/// Frame range for `--shot N` with an optional `--frames` limit inside the shot.
pub(crate) fn range_for_shot(
    film: &film::Film,
    n: u32,
    frames: Option<u32>,
    start: Option<u32>,
) -> Result<(u32, u32), String> {
    if start.is_some() {
        return Err("--start cannot be combined with --shot".into());
    }
    if n < 1 || n as usize > film.shots.len() {
        return Err("Shot number out of range (starts at 1)".into());
    }
    let first: u32 = film.shots[..n as usize - 1].iter().map(|s| s.length).sum();
    let shot_len = film.shots[n as usize - 1].length;
    let count = match frames {
        Some(f) if f >= 1 && f <= shot_len => f,
        Some(_) => return Err("Check frame range".into()),
        None => shot_len,
    };
    Ok((first, count))
}

/// File/film-safe name from a project title.
pub(crate) fn slug_title(title: &str) -> String {
    let mut out = String::new();
    let mut last_us = false;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_us = false;
        } else if !last_us && !out.is_empty() {
            out.push('_');
            last_us = true;
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "project".to_string()
    } else {
        out
    }
}

pub(crate) fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    // `edit` is its own command: a local preview server, not a render.
    if args.first().map(|s| s.as_str()) == Some("edit") {
        return crate::editor::command(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("bonedry") {
        return crate::bonedry::command(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("shorts") {
        return crate::shorts_gen::command(&args[1..]);
    }
    let all = films::all();
    let (mut name, mut shot, mut start, mut frames) =
        (None::<String>, None::<u32>, None::<u32>, None::<u32>);
    let (mut pass, mut out, mut info, mut list, mut check) =
        ("shaded".to_string(), None::<String>, false, false, false);
    let mut mcp_http_port: Option<u16> = None;
    let mut renderer = "auto".to_string();
    let mut newname = None::<String>;
    let mut assets = false;
    let mut eo = EncoderOpts {
        encoder: "x264".into(),
        x264_preset: "veryfast".into(),
        crf: "18".into(),
        nv_preset: "p7".into(),
        nv_cq: "18".into(),
        nv_tune: "hq".into(),
        vk_qp: "20".into(),
    };
    let mut backend_arg = "auto".to_string();
    let (mut shadows, mut shadow_res) = ("plane".to_string(), "2048".to_string());
    let mut vram_gb: Option<f64> = None;
    let (
        mut pack,
        mut stills,
        mut describe,
        mut prompt_only,
        mut mcp_mode,
        mut pass_explicit,
        mut grade,
    ) = (false, false, false, false, false, false, false);
    let mut otio_path: Option<String> = None;
    let mut usd_path: Option<String> = None;
    let mut take_path: Option<String> = None;
    let mut rig = "x-bot-tpose".to_string();
    let mut placement_arg: Option<String> = None;
    let mut aspect: Option<String> = None;
    let mut depth_curve: Option<String> = None;
    let mut depth_range_arg: Option<String> = None;
    let mut style: Option<String> = None;
    let mut edit_path: Option<String> = None;
    let mut direct_brief: Option<String> = None;
    let mut project_path: Option<String> = None;
    let mut gltf_path: Option<String> = None;
    let mut project_out: Option<String> = None;
    let mut voices_flag = false;
    let mut commercial = false;
    let mut shorts_qa = false;
    let mut bloom: f64 = 0.0;
    let mut bloom_threshold: f64 = 0.68;
    let mut bloom_radius: f64 = 2.5;
    let mut fog: f64 = 0.0;
    let mut dof_focus: Option<f64> = None;
    let mut dof_strength: f64 = 0.6;
    let mut godrays: Option<f64> = None;
    let mut flat = false;
    let mut subtitles: Option<String> = None;
    let mut lut_path: Option<String> = None;
    let mut reproduce_path: Option<String> = None;
    let mut from_ir_path: Option<String> = None;
    let mut reproduce_rounds: u32 = 3;
    let mut ingest_path: Option<String> = None;
    let mut ingest_as: Option<String> = None;
    let mut scene_threshold: f64 = 0.4;
    let (mut dry_run, mut storyboard_flag) = (false, false);
    let mut storyboard_dir: Option<String> = None;
    let mut video_md: Option<String> = None;
    let (mut tiles_start, mut tiles_end, mut tiles_every) = (None::<f64>, None::<f64>, None::<f64>);
    let mut compare: Option<String> = None;
    let mut map_path: Option<String> = None;
    let (mut burnin, mut score_flag, mut shot_packs, mut contact_sheet) =
        (false, false, false, false);
    let (mut preset, mut size, mut scale) = (None::<String>, None::<String>, 1.0f64);
    let mut ss: u32 = 1;
    let (mut fps_arg, mut safe_zones, mut audio, mut social) =
        (None::<u32>, false, None::<String>, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or(format!("{what} needs a value"));
        match a.as_str() {
            "--shot" => shot = Some(val("--shot")?.parse().map_err(|_| "Bad --shot")?),
            "--start" => start = Some(val("--start")?.parse().map_err(|_| "Bad --start")?),
            "--frames" => frames = Some(val("--frames")?.parse().map_err(|_| "Bad --frames")?),
            "--pass" => {
                pass = val("--pass")?;
                pass_explicit = true;
            }
            "--renderer" => renderer = val("--renderer")?,
            "--out" => out = Some(val("--out")?),
            "--new" => newname = Some(val("--new")?),
            "--nv" => eo.encoder = "nvenc".into(),
            "--encoder" => eo.encoder = val("--encoder")?,
            "--x264-preset" => eo.x264_preset = val("--x264-preset")?,
            "--crf" => eo.crf = val("--crf")?,
            "--vk-qp" => eo.vk_qp = val("--vk-qp")?,
            "--backend" => backend_arg = val("--backend")?,
            "--shadows" => shadows = val("--shadows")?,
            "--preset" => preset = Some(val("--preset")?),
            "--size" => size = Some(val("--size")?),
            "--scale" => scale = val("--scale")?.parse().map_err(|_| "Bad --scale")?,
            "--ss" => ss = val("--ss")?.parse().map_err(|_| "Bad --ss")?,
            "--fps" => fps_arg = Some(val("--fps")?.parse().map_err(|_| "Bad --fps")?),
            "--safe-zones" => safe_zones = true,
            "--audio" => audio = Some(val("--audio")?),
            "--social" => social = true,
            "--grade" => grade = true,
            "--style" => style = Some(val("--style")?),
            "--bloom" => {
                bloom = val("--bloom")?.parse().map_err(|_| "Bad --bloom")?;
                if !(0.0..=8.0).contains(&bloom) {
                    return Err("--bloom must be from 0 to 8".into());
                }
            }
            "--bloom-threshold" => {
                bloom_threshold = val("--bloom-threshold")?
                    .parse()
                    .map_err(|_| "Bad --bloom-threshold")?;
            }
            "--bloom-radius" => {
                bloom_radius = val("--bloom-radius")?
                    .parse()
                    .map_err(|_| "Bad --bloom-radius")?;
            }
            "--fog" => {
                fog = val("--fog")?.parse().map_err(|_| "Bad --fog")?;
                if !(0.0..=1.0).contains(&fog) {
                    return Err("--fog must be from 0 to 1".into());
                }
            }
            "--dof" => {
                let v: f64 = val("--dof")?.parse().map_err(|_| "Bad --dof")?;
                if !(0.05..=200.0).contains(&v) || !v.is_finite() {
                    return Err("--dof must be from 0.05 to 200 metres".into());
                }
                dof_focus = Some(v);
            }
            "--dof-strength" => {
                let v: f64 = val("--dof-strength")?
                    .parse()
                    .map_err(|_| "Bad --dof-strength")?;
                if !(0.0..=1.0).contains(&v) || !v.is_finite() {
                    return Err("--dof-strength must be from 0 to 1".into());
                }
                dof_strength = v;
            }
            "--godrays" => {
                let g: f64 = val("--godrays")?.parse().map_err(|_| "Bad --godrays")?;
                if !(0.0..=3.0).contains(&g) {
                    return Err("--godrays must be from 0 to 3".into());
                }
                godrays = Some(g);
            }
            "--flat" => flat = true,
            "--subtitles" => subtitles = Some(val("--subtitles")?),
            "--lut" => lut_path = Some(val("--lut")?),
            "--shadow-res" => shadow_res = val("--shadow-res")?,
            "--vram-gb" => {
                let v: f64 = val("--vram-gb")?.parse().map_err(|_| "Bad --vram-gb")?;
                if !(v > 0.0 && v <= 256.0) {
                    return Err("--vram-gb must be from 0.1 to 256 GB".into());
                }
                vram_gb = Some(v);
            }
            "--pack" => pack = true,
            "--stills" => stills = true,
            "--describe" => describe = true,
            "--prompt" => prompt_only = true,
            "--mcp" => mcp_mode = true,
            "--mcp-http" => {
                let port: u16 = val("--mcp-http")?
                    .parse()
                    .map_err(|_| "Bad --mcp-http port")?;
                if port == 0 {
                    return Err("--mcp-http port must be 1..=65535".into());
                }
                mcp_http_port = Some(port);
            }
            "--compare" => compare = Some(val("--compare")?),
            "--burnin" => burnin = true,
            "--score" => score_flag = true,
            "--shot-packs" => shot_packs = true,
            "--contact-sheet" => contact_sheet = true,
            "--map" => map_path = Some(val("--map")?),
            "--ingest" => ingest_path = Some(val("--ingest")?),
            "--as" => ingest_as = Some(val("--as")?),
            "--scene-threshold" => {
                let v: f64 = val("--scene-threshold")?
                    .parse()
                    .map_err(|_| "Bad --scene-threshold")?;
                if !(0.05..=0.95).contains(&v) {
                    return Err("--scene-threshold must be from 0.05 to 0.95".into());
                }
                scene_threshold = v;
            }
            "--dry-run" => dry_run = true,
            "--storyboard" => storyboard_flag = true,
            "--storyboard-dir" => storyboard_dir = Some(val("--storyboard-dir")?),
            "--video-md" => video_md = Some(val("--video-md")?),
            "--tiles-start" => {
                tiles_start = Some(
                    val("--tiles-start")?
                        .parse()
                        .map_err(|_| "Bad --tiles-start")?,
                )
            }
            "--tiles-end" => {
                tiles_end = Some(val("--tiles-end")?.parse().map_err(|_| "Bad --tiles-end")?)
            }
            "--tiles-every" => {
                tiles_every = Some(
                    val("--tiles-every")?
                        .parse()
                        .map_err(|_| "Bad --tiles-every")?,
                )
            }
            "--reproduce" => reproduce_path = Some(val("--reproduce")?),
            "--from-ir" => from_ir_path = Some(val("--from-ir")?),
            "--rounds" => {
                reproduce_rounds = val("--rounds")?.parse().map_err(|_| "Bad --rounds")?
            }
            "--otio" => otio_path = Some(val("--otio")?),
            "--usd" => usd_path = Some(val("--usd")?),
            "--take" => take_path = Some(val("--take")?),
            "--rig" => rig = val("--rig")?,
            "--placement" => placement_arg = Some(val("--placement")?),
            "--aspect" => aspect = Some(val("--aspect")?),
            "--depth-curve" => depth_curve = Some(val("--depth-curve")?),
            "--depth-range" => depth_range_arg = Some(val("--depth-range")?),
            "--edit" => edit_path = Some(val("--edit")?),
            "--direct" => direct_brief = Some(val("--direct")?),
            "--project" => project_path = Some(val("--project")?),
            "--gltf" => gltf_path = Some(val("--gltf")?),
            "--project-out" => project_out = Some(val("--project-out")?),
            "--voices" => voices_flag = true,
            "--commercial" => commercial = true,
            "--shorts-qa" => shorts_qa = true,
            "--assets" => assets = true,
            "--nv-preset" => eo.nv_preset = val("--nv-preset")?,
            "--nv-cq" => eo.nv_cq = val("--nv-cq")?,
            "--nv-tune" => eo.nv_tune = val("--nv-tune")?,
            "--info" => info = true,
            "--list" => list = true,
            "--check" => check = true,
            s if s.starts_with("--") => return Err(format!("Unknown option {s}")),
            s => {
                if name.is_some() {
                    return Err(format!(
                        "Unexpected argument '{s}': film already given as '{}'",
                        name.as_deref().unwrap_or_default()
                    ));
                }
                name = Some(s.to_string());
            }
        }
    }
    let active_style: Option<&str> = match style.as_deref() {
        Some(s) => Some(match style_vf(s) {
            Some(_) => s,
            None => {
                return Err(format!(
                    "Unknown style '{s}' (warm, noir, pop, soft, poster, blueprint, cosmic)"
                ));
            }
        }),
        None if grade => Some("warm"),
        None => None,
    };
    if let Some(a) = &aspect {
        if cozy::aspect_preset(a).is_none() {
            return Err(format!(
                "Unknown aspect '{a}' (16:9, 2.39:1, 9:16, 1:1, 4:3, 12:7, fal 480P)"
            ));
        }
    }
    if let Some(c) = &depth_curve {
        if !matches!(c.as_str(), "linear" | "inverse" | "log" | "ratio") {
            return Err(format!(
                "Unknown depth curve '{c}' (linear, inverse, log, ratio)"
            ));
        }
    }
    let depth_range: Option<(f64, f64)> = match &depth_range_arg {
        Some(s) => {
            let (a, b) = s
                .split_once(',')
                .ok_or("--depth-range must look like 0.1,40")?;
            let near: f64 = a.trim().parse().map_err(|_| "Bad --depth-range")?;
            let far: f64 = b.trim().parse().map_err(|_| "Bad --depth-range")?;
            if !(near > 0.0 && far > near && far.is_finite()) {
                return Err("--depth-range needs 0 < near < far".into());
            }
            Some((near, far))
        }
        None => None,
    };
    if mcp_mode {
        return run_mcp(all);
    }
    if let Some(port) = mcp_http_port {
        return run_mcp_http(port, all);
    }
    if let Some(spec_file) = &take_path {
        let text = fs::read_to_string(spec_file)
            .map_err(|e| format!("Could not read spec {spec_file}: {e}"))?;
        let spec: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("Bad spec JSON: {e}"))?;
        let placement = motion3::parse_placement(placement_arg.as_deref().unwrap_or("0,0,0,0"))?;
        let take = motion3::compile_take(&spec, &rig, placement)?;
        let path = out.clone().unwrap_or_else(|| "take.json".to_string());
        if let Some(dir) = Path::new(&path).parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        let body = serde_json::to_string_pretty(&take).map_err(|e| e.to_string())?;
        fs::write(&path, format!("{body}\n")).map_err(|e| e.to_string())?;
        let frames = take["frameCount"].as_u64().unwrap_or(0);
        let bones = take["bones"].as_array().map(|a| a.len()).unwrap_or(0);
        eprintln!("Take: {path} ({frames} frames, {bones} bones, rig {rig})");
        return Ok(());
    }
    let ingest_extras = dry_run
        || storyboard_flag
        || storyboard_dir.is_some()
        || video_md.is_some()
        || tiles_start.is_some()
        || tiles_end.is_some()
        || tiles_every.is_some();
    if ingest_extras && ingest_path.is_none() {
        return Err("--dry-run, --storyboard, --video-md and --tiles-* need --ingest".into());
    }
    let tiles: Option<(f64, f64, f64)> = match (tiles_start, tiles_end) {
        (Some(a), Some(b)) => {
            let every = tiles_every.unwrap_or(0.5);
            if a < 0.0 || b <= a || every < 0.05 {
                return Err(
                    "--tiles needs 0 <= --tiles-start < --tiles-end and --tiles-every >= 0.05"
                        .into(),
                );
            }
            Some((a, b, every))
        }
        (None, None) if tiles_every.is_none() => None,
        _ => return Err("--tiles-start and --tiles-end go together".into()),
    };
    if let Some(video) = &ingest_path {
        if name.is_some() {
            return Err("--ingest does not take a film name; use --as <template-name>".into());
        }
        let opts = IngestOpts {
            name: ingest_as.as_deref(),
            threshold: scene_threshold,
            dry_run,
            storyboard: storyboard_flag || storyboard_dir.is_some() || tiles.is_some(),
            storyboard_dir: storyboard_dir.as_deref(),
            tiles,
            video_md: video_md.as_deref(),
        };
        let (report, path) = ingest_video_opts(video, &opts)?;
        println!("{report}");
        if path.is_empty() {
            eprintln!("Dry run: template not written.");
        } else {
            eprintln!("Template: {path}");
        }
        return Ok(());
    }
    if let Some(video) = &reproduce_path {
        if name.is_some() {
            return Err("--reproduce does not take a film name; use --as <template-name>".into());
        }
        if !(1..=5).contains(&reproduce_rounds) {
            return Err("--rounds must be from 1 to 5".into());
        }
        let report = reproduce_video(
            video,
            ingest_as.as_deref(),
            scene_threshold,
            reproduce_rounds,
        )?;
        println!("{report}");
        return Ok(());
    }
    if let Some(ir_file) = &from_ir_path {
        if name.is_some() {
            return Err("--from-ir does not take a film name; use --as <template-name>".into());
        }
        let path = write_template_from_ir(ir_file, ingest_as.as_deref())?;
        eprintln!("Template: {path}");
        return Ok(());
    }
    if let Some(video) = &ingest_path {
        if name.is_some() {
            return Err("--ingest does not take a film name; use --as <template-name>".into());
        }
        let (report, path) = ingest_video(video, ingest_as.as_deref(), scene_threshold)?;
        println!("{report}");
        eprintln!("Template: {path}");
        return Ok(());
    }
    if assets {
        build_assets(
            true,
            vram_gb.map(|g| render::Budget::resolve(Some(g), None)),
        )?;
        return Ok(());
    }
    if let Some(n) = newname {
        return scaffold(&n);
    }
    if check {
        for t in ["ffmpeg", "ffprobe"] {
            println!("{t}: {}", if have(t) { "ok" } else { "MISSING" });
        }
        for e in ["libx264", "h264_nvenc", "h264_vulkan"] {
            println!(
                "{e}: {}",
                if encoder_listed(e) {
                    "listed by ffmpeg"
                } else {
                    "not available"
                }
            );
        }
        for (b, r) in probe_backends() {
            println!("wgpu {b}: {r}");
        }
        #[cfg(feature = "gpu")]
        {
            let b = render::Budget::resolve(vram_gb, probe_adapter_kind("auto", false));
            println!(
                "budget: tier {} (max {} triangles/frame, shadow map <= {}, decimate {:?})",
                b.label(),
                b.max_triangles,
                b.shadow_cap,
                b.initial_decimate()
            );
        }
        for enc in ["libx264", "h264_nvenc", "h264_vulkan"] {
            if encoder_listed(enc) {
                println!("encode {enc}: {}", probe_encode(enc));
            }
        }
        for enc in ["libx264", "h264_nvenc", "h264_vulkan"] {
            if encoder_listed(enc) {
                println!("encode {enc}: {}", probe_encode(enc));
            }
        }
        match gpu_backend("auto", false, 2048, 64, 64) {
            Ok((_, name)) => println!("wgpu renderer: ok ({name})"),
            Err(e) => println!("wgpu renderer: unavailable ({e})"),
        }
        return Ok(());
    }
    if direct_brief.is_some() && project_path.is_some() {
        return Err("--direct and --project are alternatives; give only one".into());
    }
    let project_doc: Option<crate::project::ProjectDocument> = if let Some(brief) = &direct_brief {
        let text = if Path::new(brief).is_file() {
            fs::read_to_string(brief).map_err(|e| format!("brief {brief}: {e}"))?
        } else {
            brief.clone()
        };
        let doc = crate::director::parse_brief(&text)?;
        if name.is_none() {
            name = Some(slug_title(&doc.title));
        }
        Some(doc)
    } else if let Some(path) = &project_path {
        let text = fs::read_to_string(path).map_err(|e| format!("project {path}: {e}"))?;
        let doc = crate::project::ProjectDocument::from_json(&text)?;
        if name.is_none() {
            name = Some(slug_title(&doc.title));
        }
        Some(doc)
    } else {
        None
    };
    if gltf_path.is_some() && project_path.is_none() {
        return Err("--gltf must be combined with --project".into());
    }
    if commercial {
        provenance::check_commercial_export(project_doc.as_ref(), gltf_path.as_deref())
            .map_err(|e| format!("--commercial: {e}"))?;
    }
    if let Some(p) = &project_out {
        let doc = project_doc
            .as_ref()
            .ok_or("--project-out needs --direct or --project")?;
        if let Some(dir) = Path::new(p).parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        fs::write(p, doc.to_json()).map_err(|e| e.to_string())?;
        eprintln!("Project: {p}");
        if out.is_none() && !info && !describe && !prompt_only {
            return Ok(());
        }
    }
    let edit_list: Option<crate::edit::EditList> = if let Some(path) = &edit_path {
        let text = fs::read_to_string(path).map_err(|e| format!("edit {path}: {e}"))?;
        let edit = crate::edit::EditList::from_json(&text)?;
        match &name {
            None => name = Some(edit.film.clone()),
            Some(n) if n != &edit.film && !edit.film.is_empty() => {
                return Err(format!("edit is for film '{}', not '{n}'", edit.film));
            }
            _ => {}
        }
        Some(edit)
    } else {
        None
    };
    if list || name.is_none() {
        for (n, _) in &all {
            println!("{n}");
        }
        return Ok(());
    }
    let name = name.unwrap();
    if burnin && shot.is_none() {
        return Err("--burnin needs --shot N".into());
    }
    if score_flag && audio.is_some() {
        return Err("--score cannot be combined with --audio".into());
    }
    if pack && preset.as_deref() == Some("all") {
        return Err("--pack cannot be combined with --preset all".into());
    }
    if pack && pass_explicit && pass != "ref" {
        return Err("--pack already renders the reference pass; drop --pass".into());
    }
    if pack {
        pass = "ref".to_string();
    }
    if preset.as_deref() == Some("all") {
        if out.is_some() {
            eprintln!("Note: --out is ignored with --preset all; files go under renders/{name}/.");
        }
        // One run per social format: same film, same options, one file each.
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        let mut base: Vec<String> = Vec::new();
        let mut it2 = args.iter();
        while let Some(a) = it2.next() {
            if a == "--preset" || a == "--out" {
                let _ = it2.next();
            } else {
                base.push(a.clone());
            }
        }
        for p in ["reel", "square", "wide", "radente"] {
            let st = Command::new(&exe)
                .args(&base)
                .args(["--preset", p])
                .status()
                .map_err(|e| e.to_string())?;
            if !st.success() {
                return Err(format!("Preset '{p}' failed"));
            }
        }
        return Ok(());
    }
    let project_built: Option<film::Film> = match &project_doc {
        Some(doc) => Some(crate::project_film::film_for_with_gltf(
            doc,
            gltf_path.as_deref(),
        )?),
        None => None,
    };
    let original_film: &film::Film = match &project_built {
        Some(f) => f,
        None => {
            &all.iter()
                .find(|(n, _)| *n == name)
                .ok_or(format!("Unknown film '{name}'. Use --list"))?
                .1
        }
    };
    original_film.validate()?;
    let edited_film: Option<film::Film> = match &edit_list {
        Some(edit) => Some(edit.apply(original_film)?),
        None => None,
    };
    let base_film: &film::Film = edited_film.as_ref().unwrap_or(original_film);

    // Output format: presets set size and frame rate; --size, --scale and --fps refine them.
    let (mut fmt, preset_fps) = match preset.as_deref() {
        None | Some("wide") => (render::Format::LANDSCAPE, None),
        Some("reel") | Some("story") | Some("short") => (render::Format::VERTICAL, Some(30)),
        Some("radente") => (render::Format::VERTICAL, Some(30)),
        Some("square") => (render::Format::SQUARE, Some(30)),
        Some(p) => {
            return Err(format!(
                "Unknown preset '{p}' (reel, story, short, square, wide, radente, all)"
            ));
        }
    };
    if preset.as_deref() == Some("radente") {
        render::set_graze(0.85);
    }
    if let Some(a) = &aspect {
        let (w, h) = cozy::aspect_preset(a).ok_or("Unknown aspect preset")?;
        fmt = render::Format { w, h };
    }
    if let Some(sz) = &size {
        let (w, h) = sz
            .split_once('x')
            .ok_or("--size must look like 1080x1920")?;
        let w: usize = w.parse().map_err(|_| "--size must look like 1080x1920")?;
        let h: usize = h.parse().map_err(|_| "--size must look like 1080x1920")?;
        if w < 64 || h < 64 || w > 8192 || h > 8192 || !w.is_multiple_of(2) || !h.is_multiple_of(2)
        {
            return Err("--size needs even sides from 64 to 8192".into());
        }
        fmt = render::Format { w, h };
    }
    if !(0.1..=1.0).contains(&scale) {
        return Err("--scale must be from 0.1 to 1.0 (use it for fast drafts)".into());
    }
    if (scale - 1.0).abs() > 1e-9 {
        fmt = fmt.scaled(scale);
    }
    if pack && size.is_none() && (scale - 1.0).abs() < 1e-9 && preset.is_none() {
        let (w, h) = cozy::blurmove_ref_size(fmt.w, fmt.h);
        fmt = render::Format { w, h };
    }
    // Supersampling: render WxH times ss and let ffmpeg box the frame back down.
    let out_fmt = fmt;
    if ss != 1 {
        if ss > 3 {
            return Err("--ss takes 2 or 3".into());
        }
        let w = fmt.w * ss as usize;
        let h = fmt.h * ss as usize;
        if w > 8192 || h > 8192 {
            return Err("--ss pushes the frame over 8192 px".into());
        }
        fmt = render::Format { w, h };
    }
    let film_scaled;
    let film: &film::Film = match fps_arg.or(preset_fps) {
        Some(f) if f != base_film.fps => {
            film_scaled = base_film.with_fps(f)?;
            &film_scaled
        }
        _ => base_film,
    };
    let total = film.total();
    let starts = shot_starts(film);
    if let Some(p) = &map_path {
        let svg = build_svg_map(film, &fmt)?;
        if let Some(dir) = Path::new(p).parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        fs::write(p, svg).map_err(|e| e.to_string())?;
        eprintln!("Map: {p}");
    }
    if let Some(p) = &otio_path {
        let text = build_otio(&name, film, &fmt)?;
        if let Some(dir) = Path::new(p).parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        fs::write(p, text).map_err(|e| e.to_string())?;
        eprintln!("OTIO: {p}");
    }
    if let Some(p) = &usd_path {
        let n = shot.unwrap_or(1);
        let idx = (n as usize)
            .checked_sub(1)
            .filter(|&i| i < film.shots.len())
            .ok_or_else(|| format!("Shot {n} out of range (1..={})", film.shots.len()))?;
        let s0 = starts[idx];
        let s1 = s0 + film.shots[idx].length;
        let mut frames = Vec::with_capacity(film.shots[idx].length as usize);
        for fr in s0..s1 {
            let (cam, _) = render::sample(film, fr, 0, false, &fmt, render::MAX_TRIANGLES)?;
            let yaw = (-cam.forward.x).atan2(-cam.forward.z);
            let pitch = cam.forward.y.clamp(-1.0, 1.0).asin();
            let right0 = math::v(yaw.cos(), 0.0, -yaw.sin());
            let up0 = right0.cross(cam.forward);
            let roll = cam.right.dot(up0).atan2(cam.right.dot(right0));
            let focal_mm = cam.focal * 36.0 / fmt.w.max(fmt.h) as f64;
            frames.push(cozy::UsdFrame {
                frame: fr,
                position: [cam.eye.x, cam.eye.y, cam.eye.z],
                focal_mm,
                orient: cozy::orient_quaternion(yaw, pitch, roll),
            });
        }
        let aspect_ratio = fmt.w as f64 / fmt.h as f64;
        let vertical = 36.0 * fmt.h as f64 / fmt.w.max(fmt.h) as f64;
        let horizontal = 36.0_f64.min(vertical * aspect_ratio);
        let text = cozy::serialize_usd_camera(
            s0,
            s1 - 1,
            film.fps,
            vertical,
            horizontal,
            "fullFrame",
            &frames,
        )?;
        if let Some(dir) = Path::new(p).parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        fs::write(p, text).map_err(|e| e.to_string())?;
        eprintln!("USD: {p}");
    }

    if info {
        println!("{} fps, {} frames", film.fps, total);
        let mut at = 0;
        for (k, s) in film.shots.iter().enumerate() {
            println!(
                "shot {}: {} frames {}..{} ({})",
                k + 1,
                s.length,
                at,
                at + s.length - 1,
                s.name
            );
            at += s.length;
        }
        return Ok(());
    }
    if describe {
        let facts = shot_facts(film, &fmt)?;
        print!(
            "{}",
            facts_json(&name, film, &facts, active_style.unwrap_or("none"))
        );
        return Ok(());
    }
    if prompt_only {
        let facts = shot_facts(film, &fmt)?;
        println!("{}", prompt_text(&facts, film.fps, active_style));
        return Ok(());
    }

    if let Some(other_name) = &compare {
        let other = all
            .iter()
            .find(|(n, _)| *n == other_name.as_str())
            .map(|(_, f)| f)
            .ok_or_else(|| format!("Unknown film '{other_name}'. Use --list"))?;
        let mine = shot_facts(film, &fmt)?;
        let theirs = shot_facts(other, &fmt)?;
        println!(
            "{}",
            compare_json(&name, film, &mine, other_name, other, &theirs)
        );
        return Ok(());
    }
    let (layer, clean) = match pass.as_str() {
        "shaded" => (0, false),
        "clean" => (0, true),
        "wire" => (1, false),
        "depth" => (2, false),
        "ids" => (3, false),
        "normal" => (4, false),
        "ref" => (0, false),
        p => {
            return Err(format!(
                "Unknown pass '{p}' (shaded, clean, wire, depth, ids, normal, ref)"
            ));
        }
    };
    let ref_pass = pass == "ref";
    let depth_remap: Option<(String, f64, f64)> = if pass == "depth" {
        let curve = depth_curve.as_deref().unwrap_or("linear").to_string();
        let (near, far) = depth_range.unwrap_or((cozy::DEPTH_NEAR_M, cozy::DEPTH_RANGE_M));
        Some((curve, near, far))
    } else {
        None
    };
    let (first, count) = if let Some(n) = shot {
        range_for_shot(film, n, frames, start)?
    } else {
        let s = start.unwrap_or(0);
        (s, frames.unwrap_or(total.saturating_sub(s)))
    };
    if first >= total || count < 1 || count > total - first {
        return Err("Check frame range".into());
    }
    if !have("ffmpeg") {
        return Err("ffmpeg not found on PATH (needs libx264)".into());
    }
    let mut shorts_report = if shorts_qa {
        let doc = project_doc
            .as_ref()
            .ok_or("--shorts-qa needs --project or --direct")?;
        if first != 0 || count != total || pack {
            return Err("--shorts-qa needs a full non-pack project render".into());
        }
        let report = shorts_qa::check_project(doc, out_fmt.w, out_fmt.h);
        if !report.passed {
            eprintln!("{}", report.to_json());
            return Err(format!(
                "Shorts QA failed before render: {}",
                report.failures.join("; ")
            ));
        }
        Some(report)
    } else {
        None
    };
    let voice_doc: Option<crate::project::ProjectDocument> = if let Some(doc) = &project_doc {
        Some(doc.clone())
    } else if voices_flag && name == "cafe-sketch" {
        Some(crate::project::ProjectDocument::cafe_sketch())
    } else if voices_flag {
        return Err("--voices needs --direct, --project or the cafe-sketch film".into());
    } else {
        None
    };
    // A project render with synthesized voices burns matching subtitles unless
    // the user supplied their own SRT. Edit lists burn their subtitle track too.
    if subtitles.is_none() {
        let auto_srt: Option<String> = if let Some(edit) = &edit_list {
            if !edit.subtitles.is_empty() {
                Some(edit.to_srt())
            } else {
                None
            }
        } else if voices_flag {
            voice_doc
                .as_ref()
                .filter(|d| !d.audio.lines.is_empty())
                .map(crate::voice::project_srt)
        } else {
            None
        };
        if let Some(srt) = auto_srt {
            let p = edit::cached_file("subs", &name, "srt", &srt);
            if let Some(dir) = Path::new(&p).parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fs::write(&p, srt).map_err(|e| e.to_string())?;
            eprintln!("Subtitles: {p}");
            subtitles = Some(p);
        }
    }
    let (codec, pre, mut post) = encoder_plan(&eo)?;
    let mut vf_parts: Vec<String> = Vec::new();
    if let Some(s) = active_style {
        if let Some(vf) = style_vf(s) {
            vf_parts.push(vf.to_string());
        }
    }
    if let Some(lut) = &lut_path {
        if !Path::new(lut).is_file() {
            return Err(format!("LUT file not found: {lut}"));
        }
        vf_parts.push(format!("lut3d='{}'", escape_subtitles_path(lut)));
    }
    if let Some(sub) = &subtitles {
        if !Path::new(sub).is_file() {
            return Err(format!("Subtitles file not found: {sub}"));
        }
        vf_parts.push(format!("subtitles='{}'", escape_subtitles_path(sub)));
    }
    if burnin {
        let n = shot.unwrap_or(1);
        if let Ok(facts) = shot_facts(film, &fmt) {
            if let Some(f) = facts.get((n - 1) as usize) {
                let focal = f.focal_mm.round() as i64;
                let static_part = format!("{name} · Shot {n} · {focal}mm · frame ");
                let esc = static_part
                    .replace('\\', "\\\\")
                    .replace(':', "\\:")
                    .replace('\'', "\\'");
                vf_parts.push(format!(
                    "drawtext=text='{esc}%{{frame_num}}':x=24:y=h-64:fontsize=28:fontcolor=white:box=1:boxcolor=black@0.45"
                ));
            }
        }
    }
    if ss != 1 {
        // Box the supersampled frame down first: the grade and the type then act
        // at output resolution and keep the strength they have at 1x.
        vf_parts.insert(
            0,
            format!("scale={}:{}:flags=lanczos", out_fmt.w, out_fmt.h),
        );
    }
    if !vf_parts.is_empty() && codec != "h264_vulkan" {
        // Photographic grade and/or burned subtitles in ffmpeg; the Vulkan path owns its -vf (format/hwupload).
        post.splice(0..0, ["-vf".to_string(), vf_parts.join(",")]);
    } else if !vf_parts.is_empty() {
        eprintln!(
            "Note: --grade/--style/--lut/--subtitles filters are skipped with the Vulkan encoder."
        );
    }
    if social && codec != "h264_vulkan" {
        // Cap the bitrate for upload limits while keeping constant quality below the cap.
        post.extend(
            ["-maxrate", "20M", "-bufsize", "40M"]
                .iter()
                .map(|s| s.to_string()),
        );
    }
    if !encoder_listed(codec) {
        return Err(format!(
            "This ffmpeg build has no {codec}. Try another --encoder."
        ));
    }

    let secs_total = count as f64 / film.fps as f64;
    if fmt.w <= fmt.h && secs_total > 180.0 {
        eprintln!("Note: {secs_total:.0} s is longer than 3 minutes, the YouTube Shorts limit.");
    }
    if safe_zones && fmt.h <= fmt.w {
        eprintln!("Note: --safe-zones only applies to vertical formats; ignored.");
    }
    let safe_zones = safe_zones && fmt.h > fmt.w;
    if let Some(a) = &audio {
        if !Path::new(a).is_file() {
            return Err(format!("Audio file not found: {a}"));
        }
    }
    let shadow_map = match shadows.as_str() {
        "plane" => false,
        "map" => true,
        s => return Err(format!("Unknown --shadows '{s}' (plane, map)")),
    };
    let shadow_px: u32 = shadow_res
        .parse()
        .map_err(|_| "--shadow-res must be an integer from 256 to 8192")?;
    if !(256..=8192).contains(&shadow_px) {
        return Err("--shadow-res must be an integer from 256 to 8192".into());
    }

    let adapter_kind = probe_adapter_kind(&backend_arg, renderer == "cpu");
    let budget = render::Budget::resolve(vram_gb, adapter_kind);
    let shadow_map_eff = shadow_map && !budget.planar_only;
    if shadow_map && budget.planar_only && renderer != "cpu" {
        eprintln!(
            "Note: shadow maps are off on budget tier {}; using planar shadows.",
            budget.label()
        );
    }
    let shadow_px_eff = shadow_px.min(budget.shadow_cap);
    if shadow_map_eff && shadow_px > budget.shadow_cap && renderer != "cpu" {
        eprintln!(
            "Note: shadow resolution capped to {} on budget tier {}.",
            budget.shadow_cap,
            budget.label()
        );
    }
    let software_adapter = adapter_kind == Some(render::GpuKind::Software);
    let (mut backend, adapter, active_max) = match renderer.as_str() {
        "cpu" => {
            let (b, a) = cpu_backend(count);
            (b, a, render::MAX_TRIANGLES)
        }
        "gpu" => {
            let (b, a) = gpu_backend(&backend_arg, shadow_map_eff, shadow_px_eff, fmt.w, fmt.h)?;
            (b, a, budget.max_triangles)
        }
        "auto" if software_adapter => {
            eprintln!("Note: software adapter detected; using the CPU rasteriser.");
            let (b, a) = cpu_backend(count);
            (b, a, render::MAX_TRIANGLES)
        }
        "auto" => match gpu_backend(&backend_arg, shadow_map_eff, shadow_px_eff, fmt.w, fmt.h) {
            Ok((b, a)) => (b, a, budget.max_triangles),
            Err(e) => {
                eprintln!("GPU unavailable: {e}\nRetrying on the CPU.");
                let (b, a) = cpu_backend(count);
                (b, a, render::MAX_TRIANGLES)
            }
        },
        r => return Err(format!("Unknown renderer '{r}' (auto, gpu, cpu)")),
    };
    let shaft_auto = if bloom > 0.001 {
        (0.28 + 0.14 * bloom).min(0.65)
    } else if fog > 0.001 {
        0.18
    } else {
        0.16
    };
    let shafts = if flat {
        0.0
    } else {
        godrays.unwrap_or(shaft_auto)
    };
    let film_grade = if flat { 0.0 } else { 1.0 };
    #[cfg(feature = "gpu")]
    if let Backend::Gpu(g) = &mut backend {
        g.set_post(
            bloom,
            bloom_threshold,
            bloom_radius * ss as f64,
            fog,
            [0.020, 0.032, 0.060],
            2.0,
            shafts,
            film_grade,
            dof_focus.unwrap_or(0.0),
            if dof_focus.is_some() {
                dof_strength
            } else {
                0.0
            },
        );
    }
    #[cfg(not(feature = "gpu"))]
    let _ = (
        bloom,
        bloom_threshold,
        bloom_radius,
        fog,
        shafts,
        film_grade,
    );
    let asset_budget = match &backend {
        Backend::Cpu(_) => vram_gb.map(|g| render::Budget::resolve(Some(g), None)),
        #[cfg(feature = "gpu")]
        Backend::Gpu(_) => Some(budget),
    };
    build_assets(false, asset_budget)?;
    let kind = if matches!(backend, Backend::Cpu(_)) {
        "cpu"
    } else {
        "gpu"
    };
    let shadow_kind = if shadow_map_eff && kind == "gpu" {
        "map"
    } else {
        "plane"
    };
    if shadow_map && kind == "cpu" {
        eprintln!("Shadow map needs the GPU renderer; using planar shadows on the CPU.");
    }
    eprintln!(
        "Renderer: {kind} / {adapter}; encoder: {codec}; shadows: {shadow_kind}; triangle cap {active_max}"
    );

    let preset_name = preset.clone().unwrap_or_else(|| "guide".to_string());
    let size_arg = format!("{}x{}", fmt.w, fmt.h);
    let out = if pack {
        out.unwrap_or_else(|| format!("renders/{name}-ai-reference.zip"))
    } else {
        out.unwrap_or_else(|| format!("renders/{name}/{name}-{preset_name}.mp4"))
    };
    let render_out = if pack {
        Path::new(&out)
            .with_extension("mp4")
            .to_string_lossy()
            .to_string()
    } else {
        out.clone()
    };
    if let Some(dir) = Path::new(&render_out).parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let pack_data = if pack {
        let all_facts = shot_facts(film, &fmt)?;
        let end = first + count;
        let facts: Vec<ShotFacts> = all_facts
            .into_iter()
            .filter(|f| f.end_frame >= first && f.start_frame < end)
            .collect();
        let seconds = count as f64 / film.fps as f64;
        Some((
            facts_json(&name, film, &facts, active_style.unwrap_or("none")),
            prompt_text(&facts, film.fps, active_style),
            pack_readme(&name, seconds, facts.len(), fmt.w, fmt.h),
        ))
    } else {
        None
    };

    let score_path: Option<String> = if score_flag {
        let p = Path::new(&render_out)
            .with_extension("wav")
            .to_string_lossy()
            .to_string();
        let lengths: Vec<u32> = film.shots.iter().map(|s| s.length).collect();
        score::write_wav(
            &p,
            &score::synth_score(&lengths, film.fps),
            score::SAMPLE_RATE,
        )?;
        Some(p)
    } else {
        None
    };
    let total_s = film.total() as f64 / film.fps.max(1) as f64;
    let voices_path: Option<String> = if let Some(doc) = &voice_doc {
        if voices_flag {
            let p = edit::cached_file(
                "voices",
                &name,
                "wav",
                &format!("{}\n{total_s:.3}", doc.to_json()),
            );
            if let Some(dir) = Path::new(&p).parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fs::write(&p, crate::voice::project_wav_bytes(doc, total_s))
                .map_err(|e| e.to_string())?;
            eprintln!("Voices: {p}");
            Some(p)
        } else {
            None
        }
    } else {
        None
    };
    let edit_audio_path: Option<String> = match &edit_list {
        Some(edit) if !edit.audio.is_empty() => {
            let p = edit::cached_file("audio", &name, "wav", &edit.to_json());
            edit::mix_audio_tracks(&edit.audio, total_s, Path::new(&p))?;
            eprintln!("Audio tracks: {p}");
            Some(p)
        }
        _ => None,
    };
    let mut audio_inputs: Vec<String> = Vec::new();
    for src in [
        audio.clone(),
        score_path.clone(),
        voices_path.clone(),
        edit_audio_path.clone(),
    ]
    .into_iter()
    .flatten()
    {
        if !audio_inputs.contains(&src) {
            audio_inputs.push(src);
        }
    }
    let effective_audio = if audio_inputs.is_empty() {
        None
    } else if audio_inputs.len() == 1 {
        Some(audio_inputs[0].clone())
    } else {
        let p = edit::cached_file(
            "audio",
            &name,
            "wav",
            &format!("{}\n{total_s:.3}", audio_inputs.join("|")),
        );
        edit::mix_files(&audio_inputs, total_s, Path::new(&p))?;
        Some(p)
    };
    let effective_audio = if shorts_qa {
        match effective_audio {
            Some(src) => {
                let p = edit::cached_file(
                    "audio-shorts-16",
                    &name,
                    "wav",
                    &format!("{}\n{total_s:.3}", src),
                );
                if !Path::new(&p).is_file() {
                    shorts_qa::normalize_audio(&src, &p, shorts_qa::TARGET_LUFS)?;
                }
                Some(p)
            }
            None => {
                return Err(
                    "--shorts-qa needs an audio track (--voices, --score or --audio)".into(),
                );
            }
        }
    } else {
        effective_audio
    };
    let t0 = std::time::Instant::now();
    // GPU frames come back as RGBA and go to ffmpeg untouched; the CPU rasteriser writes RGB24.
    let in_fmt = if kind == "gpu" { "rgba" } else { "rgb24" };
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"])
        .args(&pre)
        .args(["-f", "rawvideo", "-pix_fmt", in_fmt, "-s", &size_arg, "-r"])
        .arg(film.fps.to_string())
        .args(["-i", "-"]);
    match &effective_audio {
        Some(a) => {
            cmd.args(["-i", a.as_str()]);
        }
        None => {
            cmd.arg("-an");
        }
    }
    cmd.args(&post);
    if effective_audio.is_some() {
        // apad + shortest: the video length decides, a shorter audio track is padded with silence.
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:a",
            "aac",
            // 128k: native AAC can spin forever at 192k on short mono voice tracks.
            "-b:a",
            "128k",
            "-af",
            "apad",
            "-shortest",
        ]);
    }
    cmd.args(["-movflags", "+faststart"])
        .arg(&render_out)
        .stdin(Stdio::piped());
    let mut ff = cmd
        .spawn()
        .map_err(|e| format!("Could not start ffmpeg: {e}"))?;
    let mut stdin = ff.stdin.take().ok_or("No ffmpeg stdin")?;
    let pipe = |stdin: &mut std::process::ChildStdin, buf: &[u8]| {
        stdin
            .write_all(buf)
            .map_err(|e| format!("Could not pipe frame to ffmpeg: {e}"))
    };

    match &mut backend {
        #[cfg(feature = "gpu")]
        Backend::Gpu(g) => {
            // Producer thread builds scenes while the GPU renders and ffmpeg encodes.
            thread::scope(|sc| -> Result<(), String> {
                let (tx, rx) = std::sync::mpsc::sync_channel::<
                    Result<(render::Cam, Vec<scene::Face>), String>,
                >(budget.queue_depth());
                sc.spawn(move || {
                    for k in 0..count {
                        let r = render::sample(film, first + k, layer, clean, &fmt, active_max);
                        let stop = r.is_err();
                        if tx.send(r).is_err() || stop {
                            break;
                        }
                    }
                });
                let mut scratch: Vec<u8> = Vec::new();
                let mut delivered: u32 = 0;
                let cur_dist = std::cell::Cell::new(1.0f64);
                let mut sink = |d: &[u8]| -> Result<(), String> {
                    let frame_no = first + delivered;
                    delivered += 1;
                    if ref_pass || safe_zones || depth_remap.is_some() {
                        scratch.clear();
                        scratch.extend_from_slice(d);
                        if let Some((curve, near, far)) = &depth_remap {
                            cozy::remap_depth_frame(
                                &mut scratch,
                                4,
                                cur_dist.get(),
                                *near,
                                *far,
                                curve,
                            );
                        }
                        if ref_pass {
                            let local = segment_local_frame(frame_no, &starts);
                            apply_blurmove(&mut scratch, fmt.w, fmt.h, 4, local.is_multiple_of(4));
                        }
                        if safe_zones {
                            safe_overlay(&mut scratch, fmt.w, fmt.h, 4);
                        }
                        pipe(&mut stdin, &scratch)
                    } else {
                        pipe(&mut stdin, d)
                    }
                };
                for _ in 0..count {
                    let (cam, faces) = rx
                        .recv()
                        .map_err(|_| "Scene sampler stopped".to_string())??;
                    cur_dist.set(cam.dist);
                    g.render(&cam, &faces, &mut sink)?;
                }
                g.finish(&mut sink)
            })?;
        }
        Backend::Cpu(rasters) => {
            let workers = rasters.len();
            let mut i = 0u32;
            while i < count {
                let n = workers.min((count - i) as usize);
                let depth_remap_ref = &depth_remap;
                let results: Vec<Result<(), String>> = thread::scope(|sc| {
                    let handles: Vec<_> = rasters
                        .iter_mut()
                        .take(n)
                        .enumerate()
                        .map(|(k, r)| {
                            let f = first + i + k as u32;
                            sc.spawn(move || -> Result<(), String> {
                                let (cam, faces) =
                                    render::sample(film, f, layer, clean, &fmt, active_max)?;
                                r.frame(&cam, &faces);
                                if layer == 0 && fog > 0.001 {
                                    r.volumetric_fog(
                                        fog,
                                        crate::math::v(0.020, 0.032, 0.060),
                                        0.25,
                                    );
                                }
                                if layer == 0 {
                                    if let Some(focus) = dof_focus {
                                        r.depth_of_field(focus, dof_strength);
                                    }
                                }
                                if let Some((curve, near, far)) = depth_remap_ref {
                                    cozy::remap_depth_frame(
                                        &mut r.rgb, 3, cam.dist, *near, *far, curve,
                                    );
                                }
                                Ok(())
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_else(|_| Err("worker panicked".into())))
                        .collect()
                });
                for r in results {
                    r?;
                }
                let base = first + i;
                for (k, r) in rasters.iter_mut().take(n).enumerate() {
                    if ref_pass {
                        let local = segment_local_frame(base + k as u32, &starts);
                        apply_blurmove(&mut r.rgb, fmt.w, fmt.h, 3, local.is_multiple_of(4));
                    }
                    if safe_zones {
                        safe_overlay(&mut r.rgb, fmt.w, fmt.h, 3);
                    }
                    pipe(&mut stdin, &r.rgb)?;
                }
                i += n as u32;
            }
        }
    }
    drop(stdin);
    let status = ff.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("ffmpeg failed".into());
    }
    if let Some(report) = shorts_report.take() {
        let lufs = shorts_qa::measure_loudness(&render_out).ok();
        let duration = shorts_qa::probe_duration(&render_out);
        let report = shorts_qa::finish(report, lufs, duration);
        let qa_path = Path::new(&out).with_extension("qa.json");
        let _ = fs::write(&qa_path, report.to_json());
        eprintln!(
            "Shorts QA: {} ({} criteri, {} falliti) -> {}",
            if report.passed { "PASS" } else { "FAIL" },
            report.criteria.len(),
            report.failures.len(),
            qa_path.display()
        );
        if !report.passed {
            return Err(format!("Shorts QA failed: {}", report.failures.join("; ")));
        }
    }
    if stills || contact_sheet {
        extract_stills(film, &fmt, &render_out, first, count)?;
    }
    if shot_packs {
        extract_shot_packs(film, &fmt, &render_out, first, count, active_style)?;
    }
    if contact_sheet {
        make_contact_sheet(film, &render_out, first, count)?;
    }
    if pack {
        let (facts_s, prompt_s, readme_s) =
            pack_data.ok_or_else(|| "internal error: pack data missing".to_string())?;
        let video = fs::read(&render_out).map_err(|e| e.to_string())?;
        let entries = vec![
            ("reference.mp4".to_string(), video),
            ("prompt.txt".to_string(), prompt_s.into_bytes()),
            ("scene-facts.json".to_string(), facts_s.into_bytes()),
            ("README.txt".to_string(), readme_s.into_bytes()),
        ];
        fs::write(&out, stored_zip(&entries)).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&render_out);
        let secs = t0.elapsed().as_secs_f64();
        println!("{out}  ({count} frames, {secs:.2}s, {kind})");
        return Ok(());
    }
    let secs = t0.elapsed().as_secs_f64();
    let lut_is_set = lut_path.is_some();
    let tier_label = if kind == "gpu" {
        budget.label().to_string()
    } else {
        "cpu".to_string()
    };
    let json = format!(
        "{{\n  \"film\": \"{name}\",\n  \"frames\": {count},\n  \"fps\": {},\n  \"pass\": \"{pass}\",\n  \"renderer\": \"{kind}\",\n  \"adapter\": \"{}\",\n  \"encoder\": \"{codec}\",\n  \"shadows\": \"{shadow_kind}\",\n  \"preset\": \"{preset_name}\",\n  \"size\": \"{size_arg}\",\n  \"budget_tier\": \"{}\",\n  \"triangle_cap\": {active_max},\n  \"grade\": {grade},\n  \"score\": {score_flag},\n  \"lut\": {lut_is_set},\n  \"style\": \"{}\",\n  \"export_seconds\": {secs:.3}\n}}\n",
        film.fps,
        adapter.replace('"', "'"),
        tier_label,
        active_style.unwrap_or("none")
    );
    let _ = fs::write(Path::new(&out).with_extension("json"), json);
    println!("{out}  ({count} frames, {secs:.2}s, {kind})");
    Ok(())
}
