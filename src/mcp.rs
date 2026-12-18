//! MCP agent surface.
#![allow(unused_imports)]

use crate::*;
use std::io::Read;
use std::path::{Component, Path as StdPath, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_MCP_TIMEOUT_S: u64 = 300;

fn write_allowed() -> bool {
    matches!(
        env::var("ER0S_MCP_ALLOW_WRITE").ok().as_deref(),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

fn needs_write_permission(name: &str, args: &serde_json::Value) -> bool {
    match name {
        "build_assets" | "render_film" | "reproduce" | "from_ir" | "export_usd" | "export_otio" => {
            true
        }
        "ingest_video" => {
            let dry_run = args
                .get("dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let writes_extras = args
                .get("storyboard")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || args
                    .get("storyboard_dir")
                    .and_then(|v| v.as_str())
                    .is_some()
                || args.get("video_md").and_then(|v| v.as_str()).is_some();
            !dry_run || writes_extras
        }
        "compile_take" => args.get("out").and_then(|v| v.as_str()).is_some(),
        _ => false,
    }
}

fn check_write_permission(
    name: &str,
    args: &serde_json::Value,
    allowed: bool,
) -> Result<(), String> {
    if needs_write_permission(name, args) && !allowed {
        return Err(format!(
            "tool '{name}' can write files or start renders: set ER0S_MCP_ALLOW_WRITE=1 to allow it"
        ));
    }
    Ok(())
}

fn sandbox_root() -> Result<PathBuf, String> {
    env::current_dir()
        .map_err(|e| format!("could not read workspace directory: {e}"))?
        .canonicalize()
        .map_err(|e| format!("could not resolve workspace directory: {e}"))
}

/// Resolve a tool path inside the workspace root. Absolute paths are accepted
/// only when they stay inside the root, `..` is refused, and symlinks are
/// followed before the containment check so they cannot escape the workspace.
fn resolve_in_root(root: &StdPath, raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("path must not be empty".into());
    }
    let rel = StdPath::new(raw);
    if rel.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("path '{raw}' escapes the workspace sandbox"));
    }
    let joined = if rel.is_absolute() {
        rel.to_path_buf()
    } else {
        root.join(rel)
    };
    if joined.exists() {
        let canon = joined
            .canonicalize()
            .map_err(|e| format!("path '{raw}': {e}"))?;
        if !canon.starts_with(root) {
            return Err(format!("path '{raw}' escapes the workspace sandbox"));
        }
        return Ok(canon);
    }
    // Non-existing target (usually a write): resolve the nearest existing
    // ancestor, check it, then reattach the remaining normal components.
    let mut cursor = joined.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(md) = cursor.symlink_metadata() {
            if md.file_type().is_symlink() && !cursor.exists() {
                return Err(format!("path '{raw}' follows a broken symlink"));
            }
        }
        if cursor.exists() {
            break;
        }
        let Some(name) = cursor.file_name() else {
            return Err(format!("path '{raw}' escapes the workspace sandbox"));
        };
        tail.push(name.to_os_string());
        cursor = cursor
            .parent()
            .ok_or_else(|| format!("path '{raw}' escapes the workspace sandbox"))?
            .to_path_buf();
    }
    let canon = cursor
        .canonicalize()
        .map_err(|e| format!("path '{raw}': {e}"))?;
    if !canon.starts_with(root) {
        return Err(format!("path '{raw}' escapes the workspace sandbox"));
    }
    let mut out = canon;
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    if let Ok(md) = out.symlink_metadata() {
        if md.file_type().is_symlink() {
            return Err(format!("path '{raw}' follows a symlink"));
        }
    }
    Ok(out)
}

fn path_text(path: &StdPath) -> Result<String, String> {
    path.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "path is not valid UTF-8".to_string())
}

fn mcp_timeout() -> Duration {
    let secs = env::var("ER0S_MCP_TIMEOUT_S")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| (1..=3600).contains(v))
        .unwrap_or(DEFAULT_MCP_TIMEOUT_S);
    Duration::from_secs(secs)
}

#[cfg(unix)]
fn configure_process_group(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(not(unix))]
fn configure_process_group(_cmd: &mut Command) {}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// The child runs as its own process-group leader, so a negative pid reaches
/// ffmpeg and other grandchildren too.
fn kill_child_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    unsafe {
        kill(-(child.id() as i32), 9);
    }
    let _ = child.kill();
}

fn run_child_timeout(
    mut child: std::process::Child,
    timeout: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
    let out_thread = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let err_thread = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_thread.and_then(|h| h.join().ok()).unwrap_or_default();
                let stderr = err_thread.and_then(|h| h.join().ok()).unwrap_or_default();
                return Ok((status, stdout, stderr));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_child_tree(&mut child);
                    let _ = child.wait();
                    return Err(format!("command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("could not wait for child: {e}")),
        }
    }
}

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
        {"name": "check_provenance", "description": "Report the asset registry provenance and commercial-use gate (author, source, licence, allowed/blocked).", "inputSchema": {"type": "object", "properties": {}}, "annotations": ro},
        {"name": "build_assets", "description": "Rebuild assets/*.sculta into assets/*.obj. Optional vram_gb selects the decimation budget tier.", "inputSchema": {"type": "object", "properties": {"vram_gb": {"type": "number"}}}, "annotations": write},
        {"name": "render_film", "description": "Render a film by spawning this binary with CLI flags. Optional: renderer, pass, preset, aspect, depth_curve, depth_range, pack, vram_gb, start, frames, out.", "inputSchema": {"type": "object", "properties": {
            "film": {"type": "string"}, "renderer": {"type": "string"}, "pass": {"type": "string"},
            "preset": {"type": "string"}, "aspect": {"type": "string"}, "depth_curve": {"type": "string"},
            "depth_range": {"type": "string"}, "pack": {"type": "boolean"}, "out": {"type": "string"},
            "vram_gb": {"type": "number"}, "start": {"type": "integer"}, "frames": {"type": "integer"},
            "commercial": {"type": "boolean"}, "shorts_qa": {"type": "boolean"},
        }, "required": ["film"]}, "annotations": render_ann},
        {"name": "reproduce", "description": "End-to-end eyes loop: analyze an example video, generate a template, render it, diff against the source, and iterate (max rounds, early stop). Returns the JSON loop report.", "inputSchema": {"type": "object", "properties": {"video": {"type": "string"}, "name": {"type": "string"}, "threshold": {"type": "number"}, "rounds": {"type": "integer"}}, "required": ["video"]}, "annotations": render_ann},
        {"name": "from_ir", "description": "Regenerate a film template from an IR JSON file written by ingest (optionally under a new name).", "inputSchema": {"type": "object", "properties": {"ir": {"type": "string"}, "name": {"type": "string"}}, "required": ["ir"]}, "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false}},
        {"name": "ingest_video", "description": "Analyze an example video (cuts, palette, camera motion, audio loudness and silence) and write a reusable film template to src/films/. dry_run analyzes without writing the template. storyboard also writes storyboard.png and per-shot strips. Optional video_md path writes a VIDEO.md scaffold. Returns the analysis report JSON.", "inputSchema": {"type": "object", "properties": {"video": {"type": "string"}, "name": {"type": "string"}, "threshold": {"type": "number"}, "dry_run": {"type": "boolean"}, "storyboard": {"type": "boolean"}, "storyboard_dir": {"type": "string"}, "video_md": {"type": "string"}}, "required": ["video"]}, "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false}},
        {"name": "describe_shot", "description": "Film-vocabulary description of one shot: size, view, level, lens, distance, focus and QA flags.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}}, "required": ["film"]}, "annotations": ro},
        {"name": "compare_films", "description": "Compare two films shot by shot (focal length, size, camera movement) as JSON with a diffs list.", "inputSchema": {"type": "object", "properties": {"a": {"type": "string"}, "b": {"type": "string"}}, "required": ["a", "b"]}, "annotations": ro},
        {"name": "export_usd", "description": "Write one shot's camera as an animated USDA UsdGeomCamera layer. commercial=true applies the asset provenance gate.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}, "path": {"type": "string"}, "commercial": {"type": "boolean"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "export_otio", "description": "Write the film's shot list as an OpenTimelineIO cut list. commercial=true applies the asset provenance gate.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "path": {"type": "string"}, "commercial": {"type": "boolean"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "compile_take", "description": "Compile a CozyClay motion spec (cozyclay.motion-spec.v1) into a cozyclay.take.v3 JSON on the X Bot or Y Bot rig. Optional out path writes the take to a file.", "inputSchema": {"type": "object", "properties": {"spec": {"type": "object"}, "rig": {"type": "string"}, "placement": {"type": "string"}, "out": {"type": "string"}}, "required": ["spec"]}, "annotations": write},
    ]})
}

pub(crate) type FilmList = [(&'static str, film::Film)];

pub(crate) fn spawn_self_text(args: &[String]) -> Result<String, String> {
    spawn_self_text_timeout(args, mcp_timeout())
}

pub(crate) fn spawn_self_text_timeout(
    args: &[String],
    timeout: Duration,
) -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_process_group(&mut command);
    let child = command
        .spawn()
        .map_err(|e| format!("could not run self: {e}"))?;
    let (status, stdout, stderr) = run_child_timeout(child, timeout)?;
    let mut text = format!(
        "exit={}\n{}",
        status.code().unwrap_or(-1),
        String::from_utf8_lossy(&stdout)
    );
    text.push_str(&String::from_utf8_lossy(&stderr));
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
    check_write_permission(name, args, write_allowed())?;
    let root = sandbox_root()?;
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
            let raw_video = args
                .get("video")
                .and_then(|v| v.as_str())
                .ok_or("ingest_video needs video (string)")?;
            let video = path_text(&resolve_in_root(&root, raw_video)?)?;
            let threshold = args
                .get("threshold")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.4);
            if !(0.05..=0.95).contains(&threshold) {
                return Err("threshold must be from 0.05 to 0.95".into());
            }
            let mut argv = vec![
                "--ingest".to_string(),
                video,
                "--scene-threshold".to_string(),
                threshold.to_string(),
            ];
            if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                argv.push("--as".to_string());
                argv.push(name.to_string());
            }
            if args.get("dry_run").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--dry-run".to_string());
            }
            if args.get("storyboard").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--storyboard".to_string());
            }
            if let Some(dir) = args.get("storyboard_dir").and_then(|v| v.as_str()) {
                argv.push("--storyboard-dir".to_string());
                argv.push(path_text(&resolve_in_root(&root, dir)?)?);
            }
            if let Some(md) = args.get("video_md").and_then(|v| v.as_str()) {
                argv.push("--video-md".to_string());
                argv.push(path_text(&resolve_in_root(&root, md)?)?);
            }
            spawn_self_text(&argv)
        }
        "reproduce" => {
            let raw_video = args
                .get("video")
                .and_then(|v| v.as_str())
                .ok_or("reproduce needs video (string)")?;
            let video = path_text(&resolve_in_root(&root, raw_video)?)?;
            let threshold = args
                .get("threshold")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.4);
            if !(0.05..=0.95).contains(&threshold) {
                return Err("threshold must be from 0.05 to 0.95".into());
            }
            let rounds = args.get("rounds").and_then(|v| v.as_u64()).unwrap_or(3);
            if !(1..=5).contains(&rounds) {
                return Err("rounds must be from 1 to 5".into());
            }
            let mut argv = vec![
                "--reproduce".to_string(),
                video,
                "--scene-threshold".to_string(),
                threshold.to_string(),
                "--rounds".to_string(),
                rounds.to_string(),
            ];
            if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                argv.push("--as".to_string());
                argv.push(name.to_string());
            }
            spawn_self_text(&argv)
        }
        "from_ir" => {
            let raw_ir = args
                .get("ir")
                .and_then(|v| v.as_str())
                .ok_or("from_ir needs ir (string)")?;
            let ir_file = path_text(&resolve_in_root(&root, raw_ir)?)?;
            let path = write_template_from_ir(&ir_file, args.get("name").and_then(|v| v.as_str()))?;
            Ok(format!("Template: {path}"))
        }
        "check" => spawn_self_text(&["--check".to_string()]),
        "check_provenance" => {
            let text = fs::read_to_string(root.join("assets/registry.json"))
                .unwrap_or_else(|_| "{\"version\":1,\"assets\":[]}".to_string());
            let reg = crate::assets::AssetRegistry::from_json(&text)?;
            Ok(reg.provenance_report().to_string())
        }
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
            ] {
                if let Some(s) = args.get(key).and_then(|v| v.as_str()) {
                    argv.push(flag.to_string());
                    argv.push(s.to_string());
                }
            }
            if let Some(out) = args.get("out").and_then(|v| v.as_str()) {
                argv.push("--out".to_string());
                argv.push(path_text(&resolve_in_root(&root, out)?)?);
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
            if args.get("commercial").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--commercial".to_string());
            }
            if args.get("shorts_qa").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--shorts-qa".to_string());
            }
            spawn_self_text(&argv)
        }
        "export_usd" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("export_usd needs film (string)")?;
            find_film(all, fname)?;
            let raw_path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("export_usd needs path (string)")?;
            let path = path_text(&resolve_in_root(&root, raw_path)?)?;
            let mut argv = vec![
                fname.to_string(),
                "--usd".to_string(),
                path,
                "--info".to_string(),
            ];
            if let Some(n) = args.get("shot").and_then(|v| v.as_u64()) {
                argv.push("--shot".to_string());
                argv.push(n.to_string());
            }
            if args.get("commercial").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--commercial".to_string());
            }
            spawn_self_text(&argv)
        }
        "export_otio" => {
            let fname = args
                .get("film")
                .and_then(|v| v.as_str())
                .ok_or("export_otio needs film (string)")?;
            find_film(all, fname)?;
            let raw_path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("export_otio needs path (string)")?;
            let path = path_text(&resolve_in_root(&root, raw_path)?)?;
            let mut argv = vec![
                fname.to_string(),
                "--otio".to_string(),
                path,
                "--info".to_string(),
            ];
            if args.get("commercial").and_then(|v| v.as_bool()) == Some(true) {
                argv.push("--commercial".to_string());
            }
            spawn_self_text(&argv)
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
            if let Some(raw_path) = args.get("out").and_then(|v| v.as_str()) {
                let path = resolve_in_root(&root, raw_path)?;
                if let Some(dir) = path.parent() {
                    if !dir.as_os_str().is_empty() {
                        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                }
                let body = serde_json::to_string_pretty(&take).map_err(|e| e.to_string())?;
                fs::write(&path, format!("{body}\n")).map_err(|e| e.to_string())?;
                let shown = path_text(&path)?;
                Ok(format!(
                    "Take: {shown} ({} frames, {} bones, rig {rig})",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_tools_need_explicit_permission() {
        let args = serde_json::json!({"film": "starter"});
        assert!(!needs_write_permission("describe_film", &args));
        assert!(!needs_write_permission("check", &args));
        for tool in [
            "render_film",
            "build_assets",
            "export_usd",
            "export_otio",
            "reproduce",
            "from_ir",
        ] {
            assert!(needs_write_permission(tool, &args), "{tool}");
            assert!(
                check_write_permission(tool, &args, false)
                    .unwrap_err()
                    .contains("ER0S_MCP_ALLOW_WRITE"),
                "{tool}"
            );
            assert!(check_write_permission(tool, &args, true).is_ok());
        }
        let dry = serde_json::json!({"video": "a.mp4", "dry_run": true});
        assert!(!needs_write_permission("ingest_video", &dry));
        let dry_md = serde_json::json!({"video": "a.mp4", "dry_run": true, "video_md": "v.md"});
        assert!(needs_write_permission("ingest_video", &dry_md));
        let ingest = serde_json::json!({"video": "a.mp4"});
        assert!(needs_write_permission("ingest_video", &ingest));
        let take = serde_json::json!({"spec": {}});
        assert!(!needs_write_permission("compile_take", &take));
        let take_out = serde_json::json!({"spec": {}, "out": "take.json"});
        assert!(needs_write_permission("compile_take", &take_out));
    }

    #[test]
    fn paths_are_confined_to_the_workspace() {
        let root = env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("mcp-sandbox-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        fs::write(root.join("ok.txt"), b"hi").unwrap();
        assert_eq!(
            resolve_in_root(&root, "ok.txt").unwrap(),
            root.join("ok.txt")
        );
        assert_eq!(
            resolve_in_root(&root, "sub/new/take.json").unwrap(),
            root.join("sub/new/take.json")
        );
        assert_eq!(
            resolve_in_root(&root, root.join("new.png").to_str().unwrap()).unwrap(),
            root.join("new.png")
        );
        for bad in [
            "../escape.txt",
            "sub/../../escape.txt",
            "/etc/passwd",
            root.join("..").join("escape.txt").to_str().unwrap(),
            "",
        ] {
            assert!(resolve_in_root(&root, bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            let outside = root.parent().unwrap().join("mcp-outside-test.txt");
            let _ = fs::write(&outside, b"outside");
            let link = root.join("link.txt");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(resolve_in_root(&root, "link.txt").is_err());
            let dir_link = root.join("dirlink");
            std::os::unix::fs::symlink(outside.parent().unwrap(), &dir_link).unwrap();
            assert!(resolve_in_root(&root, "dirlink/new.txt").is_err());
            let broken = root.join("broken.txt");
            std::os::unix::fs::symlink(root.join("missing-target"), &broken).unwrap();
            assert!(resolve_in_root(&root, "broken.txt").is_err());
            let _ = fs::remove_file(&outside);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn subprocess_timeout_kills_and_returns_an_error() {
        let child = Command::new("sh")
            .args(["-c", "sleep 5"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let err = run_child_timeout(child, Duration::from_millis(80)).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(3));
        let child = Command::new("sh")
            .args(["-c", "printf hi"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (status, out, _) = run_child_timeout(child, Duration::from_secs(5)).unwrap();
        assert!(status.success());
        assert_eq!(out, b"hi");
    }
}
