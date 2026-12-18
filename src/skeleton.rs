//! Biped skeleton: forward kinematics from joint angles to world joints.
//! Pure math, no scene dependency, so poses can be tested without rendering.
#![allow(dead_code)]

use crate::math::*;

/// Joint rotations in radians. Pitches swing limbs in the sagittal plane
/// (positive = forward), rolls abduct arms sideways, knees bend backwards.
#[derive(Clone, Copy, Debug, Default)]
pub struct JointAngles {
    pub hip_l: f64,
    pub hip_r: f64,
    pub knee_l: f64,
    pub knee_r: f64,
    pub spine_pitch: f64,
    pub neck_yaw: f64,
    pub neck_pitch: f64,
    pub shoulder_l_pitch: f64,
    pub shoulder_r_pitch: f64,
    pub shoulder_l_roll: f64,
    pub shoulder_r_roll: f64,
    pub elbow_l: f64,
    pub elbow_r: f64,
}

impl JointAngles {
    pub fn lerp(&self, o: &JointAngles, u: f64) -> JointAngles {
        let m = |a: f64, b: f64| a + (b - a) * u;
        JointAngles {
            hip_l: m(self.hip_l, o.hip_l),
            hip_r: m(self.hip_r, o.hip_r),
            knee_l: m(self.knee_l, o.knee_l),
            knee_r: m(self.knee_r, o.knee_r),
            spine_pitch: m(self.spine_pitch, o.spine_pitch),
            neck_yaw: m(self.neck_yaw, o.neck_yaw),
            neck_pitch: m(self.neck_pitch, o.neck_pitch),
            shoulder_l_pitch: m(self.shoulder_l_pitch, o.shoulder_l_pitch),
            shoulder_r_pitch: m(self.shoulder_r_pitch, o.shoulder_r_pitch),
            shoulder_l_roll: m(self.shoulder_l_roll, o.shoulder_l_roll),
            shoulder_r_roll: m(self.shoulder_r_roll, o.shoulder_r_roll),
            elbow_l: m(self.elbow_l, o.elbow_l),
            elbow_r: m(self.elbow_r, o.elbow_r),
        }
    }
}

/// World-space joint positions for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Skeleton {
    pub pelvis: V,
    pub chest: V,
    pub neck: V,
    pub head: V,
    pub shoulder_l: V,
    pub shoulder_r: V,
    pub elbow_l: V,
    pub elbow_r: V,
    pub hand_l: V,
    pub hand_r: V,
    pub hip_l: V,
    pub hip_r: V,
    pub knee_l: V,
    pub knee_r: V,
    pub foot_l: V,
    pub foot_r: V,
}

/// Segment lengths as fractions of total height (legs sum to the standing
/// pelvis height, so feet land on the ground plane at rest).
const THIGH: f64 = 0.245;
const SHIN: f64 = 0.255;
const TORSO: f64 = 0.32;
const UPPER_ARM: f64 = 0.165;
const FOREARM: f64 = 0.16;
const HEAD_OFF: f64 = 0.105;

fn limb_dir(pitch: f64, roll: f64, side_sign: f64) -> V {
    // Down vector rotated: pitch swings it forward, roll abducts it sideways.
    v(
        side_sign * roll.sin(),
        -pitch.cos() * roll.cos(),
        pitch.sin() * roll.cos(),
    )
    .unit()
}

impl Skeleton {
    /// `root` is the ground point under the character, `yaw` the facing
    /// direction (local +z maps to (sin yaw, 0, cos yaw)), `pelvis_h_frac`
    /// the pelvis height as a fraction of `height` (0.5 standing, ~0.27 sitting).
    pub fn compute(
        root: V,
        yaw: f64,
        height: f64,
        build: f64,
        pelvis_h_frac: f64,
        a: &JointAngles,
    ) -> Skeleton {
        let f = Frame::default().at(root, ry(yaw));
        let at = |p: V| f.apply(p);
        let pelvis = at(v(0.0, pelvis_h_frac * height, 0.0));
        let spine_dir = v(0.0, a.spine_pitch.cos(), a.spine_pitch.sin());
        let neck = pelvis + f.b.apply(spine_dir * (TORSO * height));
        let chest = pelvis.lerp(neck, 0.55);
        let head_dir = v(
            0.0,
            (a.spine_pitch + a.neck_pitch).cos(),
            (a.spine_pitch + a.neck_pitch).sin(),
        );
        let head = neck + f.b.apply(head_dir * (HEAD_OFF * height));

        let hip_hw = 0.055 * height * build;
        let sh_hw = 0.115 * height * build;
        let shoulder_y = TORSO * height * 0.92;
        let shoulder_off = spine_dir * shoulder_y;
        let shoulder_l = pelvis + f.b.apply(shoulder_off + v(-sh_hw, 0.0, 0.0));
        let shoulder_r = pelvis + f.b.apply(shoulder_off + v(sh_hw, 0.0, 0.0));

        let arm = |shoulder: V, pitch: f64, roll: f64, elbow: f64, sign: f64| {
            let up_dir = f.b.apply(limb_dir(pitch, roll, sign));
            let el = shoulder + up_dir * (UPPER_ARM * height);
            let fo_dir = f.b.apply(limb_dir(pitch + elbow, roll * 0.5, sign));
            let ha = el + fo_dir * (FOREARM * height);
            (el, ha)
        };
        let (elbow_l, hand_l) = arm(
            shoulder_l,
            a.shoulder_l_pitch,
            a.shoulder_l_roll,
            a.elbow_l,
            -1.0,
        );
        let (elbow_r, hand_r) = arm(
            shoulder_r,
            a.shoulder_r_pitch,
            a.shoulder_r_roll,
            a.elbow_r,
            1.0,
        );

        let leg = |side: f64, hip_p: f64, knee_bend: f64| {
            let hip = pelvis + f.b.apply(v(side * hip_hw, 0.0, 0.0));
            let thigh_dir = f.b.apply(limb_dir(hip_p, 0.0, side));
            let knee = hip + thigh_dir * (THIGH * height);
            let shin_dir = f.b.apply(limb_dir(hip_p - knee_bend, 0.0, side));
            let foot = knee + shin_dir * (SHIN * height);
            (hip, knee, foot)
        };
        let (hip_l, knee_l, foot_l) = leg(-1.0, a.hip_l, a.knee_l);
        let (hip_r, knee_r, foot_r) = leg(1.0, a.hip_r, a.knee_r);

        Skeleton {
            pelvis,
            chest,
            neck,
            head,
            shoulder_l,
            shoulder_r,
            elbow_l,
            elbow_r,
            hand_l,
            hand_r,
            hip_l,
            hip_r,
            knee_l,
            knee_r,
            foot_l,
            foot_r,
        }
    }
}

/// Solve the right arm so the hand reaches `target` as closely as the limb
/// allows. Deterministic coordinate descent from the current pose and an
/// analytic two-link seed; returns `(shoulder_r_pitch, shoulder_r_roll, elbow_r)`.
/// The shoulder is fixed by the spine/root; targets outside reach get the
/// closest finite pose instead of NaN or a snap.
pub fn solve_right_arm_ik(
    root: V,
    yaw: f64,
    height: f64,
    build: f64,
    pelvis_h_frac: f64,
    joints: &JointAngles,
    target: V,
) -> (f64, f64, f64) {
    let sk = Skeleton::compute(root, yaw, height, build, pelvis_h_frac, joints);
    let shoulder = sk.shoulder_r;
    let basis = ry(yaw);
    let d = target - shoulder;
    let local = v(d.dot(basis.x), d.dot(basis.y), d.dot(basis.z));
    let l1 = UPPER_ARM * height;
    let l2 = FOREARM * height;
    let hand = |pitch: f64, roll: f64, elbow: f64| -> V {
        let up = limb_dir(pitch, roll, 1.0);
        let el = up * l1;
        let fo = limb_dir(pitch + elbow, roll * 0.5, 1.0);
        el + fo * l2
    };
    let dist2 = |p: f64, r: f64, e: f64| -> f64 {
        let d = hand(p, r, e) - local;
        d.dot(d)
    };
    let clamp = |p: f64, r: f64, e: f64| -> (f64, f64, f64) {
        (p.clamp(-2.9, 3.2), r.clamp(-1.25, 1.25), e.clamp(0.0, 2.65))
    };
    // Analytic planar seed in the y/z plane, with roll from the lateral offset.
    let reach = local.len().max(1e-6);
    let dyz = (local.y * local.y + local.z * local.z).sqrt();
    let d_eff = reach.clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    let cos_e = ((d_eff * d_eff - l1 * l1 - l2 * l2) / (2.0 * l1 * l2)).clamp(-1.0, 1.0);
    let e_seed = cos_e.acos();
    let theta = (-local.y).atan2(local.z);
    let p_seed = theta - (l2 * e_seed.sin()).atan2(l1 + l2 * e_seed.cos());
    let r_seed = if dyz > 1e-6 {
        (local.x / reach).clamp(-0.95, 0.95).asin()
    } else {
        0.0
    };
    let seeds = [
        (
            joints.shoulder_r_pitch,
            joints.shoulder_r_roll,
            joints.elbow_r,
        ),
        (p_seed, r_seed, e_seed),
        (p_seed, 0.0, e_seed),
        (0.0, r_seed, 1.2),
    ];
    let mut best = (0.0, 0.0, 0.0);
    let mut best_d2 = f64::INFINITY;
    for s in seeds {
        let s = clamp(s.0, s.1, s.2);
        let d2 = dist2(s.0, s.1, s.2);
        if d2 < best_d2 {
            best_d2 = d2;
            best = s;
        }
    }
    let mut step = 0.6;
    for _ in 0..70 {
        let (mut p, mut r, mut e) = best;
        let mut improved = false;
        for (da, db, dc) in [
            (step, 0.0, 0.0),
            (-step, 0.0, 0.0),
            (0.0, step, 0.0),
            (0.0, -step, 0.0),
            (0.0, 0.0, step),
            (0.0, 0.0, -step),
        ] {
            let cand = clamp(p + da, r + db, e + dc);
            let d2 = dist2(cand.0, cand.1, cand.2);
            if d2 < best_d2 - 1e-12 {
                best_d2 = d2;
                p = cand.0;
                r = cand.1;
                e = cand.2;
                improved = true;
            }
        }
        best = (p, r, e);
        if !improved {
            step *= 0.55;
            if step < 1e-4 {
                break;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_feet_rest_on_ground() {
        let s = Skeleton::compute(
            v(0.0, 0.0, 0.0),
            0.0,
            1.7,
            1.0,
            0.5,
            &JointAngles::default(),
        );
        assert!(s.foot_l.y.abs() < 0.02, "{:?}", s.foot_l);
        assert!(s.foot_r.y.abs() < 0.02, "{:?}", s.foot_r);
        assert!(s.hand_l.y < s.shoulder_l.y - 0.4, "arms hang down");
        assert!(s.head.y > s.neck.y, "head above neck");
    }

    #[test]
    fn sitting_knees_forward_feet_down() {
        let a = JointAngles {
            hip_l: 1.5,
            hip_r: 1.5,
            knee_l: 1.5,
            knee_r: 1.5,
            ..Default::default()
        };
        let s = Skeleton::compute(v(0.0, 0.0, 0.0), 0.0, 1.7, 1.0, 0.27, &a);
        assert!(s.knee_l.z > 0.25, "knees forward: {:?}", s.knee_l);
        assert!(
            s.foot_l.y > -0.06 && s.foot_l.y < 0.15,
            "feet near floor: {:?}",
            s.foot_l
        );
    }

    #[test]
    fn yaw_rotates_the_body() {
        let s = Skeleton::compute(
            v(1.0, 0.0, 2.0),
            PI / 2.0,
            1.7,
            1.0,
            0.5,
            &JointAngles::default(),
        );
        // Facing +x: the right shoulder sits towards -z of the root.
        assert!(s.shoulder_r.z < 2.0 - 0.1, "{:?}", s.shoulder_r);
        assert!((s.pelvis.x - 1.0).abs() < 0.01);
    }

    #[test]
    fn right_arm_ik_reaches_reachable_target_and_clamps_far() {
        let joints = JointAngles::default();
        let root = v(0.0, 0.0, 0.0);
        let target = v(0.38, 1.22, 0.34);
        let (p, r, e) = solve_right_arm_ik(root, 0.0, 1.7, 1.0, 0.5, &joints, target);
        let mut hit = joints;
        hit.shoulder_r_pitch = p;
        hit.shoulder_r_roll = r;
        hit.elbow_r = e;
        let sk = Skeleton::compute(root, 0.0, 1.7, 1.0, 0.5, &hit);
        let err = (sk.hand_r - target).len();
        assert!(err < 0.03, "IK hand error {err:.3} at {p:.2},{r:.2},{e:.2}");
        // Rotated facing: the same local target rotated by yaw must solve too.
        let yaw = PI / 2.0;
        let shoulder0 = Skeleton::compute(root, 0.0, 1.7, 1.0, 0.5, &joints).shoulder_r;
        let shoulder1 = Skeleton::compute(root, yaw, 1.7, 1.0, 0.5, &joints).shoulder_r;
        let target2 = shoulder1 + ry(yaw).apply(target - shoulder0);
        let (p2, r2, e2) = solve_right_arm_ik(root, yaw, 1.7, 1.0, 0.5, &joints, target2);
        let mut hit2 = joints;
        hit2.shoulder_r_pitch = p2;
        hit2.shoulder_r_roll = r2;
        hit2.elbow_r = e2;
        let sk2 = Skeleton::compute(root, yaw, 1.7, 1.0, 0.5, &hit2);
        assert!((sk2.hand_r - target2).len() < 0.03);
        // Unreachable target: finite angles and the hand stretches toward it.
        let far = v(5.0, 1.0, 9.0);
        let (pf, rf, ef) = solve_right_arm_ik(root, 0.0, 1.7, 1.0, 0.5, &joints, far);
        assert!(pf.is_finite() && rf.is_finite() && ef.is_finite());
        let mut hitf = joints;
        hitf.shoulder_r_pitch = pf;
        hitf.shoulder_r_roll = rf;
        hitf.elbow_r = ef;
        let skf = Skeleton::compute(root, 0.0, 1.7, 1.0, 0.5, &hitf);
        let neutral = Skeleton::compute(root, 0.0, 1.7, 1.0, 0.5, &joints);
        assert!((skf.hand_r - far).len() < (neutral.hand_r - far).len());
    }
}
