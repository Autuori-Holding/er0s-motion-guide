use crate::scene::Scene;

// Fields are the film-author API used inside `stage` functions (see WORKFLOW.md).
#[allow(dead_code)]
pub struct Beat {
    pub frame: u32,
    /// Index of the source shot (what `stage` sees in `t.shot`). An edit list
    /// can reorder or trim shots without changing which source scene plays.
    pub shot: usize,
    /// Position of this shot in the edited timeline.
    pub slot: usize,
    /// Source-local frame inside the source shot (includes the edit in-point).
    pub local: u32,
    /// Full length of the source shot in frames.
    pub length: u32,
    pub fps: u32,
    /// Elapsed seconds in the source timeline (so trimming keeps the animation).
    pub seconds: f64,
    /// Elapsed seconds since the source cut.
    pub time: f64,
    /// Progress 0..1 inside the source shot.
    pub u: f64,
    pub shadows: bool,
}

pub type Stage = fn(&mut Scene, &mut Beat);

pub struct Shot {
    pub name: &'static str,
    /// Visible length in frames (trimmed length after an edit list).
    pub length: u32,
    pub stage: Stage,
    /// Source shot index and trim window, filled by `crate::edit::EditList`.
    pub source: usize,
    pub in_frame: u32,
    pub orig_start: Option<u32>,
    pub orig_len: Option<u32>,
}

impl Shot {
    /// Unedited shot: source index is its position and the window is the whole shot.
    pub fn new(name: &'static str, length: u32, stage: Stage) -> Shot {
        Shot {
            name,
            length,
            stage,
            source: 0,
            in_frame: 0,
            orig_start: None,
            orig_len: None,
        }
    }
}

pub struct Film {
    pub fps: u32,
    pub shots: Vec<Shot>,
}

impl Film {
    pub fn total(&self) -> u32 {
        self.shots.iter().map(|s| s.length).sum()
    }

    /// Same film at another frame rate: shot lengths scale, scenes (written in seconds) do not change.
    pub fn with_fps(&self, fps: u32) -> Result<Film, String> {
        if !(1..=240).contains(&fps) {
            return Err("--fps must be from 1 to 240".into());
        }
        let k = fps as f64 / self.fps as f64;
        let scale = |n: u32| ((n as f64 * k).round() as u32).max(1);
        Ok(Film {
            fps,
            shots: self
                .shots
                .iter()
                .map(|s| Shot {
                    name: s.name,
                    length: scale(s.length),
                    stage: s.stage,
                    source: s.source,
                    in_frame: if s.orig_start.is_some() {
                        (s.in_frame as f64 * k).round() as u32
                    } else {
                        0
                    },
                    orig_start: s.orig_start.map(|v| (v as f64 * k).round() as u32),
                    orig_len: s.orig_len.map(scale),
                })
                .collect(),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=240).contains(&self.fps) || self.shots.is_empty() {
            return Err("Check film FPS or shots".into());
        }
        for s in &self.shots {
            if s.length < 1 || s.name.is_empty() {
                return Err("Check shot title or length".into());
            }
        }
        Ok(())
    }

    pub fn beat(&self, f: u32) -> Result<Beat, String> {
        let mut local = f;
        let mut unedited_at = 0u32;
        for (k, s) in self.shots.iter().enumerate() {
            let edited = s.orig_start.is_some();
            let source = if edited { s.source } else { k };
            let orig_start = s.orig_start.unwrap_or(unedited_at);
            let orig_len = s.orig_len.unwrap_or(s.length).max(1);
            if local < s.length {
                let sf = s.in_frame + local;
                return Ok(Beat {
                    frame: f,
                    shot: source,
                    slot: k,
                    local: sf,
                    length: orig_len,
                    fps: self.fps,
                    seconds: (orig_start + sf) as f64 / self.fps as f64,
                    time: sf as f64 / self.fps as f64,
                    u: (sf as f64 / (orig_len.max(2) - 1) as f64).min(1.0),
                    shadows: true,
                });
            }
            local -= s.length;
            unedited_at += s.length;
        }
        Err(format!("Frame {f} is outside the film"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nop(_: &mut Scene, _: &mut Beat) {}

    #[test]
    fn with_fps_scales_shot_lengths() {
        let film = Film {
            fps: 24,
            shots: vec![Shot::new("a", 48, nop), Shot::new("b", 24, nop)],
        };
        let f30 = film.with_fps(30).unwrap();
        assert_eq!(
            (f30.shots[0].length, f30.shots[1].length, f30.total()),
            (60, 30, 90)
        );
        assert!(film.with_fps(0).is_err());
    }

    #[test]
    fn beat_keeps_source_timing_for_trimmed_and_reordered_shots() {
        let base = Film {
            fps: 10,
            shots: vec![Shot::new("a", 20, nop), Shot::new("b", 30, nop)],
        };
        assert_eq!(base.beat(25).unwrap().shot, 1);
        assert_eq!(base.beat(25).unwrap().local, 5);
        assert!((base.beat(25).unwrap().seconds - 2.5).abs() < 1e-9);
        let edited = Film {
            fps: 10,
            shots: vec![
                Shot {
                    name: "b trimmed",
                    length: 10,
                    stage: nop,
                    source: 1,
                    in_frame: 5,
                    orig_start: Some(20),
                    orig_len: Some(30),
                },
                Shot {
                    name: "a trimmed",
                    length: 5,
                    stage: nop,
                    source: 0,
                    in_frame: 2,
                    orig_start: Some(0),
                    orig_len: Some(20),
                },
            ],
        };
        let b = edited.beat(0).unwrap();
        assert_eq!((b.shot, b.slot, b.local, b.length), (1, 0, 5, 30));
        assert!((b.seconds - 2.5).abs() < 1e-9);
        let a = edited.beat(10).unwrap();
        assert_eq!((a.shot, a.slot, a.local, a.time), (0, 1, 2, 0.2));
    }
}
