// Template generated from IR v1 (source "renders/demo/demo-reel.mp4").
// 1920x1080, 24.00 fps, 3 shots. Tune PALETTE, SHOT_FRAMES and per-shot cameras to taste.
// Shot 1: 0.00-3.00 s, camera pans right — palette #2a3b44 #181719 #656558 #26343a
// Shot 2: 3.00-6.00 s, camera pans left — palette #272718 #373625 #767768 #454639
// Shot 3: 6.00-8.00 s, subject motion, camera locked — palette #3b4648 #6a7578 #181917 #282527
use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

const PALETTE: [u32; 4] = [0x2a3b44, 0x181719, 0x656558, 0x26343a];
const SHOT_FRAMES: [u32; 3] = [72, 72, 48];

fn set(s: &mut Scene) {
    s.group = GROUND;
    s.cuboid(
        Frame::default(),
        v(0.0, -0.1, 0.0),
        v(60.0, 0.2, 40.0),
        PALETTE[0],
    );
    s.group = SET;
    for i in 0..7 {
        let col = PALETTE[(i as usize) % PALETTE.len()];
        s.cuboid(
            Frame::default(),
            v(-9.0 + i as f64 * 3.0, 1.0, -4.0),
            v(2.0, 2.0, 1.2),
            col,
        );
        s.cuboid(
            Frame::default(),
            v(-9.0 + i as f64 * 3.0, 0.75, 3.5),
            v(2.0, 1.5, 1.2),
            col,
        );
    }
    s.group = LEAD;
    s.ball(
        Frame::default(),
        v(1.5, 1.35, 0.0),
        v(0.5, 0.5, 0.5),
        PALETTE[1 % PALETTE.len()],
        Basis::default(),
        12,
    );
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    match t.shot {
        0 => {
            let e = smooth(0.0, 1.0, t.u);
            s.camera(
                v(0.000, 2.800, 9.000).lerp(v(0.000, 2.800, 9.000), e),
                v(-3.500, 1.000, 0.000).lerp(v(3.500, 1.000, 0.000), e),
                35.000,
            );
            s.group = LEAD;
            s.cuboid(
                Frame::default(),
                v(-1.176, 1.114, 3.529),
                v(3.316, 2.227, 1.604),
                PALETTE[0 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(-1.176, 3.125, 3.529),
                v(2.139, 0.934, 1.284),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(6.689, 0.611, -4.081),
                v(1.004, 1.222, 0.486),
                PALETTE[1 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(6.689, 1.715, -4.081),
                v(0.648, 0.512, 0.389),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(3.321, 0.266, 1.533),
                v(0.399, 0.532, 0.250),
                PALETTE[2 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(3.321, 0.746, 1.533),
                v(0.257, 0.223, 0.220),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(5.920, 0.276, -1.586),
                v(0.300, 0.553, 0.250),
                PALETTE[3 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(5.920, 0.776, -1.586),
                v(0.220, 0.232, 0.220),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(5.731, 0.255, 11.653),
                v(0.300, 0.510, 0.250),
                PALETTE[0 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(5.731, 0.716, 11.653),
                v(0.220, 0.214, 0.220),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(-3.473, 0.173, 2.494),
                v(0.300, 0.346, 0.250),
                PALETTE[1 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(-3.473, 0.485, 2.494),
                v(0.220, 0.145, 0.220),
                0xd9a066,
            );
        }
        1 => {
            let e = smooth(0.0, 1.0, t.u);
            s.camera(
                v(0.000, 2.800, 9.000).lerp(v(0.000, 2.800, 9.000), e),
                v(3.500, 1.000, 0.000).lerp(v(-3.500, 1.000, 0.000), e),
                35.000,
            );
            s.group = LEAD;
            s.cuboid(
                Frame::default(),
                v(-2.438, 1.134, 7.213),
                v(2.444, 2.268, 1.183),
                PALETTE[1 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(-2.438, 3.182, 7.213),
                v(1.577, 0.951, 0.946),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(2.920, 1.212, 3.103),
                v(0.529, 2.424, 0.256),
                PALETTE[2 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(2.920, 3.401, 3.103),
                v(0.341, 1.016, 0.220),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(2.763, 0.939, -0.709),
                v(1.712, 1.879, 0.828),
                PALETTE[3 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(2.763, 2.637, -0.709),
                v(1.104, 0.788, 0.663),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(0.734, 0.328, 3.364),
                v(0.556, 0.657, 0.269),
                PALETTE[0 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(0.734, 0.921, 3.364),
                v(0.358, 0.275, 0.220),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(-1.865, 0.717, -11.897),
                v(0.928, 1.434, 0.449),
                PALETTE[1 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(-1.865, 2.012, -11.897),
                v(0.599, 0.601, 0.359),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(1.304, 0.351, 3.529),
                v(0.351, 0.701, 0.250),
                PALETTE[2 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(1.304, 0.984, 3.529),
                v(0.226, 0.294, 0.220),
                0xd9a066,
            );
        }
        2 => {
            let e = smooth(0.0, 1.0, t.u);
            s.camera(
                v(0.000, 2.800, 9.000).lerp(v(0.000, 2.400, 7.200), e),
                v(0.000, 1.000, 0.000).lerp(v(0.000, 1.000, 0.000), e),
                35.000,
            );
            s.group = LEAD;
            s.cuboid(
                Frame::default(),
                v(0.016, 1.102, 3.529),
                v(3.919, 2.205, 1.896),
                PALETTE[2 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(0.016, 3.093, 3.529),
                v(2.529, 0.924, 1.517),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(-0.220, 0.425, -7.148),
                v(0.588, 0.849, 0.284),
                PALETTE[3 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(-0.220, 1.192, -7.148),
                v(0.379, 0.356, 0.228),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(5.831, 0.660, -20.416),
                v(0.840, 1.321, 0.407),
                PALETTE[0 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(5.831, 1.853, -20.416),
                v(0.542, 0.554, 0.325),
                0xd9a066,
            );
            s.cuboid(
                Frame::default(),
                v(2.158, 0.332, -18.556),
                v(2.325, 0.664, 1.125),
                PALETTE[1 % PALETTE.len()],
            );
            s.cuboid(
                Frame::default(),
                v(2.158, 0.932, -18.556),
                v(1.500, 0.279, 0.900),
                0xd9a066,
            );
        }
        _ => s.camera(v(0.0, 2.8, 9.0), v(0.0, 1.0, 0.0), 35.0),
    }
    set(s);
}

pub fn film() -> Film {
    Film {
        fps: 24,
        shots: vec![
            Shot::new("Shot 1", SHOT_FRAMES[0], stage),
            Shot::new("Shot 2", SHOT_FRAMES[1], stage),
            Shot::new("Shot 3", SHOT_FRAMES[2], stage),
        ],
    }
}
