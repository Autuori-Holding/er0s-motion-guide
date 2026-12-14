//! Prop animation: keyframe tracks, easing, spin, bob and heading-follow.
//! Everything is a pure function of time, so frames still render in any order.
#![allow(dead_code)]
use crate::math::*;
use crate::scene::*;

#[derive(Clone, Copy, Debug)]
pub enum Ease {
    Linear,
    In,
    Out,
    InOut,
    Smooth,
}

fn ease(e: Ease, x: f64) -> f64 {
    let x = sat(x);
    match e {
        Ease::Linear => x,
        Ease::In => x * x,
        Ease::Out => 1.0 - (1.0 - x) * (1.0 - x),
        Ease::InOut => {
            if x < 0.5 {
                2.0 * x * x
            } else {
                1.0 - (-2.0 * x + 2.0).powi(2) / 2.0
            }
        }
        Ease::Smooth => x * x * (3.0 - 2.0 * x),
    }
}

/// One keyframe. `ease` shapes the move from this key to the next one.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub t: f64,
    pub pos: V,
    pub rot: V,
    pub scale: V,
    pub ease: Ease,
}

impl Key {
    /// Key at `t` seconds, position `pos` in metres.
    pub fn at(t: f64, pos: V) -> Key {
        Key {
            t,
            pos,
            rot: O,
            scale: v(1.0, 1.0, 1.0),
            ease: Ease::InOut,
        }
    }
    /// Euler rotation in radians (x, y, z).
    pub fn rot(mut self, r: V) -> Key {
        self.rot = r;
        self
    }
    pub fn scale(mut self, s: V) -> Key {
        self.scale = s;
        self
    }
    pub fn ease(mut self, e: Ease) -> Key {
        self.ease = e;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub pos: V,
    pub rot: V,
    pub scale: V,
}

pub struct Track {
    keys: Vec<Key>,
    spline: bool,
    closed: bool,
}

impl Track {
    pub fn new(mut keys: Vec<Key>) -> Track {
        keys.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        Track {
            keys,
            spline: false,
            closed: false,
        }
    }
    /// Smooth the path through the keys with a Catmull-Rom spline (position only).
    /// The spline ignores per-key easing, so speed follows the key times.
    pub fn spline(mut self) -> Track {
        self.spline = true;
        self
    }
    /// Treat the last key as a repeat of the first so the spline wraps without a corner.
    pub fn closed(mut self) -> Track {
        self.closed = true;
        self
    }

    fn ctrl(&self, i: isize) -> V {
        let n = self.keys.len() as isize;
        let idx = if self.closed && n > 2 {
            i.rem_euclid(n - 1)
        } else {
            i.clamp(0, n - 1)
        };
        self.keys[idx as usize].pos
    }
    fn catmull(&self, i: usize, u: f64) -> V {
        let i = i as isize;
        let (p0, p1, p2, p3) = (
            self.ctrl(i - 1),
            self.ctrl(i),
            self.ctrl(i + 1),
            self.ctrl(i + 2),
        );
        let (u2, u3) = (u * u, u * u * u);
        ((p1 * 2.0)
            + (p2 - p0) * u
            + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * u2
            + (p0 * (-1.0) + p1 * 3.0 - p2 * 3.0 + p3) * u3)
            * 0.5
    }
    /// Span from the first key to the last key in seconds (0 when empty or single-key).
    pub fn duration(&self) -> f64 {
        match (self.keys.first(), self.keys.last()) {
            (Some(a), Some(b)) => (b.t - a.t).max(0.0),
            _ => 0.0,
        }
    }

    fn pose(k: &Key) -> Pose {
        Pose {
            pos: k.pos,
            rot: k.rot,
            scale: k.scale,
        }
    }

    /// Holds the first pose before the first key and the last pose after the last key.
    pub fn at(&self, time: f64) -> Pose {
        let k = &self.keys;
        if k.is_empty() {
            return Pose {
                pos: O,
                rot: O,
                scale: v(1.0, 1.0, 1.0),
            };
        }
        if time <= k[0].t {
            return Self::pose(&k[0]);
        }
        for i in 0..k.len() - 1 {
            let (p, q) = (&k[i], &k[i + 1]);
            if time < q.t {
                let raw = ((time - p.t) / (q.t - p.t).max(1e-9)).clamp(0.0, 1.0);
                let u = ease(p.ease, raw);
                let pos = if self.spline && k.len() >= 3 {
                    self.catmull(i, raw)
                } else {
                    p.pos.lerp(q.pos, u)
                };
                return Pose {
                    pos,
                    rot: p.rot.lerp(q.rot, u),
                    scale: p.scale.lerp(q.scale, u),
                };
            }
        }
        Self::pose(k.last().unwrap())
    }

    /// Repeats every `duration()` seconds starting at the first key time.
    /// Make the last key equal the first for a seamless loop.
    pub fn looped(&self, time: f64) -> Pose {
        let d = self.duration();
        match self.keys.first() {
            Some(first) if d > 0.0 => self.at(first.t + time.rem_euclid(d)),
            _ => self.at(time),
        }
    }
}

fn euler(r: V) -> Basis {
    rz(r.z).compose(ry(r.y)).compose(rx(r.x))
}

/// An OBJ mesh plus its motion. Build it each frame inside `stage`, then call `s.prop(&p, t.seconds)`.
pub struct Prop {
    path: &'static str,
    col: u32,
    origin: V,
    scale: V,
    fix: Basis,
    track: Option<Track>,
    looped: bool,
    heading: bool,
    spin: V,
    bob: (f64, f64),
    group: u32,
}

impl Prop {
    pub fn new(path: &'static str, col: u32) -> Prop {
        Prop {
            path,
            col,
            origin: O,
            scale: v(1.0, 1.0, 1.0),
            fix: Basis::default(),
            track: None,
            looped: false,
            heading: false,
            spin: O,
            bob: (0.0, 0.0),
            group: PROP,
        }
    }
    /// Base position added to every pose.
    pub fn at(mut self, p: V) -> Prop {
        self.origin = p;
        self
    }
    pub fn scale(mut self, s: V) -> Prop {
        self.scale = s;
        self
    }
    /// Fixed rotation applied to the mesh first, e.g. `rx(-PI / 2.0)` for Z-up meshes.
    pub fn fix(mut self, b: Basis) -> Prop {
        self.fix = b;
        self
    }
    pub fn track(mut self, t: Track) -> Prop {
        self.track = Some(t);
        self
    }
    pub fn looped(mut self) -> Prop {
        self.looped = true;
        self
    }
    /// Turn to face the direction of travel on the ground plane.
    pub fn heading(mut self) -> Prop {
        self.heading = true;
        self
    }
    /// Continuous rotation in radians per second around x, y, z.
    pub fn spin(mut self, rad_per_sec: V) -> Prop {
        self.spin = rad_per_sec;
        self
    }
    /// Vertical float: amplitude in metres, frequency in Hz.
    pub fn bob(mut self, amplitude: f64, hz: f64) -> Prop {
        self.bob = (amplitude, hz);
        self
    }
    pub fn group(mut self, g: u32) -> Prop {
        self.group = g;
        self
    }
}

impl Scene {
    /// Draw a prop at `time` seconds (film time `t.seconds`, or shot time `t.time`).
    pub fn prop(&mut self, p: &Prop, time: f64) {
        let pose = match &p.track {
            Some(tr) => {
                if p.looped {
                    tr.looped(time)
                } else {
                    tr.at(time)
                }
            }
            None => Pose {
                pos: O,
                rot: O,
                scale: v(1.0, 1.0, 1.0),
            },
        };
        let mut pos = p.origin + pose.pos;
        pos.y += p.bob.0 * (2.0 * PI * p.bob.1 * time).sin();
        let mut yaw = 0.0;
        if p.heading {
            if let Some(tr) = &p.track {
                let at = |s: f64| {
                    if p.looped {
                        tr.looped(s).pos
                    } else {
                        tr.at(s).pos
                    }
                };
                let d = at(time + 0.02) - at(time - 0.02);
                if d.x.abs() + d.z.abs() > 1e-9 {
                    yaw = d.x.atan2(d.z);
                }
            }
        }
        let rot = ry(yaw)
            .compose(euler(pose.rot))
            .compose(euler(p.spin * time))
            .compose(p.fix);
        let old = self.group;
        self.group = p.group;
        self.mesh(
            Frame::default(),
            p.path,
            pos,
            p.scale.times(pose.scale),
            p.col,
            rot,
        );
        self.group = old;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spline_passes_through_keys_and_closes() {
        let keys = vec![
            Key::at(0.0, v(0.0, 0.0, 0.0)),
            Key::at(1.0, v(2.0, 0.0, 0.0)),
            Key::at(2.0, v(2.0, 0.0, 2.0)),
            Key::at(3.0, v(0.0, 0.0, 0.0)),
        ];
        let t = Track::new(keys).spline().closed();
        for (time, x, z) in [(0.0, 0.0, 0.0), (1.0, 2.0, 0.0), (2.0, 2.0, 2.0)] {
            let p = t.at(time).pos;
            assert!(
                (p.x - x).abs() < 1e-9 && (p.z - z).abs() < 1e-9,
                "{time}: {p:?}"
            );
        }
        let (a, b) = (t.looped(2.999).pos, t.looped(3.001).pos);
        assert!((a - b).len() < 0.05, "seam jump: {a:?} -> {b:?}");
    }

    #[test]
    fn track_interpolates_and_loops() {
        let t = Track::new(vec![
            Key::at(0.0, v(0.0, 0.0, 0.0)).ease(Ease::Linear),
            Key::at(2.0, v(4.0, 0.0, 0.0)),
        ]);
        assert!((t.at(1.0).pos.x - 2.0).abs() < 1e-9);
        assert!((t.at(9.0).pos.x - 4.0).abs() < 1e-9);
        assert!((t.looped(3.0).pos.x - 2.0).abs() < 1e-9);
    }

    #[test]
    fn track_loop_starts_at_first_key_time() {
        let t = Track::new(vec![
            Key::at(2.0, v(0.0, 0.0, 0.0)).ease(Ease::Linear),
            Key::at(4.0, v(4.0, 0.0, 0.0)),
        ]);
        assert_eq!(t.duration(), 2.0);
        assert!((t.looped(0.0).pos.x - 0.0).abs() < 1e-9);
        assert!((t.looped(1.0).pos.x - 2.0).abs() < 1e-9);
        assert!((t.looped(3.0).pos.x - 2.0).abs() < 1e-9);
    }
}
