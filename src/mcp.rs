//! MCP agent surface.
#![allow(unused_imports)]

use crate::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path as StdPath, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_MCP_TIMEOUT_S: u64 = 300;
const MAX_HTTP_BODY: usize = 1024 * 1024;
const MAX_TOOL_ARG_KEYS: usize = 16;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Structured call log: stderr always, plus a JSONL file when ER0S_MCP_LOG is set.
pub(crate) fn mcp_log(event: &str, fields: serde_json::Value) {
    let mut obj = serde_json::json!({
        "ts": now_secs(),
        "event": event,
        "pid": std::process::id(),
    });
    if let (Some(map), Some(extra)) = (obj.as_object_mut(), fields.as_object()) {
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
    }
    let line = obj.to_string();
    eprintln!("mcp-log: {line}");
    if let Ok(path) = env::var("ER0S_MCP_LOG") {
        let path = path.trim();
        if !path.is_empty() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

fn arg_keys(args: &serde_json::Value) -> Vec<String> {
    args.as_object()
        .map(|m| m.keys().take(MAX_TOOL_ARG_KEYS).cloned().collect())
        .unwrap_or_default()
}

fn docs_resource(uri: &str) -> Option<(&'static str, &'static str)> {
    match uri {
        "er0s://docs/shorts-soglia-9" => {
            Some(("text/markdown", include_str!("../docs/SHORTS-SOGLIA-9.md")))
        }
        "er0s://docs/mcp-integrations" => {
            Some(("text/markdown", include_str!("../docs/MCP-INTEGRATIONS.md")))
        }
        "er0s://docs/licenses" => Some(("text/markdown", include_str!("../docs/LICENSES.md"))),
        _ => None,
    }
}

fn mcp_resources(all: &FilmList) -> serde_json::Value {
    use serde_json::json;
    let mut rows = Vec::new();
    for (name, _) in all {
        rows.push(json!({
            "uri": format!("er0s://film/{name}/facts"),
            "name": format!("{name} scene facts"),
            "description": "Shot-by-shot camera, lens and QA facts as JSON",
            "mimeType": "application/json"
        }));
    }
    for (uri, name) in [
        ("er0s://docs/shorts-soglia-9", "Shorts soglia 9 template"),
        ("er0s://docs/mcp-integrations", "MCP integrations guide"),
        ("er0s://docs/licenses", "Licence and provenance audit"),
    ] {
        rows.push(json!({
            "uri": uri,
            "name": name,
            "mimeType": "text/markdown"
        }));
    }
    json!({"resources": rows})
}

fn mcp_read_resource(uri: &str, all: &FilmList) -> Result<serde_json::Value, String> {
    use serde_json::json;
    if let Some(rest) = uri.strip_prefix("er0s://film/") {
        if let Some(name) = rest.strip_suffix("/facts") {
            let film = find_film(all, name)?;
            let facts = shot_facts(film, &render::Format::LANDSCAPE)?;
            let text = facts_json(name, film, &facts, "none");
            return Ok(
                json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": text}]}),
            );
        }
    }
    if let Some((mime, text)) = docs_resource(uri) {
        return Ok(json!({"contents": [{"uri": uri, "mimeType": mime, "text": text}]}));
    }
    Err(format!("unknown resource '{uri}'"))
}

fn token_matches(provided: &str, expected: &str) -> bool {
    if expected.is_empty() {
        return false;
    }
    let a = provided.as_bytes();
    let b = expected.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn bearer_token(auth: Option<&str>) -> Option<&str> {
    let (scheme, token) = auth?.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

/// Pure HTTP request dispatcher used by the gateway and unit tests.
pub(crate) fn mcp_http_dispatch(
    method: &str,
    path: &str,
    authorization: Option<&str>,
    body: &[u8],
    expected_token: &str,
    all: &FilmList,
) -> (u16, &'static str, Vec<u8>) {
    let path = path.split_once('?').map(|x| x.0).unwrap_or(path);
    if path != "/mcp" {
        return (404, "text/plain", b"not found".to_vec());
    }
    if method != "POST" {
        return (
            405,
            "text/plain",
            b"method not allowed (POST /mcp)".to_vec(),
        );
    }
    let Some(token) = bearer_token(authorization) else {
        return (401, "text/plain", b"missing Bearer token".to_vec());
    };
    if !token_matches(token, expected_token) {
        return (401, "text/plain", b"invalid Bearer token".to_vec());
    }
    if body.len() > MAX_HTTP_BODY {
        return (413, "text/plain", b"request body too large".to_vec());
    }
    let req: serde_json::Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            let err = serde_json::json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": format!("parse error: {e}")}
            });
            return (400, "application/json", err.to_string().into_bytes());
        }
    };
    if let Some(batch) = req.as_array() {
        let mut responses = Vec::new();
        for item in batch {
            if let Some(resp) = mcp_handle(item, all) {
                responses.push(resp);
            }
        }
        if responses.is_empty() {
            return (202, "application/json", Vec::new());
        }
        return (
            200,
            "application/json",
            serde_json::Value::Array(responses).to_string().into_bytes(),
        );
    }
    match mcp_handle(&req, all) {
        Some(resp) => (200, "application/json", resp.to_string().into_bytes()),
        None => (202, "application/json", Vec::new()),
    }
}

/// Streamable HTTP gateway: POST /mcp, Bearer token from ER0S_MCP_HTTP_TOKEN,
/// loopback only, bounded bodies, structured call logging.
pub(crate) fn run_mcp_http(port: u16, all: Vec<(&'static str, film::Film)>) -> Result<(), String> {
    let token = env::var("ER0S_MCP_HTTP_TOKEN").unwrap_or_default();
    if token.len() < 16 {
        return Err(
            "ER0S_MCP_HTTP_TOKEN must be set (at least 16 characters) before --mcp-http".into(),
        );
    }
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("mcp-http port {port}: {e}"))?;
    eprintln!("mcp-http: http://127.0.0.1:{port}/mcp (POST, Bearer token required, loopback only)");
    mcp_log(
        "http_start",
        serde_json::json!({"port": port, "bind": "127.0.0.1"}),
    );
    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                if let Err(e) = handle_mcp_http(&mut stream, &token, &all) {
                    eprintln!("mcp-http: {e}");
                }
            }
            Err(e) => eprintln!("mcp-http: {e}"),
        }
    }
    Ok(())
}

fn handle_mcp_http(stream: &mut TcpStream, token: &str, all: &FilmList) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut line = String::new();
    let mut body = Vec::new();
    let mut authorization: Option<String> = None;
    {
        let mut r = BufReader::new(&*stream);
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        let mut content_length = 0usize;
        loop {
            let mut head = String::new();
            let n = r.read_line(&mut head).map_err(|e| e.to_string())?;
            if n == 0 || head == "\r\n" || head == "\n" {
                break;
            }
            if let Some((k, v)) = head.split_once(':') {
                let k = k.trim();
                if k.eq_ignore_ascii_case("content-length") {
                    content_length = v.trim().parse().unwrap_or(0);
                } else if k.eq_ignore_ascii_case("authorization") {
                    authorization = Some(v.trim().to_string());
                }
            }
        }
        if content_length > MAX_HTTP_BODY {
            let head =
                "HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head.as_bytes());
            mcp_log(
                "http",
                serde_json::json!({"method": "POST", "path": "/mcp", "status": 413}),
            );
            return Ok(());
        }
        if content_length > 0 {
            body.resize(content_length, 0);
            r.read_exact(&mut body).map_err(|e| e.to_string())?;
        }
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let started = Instant::now();
    let (status, mime, out) =
        mcp_http_dispatch(method, target, authorization.as_deref(), &body, token, all);
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        out.len()
    );
    if status == 401 {
        head.push_str("WWW-Authenticate: Bearer realm=\"er0s-mcp\"\r\n");
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(&out))
        .and_then(|_| stream.flush())
        .map_err(|e| e.to_string())?;
    mcp_log(
        "http",
        serde_json::json!({
            "method": method,
            "path": target,
            "status": status,
            "bytes": out.len(),
            "ms": started.elapsed().as_millis() as u64,
        }),
    );
    Ok(())
}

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
            json!({
                "protocolVersion": pv,
                "capabilities": {"tools": {}, "resources": {}, "logging": {}},
                "serverInfo": {"name": "er0s-motion-guide-mcp", "version": env!("CARGO_PKG_VERSION")}
            })
        }
        "ping" => json!({}),
        "logging/setLevel" => json!({}),
        "tools/list" => mcp_tools(),
        "resources/list" => mcp_resources(all),
        "resources/templates/list" => json!({"resourceTemplates": [{
            "uriTemplate": "er0s://film/{film}/facts",
            "name": "film scene facts",
            "mimeType": "application/json"
        }]}),
        "resources/read" => {
            let uri = req
                .pointer("/params/uri")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match mcp_read_resource(uri, all) {
                Ok(value) => value,
                Err(e) => {
                    return Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32002, "message": e}
                    }));
                }
            }
        }
        "tools/call" => {
            let name = req
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = req
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let started = Instant::now();
            let outcome = mcp_call(name, &args, all);
            mcp_log(
                "tool_call",
                json!({
                    "tool": name,
                    "ok": outcome.is_ok(),
                    "arg_keys": arg_keys(&args),
                    "ms": started.elapsed().as_millis() as u64,
                }),
            );
            return Some(match outcome {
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
            mcp_log(
                "rpc",
                serde_json::json!({
                    "transport": "stdio",
                    "method": req.get("method").and_then(|v| v.as_str()).unwrap_or(""),
                    "error": resp.get("error").is_some(),
                }),
            );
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
    fn mcp_resources_expose_film_facts_and_docs() {
        use serde_json::json;
        let all = films::all();
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}});
        let resp = mcp_handle(&init, &all).unwrap();
        assert!(resp["result"]["capabilities"]["resources"].is_object());
        assert!(resp["result"]["capabilities"]["logging"].is_object());
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "resources/list"});
        let resp = mcp_handle(&list, &all).unwrap();
        let uris: Vec<&str> = resp["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["uri"].as_str())
            .collect();
        assert!(uris.contains(&"er0s://film/starter/facts"), "{uris:?}");
        assert!(uris.contains(&"er0s://docs/shorts-soglia-9"), "{uris:?}");
        let read = json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "er0s://film/starter/facts"}});
        let resp = mcp_handle(&read, &all).unwrap();
        assert!(
            resp["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Wide")
        );
        let doc = json!({"jsonrpc": "2.0", "id": 4, "method": "resources/read", "params": {"uri": "er0s://docs/shorts-soglia-9"}});
        let resp = mcp_handle(&doc, &all).unwrap();
        assert!(
            resp["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("5 blocchi")
        );
        let bad = json!({"jsonrpc": "2.0", "id": 5, "method": "resources/read", "params": {"uri": "er0s://nope"}});
        let resp = mcp_handle(&bad, &all).unwrap();
        assert_eq!(resp["error"]["code"], -32002);
    }

    #[test]
    fn http_dispatch_enforces_bearer_batch_and_limits() {
        use serde_json::json;
        let all = films::all();
        let token = "test-token-0123456789";
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}).to_string();
        let (code, _, body) = mcp_http_dispatch("POST", "/mcp", None, init.as_bytes(), token, &all);
        assert_eq!(code, 401);
        assert!(String::from_utf8_lossy(&body).contains("missing"));
        let auth = format!("Bearer {token}");
        let (code, _, _) = mcp_http_dispatch(
            "POST",
            "/mcp",
            Some("Bearer wrong-token-0000"),
            init.as_bytes(),
            token,
            &all,
        );
        assert_eq!(code, 401);
        let (code, _, _) =
            mcp_http_dispatch("POST", "/mcp", Some(&auth), init.as_bytes(), token, &all);
        assert_eq!(code, 200);
        let (code, _, _) = mcp_http_dispatch("GET", "/mcp", Some(&auth), b"", token, &all);
        assert_eq!(code, 405);
        let (code, _, _) = mcp_http_dispatch("POST", "/nope", Some(&auth), b"{}", token, &all);
        assert_eq!(code, 404);
        let batch = json!([init_json(), {"jsonrpc": "2.0", "id": 2, "method": "ping"}]).to_string();
        let (code, _, body) =
            mcp_http_dispatch("POST", "/mcp", Some(&auth), batch.as_bytes(), token, &all);
        assert_eq!(code, 200);
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
        let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
        let (code, _, body) =
            mcp_http_dispatch("POST", "/mcp", Some(&auth), note.as_bytes(), token, &all);
        assert_eq!(code, 202);
        assert!(body.is_empty());
        let (code, _, body) = mcp_http_dispatch("POST", "/mcp", Some(&auth), b"{bad", token, &all);
        assert_eq!(code, 400);
        assert!(String::from_utf8_lossy(&body).contains("-32700"));
        let big = vec![b' '; MAX_HTTP_BODY + 1];
        let (code, _, _) = mcp_http_dispatch("POST", "/mcp", Some(&auth), &big, token, &all);
        assert_eq!(code, 413);
    }

    fn init_json() -> serde_json::Value {
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}})
    }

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
