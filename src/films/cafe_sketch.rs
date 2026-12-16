//! Cafe sketch: a 20-second two-character scene built entirely from the
//! character engine (presets, skeleton, clip library, faces). Marco orders a
//! cappuccino, Luca takes it by mistake, Marco gets angry, Luca plays
//! innocent, and both end up laughing. The cup follows Luca's hand skeleton,
//! so the gag is driven by the rig, not by scripted prop positions.
use crate::animation::{Clip, Pose, sample, transition};
use crate::character::{CharacterSpec, draw as draw_character};
use crate::face::Expression;
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

/// Dialogue script (the director's text for this sketch).
#[allow(dead_code)]
pub fn script() -> &'static str {
    "MARCO: Un cappuccino, per favore. E stavolta senza schiuma strana.\n\
     LUCA: Certo. Arriva, arriva.\n\
     MARCO: ...Luca. Quella e' la mia tazza.\n\
     LUCA: La tua? Io la stavo solo... assaggiando per sicurezza.\n\
     MARCO: Per sicurezza mia o tua?\n\
     LUCA: Della tazza. Le tazze vanno controllate.\n\
     MARCO: (ride) Sei impossibile. Il prossimo cappuccino lo paghi tu."
}

const TABLE_TOP: f64 = 0.72;
const MARCO_CUP_HOME: V = v(-0.34, TABLE_TOP, 0.32);
const LUCA_CUP_HOME: V = v(0.40, TABLE_TOP, 0.16);

fn with_expr(mut p: Pose, e: Expression) -> Pose {
    p.expression = e;
    p
}

fn marco_pose(t: f64) -> Pose {
    let talk = with_expr(sample(Clip::SitTalk, t, 0.0), Expression::Happy);
    let angry = sample(Clip::AngryPoint, t, 0.0);
    let laugh = sample(Clip::Laugh, t, 0.0);
    let p = transition(&talk, &angry, t, 11.0, 11.6);
    let mut p = transition(&p, &laugh, t, 17.0, 18.0);
    p.head_yaw = -0.28;
    p
}

fn luca_pose(t: f64) -> Pose {
    let mut listen = Pose::sitting();
    listen.expression = Expression::Innocent;
    listen.head_pitch = 0.06;
    let reach = sample(Clip::Reach, t, 1.3);
    let drink = sample(Clip::Drink, t, 1.3);
    let laugh = sample(Clip::Laugh, t, 1.3);
    let mut p = transition(&listen, &reach, t, 8.5, 10.0);
    p = transition(&p, &drink, t, 11.0, 12.0);
    p = transition(&p, &reach, t, 15.0, 16.2);
    p = transition(&p, &laugh, t, 16.8, 17.8);
    p.head_yaw = if t > 11.0 { 0.45 } else { 0.25 };
    p
}

fn chair(s: &mut Scene, x: f64, z: f64, yaw: f64) {
    let f = Frame::default().at(v(x, 0.0, z), ry(yaw));
    s.group = SET;
    s.cuboid(f, v(0.0, 0.46, 0.0), v(0.48, 0.05, 0.46), 0x77593d);
    s.cuboid(f, v(0.0, 0.82, -0.24), v(0.48, 0.62, 0.05), 0x8a6f4d);
    for (lx, lz) in [
        (-0.20f64, -0.18f64),
        (0.20, -0.18),
        (-0.20, 0.18),
        (0.20, 0.18),
    ] {
        s.tube(
            f.apply(v(lx, 0.0, lz)),
            f.apply(v(lx, 0.46, lz)),
            0.025,
            0.025,
            0x2e2a33,
            5,
            1.0,
        );
    }
}

fn cup(s: &mut Scene, pos: V, col: u32) {
    s.group = PROP;
    s.tube(
        pos,
        pos + v(0.0, 0.09, 0.0),
        0.045,
        0.038,
        0xf2ead8,
        10,
        1.0,
    );
    s.tube(
        pos + v(0.0, 0.082, 0.0),
        pos + v(0.0, 0.092, 0.0),
        0.037,
        0.037,
        0x4a2c17,
        10,
        1.0,
    );
    s.tube(
        pos + v(0.0, 0.01, 0.0),
        pos + v(0.0, 0.09, 0.0),
        0.047,
        0.047,
        col,
        10,
        1.0,
    );
}

fn set(s: &mut Scene) {
    s.group = SET;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.05, 0.0),
        v(30.0, 0.1, 30.0),
        0x8a6f4d,
    );
    s.cuboid(
        Frame::default(),
        v(0.0, 2.0, -3.2),
        v(14.0, 4.2, 0.2),
        0x74604a,
    );
    // Back-bar shelves with little cups and bottles.
    for (y, cols) in [
        (1.9f64, [0xc74b2e, 0xd9a03d, 0x2e6fc7, 0x3f8a4d]),
        (2.35, [0xf2ead8, 0xc74b6e, 0x2ea6a0, 0xd9d9d9]),
    ] {
        s.cuboid(
            Frame::default(),
            v(0.6, y, -3.05),
            v(4.4, 0.06, 0.3),
            0x5d4630,
        );
        for (i, col) in cols.iter().enumerate() {
            let x = -1.2 + i as f64 * 1.2;
            s.tube(
                v(x, y + 0.03, -3.05),
                v(x, y + 0.22, -3.05),
                0.07,
                0.06,
                *col,
                6,
                1.0,
            );
        }
    }
    // Menu board with coloured lines (abstract text).
    s.cuboid(
        Frame::default(),
        v(-2.6, 2.1, -3.08),
        v(1.7, 1.3, 0.06),
        0x241d18,
    );
    for i in 0..5 {
        let y = 2.55 - i as f64 * 0.22;
        let w = 1.25 - (i % 3) as f64 * 0.25;
        s.cuboid(
            Frame::default(),
            v(-2.6, y, -3.04),
            v(w, 0.07, 0.02),
            0xf2e3c8,
        );
    }
    // Pendant lamps.
    for lx in [-1.6f64, 0.0, 1.6] {
        s.tube(
            v(lx, 3.4, 0.2),
            v(lx, 2.55, 0.2),
            0.02,
            0.02,
            0x2e2a33,
            5,
            1.0,
        );
        s.ball(
            Frame::default(),
            v(lx, 2.45, 0.2),
            v(0.16, 0.13, 0.16),
            0xffd9a0,
            Basis::default(),
            8,
        );
        s.tube(
            v(lx, 2.55, 0.2),
            v(lx, 2.62, 0.2),
            0.10,
            0.13,
            0x2e6fc7,
            8,
            1.0,
        );
    }
    // Plant in the corner.
    s.tube(
        v(-3.2, 0.0, -1.6),
        v(-3.2, 0.7, -1.6),
        0.05,
        0.04,
        0x6b4a2f,
        6,
        1.0,
    );
    for (dx, dy, dz) in [
        (0.0f64, 1.0f64, 0.0f64),
        (-0.25, 0.85, 0.1),
        (0.25, 0.9, -0.08),
    ] {
        s.ball(
            Frame::default(),
            v(-3.2 + dx, dy, -1.6 + dz),
            v(0.32, 0.30, 0.32),
            0x4d7a3a,
            Basis::default(),
            8,
        );
    }
    // Round cafe table: thin top, centre leg, disc base.
    s.group = PROP;
    s.tube(
        v(0.0, TABLE_TOP - 0.035, 0.25),
        v(0.0, TABLE_TOP, 0.25),
        0.58,
        0.58,
        0x9a7a52,
        18,
        1.0,
    );
    s.tube(
        v(0.0, 0.03, 0.25),
        v(0.0, TABLE_TOP - 0.03, 0.25),
        0.055,
        0.055,
        0x2e2a33,
        8,
        1.0,
    );
    s.tube(
        v(0.0, 0.0, 0.25),
        v(0.0, 0.03, 0.25),
        0.34,
        0.30,
        0x2e2a33,
        12,
        1.0,
    );
    chair(s, -1.08, 0.25, PI / 2.0);
    chair(s, 1.08, 0.25, -PI / 2.0);
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    s.high = v(122.0, 106.0, 88.0);
    s.low = v(238.0, 218.0, 186.0);
    s.sun = v(0.45, 0.85, 0.30);
    s.far_fog = 45.0;
    let ts = t.seconds;
    match t.shot {
        0 => s.camera(v(0.0, 1.62, 4.35), v(0.0, 0.95, 0.1), 35.0),
        1 => s.camera(v(0.55, 1.5, 3.45), v(0.0, 1.0, 0.15), 42.0),
        2 => s.camera(v(0.05, 1.45, 2.05), v(0.95, 1.03, 0.25), 48.0),
        _ => {
            let e = smooth(0.0, 1.0, t.u);
            s.camera(v(-2.75, 1.62, 3.85 - 0.55 * e), v(0.0, 1.0, 0.15), 38.0)
        }
    }
    set(s);
    if s.empty {
        return;
    }
    let marco = draw_character(
        s,
        &CharacterSpec::marco(),
        v(-1.08, 0.0, 0.25),
        PI / 2.0,
        &marco_pose(ts),
        ts,
    );
    let _ = marco;
    let luca_sk = draw_character(
        s,
        &CharacterSpec::luca(),
        v(1.08, 0.0, 0.25),
        -PI / 2.0,
        &luca_pose(ts),
        ts + 1.3,
    );
    // Cups: Luca's own stays put; Marco's red cup travels with Luca's hand.
    cup(s, LUCA_CUP_HOME, 0x2e6fc7);
    let hand = luca_sk.hand_r + v(0.0, 0.02, 0.0);
    let marco_cup = if ts < 10.2 {
        MARCO_CUP_HOME
    } else if ts < 11.0 {
        MARCO_CUP_HOME.lerp(hand, smooth(10.2, 11.0, ts))
    } else if ts < 16.0 {
        hand
    } else if ts < 16.8 {
        hand.lerp(MARCO_CUP_HOME, smooth(16.0, 16.8, ts))
    } else {
        MARCO_CUP_HOME
    };
    cup(s, marco_cup, 0xc74b2e);
}

pub fn film() -> Film {
    Film {
        fps: 30,
        shots: vec![
            Shot::new("Wide", 150, stage),
            Shot::new("Two-shot", 180, stage),
            Shot::new("Luca close", 120, stage),
            Shot::new("Reaction", 150, stage),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sketch_is_twenty_seconds_and_has_dialogue() {
        let f = film();
        assert_eq!(f.total(), 600);
        assert_eq!(f.shots.len(), 4);
        assert!(script().contains("cappuccino"));
        assert!(script().contains("LUCA"));
    }
}
