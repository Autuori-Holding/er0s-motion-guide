//! Local preview editor: one std-only HTTP server that renders a still for any
//! moment of a film or Project IR file and serves `assets/editor.html`.
//!
//! `er0s-motion-guide edit <film>` or `edit --project file.json` prints a URL.
//! The page has transactional undo/redo, project switching and persistent edits
//! beside the project (`.er0s-edits/<stem>/`) or in the local cache for built-in
//! films.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path as StdPath, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

const PAGE: &str = include_str!("../assets/editor.html");
const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Film(String),
    Project(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Editor {
    pub film: String,
    pub fps: u32,
    pub frames: u32,
    pub shots: Vec<(String, u32, u32)>,
    pub size: (u32, u32),
    /// Flags forwarded to the child render (`--style cosmic`, `--ss 2`, ...).
    pub extra: Vec<String>,
    pub source: Source,
}

/// `edit <film> | --project <file> [--port N] [--size WxH] [-- <render flags>]`
pub fn command(args: &[String]) -> Result<(), String> {
    let (mut film, mut project, mut port, mut size) =
        (None::<String>, None::<String>, 7787u16, (270u32, 480u32));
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
            "--project" => {
                project = Some(it.next().ok_or("--project needs a path")?.to_string());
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
    if film.is_some() && project.is_some() {
        return Err("edit takes a film name or --project, not both".into());
    }
    let editor = if let Some(path) = project {
        Editor::from_project(&path, size, extra)?
    } else {
        let film = film.ok_or(
            "edit needs a film name or --project <file>: er0s-motion-guide edit <film> | edit --project file.json",
        )?;
        Editor::from_film(&film, size, extra)?
    };
    println!(
        "editor: http://127.0.0.1:{port}/  ({} fotogrammi, {} fps, {})",
        editor.frames,
        editor.fps,
        if matches!(editor.source, Source::Project(_)) {
            "progetto esterno"
        } else {
            "film compilato"
        }
    );
    editor.serve(port)
}

impl Editor {
    pub fn from_film(name: &str, size: (u32, u32), extra: Vec<String>) -> Result<Editor, String> {
        let found = crate::films::all()
            .into_iter()
            .find(|(n, _)| *n == name)
            .ok_or(format!("Unknown film '{name}'. Use --list"))?;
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
        Ok(Editor {
            film: name.to_string(),
            fps: found.1.fps,
            frames: found.1.total(),
            shots,
            size,
            extra,
            source: Source::Film(name.to_string()),
        })
    }

    pub fn from_project(
        path: &str,
        size: (u32, u32),
        extra: Vec<String>,
    ) -> Result<Editor, String> {
        let path = StdPath::new(path);
        let canon = path
            .canonicalize()
            .map_err(|e| format!("project {}: {e}", path.display()))?;
        let text = std::fs::read_to_string(&canon)
            .map_err(|e| format!("project {}: {e}", canon.display()))?;
        let doc = crate::project::ProjectDocument::from_json(&text)?;
        let film = crate::slug_title(&doc.title);
        let fps = doc.fps.max(1);
        let frames = ((doc.duration_s * fps as f64).round() as u32).max(1);
        let mut shots = Vec::with_capacity(doc.shots.len());
        let mut so_far = 0u32;
        for (i, sh) in doc.shots.iter().enumerate() {
            let start = (sh.start_s * fps as f64).round().max(0.0) as u32;
            let end = (sh.end_s * fps as f64).round().max(0.0) as u32;
            let mut len = end.saturating_sub(start).max(1);
            if i + 1 == doc.shots.len() {
                len = frames.saturating_sub(so_far).max(1);
            }
            shots.push((sh.name.clone(), so_far, len));
            so_far += len;
        }
        Ok(Editor {
            film,
            fps,
            frames,
            shots,
            size,
            extra,
            source: Source::Project(canon),
        })
    }

    pub fn source_label(&self) -> String {
        match &self.source {
            Source::Film(n) => n.clone(),
            Source::Project(p) => p.display().to_string(),
        }
    }

    /// Fresh, full-length edit for the film/project as loaded.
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

    /// Built-in films keep edits in cache; external Project IR files keep them
    /// beside the project in `.er0s-edits/<stem>/` with numbered snapshots.
    fn persist_dir(&self) -> PathBuf {
        match &self.source {
            Source::Project(path) => {
                let parent = path.parent().unwrap_or(StdPath::new("."));
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.film.clone());
                parent.join(".er0s-edits").join(stem)
            }
            Source::Film(name) => cache_dir().join(name),
        }
    }

    fn edit_persist_path(&self) -> PathBuf {
        self.persist_dir().join("edit.json")
    }

    fn versions_dir(&self) -> PathBuf {
        self.persist_dir().join("versions")
    }

    pub fn serve(&self, port: u16) -> Result<(), String> {
        let listener =
            TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
        let render = Mutex::new(());
        let state = Mutex::new(EditorState::load(self.clone()));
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
        state: &Mutex<EditorState>,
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
                let st = state.lock().unwrap();
                let body = st.editor.shots_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/edit.json") => {
                let st = state.lock().unwrap();
                respond(
                    stream,
                    "200 OK",
                    "application/json",
                    st.edit.to_json().as_bytes(),
                )
            }
            ("GET", "/history.json") => {
                let st = state.lock().unwrap();
                let body = st.history_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/versions.json") => {
                let st = state.lock().unwrap();
                let body = st.versions_json();
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("GET", "/projects.json") => {
                let current = {
                    let st = state.lock().unwrap();
                    match &st.editor.source {
                        Source::Project(p) => Some(p.clone()),
                        Source::Film(_) => None,
                    }
                };
                let body = projects_json(current.as_deref());
                respond(stream, "200 OK", "application/json", body.as_bytes())
            }
            ("POST", "/open.json") => {
                let text = String::from_utf8_lossy(&body).to_string();
                let req: serde_json::Value = match serde_json::from_str(&text) {
                    Ok(v) => v,
                    Err(e) => {
                        return respond(
                            stream,
                            "400 Bad Request",
                            "text/plain",
                            format!("open JSON: {e}").as_bytes(),
                        );
                    }
                };
                let raw = req.get("project").and_then(|v| v.as_str()).unwrap_or("");
                let (editor, next) = match open_project_editor(raw, self.size, self.extra.clone()) {
                    Ok(v) => v,
                    Err(e) => {
                        return respond(stream, "400 Bad Request", "text/plain", e.as_bytes());
                    }
                };
                let reply = {
                    let mut st = state.lock().unwrap();
                    *st = next;
                    format!(
                        "{{\"ok\":true,\"film\":\"{}\",\"project\":\"{}\"}}",
                        escape(&editor.film),
                        escape(&editor.source_label())
                    )
                };
                respond(stream, "200 OK", "application/json", reply.as_bytes())
            }
            ("POST", "/edit.json") => {
                let text =
                    String::from_utf8(body).map_err(|_| "edit body is not UTF-8".to_string());
                let parsed = text.and_then(|t| crate::edit::EditList::from_json(&t));
                match parsed {
                    Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
                    Ok(edit) => {
                        let mut st = state.lock().unwrap();
                        match st.accept(edit) {
                            Err(e) => {
                                respond(stream, "400 Bad Request", "text/plain", e.as_bytes())
                            }
                            Ok(()) => {
                                let reply = st.reply_json();
                                respond(stream, "200 OK", "application/json", reply.as_bytes())
                            }
                        }
                    }
                }
            }
            ("POST", "/undo") => {
                let mut st = state.lock().unwrap();
                match st.undo() {
                    Err(e) => respond(stream, "409 Conflict", "text/plain", e.as_bytes()),
                    Ok(()) => {
                        let reply = st.reply_json();
                        respond(stream, "200 OK", "application/json", reply.as_bytes())
                    }
                }
            }
            ("POST", "/redo") => {
                let mut st = state.lock().unwrap();
                match st.redo() {
                    Err(e) => respond(stream, "409 Conflict", "text/plain", e.as_bytes()),
                    Ok(()) => {
                        let reply = st.reply_json();
                        respond(stream, "200 OK", "application/json", reply.as_bytes())
                    }
                }
            }
            ("GET", "/frame.png") => {
                let (editor, edit) = {
                    let st = state.lock().unwrap();
                    (st.editor.clone(), st.edit.clone())
                };
                let frame = editor.frame_of(&query);
                let _guard = render.lock().unwrap();
                match editor.still(frame, &edit) {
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
        let kind = match self.source {
            Source::Film(_) => "film",
            Source::Project(_) => "project",
        };
        format!(
            "{{\"film\":\"{}\",\"source\":\"{}\",\"path\":\"{}\",\"persist\":\"{}\",\"fps\":{},\"frames\":{},\"duration\":{:.3},\"shots\":[{}]}}",
            escape(&self.film),
            kind,
            escape(&self.source_label()),
            escape(&self.edit_persist_path().to_string_lossy()),
            self.fps,
            self.frames,
            self.frames as f64 / self.fps.max(1) as f64,
            shots.join(",")
        )
    }

    /// PNG of one frame of the edited timeline, cached by edit hash.
    fn still(&self, frame: u32, edit: &crate::edit::EditList) -> Result<Vec<u8>, String> {
        let key = format!("{:016x}", crate::edit::fnv(&edit.to_json()));
        let base = match &self.source {
            Source::Film(_) => cache_dir().join(&self.film),
            Source::Project(_) => self.persist_dir(),
        };
        let cache = base.join("frames").join(&key);
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let edit_path = self.edit_persist_path();
        if let Some(dir) = edit_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = edit.to_json();
        if std::fs::read_to_string(&edit_path)
            .map(|old| old != text)
            .unwrap_or(true)
        {
            std::fs::write(&edit_path, &text).map_err(|e| e.to_string())?;
        }
        let png = cache.join(format!("{frame:06}.png"));
        if let Ok(bytes) = std::fs::read(&png) {
            return Ok(bytes);
        }
        let mp4 = cache.join(format!("{frame:06}.mp4"));
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let size = format!("{}x{}", self.size.0, self.size.1);
        let mut cmd = Command::new(exe);
        match &self.source {
            Source::Film(name) => {
                cmd.arg(name);
            }
            Source::Project(path) => {
                cmd.arg("--project").arg(path);
            }
        }
        cmd.args([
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
        .args(&self.extra);
        let out = cmd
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

struct EditorState {
    editor: Editor,
    edit: crate::edit::EditList,
    undo: Vec<crate::edit::EditList>,
    redo: Vec<crate::edit::EditList>,
    versions: u32,
}

impl EditorState {
    fn load(editor: Editor) -> EditorState {
        let initial = std::fs::read_to_string(editor.edit_persist_path())
            .ok()
            .and_then(|t| crate::edit::EditList::from_json(&t).ok())
            .filter(|e| e.film == editor.film && editor.edit_valid(e).is_ok())
            .unwrap_or_else(|| editor.default_edit());
        let versions = count_versions(&editor.versions_dir());
        EditorState {
            editor,
            edit: initial,
            undo: Vec::new(),
            redo: Vec::new(),
            versions,
        }
    }

    fn accept(&mut self, edit: crate::edit::EditList) -> Result<(), String> {
        self.editor.edit_valid(&edit)?;
        if edit == self.edit {
            return Ok(());
        }
        self.undo.push(self.edit.clone());
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.edit = edit;
        self.persist_all();
        Ok(())
    }

    fn undo(&mut self) -> Result<(), String> {
        let prev = self.undo.pop().ok_or("niente da annullare")?;
        self.redo.push(self.edit.clone());
        if self.redo.len() > MAX_HISTORY {
            self.redo.remove(0);
        }
        self.edit = prev;
        self.persist_current();
        Ok(())
    }

    fn redo(&mut self) -> Result<(), String> {
        let next = self.redo.pop().ok_or("niente da ripristinare")?;
        self.undo.push(self.edit.clone());
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
        self.edit = next;
        self.persist_current();
        Ok(())
    }

    fn persist_current(&self) {
        let path = self.editor.edit_persist_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.edit.to_json());
    }

    fn persist_all(&mut self) {
        self.persist_current();
        let dir = self.editor.versions_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            self.versions = count_versions(&dir) + 1;
            if self.versions > 200 {
                self.versions = 200;
            }
            let _ = std::fs::write(
                dir.join(format!("{:04}.json", self.versions)),
                self.edit.to_json(),
            );
        }
    }

    fn history_json(&self) -> String {
        serde_json::json!({
            "can_undo": !self.undo.is_empty(),
            "can_redo": !self.redo.is_empty(),
            "undo": self.undo.len(),
            "redo": self.redo.len(),
            "versions": self.versions,
            "persist": self.editor.edit_persist_path().to_string_lossy(),
        })
        .to_string()
    }

    fn versions_json(&self) -> String {
        let dir = self.editor.versions_dir();
        let mut rows = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".json") {
                    rows.push(name);
                }
            }
        }
        rows.sort();
        serde_json::json!({
            "schema": "er0s.editor.versions.v1",
            "versions": rows,
            "persist": self.editor.edit_persist_path().to_string_lossy(),
        })
        .to_string()
    }

    fn reply_json(&self) -> String {
        let frames = self.editor.edit_frames(&self.edit);
        serde_json::json!({
            "ok": true,
            "film": self.editor.film,
            "fps": self.editor.fps,
            "frames": frames,
            "duration": frames as f64 / self.editor.fps.max(1) as f64,
            "edit": self.edit,
            "can_undo": !self.undo.is_empty(),
            "can_redo": !self.redo.is_empty(),
            "undo": self.undo.len(),
            "redo": self.redo.len(),
            "versions": self.versions,
        })
        .to_string()
    }
}

fn count_versions(dir: &StdPath) -> u32 {
    let mut n = 0u32;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(stem) = name.strip_suffix(".json") {
                if let Ok(v) = stem.parse::<u32>() {
                    n = n.max(v);
                }
            }
        }
    }
    n
}

/// Resolve a project path inside the workspace root (no `..`, no symlink escape).
fn resolve_project_path(root: &StdPath, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err("project path must not be empty".into());
    }
    let rel = StdPath::new(raw);
    if rel
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("project path '{raw}' escapes the workspace"));
    }
    let joined = if rel.is_absolute() {
        rel.to_path_buf()
    } else {
        root.join(rel)
    };
    let canon = joined
        .canonicalize()
        .map_err(|e| format!("project '{raw}': {e}"))?;
    if !canon.starts_with(root)
        && !canon.starts_with(root.canonicalize().unwrap_or_else(|_| root.to_path_buf()))
    {
        return Err(format!("project path '{raw}' escapes the workspace"));
    }
    if !canon.is_file() {
        return Err(format!("project '{raw}' is not a file"));
    }
    Ok(canon)
}

fn open_project_editor(
    raw: &str,
    size: (u32, u32),
    extra: Vec<String>,
) -> Result<(Editor, EditorState), String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let path = resolve_project_path(&root, raw)?;
    let editor = Editor::from_project(&path.to_string_lossy(), size, extra)?;
    let state = EditorState::load(editor.clone());
    Ok((editor, state))
}

fn projects_json(current: Option<&StdPath>) -> String {
    let cwd = std::env::current_dir()
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let mut seen: Vec<PathBuf> = Vec::new();
    for dir in ["examples", "projects"] {
        let base = cwd.join(dir);
        let Ok(rd) = std::fs::read_dir(&base) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("json") {
                if let Ok(c) = p.canonicalize() {
                    if !seen.contains(&c) {
                        seen.push(c);
                    }
                }
            }
        }
    }
    if let Some(c) = current {
        if let Ok(c) = c.canonicalize() {
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
    }
    seen.sort();
    let mut projects = Vec::new();
    for path in seen {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(doc) = crate::project::ProjectDocument::from_json(&text) else {
            continue;
        };
        let rel = path
            .strip_prefix(&cwd)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        projects.push(serde_json::json!({
            "id": rel,
            "path": rel,
            "title": doc.title,
            "fps": doc.fps,
            "duration_s": doc.duration_s,
            "shots": doc.shots.len(),
            "current": current.is_some_and(|c| path == c),
        }));
    }
    serde_json::json!({
        "schema": "er0s.editor.projects.v1",
        "projects": projects,
    })
    .to_string()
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
    use crate::edit::{EditList, EditShot};

    fn editor() -> Editor {
        Editor {
            film: "demo".into(),
            fps: 30,
            frames: 90,
            shots: vec![("Aperta".into(), 0, 30), ("Primo piano".into(), 30, 60)],
            size: (270, 480),
            extra: vec![],
            source: Source::Film("demo".into()),
        }
    }

    fn temp_project(name: &str) -> Editor {
        let dir =
            std::env::temp_dir().join(format!("er0s-editor-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progetto.json");
        let doc = crate::project::ProjectDocument::cafe_sketch();
        std::fs::write(&path, doc.to_json()).unwrap();
        Editor::from_project(&path.to_string_lossy(), (180, 320), vec![]).unwrap()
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
        assert_eq!(v["source"], "film");
    }

    #[test]
    fn escaping_keeps_quotes_inside_strings() {
        let mut e = editor();
        e.film = "a\"b".into();
        let v: serde_json::Value = serde_json::from_str(&e.shots_json()).unwrap();
        assert_eq!(v["film"], "a\"b");
    }

    #[test]
    fn external_project_loads_and_persists_beside_it() {
        let e = temp_project("load");
        assert_eq!(e.film, "una_mattina_al_bar");
        assert_eq!(e.fps, 30);
        assert_eq!(e.frames, 600);
        assert_eq!(e.shots.len(), 4);
        let source = match &e.source {
            Source::Project(p) => p.clone(),
            _ => panic!("expected project source"),
        };
        let dir = source
            .parent()
            .unwrap()
            .join(".er0s-edits")
            .join("progetto");
        assert_eq!(e.edit_persist_path(), dir.join("edit.json"));
        assert!(!e.edit_persist_path().starts_with(cache_dir()));
    }

    #[test]
    fn undo_redo_are_transactional_and_snapshot_versions() {
        let e = temp_project("undo");
        let mut st = EditorState::load(e.clone());
        assert!(!st.history_json().contains("\"can_undo\":true"));
        let mut edited = st.edit.clone();
        edited.shots[0].out_frame = 100;
        edited.shots[1].name = "modificata".into();
        st.accept(edited.clone()).unwrap();
        assert_eq!(st.edit.shots[0].out_frame, 100);
        assert!(st.undo().is_ok());
        assert_ne!(st.edit.shots[0].out_frame, 100);
        assert!(st.redo().is_ok());
        assert_eq!(st.edit.shots[0].out_frame, 100);
        assert_eq!(st.edit.shots[1].name, "modificata");
        assert!(st.versions >= 1);
        assert!(
            e.versions_dir()
                .join(format!("{:04}.json", st.versions))
                .is_file()
        );
        let reloaded = EditorState::load(e);
        assert_eq!(reloaded.edit.shots[0].out_frame, 100);
        // reset to defaults for cleanup safety
        let dir = match &st.editor.source {
            Source::Project(p) => p.parent().unwrap().to_path_buf(),
            _ => PathBuf::new(),
        };
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn accept_rejects_out_of_range_edits() {
        let e = temp_project("invalid");
        let mut st = EditorState::load(e);
        let mut bad = st.edit.clone();
        bad.shots[0].source = 99;
        assert!(st.accept(bad).is_err());
        let dir = match &st.editor.source {
            Source::Project(p) => p.parent().unwrap().to_path_buf(),
            _ => PathBuf::new(),
        };
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_paths_are_confined_to_the_workspace() {
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert!(resolve_project_path(&root, "examples/cafe.json").is_ok());
        assert!(resolve_project_path(&root, "/etc/passwd").is_err());
        assert!(resolve_project_path(&root, "../escape.json").is_err());
        assert!(resolve_project_path(&root, "").is_err());
    }

    #[test]
    fn projects_json_lists_example_project() {
        let text = projects_json(None);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let rows = v["projects"].as_array().unwrap();
        assert!(
            rows.iter().any(|r| r["path"] == "examples/cafe.json"),
            "{text}"
        );
    }

    #[test]
    fn identity_edit_roundtrips_through_editor_state() {
        let dir =
            std::env::temp_dir().join(format!("er0s-editor-test-{}-roundtrip", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.json");
        std::fs::write(
            &path,
            crate::project::ProjectDocument::cafe_sketch().to_json(),
        )
        .unwrap();
        let e = Editor::from_project(&path.to_string_lossy(), (64, 64), vec![]).unwrap();
        let mut st = EditorState::load(e);
        let before = st.edit.clone();
        st.accept(before.clone()).unwrap();
        assert!(st.undo.is_empty());
        let mut changed: EditList = before;
        changed.shots = vec![EditShot {
            name: "solo".into(),
            source: 0,
            in_frame: 0,
            out_frame: 150,
        }];
        st.accept(changed).unwrap();
        assert_eq!(st.undo.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
