use crate::anim::{Ease, Key, Prop, Track};
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Demo film v2: three shots over one plaza set with Sculta flange props.
// Walk cycles are driven by travelled distance (same pose in preview and
// export), facing is independent from travel direction, and every pose is a
// pure function of time so frames render in any order.

fn buildings(s: &mut Scene) {
    s.group = SET;
    s.cuboid(Frame::default(), v(0.0, -0.1, 0.0), v(70.0, 0.2, 52.0), 0x8f8a7c);
    // South street with centre dashes.
    s.cuboid(Frame::default(), v(0.0, 0.01, 6.7), v(44.0, 0.02, 3.0), 0x55565e);
    for i in -9..=9 {
        s.cuboid(Frame::default(), v(i as f64 * 2.0, 0.03, 6.7), v(0.9, 0.02, 0.16), 0xd8c26a);
    }
    // Stepped circular plaza.
    for (r, y, col) in [(3.4f64, 0.0f64, 0x9aa0a8u32), (2.9, 0.12, 0x848b94), (2.4, 0.24, 0x9aa0a8)] {
        s.tube(v(0.0, y, 0.0), v(0.0, y + 0.12, 0.0), r, r, col, 28, 1.0);
    }
    // Paving ring tiles.
    for k in 0..28 {
        let a = 2.0 * PI * k as f64 / 28.0;
        let col = if k % 2 == 0 { 0xa8adb5 } else { 0x8f959e };
        s.cuboid(
            Frame::default().at(v(4.05 * a.sin(), 0.02, 4.05 * a.cos()), ry(a)),
            v(0.0, 0.0, 0.0),
            v(0.62, 0.04, 0.42),
            col,
        );
    }
    let palette = [0x6b7f94u32, 0x8a7a5f, 0x5f7a68, 0x7a6272, 0x646478];
    for gx in -5i32..=5 {
        for gz in -4i32..=4 {
            if gx.abs() <= 1 && gz.abs() <= 1 {
                continue; // plaza centre stays open
            }
            if gz >= 2 && gx <= -1 {
                continue; // wide-shot camera corridor
            }
            let h = 2.2 + (((gx * 7 + gz * 13).unsigned_abs() % 5) as f64) * 1.25;
            let cx = gx as f64 * 4.2;
            let cz = gz as f64 * 4.2 - 4.0;
            let col = palette[((gx * 3 + gz * 5).unsigned_abs() % 5) as usize];
            s.cuboid(Frame::default(), v(cx, h / 2.0, cz), v(2.6, h, 2.6), col);
            // Windows on the south and east faces.
            let mut wy = 1.15;
            let mut row = 0i32;
            while wy < h - 0.45 {
                for wx in [-0.8f64, 0.0, 0.8] {
                    let lit = (gx * 31 + gz * 17 + row * 7 + (wx * 10.0) as i32).rem_euclid(3) == 0;
                    let wcol = if lit { 0xffd9a0 } else { 0x2c3844 };
                    s.cuboid(Frame::default(), v(cx + wx, wy, cz + 1.32), v(0.52, 0.68, 0.06), wcol);
                    s.cuboid(Frame::default(), v(cx + 1.32, wy, cz + wx), v(0.06, 0.68, 0.52), wcol);
                }
                wy += 1.1;
                row += 1;
            }
            // Occasional rooftop tank.
            if (gx * 11 + gz * 7).rem_euclid(4) == 0 {
                s.tube(v(cx - 0.7, h, cz - 0.7), v(cx - 0.7, h + 0.9, cz - 0.7), 0.5, 0.5, 0x7a5b3d, 10, 1.0);
                s.ball(Frame::default(), v(cx - 0.7, h + 1.0, cz - 0.7), v(0.52, 0.28, 0.52), 0x5d4630, Basis::default(), 8);
            }
        }
    }
    // Trees around the plaza ring.
    let greens = [0x4d7a3au32, 0x5d8a44, 0x3f6b34];
    for (k, a) in [0.2f64, 1.1, 2.0, 2.9, 3.8, 4.7, 5.6].iter().enumerate() {
        let (x, z) = (5.3 * a.sin(), 5.3 * a.cos());
        s.tube(v(x, 0.0, z), v(x, 1.35, z), 0.09, 0.07, 0x6b4a2f, 8, 1.0);
        s.ball(Frame::default(), v(x, 1.95, z), v(0.62, 0.55, 0.62), greens[k % 3], Basis::default(), 10);
        s.ball(Frame::default().at(v(x - 0.35, 1.6, z + 0.12), Basis::default()), v(0.0, 0.0, 0.0), v(0.45, 0.4, 0.45), greens[(k + 1) % 3], Basis::default(), 8);
        s.ball(Frame::default().at(v(x + 0.38, 1.72, z - 0.18), Basis::default()), v(0.0, 0.0, 0.0), v(0.4, 0.36, 0.4), greens[(k + 2) % 3], Basis::default(), 8);
    }
    // Lamps.
    for a in [0.5f64, 1.5, 2.5, 3.5, 4.5, 5.5] {
        let (x, z) = (4.6 * a.sin(), 4.6 * a.cos());
        s.tube(v(x, 0.0, z), v(x, 2.6, z), 0.05, 0.04, 0x2e2a33, 6, 1.0);
        s.ball(Frame::default(), v(x, 2.72, z), v(0.15, 0.15, 0.15), 0xffe2a8, Basis::default(), 8);
        s.ball(Frame::default(), v(x, 2.86, z), v(0.2, 0.1, 0.2), 0x2e2a33, Basis::default(), 8);
    }
}

fn bench(s: &mut Scene, x: f64, z: f64, yaw: f64) {
    let f = Frame::default().at(v(x, 0.0, z), ry(yaw));
    s.group = SET;
    s.cuboid(f, v(0.0, 0.45, 0.0), v(1.6, 0.09, 0.45), 0x8a6f4d);
    s.cuboid(f.at(v(0.0, 0.78, -0.24), rx(-0.12)), v(0.0, 0.0, 0.0), v(1.6, 0.5, 0.07), 0x77593d);
    s.cuboid(f, v(-0.65, 0.22, 0.0), v(0.09, 0.44, 0.4), 0x2e2a33);
    s.cuboid(f, v(0.65, 0.22, 0.0), v(0.09, 0.44, 0.4), 0x2e2a33);
}

fn stall(s: &mut Scene, x: f64, z: f64, yaw: f64) {
    let f = Frame::default().at(v(x, 0.0, z), ry(yaw));
    s.group = SET;
    s.cuboid(f, v(0.0, 0.45, 0.0), v(1.8, 0.9, 0.8), 0x9a7a52);
    for (px, pz) in [(-0.85f64, -0.35f64), (0.85, -0.35), (-0.85, 0.35), (0.85, 0.35)] {
        let a = f.apply(v(px, 0.0, pz));
        let b = f.apply(v(px, 2.2, pz));
        s.tube(a, b, 0.045, 0.045, 0x5d4630, 6, 1.0);
    }
    let canopy = f.at(v(0.0, 2.24, 0.0), rx(0.16));
    for (dx, col) in [(-0.75f64, 0xf2e3c8u32), (0.0, 0xc74b2e), (0.75, 0xf2e3c8)] {
        s.cuboid(canopy, v(dx, 0.0, 0.0), v(0.74, 0.06, 1.3), col);
    }
    for (k, fx) in [-0.6f64, -0.2, 0.2, 0.6].iter().enumerate() {
        let col = [0xe75a27u32, 0xf2b33d, 0x7ac74f, 0xc74b2e][k % 4];
        s.ball(f, v(*fx, 0.98, 0.18), v(0.09, 0.09, 0.09), col, Basis::default(), 8);
    }
}

#[derive(Clone, Copy)]
enum Pose {
    Walk,
    Carry,
    Wave,
    Idle,
}

struct Actor {
    x: f64,
    z: f64,
    move_yaw: f64,
    face_yaw: f64,
    head_yaw: f64,
    dist: f64,
    speed: f64,
    phase: f64,
    col: u32,
}

fn angle_diff(from: f64, to: f64) -> f64 {
    let mut d = (to - from) % (2.0 * PI);
    if d > PI {
        d -= 2.0 * PI;
    } else if d < -PI {
        d += 2.0 * PI;
    }
    d
}

fn person(s: &mut Scene, a: &Actor, pose: Pose, t: f64) {
    let fwd = v(a.move_yaw.sin(), 0.0, a.move_yaw.cos());
    let side = v(a.move_yaw.cos(), 0.0, -a.move_yaw.sin());
    // Walk cycle from travelled distance: preview and export agree by construction.
    let phase = 2.0 * PI * a.dist / 0.82 + a.phase;
    let swing = if a.speed > 0.01 { 0.5 * phase.sin() } else { 0.0 };
    let bob = if a.speed > 0.01 {
        0.03 * (0.5 - 0.5 * (2.0 * phase).cos())
    } else {
        0.004 * (t * 0.9 + a.phase).sin()
    };
    let f = Frame::default().at(v(a.x, 0.0, a.z), ry(a.face_yaw));
    s.group = LEAD;
    for (sd, sign) in [(-0.12f64, 1.0f64), (0.12, -1.0)] {
        let ang = swing * sign;
        let hip = v(a.x, 0.0, a.z) + side * sd + v(0.0, 0.85 + bob, 0.0);
        let foot = hip + fwd * (0.85 * ang.sin()) + v(0.0, -0.85 * ang.cos(), 0.0);
        s.tube(hip, foot, 0.09, 0.07, 0x2e2a33, 6, 1.0);
    }
    s.cuboid(f, v(0.0, 1.18 + bob, 0.0), v(0.44, 0.68, 0.26), a.col);
    let head = f.at(v(0.0, 1.74 + bob, 0.0), ry(a.head_yaw - a.face_yaw));
    s.cuboid(head, v(0.0, 0.0, 0.0), v(0.30, 0.34, 0.30), 0xd9a066);
    s.cuboid(head, v(0.0, 0.20, 0.0), v(0.32, 0.10, 0.32), 0x3a2e26);
    // Face: eyes always; mouth shape follows the pose.
    s.cuboid(head, v(-0.07, 0.03, 0.155), v(0.05, 0.06, 0.02), 0x241d18);
    s.cuboid(head, v(0.07, 0.03, 0.155), v(0.05, 0.06, 0.02), 0x241d18);
    let mouth = match pose {
        Pose::Wave => (0.17f64, 0.07f64, -0.07f64),
        _ => (0.12, 0.03, -0.09),
    };
    s.cuboid(head, v(0.0, mouth.2, 0.155), v(mouth.0, mouth.1, 0.02), 0x241d18);
    let arm = |sx: f64, elbow: V, hand: V, s: &mut Scene| {
        let sh = f.apply(v(sx, 1.42 + bob, 0.0));
        let el = f.apply(elbow + v(0.0, bob, 0.0));
        let ha = f.apply(hand + v(0.0, bob, 0.0));
        s.tube(sh, el, 0.065, 0.055, a.col, 6, 1.0);
        s.tube(el, ha, 0.055, 0.045, a.col, 6, 1.0);
    };
    match pose {
        Pose::Walk => {
            for (sx, sign) in [(-0.29f64, -1.0f64), (0.29, 1.0)] {
                let sw = swing * sign;
                arm(
                    sx,
                    v(sx, 1.42 - 0.30 * sw.cos(), 0.30 * sw.sin()),
                    v(sx, 1.42 - 0.58 * sw.cos(), 0.58 * sw.sin()),
                    s,
                );
            }
        }
        Pose::Carry => {
            for sx in [-0.29f64, 0.29] {
                arm(sx, v(sx * 1.15, 1.10, 0.30), v(sx * 0.55, 0.96, 0.46), s);
            }
            s.cuboid(f, v(0.0, 1.02 + bob, 0.48), v(0.52, 0.34, 0.38), 0xa8763e);
            s.cuboid(f, v(0.0, 1.22 + bob, 0.48), v(0.56, 0.07, 0.42), 0x77593d);
        }
        Pose::Wave => {
            let w = (t * 5.2 + a.phase).sin();
            arm(0.29, v(0.42, 1.70, 0.04), v(0.46 + 0.10 * w, 2.02, 0.06 + 0.08 * w), s);
            arm(-0.29, v(-0.36, 1.14, 0.02), v(-0.34, 0.86, 0.06), s);
        }
        Pose::Idle => {
            let sway = 0.03 * (t * 0.8 + a.phase).sin();
            arm(-0.29, v(-0.36, 1.14 + sway, 0.02), v(-0.34, 0.86 + sway, 0.05), s);
            arm(0.29, v(0.36, 1.14 - sway, 0.02), v(0.34, 0.86 - sway, 0.05), s);
        }
    }
}

fn drone_track() -> Track {
    let py = 1.15;
    Track::new(vec![
        Key::at(0.0, v(-3.4, py, -2.6)).ease(Ease::Linear),
        Key::at(2.0, v(3.4, py, -2.6)).ease(Ease::Linear),
        Key::at(4.0, v(3.4, py, 2.6)).ease(Ease::Linear),
        Key::at(6.0, v(-3.4, py, 2.6)).ease(Ease::Linear),
        Key::at(8.0, v(-3.4, py, -2.6)),
    ])
    .spline()
    .closed()
}

fn cam_lerp(a: V, b: V, u: f64) -> V {
    a.lerp(b, smooth(0.0, 1.0, u))
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    s.high = v(107.0, 133.0, 165.0);
    s.low = v(233.0, 216.0, 182.0);
    s.sun = v(0.72, 0.42, 0.28);
    s.far_fog = 60.0;
    let ts = t.seconds;
    // Walker A circles the plaza; walker B carries a crate along the south street.
    let aa = ts * 0.32;
    let a_pos = v(3.6 * aa.sin(), 0.0, 3.6 * aa.cos());
    let a_yaw = (aa.cos()).atan2(-aa.sin());
    let a_dist = 3.6 * aa;
    let b_x = 5.0 - ts;
    match t.shot {
        0 => {
            let u = t.u;
            let pos = if u < 0.5 {
                cam_lerp(v(-11.0, 6.5, 12.5), v(-7.0, 3.4, 9.5), u * 2.0)
            } else {
                cam_lerp(v(-7.0, 3.4, 9.5), v(-4.6, 2.1, 7.6), (u - 0.5) * 2.0)
            };
            let look = cam_lerp(v(0.0, 1.6, -2.0), v(0.0, 1.1, 0.0), u);
            s.camera(pos, look, 26.0);
        }
        1 => {
            let fwd = v(a_yaw.sin(), 0.0, a_yaw.cos());
            let side = v(a_yaw.cos(), 0.0, -a_yaw.sin());
            let pos = a_pos + side * 3.4 - fwd * 1.2 + v(0.0, 1.9, 0.0);
            let look = a_pos + fwd * 0.7 + v(0.0, 1.15, 0.0);
            s.camera(pos, look, 35.0);
        }
        _ => {
            let e = smooth(0.0, 1.0, t.u);
            let phi = 3.6 + 2.0 * e;
            let r = 6.4 - 1.6 * e;
            let h = 3.1 - 0.9 * e;
            s.camera(v(r * phi.sin(), h, r * phi.cos()), v(0.0, 1.3, 0.0), 42.0);
        }
    }
    buildings(s);
    bench(s, -3.3, 1.8, (3.3f64).atan2(-1.8));
    bench(s, 3.3, -2.7, (-3.3f64).atan2(2.7));
    bench(s, -1.5, -4.3, (1.5f64).atan2(4.3));
    bench(s, 1.8, 4.4, (-1.8f64).atan2(-4.4));
    stall(s, 3.6, 4.4, (3.6f64).atan2(4.4) + PI);
    stall(s, -3.8, -3.4, (-3.8f64).atan2(-3.4) + PI);
    s.group = SET;
    s.cuboid(Frame::default(), v(0.0, 0.71, 0.0), v(1.4, 0.7, 1.4), 0x8a8f98);
    s.tube(v(0.0, 1.06, 0.0), v(0.0, 1.45, 0.0), 0.05, 0.05, 0x2e2a33, 6, 1.0);
    if s.empty {
        return;
    }
    let hero = Prop::new("assets/flange.obj", 0xe75a27)
        .at(v(0.0, 1.62, 0.0))
        .scale(v(0.34, 0.34, 0.34))
        .spin(v(0.0, 1.1, 0.0))
        .bob(0.05, 0.6);
    s.prop(&hero, ts);
    // Orbiting MG dots around the hero.
    for k in 0..10 {
        let a = ts * 1.3 + k as f64 * (2.0 * PI / 10.0);
        let col = if k % 2 == 0 { 0xffd9a0 } else { 0xe75a27 };
        s.ball(
            Frame::default(),
            v(0.88 * a.sin(), 1.62 + 0.10 * (ts * 2.0 + k as f64).sin(), 0.88 * a.cos()),
            v(0.06, 0.06, 0.06),
            col,
            Basis::default(),
            6,
        );
    }
    let drone = Prop::new("assets/flange.obj", 0x2ea6a0)
        .scale(v(0.16, 0.16, 0.16))
        .fix(rx(-PI / 2.0))
        .track(drone_track())
        .looped()
        .heading()
        .group(PROP);
    s.prop(&drone, ts);
    let dpos = drone_track().looped(ts).pos;
    s.group = PROP;
    s.ball(Frame::default(), dpos + v(0.0, 0.32, 0.0), v(0.09, 0.09, 0.09), 0xfff2b0, Basis::default(), 8);
    s.tube(dpos + v(0.0, 0.08, 0.0), dpos + v(0.0, 0.26, 0.0), 0.02, 0.02, 0x2e2a33, 4, 1.0);
    s.mesh(
        Frame::default(),
        "assets/flange.obj",
        v(-2.6, 0.06, 2.8),
        v(0.22, 0.22, 0.22),
        0xf2b33d,
        ry(0.6).compose(rx(-PI / 2.0)),
    );
    s.mesh(
        Frame::default(),
        "assets/flange.obj",
        v(2.6, 0.06, 2.8),
        v(0.22, 0.22, 0.22),
        0xf2b33d,
        ry(-0.6).compose(rx(-PI / 2.0)),
    );
    let centre_yaw = |x: f64, z: f64| (-x).atan2(-z);
    person(
        s,
        &Actor {
            x: a_pos.x,
            z: a_pos.z,
            move_yaw: a_yaw,
            face_yaw: a_yaw,
            head_yaw: a_yaw + 0.35 * angle_diff(a_yaw, centre_yaw(a_pos.x, a_pos.z)),
            dist: a_dist,
            speed: 1.152,
            phase: 0.0,
            col: 0xc74b2e,
        },
        Pose::Walk,
        ts,
    );
    person(
        s,
        &Actor {
            x: b_x,
            z: 3.4,
            move_yaw: -PI / 2.0,
            face_yaw: centre_yaw(b_x, 3.4),
            head_yaw: centre_yaw(b_x, 3.4),
            dist: ts,
            speed: 1.0,
            phase: 1.7,
            col: 0x2e6fc7,
        },
        Pose::Carry,
        ts,
    );
    person(
        s,
        &Actor {
            x: 2.7,
            z: 3.4,
            move_yaw: 0.0,
            face_yaw: centre_yaw(2.7, 3.4),
            head_yaw: centre_yaw(2.7, 3.4),
            dist: 0.0,
            speed: 0.0,
            phase: 0.0,
            col: 0x3f8a4d,
        },
        Pose::Wave,
        ts,
    );
    let d_face = centre_yaw(3.3, -2.7);
    person(
        s,
        &Actor {
            x: 3.3,
            z: -2.7,
            move_yaw: 0.0,
            face_yaw: d_face,
            head_yaw: d_face + 0.4 * (ts * 0.45).sin(),
            dist: 0.0,
            speed: 0.0,
            phase: 2.2,
            col: 0xd9a03d,
        },
        Pose::Idle,
        ts,
    );
}

pub fn film() -> Film {
    Film {
        fps: 24,
        shots: vec![
            Shot { name: "Wide", length: 72, stage },
            Shot { name: "Track", length: 72, stage },
            Shot { name: "Orbit", length: 48, stage },
        ],
    }
}
