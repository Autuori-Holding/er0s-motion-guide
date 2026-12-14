use crate::anim::{Ease, Key, Prop, Track};
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Demo film: three shots over one plaza set with Sculta flange props.
// Everything is a pure function of time; frames render in any order.
fn buildings(s: &mut Scene) {
    s.group = SET;
    s.cuboid(Frame::default(), v(0.0, -0.1, 0.0), v(60.0, 0.2, 44.0), 0xb6b3a1);
    let palette = [0x557282u32, 0x8a6f4d, 0x4d6b5a, 0x71556b, 0x5a5a72];
    for gx in -5i32..=5 {
        for gz in -4i32..=4 {
            if gx.abs() <= 1 && gz.abs() <= 1 {
                continue; // plaza centre stays open
            }
            if gz >= 2 && gx <= -1 {
                continue; // wide-shot camera corridor
            }
            let h = 2.0 + (((gx * 7 + gz * 13).unsigned_abs() % 5) as f64) * 1.3;
            let col = palette[((gx * 3 + gz * 5).unsigned_abs() % 5) as usize];
            s.cuboid(
                Frame::default(),
                v(gx as f64 * 4.2, h / 2.0, gz as f64 * 4.2 - 4.0),
                v(2.6, h, 2.6),
                col,
            );
        }
    }
}

fn person(s: &mut Scene, x: f64, z: f64, yaw: f64, phase: f64, t: f64, col: u32) {
    let swing = (2.0 * PI * 0.9 * t + phase).sin() * 0.55;
    let f = Frame::default().at(v(x, 0.0, z), ry(yaw));
    s.group = LEAD;
    // Legs pivot at the hip (y 0.85) and swing in the local XZ plane.
    for (side, sign) in [(-0.12f64, 1.0f64), (0.12, -1.0)] {
        let a = swing * sign;
        let hip = f.apply(v(side, 0.85, 0.0));
        let foot = hip + f.b.apply(v(0.0, -0.85 * a.cos(), 0.85 * a.sin()));
        s.tube(hip, foot, 0.09, 0.07, 0x2e2a33, 6, 1.0);
    }
    s.cuboid(f, v(0.0, 1.18, 0.0), v(0.44, 0.68, 0.26), col);
    s.cuboid(f, v(0.0, 1.72, 0.0), v(0.30, 0.34, 0.30), 0xd9a066);
    s.cuboid(f, v(0.0, 1.92, 0.0), v(0.32, 0.10, 0.32), 0x3a2e26);
    // Arms swing opposite to the leg on the same side.
    for (side, sign) in [(-0.29f64, -1.0f64), (0.29, 1.0)] {
        let a = swing * sign;
        let shoulder = f.apply(v(side, 1.42, 0.0));
        let hand = shoulder + f.b.apply(v(0.0, -0.58 * a.cos(), 0.58 * a.sin()));
        s.tube(shoulder, hand, 0.06, 0.05, col, 6, 1.0);
    }
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    let w1x = -6.0 + 1.6 * t.seconds;
    let w2x = 5.0 - 1.1 * t.seconds;
    match t.shot {
        0 => {
            let u = t.u;
            s.camera(
                v(-10.5 + 4.5 * u, 4.2 - 1.2 * u, 11.5 - 2.5 * u),
                v(0.0, 1.0, -1.0),
                28.0,
            );
        }
        1 => {
            s.camera(v(w1x + 0.7, 1.3, 4.6), v(w1x, 1.1, 0.0), 35.0);
        }
        _ => {
            let a = t.seconds * 0.75;
            s.camera(v(5.6 * a.sin(), 2.6, 5.6 * a.cos()), v(0.0, 1.0, 0.0), 40.0);
        }
    }
    buildings(s);
    s.group = SET;
    s.cuboid(Frame::default(), v(0.0, 0.35, 0.0), v(1.4, 0.7, 1.4), 0x8a8f98);
    s.tube(v(0.0, 0.7, 0.0), v(0.0, 1.05, 0.0), 0.05, 0.05, 0x2e2a33, 6, 1.0);
    if s.empty {
        return;
    }
    let hero = Prop::new("assets/flange.obj", 0xe75a27)
        .at(v(0.0, 1.25, 0.0))
        .scale(v(0.28, 0.28, 0.28))
        .spin(v(0.0, 1.1, 0.0))
        .bob(0.08, 0.6);
    s.prop(&hero, t.seconds);
    let py = 0.55;
    let path = Track::new(vec![
        Key::at(0.0, v(-3.4, py, -2.6)).ease(Ease::Linear),
        Key::at(2.0, v(3.4, py, -2.6)).ease(Ease::Linear),
        Key::at(4.0, v(3.4, py, 2.6)).ease(Ease::Linear),
        Key::at(6.0, v(-3.4, py, 2.6)).ease(Ease::Linear),
        Key::at(8.0, v(-3.4, py, -2.6)),
    ])
    .spline()
    .closed();
    let scout = Prop::new("assets/flange.obj", 0x2ea6a0)
        .scale(v(0.16, 0.16, 0.16))
        .fix(rx(-PI / 2.0))
        .track(path)
        .looped()
        .heading()
        .group(PROP);
    s.prop(&scout, t.seconds);
    s.group = PROP;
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
    person(s, w1x, 0.0, PI / 2.0, 0.0, t.seconds, 0xc74b2e);
    person(s, w2x, -2.8, -PI / 2.0, 1.7, t.seconds, 0x2e6fc7);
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
