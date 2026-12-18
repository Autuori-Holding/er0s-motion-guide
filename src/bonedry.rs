//! BoneDry adapter: turn a `.bd` script into a rigged, animated GLB with the
//! bundled or PATH `bonedry` binary, and draw the result through `crate::glb`.
//!
//! `bonedry` is an external MIT-licensed tool (wrong-nebula/bonedry). This
//! module only shells out to it; if no binary is available the renderer still
//! works and the error says exactly where BoneDry was looked for.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Bundled `bonedry` next to this executable in packaged releases.
pub(crate) fn bonedry_beside(exe: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "bonedry.exe"
    } else {
        "bonedry"
    };
    match exe.parent() {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    }
}

/// Locate the BoneDry executable: next to our binary first, then on PATH.
pub(crate) fn bonedry_command() -> Result<Command, String> {
    if let Ok(exe) = std::env::current_exe() {
        let bundled = bonedry_beside(&exe);
        if bundled.is_file() {
            return Ok(Command::new(bundled));
        }
    }
    // Probe PATH by trying a harmless `--version`.
    if Command::new("bonedry")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Ok(Command::new("bonedry"));
    }
    // Fallback to npx, mirroring the Sculta adapter. The package is not on
    // npm for every release, so failures surface the npx error clearly.
    if Command::new("npx")
        .args(["-y", "bonedry-3d", "--version"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Ok({
            let mut c = Command::new("npx");
            c.args(["-y", "bonedry-3d"]);
            c
        });
    }
    Err("BoneDry not found. Install the `bonedry` binary next to er0s-motion-guide or on PATH (https://github.com/wrong-nebula/bonedry/releases).".into())
}

/// Build a GLB from a `.bd` script:
/// `bonedry eval --strict --deny-warnings --out <glb> <script.bd>`.
pub(crate) fn bonedry_eval(script: &Path, out: &Path) -> Result<(), String> {
    if !script.is_file() {
        return Err(format!("BoneDry script not found: {}", script.display()));
    }
    if let Some(dir) = out.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let mut cmd = bonedry_command()?;
    cmd.args(["eval", "--strict", "--deny-warnings", "--out"]);
    let result = cmd.arg(out).arg(script).output();
    let out_res = match result {
        Ok(o) => o,
        Err(e) => return Err(format!("could not start BoneDry: {e}")),
    };
    if !out_res.status.success() {
        let msg = String::from_utf8_lossy(&out_res.stderr);
        return Err(format!(
            "BoneDry failed on {}: {}",
            script.display(),
            msg.trim()
                .lines()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" | ")
        ));
    }
    if !out.is_file() || std::fs::metadata(out).map(|m| m.len()).unwrap_or(0) < 20 {
        return Err(format!(
            "BoneDry reported success but wrote no GLB at {}",
            out.display()
        ));
    }
    Ok(())
}

/// `er0s-motion-guide bonedry <script.bd> [--out out.glb]`
pub(crate) fn command(args: &[String]) -> Result<(), String> {
    let mut script: Option<String> = None;
    let mut out: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => {
                out = Some(it.next().ok_or("--out needs a value")?.to_string());
            }
            s if s.starts_with("--") => return Err(format!("Unknown bonedry option {s}")),
            s => {
                if script.is_some() {
                    return Err(format!("Unexpected argument '{s}'"));
                }
                script = Some(s.to_string());
            }
        }
    }
    let script = script
        .ok_or("bonedry needs a script: er0s-motion-guide bonedry <script.bd> [--out out.glb]")?;
    let script_path = PathBuf::from(&script);
    let out_path = match out {
        Some(p) => PathBuf::from(p),
        None => {
            let stem = script_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "bonedry".into());
            Path::new("renders").join(format!("{stem}.glb"))
        }
    };
    bonedry_eval(&script_path, &out_path)?;
    let asset = crate::glb::Asset::load_cached(&out_path.to_string_lossy())?;
    println!(
        "{}: {} nodes, {} bones, {} animations, {} triangles",
        out_path.display(),
        asset.nodes.len(),
        asset.bones(),
        asset.animations.len(),
        asset.triangles(&[]).len()
    );
    for (i, a) in asset.animations.iter().enumerate() {
        println!(
            "  animation {i}: {} ({:.2}s)",
            a.name,
            asset.animation_duration(i)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_path_points_beside_the_exe() {
        let p = bonedry_beside(Path::new("/opt/guide/er0s-motion-guide"));
        assert_eq!(p.parent(), Some(Path::new("/opt/guide")));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bonedry")
        );
    }

    #[test]
    fn sample_script_evaluates_with_real_bonedry_when_present() {
        let script = Path::new("assets/biped-walk.bd");
        assert!(script.is_file());
        if bonedry_command().is_err() {
            eprintln!("bonedry not installed: skipping live adapter check");
            return;
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let out = PathBuf::from(home).join(".cache/er0s-bonedry-test/biped-walk.glb");
        let _ = std::fs::remove_file(&out);
        bonedry_eval(script, &out).unwrap();
        let asset = crate::glb::Asset::load_cached(&out.to_string_lossy()).unwrap();
        assert!(asset.bones() >= 2, "bones {}", asset.bones());
        assert!(!asset.animations.is_empty());
        assert!(asset.animation_names().contains(&"walk"));
        assert!(asset.triangles(&[]).len() > 100);
        let rest = asset.triangles(&[]);
        let moved = asset.triangles_animated(0, 0.25, &[]);
        let shift = rest
            .iter()
            .zip(moved.iter())
            .flat_map(|((_, a), (_, b))| (0..3).map(move |k| (a[k] - b[k]).len()))
            .fold(0.0f64, f64::max);
        assert!(
            shift > 0.001,
            "walk animation should move vertices: {shift}"
        );
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn missing_script_fails_before_spawning_anything() {
        let err =
            bonedry_eval(Path::new("/no/such/script.bd"), Path::new("/tmp/never.glb")).unwrap_err();
        assert!(err.contains("not found"), "{err}");
    }
}
