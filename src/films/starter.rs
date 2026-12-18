use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Two lenses see one continuous 3D action. Replace `stage` for your film.
pub fn stage(s: &mut Scene, t: &mut Beat) {
    let x = -4.8 + 2.4 * t.seconds; // 2.4 metres per second
    let phase = (t.seconds % 0.8) / 0.8;
    let centre = v(x, 0.48 + 3.136 * phase * (1.0 - phase), 0.0);
    if t.shot == 0 {
        s.camera(v(-2.8 + 2.0 * t.u, 1.2, 7.0), v(-2.25, 1.0, 0.0), 34.0);
    } else {
        s.camera(
            v(x + 0.45, 0.46, 2.8),
            vmix(centre, v(x, 1.0, 0.0), 0.7),
            41.0,
        );
    }
    s.group = GROUND;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.1, 0.0),
        v(80.0, 0.2, 50.0),
        0xb6b3a1,
    );
    s.group = SET;
    for i in -12..=12 {
        s.cuboid(
            Frame::default(),
            v(i as f64, 1.5, -3.0),
            v(0.35, 3.0, 0.3),
            0x557282,
        );
    }
    if s.empty {
        return;
    }
    s.group = LEAD;
    s.ball(
        Frame::default(),
        centre,
        v(0.48, 0.48, 0.48),
        0xe75a27,
        rz(-x / 0.48),
        16,
    );
}

pub fn film() -> Film {
    Film {
        fps: 24,
        shots: vec![Shot::new("Wide", 48, stage), Shot::new("Track", 48, stage)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn starter_is_96_frames_at_24fps() {
        let f = film();
        assert_eq!(f.total(), 96);
        assert_eq!(f.fps, 24);
        assert_eq!(f.beat(48).unwrap().shot, 1);
    }
}
