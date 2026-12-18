//! Proof film for the two new runtimes: a skinned GLB bent by its bones, and a
//! face whose mouth follows a real WAV envelope (`crate::lipsync`).

use crate::animation::{Clip, sample};
use crate::film::{Beat, Film, Shot};
use crate::lipsync::{Mouth, mouth_curve};
use crate::math::*;
use crate::scene::*;
use std::sync::OnceLock;

fn curve() -> &'static Vec<Mouth> {
    static CURVE: OnceLock<Vec<Mouth>> = OnceLock::new();
    CURVE.get_or_init(|| {
        let bytes = std::fs::read("assets/lipsync-demo.wav").unwrap_or_default();
        mouth_curve(&bytes, 30).unwrap_or_default()
    })
}

pub fn stage(s: &mut Scene, b: &mut Beat) {
    if b.shot == 0 {
        grid(s);
        s.camera(v(2.6, 2.9, 5.6), v(0.0, 1.05, 0.0), 42.0);
        s.group = PROP;
        let swing = (b.seconds * 1.35).sin();
        let follow = (b.seconds * 1.35 + 0.9).sin();
        crate::glb::draw(
            s,
            Frame::default(),
            "fixtures/rigged-bar.glb",
            &[
                [0.0, 0.0, 0.0],
                [0.0, 0.0, swing * 0.95],
                [0.0, 0.0, follow * 0.65],
            ],
            0,
        );
    } else {
        let open = curve().get(b.local as usize).map(|m| m.open).unwrap_or(0.0);
        let mut pose = sample(Clip::Idle, b.seconds, 0.0);
        pose.mouth = open;
        s.camera(v(0.0, 1.52, 1.55), v(0.0, 1.47, 0.0), 50.0);
        s.shadows = false;
        s.group = BACKDROP;
        s.cuboid(
            Frame::default(),
            v(0.0, 1.2, -1.2),
            v(4.0, 3.2, 0.1),
            0x27303d,
        );
        s.group = LEAD;
        crate::character::draw(
            s,
            &crate::character::CharacterSpec::marco(),
            v(0.0, 0.0, 0.0),
            0.0,
            &pose,
            b.seconds,
        );
    }
}

fn grid(s: &mut Scene) {
    s.shadows = false;
    s.group = GROUND;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.06, 0.0),
        v(14.0, 0.1, 14.0),
        0x10161f,
    );
    s.group = SET;
    for i in -7..=7 {
        let k = i as f64;
        s.cuboid(
            Frame::default(),
            v(k, 0.0, 0.0),
            v(0.012, 0.006, 14.0),
            0x223144,
        );
        s.cuboid(
            Frame::default(),
            v(0.0, 0.0, k),
            v(14.0, 0.006, 0.012),
            0x223144,
        );
    }
}

pub fn film() -> Film {
    Film {
        fps: 30,
        shots: vec![
            Shot::new("Barra rigata", 90, stage),
            Shot::new("Bocca dal WAV", 90, stage),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_demo_has_two_shots_and_runs() {
        let f = film();
        assert_eq!(f.total(), 180);
        let mut s = Scene::new(false);
        stage(&mut s, &mut f.beat(0).unwrap());
        assert!(!s.triangles.is_empty());
        let mut s = Scene::new(false);
        stage(&mut s, &mut f.beat(120).unwrap());
        assert!(!s.triangles.is_empty());
    }
}
