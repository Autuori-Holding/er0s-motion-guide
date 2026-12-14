//! Character animation library: reusable clips as pure functions of time
//! (or travelled distance for locomotion). Clips blend through `transition`
//! so a director can cut or cross-fade between actions on the timeline.
#![allow(dead_code)]

use crate::face::Expression;
use crate::math::{PI, smooth};
use crate::skeleton::JointAngles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Walk,
    Carry,
    Wave,
    Talk,
    Point,
    SitTalk,
    Reach,
    Drink,
    AngryPoint,
    Laugh,
}

/// One sampled frame of a clip.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub joints: JointAngles,
    /// Pelvis height as a fraction of character height (0.5 standing).
    pub pelvis_h_frac: f64,
    /// Extra root lift in metres (walk bounce, laughter).
    pub bob: f64,
    pub head_yaw: f64,
    pub head_pitch: f64,
    pub expression: Expression,
    /// 0 = mouth shut, 1 = wide open (speech syllables).
    pub mouth: f64,
}

impl Pose {
    pub fn neutral() -> Pose {
        Pose {
            joints: JointAngles::default(),
            pelvis_h_frac: 0.5,
            bob: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            expression: Expression::Neutral,
            mouth: 0.0,
        }
    }

    pub fn sitting() -> Pose {
        let mut p = Pose::neutral();
        p.pelvis_h_frac = 0.27;
        p.joints.hip_l = 1.5;
        p.joints.hip_r = 1.5;
        p.joints.knee_l = 1.5;
        p.joints.knee_r = 1.5;
        p
    }

    pub fn blend(&self, o: &Pose, u: f64) -> Pose {
        let u = smooth(0.0, 1.0, u);
        let m = |a: f64, b: f64| a + (b - a) * u;
        Pose {
            joints: self.joints.lerp(&o.joints, u),
            pelvis_h_frac: m(self.pelvis_h_frac, o.pelvis_h_frac),
            bob: m(self.bob, o.bob),
            head_yaw: m(self.head_yaw, o.head_yaw),
            head_pitch: m(self.head_pitch, o.head_pitch),
            expression: if u < 0.5 {
                self.expression
            } else {
                o.expression
            },
            mouth: m(self.mouth, o.mouth),
        }
    }
}

/// Cross-fade from `a` to `b` between `t0` and `t1` seconds.
pub fn transition(a: &Pose, b: &Pose, t: f64, t0: f64, t1: f64) -> Pose {
    if t <= t0 {
        *a
    } else if t >= t1 {
        *b
    } else {
        a.blend(b, (t - t0) / (t1 - t0).max(1e-6))
    }
}

fn talk_mouth(t: f64, phase: f64) -> f64 {
    // Syllable flutter: fast oscillation softened into a 0..1 openness.
    let s = (t * 9.0 + phase).sin();
    (0.5 + 0.5 * s).clamp(0.05, 1.0)
}

/// Locomotion cycle from travelled distance, so preview and export agree
/// even if frames render out of order.
pub fn walk_pose(dist: f64, phase: f64, moving: bool) -> Pose {
    let mut p = Pose::neutral();
    if moving {
        let ph = 2.0 * PI * dist / 0.82 + phase;
        let swing = 0.5 * ph.sin();
        p.joints.hip_l = swing;
        p.joints.hip_r = -swing;
        p.joints.knee_l = (0.55 - 0.55 * ph.cos()).max(0.0);
        p.joints.knee_r = (0.55 + 0.55 * ph.cos()).max(0.0);
        p.joints.shoulder_l_pitch = -swing * 0.7;
        p.joints.shoulder_r_pitch = swing * 0.7;
        p.joints.elbow_l = 0.35;
        p.joints.elbow_r = 0.35;
        p.bob = 0.03 * (0.5 - 0.5 * (2.0 * ph).cos());
    } else {
        p.bob = 0.004 * phase.sin();
    }
    p
}

pub fn carry_pose(dist: f64, phase: f64, moving: bool) -> Pose {
    let mut p = walk_pose(dist, phase, moving);
    p.joints.shoulder_l_pitch = 0.85;
    p.joints.shoulder_r_pitch = 0.85;
    p.joints.shoulder_l_roll = -0.25;
    p.joints.shoulder_r_roll = 0.25;
    p.joints.elbow_l = 0.75;
    p.joints.elbow_r = 0.75;
    p
}

/// Sample a time-based clip at `t` seconds with a per-actor `phase` offset.
pub fn sample(clip: Clip, t: f64, phase: f64) -> Pose {
    match clip {
        Clip::Walk => walk_pose(t * 1.2, phase, true),
        Clip::Carry => carry_pose(t * 1.2, phase, true),
        Clip::Idle => {
            let mut p = Pose::neutral();
            let sway = 0.03 * (t * 0.8 + phase).sin();
            p.joints.shoulder_l_roll = -0.06 + sway;
            p.joints.shoulder_r_roll = 0.06 - sway;
            p.joints.elbow_l = 0.25 + sway;
            p.joints.elbow_r = 0.25 - sway;
            p.bob = 0.004 * (t * 0.9 + phase).sin();
            p.head_yaw = 0.18 * (t * 0.4 + phase).sin();
            p
        }
        Clip::Wave => {
            let mut p = Pose::neutral();
            let w = (t * 5.2 + phase).sin();
            p.joints.shoulder_r_pitch = 2.55;
            p.joints.shoulder_r_roll = 0.35;
            p.joints.elbow_r = 0.35 + 0.45 * w;
            p.joints.elbow_l = 0.45;
            p.expression = Expression::Happy;
            p.mouth = 0.35;
            p
        }
        Clip::Talk => {
            let mut p = sample(Clip::Idle, t, phase);
            let g = (t * 2.3 + phase).sin();
            p.joints.shoulder_r_pitch = 0.55 + 0.18 * g;
            p.joints.shoulder_r_roll = 0.30;
            p.joints.elbow_r = 0.85 + 0.25 * (t * 3.1 + phase).sin();
            p.joints.elbow_l = 0.5;
            p.mouth = talk_mouth(t, phase);
            p
        }
        Clip::Point => {
            let mut p = sample(Clip::Idle, t, phase);
            p.joints.shoulder_r_pitch = 1.35;
            p.joints.shoulder_r_roll = 0.08;
            p.joints.elbow_r = 0.08;
            p.joints.elbow_l = 0.7;
            p.head_pitch = 0.05;
            p
        }
        Clip::SitTalk => {
            let mut p = Pose::sitting();
            let g = (t * 2.6 + phase).sin();
            p.joints.shoulder_r_pitch = 0.62 + 0.16 * g;
            p.joints.shoulder_r_roll = 0.22;
            p.joints.elbow_r = 0.9 + 0.3 * (t * 3.4 + phase).sin();
            p.joints.shoulder_l_pitch = 0.30;
            p.joints.elbow_l = 0.85;
            p.spine_lean(t, phase);
            p.mouth = talk_mouth(t, phase);
            p
        }
        Clip::Reach => {
            let mut p = Pose::sitting();
            p.joints.shoulder_r_pitch = 1.32;
            p.joints.shoulder_r_roll = 0.05;
            p.joints.elbow_r = 0.18;
            p.joints.shoulder_l_pitch = 0.3;
            p.joints.elbow_l = 0.9;
            p.joints.spine_pitch = 0.22;
            p.head_pitch = 0.18;
            p.expression = Expression::Innocent;
            p
        }
        Clip::Drink => {
            let mut p = Pose::sitting();
            p.joints.shoulder_r_pitch = 0.95;
            p.joints.shoulder_r_roll = 0.15;
            p.joints.elbow_r = 2.05;
            p.head_pitch = 0.28;
            p.expression = Expression::Innocent;
            p.mouth = 0.25;
            p
        }
        Clip::AngryPoint => {
            let mut p = Pose::sitting();
            p.joints.shoulder_r_pitch = 1.35;
            p.joints.shoulder_r_roll = 0.05;
            p.joints.elbow_r = 0.06;
            p.joints.shoulder_l_pitch = 0.45;
            p.joints.elbow_l = 1.1;
            p.joints.spine_pitch = 0.16;
            p.expression = Expression::Angry;
            p.mouth = 0.3 + 0.25 * (t * 8.0 + phase).sin().max(0.0);
            p
        }
        Clip::Laugh => {
            let mut p = Pose::sitting();
            p.bob = 0.02 * (0.5 - 0.5 * (t * 7.0 + phase).cos());
            p.head_pitch = -0.18;
            p.joints.shoulder_l_roll = -0.3;
            p.joints.shoulder_r_roll = 0.3;
            p.joints.elbow_l = 0.7;
            p.joints.elbow_r = 0.7;
            p.expression = Expression::Happy;
            p.mouth = 0.75;
            p
        }
    }
}

impl Pose {
    fn spine_lean(&mut self, t: f64, phase: f64) {
        self.joints.spine_pitch = 0.08 + 0.03 * (t * 1.7 + phase).sin();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeleton::Skeleton;

    #[test]
    fn walk_swings_legs_opposite() {
        let a = walk_pose(0.2, 0.0, true);
        let b = walk_pose(0.61, 0.0, true);
        assert!(a.joints.hip_l.abs() > 0.1 && b.joints.hip_l * a.joints.hip_l <= 0.0);
        assert!((a.joints.hip_l + a.joints.hip_r).abs() < 1e-9);
    }

    #[test]
    fn wave_hand_goes_above_the_shoulder() {
        let p = sample(Clip::Wave, 0.4, 0.0);
        let sk = Skeleton::compute(
            crate::math::v(0.0, 0.0, 0.0),
            0.0,
            1.7,
            1.0,
            p.pelvis_h_frac,
            &p.joints,
        );
        assert!(
            sk.hand_r.y > sk.shoulder_r.y,
            "{:?} vs {:?}",
            sk.hand_r,
            sk.shoulder_r
        );
    }

    #[test]
    fn talk_mouth_varies_and_transition_is_smooth() {
        let m1 = sample(Clip::Talk, 0.0, 0.0).mouth;
        let m2 = sample(Clip::Talk, 0.18, 0.0).mouth;
        assert!((m1 - m2).abs() > 0.1, "{m1} {m2}");
        let a = sample(Clip::Idle, 0.0, 0.0);
        let b = sample(Clip::Wave, 0.4, 0.0);
        let mid = transition(&a, &b, 0.5, 0.0, 1.0);
        assert!(mid.joints.shoulder_r_pitch > a.joints.shoulder_r_pitch);
        assert!(
            transition(&a, &b, -1.0, 0.0, 1.0).joints.shoulder_r_pitch == a.joints.shoulder_r_pitch
        );
    }
}
