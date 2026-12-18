//! Local preview editor: one std-only HTTP server that renders a still for any
//! moment of a film and serves the page in `assets/editor.html`.
//!
//! `er0s-motion-guide edit <film>` prints a URL. The page scrubs the timeline,
//! jumps between shots and plays a preview; every frame is a real render of the
//! same code that writes the film, so what you see is what ships.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

const PAGE: &str = include_str!("../assets/editor.html");

pub struct Editor {
    pub film: String,
    pub fps: u32,
    pub frames: u32,
    pub shots: Vec<(String, u32, u32)>,
    pub size: (u32, u32),
    /// Flags forwarded to the child render (`--style cosmic`, `--ss 2`, ...).
    pub extra: Vec<String>,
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
                let (w, h) = v.split_once('x').ok_or("--size must look like 270x480")?;
                size = (
                    w.parse().map_err(|_| "Bad --size")?,
                    h.parse().map_err(|_| "Bad --size")?,
                );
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
    let found = crate::films::all()
        .into_iter()
        .find(|(n, _)| *n == film)
        .ok_or(format!("Unknown film '{film}'. Use --list"))?;
    let mut start = 0u32;
    let shots = found
        .1
        .shots
        .iter()
        .map(|s| {
            let shot = (s.name.to_string(), start, s.length);
            start += s.length;
            shot
        })
        .collect();
    let editor = Editor {
        film,
        fps: found.1.fps,
        frames: found.1.total(),
        shots,
        size,
        extra,
    };
    println!(
        "editor: http://127.0.0.1:{port}/  ({} fotogrammi, {} fps)",
        editor.frames, editor.fps
    );
    editor.serve(port)
}

impl Editor {
    /// Fresh, full-length edit for the film as loaded.
    pub fn default_edit(&self) -> crate::edit::EditList {
        crate::edit::EditList {
            version: crate::edit::EDIT_VERSION,
            film: self.film.clone(),
            shots: self
                .shots
                .iter()
                .enumerate()
                .map(|(i, (name, _, length))| crate::edit::EditShot {
                    name: name.clone(),
                    source: i,
                    in_frame: 0,
                    out_frame: *length,
                })
                .collect(),
            subtitles: Vec::new(),
            audio: Vec::new(),
        }
    }

    fn edit_valid(&self, edit: &crate::edit::EditList) -> Result<(), String> {
        edit.validate_shape()?;
        for e in &edit.shots {
            let Some((_, _, len)) = self.shots.get(e.source) else {
                return Err(format!(
                    "shot '{}' uses unknown source {}",
                    e.name, e.source
                ));
            };
            if e.in_frame >= e.out_frame || e.out_frame > *len {
                return Err(format!(
                    "shot '{}' range {}..{} outside source {} (0..{})",
                    e.name, e.in_frame, e.out_frame, e.source, len
                ));
            }
        }
        Ok(())
    }

    fn edit_frames(&self, edit: &crate::edit::EditList) -> u32 {
        edit.shots
            .iter()
            .map(|s| s.out_frame.saturating_sub(s.in_frame))
            .sum()
    }

    fn edit_persist_path(&self) -> PathBuf {
        cache_dir().join(&self.film).join("edit.json")
    }

    pub fn serve(&self, port: u16) -> Result<(), String> {
        let listener =
            TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
        let initial = std::fs::read_to_string(self.edit_persist_path())
            .ok()
            .and_then(|t| crate::edit::EditList::from_json(&t).ok())
            .filter(|e| e.film == self.film && self.edit_valid(e).is_ok())
            .unwrap_or_else(|| self.default_edit());
        let render = Mutex::new(());
        let state = Mutex::new(initial);
        for stream in listener.incoming() {
            match stream {
                Ok(mut s) => {
                    if let Err(e) = self.handle(&mut s, &render, &state) {
                        let _ = respond(
                            &mut s,
                            "500 Internal Server Error",
                            "text/plain",
                            e.as_bytes(),
                        );
                    }
                }
                Err(e) => eprintln!("editor: {e}"),
            }
        }
        Ok(())
    }

    fn handle(
        &self,
        stream: &mut TcpStream,
        render: &Mutex<()>,
        state: &Mutex<crate::edit::EditList>,
    ) -> Result<(), String> {
        let mut line = String::new();
        let mut body = Vec::new();
        {
            let mut r = BufReader::new(&*stream);
            r.read_line(&mut line).map_err(|e| e.to_string())?;
            let mut head = String::new();
            let mut content_length = 0usize;
            loop {
                head.clear();
                if r.read_line(&mut head).map_err(|e| e.to_string())? == 0
                    || head == "\r\n"
                    || head == "\n"
                {
                    break;
                }
                if let Some((k, v)) = head.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        content_length = v.trim().parse().unwrap_or(0).min(4 * 1024 * 1024);
                    }
                }
            }
            if content_length > 0 {
                body.resize(content_length, 0);
                std::io::Read::read_exact(&mut r, &mut body).map_err(|e| e.to_string())?;
            }
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("GET").to_string();
        let target = parts.next().unwrap_or("/").to_string();
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (target.clone(), String::new()),
        };
        match (method.as_str(), path.as_str()) {
            ("GET", "/" | "/index.html") => respond(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                PAGE.as_bytes(),
            ),
            ("GET", "/shots.json") => {
                let body = self.shots_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/edit.json") => {
                let edit = state.lock().unwrap().clone();
                respond(
                    stream,
                    "200 OK",
                    "application/json",
                    edit.to_json().as_bytes(),
                )
            }
            ("POST", "/edit.json") => {
                let text =
                    String::from_utf8(body).map_err(|_| "edit body is not UTF-8".to_string());
                let parsed = text.and_then(|t| crate::edit::EditList::from_json(&t));
                match parsed {
                    Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
                    Ok(edit) => match self.edit_valid(&edit) {
                        Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
                        Ok(()) => {
                            let frames = self.edit_frames(&edit);
                            let persist = self.edit_persist_path();
                            if let Some(dir) = persist.parent() {
                                let _ = std::fs::create_dir_all(dir);
                            }
                            let _ = std::fs::write(&persist, edit.to_json());
                            *state.lock().unwrap() = edit.clone();
                            let reply = format!(
                                "{{\"ok\":true,\"film\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.3},\"edit\":{}}}",
                                escape(&self.film),
                                self.fps,
                                frames,
                                frames as f64 / self.fps.max(1) as f64,
                                edit.to_json()
                            );
                            respond(stream, "200 OK", "application/json", reply.as_bytes())
                        }
                    },
                }
            }
            ("GET", "/frame.png") => {
                let frame = self.frame_of(&query);
                let _guard = render.lock().unwrap();
                let edit = state.lock().unwrap().clone();
                match self.still(frame, &edit) {
                    Ok(png) => respond(stream, "200 OK", "image/png", &png),
                    Err(e) => respond(
                        stream,
                        "500 Internal Server Error",
                        "text/plain",
                        e.as_bytes(),
                    ),
                }
            }
            ("GET", "/favicon.ico") => respond(stream, "204 No Content", "image/x-icon", b""),
            _ => respond(stream, "404 Not Found", "text/plain", b"not found"),
        }
    }

    fn frame_of(&self, query: &str) -> u32 {
        let mut t = 0.0;
        let mut f = None;
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("t", v)) => t = v.parse().unwrap_or(0.0),
                Some(("f", v)) => f = v.parse().ok(),
                _ => {}
            }
        }
        let frame = f.unwrap_or_else(|| (t * self.fps as f64).round() as u32);
        frame.min(self.frames.saturating_sub(1))
    }

    fn shots_json(&self) -> String {
        let shots: Vec<String> = self
            .shots
            .iter()
            .map(|(name, start, length)| {
                format!(
                    "{{\"name\":\"{}\",\"start\":{},\"length\":{}}}",
                    escape(name),
                    start,
                    length
                )
            })
            .collect();
        format!(
            "{{\"film\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.3},\"shots\":[{}]}}",
            escape(&self.film),
            self.fps,
            self.frames,
            self.frames as f64 / self.fps.max(1) as f64,
            shots.join(",")
        )
    }

    /// PNG of one frame of the edited timeline, cached under
    /// `~/.cache/er0s-editor/<film>/<edit-hash>/`.
    fn still(&self, frame: u32, edit: &crate::edit::EditList) -> Result<Vec<u8>, String> {
        let key = format!("{:016x}", crate::edit::fnv(&edit.to_json()));
        let dir = cache_dir().join(&self.film);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let edit_path = dir.join("edit.json");
        let text = edit.to_json();
        let needs_write = std::fs::read_to_string(&edit_path)
            .map(|old| old != text)
            .unwrap_or(true);
        if needs_write {
            std::fs::write(&edit_path, &text).map_err(|e| e.to_string())?;
        }
        let cache = dir.join(&key);
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let png = cache.join(format!("{frame:06}.png"));
        if let Ok(bytes) = std::fs::read(&png) {
            return Ok(bytes);
        }
        let mp4 = cache.join(format!("{frame:06}.mp4"));
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let size = format!("{}x{}", self.size.0, self.size.1);
        let out = Command::new(exe)
            .arg(&self.film)
            .args([
                "--start",
                &frame.to_string(),
                "--frames",
                "1",
                "--size",
                &size,
            ])
            .args(["--out", &mp4.to_string_lossy()])
            .arg("--edit")
            .arg(&edit_path)
            .args(&self.extra)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("render: {e}"))?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(format!("render failed: {}", tail(&msg, 400)));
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
            return Err(format!("ffmpeg failed: {}", tail(&msg, 400)));
        }
        std::fs::read(&png).map_err(|e| e.to_string())
    }
}

fn cache_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cache").join("er0s-editor")
}

fn tail(text: &str, n: usize) -> String {
    if text.len() <= n {
        return text.to_string();
    }
    text[text.len() - n..].to_string()
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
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
        Editor {
            film: "demo".into(),
            fps: 30,
            frames: 90,
            shots: vec![("Aperta".into(), 0, 30), ("Primo piano".into(), 30, 60)],
            size: (270, 480),
            extra: vec![],
        }
    }

    #[test]
    fn frame_of_reads_seconds_or_the_frame_number() {
        let e = editor();
        assert_eq!(e.frame_of("t=1.0"), 30);
        assert_eq!(e.frame_of("f=41"), 41);
        assert_eq!(e.frame_of("t=99"), 89);
        assert_eq!(e.frame_of(""), 0);
    }

    #[test]
    fn shots_json_is_valid_json() {
        let text = editor().shots_json();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["frames"], 90);
        assert_eq!(v["shots"][1]["name"], "Primo piano");
        assert_eq!(v["shots"][1]["start"], 30);
    }

    #[test]
    fn escaping_keeps_quotes_inside_strings() {
        let mut e = editor();
        e.film = "a\"b".into();
        let v: serde_json::Value = serde_json::from_str(&e.shots_json()).unwrap();
        assert_eq!(v["film"], "a\"b");
    }
}
