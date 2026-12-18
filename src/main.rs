mod anim;
mod animation;
mod assets;
mod character;
mod cozy;
mod eyes;
mod face;
mod film;
mod films;
mod gltf;
#[cfg(feature = "gpu")]
mod gpu;
mod ir;
mod math;
mod media;
mod mesh;
mod motion3;
mod project;
mod projectrender;
mod render;
mod scene;
mod score;
mod shotqa;
mod skeleton;

use media::{EncoderOpts, FfmpegMedia, MediaBackend};

use std::io::Write;
use std::process::{Command, Stdio};
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
};

enum Backend {
    Cpu(Vec<render::Raster>),
    #[cfg(feature = "gpu")]
    Gpu(Box<gpu::Gpu>),
}

#[cfg(target_arch = "wasm32")]
static FRAME_BUF: std::sync::OnceLock<std::sync::Mutex<Vec<u8>>> = std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_film_count() -> u32 {
    films::all().len() as u32
}

/// Render one frame with the CPU rasteriser into a reusable buffer.
/// Returns a pointer to RGB24 pixels (width*height*3 bytes), valid until the
/// next call. Returns null on an empty registry, zero size, or a bad frame.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_render_frame(film: u32, frame: u32, width: u32, height: u32) -> *mut u8 {
    let all = films::all();
    if all.is_empty() || width == 0 || height == 0 {
        return std::ptr::null_mut();
    }
    let film = &all[(film as usize) % all.len()].1;
    let fmt = render::Format {
        w: width as usize,
        h: height as usize,
    };
    let Ok((cam, faces)) = render::sample(film, frame, 0, false, &fmt, render::MAX_TRIANGLES)
    else {
        return std::ptr::null_mut();
    };
    let mut raster = render::Raster::new();
    raster.frame(&cam, &faces);
    let mut buf = FRAME_BUF
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap();
    *buf = raster.rgb;
    buf.as_mut_ptr()
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_frame_bytes() -> u32 {
    FRAME_BUF
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .map(|b| b.len() as u32)
        .unwrap_or(0)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn have(tool: &str) -> bool {
    FfmpegMedia.tool_ok(tool)
}

/// Tint the areas that phone UIs cover: top bar, caption and buttons at the bottom, action rail on the right.
fn safe_overlay(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    let top = (h as f64 * 0.06) as usize;
    let bottom = (h as f64 * 0.87) as usize;
    let right_x = (w as f64 * 0.88) as usize;
    let right_y = (h as f64 * 0.45) as usize;
    for y in 0..h {
        for x in 0..w {
            if y < top || y >= bottom || (x >= right_x && y >= right_y) {
                let i = (y * w + x) * ch;
                let p = &mut buf[i..i + 3];
                p[0] = ((p[0] as u32 * 55 + 220 * 45) / 100) as u8;
                p[1] = ((p[1] as u32 * 55 + 40 * 45) / 100) as u8;
                p[2] = ((p[2] as u32 * 55 + 40 * 45) / 100) as u8;
            }
        }
    }
}

fn encoder_listed(enc: &str) -> bool {
    FfmpegMedia.encoder_listed(enc)
}

/// Returns (ffmpeg codec name, args before the input, args after the input).
fn encoder_plan(o: &EncoderOpts) -> Result<(&'static str, Vec<String>, Vec<String>), String> {
    let p = FfmpegMedia.encoder_plan(o)?;
    Ok((p.codec, p.pre_args, p.post_args))
}

const RESERVED: &[&str] = &[
    "mod", "self", "super", "crate", "type", "match", "move", "use", "fn", "loop", "for", "if",
    "else", "while", "as", "in", "let", "struct", "enum", "impl", "trait", "ref", "pub", "static",
    "const", "mut", "return", "true", "false", "where", "async", "await", "dyn", "box", "break",
    "continue", "extern", "unsafe",
];

/// Copy the starter into src/films/<name>.rs. build.rs registers it on the next build.
fn film_name_stem(name: &str) -> Result<String, String> {
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        return Err("Use a lowercase name: letters, digits, - or _, starting with a letter".into());
    }
    let stem = name.replace('-', "_");
    if RESERVED.contains(&stem.as_str()) {
        return Err(format!(
            "'{name}' is a reserved Rust word. Pick another name."
        ));
    }
    Ok(stem)
}

fn scaffold(name: &str) -> Result<(), String> {
    let stem = film_name_stem(name)?;
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --new from the project root (the folder with Cargo.toml)".into());
    }
    let file = dir.join(format!("{stem}.rs"));
    if file.exists() {
        return Err(format!("Film '{name}' already exists. Pick a new name."));
    }
    let tpl = include_str!("films/starter.rs");
    let body = tpl.split("#[cfg(test)]").next().unwrap_or(tpl);
    fs::write(&file, format!("// Film: {name}\n{body}")).map_err(|e| e.to_string())?;
    println!("Created {}", file.display());
    println!("Edit it, then run: cargo run --release -- {name} --info");
    Ok(())
}

/// Path of the `sculta` binary expected next to this executable in packaged releases.
fn sculta_beside(exe: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "sculta.exe"
    } else {
        "sculta"
    };
    match exe.parent() {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    }
}

/// `sculta` command: bundled binary next to this executable first, then PATH.
fn sculta_command() -> Command {
    if let Ok(exe) = env::current_exe() {
        let bundled = sculta_beside(&exe);
        if bundled.is_file() {
            return Command::new(bundled);
        }
    }
    Command::new("sculta")
}

const SCULTA_UNAVAILABLE: &str = "Neither `sculta` nor `npx` could run";

/// Run `sculta eval --strict --out <out> <script>`. Falls back to `npx -y sculta-3d`
/// only when no `sculta` binary can be started at all.
fn sculta_eval(script: &Path, out: &Path) -> Result<(), String> {
    let direct = sculta_command()
        .args(["eval", "--strict", "--out"])
        .arg(out)
        .arg(script)
        .status();
    let status = match direct {
        Ok(s) => s,
        Err(_) => Command::new("npx")
            .args(["-y", "sculta-3d", "eval", "--strict", "--out"])
            .arg(out)
            .arg(script)
            .status()
            .map_err(|e| format!("{SCULTA_UNAVAILABLE} ({e})."))?,
    };
    if !status.success() {
        return Err(format!("sculta failed on {}", script.display()));
    }
    Ok(())
}

fn format_ratio(ratio: f64) -> String {
    let s = format!("{ratio:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Append `<name> = <name> | decimate(ratio=...)` after a plain final part-name
/// expression (the form Sculta accepts). Returns None for any other last line.
fn append_decimate(script: &str, ratio: f64) -> Option<String> {
    let name = script.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    let first = name.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_')
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let mut out = script.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out += &format!(
        "{name} = {name} | decimate(ratio={})\n",
        format_ratio(ratio)
    );
    Some(out)
}

/// Evaluate one script, optionally through a decimated copy. Returns the OBJ
/// triangle count and whether decimation was actually applied.
fn eval_asset(script: &Path, out: &Path, ratio: Option<f64>) -> Result<(usize, bool), String> {
    let tmp;
    let mut applied = false;
    let source: &Path = match ratio {
        None => script,
        Some(r) => {
            let text = fs::read_to_string(script).map_err(|e| e.to_string())?;
            match append_decimate(&text, r) {
                Some(modified) => {
                    let stem = script
                        .file_stem()
                        .map_or_else(|| "asset".to_string(), |s| s.to_string_lossy().to_string());
                    let dir = script.parent().unwrap_or_else(|| Path::new("."));
                    tmp = dir.join(format!(".{stem}.decimate.sculta"));
                    fs::write(&tmp, modified).map_err(|e| e.to_string())?;
                    applied = true;
                    &tmp
                }
                None => {
                    eprintln!(
                        "Note: decimation skipped for {} (final expression is not a plain part name).",
                        script.display()
                    );
                    script
                }
            }
        }
    };
    let result = sculta_eval(source, out);
    if source != script {
        let _ = fs::remove_file(source);
    }
    result?;
    Ok((mesh::triangle_count(&out.to_string_lossy())?, applied))
}

/// Build one asset. Applies the budget's initial decimation ratio, counts the
/// triangles, then re-decimates (at most 3 more passes) until under the per-asset cap.
fn build_one_asset(
    script: &Path,
    out: &Path,
    budget: Option<render::Budget>,
) -> Result<(), String> {
    let cap = budget.map(|b| b.asset_cap());
    let mut ratio = budget.and_then(|b| b.initial_decimate());
    let (mut tris, mut applied) = eval_asset(script, out, ratio)?;
    if let Some(cap) = cap {
        let mut tries = 0;
        while tris > cap && tries < 3 && applied {
            let cur = ratio.unwrap_or(1.0);
            ratio = Some((cur * cap as f64 / tris as f64).clamp(0.001, 0.999));
            (tris, applied) = eval_asset(script, out, ratio)?;
            tries += 1;
        }
        if tris > cap {
            return Err(format!(
                "{}: {tris} triangles over the per-asset budget of {cap} after decimation.",
                out.display()
            ));
        }
    }
    let note = match ratio {
        Some(r) if applied => format!(" (decimate {})", format_ratio(r)),
        _ => String::new(),
    };
    println!("{}: {tris} triangles{note}", out.display());
    Ok(())
}

fn asset_is_stale(script: &Path, out: &Path) -> bool {
    match (
        fs::metadata(script).and_then(|m| m.modified()),
        fs::metadata(out).and_then(|m| m.modified()),
    ) {
        (Ok(s), Ok(o)) => s > o,
        _ => true,
    }
}

/// Build assets/*.sculta into assets/*.obj. With `force` every script is rebuilt
/// (the `--assets` flag); otherwise only missing or stale outputs are built, and a
/// missing assets folder is not an error (renders do not require props).
fn build_assets(force: bool, budget: Option<render::Budget>) -> Result<usize, String> {
    let dir = Path::new("assets");
    if !dir.is_dir() {
        if force {
            return Err("No assets/ folder here. Run from the project root.".into());
        }
        return Ok(0);
    }
    let mut scripts: Vec<PathBuf> = Vec::new();
    for e in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.extension().is_some_and(|x| x == "sculta") {
            scripts.push(p);
        }
    }
    scripts.sort();
    let mut n = 0usize;
    for script in &scripts {
        let out = script.with_extension("obj");
        if !force && !asset_is_stale(script, &out) {
            continue;
        }
        match build_one_asset(script, &out, budget) {
            Ok(()) => n += 1,
            Err(e) if e.starts_with(SCULTA_UNAVAILABLE) => {
                // No Sculta anywhere: keep renders working (missing props stay
                // magenta placeholders) instead of failing every frame build.
                eprintln!("Note: asset build skipped: {e}");
                break;
            }
            Err(e) => return Err(e),
        }
    }
    if force {
        println!("{n} asset(s) built");
    }
    Ok(n)
}

fn cpu_backend(count: u32) -> (Backend, String) {
    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
        .min(count as usize);
    (
        Backend::Cpu((0..workers).map(|_| render::Raster::new()).collect()),
        format!("CPU (Rust software rasteriser, {workers} workers)"),
    )
}

#[cfg(feature = "gpu")]
fn gpu_backend(
    backend: &str,
    shadow_map: bool,
    shadow_res: u32,
    w: usize,
    h: usize,
) -> Result<(Backend, String), String> {
    let backends = gpu::parse_backend(backend)?;
    // wgpu reports some device errors by panicking; turn them into a normal Err.
    let r = std::panic::catch_unwind(|| gpu::Gpu::new(backends, shadow_map, shadow_res, w, h));
    match r {
        Ok(Ok(g)) => {
            let name = g.adapter_name.clone();
            Ok((Backend::Gpu(Box::new(g)), name))
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("wgpu initialisation panicked".into()),
    }
}
/// Render a saved Project IR v2 document (`--project`, optional external
/// `--gltf` set piece) to an MP4 with the existing encoders.
#[allow(clippy::too_many_arguments)]
fn render_project(
    project: &str,
    gltf_path: Option<&str>,
    out: Option<&str>,
    start: Option<u32>,
    frames: Option<u32>,
    eo: &EncoderOpts,
    renderer_arg: &str,
    backend_arg: &str,
    audio: Option<&str>,
    vram_gb: Option<f64>,
) -> Result<(), String> {
    let mut film = projectrender::ProjectFilm::load(Path::new(project))?;
    if let Some(p) = gltf_path {
        let n = film.import_gltf(Path::new(p))?;
        eprintln!("glTF set: {n} triangles from {p}");
    }
    let film_ref = &film;
    let fmt = render::Format {
        w: film.doc.render.width as usize,
        h: film.doc.render.height as usize,
    };
    let total = film.total_frames();
    let first = start.unwrap_or(0);
    if first >= total {
        return Err(format!("--start {first} is outside the project ({total} frames)"));
    }
    let count = frames.unwrap_or(total - first);
    if count == 0 || first + count > total {
        return Err(format!(
            "--frames needs a count from 1 to {} at --start {first}",
            total - first
        ));
    }
    let renderer = if renderer_arg == "auto" {
        film.doc.render.renderer.clone()
    } else {
        renderer_arg.to_string()
    };
    let budget = render::Budget::resolve(
        vram_gb,
        probe_adapter_kind(backend_arg, renderer == "cpu"),
    );
    let (mut backend, adapter) = match renderer.as_str() {
        "cpu" => cpu_backend(count),
        #[cfg(feature = "gpu")]
        "gpu" => gpu_backend(backend_arg, false, 2048, fmt.w, fmt.h)?,
        #[cfg(not(feature = "gpu"))]
        "gpu" => {
            return Err("Project IR renderer 'gpu' needs a GPU-enabled build".into());
        }
        "auto" => {
            let adapter_kind = probe_adapter_kind(backend_arg, false);
            if adapter_kind == Some(render::GpuKind::Software) {
                eprintln!("Note: software adapter detected; using the CPU rasteriser.");
                cpu_backend(count)
            } else {
                match gpu_backend(backend_arg, false, 2048, fmt.w, fmt.h) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("GPU unavailable: {e}\nRetrying on the CPU.");
                        cpu_backend(count)
                    }
                }
            }
        }
        r => return Err(format!("Unknown renderer '{r}' in the project document")),
    };
    let kind = if matches!(backend, Backend::Cpu(_)) {
        "cpu"
    } else {
        "gpu"
    };
    eprintln!("Renderer: {kind} / {adapter}; encoder: {}", eo.encoder);
    let _ = budget;
    let slug = project_slug(&film.doc.title);
    let out = if let Some(p) = out {
        p.to_string()
    } else {
        format!("renders/projects/{slug}/{slug}.mp4")
    };
    if let Some(dir) = Path::new(&out).parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let (codec, pre, post) = encoder_plan(eo)?;
    let in_fmt = if kind == "gpu" { "rgba" } else { "rgb24" };
    let size_arg = format!("{}x{}", fmt.w, fmt.h);
    let t0 = std::time::Instant::now();
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"])
        .args(&pre)
        .args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            in_fmt,
            "-s",
            &size_arg,
            "-r",
        ])
        .arg(film.doc.fps.to_string())
        .args(["-i", "-"]);
    match audio {
        Some(a) => cmd.args(["-i", a]),
        None => cmd.arg("-an"),
    };
    cmd.args(&post);
    if audio.is_some() {
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-af",
            "apad",
            "-shortest",
        ]);
    }
    cmd.args(["-movflags", "+faststart"])
        .arg(&out)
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
            let mut sink = |d: &[u8]| pipe(&mut stdin, d);
            for frame in first..first + count {
                let (cam, faces) = film_ref.sample(frame, &fmt)?;
                g.render(&cam, &faces, &mut sink)?;
            }
            g.finish(&mut sink)?;
        }
        Backend::Cpu(rasters) => {
            let workers = rasters.len();
            let mut i = 0u32;
            while i < count {
                let n = workers.min((count - i) as usize);
                let results: Vec<Result<(), String>> = thread::scope(|sc| {
                    let handles: Vec<_> = rasters
                        .iter_mut()
                        .take(n)
                        .enumerate()
                        .map(|(k, r)| {
                            let frame_no = first + i + k as u32;
                            sc.spawn(move || -> Result<(), String> {
                                let (cam, faces) = film_ref.sample(frame_no, &fmt)?;
                                r.frame(&cam, &faces);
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
                for r in rasters.iter_mut().take(n) {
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
    let secs = t0.elapsed().as_secs_f64();
    let json = format!(
        "{{\n  \"project\": \"{}\",\n  \"frames\": {count},\n  \"fps\": {},\n  \"renderer\": \"{kind}\",\
         \n  \"adapter\": \"{}\",\n  \"encoder\": \"{codec}\",\n  \"size\": \"{size_arg}\",\
         \n  \"export_seconds\": {secs:.3}\n}}\n",
        film.doc.title.replace('"', "'"),
        film.doc.fps,
        adapter.replace('"', "'"),
    );
    let _ = fs::write(Path::new(&out).with_extension("json"), json);
    println!("{out}  ({count} frames, {secs:.2}s, {kind})");
    Ok(())
}

fn project_slug(title: &str) -> String {
    let mut out = String::new();
    for ch in title.chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "scene".to_string()
    } else {
        out
    }
}

#[cfg(not(feature = "gpu"))]
fn gpu_backend(
    _backend: &str,
    _shadow_map: bool,
    _shadow_res: u32,
    _w: usize,
    _h: usize,
) -> Result<(Backend, String), String> {
    Err("built without the `gpu` feature".into())
}

#[cfg(feature = "gpu")]
fn probe_backends() -> Vec<(&'static str, String)> {
    ["vulkan", "metal", "dx12", "gl"]
        .iter()
        .map(|b| {
            let r = std::panic::catch_unwind(|| gpu::parse_backend(b).and_then(gpu::probe));
            let text = match r {
                Ok(Ok(n)) => n,
                Ok(Err(e)) => format!("unavailable ({e})"),
                Err(_) => "unavailable (initialisation panicked)".to_string(),
            };
            (*b, text)
        })
        .collect()
}
#[cfg(not(feature = "gpu"))]
fn probe_backends() -> Vec<(&'static str, String)> {
    Vec::new()
}

#[cfg(feature = "gpu")]
fn probe_adapter_kind(backend: &str, skip: bool) -> Option<render::GpuKind> {
    if skip {
        return None;
    }
    // Same catch_unwind as gpu_backend: probing must never panic the CLI.
    let r = std::panic::catch_unwind(|| gpu::parse_backend(backend).and_then(gpu::probe_adapter));
    match r {
        Ok(Ok(p)) => Some(p.kind),
        _ => None,
    }
}
#[cfg(not(feature = "gpu"))]
fn probe_adapter_kind(_backend: &str, _skip: bool) -> Option<render::GpuKind> {
    None
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB88320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// Deterministic ZIP archive with stored (uncompressed) entries and a fixed
/// DOS date (2026-01-01), so identical inputs produce identical bytes.
fn stored_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    fn u16le(out: &mut Vec<u8>, v: u16) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    fn u32le(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    const DOS_DATE: u16 = 0x5C21; // 2026-01-01
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let size = data.len() as u32;
        u32le(&mut out, 0x0403_4B50);
        u16le(&mut out, 20);
        u16le(&mut out, 0);
        u16le(&mut out, 0); // method: stored
        u16le(&mut out, 0);
        u16le(&mut out, DOS_DATE);
        u32le(&mut out, crc);
        u32le(&mut out, size);
        u32le(&mut out, size);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        u32le(&mut central, 0x0201_4B50);
        u16le(&mut central, 20);
        u16le(&mut central, 20);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, DOS_DATE);
        u32le(&mut central, crc);
        u32le(&mut central, size);
        u32le(&mut central, size);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4B50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, entries.len() as u16);
    u16le(&mut out, entries.len() as u16);
    u32le(&mut out, central.len() as u32);
    u32le(&mut out, cd_offset);
    u16le(&mut out, 0);
    out
}

fn shot_starts(film: &film::Film) -> Vec<u32> {
    let mut starts = Vec::with_capacity(film.shots.len());
    let mut at = 0u32;
    for s in &film.shots {
        starts.push(at);
        at += s.length;
    }
    starts
}

/// Index of `frame` inside its shot segment (segments start at each shot's first frame).
fn segment_local_frame(frame: u32, starts: &[u32]) -> u32 {
    let mut start = 0u32;
    for &s in starts {
        if s <= frame && s >= start {
            start = s;
        }
    }
    frame - start
}

const MOSAIC_COLS: usize = 96;
const BLUR_COLS: usize = 32;
const BLUR_PLATE_WIDTH: usize = 320;
const BLUR_SIGMA_AT_BASE: f64 = 25.0;
const BLUR_BASE_WIDTH: f64 = 1280.0;

fn grid_rows(cols: usize, w: usize, h: usize) -> usize {
    (((cols * h) as f64 / w.max(1) as f64).round() as usize).max(1)
}

fn cell_averages(buf: &[u8], w: usize, h: usize, ch: usize, cols: usize, rows: usize) -> Vec<f32> {
    debug_assert!(buf.len() >= w * h * ch);
    let mut out = vec![0f32; cols * rows * 3];
    for r in 0..rows {
        let y0 = r * h / rows;
        let y1 = (((r + 1) * h) / rows).max(y0 + 1).min(h);
        for c in 0..cols {
            let x0 = c * w / cols;
            let x1 = (((c + 1) * w) / cols).max(x0 + 1).min(w);
            let mut sum = [0f64; 3];
            let mut n = 0f64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * ch;
                    for k in 0..3 {
                        sum[k] += buf[i + k] as f64;
                    }
                    n += 1.0;
                }
            }
            let o = (r * cols + c) * 3;
            for k in 0..3 {
                out[o + k] = (sum[k] / n.max(1.0)) as f32;
            }
        }
    }
    out
}

fn bilinear_up(src: &[f32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    let mut out = vec![0f32; dw * dh * 3];
    for y in 0..dh {
        let fy = (((y as f64 + 0.5) * sh as f64 / dh.max(1) as f64) - 0.5)
            .clamp(0.0, (sh.saturating_sub(1)) as f64);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh.saturating_sub(1));
        let ty = (fy - y0 as f64) as f32;
        for x in 0..dw {
            let fx = (((x as f64 + 0.5) * sw as f64 / dw.max(1) as f64) - 0.5)
                .clamp(0.0, (sw.saturating_sub(1)) as f64);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw.saturating_sub(1));
            let tx = (fx - x0 as f64) as f32;
            let (a, b, cc, d) = (
                (y0 * sw + x0) * 3,
                (y0 * sw + x1) * 3,
                (y1 * sw + x0) * 3,
                (y1 * sw + x1) * 3,
            );
            let o = (y * dw + x) * 3;
            for k in 0..3 {
                let top = src[a + k] + (src[b + k] - src[a + k]) * tx;
                let bot = src[cc + k] + (src[d + k] - src[cc + k]) * tx;
                out[o + k] = top + (bot - top) * ty;
            }
        }
    }
    out
}

fn box_blur_f32(src: &[f32], w: usize, h: usize, radius: i32) -> Vec<f32> {
    let mut tmp = vec![0f32; src.len()];
    let mut out = vec![0f32; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for dx in -radius..=radius {
                let xx = (x as i32 + dx).clamp(0, (w - 1) as i32) as usize;
                let i = (y * w + xx) * 3;
                for k in 0..3 {
                    acc[k] += src[i + k];
                }
                n += 1.0;
            }
            let o = (y * w + x) * 3;
            for k in 0..3 {
                tmp[o + k] = acc[k] / n;
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for dy in -radius..=radius {
                let yy = (y as i32 + dy).clamp(0, (h - 1) as i32) as usize;
                let i = (yy * w + x) * 3;
                for k in 0..3 {
                    acc[k] += tmp[i + k];
                }
                n += 1.0;
            }
            let o = (y * w + x) * 3;
            for k in 0..3 {
                out[o + k] = acc[k] / n;
            }
        }
    }
    out
}

fn apply_mosaic(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    let cols = MOSAIC_COLS;
    let rows = grid_rows(cols, w, h);
    let cells = cell_averages(buf, w, h, ch, cols, rows);
    for y in 0..h {
        let r = (y * rows / h.max(1)).min(rows - 1);
        for x in 0..w {
            let c = (x * cols / w.max(1)).min(cols - 1);
            let o = (r * cols + c) * 3;
            let i = (y * w + x) * ch;
            for k in 0..3 {
                buf[i + k] = cells[o + k].clamp(0.0, 255.0).round() as u8;
            }
        }
    }
}

fn apply_blur(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let cols = BLUR_COLS;
    let rows = grid_rows(cols, w, h);
    let cells = cell_averages(buf, w, h, ch, cols, rows);
    let pw = w.min(BLUR_PLATE_WIDTH);
    let ph = ((pw * h) / w).max(1);
    let mut plate = bilinear_up(&cells, cols, rows, pw, ph);
    let sigma = BLUR_SIGMA_AT_BASE * pw as f64 / BLUR_BASE_WIDTH;
    let radius = (sigma.round() as i32).max(1);
    for _ in 0..3 {
        plate = box_blur_f32(&plate, pw, ph, radius);
    }
    let up = bilinear_up(&plate, pw, ph, w, h);
    for i in 0..w * h {
        for k in 0..3 {
            buf[i * ch + k] = up[i * 3 + k].clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// Reference-video look: 1 mosaic frame in every 4 (per shot segment), heavy blur between.
fn apply_blurmove(buf: &mut [u8], w: usize, h: usize, ch: usize, mosaic: bool) {
    if mosaic {
        apply_mosaic(buf, w, h, ch);
    } else {
        apply_blur(buf, w, h, ch);
    }
}

fn lens_word(mm: f64) -> &'static str {
    if mm <= 18.0 {
        "ultra-wide angle"
    } else if mm <= 24.0 {
        "wide-angle"
    } else if mm <= 35.0 {
        "wide"
    } else if mm <= 50.0 {
        "normal"
    } else if mm <= 85.0 {
        "short telephoto"
    } else {
        "telephoto"
    }
}

struct ShotFacts {
    index: usize,
    title: String,
    start_frame: u32,
    end_frame: u32, // inclusive
    focal_mm: f64,
    focal_mm_end: f64,
    lens_word: String,
    camera_phrase: String,
    camera_move_id: &'static str,
    camera_label: &'static str,
    moving: bool,
    in_frame: Vec<cozy::SceneEntry>,
    export_framing: cozy::ExportFraming,
    eye: [f64; 3],
    camera_to: [f64; 3],
    size_name: String,
    view: String,
    level: &'static str,
    distance_m: f64,
    subject_fill: f64,
    subject_center: [f64; 3],
    groups: Vec<u32>,
    qa: Vec<String>,
}

/// Per-shot facts read from the sampler itself: camera at the first and last
/// frame of each shot, moving detection, and the groups present at shot start.
fn shot_facts(film: &film::Film, fmt: &render::Format) -> Result<Vec<ShotFacts>, String> {
    let starts = shot_starts(film);
    let mut out = Vec::with_capacity(film.shots.len());
    for (i, shot) in film.shots.iter().enumerate() {
        let start = starts[i];
        let end = start + shot.length;
        let (cam0, faces0) = render::sample(film, start, 0, false, fmt, render::MAX_TRIANGLES)?;
        let (cam1, _) = render::sample(film, end - 1, 0, false, fmt, render::MAX_TRIANGLES)?;
        let focal_mm = cam0.focal * 36.0 / fmt.w.max(fmt.h) as f64;
        let framing = |cam: &render::Cam| cozy::Framing {
            pos: cam.eye,
            yaw: (-cam.forward.x).atan2(-cam.forward.z),
            pitch: cam.forward.y.clamp(-1.0, 1.0).asin(),
            fov_deg: 2.0 * ((fmt.h as f64 * 0.5) / cam.focal).atan() * 180.0 / math::PI,
        };
        let mut groups: Vec<u32> = faces0.iter().map(|f| f.group).collect();
        groups.sort_unstable();
        groups.dedup();
        // Subject box: LEAD faces when present, else the whole frame.
        let has_lead = groups.contains(&scene::LEAD);
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for f in &faces0 {
            if !has_lead || f.group == scene::LEAD {
                for p in [f.a, f.b, f.c] {
                    lo = [lo[0].min(p.x), lo[1].min(p.y), lo[2].min(p.z)];
                    hi = [hi[0].max(p.x), hi[1].max(p.y), hi[2].max(p.z)];
                }
            }
        }
        if !lo[0].is_finite() {
            lo = [0.0; 3];
            hi = [0.0; 3];
        }
        let centre = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let subj_h = (hi[1] - lo[1]).max(0.0);
        let dist = cam0.dist.max(1e-6);
        let fill = subj_h * cam0.focal / (dist * fmt.h as f64);
        let aspect = fmt.w as f64 / fmt.h as f64;
        let height = if subj_h > 0.1 { subj_h } else { 1.8 };
        let move_class = cozy::classify_move(
            &framing(&cam0),
            &framing(&cam1),
            centre[0],
            centre[2],
            0.0,
            shot.length as f64 / film.fps as f64,
            height,
            aspect,
        );
        let camera_phrase = move_class.phrase.clone();
        let moving = move_class.id != "static";
        let in_frame = shot_scene_entries(film, fmt, start, end - 1, film.fps)?;
        let export_framing = shot_export_framing(film, fmt, start, end - 1)?;
        let azimuth =
            (cam0.eye.x - centre[0]).atan2(cam0.eye.z - centre[2]) * 180.0 / std::f64::consts::PI;
        let mut qa: Vec<String> = Vec::new();
        if cam0.eye.y < 0.05 {
            qa.push("camera-below-ground".to_string());
        }
        if cam0.forward.y < -0.94 {
            qa.push("steep-down-angle".to_string());
        }
        if shotqa::occluded(cam0.eye, math::v(centre[0], centre[1], centre[2]), &faces0) {
            qa.push("subject-occluded".to_string());
        }
        if faces0.len() > 4_000_000 {
            qa.push("heavy-frame".to_string());
        }
        out.push(ShotFacts {
            index: i + 1,
            title: shot.name.to_string(),
            start_frame: start,
            end_frame: end - 1,
            focal_mm,
            focal_mm_end: cam1.focal * 36.0 / fmt.w.max(fmt.h) as f64,
            lens_word: lens_word(focal_mm).to_string(),
            camera_phrase,
            camera_move_id: move_class.id,
            camera_label: move_class.label,
            moving,
            in_frame,
            export_framing,
            eye: [cam0.eye.x, cam0.eye.y, cam0.eye.z],
            camera_to: [cam1.eye.x, cam1.eye.y, cam1.eye.z],
            size_name: shotqa::classify_size(fill).to_string(),
            view: shotqa::classify_view(azimuth),
            level: shotqa::classify_level(cam0.eye.y - centre[1]),
            distance_m: dist,
            subject_fill: fill,
            subject_center: centre,
            groups,
            qa,
        });
    }
    Ok(out)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Sample a shot at CozyClay's 6 fps and read what each group does in frame.
fn shot_scene_entries(
    film: &film::Film,
    fmt: &render::Format,
    start: u32,
    end_incl: u32,
    fps: u32,
) -> Result<Vec<cozy::SceneEntry>, String> {
    let step = ((fps as f64 / 6.0).round() as u32).max(1);
    let mut frames: Vec<u32> = Vec::new();
    let mut f = start;
    while f < end_incl {
        frames.push(f);
        f += step;
    }
    frames.push(end_incl);
    let mut cameras: Vec<Option<cozy::ScreenCam>> = Vec::with_capacity(frames.len());
    let mut per_frame: Vec<std::collections::BTreeMap<u32, Vec<math::V>>> =
        Vec::with_capacity(frames.len());
    for &fr in &frames {
        let (cam, faces) = render::sample(film, fr, 0, false, fmt, render::MAX_TRIANGLES)?;
        let tan_v = (fmt.h as f64 * 0.5) / cam.focal;
        cameras.push(Some(cozy::ScreenCam {
            pos: cam.eye,
            right: cam.right,
            up: cam.up,
            forward: cam.forward,
            tan_v,
            aspect: fmt.w as f64 / fmt.h as f64,
        }));
        let mut map: std::collections::BTreeMap<u32, Vec<math::V>> =
            std::collections::BTreeMap::new();
        for face in &faces {
            if matches!(
                face.group,
                scene::PROP | scene::LEAD | scene::SECOND | scene::CROWD | scene::FX
            ) {
                let pts = map.entry(face.group).or_default();
                pts.push(face.a);
                pts.push(face.b);
                pts.push(face.c);
            }
        }
        per_frame.push(map);
    }
    let mut groups: Vec<u32> = per_frame.iter().flat_map(|m| m.keys().copied()).collect();
    groups.sort_unstable();
    groups.dedup();
    let entities: Vec<cozy::SceneEntity> = groups
        .iter()
        .map(|&g| {
            let (name, kind) = match g {
                scene::LEAD => ("Lead".to_string(), "character"),
                scene::SECOND => ("Second".to_string(), "character"),
                scene::CROWD => ("Crowd".to_string(), "character"),
                scene::PROP => ("Prop".to_string(), "object"),
                scene::FX => ("Effect".to_string(), "object"),
                _ => (format!("Group {g}"), "object"),
            };
            let points = per_frame.iter().map(|m| m.get(&g).cloned()).collect();
            cozy::SceneEntity {
                id: format!("group-{g}"),
                name,
                kind,
                points,
            }
        })
        .collect();
    Ok(cozy::shot_scene(
        &frames, &cameras, &entities, fps as f64, end_incl,
    ))
}

/// Coverage of the lead subject across 24 evenly sampled export frames.
fn shot_export_framing(
    film: &film::Film,
    fmt: &render::Format,
    start: u32,
    end_incl: u32,
) -> Result<cozy::ExportFraming, String> {
    let frames = cozy::export_sample_frames(start, end_incl, 24);
    let mut cameras: Vec<Option<cozy::ScreenCam>> = Vec::with_capacity(frames.len());
    let mut points: Vec<Option<Vec<math::V>>> = Vec::with_capacity(frames.len());
    for &fr in &frames {
        let (cam, faces) = render::sample(film, fr, 0, false, fmt, render::MAX_TRIANGLES)?;
        let tan_v = (fmt.h as f64 * 0.5) / cam.focal;
        cameras.push(Some(cozy::ScreenCam {
            pos: cam.eye,
            right: cam.right,
            up: cam.up,
            forward: cam.forward,
            tan_v,
            aspect: fmt.w as f64 / fmt.h as f64,
        }));
        let mut pts: Vec<math::V> = Vec::new();
        for face in &faces {
            if face.group == scene::LEAD {
                pts.push(face.a);
                pts.push(face.b);
                pts.push(face.c);
            }
        }
        points.push(if pts.is_empty() { None } else { Some(pts) });
    }
    Ok(cozy::export_framing(&frames, &cameras, &points))
}

fn export_framing_json(ef: &cozy::ExportFraming) -> serde_json::Value {
    use serde_json::json;
    json!({
        "sampled_frames": ef.sampled_frames,
        "screen_fraction": ef.screen_fraction,
        "in_frame": ef.in_frame.map(|(f, fr)| json!({"fraction": f, "frame": fr})),
        "behind_camera": ef.behind_camera,
        "cut": ef.cut,
    })
}

fn scene_entries_json(entries: &[cozy::SceneEntry]) -> serde_json::Value {
    use serde_json::json;
    entries
        .iter()
        .map(|e| {
            let spans: Vec<serde_json::Value> = e
                .spans
                .iter()
                .map(|s| {
                    json!({
                        "from_s": s.from_s,
                        "to_s": s.to_s,
                        "enters": s.enters,
                        "leaves": s.leaves,
                        "from": s.from,
                        "to": s.to,
                        "size": s.size,
                        "moving": s.moving,
                        "across": s.across,
                        "depth": s.depth,
                    })
                })
                .collect();
            json!({
                "id": e.id,
                "name": e.name,
                "kind": e.kind,
                "peak": e.peak,
                "spans": spans,
            })
        })
        .collect()
}

fn facts_json(film_name: &str, film: &film::Film, facts: &[ShotFacts], style: &str) -> String {
    use serde_json::json;
    let fps = film.fps as f64;
    let shots: Vec<serde_json::Value> = facts
        .iter()
        .map(|f| {
            json!({
                "index": f.index,
                "title": f.title,
                "start_frame": f.start_frame,
                "end_frame": f.end_frame,
                "start_s": round2(f.start_frame as f64 / fps),
                "end_s": round2((f.end_frame + 1) as f64 / fps),
                "focal_mm": f.focal_mm.round(),
                "lens": f.lens_word,
                "camera": f.camera_phrase,
                "camera_move": f.camera_move_id,
                "camera_label": f.camera_label,
                "moving": f.moving,
                "in_frame": scene_entries_json(&f.in_frame),
                "export_framing": export_framing_json(&f.export_framing),
                "eye": [f.eye[0], f.eye[1], f.eye[2]],
                "camera_to": [f.camera_to[0], f.camera_to[1], f.camera_to[2]],
                "groups": f.groups,
                "size": f.size_name,
                "view": f.view,
                "level": f.level,
                "distance_m": round2(f.distance_m),
                "focus_m": round2(f.distance_m),
                "subject_fill_pct": round2(f.subject_fill * 100.0),
                "subject_center": [f.subject_center[0], f.subject_center[1], f.subject_center[2]],
                "focal_mm_end": f.focal_mm_end.round(),
                "qa": f.qa,
            })
        })
        .collect();
    let cuts: Vec<f64> = facts
        .iter()
        .skip(1)
        .map(|f| round2(f.start_frame as f64 / fps))
        .collect();
    let v = json!({
        "film": film_name,
        "style": style,
        "fps": film.fps,
        "duration_s": round2(film.total() as f64 / fps),
        "cuts_s": cuts,
        "shots": shots,
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
    )
}

/// Prompt text built only from facts the engine owns (times, lens, camera
/// moves, in-frame facts). Wording follows CozyClay's ai-reference-prompt.js.
fn prompt_text(facts: &[ShotFacts], fps: u32, style: Option<&str>) -> String {
    let fps = fps as f64;
    let shots: Vec<cozy::PromptShot> = facts
        .iter()
        .map(|f| cozy::PromptShot {
            index: f.index,
            start_s: round2(f.start_frame as f64 / fps),
            end_s: round2((f.end_frame + 1) as f64 / fps),
            focal_mm: Some(f.focal_mm.round()),
            camera: f.camera_phrase.clone(),
            moving: f.moving,
            action: String::new(),
            in_frame_text: cozy::shot_scene_text(&f.in_frame),
        })
        .collect();
    let mut prompt = cozy::build_ai_reference_prompt(&[], "", &shots);
    if let Some(st) = style {
        prompt.push_str(&format!("\n\nStyle: {st}."));
    }
    prompt
}

fn pack_readme(film_name: &str, seconds: f64, shot_count: usize, w: usize, h: usize) -> String {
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
fn build_otio(film_name: &str, film: &film::Film, fmt: &render::Format) -> Result<String, String> {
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
fn extract_stills(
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

fn mcp_tools() -> serde_json::Value {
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
        {"name": "ingest_video", "description": "Analyze an example video (cuts, palette, camera motion) and write a reusable film template to src/films/. Returns the analysis report JSON.", "inputSchema": {"type": "object", "properties": {"video": {"type": "string"}, "name": {"type": "string"}, "threshold": {"type": "number"}}, "required": ["video"]}, "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false}},
        {"name": "describe_shot", "description": "Film-vocabulary description of one shot: size, view, level, lens, distance, focus and QA flags.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}}, "required": ["film"]}, "annotations": ro},
        {"name": "compare_films", "description": "Compare two films shot by shot (focal length, size, camera movement) as JSON with a diffs list.", "inputSchema": {"type": "object", "properties": {"a": {"type": "string"}, "b": {"type": "string"}}, "required": ["a", "b"]}, "annotations": ro},
        {"name": "export_usd", "description": "Write one shot's camera as an animated USDA UsdGeomCamera layer.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "shot": {"type": "integer"}, "path": {"type": "string"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "export_otio", "description": "Write the film's shot list as an OpenTimelineIO cut list.", "inputSchema": {"type": "object", "properties": {"film": {"type": "string"}, "path": {"type": "string"}}, "required": ["film", "path"]}, "annotations": write},
        {"name": "compile_take", "description": "Compile a CozyClay motion spec (cozyclay.motion-spec.v1) into a cozyclay.take.v3 JSON on the X Bot or Y Bot rig. Optional out path writes the take to a file.", "inputSchema": {"type": "object", "properties": {"spec": {"type": "object"}, "rig": {"type": "string"}, "placement": {"type": "string"}, "out": {"type": "string"}}, "required": ["spec"]}, "annotations": write},
    ]})
}

type FilmList = [(&'static str, film::Film)];

fn spawn_self_text(args: &[String]) -> Result<String, String> {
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

fn find_film<'a>(all: &'a FilmList, name: &str) -> Result<&'a film::Film, String> {
    all.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, f)| f)
        .ok_or_else(|| format!("Unknown film '{name}'. Use list_films."))
}

fn mcp_call(name: &str, args: &serde_json::Value, all: &FilmList) -> Result<String, String> {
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
            let (report, path) =
                ingest_video(video, args.get("name").and_then(|v| v.as_str()), threshold)?;
            Ok(format!("{report}\nTemplate: {path}"))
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

fn mcp_handle(req: &serde_json::Value, all: &FilmList) -> Option<serde_json::Value> {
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
fn run_mcp(all: Vec<(&'static str, film::Film)>) -> Result<(), String> {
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

/// ffmpeg video-filter chain for a named grade style (`--grade` maps to warm).
fn style_vf(name: &str) -> Option<String> {
    FfmpegMedia.style_filter(name)
}

/// Escape a path for ffmpeg's `subtitles='path'` filter value.
fn escape_subtitles_path(p: &str) -> String {
    FfmpegMedia.escape_subtitles_path(p)
}

fn compare_facts(a: &[ShotFacts], b: &[ShotFacts]) -> Vec<String> {
    let mut diffs = Vec::new();
    if a.len() != b.len() {
        diffs.push(format!("shot count {} vs {}", a.len(), b.len()));
    }
    for (x, y) in a.iter().zip(b.iter()) {
        if (x.focal_mm - y.focal_mm).abs() > 0.5 {
            diffs.push(format!(
                "shot {}: focal_mm {} vs {}",
                x.index,
                x.focal_mm.round() as i64,
                y.focal_mm.round() as i64
            ));
        }
        if x.size_name != y.size_name {
            diffs.push(format!(
                "shot {}: size {} vs {}",
                x.index, x.size_name, y.size_name
            ));
        }
        if x.moving != y.moving {
            diffs.push(format!(
                "shot {}: camera moving {} vs {}",
                x.index, x.moving, y.moving
            ));
        }
    }
    diffs
}

fn compare_json(
    an: &str,
    fa: &film::Film,
    xa: &[ShotFacts],
    bn: &str,
    fb: &film::Film,
    xb: &[ShotFacts],
) -> String {
    let va: serde_json::Value = serde_json::from_str(&facts_json(an, fa, xa, "none"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let vb: serde_json::Value = serde_json::from_str(&facts_json(bn, fb, xb, "none"))
        .unwrap_or_else(|_| serde_json::json!({}));
    let v = serde_json::json!({"a": va, "b": vb, "diffs": compare_facts(xa, xb)});
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".to_string())
}

/// One-frame test encode per codec, used by `--check` so failures name a reason.
fn probe_encode(codec: &str) -> String {
    FfmpegMedia.probe_encode(codec)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Top-down SVG map: camera paths per shot over the plaza grid.
fn build_svg_map(film: &film::Film, fmt: &render::Format) -> Result<String, String> {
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
fn extract_shot_packs(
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
fn make_contact_sheet(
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

#[derive(Clone, Debug)]
struct SubjectEst {
    centre: [f64; 3],
    size: [f64; 3],
    depth_m: f64,
    conf: f64,
}

struct ShotAnalysis {
    index: usize,
    start_s: f64,
    end_s: f64,
    frames: u32,
    palette: Vec<String>,
    motion_label: String,
    pan_px_s: f64,
    tilt_px_s: f64,
    residual: f64,
    luma: f64,
    subjects: Vec<SubjectEst>,
    qa: Vec<String>,
}

struct IngestReport {
    fps: f64,
    width: u32,
    height: u32,
    duration_s: f64,
    cuts_s: Vec<f64>,
    shots: Vec<ShotAnalysis>,
}

fn probe_video(path: &str) -> Result<(f64, u32, u32, f64), String> {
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

fn parse_showinfo_cuts(text: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|l| {
            let i = l.find("pts_time:")?;
            l[i + 9..].split_whitespace().next()?.parse::<f64>().ok()
        })
        .collect()
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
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
fn diff_cuts(times: &[f64], diffs: &[f64], thresh: f64) -> Vec<f64> {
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
fn detect_cuts(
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

fn grab_frame(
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

fn grab_frame_at(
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

fn dominant_palette(rgb: &[u8], count: usize) -> Vec<String> {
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

fn luma_mean(rgb: &[u8]) -> f64 {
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
fn estimate_shift(a: &[u8], b: &[u8], w: usize, h: usize) -> (i32, i32, f64) {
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

fn camera_label(pan: f64, tilt: f64, residual: f64) -> &'static str {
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

fn analyze_video(path: &str, threshold: f64) -> Result<IngestReport, String> {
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

fn report_json(source: &str, r: &IngestReport, template: &str, ir_path: &str) -> String {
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

fn template_stem(requested: Option<&str>, video_path: &str) -> Result<String, String> {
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
fn ingest_video(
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

fn write_template_from_ir(ir_path: &str, requested: Option<&str>) -> Result<String, String> {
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

fn adjust_ir(doc: &mut ir::IrDoc, render: &IngestReport) {
    for (si, rs) in render.shots.iter().enumerate() {
        let Some(shot) = doc.shots.get_mut(si) else {
            continue;
        };
        if rs.motion_label != shot.motion_label {
            match shot.motion_label.as_str() {
                "camera pans right" => {
                    shot.camera.look_from[0] -= 1.0;
                    shot.camera.look_to[0] += 1.0;
                }
                "camera pans left" => {
                    shot.camera.look_from[0] += 1.0;
                    shot.camera.look_to[0] -= 1.0;
                }
                "camera tilts up" => {
                    shot.camera.look_from[1] -= 0.6;
                    shot.camera.look_to[1] += 0.6;
                }
                "camera tilts down" => {
                    shot.camera.look_from[1] += 0.6;
                    shot.camera.look_to[1] -= 0.6;
                }
                _ => {}
            }
        }
        for (j, sub) in shot.subjects.iter_mut().enumerate() {
            if let Some(rsub) = rs.subjects.get(j) {
                sub.centre[0] -= (rsub.centre[0] - sub.centre[0]) * 0.7;
                sub.centre[2] -= (rsub.centre[2] - sub.centre[2]) * 0.7;
            }
        }
    }
}

/// Rebuild this binary so the freshly written template film is registered
/// (films are compiled in by build.rs). Profile follows the current exe path.
fn rebuild_self(exe: &Path) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.arg("build");
    if exe.to_string_lossy().contains("/release/") {
        cmd.arg("--release");
    }
    cmd.arg("--offline");
    let out = cmd
        .output()
        .map_err(|e| format!("could not run cargo build: {e}"))?;
    if !out.status.success() {
        let tail = String::from_utf8_lossy(&out.stderr)
            .lines()
            .last()
            .unwrap_or("build failed")
            .trim()
            .to_string();
        return Err(format!("rebuild with the new template failed: {tail}"));
    }
    Ok(())
}

/// Eyes loop: analyze a video into IR, generate the template, render it,
/// diff the render against the source IR, adjust, and iterate within caps.
/// Returns the JSON loop report (also written to <out_dir>/reproduce-report.json).
fn reproduce_video(
    video: &str,
    requested: Option<&str>,
    threshold: f64,
    rounds: u32,
) -> Result<String, String> {
    if !Path::new(video).is_file() {
        return Err(format!("Video file not found: {video}"));
    }
    if !have("ffmpeg") || !have("ffprobe") {
        return Err("ffmpeg and ffprobe not found on PATH".into());
    }
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --reproduce from the project root (the folder with Cargo.toml)".into());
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
    if report.duration_s > 60.0 {
        return Err(format!(
            "Video is {:.1}s; phase 1 accepts clips up to 60s. Trim it first.",
            report.duration_s
        ));
    }
    let mut doc = ir::ir_from_report(&stem, video, &report);
    let write_both = |doc: &ir::IrDoc| -> Result<(), String> {
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(doc).map_err(|e| e.to_string())?
        );
        fs::write(&ir_file, text).map_err(|e| e.to_string())?;
        fs::write(&file, ir::template_from_ir(doc)).map_err(|e| e.to_string())
    };
    write_both(&doc)?;
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let film_arg = stem.replace('_', "-");
    let out_dir = Path::new("renders").join(format!("{stem}-repro"));
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    // Render at half the source size so portrait sources diff like-for-like
    // instead of being squeezed into the default landscape frame.
    let rw = ((report.width / 2) & !1).max(64);
    let rh = ((report.height / 2) & !1).max(64);
    let size_arg = format!("{rw}x{rh}");
    let max_rounds = rounds.max(1);
    let mut round_records: Vec<serde_json::Value> = Vec::new();
    let mut prev_score: Option<f64> = None;
    let mut stopped = "max-rounds".to_string();
    for round in 1..=max_rounds {
        rebuild_self(&exe)?;
        let mp4 = out_dir.join(format!("round-{round}.mp4"));
        let out = Command::new(&exe)
            .args([
                &film_arg,
                "--size",
                &size_arg,
                "--out",
                &mp4.to_string_lossy(),
            ])
            .output()
            .map_err(|e| format!("round {round} render spawn failed: {e}"))?;
        if !out.status.success() {
            let tail = String::from_utf8_lossy(&out.stderr)
                .lines()
                .last()
                .unwrap_or("render failed")
                .trim()
                .to_string();
            return Err(format!("round {round} render failed: {tail}"));
        }
        let rendered = analyze_video(&mp4.to_string_lossy(), threshold)?;
        let mut metrics = ir::repro_metrics(&doc, &rendered);
        match compute_ssim(video, &mp4.to_string_lossy(), report.width, report.height) {
            Some(v) => metrics.ssim = v,
            None => eprintln!("Note: SSIM unavailable for round {round}; scoring with 0."),
        }
        let score = ir::diff_score(&metrics);
        round_records.push(serde_json::json!({
            "round": round,
            "score": round2(score),
            "cut_frames_max": round2(metrics.cut_frames_max),
            "palette_dist": round2(metrics.palette_dist),
            "subject_norm_max": round2(metrics.subject_norm_max),
            "label_matches": metrics.label_matches,
            "label_total": metrics.label_total,
            "ssim": round2(metrics.ssim),
            "mp4": mp4.display().to_string(),
        }));
        if ir::within_thresholds(&metrics) {
            stopped = "converged".to_string();
            break;
        }
        if let Some(prev) = prev_score {
            if ir::plateau(prev, score) {
                stopped = "plateau".to_string();
                break;
            }
        }
        prev_score = Some(score);
        if round < max_rounds {
            adjust_ir(&mut doc, &rendered);
            write_both(&doc)?;
        }
    }
    let v = serde_json::json!({
        "source": video,
        "stem": stem,
        "template": file.display().to_string(),
        "ir": ir_file.display().to_string(),
        "rounds": round_records,
        "stopped_reason": stopped,
        "thresholds": {"cut_frames_max": 2.0, "palette_dist": 0.18, "subject_norm_max": 0.05},
    });
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
    );
    fs::write(out_dir.join("reproduce-report.json"), &text).map_err(|e| e.to_string())?;
    Ok(text)
}

fn parse_ssim(text: &str) -> Option<f64> {
    let i = text.rfind("All:")?;
    text[i + 4..].split_whitespace().next()?.parse::<f64>().ok()
}

fn parse_blackdetect(text: &str) -> Vec<(f64, f64)> {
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

fn detect_black_ranges(path: &str) -> Vec<(f64, f64)> {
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

fn compute_ssim(source: &str, render: &str, w: u32, h: u32) -> Option<f64> {
    let filt = format!("[0:v]scale={w}:{h}[a];[1:v]scale={w}:{h}[b];[a][b]ssim");
    let out = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "info",
            "-i",
            source,
            "-i",
            render,
            "-filter_complex",
            &filt,
            "-f",
            "null",
            "-",
        ])
        .output()
        .ok()?;
    parse_ssim(&String::from_utf8_lossy(&out.stderr))
}

/// Frame range for `--shot N` with an optional `--frames` limit inside the shot.
fn range_for_shot(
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

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let all = films::all();
    let (mut name, mut shot, mut start, mut frames) =
        (None::<String>, None::<u32>, None::<u32>, None::<u32>);
    let (mut pass, mut out, mut info, mut list, mut check) =
        ("shaded".to_string(), None::<String>, false, false, false);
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
    let mut subtitles: Option<String> = None;
    let mut lut_path: Option<String> = None;
    let mut reproduce_path: Option<String> = None;
    let mut from_ir_path: Option<String> = None;
    let mut project_path: Option<String> = None;
    let mut gltf_path: Option<String> = None;
    let mut reproduce_rounds: u32 = 3;
    let mut ingest_path: Option<String> = None;
    let mut ingest_as: Option<String> = None;
    let mut scene_threshold: f64 = 0.4;
    let mut compare: Option<String> = None;
    let mut map_path: Option<String> = None;
    let (mut burnin, mut score_flag, mut shot_packs, mut contact_sheet) =
        (false, false, false, false);
    let (mut preset, mut size, mut scale) = (None::<String>, None::<String>, 1.0f64);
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
            "--fps" => fps_arg = Some(val("--fps")?.parse().map_err(|_| "Bad --fps")?),
            "--safe-zones" => safe_zones = true,
            "--audio" => audio = Some(val("--audio")?),
            "--social" => social = true,
            "--grade" => grade = true,
            "--style" => style = Some(val("--style")?),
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
            "--reproduce" => reproduce_path = Some(val("--reproduce")?),
            "--from-ir" => from_ir_path = Some(val("--from-ir")?),
            "--project" => project_path = Some(val("--project")?),
            "--gltf" => gltf_path = Some(val("--gltf")?),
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
            None => return Err(format!("Unknown style '{s}' (warm, noir, pop, soft)")),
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
    if let Some(project) = &project_path {
        if name.is_some() {
            return Err("--project does not take a film name".into());
        }
        return render_project(
            project,
            gltf_path.as_deref(),
            out.as_deref(),
            start,
            frames,
            &eo,
            &renderer,
            &backend_arg,
            audio.as_deref(),
            vram_gb,
        );
    }
    if gltf_path.is_some() {
        return Err("--gltf must be combined with --project".into());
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
    if let Some(video) = &ingest_path {
        if name.is_some() {
            return Err("--ingest does not take a film name; use --as <template-name>".into());
        }
        let (report, path) = ingest_video(video, ingest_as.as_deref(), scene_threshold)?;
        println!("{report}");
        eprintln!("Template: {path}");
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
        match gpu_backend("auto", false, 2048, 64, 64) {
            Ok((_, name)) => println!("wgpu renderer: ok ({name})"),
            Err(e) => println!("wgpu renderer: unavailable ({e})"),
        }
        return Ok(());
    }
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
        for p in ["reel", "square", "wide"] {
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
    let base_film = &all
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or(format!("Unknown film '{name}'. Use --list"))?
        .1;
    base_film.validate()?;

    // Output format: presets set size and frame rate; --size, --scale and --fps refine them.
    let (mut fmt, preset_fps) = match preset.as_deref() {
        None | Some("wide") => (render::Format::LANDSCAPE, None),
        Some("reel") | Some("story") | Some("short") => (render::Format::VERTICAL, Some(30)),
        Some("square") => (render::Format::SQUARE, Some(30)),
        Some(p) => {
            return Err(format!(
                "Unknown preset '{p}' (reel, story, short, square, wide, all)"
            ));
        }
    };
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
    let effective_audio = audio.clone().or(score_path);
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
            "-b:a",
            "192k",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_overlay_tints_bottom_but_not_centre() {
        let (w, h) = (100usize, 200usize);
        let mut buf = vec![200u8; w * h * 3];
        safe_overlay(&mut buf, w, h, 3);
        let centre = (100 * w + 40) * 3;
        let bottom = (190 * w + 40) * 3;
        assert_eq!(&buf[centre..centre + 3], &[200, 200, 200]);
        assert_ne!(&buf[bottom..bottom + 3], &[200, 200, 200]);
        assert!(buf[bottom] > buf[bottom + 1], "red tint expected");
    }

    #[test]
    fn decimate_append_reassigns_plain_final_name() {
        let s = append_decimate("flange = box(1, 1, 1)\nflange\n", 0.5).unwrap();
        assert!(
            s.ends_with("flange = flange | decimate(ratio=0.5)\n"),
            "{s}"
        );
    }

    #[test]
    fn decimate_append_rejects_complex_final_expression() {
        assert!(append_decimate("x = load(\"a.obj\")\n", 0.5).is_none());
        assert!(append_decimate("box(1, 1, 1)\n", 0.5).is_none());
    }

    fn nop_stage(_s: &mut crate::scene::Scene, _b: &mut crate::film::Beat) {}

    #[test]
    fn shot_range_honours_frames_inside_the_shot() {
        let film = film::Film {
            fps: 24,
            shots: vec![
                film::Shot {
                    name: "a",
                    length: 48,
                    stage: nop_stage,
                },
                film::Shot {
                    name: "b",
                    length: 48,
                    stage: nop_stage,
                },
            ],
        };
        assert_eq!(range_for_shot(&film, 2, Some(12), None), Ok((48, 12)));
        assert_eq!(range_for_shot(&film, 2, None, None), Ok((48, 48)));
        assert_eq!(range_for_shot(&film, 1, Some(48), None), Ok((0, 48)));
        assert!(range_for_shot(&film, 2, Some(49), None).is_err());
        assert!(range_for_shot(&film, 2, Some(0), None).is_err());
        assert!(range_for_shot(&film, 2, None, Some(0)).is_err());
        assert!(range_for_shot(&film, 0, None, None).is_err());
        assert!(range_for_shot(&film, 3, None, None).is_err());
    }

    #[test]
    fn sculta_beside_uses_exe_folder() {
        let p = sculta_beside(Path::new("/opt/guide/er0s-motion-guide"));
        assert_eq!(p.parent(), Some(Path::new("/opt/guide")));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("sculta")
        );
    }

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn stored_zip_has_local_central_and_end_blocks() {
        let zip = stored_zip(&[("a.txt".to_string(), b"hello".to_vec())]);
        assert_eq!(&zip[0..4], &[0x50, 0x4B, 0x03, 0x04]);
        assert!(zip.windows(4).any(|w| w == [0x50, 0x4B, 0x01, 0x02]));
        assert_eq!(
            &zip[zip.len() - 22..zip.len() - 18],
            &[0x50, 0x4B, 0x05, 0x06]
        );
        assert!(zip.windows(5).any(|w| w == b"a.txt"));
        assert!(zip.windows(5).any(|w| w == b"hello"));
    }

    #[test]
    fn segment_local_restarts_at_each_shot() {
        let starts = [0u32, 48];
        assert_eq!(segment_local_frame(0, &starts), 0);
        assert_eq!(segment_local_frame(47, &starts), 47);
        assert_eq!(segment_local_frame(48, &starts), 0);
        assert_eq!(segment_local_frame(95, &starts), 47);
        assert_eq!(segment_local_frame(10, &[]), 10);
    }

    #[test]
    fn blurmove_leaves_uniform_frames_unchanged() {
        let mut buf = vec![200u8; 32 * 32 * 3];
        apply_blurmove(&mut buf, 32, 32, 3, true);
        assert!(buf.iter().all(|&b| b == 200));
        apply_blurmove(&mut buf, 32, 32, 3, false);
        assert!(buf.iter().all(|&b| b == 200));
    }

    #[test]
    fn blurmove_mosaic_reduces_distinct_colours_and_keeps_alpha() {
        let (w, h) = (64usize, 64usize);
        let mut buf = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                buf[i] = (x * 4) as u8;
                buf[i + 1] = (y * 4) as u8;
                buf[i + 2] = 128;
                buf[i + 3] = 77;
            }
        }
        let distinct = |b: &[u8]| {
            b.chunks_exact(4)
                .map(|p| [p[0], p[1], p[2]])
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        let before = distinct(&buf);
        apply_blurmove(&mut buf, w, h, 4, true);
        assert!(distinct(&buf) < before, "mosaic should collapse colours");
        assert!(buf.chunks_exact(4).all(|p| p[3] == 77));
    }

    #[test]
    fn lens_words_follow_focal_bands() {
        assert_eq!(lens_word(16.0), "ultra-wide angle");
        assert_eq!(lens_word(24.0), "wide-angle");
        assert_eq!(lens_word(35.0), "wide");
        assert_eq!(lens_word(50.0), "normal");
        assert_eq!(lens_word(85.0), "short telephoto");
        assert_eq!(lens_word(135.0), "telephoto");
    }

    #[test]
    fn starter_facts_prompt_and_otio_are_consistent() {
        let film = crate::films::starter::film();
        let facts = shot_facts(&film, &render::Format::LANDSCAPE).unwrap();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].title, "Wide");
        assert_eq!(facts[1].start_frame, 48);
        assert!(
            (facts[0].focal_mm - 34.0).abs() < 0.01,
            "{}",
            facts[0].focal_mm
        );
        let json = facts_json("starter", &film, &facts, "none");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["fps"], 24);
        assert_eq!(v["shots"][1]["start_frame"], 48);
        let p = prompt_text(&facts, film.fps, Some("noir"));
        let facts_s = facts_json("starter", &film, &facts, "none");
        assert!(facts_s.contains("\"size\""), "{facts_s}");
        assert!(p.contains("@vid1"), "{p}");
        assert!(p.contains("Shot 1"), "{p}");
        assert!(p.contains("Cut to shot 2"), "{p}");
        assert!(p.contains("Style: noir."), "{p}");
        let otio = build_otio("starter", &film, &render::Format::LANDSCAPE).unwrap();
        let ov: serde_json::Value = serde_json::from_str(&otio).unwrap();
        assert_eq!(ov["OTIO_SCHEMA"], "Timeline.1");
        let clips = ov["tracks"]["children"][0]["children"].as_array().unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0]["name"], "Wide");
        assert_eq!(
            clips[0]["metadata"]["er0s-motion-guide"]["lens"]["vertical_aperture_mm"]
                .as_f64()
                .unwrap(),
            20.25
        );
    }

    #[test]
    fn mcp_dispatch_covers_core_methods() {
        use serde_json::json;
        let all = films::all();
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}});
        let resp = mcp_handle(&init, &all).unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let resp = mcp_handle(&list, &all).unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 14);
        assert!(tools.iter().any(|t| t["name"] == "render_film"));
        let bad = json!({"jsonrpc": "2.0", "id": 3, "method": "nope/method"});
        let resp = mcp_handle(&bad, &all).unwrap();
        assert_eq!(resp["error"]["code"], -32601);
        let notif = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert!(mcp_handle(&notif, &all).is_none());
        let call = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "describe_film", "arguments": {"film": "starter"}}});
        let resp = mcp_handle(&call, &all).unwrap();
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"Wide\""), "{text}");
        let call_bad = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "describe_film", "arguments": {"film": "nope"}}});
        let resp = mcp_handle(&call_bad, &all).unwrap();
        assert_eq!(resp["result"]["isError"], true);
        let shot_call = json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "describe_shot", "arguments": {"film": "starter", "shot": 1}}});
        let resp = mcp_handle(&shot_call, &all).unwrap();
        let stext = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(stext.contains("MM"), "{stext}");
        assert!(stext.contains("subject fills"), "{stext}");
    }

    #[test]
    fn style_and_subtitle_helpers() {
        assert!(style_vf("warm").is_some());
        assert!(style_vf("noir").is_some());
        assert!(style_vf("bogus").is_none());
        assert_eq!(escape_subtitles_path("C:\\caps\\a.srt"), "C\\:/caps/a.srt");
    }

    #[test]
    fn compare_facts_reports_diffs() {
        let mk = |focal: f64, size: &str| ShotFacts {
            index: 1,
            title: "A".to_string(),
            start_frame: 0,
            end_frame: 47,
            focal_mm: focal,
            focal_mm_end: focal,
            lens_word: "wide".to_string(),
            camera_phrase: "static, locked-off shot".to_string(),
            camera_move_id: "static",
            camera_label: "Static / locked-off",
            moving: false,
            in_frame: vec![],
            export_framing: cozy::ExportFraming {
                sampled_frames: vec![],
                screen_fraction: [0.0, 0.0],
                in_frame: None,
                behind_camera: vec![],
                cut: vec![],
            },
            eye: [0.0, 1.0, 5.0],
            camera_to: [0.0, 1.0, 5.0],
            size_name: size.to_string(),
            view: "front".to_string(),
            level: "eye level",
            distance_m: 5.0,
            subject_fill: 0.5,
            subject_center: [0.0, 1.0, 0.0],
            groups: vec![4],
            qa: vec![],
        };
        let d = compare_facts(&[mk(35.0, "medium shot")], &[mk(28.0, "long shot")]);
        assert!(d.iter().any(|x| x.contains("focal_mm")), "{d:?}");
        assert!(d.iter().any(|x| x.contains("size")), "{d:?}");
        assert!(compare_facts(&[mk(35.0, "medium shot")], &[mk(35.0, "medium shot")]).is_empty());
    }

    #[test]
    fn svg_map_has_one_polyline_per_shot() {
        let film = crate::films::starter::film();
        let svg = build_svg_map(&film, &render::Format::LANDSCAPE).unwrap();
        assert!(svg.contains("<svg"));
        assert_eq!(svg.matches("<polyline").count(), 2);
    }

    #[test]
    fn ssim_line_parses() {
        let text = "[Parsed_ssim_0 @ 0x123] SSIM Y:0.9 U:0.8 V:0.85 All:0.876543 (31.2)";
        assert_eq!(parse_ssim(text), Some(0.876543));
        assert_eq!(parse_ssim("no score here"), None);
    }

    #[test]
    fn blackdetect_lines_parse() {
        let text = "black_start:1.500000 black_end:2.750000 black_duration:1.250000\nblack_start:5.000000 black_end:5.500000 black_duration:0.500000\n";
        assert_eq!(parse_blackdetect(text), vec![(1.5, 2.75), (5.0, 5.5)]);
    }

    #[test]
    fn template_names_are_sanitized_and_validated() {
        assert_eq!(
            template_stem(None, "My Cool Video!.mp4").unwrap(),
            "my_cool_video"
        );
        assert_eq!(template_stem(None, "123.mp4").unwrap(), "template_123");
        assert_eq!(
            template_stem(Some("good-name"), "x.mp4").unwrap(),
            "good_name"
        );
        assert!(template_stem(Some("Bad Name"), "x.mp4").is_err());
        assert!(template_stem(Some("type"), "x.mp4").is_err());
        assert!(template_stem(None, "/tmp/!!!.mp4").is_err());
    }

    #[test]
    fn showinfo_cuts_parse() {
        let text = "frame=1 pts_time:0.500000\n[Parsed_showinfo_1 @ 0x0] n:2 pts_time:2.250000 dur:0\nnoise\nn:3 pts_time:4.000000\n";
        assert_eq!(parse_showinfo_cuts(text), vec![0.5, 2.25, 4.0]);
    }

    #[test]
    fn diff_cuts_group_strongest_spike() {
        let times: Vec<f64> = (0..20).map(|i| i as f64 * 0.25 + 0.125).collect();
        let mut diffs = vec![1.0f64; 20];
        diffs[12] = 30.0; // spike arriving at t=3.125 -> cut midpoint 3.0
        diffs[11] = 18.0; // weaker neighbour inside the same 0.5 s group
        assert_eq!(diff_cuts(&times, &diffs, 24.0), vec![3.0]);
        assert!(diff_cuts(&times, &diffs, 40.0).is_empty());
    }

    #[test]
    fn palette_quantizes_to_dominant_colours() {
        let mut rgb = Vec::new();
        for _ in 0..4 {
            rgb.extend_from_slice(&[255, 0, 0]);
        }
        for _ in 0..4 {
            rgb.extend_from_slice(&[0, 0, 255]);
        }
        let pal = dominant_palette(&rgb, 2);
        assert_eq!(pal.len(), 2);
        assert!(pal.contains(&"#ff0000".to_string()), "{pal:?}");
        assert!(pal.contains(&"#0000ff".to_string()), "{pal:?}");
    }

    #[test]
    fn shift_estimation_recovers_translation() {
        let (w, h) = (48usize, 32usize);
        let f = |x: i32, y: i32| ((x * 7 + y * 13).rem_euclid(251)) as u8;
        let mut a = vec![0u8; w * h];
        let mut b = vec![0u8; w * h];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                a[(y as usize) * w + x as usize] = f(x, y);
                b[(y as usize) * w + x as usize] = f(x - 3, y + 2);
            }
        }
        let (dx, dy, resid) = estimate_shift(&a, &b, w, h);
        assert_eq!((dx, dy), (3, -2), "residual {resid}");
        assert!(resid < 1.0, "{resid}");
    }
}
