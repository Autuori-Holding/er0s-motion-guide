use crate::scene::Scene;

// Fields are the film-author API used inside `stage` functions (see WORKFLOW.md).
#[allow(dead_code)]
pub struct Beat {
    pub frame: u32,
    pub shot: usize,
    pub local: u32,
    pub length: u32,
    pub fps: u32,
    /// Elapsed seconds in the film.
    pub seconds: f64,
    /// Elapsed seconds since the cut.
    pub time: f64,
    /// Progress 0..1 inside the shot.
    pub u: f64,
    pub shadows: bool,
}

pub type Stage = fn(&mut Scene, &mut Beat);

pub struct Shot {
    pub name: &'static str,
    pub length: u32,
    pub stage: Stage,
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
        Ok(Film {
            fps,
            shots: self
                .shots
                .iter()
                .map(|s| Shot {
                    name: s.name,
                    length: ((s.length as f64 * k).round() as u32).max(1),
                    stage: s.stage,
                })
                .collect(),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.fps < 1 || self.fps > 240 || self.shots.is_empty() {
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
        for (k, s) in self.shots.iter().enumerate() {
            if local < s.length {
                return Ok(Beat {
                    frame: f,
                    shot: k,
                    local,
                    length: s.length,
                    fps: self.fps,
                    seconds: f as f64 / self.fps as f64,
                    time: local as f64 / self.fps as f64,
                    u: local as f64 / (s.length.max(2) - 1) as f64,
                    shadows: true,
                });
            }
            local -= s.length;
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
            shots: vec![
                Shot {
                    name: "a",
                    length: 48,
                    stage: nop,
                },
                Shot {
                    name: "b",
                    length: 24,
                    stage: nop,
                },
            ],
        };
        let f30 = film.with_fps(30).unwrap();
        assert_eq!(
            (f30.shots[0].length, f30.shots[1].length, f30.total()),
            (60, 30, 90)
        );
        assert!(film.with_fps(0).is_err());
    }
}
