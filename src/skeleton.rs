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
}
