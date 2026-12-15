use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Benchmark recreation of "Spacetime Art - From a Cloud to a Black Hole"
// (vertical 360x640, 30 fps, 76.8 s). See docs/BENCHMARK.md for the
// shot-by-shot mapping and the known differences (flat-shaded primitives
// instead of volumetrics, hard cuts instead of dissolves, burned subtitle
// titles instead of designed on-screen text).
//
// One continuous stage function driven by global film time: a particle
// disk forms around a star, planets grow on orbits, a collision shot, an
// orbit/galaxy pull-back, a black hole with a tidal disruption stream, and
// a second cloud collapse. Hard cuts at 26.75 s and 33.25 s match the cuts
// detected in the reference by --ingest.

fn h1(i: u32) -> f64 {
    noise(i.wrapping_mul(0x9E37_79B1))
}
fn h2(i: u32) -> f64 {
    noise(i.wrapping_mul(0x85EB_CA6B).wrapping_add(0x27D4_EB2F))
}
fn h3(i: u32) -> f64 {
    noise(i.wrapping_mul(0xC2B2_AE35).wrapping_add(0x1656_67B1))
}

fn pack(c: V) -> u32 {
    let r = c.x.clamp(0.0, 255.0) as u32;
    let g = c.y.clamp(0.0, 255.0) as u32;
    let b = c.z.clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

fn mix_col(a: u32, b: u32, t: f64) -> u32 {
    pack(rgb(a).lerp(rgb(b), t.clamp(0.0, 1.0)))
}

/// Camera keys: (time_s, eye, look, lens_mm), lerped between neighbours.
fn cam_at(keys: &[(f64, V, V, f64)], t: f64) -> (V, V, f64) {
    if t <= keys[0].0 {
        return (keys[0].1, keys[0].2, keys[0].3);
    }
    for w in keys.windows(2) {
        if t <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-6);
            let u = (t - w[0].0) / span;
            return (
                w[0].1.lerp(w[1].1, u),
                w[0].2.lerp(w[1].2, u),
                w[0].3 + (w[1].3 - w[0].3) * u,
            );
        }
    }
    let last = keys[keys.len() - 1];
    (last.1, last.2, last.3)
}

const DISK_N: u32 = 2000;
const STAR_N: u32 = 110;

fn disk_particle(i: u32, t: f64) -> (V, f64, u32) {
    let peaks = [0.72f64, 1.2, 1.85, 2.7, 3.4, 4.0];
    let bucket = h1(i);
    let mut r = if bucket < 0.52 {
        let pk = peaks[(h2(i) * peaks.len() as f64) as usize % peaks.len()];
        pk * (0.90 + 0.20 * h3(i))
    } else {
        0.5 + 4.0 * bucket.powf(1.6)
    };
    let a0 = h2(i) * 2.0 * PI;
    // Cloud state: puffed sphere-ish cloud. Flat state: thin disk.
    let flat = smooth(2.0, 7.0, t);
    let cloud_r = r * 1.5;
    let cloud_a = a0 * 1.7 + 0.4;
    let cloud_y = (h3(i) * 2.0 - 1.0) * (0.7 + r * 0.32);
    let cloud = v(cloud_a.cos() * cloud_r, cloud_y, cloud_a.sin() * cloud_r);
    // Disk spin, inner particles faster.
    let omega = 0.25 / (1.0 + r);
    let mut a = a0 + t * omega;
    // Galaxy phase: two-arm spiral shear.
    let spiral = smooth(40.0, 56.0, t);
    // Two-arm offset only as the spiral forms; h2 already set a0, so the
    // arm choice must use an independent hash or half the disk vanishes.
    if h3(i) >= 0.5 {
        a += PI * spiral;
    }
    a -= spiral * 0.85 * (r - 1.0).max(0.0);
    // Black-hole phase: the disk is pulled into an accretion ring.
    let bh = smooth(57.0, 62.0, t);
    let back = smooth(69.0, 72.5, t);
    let r_bh = r * (1.0 - 0.62 * bh);
    r = r_bh * (1.0 - back) + r * 0.8 * back;
    let disk_y = (h3(i) - 0.5) * 0.55 * (0.5 + r * 0.10) * (1.0 - 0.7 * bh);
    let disk = v(a.cos() * r, disk_y, a.sin() * r);
    let pos = cloud.lerp(disk, flat);
    let size = (0.014 + 0.026 * h2(i)) * if r < 1.4 { 1.25 } else { 1.0 };
    let warm = (r < 1.4 && h3(i) < 0.75) || h3(i) < 0.16;
    let col = if warm {
        if h3(i) < 0.4 { 0xfff3d0 } else { 0xffc27a }
    } else if h3(i) < 0.62 {
        0xf4f8ff
    } else {
        0xcfe0f2
    };
    (pos, size, col)
}

struct Planet {
    r: f64,
    size: f64,
    col: u32,
    appear: f64,
    phase: f64,
    ring: bool,
}

const PLANETS: [Planet; 7] = [
    Planet {
        r: 0.72,
        size: 0.09,
        col: 0xd8b06a,
        appear: 23.0,
        phase: 0.7,
        ring: false,
    },
    Planet {
        r: 1.0,
        size: 0.10,
        col: 0x6fa8d8,
        appear: 23.5,
        phase: 2.4,
        ring: false,
    },
    Planet {
        r: 1.45,
        size: 0.08,
        col: 0xc1663a,
        appear: 20.0,
        phase: 4.1,
        ring: false,
    },
    Planet {
        r: 2.0,
        size: 0.16,
        col: 0xd8b58a,
        appear: 11.0,
        phase: 1.2,
        ring: false,
    },
    Planet {
        r: 2.9,
        size: 0.13,
        col: 0xcbb490,
        appear: 15.0,
        phase: 5.0,
        ring: true,
    },
    Planet {
        r: 3.9,
        size: 0.11,
        col: 0x7fb8c8,
        appear: 16.0,
        phase: 3.3,
        ring: false,
    },
    Planet {
        r: 5.2,
        size: 0.10,
        col: 0x4a6fd8,
        appear: 19.0,
        phase: 0.2,
        ring: false,
    },
];

fn planet_angle(p: &Planet, t: f64) -> f64 {
    p.phase + t * 0.55 / p.r.powf(1.5)
}

fn planet_pos(p: &Planet, t: f64) -> V {
    let a = planet_angle(p, t);
    v(a.cos() * p.r, 0.0, a.sin() * p.r)
}

/// Spacetime grid plane with a funnel dimple at the centre.
fn grid_plane(s: &mut Scene, depth: f64, y0: f64, bright: bool) {
    let cells = 56i32;
    let half = 26.0f64;
    let step = 2.0 * half / cells as f64;
    let cell_col = |ix: i32, iz: i32| -> u32 {
        let even = (ix + iz).rem_euclid(2) == 0;
        match (even, bright) {
            (true, true) => 0x25334a,
            (false, true) => 0x233044,
            (true, false) => 0x1d283c,
            (false, false) => 0x1b2538,
        }
    };
    let y_at = |x: f64, z: f64| y0 - depth * (-(x * x + z * z) / 16.0).exp();
    s.group = GROUND;
    for ix in -cells / 2..cells / 2 {
        for iz in -cells / 2..cells / 2 {
            let x0 = ix as f64 * step;
            let z0 = iz as f64 * step;
            let x1 = x0 + step;
            let z1 = z0 + step;
            s.quad(
                v(x0, y_at(x0, z0), z0),
                v(x1, y_at(x1, z0), z0),
                v(x1, y_at(x1, z1), z1),
                v(x0, y_at(x0, z1), z1),
                cell_col(ix, iz),
            );
        }
    }
}

fn ball_at(s: &mut Scene, p: V, rad: f64, col: u32, n: i32) {
    if rad > 0.004 {
        s.ball(
            Frame::default(),
            p,
            v(rad, rad, rad),
            col,
            Basis::default(),
            n,
        );
    }
}

fn trail_arc(
    s: &mut Scene,
    centre: V,
    r: f64,
    angle: f64,
    span: f64,
    n: usize,
    size: f64,
    col: u32,
) {
    for j in 0..n {
        let back = j as f64 / n as f64;
        let a = angle - back * span;
        let sz = size * (1.0 - 0.7 * back);
        ball_at(s, centre + v(a.cos() * r, 0.0, a.sin() * r), sz, col, 4);
    }
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    let now = t.seconds;
    s.sun = v(-0.45, 0.75, 0.5);
    // Finale lightens the sky as the new cloud glows.
    let dawn = smooth(71.0, 76.0, now);
    let bh_dark = smooth(56.0, 61.0, now) * (1.0 - smooth(69.0, 73.0, now));
    s.high = rgb(0x1d2a44)
        .lerp(rgb(0x7e93a8), dawn)
        .lerp(rgb(0x0a1220), bh_dark * 0.7);
    s.low = rgb(0x3d4e68)
        .lerp(rgb(0xaebccb), dawn)
        .lerp(rgb(0x111c2e), bh_dark * 0.7);
    s.far_fog = 70.0 - 45.0 * dawn;

    if t.shot == 0 {
        let keys: [(f64, V, V, f64); 5] = [
            (0.0, v(0.0, 2.2, 11.5), v(0.0, -0.2, 0.0), 30.0),
            (3.0, v(0.0, 2.6, 10.5), v(0.0, 0.0, 0.0), 32.0),
            (10.0, v(0.0, 5.2, 9.2), v(0.0, -0.2, 0.0), 34.0),
            (20.0, v(0.0, 6.6, 8.6), v(0.0, -0.3, 0.0), 36.0),
            (26.75, v(0.0, 7.6, 8.2), v(0.0, -0.3, 0.0), 37.0),
        ];
        let (eye, look, lens) = cam_at(&keys, now);
        s.camera(eye, look, lens);
    } else if t.shot == 1 {
        let keys: [(f64, V, V, f64); 2] = [
            (26.75, v(0.9, 1.4, 7.5), v(0.15, 0.1, 0.0), 30.0),
            (33.25, v(0.4, 2.2, 8.5), v(0.05, 0.2, 0.0), 30.0),
        ];
        let (eye, look, lens) = cam_at(&keys, now);
        s.camera(eye, look, lens);
    } else {
        let keys: [(f64, V, V, f64); 8] = [
            (33.25, v(0.0, 3.8, 9.5), v(0.0, 0.0, 0.0), 32.0),
            (42.0, v(0.0, 5.8, 8.6), v(0.0, 0.0, 0.0), 34.0),
            (50.0, v(0.0, 8.5, 7.4), v(0.0, 0.0, 0.0), 36.0),
            (58.0, v(0.0, 9.5, 6.6), v(0.0, 0.0, 0.0), 38.0),
            (62.0, v(0.0, 3.0, 5.8), v(0.0, -1.9, 0.0), 34.0),
            (66.0, v(2.4, 2.2, 6.2), v(0.2, -1.2, 0.0), 32.0),
            (70.0, v(0.0, 8.5, 11.0), v(0.0, -0.8, 0.0), 32.0),
            (76.9, v(0.0, 10.5, 13.0), v(0.0, -0.8, 0.0), 33.0),
        ];
        let (eye, look, lens) = cam_at(&keys, now);
        s.camera(eye, look, lens);
    }

    // Funnel depth: shallow dimple, deep well at the black hole, back up.
    let bh_deep = smooth(57.0, 62.0, now);
    let back_up = smooth(69.0, 73.0, now);
    let depth = (0.7 + 4.8 * bh_deep - 4.3 * back_up).max(0.5);

    if t.shot == 1 {
        // Collision scene: faint plane far below, impact core and stream.
        grid_plane(s, 0.3, -2.8, false);
        s.group = FX;
        for a in 0..40u32 {
            let th = a as f64 / 40.0 * 2.0 * PI + now * 0.05;
            let p = v(
                th.cos() * 4.6,
                1.6 + 0.35 * (a as f64).sin(),
                th.sin() * 4.6 - 1.5,
            );
            ball_at(s, p, 0.03, 0x8fa8c4, 4);
        }
        let spin = (now - 26.75) * 0.12;
        let wob = |x: f64, z: f64| {
            let (c, sn) = (spin.cos(), spin.sin());
            v(x * c - z * sn, 0.0, x * sn + z * c)
        };
        s.group = LEAD;
        ball_at(s, v(0.1, 0.2, 0.0), 0.68, 0xffcf8a, 32);
        ball_at(s, v(0.78, 0.42, 0.3), 0.34, 0x7fb2e0, 12);
        ball_at(s, v(0.15, -0.55, 0.3), 0.16, 0xe08a3c, 8);
        for j in 0..60u32 {
            let a = j as f64 / 60.0 * 2.0 * PI + now * 0.3;
            let gp = v(0.1, 0.2, 0.0) + v(a.cos() * 0.95, a.sin() * 0.95 * 0.4, a.sin() * 0.95);
            ball_at(s, gp, 0.035, 0xffe2b0, 4);
        }
        s.group = FX;
        for i in 0..420u32 {
            let u = h1(i);
            // Quadratic bezier from the impact up-left, then down the tail.
            let p0 = v(0.1, 0.2, 0.0);
            let p1 = v(-3.0, 3.4, -0.4);
            let p2 = v(1.8, -3.2, 0.6);
            let a = p0.lerp(p1, u);
            let b = p1.lerp(p2, u);
            let mut p = a.lerp(b, u);
            let spread = 0.12 + 0.7 * u;
            p = p + v(
                (h2(i) - 0.5) * spread,
                (h3(i) - 0.5) * spread,
                (h2(i) - 0.5) * spread,
            );
            let rot = wob(p.x - 0.1, p.z);
            let pos = v(0.1 + rot.x, p.y, rot.z);
            let col = if h3(i) < 0.45 {
                0xfff3d0
            } else if h3(i) < 0.8 {
                0xffc27a
            } else {
                0xf4f8ff
            };
            ball_at(s, pos, 0.035 + 0.075 * (1.0 - u), col, 4);
        }
        return;
    }

    grid_plane(s, depth, 0.0, bh_deep < 0.5);

    // Distant stars.
    s.group = BACKDROP;
    for i in 0..STAR_N {
        let th = h1(i + 9000) * 2.0 * PI;
        let y = 6.0 + 40.0 * h2(i + 9000);
        let rad = 42.0 + 14.0 * h3(i + 9000);
        ball_at(s, v(th.cos() * rad, y, th.sin() * rad), 0.22, 0xcfe0f2, 4);
    }

    // The star: dull red ember first, then bright sun, then the galactic
    // core, swallowed at the black hole, reborn in the finale.
    let ignite = smooth(2.5, 5.0, now);
    let bh_swallow = smooth(58.0, 62.0, now);
    let reborn = smooth(69.0, 73.0, now);
    let sun_vis = (1.0 - bh_swallow)
        * if now < 69.0 {
            1.0
        } else {
            0.18 + 0.55 * reborn
        };
    let sun_r = (0.12 + 0.20 * ignite) * sun_vis;
    let sun_y = -depth * 0.15;
    if sun_r > 0.08 && t.shot != 1 {
        s.group = FX;
        for j in 0..44u32 {
            let a = j as f64 / 44.0 * 2.0 * PI + now * 0.5;
            let rr = sun_r * (1.7 + 0.35 * h1(j + 3000));
            let pos = v(a.cos() * rr, sun_y + a.sin() * rr * 0.18, a.sin() * rr);
            ball_at(s, pos, 0.025 + 0.02 * h2(j + 3000), 0xffe9b8, 4);
        }
    }
    s.group = LEAD;
    ball_at(
        s,
        v(0.0, sun_y, 0.0),
        sun_r.max(0.001),
        mix_col(0xb84a22, 0xffdf94, ignite),
        32,
    );

    // Particle disk / cloud / spiral / accretion ring, one system. The
    // disk follows the sun early and the black hole centre in that phase.
    let bh_disk = smooth(57.0, 62.0, now) * (1.0 - smooth(69.0, 72.5, now));
    let disk_y_off = sun_y * 0.4 * (1.0 - bh_disk) + (-depth * 0.45) * bh_disk;
    let orbit_dust = if t.shot == 2 {
        smooth(33.25, 35.0, now) * (1.0 - smooth(41.0, 44.0, now))
    } else {
        0.0
    };
    let dust_scale = (1.0 - 0.85 * orbit_dust) * (1.0 - 0.65 * bh_disk);
    s.group = FX;
    for i in 0..DISK_N {
        let (pos, size, col) = disk_particle(i, now);
        ball_at(s, pos + v(0.0, disk_y_off, 0.0), size * dust_scale, col, 6);
    }

    // Planets: grow in during shot 1, orbit with trails in shot 3, gone
    // once the galaxy pull-back swallows them.
    let p_grow = |p: &Planet| -> f64 {
        let g1 = smooth(p.appear, p.appear + 1.2, now) * (1.0 - smooth(24.5, 26.5, now));
        let g3 = smooth(33.25, 34.25, now) * (1.0 - smooth(40.0, 45.0, now));
        (if t.shot == 0 { g1 } else { g3 }).clamp(0.0, 1.0)
    };
    for p in &PLANETS {
        let grow = p_grow(p);
        if grow <= 0.01 {
            continue;
        }
        let pos = planet_pos(p, now);
        s.group = LEAD;
        ball_at(s, pos, p.size * grow, p.col, 16);
        if p.ring {
            s.group = FX;
            for j in 0..26u32 {
                let a = j as f64 / 26.0 * 2.0 * PI + now * 0.4;
                let rp = p.size * 2.1 * grow;
                let off = v(a.cos() * rp, a.sin() * rp * 0.32, a.sin() * rp);
                ball_at(s, pos + off, 0.02, 0xd8c9a8, 4);
            }
        }
    }
    // Orbit trails and dotted orbit rings, shot 3 opening.
    let orbit_amt = smooth(33.25, 34.0, now) * (1.0 - smooth(40.0, 42.5, now));
    if t.shot == 2 && orbit_amt > 0.01 {
        s.group = FX;
        for p in &PLANETS {
            let a = planet_angle(p, now);
            trail_arc(s, O, p.r, a, 1.5, 22, 0.022, 0xbdd2e8);
        }
        for (ring_r, _) in [(0.72f64, 0), (1.2, 1), (1.85, 2), (2.7, 3)] {
            for j in 0..64u32 {
                let a = j as f64 / 64.0 * 2.0 * PI;
                ball_at(
                    s,
                    v(a.cos() * ring_r, 0.02, a.sin() * ring_r),
                    0.014,
                    0x8fb8dd,
                    4,
                );
            }
        }
    }

    // Observed and predicted orbit arcs over the galaxy disk.
    let arc_amt = smooth(44.0, 47.0, now) * (1.0 - smooth(56.0, 59.0, now));
    if arc_amt > 0.01 {
        s.group = FX;
        for r in [1.4f64, 2.2, 3.1, 4.2] {
            let obs_a = 1.35 + (r - 1.4) * 0.12 + now * 0.008;
            let pred_a = obs_a + 0.85;
            trail_arc(s, O, r, obs_a, 1.9, 28, 0.03, 0xfff2df);
            trail_arc(s, O, r, pred_a, 1.9, 28, 0.03, 0xffb35c);
            ball_at(
                s,
                v(obs_a.cos() * r, 0.08, obs_a.sin() * r),
                0.07,
                0xffffff,
                6,
            );
            ball_at(
                s,
                v(pred_a.cos() * r, 0.08, pred_a.sin() * r),
                0.07,
                0xffc27a,
                6,
            );
        }
    }

    // Black hole: dark core, tilted accretion ring of hot particles, and
    // three fast streakers with short trails.
    let bh_amt = smooth(59.0, 62.5, now) * (1.0 - smooth(68.5, 70.5, now));
    if bh_amt > 0.01 {
        let centre = v(0.0, -depth * 0.45, 0.0);
        s.group = LEAD;
        ball_at(s, centre, 0.5 * bh_amt, 0x000000, 32);
        s.group = FX;
        for j in 0..120u32 {
            let a = j as f64 / 120.0 * 2.0 * PI + now * 0.9;
            let rr = 1.05 + 0.16 * (h1(j + 7000) - 0.5);
            let hot = 0.5 + 0.5 * a.cos();
            let col = mix_col(0x9a5a28, 0xffe2b0, hot);
            let p = centre
                + v(a.cos() * rr, a.sin() * rr * 0.12, a.sin() * rr)
                + v(0.0, (h2(j + 7000) - 0.5) * 0.12, 0.0);
            ball_at(s, p, (0.07 + 0.06 * h3(j + 7000)) * bh_amt, col, 4);
        }
        for (orr, spd, phase) in [(1.3f64, 1.4f64, 0.0f64), (1.7, 1.05, 2.4), (2.2, 0.8, 4.4)] {
            let a = phase + now * spd;
            for j in 0..10u32 {
                let back = j as f64 / 10.0;
                let aa = a - back * 0.9;
                let tp = centre + v(aa.cos() * orr, aa.sin() * orr * 0.3, aa.sin() * orr);
                ball_at(s, tp, 0.03 * (1.0 - 0.7 * back) * bh_amt, 0xffd9a0, 4);
            }
            let p = centre + v(a.cos() * orr, a.sin() * orr * 0.3, a.sin() * orr);
            ball_at(s, p, 0.075 * bh_amt, 0xfff0d0, 6);
        }
        // Tidal stream: a star spirals in and stretches toward the hole.
        let tidal = smooth(65.0, 66.5, now) * (1.0 - smooth(69.5, 70.8, now));
        if tidal > 0.01 {
            let star_a = 2.2 + (now - 65.0) * 0.12;
            let star_r = 2.2 - 0.15 * (now - 65.0).max(0.0);
            let star_p = centre + v(star_a.cos() * star_r, 0.25, star_a.sin() * star_r);
            ball_at(
                s,
                star_p,
                0.22 * (1.0 - 0.5 * smooth(67.0, 70.0, now)),
                0xffe6b8,
                10,
            );
            for j in 0..160u32 {
                let u = h1(j + 5000);
                let ang = star_a + u * 2.6;
                let rad = star_r + (0.95 - star_r) * u;
                let spread = 0.06 + 0.3 * u;
                let p = centre
                    + v(
                        ang.cos() * rad + (h2(j + 5000) - 0.5) * spread,
                        0.25 * (1.0 - u) + (h3(j + 5000) - 0.5) * spread,
                        ang.sin() * rad,
                    );
                let col = if h3(j + 5000) < 0.5 {
                    0xf0984a
                } else {
                    0xffd9a0
                };
                ball_at(s, p, (0.025 + 0.04 * (1.0 - u)) * tidal.max(0.35), col, 4);
            }
        }
    }
}

pub fn film() -> Film {
    Film {
        fps: 30,
        shots: vec![
            Shot {
                name: "Cloud to planets",
                length: 802,
                stage,
            },
            Shot {
                name: "Collision",
                length: 195,
                stage,
            },
            Shot {
                name: "Orbits to black hole",
                length: 1309,
                stage,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spacetime_benchmark_is_2306_frames_at_30fps() {
        let f = film();
        assert_eq!(f.total(), 2306);
        assert_eq!(f.fps, 30);
        assert_eq!(f.beat(802).unwrap().shot, 1);
        assert_eq!(f.beat(997).unwrap().shot, 2);
    }
}
