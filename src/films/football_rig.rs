//! Football rig proof: 15 seconds, two shots, built from the character
//! engine skeleton and animation library. Lollo (granata #10) runs onto a
//! pass and kicks toward goal; Andy (petrolio #1) reaches the ball with
//! the two-bone right-arm IK solver and celebrates the save.
use crate::animation::{Clip, Pose, sample, transition, walk_pose};
use crate::character::{CharacterSpec, HairStyle, draw as draw_character};
use crate::face::Expression;
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;
use crate::skeleton::solve_right_arm_ik;

fn lollo_spec() -> CharacterSpec {
    CharacterSpec::human(
        "lollo",
        1.76,
        0.98,
        0xe2b08a,
        0x3b2a20,
        HairStyle::Spiky,
        0x9b1c2c,
        0x17181d,
        0xe8d9b5,
    )
}

fn andy_spec() -> CharacterSpec {
    CharacterSpec::human(
        "andy",
        1.82,
        1.02,
        0xd9a47c,
        0x241b15,
        HairStyle::Cap,
        0x0f6b6e,
        0x101216,
        0x1f4d4f,
    )
}

fn ball(s: &mut Scene, p: V, r: f64) {
    s.group = PROP;
    s.ball(
        Frame::default(),
        p,
        v(r, r, r),
        0xf5f5ef,
        Basis::default(),
        12,
    );
    // Dark pentagon patches around the ball, fixed to the ball position.
    for (dx, dy, dz) in [
        (0.0, 0.98, 0.0),
        (0.7, 0.35, 0.45),
        (-0.7, 0.35, 0.45),
        (0.0, 0.35, -0.85),
        (0.0, -0.55, 0.65),
    ] {
        let n = v(dx, dy, dz).unit();
        s.ball(
            Frame::default(),
            p + n * (r * 0.98),
            v(r * 0.34, r * 0.34, r * 0.34),
            0x14151a,
            Basis::default(),
            8,
        );
    }
}

fn goal(s: &mut Scene, cx: f64, z: f64) {
    s.group = SET;
    let white = 0xf3f3ea;
    let half = 1.15;
    for x in [cx - half, cx + half] {
        s.tube(v(x, 0.0, z), v(x, 2.05, z), 0.055, 0.055, white, 6, 1.0);
        s.tube(
            v(x, 2.05, z),
            v(x, 2.05, z - 0.85),
            0.045,
            0.045,
            white,
            5,
            1.0,
        );
        s.tube(
            v(x, 0.0, z - 0.85),
            v(x, 2.05, z - 0.85),
            0.035,
            0.035,
            white,
            5,
            1.0,
        );
    }
    s.tube(
        v(cx - half, 2.05, z),
        v(cx + half, 2.05, z),
        0.055,
        0.055,
        white,
        6,
        1.0,
    );
    // Net: horizontal and vertical thin lines, pale blue-grey.
    let net = 0xcfd8dd;
    for i in 1..6 {
        let x = cx - half + (i as f64) * (2.0 * half / 6.0);
        s.tube(
            v(x, 0.0, z - 0.82),
            v(x, 2.02, z - 0.82),
            0.012,
            0.012,
            net,
            4,
            1.0,
        );
    }
    for j in 1..7 {
        let y = (j as f64) * (2.05 / 7.0);
        s.tube(
            v(cx - half, y, z - 0.82),
            v(cx + half, y, z - 0.82),
            0.012,
            0.012,
            net,
            4,
            1.0,
        );
    }
}

fn pitch(s: &mut Scene) {
    s.group = GROUND;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.08, 0.0),
        v(40.0, 0.16, 34.0),
        0x2f7d35,
    );
    s.group = SET;
    for i in -7i32..8 {
        let x = i as f64 * 2.0;
        let col = if i.rem_euclid(2) == 0 {
            0x34873a
        } else {
            0x2c7732
        };
        s.cuboid(Frame::default(), v(x, 0.005, 0.0), v(2.0, 0.01, 18.0), col);
    }
    // White pitch markings.
    let line = 0xf2f2e6;
    s.cuboid(
        Frame::default(),
        v(0.0, 0.015, 3.5),
        v(18.0, 0.02, 0.09),
        line,
    );
    s.cuboid(
        Frame::default(),
        v(1.4, 0.015, -0.2),
        v(0.09, 0.02, 7.2),
        line,
    );
    s.cuboid(
        Frame::default(),
        v(5.0, 0.015, 1.0),
        v(0.09, 0.02, 4.8),
        line,
    );
    s.cuboid(
        Frame::default(),
        v(4.7, 0.015, -1.4),
        v(0.6, 0.02, 0.09),
        line,
    );
    // Penalty spot.
    s.tube(
        v(-0.25, 0.012, 0.6),
        v(-0.25, 0.02, 0.6),
        0.11,
        0.11,
        line,
        10,
        1.0,
    );
    // Distant houses / stands behind the goal.
    for (x, w, h, col) in [
        (-7.0, 3.0, 2.6, 0x7d5b5f),
        (-3.8, 2.6, 3.4, 0x6e566b),
        (-0.5, 3.0, 2.8, 0x806066),
        (6.5, 3.2, 3.2, 0x6f5967),
        (10.0, 3.4, 2.7, 0x7d5e62),
    ] {
        s.cuboid(Frame::default(), v(x, h / 2.0, -5.2), v(w, h, 1.2), col);
        for k in 0..3 {
            s.cuboid(
                Frame::default(),
                v(x - w * 0.28 + k as f64 * w * 0.28, h * 0.58, -4.58),
                v(0.36, 0.5, 0.06),
                0xffd58a,
            );
        }
    }
    // Floodlight poles with warm lamps.
    for x in [-5.5f64, 8.0] {
        s.tube(
            v(x, 0.0, -4.0),
            v(x, 4.8, -4.0),
            0.06,
            0.045,
            0x2d3138,
            6,
            1.0,
        );
        s.cuboid(
            Frame::default(),
            v(x, 4.9, -4.0),
            v(0.9, 0.28, 0.35),
            0xffe2a8,
        );
    }
    goal(s, 2.4, -1.05);
}

fn lollo_root(t: f64) -> V {
    let run = smooth(0.15, 4.55, t);
    let x = -2.25 + 1.45 * run;
    let z = 0.85 - 0.18 * smooth(4.6, 5.2, t);
    v(x, 0.0, z)
}

fn lollo_pose(t: f64) -> Pose {
    let neutral = Pose::neutral();
    let run = walk_pose(t * 3.0, 0.0, t > 0.12 && t < 4.55);
    let mut run_pose = run;
    run_pose.joints.spine_pitch = 0.20;
    run_pose.head_pitch = -0.04;
    run_pose.expression = Expression::Neutral;
    // Plant: draw the right leg back, left foot planted, arms out.
    let mut plant = Pose::neutral();
    plant.pelvis_h_frac = 0.46;
    plant.joints.hip_l = 0.28;
    plant.joints.knee_l = 0.22;
    plant.joints.hip_r = -0.78;
    plant.joints.knee_r = 1.18;
    plant.joints.spine_pitch = 0.18;
    plant.joints.shoulder_l_pitch = 0.55;
    plant.joints.shoulder_l_roll = -0.45;
    plant.joints.elbow_l = 0.45;
    plant.joints.shoulder_r_pitch = 0.50;
    plant.joints.shoulder_r_roll = 0.45;
    plant.joints.elbow_r = 0.40;
    plant.expression = Expression::Neutral;
    // Kick: right leg swings through, left arm forward, torso opens.
    let mut kick = Pose::neutral();
    kick.pelvis_h_frac = 0.48;
    kick.joints.hip_l = 0.10;
    kick.joints.knee_l = 0.16;
    kick.joints.hip_r = 1.22;
    kick.joints.knee_r = 0.08;
    kick.joints.spine_pitch = -0.10;
    kick.joints.shoulder_l_pitch = 1.25;
    kick.joints.shoulder_l_roll = -0.35;
    kick.joints.elbow_l = 0.30;
    kick.joints.shoulder_r_pitch = 0.35;
    kick.joints.shoulder_r_roll = 0.75;
    kick.joints.elbow_r = 0.55;
    kick.head_pitch = 0.06;
    kick.expression = Expression::Happy;
    // Follow through: leg high, arms balance.
    let mut follow = kick;
    follow.joints.hip_r = 0.95;
    follow.joints.knee_r = 0.28;
    follow.joints.shoulder_l_pitch = 0.85;
    follow.joints.shoulder_r_roll = 0.65;
    follow.bob = 0.04;
    let mut p = transition(&run_pose, &plant, t, 4.55, 4.95);
    p = transition(&p, &kick, t, 5.22, 5.62);
    p = transition(&p, &follow, t, 5.72, 6.35);
    let settle = sample(Clip::Idle, t, 0.7);
    p = transition(&p, &settle, t, 6.85, 7.45);
    p.expression = if t > 5.3 {
        Expression::Happy
    } else {
        p.expression
    };
    if t < 0.3 {
        p = transition(&neutral, &p, t, 0.0, 0.3);
    }
    p
}

fn ball_shot0(t: f64) -> V {
    let rest = v(-0.42, 0.12, 0.62);
    if t < 5.35 {
        return rest;
    }
    let u = ((t - 5.35) / 1.75).clamp(0.0, 1.15);
    let end = v(2.35, 1.15, -0.55);
    let mut p = rest.lerp(end, u);
    p.y += (PI * u.clamp(0.0, 1.0)).sin() * 0.42;
    p
}

fn ball_shot1(t: f64) -> V {
    // Incoming cross from the left, arriving at Andy's right glove at 2.15s.
    let catch_t = 2.15;
    if t < catch_t {
        let u = (t / catch_t).clamp(0.0, 1.0);
        let start = v(-0.15, 1.10, 0.25);
        let end = v(2.82, 1.42, 0.05);
        let mut p = start.lerp(end, smooth(0.0, 1.0, u));
        p.y += (PI * u).sin() * 0.38;
        return p;
    }
    let root = andy_root(t);
    let hold = if t < 4.25 {
        root + v(0.18, 1.28, 0.30)
    } else {
        let u = smooth(4.25, 5.1, t);
        let bounce = 0.035 * ((t - 5.1) * 3.2).sin().max(0.0);
        (root + v(0.18, 1.28, 0.30)).lerp(root + v(0.16, 2.02, 0.12), u) + v(0.0, bounce, 0.0)
    };
    hold
}

fn andy_root(t: f64) -> V {
    let slide = smooth(0.7, 2.15, t);
    let angle_step = 0.10 * smooth(0.0, 0.8, t) - 0.05 * smooth(4.2, 5.0, t);
    let x = 2.35 + 0.32 * slide + angle_step;
    let z = -0.35 + 0.10 * smooth(0.7, 2.15, t);
    v(x, 0.0, z)
}

fn andy_pose(t: f64) -> Pose {
    let idle = sample(Clip::Idle, t, 0.4);
    let mut ready = Pose::neutral();
    ready.pelvis_h_frac = 0.44;
    ready.joints.hip_l = 0.35;
    ready.joints.hip_r = 0.35;
    ready.joints.knee_l = 0.55;
    ready.joints.knee_r = 0.55;
    ready.joints.spine_pitch = 0.16;
    ready.joints.shoulder_l_pitch = 0.60;
    ready.joints.shoulder_l_roll = -0.55;
    ready.joints.elbow_l = 0.85;
    ready.joints.shoulder_r_pitch = 0.60;
    ready.joints.shoulder_r_roll = 0.55;
    ready.joints.elbow_r = 0.85;
    ready.expression = Expression::Neutral;
    // Dive/save stretch: body low to the right, left arm out, right arm IK to ball.
    let mut save = Pose::neutral();
    save.pelvis_h_frac = 0.40;
    save.bob = 0.22;
    save.joints.hip_l = -0.35;
    save.joints.knee_l = 0.15;
    save.joints.hip_r = 0.55;
    save.joints.knee_r = 0.95;
    save.joints.spine_pitch = -0.22;
    save.head_pitch = -0.10;
    save.joints.shoulder_l_pitch = 2.25;
    save.joints.shoulder_l_roll = -0.30;
    save.joints.elbow_l = 0.10;
    save.expression = Expression::Surprised;
    save.mouth = 0.5;
    // Celebrate: upright, chest out, happy, left arm raised; right arm IK holds ball.
    let mut cheer = Pose::neutral();
    cheer.pelvis_h_frac = 0.50;
    cheer.joints.hip_l = 0.12;
    cheer.joints.hip_r = -0.12;
    cheer.joints.knee_l = 0.10;
    cheer.joints.knee_r = 0.10;
    cheer.joints.spine_pitch = -0.08;
    cheer.joints.shoulder_l_pitch = 2.55;
    cheer.joints.shoulder_l_roll = -0.35;
    cheer.joints.elbow_l = 0.25;
    cheer.expression = Expression::Happy;
    cheer.mouth = 0.65;
    let mut p = transition(&idle, &ready, t, 0.0, 0.45);
    p = transition(&p, &save, t, 1.05, 1.95);
    p = transition(&p, &cheer, t, 4.15, 5.05);
    if t > 5.1 {
        cheer.bob = 0.075 * ((t - 5.1) * 3.4).sin().abs();
        p = cheer;
    }
    // Right arm IK: reach for the incoming ball, then keep the ball in hand.
    let root = andy_root(t) + v(0.0, p.bob, 0.0);
    let target = ball_shot1(t);
    let (sp, sr, se) = solve_right_arm_ik(
        root,
        0.0,
        andy_spec().height,
        andy_spec().build,
        p.pelvis_h_frac,
        &p.joints,
        target,
    );
    p.joints.shoulder_r_pitch = sp;
    p.joints.shoulder_r_roll = sr;
    p.joints.elbow_r = se;
    p
}

pub fn stage(s: &mut Scene, b: &mut Beat) {
    s.high = v(250.0, 176.0, 118.0);
    s.low = v(72.0, 54.0, 86.0);
    s.sun = v(-0.55, 0.40, 0.55);
    s.far_fog = 42.0;
    s.shadows = true;
    let t = b.time;
    pitch(s);
    if b.shot == 0 {
        let u = smooth(0.0, 7.5, t);
        let cam_x = -1.55 + 1.25 * u;
        let look_x = -1.35 + 2.15 * smooth(4.7, 7.4, t);
        s.camera(
            v(cam_x, 1.58 - 0.06 * u, 4.85 - 0.35 * u),
            v(look_x, 0.98, 0.55),
            34.0,
        );
        if s.empty {
            return;
        }
        let root = lollo_root(t);
        let pose = lollo_pose(t);
        let _sk = draw_character(s, &lollo_spec(), root, PI / 2.0, &pose, t);
        ball(s, ball_shot0(t), 0.115);
    } else {
        let u = smooth(0.0, 7.5, t);
        s.camera(
            v(2.05 + 0.10 * u, 1.55 - 0.08 * u, 4.45 - 0.55 * u),
            v(2.45, 1.02 + 0.08 * smooth(1.0, 2.2, t), -0.15),
            40.0,
        );
        if s.empty {
            return;
        }
        let root = andy_root(t);
        let pose = andy_pose(t);
        let sk = draw_character(s, &andy_spec(), root, 0.0, &pose, t);
        // Goalkeeper gloves.
        s.group = LEAD;
        for h in [sk.hand_l, sk.hand_r] {
            s.ball(
                Frame::default(),
                h + v(0.0, 0.0, 0.01),
                v(0.075, 0.075, 0.06),
                0xf1f5f9,
                Basis::default(),
                8,
            );
        }
        ball(s, ball_shot1(t), 0.115);
    }
}

pub fn film() -> Film {
    Film {
        fps: 30,
        shots: vec![
            Shot::new("Lollo tiro", 225, stage),
            Shot::new("Andy parata", 225, stage),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn football_rig_is_fifteen_seconds_with_two_shots() {
        let f = film();
        assert_eq!(f.total(), 450);
        assert_eq!(f.shots.len(), 2);
        let mut s = Scene::new(false);
        stage(&mut s, &mut f.beat(60).unwrap());
        assert!(!s.triangles.is_empty());
        let mut s = Scene::new(false);
        stage(&mut s, &mut f.beat(300).unwrap());
        assert!(!s.triangles.is_empty());
    }
}
