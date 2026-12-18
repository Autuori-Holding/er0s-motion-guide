//! Edit lists: the persistent multi-track edit produced by the studio
//! (`assets/editor.html`), applied to any film by the CLI (`--edit`).
//!
//! A film's shots are Rust functions, so an edit never rewrites code: it
//! reorders, trims and splits source shots (the stage function of each source
//! keeps running on its own source timeline), and adds subtitle and audio
//! tracks that the render pipeline burns/muxes.
#![allow(dead_code)]

use crate::film::{Film, Shot};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const EDIT_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EditList {
    pub version: u32,
    pub film: String,
    pub shots: Vec<EditShot>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleCue>,
    #[serde(default)]
    pub audio: Vec<AudioTrack>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EditShot {
    pub name: String,
    /// Source shot index in the base film.
    pub source: usize,
    /// In point in source frames (inclusive).
    pub in_frame: u32,
    /// Out point in source frames (exclusive).
    pub out_frame: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SubtitleCue {
    pub start_s: f64,
    pub end_s: f64,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudioTrack {
    #[serde(default)]
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub start_s: f64,
    #[serde(default = "one")]
    pub gain: f64,
    #[serde(default)]
    pub mute: bool,
}

fn one() -> f64 {
    1.0
}

impl EditList {
    /// Full-length, in-order edit with empty subtitle and audio tracks.
    pub fn identity(film_name: &str, film: &Film) -> EditList {
        EditList {
            version: EDIT_VERSION,
            film: film_name.to_string(),
            shots: film
                .shots
                .iter()
                .enumerate()
                .map(|(i, s)| EditShot {
                    name: s.name.to_string(),
                    source: i,
                    in_frame: 0,
                    out_frame: s.length,
                })
                .collect(),
            subtitles: Vec::new(),
            audio: Vec::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn from_json(text: &str) -> Result<EditList, String> {
        let edit: EditList = serde_json::from_str(text).map_err(|e| format!("edit JSON: {e}"))?;
        edit.validate_shape()?;
        Ok(edit)
    }

    /// Checks independent of the base film (version, non-empty fields, numbers).
    pub fn validate_shape(&self) -> Result<(), String> {
        if self.version != EDIT_VERSION {
            return Err(format!(
                "unsupported edit version {} (expected {EDIT_VERSION})",
                self.version
            ));
        }
        if self.shots.is_empty() {
            return Err("edit needs at least one shot".into());
        }
        for (i, s) in self.shots.iter().enumerate() {
            if s.name.trim().is_empty() {
                return Err(format!("shot {} has an empty name", i + 1));
            }
            if s.out_frame <= s.in_frame {
                return Err(format!("shot '{}' has out <= in", s.name));
            }
        }
        for (i, c) in self.subtitles.iter().enumerate() {
            if c.end_s <= c.start_s
                || c.start_s < 0.0
                || !c.start_s.is_finite()
                || !c.end_s.is_finite()
            {
                return Err(format!("subtitle {} has an invalid range", i + 1));
            }
            if c.text.trim().is_empty() {
                return Err(format!("subtitle {} is empty", i + 1));
            }
        }
        for (i, a) in self.audio.iter().enumerate() {
            if a.path.trim().is_empty() {
                return Err(format!("audio track {} has an empty path", i + 1));
            }
            if a.start_s < 0.0 || !a.start_s.is_finite() || !a.gain.is_finite() {
                return Err(format!("audio track {} has invalid start or gain", i + 1));
            }
        }
        Ok(())
    }

    /// Validate against a base film and build the edited film. Source shots keep
    /// their stage function and source timing (in-point and order do not change
    /// the animation inside a shot).
    pub fn apply(&self, film: &Film) -> Result<Film, String> {
        self.validate_shape()?;
        let mut orig_start = Vec::with_capacity(film.shots.len());
        let mut at = 0u32;
        for s in &film.shots {
            orig_start.push(at);
            at += s.length;
        }
        let mut shots = Vec::with_capacity(self.shots.len());
        for e in &self.shots {
            let src = film
                .shots
                .get(e.source)
                .ok_or_else(|| format!("shot '{}' uses unknown source {}", e.name, e.source))?;
            if e.in_frame >= e.out_frame || e.out_frame > src.length {
                return Err(format!(
                    "shot '{}' range {}..{} outside source shot {} (0..{})",
                    e.name, e.in_frame, e.out_frame, e.source, src.length
                ));
            }
            // Film::Shot keeps a &'static str name; edit lists are loaded once per
            // render or studio session, so leaking the chosen name is bounded.
            let name: &'static str = if e.name == src.name {
                src.name
            } else {
                Box::leak(e.name.clone().into_boxed_str())
            };
            shots.push(Shot {
                name,
                length: e.out_frame - e.in_frame,
                stage: src.stage,
                source: e.source,
                in_frame: e.in_frame,
                orig_start: Some(orig_start[e.source]),
                orig_len: Some(src.length),
            });
        }
        let edited = Film {
            fps: film.fps,
            shots,
        };
        edited.validate()?;
        Ok(edited)
    }

    /// SubRip captions from the subtitle track.
    pub fn to_srt(&self) -> String {
        let mut out = String::new();
        for (i, c) in self.subtitles.iter().enumerate() {
            out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                srt_time(c.start_s),
                srt_time(c.end_s),
                c.text.trim()
            ));
        }
        out
    }
}

pub fn srt_time(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    let (h, m, s, milli) = (
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000,
    );
    format!("{h:02}:{m:02}:{s:02},{milli:03}")
}

pub fn cache_dir(kind: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = PathBuf::from(home)
        .join(".cache")
        .join("er0s-motion-guide")
        .join(kind);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Small stable hash used to keep cache files apart between different edits.
pub fn fnv(text: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Mix the edit's audio tracks (start offset, gain, mute) into one WAV with ffmpeg.
pub fn mix_audio_tracks(tracks: &[AudioTrack], total_s: f64, out: &Path) -> Result<String, String> {
    let active: Vec<&AudioTrack> = tracks.iter().filter(|t| !t.mute).collect();
    if active.is_empty() {
        return Err("no active audio tracks to mix".into());
    }
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"]);
    for t in &active {
        if !Path::new(&t.path).is_file() {
            return Err(format!("audio track not found: {}", t.path));
        }
        cmd.arg("-i").arg(&t.path);
    }
    let mut filter = String::new();
    for (i, t) in active.iter().enumerate() {
        let ms = (t.start_s.max(0.0) * 1000.0).round() as u64;
        filter.push_str(&format!(
            "[{}:a]adelay={ms}|{ms},volume={:.4}[a{i}];",
            i + 1,
            t.gain.max(0.0)
        ));
    }
    let labels: String = (0..active.len()).map(|i| format!("[a{i}]")).collect();
    if active.len() == 1 {
        filter.push_str("[a0]anull[aout]");
    } else {
        filter.push_str(&format!(
            "{labels}amix=inputs={}:duration=longest:normalize=0[aout]",
            active.len()
        ));
    }
    cmd.args(["-filter_complex", &filter, "-map", "[aout]"]);
    cmd.args([
        "-t",
        &format!("{total_s:.3}"),
        "-ar",
        "44100",
        "-ac",
        "2",
        "-c:a",
        "pcm_s16le",
    ]);
    cmd.arg(out);
    let res = cmd.output().map_err(|e| format!("ffmpeg audio mix: {e}"))?;
    if !res.status.success() {
        return Err(format!(
            "ffmpeg audio mix failed: {}",
            String::from_utf8_lossy(&res.stderr)
        ));
    }
    Ok(out.to_string_lossy().to_string())
}

/// Mix two or more audio files into one WAV (voices plus score, for example).
pub fn mix_files(inputs: &[String], total_s: f64, out: &Path) -> Result<String, String> {
    if inputs.is_empty() {
        return Err("no audio inputs".into());
    }
    if inputs.len() == 1 {
        return Ok(inputs[0].clone());
    }
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error"]);
    for p in inputs {
        cmd.arg("-i").arg(p);
    }
    let labels: String = (0..inputs.len()).map(|i| format!("[{i}:a]")).collect();
    let filter = format!(
        "{labels}amix=inputs={}:duration=longest:normalize=0[aout]",
        inputs.len()
    );
    cmd.args([
        "-filter_complex",
        &filter,
        "-map",
        "[aout]",
        "-t",
        &format!("{total_s:.3}"),
        "-ar",
        "44100",
        "-ac",
        "2",
        "-c:a",
        "pcm_s16le",
    ]);
    cmd.arg(out);
    let res = cmd.output().map_err(|e| format!("ffmpeg mix: {e}"))?;
    if !res.status.success() {
        return Err(format!(
            "ffmpeg mix failed: {}",
            String::from_utf8_lossy(&res.stderr)
        ));
    }
    Ok(out.to_string_lossy().to_string())
}

/// Path for a generated file cached by film name and content.
pub fn cached_file(kind: &str, film: &str, ext: &str, content: &str) -> String {
    let path = cache_dir(kind).join(format!("{}-{:016x}.{ext}", safe_name(film), fnv(content)));
    path.to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::film::Beat;
    use crate::scene::Scene;

    fn nop(_: &mut Scene, _: &mut Beat) {}

    fn base() -> Film {
        Film {
            fps: 10,
            shots: vec![
                Shot::new("A", 20, nop),
                Shot::new("B", 30, nop),
                Shot::new("C", 10, nop),
            ],
        }
    }

    #[test]
    fn identity_roundtrips_and_preserves_total() {
        let film = base();
        let edit = EditList::identity("demo", &film);
        let back = EditList::from_json(&edit.to_json()).unwrap();
        assert_eq!(back, edit);
        let out = back.apply(&film).unwrap();
        assert_eq!(out.total(), film.total());
        assert_eq!(out.beat(25).unwrap().shot, 1);
        assert_eq!(out.beat(25).unwrap().local, 5);
    }

    #[test]
    fn trim_split_and_reorder_keep_source_time() {
        let film = base();
        let mut edit = EditList::identity("demo", &film);
        edit.shots = vec![
            EditShot {
                name: "B2".into(),
                source: 1,
                in_frame: 15,
                out_frame: 25,
            },
            EditShot {
                name: "A".into(),
                source: 0,
                in_frame: 4,
                out_frame: 10,
            },
            EditShot {
                name: "B1".into(),
                source: 1,
                in_frame: 0,
                out_frame: 8,
            },
        ];
        let out = edit.apply(&film).unwrap();
        assert_eq!(out.total(), 24);
        let first = out.beat(0).unwrap();
        assert_eq!((first.shot, first.slot, first.local), (1, 0, 15));
        assert!((first.seconds - 3.5).abs() < 1e-9, "source time kept");
        assert!((first.time - 1.5).abs() < 1e-9);
        let a = out.beat(10).unwrap();
        assert_eq!((a.shot, a.slot, a.local), (0, 1, 4));
        assert!((a.time - 0.4).abs() < 1e-9);
        let b1 = out.beat(16).unwrap();
        assert_eq!((b1.shot, b1.slot, b1.local), (1, 2, 0));
        assert_eq!(b1.length, 30);
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        let film = base();
        let mut edit = EditList::identity("demo", &film);
        edit.shots[0].out_frame = 21;
        assert!(edit.apply(&film).is_err());
        let mut edit = EditList::identity("demo", &film);
        edit.shots[0].source = 9;
        assert!(edit.apply(&film).is_err());
        let mut edit = EditList::identity("demo", &film);
        edit.shots[0].out_frame = edit.shots[0].in_frame;
        assert!(edit.apply(&film).is_err());
        let mut edit = EditList::identity("demo", &film);
        edit.subtitles.push(SubtitleCue {
            start_s: 2.0,
            end_s: 1.0,
            text: "no".into(),
        });
        assert!(edit.apply(&film).is_err());
    }

    #[test]
    fn srt_has_timecodes_and_cues() {
        let mut edit = EditList::identity("demo", &base());
        edit.subtitles = vec![
            SubtitleCue {
                start_s: 0.6,
                end_s: 2.0,
                text: "Ciao".into(),
            },
            SubtitleCue {
                start_s: 65.5,
                end_s: 66.0,
                text: "Fine".into(),
            },
        ];
        let srt = edit.to_srt();
        assert!(srt.contains("1\n00:00:00,600 --> 00:00:02,000\nCiao"));
        assert!(srt.contains("2\n00:01:05,500 --> 00:01:06,000\nFine"));
        assert_eq!(srt_time(3661.234), "01:01:01,234");
    }

    #[test]
    fn audio_tracks_validate() {
        let mut edit = EditList::identity("demo", &base());
        edit.audio.push(AudioTrack {
            name: "voce".into(),
            path: "assets/lipsync-demo.wav".into(),
            start_s: 0.0,
            gain: 0.8,
            mute: false,
        });
        edit.validate_shape().unwrap();
        edit.audio[0].path = " ".into();
        assert!(edit.validate_shape().is_err());
    }
}
