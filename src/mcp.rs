//! MCP agent surface.
#![allow(unused_imports)]

use crate::*;

pub(crate) fn mcp_tools() -> serde_json::Value {
    use serde_json::json;
    let ro = json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true});
    let write = json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true});
    let render_ann =
        json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false});
    json!({"tools": [
        {"name": "list_films", "description": "List film names registered in this build.", "inputSchema": {"type": "object", "properties": {}}, "annotations": ro},
        {"name": "describe_film", "description": "Scene facts as JSON: shots, cuts, camera, lens and groups per shot.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}}, "required": ["film"]}, "annotations": ro},
        {"name": "render_prompt", "description": "Prompt text for a film, built only from facts the engine owns (times, lens, camera phrases). Optional style name.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "style": {"type": "string"}}, "required": ["film"]}, "annotations": ro},
        {"name": "check", "description": "Run the same environment check as --check (ffmpeg, encoders, GPU adapter, budget tier).", "inputSchema": {"type": "object", "properties": {}}, "annotations": ro},
        {"name": "build_assets", "description": "Rebuild assets/*.sculta into assets/*.obj. Optional vram_gb selects the decimation budget tier.", "inputSchema": {"type": "object", "properties": {"vram_gb": {"type": "number"}}}, "annotations": write},
        {"name": "render_film", "description": "Render a film by spawning this binary with CLI flags. Optional: renderer, pass, preset, aspect, depth_curve, depth_range, pack, vram_gb, start, frames, out.", "inputSchema": {"type": "object", "properties": {
            "film": {"type": "string"}, "renderer": {"type": "string"}, "pass": {"type": "string"},
            "preset": {"type": "string"}, "aspect": {"type": "string"}, "depth_curve": {"type": "string"},
            "depth_range": {"type": "string"}, "pack": {"type": "boolean"}, "out": {"type": "string"},
            "vram_gb": {"type": "number"}, "start": {"type": "integer"}, "frames": {"type": "integer"},
        }, "required": ["film"]}, "annotations": render_ann},
        {"name": "reproduce", "description": "End-to-end eyes loop: analyze an example video, generate a template, render it, diff against the source, and iterate (max rounds, early stop). Returns the JSON loop report.", "inputSchema": {"type": "object", "properties": {"video": {"type": "string"}, "name": {"type": "string"}, "threshold": {"type": "number"}, "rounds": {"type": "integer"}}, "required": ["video"]}, "annotations": render_ann},
        {"name": "from_ir", "description": "Regenerate a film template from an IR JSON file written by ingest (optionally under a new name).", "inputSchema": {"type": "object", "properties": {"ir": {"type": "string"}, "name": {"type": "string"}}, "required": ["ir"]}, "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false}},
        {"name": "ingest_video", "description": "Analyze an example video (cuts, palette, camera motion, audio loudness and silence) and write a reusable film template to src/films/. dry_run analyzes without writing the template. storyboard also writes storyboard.png and per-shot strips. Optional video_md path writes a VIDEO.md scaffold. Returns the analysis report JSON.", "inputSchema": {"type": "object", "properties": {"video": {"type": "string"}, "name": {"type": "string"}, "threshold": {"type": "number"}, "dry_run": {"type": "boolean"}, "storyboard": {"type": "boolean"}, "storyboard_dir": {"type": "string"}, "video_md": {"type": "string"}}, "required": ["video"]}, "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false}},
        {"name": "describe_shot", "description": "Film-vocabulary description of one shot: size, view, level, lens, distance, focus and QA flags.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}}, "required": ["film"]}, "annotations": ro},
        {"name": "compare_films", "description": "Compare two films shot by shot (focal length, size, camera movement) as JSON with a diffs list.", "inputSchema": {"type": "object", "properties": {"a": {"type": "string"}, "b": {"type": "string"}}, "required": ["a", "b"]}, "annotations": ro},
        {"name": "export_usd", "description": "Write one shot's camera as an animated USDA UsdGeomCamera layer.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}, "path": {"type": "string"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "export_otio", "description": "Write the film's shot list as an OpenTimelineIO cut list.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "path": {"type": "string"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "compile_take", "description": "Compile a CozyClay motion spec (cozyclay.motion-spec.v1) into a cozyclay.take.v3 JSON on the X Bot or Y Bot rig. Optional out path writes the take to a file.", "inputSchema": {"type": "object", "properties": {"spec": {"type": "object"}, "rig": {"type": "string"}, "placement": {"type": "string"}, "out": {"type": "string"}}, "required": ["spec"]}, "annotations": write},
    ]})
}

pub(crate) type FilmList = [(&'static str, film::Film)];

pub(crate) fn spawn_self_text(args: &[String]) -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let out = Command::new(exe)
        .args(args)
        .output()
        .map_err(|e| format!("could not run self: {e}"))?;
    let mut text = format!(
        "exit={}\n{}",
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout)
    );
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if text.chars().count() > 8000 {
        text = text.chars().take(8000).collect();
        text += "\n[truncated]";
    }
    Ok(text)
}

pub(crate) fn find_film<'a>(all: &'a FilmList, name: &str) -> Result<&'a film::Film, String> {
    all.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, f)| f)
        .ok_or_else(|| format!("Unknown film '{name}'. Use list_films."))
}

pub(crate) fn mcp_call(
    name: &str,
    args: &serde_json::Value,
    all: &FilmList,
) -> Result<String, String> {
    match name {
        "list_films" => Ok(all.iter().map(|(n, _)| *n).collect::<Vec<_>>().join("\n")),
        "describe_film" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("describe_film needs film (string)")?;
            let film = find_film(all, fname)?;
            let facts = shot_facts(film, &render::Format::LANDSCAPE)?;
            Ok(facts_json(fname, film, &facts, "none"))
        }
        "render_prompt" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("render_prompt needs film (string)")?;
            let film = find_film(all, fname)?;
            let facts = shot_facts(film, &render::Format::LANDSCAPE)?;
            Ok(prompt_text(
                &facts,
                film.fps,
                args.get("style").and_then(|v| v.as_str()),
            ))
        }
        "describe_shot" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("describe_shot needs film (string)")?;
            let film = find_film(all, fname)?;
            let shot_idx = args.get("shot").and_then(|v| v.as_u64()).unwrap_or(1);
            let facts = shot_facts(film, &render::Format::LANDSCAPE)?;
            let f = facts
                .iter()
                .find(|f| f.index as u64 == shot_idx)
                .ok_or_else(|| format!("Shot {shot_idx} out of range (1..={})", facts.len()))?;
            Ok(format!(
                "{} · {} · {} · {}MM\nsubject fills {:.0}% of frame height\ndistance {:.2} m · focus {:.2} m\ncamera: {}\nqa: {}",
                f.size_name.to_uppercase(),
                f.view.to_uppercase(),
                f.level.to_uppercase(),
                f.focal_mm.round() as i64,
                f.subject_fill * 100.0,
                f.distance_m,
                f.distance_m,
                f.camera_phrase,
                if f.qa.is_empty() {
                    "none".to_string()
                } else {
                    f.qa.join(", ")
                }
            ))
        }
        "compare_films" => {
            let an = args
                .get("a")
                .and_then(|v| v.as_str())
                .ok_or("compare_films needs a (string)")?;
            let bn = args
                .get("b")
                .and_then(|v| v.as_str())
                .ok_or("compare_films needs b (string)")?;
            let fa = find_film(all, an)?;
            let fb = find_film(all, bn)?;
            let xa = shot_facts(fa, &render::Format::LANDSCAPE)?;
            let xb = shot_facts(fb, &render::Format::LANDSCAPE)?;
            Ok(compare_json(an, fa, &xa, bn, fb, &xb))
        }
        "ingest_video" => {
            let video = args
                .get("video")
                .and_then(|v| v.as_str())
                .ok_or("ingest_video needs video (string)")?;
            let threshold = args
                .get("threshold")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.4);
            if !(0.05..=0.95).contains(&threshold) {
                return Err("threshold must be from 0.05 to 0.95".into());
            }
            let opts = IngestOpts {
                name: args.get("name").and_then(|v| v.as_str()),
                threshold,
                dry_run: args
                    .get("dry_run")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                storyboard: args
                    .get("storyboard")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                storyboard_dir: args.get("storyboard_dir").and_then(|v| v.as_str()),
                tiles: None,
                video_md: args.get("video_md").and_then(|v| v.as_str()),
            };
            let (report, path) = ingest_video_opts(video, &opts)?;
            if path.is_empty() {
                Ok(format!("{report}\nDry run: template not written."))
            } else {
                Ok(format!("{report}\nTemplate: {path}"))
            }
        }
        "reproduce" => {
            let video = args
                .get("video")
                .and_then(|v| v.as_str())
                .ok_or("reproduce needs video (string)")?;
            let threshold = args
                .get("threshold")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.4);
            if !(0.05..=0.95).contains(&threshold) {
                return Err("threshold must be from 0.05 to 0.95".into());
            }
            let rounds = args.get("rounds").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
            if !(1..=5).contains(&rounds) {
                return Err("rounds must be from 1 to 5".into());
            }
            reproduce_video(
                video,
                args.get("name").and_then(|v| v.as_str()),
                threshold,
                rounds,
            )
        }
        "from_ir" => {
            let ir_file = args
                .get("ir")
                .and_then(|v| v.as_str())
                .ok_or("from_ir needs ir (string)")?;
            let path = write_template_from_ir(ir_file, args.get("name").and_then(|v| v.as_str()))?;
            Ok(format!("Template: {path}"))
        }
        "check" => spawn_self_text(&["--check".to_string()]),
        "build_assets" => {
            let mut argv = vec!["--assets".to_string()];
            if let Some(g) = args.get("vram_gb").and_then(|v| v.as_f64()) {
                argv.push("--vram-gb".to_string());
                argv.push(g.to_string());
            }
            spawn_self_text(&argv)
        }
        "render_film" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("render_film needs film (string)")?;
            find_film(all, fname)?;
            let mut argv = vec![fname.to_string()];
            for (key, flag) in [
                ("renderer", "--renderer"),
                ("pass", "--pass"),
                ("preset", "--preset"),
                ("aspect", "--aspect"),
                ("depth_curve", "--depth-curve"),
                ("depth_range", "--depth-range"),
                ("out", "--out"),
            ] {
                if let Some(s) = args.get(key).and_then(|v| v.as_str()) {
                    argv.push(flag.to_string());
                    argv.push(s.to_string());
                }
            }
            if args.get("pack").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--pack".to_string());
            }
            if let Some(g) = args.get("vram_gb").and_then(|v| v.as_f64()) {
                argv.push("--vram-gb".to_string());
                argv.push(g.to_string());
            }
            for key in ["start", "frames"] {
                if let Some(n) = args.get(key).and_then(|v| v.as_u64()) {
                    argv.push(format!("--{key}"));
                    argv.push(n.to_string());
                }
            }
            spawn_self_text(&argv)
        }
        "export_usd" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("export_usd needs film (string)")?;
            find_film(all, fname)?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("export_usd needs path (string)")?;
            let mut argv = vec![
                fname.to_string(),
                "--usd".to_string(),
                path.to_string(),
                "--info".to_string(),
            ];
            if let Some(n) = args.get("shot").and_then(|v| v.as_u64()) {
                argv.push("--shot".to_string());
                argv.push(n.to_string());
            }
            spawn_self_text(&argv)
        }
        "export_otio" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("export_otio needs film (string)")?;
            find_film(all, fname)?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("export_otio needs path (string)")?;
            spawn_self_text(&[
                fname.to_string(),
                "--otio".to_string(),
                path.to_string(),
                "--info".to_string(),
            ])
        }
        "compile_take" => {
            let spec = args.get("spec").ok_or("compile_take needs spec (object)")?;
            let rig = args
                .get("rig")
                .and_then(|v| v.as_str())
                .unwrap_or("x-bot-tpose");
            let placement = motion3::parse_placement(
                args.get("placement")
                    .and_then(|v| v.as_str())
                    .unwrap_or("0,0,0,0"),
            )?;
            let take = motion3::compile_take(spec, rig, placement)?;
            if let Some(path) = args.get("out").and_then(|v| v.as_str()) {
                if let Some(dir) = Path::new(path).parent() {
                    if !dir.as_os_str().is_empty() {
                        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                }
                let body = serde_json::to_string_pretty(&take).map_err(|e| e.to_string())?;
                fs::write(path, format!("{body}\n")).map_err(|e| e.to_string())?;
                Ok(format!(
                    "Take: {path} ({} frames, {} bones, rig {rig})",
                    take["frameCount"].as_u64().unwrap_or(0),
                    take["bones"].as_array().map(|a| a.len()).unwrap_or(0)
                ))
            } else {
                serde_json::to_string(&take).map_err(|e| e.to_string())
            }
        }
        other => Err(format!("Unknown tool '{other}'")),
    }
}

pub(crate) fn mcp_handle(req: &serde_json::Value, all: &FilmList) -> Option<serde_json::Value> {
    use serde_json::json;
    let id = req.get("id")?.clone();
    let method = req.get("method")?.as_str()?;
    let result = match method {
        "initialize" => {
            let pv = req
                .pointer("/params/protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2025-11-25");
            json!({"protocolVersion": pv, "capabilities": {"tools": {}}, "serverInfo": {"name": "er0s-motion-guide-mcp", "version": env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => mcp_tools(),
        "tools/call" => {
            let name = req
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = req
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            return Some(match mcp_call(name, &args, all) {
                Ok(text) => {
                    json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": text}]}})
                }
                Err(e) => {
                    json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": e}], "isError": true}})
                }
            });
        }
        _ => {
            return Some(
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not found: {method}")}}),
            );
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// MCP server over stdio: newline-delimited JSON-RPC. One tool registry,
/// shared with the CLI logic (describe/prompt/check/assets/render via self-spawn).
pub(crate) fn run_mcp(all: Vec<(&'static str, film::Film)>) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let req: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("mcp: bad json: {e}");
                continue;
            }
        };
        if let Some(resp) = mcp_handle(&req, &all) {
            writeln!(stdout, "{resp}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
