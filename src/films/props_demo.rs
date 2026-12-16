use crate::anim::{Ease, Key, Prop, Track};
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Two animated props around a Sculta mesh. Build the asset first: er0s-motion-guide --assets
pub fn stage(s: &mut Scene, t: &mut Beat) {
    let a = t.seconds * 0.6;
    s.camera(v(7.0 * a.sin(), 3.0, 7.0 * a.cos()), v(0.0, 0.6, 0.0), 35.0);
    s.group = GROUND;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.1, 0.0),
        v(40.0, 0.2, 40.0),
        0xb6b3a1,
    );
    if s.empty {
        return;
    }

    // Hovering turntable: spins on Y and floats 15 cm at 0.5 Hz.
    let hero = Prop::new("assets/flange.obj", 0x557282)
        .at(v(0.0, 0.9, 0.0))
        .scale(v(0.5, 0.5, 0.5))
        .fix(rx(-PI / 2.0))
        .spin(v(0.0, 1.2, 0.0))
        .bob(0.15, 0.5);
    s.prop(&hero, t.seconds);

    // Patrol: rounded square (Catmull-Rom spline), loops every 4 s, faces the direction of travel.
    let y = 0.2;
    let path = Track::new(vec![
        Key::at(0.0, v(-3.0, y, -3.0)).ease(Ease::Linear),
        Key::at(1.0, v(3.0, y, -3.0)).ease(Ease::Linear),
        Key::at(2.0, v(3.0, y, 3.0)).ease(Ease::Linear),
        Key::at(3.0, v(-3.0, y, 3.0)).ease(Ease::Linear),
        Key::at(4.0, v(-3.0, y, -3.0)),
    ])
    .spline()
    .closed();
    let scout = Prop::new("assets/flange.obj", 0xe75a27)
        .scale(v(0.25, 0.25, 0.25))
        .fix(rx(-PI / 2.0))
        .track(path)
        .looped()
        .heading()
        .group(LEAD);
    s.prop(&scout, t.seconds);
}

pub fn film() -> Film {
    Film {
        fps: 24,
        shots: vec![Shot::new("Orbit", 96, stage)],
    }
}
