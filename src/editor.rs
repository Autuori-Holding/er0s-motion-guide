//! Local studio console: one std-only HTTP server that renders a still for any
//! moment of a film, plays a shot as a real clip, keeps a render queue and
//! serves the page in `assets/studio.html`, `studio.css` and `studio.js`.
//!
//! `er0s-motion-guide edit <film>` prints a URL. Every frame comes from the same
//! code that writes the film, so what the console shows is what ships.
#![allow(dead_code)]

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PAGE: &str = include_str!("../assets/studio.html");
const CSS: &str = include_str!("../assets/studio.css");
const JS: &str = include_str!("../assets/studio.js");
const ICON: &str = include_str!("../assets/studio.svg");

const STYLES: [&str; 8] = [
    "none", "warm", "noir", "pop", "soft", "poster", "blueprint", "cosmic",
];

#[derive(Clone)]
struct ShotSpan {
    name: String,
    start: u32,
    length: u32,
}

struct Current {
    film: String,
    fps: u32,
    frames: u32,
    shots: Vec<ShotSpan>,
}

struct Job {
    id: u64,
    out: PathBuf,
    frames: u32,
    started: Instant,
    finished: Option<f64>,
    status: String,
    log: String,
    pid: u32,
}

pub struct Editor {
    size: (u32, u32),
    extra: Vec<String>,
    cur: Mutex<Current>,
    /// One render at a time: stills, clips and the queue share the GPU.
    render: Mutex<()>,
    renderer: Mutex<Option<String>>,
    /// Measured milliseconds per still frame, used for the honest estimate.
    ms_frame: Mutex<f64>,
    job: Mutex<Option<Arc<Mutex<Job>>>>,
}

/// `edit <film> [--port N] [--size WxH] [-- <render flags>]`
pub fn command(args: &[String]) -> Result<(), String> {
    let (mut film, mut port, mut size) = (None::<String>, 7787u16, (270u32, 480u32));
    let mut extra = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => {
                port = it
                    .next()
                    .ok_or("--port needs a value")?
                    .parse()
                    .map_err(|_| "Bad --port")?
            }
            "--size" => {
                let v = it.next().ok_or("--size needs a value")?;
                size = parse_size(v)?;
            }
            "--" => {
                extra = it.map(|s| s.to_string()).collect();
                break;
            }
            s if s.starts_with("--") => return Err(format!("Unknown edit option {s}")),
            s => {
                if film.is_some() {
                    return Err(format!("Unexpected argument '{s}' after the film name"));
                }
                film = Some(s.to_string());
            }
        }
    }
    let film = film.ok_or("edit needs a film name: er0s-motion-guide edit <film>")?;
    let editor = Arc::new(Editor::new(&film, size, extra)?);
    let (frames, fps) = {
        let cur = editor.current();
        (cur.frames, cur.fps)
    };
    println!("studio: http://127.0.0.1:{port}/  ({frames} fotogrammi, {fps} fps)");
    editor.serve(port)
}

impl Editor {
    pub fn new(film: &str, size: (u32, u32), extra: Vec<String>) -> Result<Editor, String> {
        let cur = resolve(film)?;
        Ok(Editor {
            size,
            extra,
            cur: Mutex::new(cur),
            render: Mutex::new(()),
            renderer: Mutex::new(None),
            ms_frame: Mutex::new(420.0),
            job: Mutex::new(None),
        })
    }

    fn current(&self) -> std::sync::MutexGuard<'_, Current> {
        self.cur.lock().unwrap()
    }

    pub fn serve(self: &Arc<Self>, port: u16) -> Result<(), String> {
        let listener =
            TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
        // One thread per connection. A browser holds several sockets open and
        // may stall reading one of them; a sequential loop then starves every
        // other request, page included. The write timeout bounds a stalled
        // client, never the handler.
        for stream in listener.incoming() {
            match stream {
                Ok(mut s) => {
                    let editor = Arc::clone(self);
                    std::thread::spawn(move || {
                        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
                        if let Err(e) = editor.handle(&mut s) {
                            let _ = respond(
                                &mut s,
                                "500 Internal Server Error",
                                "text/plain; charset=utf-8",
                                e.as_bytes(),
                            );
                        }
                    });
                }
                Err(e) => eprintln!("studio: {e}"),
            }
        }
        Ok(())
    }

    fn handle(&self, stream: &mut TcpStream) -> Result<(), String> {
        let (method, target) = read_request(stream)?;
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (target.clone(), String::new()),
        };
        match (method.as_str(), path.as_str()) {
            ("GET", "/") | ("GET", "/index.html") => {
                respond(stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes())
            }
            ("GET", "/studio.css") => {
                respond(stream, "200 OK", "text/css; charset=utf-8", CSS.as_bytes())
            }
            ("GET", "/studio.js") => respond(
                stream,
                "200 OK",
                "text/javascript; charset=utf-8",
                JS.as_bytes(),
            ),
            ("GET", "/favicon.svg") | ("GET", "/favicon.ico") => {
                respond(stream, "200 OK", "image/svg+xml", ICON.as_bytes())
            }
            ("GET", "/shots.json") | ("GET", "/api/state") => {
                let body = self.state_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/api/status") => {
                let renderer = self.renderer.lock().unwrap().clone().unwrap_or_default();
                let ms = *self.ms_frame.lock().unwrap();
                let body = format!(
                    "{{\"renderer\":\"{}\",\"ms_frame\":{:.0}}}",
                    escape(&renderer),
                    ms
                );
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/api/film.mp4") => {
                let cur = self.current();
                match newest_render(&cur.film, cur.frames) {
                    Some((path, _)) => match std::fs::read(&path) {
                        Ok(mp4) => respond(stream, "200 OK", "video/mp4", &mp4),
                        Err(e) => respond(
                            stream,
                            "500 Internal Server Error",
                            "text/plain; charset=utf-8",
                            e.to_string().as_bytes(),
                        ),
                    },
                    None => respond(
                        stream,
                        "404 Not Found",
                        "text/plain; charset=utf-8",
                        b"nessun render completo in renders/",
                    ),
                }
            }
            ("GET", "/api/films") => {
                let body = films_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("POST", "/api/film") => {
                let q = query_map(&query);
                let name = q.get("name").ok_or("name mancante")?;
                let cur = resolve(name)?;
                let body = self.state_for(&cur);
                *self.current() = cur;
                self.job.lock().unwrap().take();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/frame.png") => {
                let (size, args) = self.look_args(&query)?;
                let film = self.current().film.clone();
                let frame = self.frame_of(&query, &self.current());
                let _guard = self.render.lock().unwrap();
                match self.still(&film, frame, size, &args) {
                    Ok(png) => respond(stream, "200 OK", "image/png", &png),
                    Err(e) => respond(
                        stream,
                        "500 Internal Server Error",
                        "text/plain; charset=utf-8",
                        e.as_bytes(),
                    ),
                }
            }
            ("GET", "/api/clip.mp4") => {
                let (size, args) = self.look_args(&query)?;
                let (start, count) = self.range_of(&query)?;
                let film = self.current().film.clone();
                let _guard = self.render.lock().unwrap();
                match self.clip(&film, start, count, size, &args) {
                    Ok(mp4) => respond(stream, "200 OK", "video/mp4", &mp4),
                    Err(e) => respond(
                        stream,
                        "500 Internal Server Error",
                        "text/plain; charset=utf-8",
                        e.as_bytes(),
                    ),
                }
            }
            ("POST", "/api/render") => match self.start_job(&query) {
                Ok(body) => respond(stream, "200 OK", "application/json", body.as_bytes()),
                Err(e) => respond(stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            },
            ("GET", "/api/render") => {
                let body = self.job_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("POST", "/api/render/cancel") => {
                let body = self.cancel_job();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("POST", "/api/reveal") => match self.reveal() {
                Ok(path) => {
                    let body = format!("{{\"ok\":true,\"path\":\"{}\"}}", escape(&path));
                    respond(stream, "200 OK", "application/json", body.as_bytes())
                }
                Err(e) => respond(stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            },
            _ => respond(stream, "404 Not Found", "text/plain; charset=utf-8", b"not found"),
        }
    }

    fn frame_of(&self, query: &str, cur: &Current) -> u32 {
        let q = query_map(query);
        let mut t: f64 = q.get("t").and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let mut f: Option<u32> = q.get("f").and_then(|v| v.parse().ok());
        if let Some(v) = q.get("s") {
            t = v.parse().unwrap_or(0.0);
        }
        let frame = f.take().unwrap_or_else(|| (t * cur.fps as f64).round() as u32);
        frame.min(cur.frames.saturating_sub(1))
    }

    fn range_of(&self, query: &str) -> Result<(u32, u32), String> {
        let q = query_map(query);
        let cur = self.current();
        let start: u32 = q
            .get("start")
            .and_then(|v| v.parse().ok())
            .ok_or("start mancante")?;
        let count: u32 = q
            .get("frames")
            .and_then(|v| v.parse().ok())
            .ok_or("frames mancante")?;
        if start >= cur.frames {
            return Err("start oltre la fine del film".into());
        }
        let count = count.clamp(1, cur.frames - start).min(900);
        Ok((start, count))
    }

    /// Render flags for one request: the CLI defaults, with the query on top.
    fn look_args(&self, query: &str) -> Result<((u32, u32), Vec<String>), String> {
        let q = query_map(query);
        let size = match q.get("size") {
            Some(v) => parse_size(v)?,
            None => self.size,
        };
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.extra.len() {
            let flag = &self.extra[i];
            let val = self.extra.get(i + 1);
            let over = match flag.as_str() {
                "--ss" | "--style" | "--bloom" | "--bloom-threshold" | "--fog" => q.contains_key(
                    match flag.as_str() {
                        "--bloom-threshold" => "bt",
                        "--ss" => "ss",
                        "--style" => "style",
                        "--bloom" => "bloom",
                        _ => "fog",
                    },
                ),
                _ => false,
            };
            if !over {
                out.push(flag.clone());
                if let Some(v) = val {
                    out.push(v.clone());
                }
            }
            i += if val.is_some() { 2 } else { 1 };
        }
        if let Some(v) = q.get("ss") {
            let n: u32 = v.parse().map_err(|_| "ss non valido")?;
            if !(1..=4).contains(&n) {
                return Err("ss fuori intervallo (1..4)".into());
            }
            out.push("--ss".into());
            out.push(n.to_string());
        }
        if let Some(v) = q.get("style") {
            if !STYLES.contains(&v.as_str()) {
                return Err(format!("stile sconosciuto '{v}'"));
            }
            if v != "none" {
                out.push("--style".into());
                out.push(v.clone());
            }
        }
        for (key, flag, lo, hi) in [
            ("bloom", "--bloom", 0.0, 1.5),
            ("bt", "--bloom-threshold", 0.0, 2.0),
            ("fog", "--fog", 0.0, 1.0),
        ] {
            if let Some(v) = q.get(key) {
                let n: f64 = v.parse().map_err(|_| "valore numerico non valido")?;
                if !(lo..=hi).contains(&n) {
                    return Err(format!("{key} fuori intervallo"));
                }
                out.push(flag.into());
                out.push(format!("{n:.3}"));
            }
        }
        Ok((size, out))
    }

    fn state_json(&self) -> String {
        let cur = self.current();
        self.state_for(&cur)
    }

    fn state_for(&self, cur: &Current) -> String {
        let mut s = state_json_for(cur, self.size, &self.extra);
        let renderer = self.renderer.lock().unwrap().clone().unwrap_or_default();
        let render = newest_render(&cur.film, cur.frames)
            .map(|(p, t)| {
                format!(
                    "{{\"file\":\"{}\",\"mtime\":{}}}",
                    escape(&p.to_string_lossy()),
                    t
                )
            })
            .unwrap_or_else(|| "null".into());
        s.pop();
        s.push_str(&format!(
            ",\"renderer\":\"{}\",\"render\":{render}}}",
            escape(&renderer)
        ));
        s
    }

    fn job_json(&self) -> String {
        let slot = self.job.lock().unwrap();
        let Some(job) = slot.as_ref() else {
            return "{\"job\":null}".into();
        };
        let j = job.lock().unwrap();
        let elapsed = j.finished.unwrap_or_else(|| j.started.elapsed().as_secs_f64());
        let ms = *self.ms_frame.lock().unwrap();
        let est = (elapsed / (ms / 1000.0 * j.frames.max(1) as f64)).clamp(0.0, 0.995);
        let prog = if j.status == "fatto" { 1.0 } else { est };
        format!(
            "{{\"job\":{{\"id\":{},\"status\":\"{}\",\"out\":\"{}\",\"frames\":{},\"elapsed\":{:.2},\"progress\":{:.3},\"log\":\"{}\"}}}}",
            j.id,
            escape(&j.status),
            escape(&j.out.to_string_lossy()),
            j.frames,
            elapsed,
            prog,
            escape(&tail(&j.log, 600))
        )
    }

    fn start_job(&self, query: &str) -> Result<String, String> {
        if let Some(job) = self.job.lock().unwrap().as_ref() {
            let j = job.lock().unwrap();
            if j.status == "in corso" {
                return Err("un render è già in corso".into());
            }
        }
        let (size, args) = self.look_args(query)?;
        let q = query_map(query);
        let cur = self.current();
        let start: u32 = q.get("start").and_then(|v| v.parse().ok()).unwrap_or(0);
        let count: u32 = q
            .get("frames")
            .and_then(|v| v.parse().ok())
            .unwrap_or(cur.frames);
        if start >= cur.frames {
            return Err("start oltre la fine del film".into());
        }
        let count = count.clamp(1, cur.frames - start);
        let name = sanitize(
            q.get("name").map(|s| s.as_str()).unwrap_or(cur.film.as_str()),
        );
        let dir = renders_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("renders/: {e}"))?;
        let out = dir.join(format!(
            "{name}-{}-{}f.mp4",
            start,
            count
        ));
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.arg(&cur.film)
            .args(["--start", &start.to_string()])
            .args(["--frames", &count.to_string()])
            .args(["--size", &format!("{}x{}", size.0, size.1)])
            .args(["--out", &out.to_string_lossy()])
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = cmd.spawn().map_err(|e| format!("render: {e}"))?;
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let job = Arc::new(Mutex::new(Job {
            id,
            out: out.clone(),
            frames: count,
            started: Instant::now(),
            finished: None,
            status: "in corso".into(),
            log: String::new(),
            pid: child.id(),
        }));
        *self.job.lock().unwrap() = Some(Arc::clone(&job));
        std::thread::spawn(move || watch(child, job));
        Ok(format!(
            "{{\"job\":{{\"id\":{id},\"status\":\"in corso\",\"out\":\"{}\",\"frames\":{count},\"elapsed\":0.0,\"progress\":0.0,\"log\":\"\"}}}}",
            escape(&out.to_string_lossy())
        ))
    }

    fn cancel_job(&self) -> String {
        let slot = self.job.lock().unwrap();
        let Some(job) = slot.as_ref() else {
            return "{\"ok\":false,\"reason\":\"nessun render\"}".into();
        };
        let mut j = job.lock().unwrap();
        if j.status != "in corso" {
            return "{\"ok\":false,\"reason\":\"render già concluso\"}".into();
        }
        j.status = "annullato".into();
        let pid = j.pid.to_string();
        let _ = Command::new("kill").arg("-TERM").arg(pid).status();
        "{\"ok\":true}".into()
    }

    /// Placeholder used by the old editor's slash route; kept for tests.
    fn shots_json(&self) -> String {
        let cur = self.current();
        let shots: Vec<String> = cur
            .shots
            .iter()
            .map(|s| {
                format!(
                    "{{\"name\":\"{}\",\"start\":{},\"length\":{}}}",
                    escape(&s.name),
                    s.start,
                    s.length
                )
            })
            .collect();
        format!(
            "{{\"film\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.3},\"shots\":[{}]}}",
            escape(&cur.film),
            cur.fps,
            cur.frames,
            cur.frames as f64 / cur.fps.max(1) as f64,
            shots.join(",")
        )
    }

    /// PNG of one frame, cached under `~/.cache/er0s-editor/<film>/<key>/`.
    fn still(
        &self,
        film: &str,
        frame: u32,
        size: (u32, u32),
        args: &[String],
    ) -> Result<Vec<u8>, String> {
        let dir = still_dir(film, size, args);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let png = dir.join(format!("{frame:06}.png"));
        if let Ok(bytes) = std::fs::read(&png) {
            return Ok(bytes);
        }
        let t0 = Instant::now();
        let mp4 = dir.join(format!("{frame:06}.mp4"));
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let out = Command::new(exe)
            .arg(film)
            .args(["--start", &frame.to_string(), "--frames", "1"])
            .args(["--size", &format!("{}x{}", size.0, size.1)])
            .args(["--out", &mp4.to_string_lossy()])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("render: {e}"))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(format!("render non riuscito: {}", tail(&msg, 400)));
        }
        *self.ms_frame.lock().unwrap() = t0.elapsed().as_secs_f64() * 1000.0;
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(line) = stderr.lines().find(|l| l.starts_with("Renderer: ")) {
            *self.renderer.lock().unwrap() = Some(line.trim_start_matches("Renderer: ").into());
        }
        let conv = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(&mp4)
            .args(["-frames:v", "1", "-update", "1"])
            .arg(&png)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        let _ = std::fs::remove_file(&mp4);
        if !conv.status.success() {
            let msg = String::from_utf8_lossy(&conv.stderr);
            return Err(format!("ffmpeg non riuscito: {}", tail(&msg, 400)));
        }
        std::fs::read(&png).map_err(|e| e.to_string())
    }

    /// A real clip of one range, cached by its look, so play is a video, not a
    /// slideshow of stills.
    fn clip(
        &self,
        film: &str,
        start: u32,
        count: u32,
        size: (u32, u32),
        args: &[String],
    ) -> Result<Vec<u8>, String> {
        let dir = cache_dir().join("clips").join(sanitize(film));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let key = hash_key(size, args, Some((start, count)));
        let mp4 = dir.join(format!("{key}.mp4"));
        if let Ok(bytes) = std::fs::read(&mp4) {
            return Ok(bytes);
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let tmp = dir.join(format!("{key}.part.mp4"));
        let out = Command::new(exe)
            .arg(film)
            .args(["--start", &start.to_string()])
            .args(["--frames", &count.to_string()])
            .args(["--size", &format!("{}x{}", size.0, size.1)])
            .args(["--out", &tmp.to_string_lossy()])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("clip: {e}"))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("clip non riuscita: {}", tail(&msg, 400)));
        }
        std::fs::rename(&tmp, &mp4).map_err(|e| e.to_string())?;
        std::fs::read(&mp4).map_err(|e| e.to_string())
    }

    fn reveal(&self) -> Result<String, String> {
        let dir = renders_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Command::new("xdg-open")
            .arg(&dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("xdg-open: {e}"))?;
        Ok(dir.to_string_lossy().to_string())
    }
}

fn watch(child: Child, job: Arc<Mutex<Job>>) {
    let out = child.wait_with_output();
    let mut j = job.lock().unwrap();
    if j.status != "in corso" {
        return;
    }
    j.finished = Some(j.started.elapsed().as_secs_f64());
    match out {
        Ok(o) if o.status.success() => {
            j.status = "fatto".into();
            let stdout = String::from_utf8_lossy(&o.stdout);
            j.log = stdout
                .lines()
                .filter(|l| l.starts_with("Renderer: ") || l.contains(" frames,"))
                .collect::<Vec<_>>()
                .join("\n");
        }
        Ok(o) => {
            j.status = "fallito".into();
            let mut msg = String::from_utf8_lossy(&o.stderr).to_string();
            if msg.trim().is_empty() {
                msg = String::from_utf8_lossy(&o.stdout).to_string();
            }
            j.log = tail(&msg, 600);
        }
        Err(e) => {
            j.status = "fallito".into();
            j.log = e.to_string();
        }
    }
}

/// Newest full-film render for this name, with its mtime, if the sidecar says
/// it covers every frame. A shot render is not a film preview.
fn newest_render(film: &str, frames: u32) -> Option<(PathBuf, u64)> {
    let dir = renders_dir();
    let mut best: Option<(PathBuf, u64, u64)> = None;
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("mp4") {
            continue;
        }
        let name = path.file_name()?.to_string_lossy().to_string();
        if !name.starts_with(film) {
            continue;
        }
        let meta = entry.metadata().ok()?;
        let mtime = meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_secs();
        let count = std::fs::read_to_string(path.with_extension("json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("frames").and_then(|f| f.as_u64()))
            .unwrap_or(0) as u32;
        if count != frames {
            continue;
        }
        if best.as_ref().is_none_or(|(_, m, _)| mtime > *m) {
            best = Some((path, mtime, count as u64));
        }
    }
    best.map(|(p, m, _)| (p, m))
}

fn resolve(name: &str) -> Result<Current, String> {
    let found = crate::films::all()
        .into_iter()
        .find(|(n, _)| *n == name)
        .ok_or(format!("film sconosciuto '{name}'. Usa --list"))?;
    let mut start = 0u32;
    let shots = found
        .1
        .shots
        .iter()
        .map(|s| {
            let shot = ShotSpan {
                name: s.name.to_string(),
                start,
                length: s.length,
            };
            start += s.length;
            shot
        })
        .collect();
    Ok(Current {
        film: name.to_string(),
        fps: found.1.fps,
        frames: found.1.total(),
        shots,
    })
}

fn films_json() -> String {
    let items: Vec<String> = crate::films::all()
        .into_iter()
        .map(|(name, film)| {
            let frames = film.total();
            format!(
                "{{\"name\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.2},\"shots\":{}}}",
                escape(name),
                film.fps,
                frames,
                frames as f64 / film.fps.max(1) as f64,
                film.shots.len()
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn state_json_for(cur: &Current, size: (u32, u32), extra: &[String]) -> String {
    let shots: Vec<String> = cur
        .shots
        .iter()
        .map(|s| {
            format!(
                "{{\"name\":\"{}\",\"start\":{},\"length\":{}}}",
                escape(&s.name),
                s.start,
                s.length
            )
        })
        .collect();
    let mut look = HashMap::new();
    let mut i = 0;
    while i < extra.len() {
        let flag = extra[i].as_str();
        let val = extra.get(i + 1);
        if let Some(v) = val {
            look.insert(flag, v.clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    let num = |k: &str| -> String {
        look.get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| format!("{v}"))
            .unwrap_or_else(|| "null".into())
    };
    let text = |k: &str| -> String {
        look.get(k)
            .map(|v| format!("\"{}\"", escape(v)))
            .unwrap_or_else(|| "null".into())
    };
    format!(
        "{{\"film\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.3},\"shots\":[{}],\"size\":[{},{}],\"look\":{{\"ss\":{},\"style\":{},\"bloom\":{},\"bt\":{},\"fog\":{}}}}}",
        escape(&cur.film),
        cur.fps,
        cur.frames,
        cur.frames as f64 / cur.fps.max(1) as f64,
        shots.join(","),
        size.0,
        size.1,
        num("--ss"),
        text("--style"),
        num("--bloom"),
        num("--bloom-threshold"),
        num("--fog")
    )
}

fn parse_size(v: &str) -> Result<(u32, u32), String> {
    let (w, h) = v.split_once('x').ok_or("size vuole WxH, per esempio 270x480")?;
    let w: u32 = w.parse().map_err(|_| "Bad size width")?;
    let h: u32 = h.parse().map_err(|_| "Bad size height")?;
    if !(16..=2160).contains(&w) || !(16..=2160).contains(&h) {
        return Err("size fuori intervallo (16..2160)".into());
    }
    Ok((w & !1, h & !1))
}

fn query_map(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            let v = v.replace('+', " ");
            map.insert(k.to_string(), percent_decode(&v));
        }
    }
    map
}

/// Minimal percent-decoding for the query values the page sends.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn read_request(stream: &mut TcpStream) -> Result<(String, String), String> {
    let mut line = String::new();
    {
        let mut r = BufReader::new(&*stream);
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        let mut head = String::new();
        loop {
            head.clear();
            if r.read_line(&mut head).map_err(|e| e.to_string())? == 0
                || head == "\r\n"
                || head == "\n"
            {
                break;
            }
        }
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    Ok((method, target))
}

fn cache_dir() -> PathBuf {
    home().join(".cache").join("er0s-editor")
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

fn renders_dir() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| home())
        .join("renders")
}

fn still_dir(film: &str, size: (u32, u32), args: &[String]) -> PathBuf {
    cache_dir()
        .join(sanitize(film))
        .join(hash_key(size, args, None))
}

fn hash_key(size: (u32, u32), args: &[String], range: Option<(u32, u32)>) -> String {
    let mut h = DefaultHasher::new();
    size.hash(&mut h);
    args.hash(&mut h);
    range.hash(&mut h);
    format!("{:08x}", h.finish() as u32)
}

fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').chars().take(64).collect::<String>()
}

fn tail(text: &str, n: usize) -> String {
    if text.len() <= n {
        return text.to_string();
    }
    let mut cut = text.len() - n;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    text[cut..].to_string()
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn respond(stream: &mut TcpStream, code: &str, mime: &str, body: &[u8]) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        Editor::new("starter", (270, 480), vec![]).unwrap()
    }

    #[test]
    fn frame_of_reads_seconds_or_the_frame_number() {
        let e = editor();
        let cur = e.current();
        let fps = cur.fps;
        let last = cur.frames - 1;
        drop(cur);
        assert_eq!(e.frame_of("t=1.0", &e.current()), fps);
        assert_eq!(e.frame_of("f=41", &e.current()), 41.min(last));
        assert_eq!(e.frame_of("t=99", &e.current()), last);
        assert_eq!(e.frame_of("", &e.current()), 0);
    }

    #[test]
    fn shots_json_is_valid_json() {
        let text = editor().shots_json();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let cur = editor().current().frames;
        assert_eq!(v["frames"], cur as u64);
        assert!(v["shots"].as_array().unwrap().len() >= 2);
    }

    #[test]
    fn state_reports_the_cli_look() {
        let e = Editor::new(
            "spacetime-benchmark",
            (270, 480),
            vec!["--style".into(), "cosmic".into(), "--ss".into(), "2".into()],
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&e.state_json()).unwrap();
        assert_eq!(v["look"]["style"], "cosmic");
        assert_eq!(v["look"]["ss"], 2 as u64);
        assert_eq!(v["size"][0], 270);
    }

    #[test]
    fn look_args_override_cli_flags_once() {
        let e = Editor::new(
            "spacetime-benchmark",
            (270, 480),
            vec!["--style".into(), "cosmic".into(), "--ss".into(), "2".into()],
        )
        .unwrap();
        let (_size, args) = e.look_args("ss=3&style=noir&bloom=0.4").unwrap();
        let ss = args.iter().filter(|a| *a == "--ss").count();
        assert_eq!(ss, 1);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--ss" && w[1] == "3"));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "--style" && w[1] == "noir"));
        assert!(!args
            .windows(2)
            .any(|w| w[0] == "--style" && w[1] == "cosmic"));
    }

    #[test]
    fn escaping_keeps_quotes_inside_strings() {
        let v: serde_json::Value = serde_json::from_str("{\"film\":\"a\\\"b\"}").unwrap();
        assert_eq!(v["film"], "a\"b");
    }

    #[test]
    fn sanitize_keeps_names_on_disk_safe() {
        assert_eq!(sanitize("Spacetime Benchmark!!"), "spacetime-benchmark");
        assert_eq!(sanitize("../../etc"), "etc");
    }
}
