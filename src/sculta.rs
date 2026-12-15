//! Sculta asset building (`--assets`, budgets, decimation).
#![allow(unused_imports)]

use crate::*;

/// Path of the `sculta` binary expected next to this executable in packaged releases.
pub(crate) fn sculta_beside(exe: &Path) -> PathBuf {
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
pub(crate) fn sculta_command() -> Command {
    if let Ok(exe) = env::current_exe() {
        let bundled = sculta_beside(&exe);
        if bundled.is_file() {
            return Command::new(bundled);
        }
    }
    Command::new("sculta")
}

pub(crate) const SCULTA_UNAVAILABLE: &str = "Neither `sculta` nor `npx` could run";

/// Run `sculta eval --strict --out <out> <script>`. Falls back to `npx -y sculta-3d`
/// only when no `sculta` binary can be started at all.
pub(crate) fn sculta_eval(script: &Path, out: &Path) -> Result<(), String> {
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

pub(crate) fn format_ratio(ratio: f64) -> String {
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
pub(crate) fn append_decimate(script: &str, ratio: f64) -> Option<String> {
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
pub(crate) fn eval_asset(
    script: &Path,
    out: &Path,
    ratio: Option<f64>,
) -> Result<(usize, bool), String> {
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
pub(crate) fn build_one_asset(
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

pub(crate) fn asset_is_stale(script: &Path, out: &Path) -> bool {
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
pub(crate) fn build_assets(force: bool, budget: Option<render::Budget>) -> Result<usize, String> {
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
