use crate::film::{Beat, Film, Shot};
use crate::math::*;
use crate::scene::*;

// Benchmark recreation of "Spacetime Art - From a Cloud to a Black Hole"
// (vertical 360x640, 30 fps, 76.87 s). See docs/BENCHMARK.md for the phase
// map. Visuals: unlit camera-facing particles, thin grid-line ribbons on a
// warped height field, layered glow billboards, the `cosmic` bloom style and
// styled ASS titles in assets/spacetime-benchmark.ass.

const TOTAL_FRAMES: u32 = 2306;
const TOTAL_SECS: f64 = TOTAL_FRAMES as f64 / 30.0;
const DISK_N: u32 = 300000;
const STAR_N: u32 = 190;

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

/// Set the high bit: the shaders skip lighting when `col >= 0x1000000`.
fn un(c: u32) -> u32 {
    0x0100_0000 | (c & 0x00ff_ffff)
}

fn dim_col(c: u32, k: f64) -> u32 {
    pack(rgb(c) * k.clamp(0.0, 1.0))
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

#[derive(Clone, Copy)]
struct View {
    fwd: V,
    right: V,
    up: V,
}

fn view_of(s: &Scene) -> View {
    let fwd = (s.look - s.cam).unit();
    let right = fwd.cross(Y).unit();
    let up = right.cross(fwd);
    View { fwd, right, up }
}

/// Tiny camera-facing billboard quad, unlit and fogged like any surface.
fn dot(s: &mut Scene, vw: &View, p: V, rad: f64, col: u32) {
    if rad <= 0.0002 || col == 0 {
        return;
    }
    let r = vw.right * rad;
    let u = vw.up * rad;
    s.quad(p - r - u, p + r - u, p + r + u, p - r + u, un(col));
}

/// Filled camera-facing ellipse. Flat colour, used as one step of a smooth
/// radial gradient: nested ellipses avoid the hard edge a single disc has.
fn disc(s: &mut Scene, vw: &View, centre: V, rx: f64, ry: f64, col: u32, seg: u32) {
    if rx <= 0.0 || ry <= 0.0 {
        return;
    }
    let c = un(col);
    let mut prev = centre + vw.right * rx;
    for j in 1..=seg {
        let a = j as f64 / seg as f64 * 2.0 * PI;
        let p = centre + vw.right * (a.cos() * rx) + vw.up * (a.sin() * ry);
        s.tri(centre, prev, p, c);
        prev = p;
    }
}

/// Smooth radial falloff: concentric filled ellipses from `outer` at the rim
/// to `inner` at the centre. Inner rings sit nearer the camera so the depth
/// test keeps them visible over the outer ones.
#[allow(clippy::too_many_arguments)]
fn soft_disc(
    s: &mut Scene,
    vw: &View,
    centre: V,
    rx: f64,
    ry: f64,
    inner: u32,
    outer: u32,
    amt: f64,
    steps: u32,
    seg: u32,
) {
    if rx <= 0.0 || ry <= 0.0 || amt <= 0.004 {
        return;
    }
    let steps = steps.max(3);
    let sep = 0.35 * rx.max(ry);
    for k in 0..steps {
        let u = k as f64 / (steps - 1) as f64;
        let rr = 1.0 - 0.92 * u;
        let a = (u.powf(1.30) * amt).clamp(0.0, 1.0);
        let col = mix_col(outer, inner, a);
        let p = centre + vw.fwd * (sep * (1.0 - u) + sep * 0.02);
        disc(s, vw, p, rx * rr, ry * rr, col, seg);
    }
}

/// Soft halo around a point: a solid gradient core inside a dusting of
/// one-pixel dots. The dust lets the fog show through the outer rim, so the
/// halo adds light instead of punching a flat hole in the haze.
fn glow(s: &mut Scene, vw: &View, centre: V, radius: f64, inner: u32, outer: u32, _steps: u32) {
    if radius <= 0.008 {
        return;
    }
    soft_disc(
        s,
        vw,
        centre,
        radius * 0.58,
        radius * 0.58,
        inner,
        mix_col(outer, inner, 0.55),
        1.0,
        16,
        40,
    );
    let focal = s.lens * 640.0 / 36.0;
    let dist = (centre - s.cam).dot(vw.fwd).max(0.1);
    let px = dist / focal;
    let r_px = radius / px;
    let inner_px = 0.55 * r_px;
    let area = PI * (r_px * r_px - inner_px * inner_px).max(4.0);
    let n = (area / 2.4) as u32;
    let n = n.clamp(260, 4200);
    for i in 0..n {
        let u = h1(i + 91_000);
        let rr = radius * (0.55 + 0.45 * u.powf(0.70));
        let a = h2(i + 91_000) * 2.0 * PI;
        let k = (1.0 - (rr / radius - 0.55) / 0.45).clamp(0.0, 1.0);
        let col = mix_col(outer, inner, k.powf(1.45));
        let p = centre
            + vw.right * (a.cos() * rr)
            + vw.up * (a.sin() * rr)
            + vw.fwd * (0.002 + 0.004 * u);
        dot(s, vw, p, px * (0.85 + 0.35 * h3(i + 92_000)), col);
    }
}

/// Soft haze patch in screen-anchored camera space: two nested gradients for
/// the body plus a light dusting of one-pixel dots for film grain.
#[allow(clippy::too_many_arguments)]
fn fog_patch(
    s: &mut Scene,
    vw: &View,
    _dist: f64,
    sx: f64,
    sy: f64,
    rx_px: f64,
    ry_px: f64,
    tint: u32,
    amt: f64,
    bg: u32,
    seed: u32,
    n: u32,
) {
    if amt <= 0.01 {
        return;
    }
    let focal = s.lens * 640.0 / 36.0;
    // Haze sits far behind the disk and the sun, so it veils the sky and the
    // outer grid without swallowing the bright foreground.
    let d = 35.0;
    let centre = s.cam
        + vw.fwd * d
        + vw.right * ((sx - 180.0) * d / focal)
        + vw.up * ((320.0 - sy) * d / focal);
    let rx = rx_px * d / focal;
    let ry = ry_px * d / focal;
    s.group = BACKDROP;
    soft_disc(
        s,
        vw,
        centre,
        rx * 1.18,
        ry * 1.10,
        tint,
        bg,
        amt * 0.76,
        64,
        64,
    );
    soft_disc(
        s,
        vw,
        centre + vw.right * (0.10 * rx) + vw.up * (0.06 * ry),
        rx * 0.66,
        ry * 0.62,
        tint,
        bg,
        (amt * 0.44).min(1.0),
        48,
        56,
    );
    let grain = (n / 3).clamp(300, 1600);
    let px = 0.62 * d / focal;
    for i in 0..grain {
        let rr = h1(i + seed * 131).powf(0.55);
        let a = h2(i + seed * 173) * 2.0 * PI;
        let fall = (1.0 - rr).powf(1.05);
        let jitter = 0.80 + 0.35 * h3(i + seed * 977);
        let col = mix_col(bg, tint, (amt * fall * jitter).clamp(0.0, 1.0));
        let p = centre
            + vw.right * (a.cos() * rr * rx)
            + vw.up * (a.sin() * rr * ry)
            + vw.fwd * ((h3(i + seed * 59) - 0.5) * d / focal);
        dot(s, vw, p, px * (0.8 + 0.5 * h3(i + seed * 37)), col);
    }
}

/// Thin diagonal mist streak across the frame (meteor-like motion line).
#[allow(clippy::too_many_arguments)]
fn streak(
    s: &mut Scene,
    vw: &View,
    bg: u32,
    dist: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    col: u32,
    amt: f64,
    seed: u32,
    n: u32,
) {
    if amt <= 0.01 {
        return;
    }
    let focal = s.lens * 640.0 / 36.0;
    let anchor = s.cam + vw.fwd * dist;
    let dr = 1.25 * dist / focal;
    s.group = FX;
    for j in 0..n {
        let u = j as f64 / (n - 1).max(1) as f64;
        let sx = x0 + (x1 - x0) * u;
        let sy = y0 + (y1 - y0) * u;
        let p = anchor
            + vw.right * ((sx - 180.0) * dist / focal)
            + vw.up * ((320.0 - sy) * dist / focal)
            + vw.fwd * (0.25 * (h1(j + seed) - 0.5));
        let k = amt * (u * PI).sin().max(0.0) * (0.45 + 0.55 * h2(j + seed * 3));
        dot(s, vw, p, dr, mix_col(bg, col, k));
    }
}

/// Spiral galaxy lying on the ground plane: the camera sees it at an angle,
/// like the reference, with four brighter arms and a compact warm bulge.
#[allow(clippy::too_many_arguments)]
fn draw_galaxy(
    s: &mut Scene,
    vw: &View,
    centre: V,
    t: f64,
    radius: f64,
    vis: f64,
    bg: u32,
    _tight: f64,
    warm_core: f64,
) {
    if vis <= 0.01 || radius <= 0.01 {
        return;
    }
    s.group = FX;
    let spin = t * 0.110;

    // Diffuse stellar disc: the faint haze under the arms.
    for i in 0..52000u32 {
        let hh = h1(i + 12_000);
        let rr = radius * (0.05 + 0.95 * hh.sqrt());
        let frac = rr / radius;
        let a = h2(i + 12_010) * 2.0 * PI + spin * (1.6 - 0.7 * frac);
        let p = centre
            + X * (a.cos() * rr)
            + Z * (a.sin() * rr)
            + Y * ((h3(i + 12_020) - 0.5) * 0.050 * radius);
        let base = if h3(i + 12_030) < 0.55 {
            0x9fc0ea
        } else {
            0xdce8fa
        };
        let tw = 0.70 + 0.50 * ((t * 5.5 + i as f64 * 0.9).sin() * 0.5 + 0.5);
        let edge = (1.0 - frac).clamp(0.0, 1.0).powf(0.6);
        let k = (0.12 + 0.22 * h2(i + 12_040)) * vis * tw * edge;
        dot(
            s,
            vw,
            p,
            (0.0100 + 0.0180 * h1(i + 12_050)) * (0.6 + 0.4 * vis),
            mix_col(bg, base, k.min(1.0)),
        );
    }

    // Four spiral arms: blue-white grain, warm near the core.
    for i in 0..112000u32 {
        let hh = h1(i + 12_100);
        let rr = radius * (0.10 + 0.90 * hh.powf(0.72));
        let frac = rr / radius;
        let arm = (i % 4) as f64 * (PI * 0.5);
        let scatter = (h2(i + 12_110) - 0.5) * (0.34 + 0.30 * (1.0 - frac));
        let wind = 10.5 * frac + 0.30;
        let a = arm + wind + scatter + spin * (1.9 - 0.8 * frac);
        let p = centre
            + X * (a.cos() * rr)
            + Z * (a.sin() * rr)
            + Y * ((h3(i + 12_120) - 0.5) * 0.040 * radius);
        let hc = h3(i + 12_130);
        let base = if frac < 0.24 {
            if hc < 0.45 + 0.30 * warm_core {
                0xfff0c8
            } else {
                0xffe0a2
            }
        } else if hc < 0.30 {
            0xffeccc
        } else if hc < 0.62 {
            0xe6f0ff
        } else if hc < 0.86 {
            0xa8c6f2
        } else {
            0x7f9fd8
        };
        let tw = 0.74 + 0.42 * ((t * 6.0 + i as f64 * 1.3).sin() * 0.5 + 0.5);
        let k = ((0.72 + 0.28 * h2(i + 12_140)) * vis * (1.10 - 0.40 * frac) * tw).min(1.0);
        dot(
            s,
            vw,
            p,
            (0.0100 + 0.0160 * h1(i + 12_150).powf(1.6)) * (0.65 + 0.35 * vis),
            mix_col(bg, base, k),
        );
    }

    // Compact warm bulge.
    for i in 0..20000u32 {
        let hh = h1(i + 12_200);
        let rr = radius * 0.32 * hh.sqrt();
        let a = h2(i + 12_210) * 2.0 * PI + spin * 2.2;
        let p = centre
            + X * (a.cos() * rr)
            + Z * (a.sin() * rr)
            + Y * ((h3(i + 12_220) - 0.5) * 0.020 * radius * 2.0);
        let base = if h3(i + 12_230) < 0.40 {
            0xfff0c0
        } else if h3(i + 12_230) < 0.75 {
            0xffd694
        } else {
            0xf0b070
        };
        let k = ((0.50 + 0.40 * h2(i + 12_240)) * vis * (0.60 + 0.40 * warm_core)).min(1.0);
        dot(
            s,
            vw,
            p,
            (0.0100 + 0.0150 * h1(i + 12_250)) * (0.7 + 0.3 * vis),
            mix_col(bg, base, k),
        );
    }

    // Bright sparks give the arms the crisp specks the reference shows.
    for i in 0..4200u32 {
        let hh = h1(i + 12_300);
        let rr = radius * (0.16 + 0.80 * hh.powf(0.85));
        let frac = rr / radius;
        let arm = (i % 4) as f64 * (PI * 0.5);
        let wind = 10.5 * frac + 0.30;
        let a = arm + wind + (h2(i + 12_310) - 0.5) * 0.30 + spin * (1.9 - 0.8 * frac);
        let p = centre + X * (a.cos() * rr) + Z * (a.sin() * rr) + Y * (-0.01);
        let tw = 0.60 + 0.40 * ((t * 7.0 + i as f64 * 2.1).sin() * 0.5 + 0.5);
        dot(
            s,
            vw,
            p,
            (0.006 + 0.005 * h3(i + 12_320)) * (0.7 + 0.3 * vis),
            mix_col(bg, 0xfff2dc, (0.60 * vis * tw).min(1.0)),
        );
    }
    s.group = FX;
    soft_disc(
        s,
        vw,
        centre + vw.fwd * 0.10,
        0.150 * radius * (0.6 + 0.4 * vis),
        0.130 * radius * (0.6 + 0.4 * vis),
        mix_col(bg, 0xffe9b8, (0.85 * vis).min(1.0)),
        mix_col(bg, 0xf2b878, (0.45 * vis).min(1.0)),
        (0.46 * vis).min(1.0),
        48,
        40,
    );
}

/// The reference shows a dark starred band with a faint grid above the mist,
/// which the ground plane alone cannot produce once the camera looks down.
fn canopy(s: &mut Scene, vw: &View, bottom_px: f64, vis: f64) {
    if vis <= 0.01 {
        return;
    }
    let focal = s.lens * 640.0 / 36.0;
    let dist = 3.2;
    let anchor = s.cam + vw.fwd * dist;
    let px = |x: f64, y: f64| {
        anchor + vw.right * ((x - 180.0) * dist / focal) + vw.up * ((320.0 - y) * dist / focal)
    };
    let col = mix_col(0x55677f, 0x0a1220, 0.88 * vis);
    s.group = BACKDROP;
    let segs = 14usize;
    for i in 0..segs {
        let x0 = -40.0 + 440.0 * i as f64 / segs as f64;
        let x1 = -40.0 + 440.0 * (i + 1) as f64 / segs as f64;
        let yb0 = bottom_px - 10.0 * ((x0 - 180.0) / 180.0).powi(2);
        let yb1 = bottom_px - 10.0 * ((x1 - 180.0) / 180.0).powi(2);
        s.quad(
            px(x0, -40.0),
            px(x1, -40.0),
            px(x1, yb1),
            px(x0, yb0),
            un(col),
        );
    }
    let gc = mix_col(0x0a1220, 0x8ea4c0, 0.42 * vis);
    for k in 0..7 {
        let yy = 4.0 + k as f64 * 22.0;
        for j in 0..120 {
            let u = j as f64 / 119.0;
            let x = -30.0 + 420.0 * u;
            let y = yy + 9.0 * ((x - 180.0) / 180.0).powi(2);
            if y < bottom_px - 8.0 {
                dot(s, vw, px(x, y), 0.0055, gc);
            }
        }
    }
    for k in 0..9 {
        let x0 = -25.0 + k as f64 * 51.0;
        for j in 0..64 {
            let u = j as f64 / 63.0;
            let y = -10.0 + (bottom_px + 4.0) * u;
            let x = x0 + (u - 0.5) * 16.0 * ((x0 - 180.0) / 180.0);
            if y < bottom_px - 8.0 {
                dot(s, vw, px(x, y), 0.0055, gc);
            }
        }
    }
    for i in 0..220u32 {
        let x = -20.0 + 400.0 * h1(i + 15_000);
        let y = -10.0 + (bottom_px - 12.0) * h2(i + 15_000);
        let k = 0.25 + 0.55 * h3(i + 15_000);
        dot(s, vw, px(x, y), 0.006, mix_col(0x05070c, 0xcfe0ff, k * vis));
    }
}

fn ball_at(s: &mut Scene, p: V, rad: f64, col: u32, n: i32) {
    if rad > 0.003 {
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

fn warp_y(x: f64, z: f64, depth: f64, sigma: f64) -> f64 {
    -depth * (-(x * x + z * z) / (2.0 * sigma * sigma)).exp()
}

/// Curved spacetime sheet: thin light ribbons following the warped height
/// field. No filled surface is drawn, so the sky gradient and fog fill the
/// gaps and the funnel walls keep their lines visible at every depth.
#[allow(clippy::too_many_arguments)]
fn draw_grid(
    s: &mut Scene,
    depth: f64,
    sigma: f64,
    surface: u32,
    line: u32,
    line_vis: f64,
    spacing: f64,
    extent: f64,
    hw: f64,
) {
    if line_vis <= 0.01 {
        return;
    }
    let lc = mix_col(surface, line, line_vis);
    s.group = GROUND;
    let y = |x: f64, z: f64| warp_y(x, z, depth, sigma);
    let lcol = un(lc);
    let lift = 0.016;
    let segs = 230usize;
    let dstep = 2.0 * extent / segs as f64;
    let nline = (extent / spacing).floor() as i32;
    for k in -nline..=nline {
        let c = k as f64 * spacing;
        for j in 0..segs {
            let xa = -extent + j as f64 * dstep;
            let xb = xa + dstep;
            let za = c - hw;
            let zb = c + hw;
            s.quad(
                v(xa, y(xa, za) + lift, za),
                v(xb, y(xb, za) + lift, za),
                v(xb, y(xb, zb) + lift, zb),
                v(xa, y(xa, zb) + lift, zb),
                lcol,
            );
            let x0 = c - hw;
            let x1 = c + hw;
            s.quad(
                v(x0, y(x0, xa) + lift, xa),
                v(x0, y(x0, xb) + lift, xb),
                v(x1, y(x1, xb) + lift, xb),
                v(x1, y(x1, xa) + lift, xa),
                lcol,
            );
        }
    }
}

const PEAKS: [f64; 13] = [
    0.55, 0.62, 0.70, 0.79, 0.89, 1.00, 1.12, 1.26, 1.42, 1.60, 1.80, 2.03, 2.30,
];
fn disk_particle(i: u32, t: f64, spiral: f64, settle: f64) -> (V, f64, u32) {
    let b = h1(i);
    let (r, ring) = if b < 0.55 {
        // Broad rings at the reference radii, softened by a wide scatter so the
        // gaps read as fine grooves instead of hard dark bands.
        let k = (h2(i + 311) * PEAKS.len() as f64) as usize % PEAKS.len();
        let pk = PEAKS[k];
        let dr = (h3(i) - 0.5) * 0.16;
        ((pk + dr).max(0.60), 1.0)
    } else if b < 0.93 {
        let u = h2(i + 777);
        (0.66 + 4.2 * u.powf(1.65), 0.0)
    } else {
        (0.62 + 0.50 * h2(i + 555) * h2(i + 555), 0.4)
    };
    // Radius stays on its band: blending it toward a random radius erased the rings.
    let a_uniform = h2(i + 5000) * 2.0 * PI;
    let arm = if i.is_multiple_of(2) { 0.0 } else { PI };
    let spin_disk = t * 0.62 / (0.55 + r.powf(1.15));
    let spin = spin_disk * (1.0 - spiral) + t * 0.045 * spiral;
    let scatter = 0.30 + 0.80 * (1.0 - spiral);
    let a_arm = arm - 2.25 * (r - 0.45).max(0.0) + (h2(i + 5000) - 0.5) * scatter;
    let a = if spiral <= 0.001 {
        a_uniform + spin
    } else {
        // Angle interpolation via unit vectors, so the disk stays continuous.
        let (s0, c0) = (a_uniform.sin(), a_uniform.cos());
        let (s1, c1) = (a_arm.sin(), a_arm.cos());
        let ang = (s0 * (1.0 - spiral) + s1 * spiral).atan2(c0 * (1.0 - spiral) + c1 * spiral);
        ang + spin
    };
    let early = if t < 8.0 {
        1.0 - smooth(1.0, 6.9, t)
    } else {
        0.0
    };
    let loose = (1.0 - settle).clamp(0.0, 1.0).max(early);
    let collapse = if t > 69.0 && t < 73.5 {
        smooth(69.2, 72.2, t) * (1.0 - smooth(72.4, 73.2, t))
    } else {
        0.0
    };
    let mut rr = r * (1.0 - 0.31 * spiral) * (1.0 + 0.24 * loose) * (1.0 - 0.22 * collapse);
    rr = rr.max(0.58);
    let thick = 0.012 + 0.030 * r + 0.16 * loose * (0.5 + r * 0.25) + 0.012 * spiral;
    let y = (h3(i) - 0.5) * 2.0 * thick;
    let pos = v(a.cos() * rr, y, a.sin() * rr);
    let size = if ring > 0.5 {
        0.0090 + 0.0060 * h3(i + 91)
    } else if spiral > 0.3 {
        0.006 + 0.009 * h2(i + 5200)
    } else {
        0.010 + 0.014 * h2(i + 5200) * h2(i + 5200) + 0.007 * (h3(i) > 0.93) as i32 as f64
    };
    let warm_p = if spiral > 0.3 {
        (0.50 - 0.34 * rr).max(0.10)
    } else if ring > 0.5 {
        0.95 - 0.28 * (r / 2.4).min(1.0)
    } else {
        (0.58 - 0.10 * r).max(0.10)
    };
    let hc = h3(i);
    let base = if hc < warm_p {
        if hc < warm_p * 0.45 {
            0xc08a4a
        } else {
            0x8a5a2c
        }
    } else if hc < warm_p + 0.16 {
        0xfff4e2
    } else if hc < warm_p + 0.40 {
        0xe4e8ee
    } else if hc < warm_p + 0.66 {
        0xbfc9d8
    } else {
        0x8e9cb0
    };
    let shade = if ring > 0.5 {
        0.58 + 0.20 * h2(i + 71)
    } else {
        0.16 + 0.26 * h2(i + 71).powf(0.7)
    };
    (pos, size, dim_col(base, shade))
}

struct Planet {
    r: f64,
    size: f64,
    col: u32,
    appear: f64,
    phase: f64,
}

const PLANETS: [Planet; 8] = [
    Planet {
        r: 0.78,
        size: 0.068,
        col: 0xffe3a8,
        appear: 21.8,
        phase: 3.7,
    },
    Planet {
        r: 1.02,
        size: 0.088,
        col: 0x9fd0ff,
        appear: 23.0,
        phase: 5.1,
    },
    Planet {
        r: 1.32,
        size: 0.105,
        col: 0x8fd0ff,
        appear: 20.4,
        phase: 1.9,
    },
    Planet {
        r: 1.72,
        size: 0.082,
        col: 0xff9a6c,
        appear: 23.8,
        phase: 4.4,
    },
    Planet {
        r: 2.20,
        size: 0.190,
        col: 0xffdfa6,
        appear: 11.6,
        phase: 2.9,
    },
    Planet {
        r: 2.72,
        size: 0.160,
        col: 0xffdcb0,
        appear: 14.8,
        phase: 0.5,
    },
    Planet {
        r: 3.18,
        size: 0.139,
        col: 0xa8e2f2,
        appear: 16.8,
        phase: 4.0,
    },
    Planet {
        r: 3.64,
        size: 0.129,
        col: 0x78a8ff,
        appear: 18.6,
        phase: 0.9,
    },
];

fn planet_angle(p: &Planet, t: f64) -> f64 {
    p.phase + t * 0.52 / p.r.powf(1.5)
}

fn planet_pos(p: &Planet, t: f64, plane_y: f64) -> V {
    let a = planet_angle(p, t);
    v(a.cos() * p.r, plane_y, a.sin() * p.r)
}

fn draw_stars(s: &mut Scene, vw: &View, vis: f64, low: u32) {
    if vis <= 0.02 {
        return;
    }
    s.group = BACKDROP;
    for i in 0..STAR_N {
        let th = h1(i + 9000) * 2.0 * PI;
        let y = 5.0 + 44.0 * h2(i + 9000);
        let rad = 38.0 + 12.0 * h3(i + 9000);
        let p = v(th.cos() * rad, y, th.sin() * rad);
        let base = if h3(i + 400) < 0.35 {
            0xcfe0ff
        } else if h3(i + 400) < 0.6 {
            0xfff0d8
        } else {
            0x9fb8de
        };
        let k = (0.25 + 0.65 * h2(i + 500).powf(1.4)) * vis;
        dot(s, vw, p, 0.07 + 0.09 * h1(i + 800), mix_col(low, base, k));
    }
}

/// Collision shot (26.75-33.25 s): Earth, incoming Theia, impact flash,
/// debris streams and the Moon. Runs before the shared grid/sun code.
fn stage_collision(s: &mut Scene, t: f64, high: u32, low: u32) {
    s.high = rgb(high);
    s.low = rgb(low);
    s.far_fog = 46.0;
    let keys: [(f64, V, V, f64); 4] = [
        (26.75, v(0.55, 1.05, 7.4), v(0.0, 0.06, 0.0), 31.0),
        (28.25, v(0.38, 0.86, 9.2), v(0.0, 0.02, 0.0), 31.0),
        (30.2, v(0.44, 0.92, 8.4), v(0.0, 0.04, 0.0), 31.5),
        (32.9, v(0.80, 1.02, 7.0), v(0.0, 0.08, 0.0), 32.0),
    ];
    let (eye, look, lens) = cam_at(&keys, t);
    s.camera(eye, look, lens);
    let vw = view_of(s);
    let bg = low;

    // Distant nebula: fine dust and two soft haze patches.
    s.group = BACKDROP;
    let neb = v(-0.55, 0.10, -2.9);
    for i in 0..620u32 {
        let a = h1(i + 3100) * 2.0 * PI + 0.6;
        let r = 0.20 + 2.6 * h2(i + 3100).powf(1.25);
        let arm = if i % 2 == 0 { PI } else { 0.0 };
        let aa = a + arm - 0.9 * r;
        let p = neb
            + v(
                aa.cos() * r * 1.15,
                (h3(i + 3100) - 0.5) * 0.55 + aa.sin() * r * 0.16,
                aa.sin() * r * 0.55,
            );
        let base = if h3(i + 3200) < 0.55 {
            0x9f8a70
        } else {
            0x7488ad
        };
        let k = 0.12 + 0.32 * h2(i + 3300);
        dot(
            s,
            &vw,
            p,
            0.006 + 0.011 * h1(i + 3400),
            mix_col(low, base, k),
        );
    }
    fog_patch(
        s, &vw, 5.2, 40.0, 430.0, 150.0, 170.0, 0x8f9aac, 0.42, bg, 21, 2400,
    );
    fog_patch(
        s, &vw, 6.4, 300.0, 480.0, 120.0, 160.0, 0x938ba3, 0.32, bg, 22, 1800,
    );
    fog_patch(
        s, &vw, 7.6, 180.0, 640.0, 250.0, 110.0, 0x8c97aa, 0.38, bg, 23, 2200,
    );
    streak(
        s, &vw, bg, 4.4, 300.0, 60.0, 205.0, 250.0, 0xaebfd8, 0.30, 31, 46,
    );
    streak(
        s, &vw, bg, 4.8, 40.0, 260.0, 150.0, 420.0, 0x9fb2cc, 0.24, 32, 46,
    );
    streak(
        s, &vw, bg, 5.2, 210.0, 560.0, 350.0, 420.0, 0x8ea3c0, 0.22, 33, 40,
    );

    // Sun glow at the right edge, as in the reference wide shot.
    let sun_c = s.cam
        + vw.fwd * 3.0
        + vw.right * ((352.0 - 180.0) * 3.0 / (s.lens * 640.0 / 36.0))
        + vw.up * ((320.0 - 330.0) * 3.0 / (s.lens * 640.0 / 36.0));
    s.group = OVERLAY;
    soft_disc(
        s,
        &vw,
        sun_c,
        0.14,
        0.14,
        mix_col(bg, 0xfff0c0, 0.80),
        mix_col(bg, 0xffc678, 0.30),
        0.55,
        96,
        40,
    );

    // Earth: darker globe with bright cloud glints on the upper left.
    let earth = v(0.0, 0.0, 0.0);
    let er = 0.32;
    s.group = BACKDROP;
    glow(
        s,
        &vw,
        earth + vw.fwd * 0.25,
        0.82,
        mix_col(bg, 0x5b9bd6, 0.34),
        bg,
        9,
    );
    s.group = LEAD;
    ball_at(s, earth, er, 0x27577f, 36);
    s.group = FX;
    for i in 0..160u32 {
        let a = h1(i + 7100) * 2.0 * PI;
        let rr = 0.20 * h2(i + 7100).sqrt();
        let p = earth
            + vw.right * (a.cos() * rr - 0.035)
            + vw.up * (a.sin() * rr * 0.9 + 0.055)
            + vw.fwd * (0.15 + 0.05 * h3(i + 7100));
        let k = 0.35 + 0.55 * h3(i + 7200);
        dot(
            s,
            &vw,
            p,
            0.010 + 0.008 * h1(i + 7300),
            mix_col(bg, 0xdfeaf7, k),
        );
    }
    // Brown-green landmasses, as the reference globe shows.
    for i in 0..120u32 {
        let a = h1(i + 7500) * 2.0 * PI;
        let rr = 0.30 * h2(i + 7500).sqrt();
        let p = earth
            + vw.right * (a.cos() * rr + 0.015)
            + vw.up * (a.sin() * rr * 0.85 - 0.045)
            + vw.fwd * (0.14 + 0.04 * h3(i + 7500));
        let base = if h3(i + 7600) < 0.55 {
            0x5f7a52
        } else {
            0xb09a72
        };
        dot(
            s,
            &vw,
            p,
            0.012 + 0.010 * h1(i + 7700),
            mix_col(bg, base, 0.55 + 0.35 * h2(i + 7800)),
        );
    }

    // Theia approaches from the upper left and merges at ~29.6 s.
    let contact_t = 29.6;
    let contact = v(-0.42, 0.06, 0.05);
    if t < contact_t {
        let u = ((t - 26.75) / (contact_t - 26.75)).clamp(0.0, 1.0);
        let ease = u * u * (1.6 - 0.6 * u);
        let p = v(-2.55, 1.15, 0.55).lerp(contact, ease.clamp(0.0, 1.0));
        let tr = 0.21 * (1.0 - 0.25 * smooth(contact_t - 0.25, contact_t, t));
        s.group = BACKDROP;
        glow(
            s,
            &vw,
            p + vw.fwd * 0.05,
            0.30,
            mix_col(bg, 0xd8b98e, 0.24 * ease),
            bg,
            8,
        );
        s.group = LEAD;
        ball_at(s, p, tr, 0x8f9298, 18);
        // Small debris halo trailing Theia.
        s.group = FX;
        for j in 0..40u32 {
            let aa = h1(j + 700) * 2.0 * PI;
            let rr = 0.15 + 0.26 * h2(j + 700);
            let pj = p + v(
                aa.cos() * rr,
                (h3(j + 700) - 0.5) * 0.20,
                aa.sin() * rr * 0.7,
            );
            dot(s, &vw, pj, 0.0065, mix_col(bg, 0xd8c6ae, 0.55 * ease));
        }
    }

    // Impact flash and debris (only after the merge).
    let after = smooth(contact_t - 0.20, contact_t + 0.12, t);
    let flash = after * (1.0 - smooth(contact_t - 0.05, contact_t + 0.95, t));
    let fade_after = 1.0 - smooth(32.0, 32.9, t);
    if after > 0.01 {
        let dt = (t - contact_t).max(0.0);
        s.group = FX;
        if flash > 0.02 {
            let inner = mix_col(mix_col(bg, 0x2a2f3d, 1.0 - flash), 0xfff2c8, flash);
            glow(s, &vw, contact, 0.18 + 0.26 * flash, inner, bg, 10);
            glow(
                s,
                &vw,
                contact,
                0.34 + 0.36 * flash,
                mix_col(bg, 0xffdf9a, 0.50 * flash),
                bg,
                10,
            );
        }
        // Hot plume at the impact point, then the warm swirl around the left limb.
        let hot = after * (1.0 - smooth(0.2, 2.2, dt));
        if hot > 0.01 {
            glow(
                s,
                &vw,
                contact + vw.right * (-0.10) + vw.up * 0.06,
                0.30 + 0.22 * hot,
                mix_col(bg, 0xffe6b0, 0.85 * hot),
                bg,
                12,
            );
        }
        for i in 0..6000u32 {
            let hh = h1(i + 4100);
            let base_a = PI + 0.15 + (h2(i + 4100) - 0.5) * 1.5;
            let rad = (0.10
                + (0.72 * hh.powf(0.80) + 0.18 * h2(i + 4200)) * smooth(0.0, 1.6, dt).powf(0.5))
            .min(0.95);
            let swirl = -dt * (0.55 + 0.5 * h3(i + 4100)) / (0.35 + rad);
            let ang = base_a + swirl;
            let p = contact
                + vw.right * (ang.cos() * rad)
                + vw.up * (ang.sin() * rad * 0.92 + 0.05)
                + vw.fwd * ((h1(i + 4300) - 0.5) * 0.35 * rad + 0.08);
            let base = if rad < 0.34 {
                0xfff0c8
            } else if h3(i + 4500) < 0.55 {
                0xffc06a
            } else if h3(i + 4500) < 0.86 {
                0xe8933e
            } else {
                0xc4d6ec
            };
            let k = (0.58 + 0.42 * h2(i + 4600)) * after * fade_after * (1.0 - 0.22 * (rad / 1.05));
            dot(
                s,
                &vw,
                p,
                (0.007 + 0.011 * h3(i + 4700).powf(2.0)) * fade_after,
                mix_col(bg, base, k),
            );
        }
        // Fine white stream falling to the lower left.
        for i in 0..900u32 {
            let u = h1(i + 5100);
            let along = smooth(0.0, 2.6, dt) * (0.15 + 1.3 * u);
            let p = earth
                + vw.right * (-0.22 - 2.9 * along.powf(0.9))
                + vw.up * (-0.16 - 3.5 * along.powf(0.95))
                + vw.fwd * (0.25 * along)
                + vw.right * ((h2(i + 5300) - 0.5) * (0.18 + 0.55 * along))
                + vw.up * ((h3(i + 5300) - 0.5) * (0.14 + 0.50 * along));
            let k =
                (0.18 + 0.42 * h2(i + 5400)) * after * fade_after * (1.0 - smooth(2.8, 3.6, along));
            dot(
                s,
                &vw,
                p,
                0.004 + 0.006 * h1(i + 5500),
                mix_col(
                    bg,
                    if h3(i + 5600) < 0.55 {
                        0xe8f0fa
                    } else {
                        0xc4d4e6
                    },
                    k,
                ),
            );
        }
        // Bright clump where the debris ring is densest.
        glow(
            s,
            &vw,
            earth + vw.right * (-0.52) + vw.up * 0.20,
            0.42 + 0.18 * smooth(contact_t + 0.1, contact_t + 1.2, t),
            mix_col(
                bg,
                0xffd79a,
                0.58 * after * (1.0 - smooth(contact_t + 1.5, contact_t + 2.6, t)),
            ),
            bg,
            8,
        );
    }

    // Moon accretes out of the debris ring, right of Earth.
    let moon = smooth(30.3, 31.2, t);
    if moon > 0.01 {
        let drift = (t - 30.3).max(0.0) * 0.10;
        let mp = earth + vw.right * (0.78 + drift) + vw.up * (0.42 - drift * 0.4) + vw.fwd * 0.10;
        s.group = BACKDROP;
        glow(s, &vw, mp, 0.11, mix_col(bg, 0xd8d2c4, 0.32 * moon), bg, 6);
        s.group = LEAD;
        ball_at(s, mp, 0.065 * moon, 0xc9c2b6, 16);
    }
}

/// Dotted orbit ring / trail made of tiny unlit dots in the plane y = plane_y.
#[allow(clippy::too_many_arguments)]
fn dot_arc(
    s: &mut Scene,
    vw: &View,
    centre: V,
    r: f64,
    a0: f64,
    span: f64,
    n: u32,
    rad: f64,
    col: u32,
    plane_y: f64,
) {
    for j in 0..n {
        let u = j as f64 / n as f64;
        let a = a0 - span * u;
        let p = v(centre.x + a.cos() * r, plane_y, centre.z + a.sin() * r);
        let k = 1.0 - 0.65 * u;
        dot(s, vw, p, rad * (0.65 + 0.35 * k), dim_col(col, k));
    }
}

/// Dotted circle ring (orbit guides).
fn dot_ring(s: &mut Scene, vw: &View, r: f64, n: u32, rad: f64, col: u32, plane_y: f64) {
    for j in 0..n {
        let a = j as f64 / n as f64 * 2.0 * PI;
        let p = v(a.cos() * r, plane_y, a.sin() * r);
        dot(s, vw, p, rad, col);
    }
}

fn orbit_scene(s: &mut Scene, vw: &View, t: f64, plane_y: f64, bg: u32, orbit_vis: f64) {
    if orbit_vis <= 0.01 {
        return;
    }
    // Faint guide rings and glowing blue inner orbit (orbit shot only).
    if (33.0..50.0).contains(&t) {
        s.group = FX;
        for p in &PLANETS {
            dot_ring(
                s,
                vw,
                p.r,
                150,
                0.012,
                dim_col(0x9fb6d6, 0.32 * orbit_vis),
                plane_y + 0.02,
            );
        }
        // Bright blue orbit ring accent.
        for j in 0..200u32 {
            let a = j as f64 / 200.0 * 2.0 * PI;
            let p = v(a.cos() * 1.16, plane_y + 0.035, a.sin() * 1.16);
            let fl = 0.80 + 0.20 * (a * 7.0 + t * 1.4).sin();
            dot(s, vw, p, 0.018, dim_col(0x6fa6ff, 0.32 * fl * orbit_vis));
        }
    }
    // Planet growth: appear in shot 1, all present in the orbit shot 3 opening.
    for p in &PLANETS {
        let g0 = smooth(p.appear, p.appear + 1.0, t) * (1.0 - smooth(26.2, 26.75, t));
        let g2 = smooth(32.85, 33.25, t) * (1.0 - smooth(40.2, 41.8, t));
        let grow = (if t < 33.0 { g0 } else { g2 }).clamp(0.0, 1.0);
        if grow <= 0.02 {
            continue;
        }
        let pos = planet_pos(p, t, plane_y);
        let a = planet_angle(p, t);
        // Trail behind the planet (orbit shot only).
        s.group = FX;
        if (33.0..50.0).contains(&t) {
            dot_arc(
                s,
                vw,
                O,
                p.r,
                a,
                1.05,
                46,
                0.034,
                dim_col(0xe8f1ff, 0.98 * grow),
                plane_y + 0.03,
            );
            dot_ring(
                s,
                vw,
                p.r,
                120,
                0.010,
                dim_col(0x9ab8dc, 0.20 * grow),
                plane_y + 0.015,
            );
        }
        s.group = BACKDROP;
        glow(
            s,
            vw,
            pos,
            0.12 * grow,
            mix_col(0x22314a, p.col, 0.55 * grow),
            bg,
            8,
        );
        s.group = LEAD;
        ball_at(s, pos, p.size * grow, un(p.col), 14);
        if (p.r - 2.72).abs() < 0.01 {
            // Saturn ring.
            s.group = FX;
            for j in 0..48u32 {
                let ra = j as f64 / 48.0 * 2.0 * PI + t * 0.5;
                let rr = p.size * 1.95 * grow;
                let off = v(ra.cos() * rr, ra.sin() * rr * 0.20, ra.sin() * rr);
                dot(s, vw, pos + off, 0.017, dim_col(0xf0e0bc, 0.9));
            }
        }
    }
}

/// Observed vs predicted rotation arcs over the galaxy plane.
fn matter_arcs(s: &mut Scene, vw: &View, centre: V, t: f64, amt: f64, bg: u32) {
    if amt <= 0.01 {
        return;
    }
    s.group = FX;
    let drift = -(t - 46.0) * 0.09;
    // (r0, dr, a0_deg, da_deg, col, width, bright)
    let arcs = [
        (
            0.95f64,
            1.55,
            318.0f64,
            -70.0f64,
            0xeaf3ffu32,
            0.050f64,
            0.92f64,
        ),
        (1.10, 1.55, 316.0, -69.0, 0xf2f7ff, 0.048, 0.88),
        (1.25, 1.55, 314.0, -68.0, 0xfff2e2, 0.050, 0.85),
        (1.40, 1.55, 312.0, -67.0, 0xffe3b4, 0.046, 0.78),
        (1.55, 1.55, 310.0, -66.0, 0xffcf8e, 0.044, 0.70),
    ];
    for (k, &(r0, dr, a0, da, col, w, br)) in arcs.iter().enumerate() {
        let a0r = a0.to_radians() + drift;
        let dar = da.to_radians();
        for j in 0..78u32 {
            let u = j as f64 / 77.0;
            let ang = a0r + dar * u;
            let rr = r0 + dr * u.powf(0.85);
            let p = centre
                + vw.right * (ang.cos() * rr)
                + vw.up * (ang.sin() * rr * 0.86)
                + vw.fwd * (0.05 * k as f64 + 0.03 * (u * 20.0).sin());
            let head = (1.0 - u).powf(0.8);
            let fl = (br * amt * (0.40 + 0.60 * head)).clamp(0.0, 1.0);
            let sz = w * 1.15 * (0.35 + 0.75 * head) * (0.8 + 0.25 * h1(j + k as u32 * 17));
            dot(s, vw, p, sz, mix_col(bg, col, fl));
        }
        // Bright head blob.
        let hp = centre
            + vw.right * (a0r.cos() * r0)
            + vw.up * (a0r.sin() * r0 * 0.86)
            + vw.fwd * (0.05 * k as f64 + 0.05);
        glow(
            s,
            vw,
            hp,
            0.14 + 0.03 * (k % 2) as f64,
            mix_col(bg, col, (0.95 * br * amt).min(1.0)),
            bg,
            8,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn bh_scene(s: &mut Scene, vw: &View, _t: f64, centre: V, bg: u32, bh: f64) {
    if bh <= 0.01 {
        return;
    }
    // Black shadow first: the near side of the disk crosses in front of it.
    s.group = FX;
    disc(s, vw, centre, 0.80 * bh, 0.80 * bh, un(0x000000), 48);
    // Accretion disk: smooth tilted bands with Doppler beaming.
    let tilt = 0.42f64;
    let cu = vw.right * tilt.cos() + vw.up * tilt.sin();
    let cv = vw.right * (-tilt.sin()) + vw.up * (tilt.cos() * 0.38);
    for k in 0..14u32 {
        let u0 = k as f64 / 14.0;
        let u1 = (k + 1) as f64 / 14.0;
        let r0 = (0.90 + 1.05 * u0.powf(1.30)) * bh;
        let r1 = (0.90 + 1.05 * u1.powf(1.30)) * bh;
        let heat = (1.0 - 0.55 * u0).clamp(0.0, 1.0);
        for j in 0..180u32 {
            let a0 = j as f64 / 180.0 * 2.0 * PI;
            let a1 = (j + 1) as f64 / 180.0 * 2.0 * PI;
            let beam0 = 0.55 + 0.45 * (a0 - 0.7).cos();
            let beam1 = 0.55 + 0.45 * (a1 - 0.7).cos();
            let p00 = centre
                + cu * (a0.cos() * r0)
                + cv * (a0.sin() * r0)
                + vw.fwd * (0.12 * a0.sin() - 0.02);
            let p10 = centre
                + cu * (a1.cos() * r0)
                + cv * (a1.sin() * r0)
                + vw.fwd * (0.12 * a1.sin() - 0.02);
            let p11 = centre
                + cu * (a1.cos() * r1)
                + cv * (a1.sin() * r1)
                + vw.fwd * (0.12 * a1.sin() - 0.02);
            let p01 = centre
                + cu * (a0.cos() * r1)
                + cv * (a0.sin() * r1)
                + vw.fwd * (0.12 * a0.sin() - 0.02);
            let col = if u0 < 0.62 {
                mix_col(bg, 0xffffff, heat * beam0 * bh)
            } else if u0 < 0.84 {
                mix_col(bg, 0xffe2b8, 0.62 * heat * beam0 * bh)
            } else {
                mix_col(bg, 0xffc888, 0.55 * heat * beam0 * bh)
            };
            let col = if beam1 > beam0 {
                dim_col(col, 0.92)
            } else {
                col
            };
            s.quad(p00, p10, p11, p01, col);
        }
    }
    // Lensed far side bent over the top of the shadow.
    for k in 0..4u32 {
        let r0 = (0.96 + 0.085 * k as f64) * bh;
        let r1 = r0 + 0.085 * bh;
        for j in 0..90u32 {
            let a0 = 0.18 + j as f64 / 90.0 * 2.78;
            let a1 = 0.18 + (j + 1) as f64 / 90.0 * 2.78;
            let p00 = centre
                + vw.right * (a0.cos() * r0)
                + vw.up * (a0.sin() * r0 * 0.96)
                + vw.fwd * (-0.05);
            let p10 = centre
                + vw.right * (a1.cos() * r0)
                + vw.up * (a1.sin() * r0 * 0.96)
                + vw.fwd * (-0.05);
            let p11 = centre
                + vw.right * (a1.cos() * r1)
                + vw.up * (a1.sin() * r1 * 0.96)
                + vw.fwd * (-0.05);
            let p01 = centre
                + vw.right * (a0.cos() * r1)
                + vw.up * (a0.sin() * r1 * 0.96)
                + vw.fwd * (-0.05);
            s.quad(
                p00,
                p10,
                p11,
                p01,
                mix_col(bg, 0xfff4dc, (0.60 - 0.06 * k as f64) * bh),
            );
        }
    }
    // Lensed image of the far disk: one thin bright arc over the shadow.
    for k in 0..2u32 {
        let rx = (1.28 + 0.12 * k as f64) * bh;
        let ry = (1.46 + 0.14 * k as f64) * bh;
        for j in 0..150u32 {
            let a = 0.16 * PI + j as f64 / 150.0 * 0.68 * PI;
            let p = centre + vw.right * (a.cos() * rx) + vw.up * (a.sin() * ry) + vw.fwd * (-0.18);
            let w = (a.sin()).clamp(0.0, 1.0);
            let br = (0.62 - 0.14 * k as f64) * w;
            dot(s, vw, p, 0.017 * bh, mix_col(bg, 0xfff4e0, br * bh));
        }
    }
    // Photon ring hugging the silhouette.
    for j in 0..150u32 {
        let a0 = j as f64 / 150.0 * 2.0 * PI;
        let a1 = (j + 1) as f64 / 150.0 * 2.0 * PI;
        let r0 = 0.90 * bh;
        let r1 = 0.97 * bh;
        let p00 = centre + vw.right * (a0.cos() * r0) + vw.up * (a0.sin() * r0) + vw.fwd * (-0.06);
        let p10 = centre + vw.right * (a1.cos() * r0) + vw.up * (a1.sin() * r0) + vw.fwd * (-0.06);
        let p11 = centre + vw.right * (a1.cos() * r1) + vw.up * (a1.sin() * r1) + vw.fwd * (-0.06);
        let p01 = centre + vw.right * (a0.cos() * r1) + vw.up * (a0.sin() * r1) + vw.fwd * (-0.06);
        s.quad(p00, p10, p11, p01, mix_col(bg, 0xffffff, 0.85 * bh));
    }
}

/// Tidal disruption: a star streaks in from the upper right and spirals into
/// the hole as a warm particle stream (64.6-68.4 s).
fn tidal_stream(s: &mut Scene, vw: &View, t: f64, centre: V, bg: u32) {
    let flow = smooth(61.6, 62.8, t) * (1.0 - smooth(68.2, 69.4, t));
    if flow <= 0.01 {
        return;
    }
    let u = smooth(62.0, 68.6, t);
    let trail_n = 1600u32;
    let sx = |sp: f64| (1.0 - sp).powf(1.6) * (2.60 * (sp * 4.2 + 0.2).sin() - 0.55);
    s.group = FX;
    for i in 0..trail_n {
        let back = i as f64 / trail_n as f64;
        let sp = (u - 0.85 * back).clamp(0.0, 1.0);
        let yy = 6.8 * (1.0 - sp) + 0.20;
        let xx = sx(sp);
        let spread = 0.07 + 0.40 * (1.0 - sp);
        let p = centre
            + vw.right * (xx + (h2(i + 5200) - 0.5) * spread)
            + vw.up * (yy + (h3(i + 5200) - 0.5) * spread * 0.8)
            + vw.fwd * (0.25 + 0.45 * (1.0 - sp) + 0.25 * (h1(i + 5300) - 0.5) * spread);
        let base = if h3(i + 5400) < 0.38 {
            0xd7a973
        } else if h3(i + 5400) < 0.74 {
            0xa9713c
        } else {
            0xf3d6a8
        };
        let k = (0.24 + 0.50 * h2(i + 5500)) * flow * (0.30 + 0.70 * (1.0 - sp));
        dot(
            s,
            vw,
            p,
            0.006 + 0.013 * (1.0 - sp).powf(1.2) + 0.004 * h1(i + 5600),
            mix_col(bg, base, k),
        );
    }
    // Bright star head at the tip of the stream.
    let yy = 6.8 * (1.0 - u) + 0.20;
    let head = centre + vw.right * sx(u) + vw.up * yy + vw.fwd * 0.12;
    glow(s, vw, head, 0.20, mix_col(bg, 0xfff0cc, 0.72 * flow), bg, 8);
    // Bright vertical lensed arcs hugging the hole during the disruption.
    for &side in &[-1.0f64, 1.0] {
        for j in 0..56u32 {
            let v = j as f64 / 55.0;
            let ay = -0.45 + 4.30 * v;
            let ax = side * (1.70 + 0.18 * v);
            let k = (0.75 * (v * PI).sin().max(0.0)) * flow;
            let p = centre + vw.right * ax + vw.up * ay + vw.fwd * 0.62;
            dot(s, vw, p, 0.016, mix_col(bg, 0xffffff, k));
        }
    }
}

/// Wide speckled disk of the newborn sun (72.5-75.55 s).
fn new_sun_dots(s: &mut Scene, vw: &View, plane_y: f64, t: f64, vis: f64, bg: u32) {
    if vis <= 0.01 {
        return;
    }
    let n = 16000u32;
    s.group = FX;
    for i in 0..n {
        let u = h1(i + 8100);
        let a = h2(i + 8100) * 2.0 * PI + t * 0.07 / (0.5 + u);
        let r = 1.95 * u;
        let yy = (h3(i + 8100) - 0.5) * 0.10 * (0.25 + r * 0.30);
        let p = v(a.cos() * r, plane_y + 0.03 + yy, a.sin() * r);
        let dark = h3(i + 8300) < 0.14;
        let base = if dark {
            0x93a2b4
        } else if h3(i + 8200) < 0.55 {
            0xf4f8ff
        } else if h3(i + 8200) < 0.85 {
            0xd6e0ee
        } else {
            0xa9bbd0
        };
        let k = ((1.05 - 0.35 * r / 1.95) * (0.70 + 0.30 * h2(i + 8300))).clamp(0.0, 1.0) * vis;
        dot(
            s,
            vw,
            p,
            (0.009 + 0.022 * h1(i + 8400).powf(2.0)) * (0.6 + 0.4 * vis),
            mix_col(bg, base, k),
        );
    }
}

fn draw_disk(
    s: &mut Scene,
    vw: &View,
    t: f64,
    plane_y: f64,
    bright: f64,
    spiral: f64,
    settle: f64,
) {
    if bright <= 0.02 {
        return;
    }
    s.group = FX;
    let size_k = (0.50 + 0.25 * bright.min(1.0)) * 0.60;
    for i in 0..DISK_N {
        let (pos, size, col) = disk_particle(i, t, spiral, settle);
        if col == 0 {
            continue;
        }
        let tw = 0.72 + 0.44 * ((t * 5.0 + i as f64 * 0.7).sin() * 0.5 + 0.5);
        dot(
            s,
            vw,
            pos + v(0.0, plane_y, 0.0),
            size * size_k,
            dim_col(col, bright * tw),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sun(s: &mut Scene, vw: &View, pos: V, t: f64, vis: f64, scale_r: f64, gal: f64, _bg: u32) {
    if vis <= 0.01 {
        return;
    }
    let ignite = smooth(3.4, 6.2, t);
    let r = (0.09 + 0.07 * ignite) * vis * scale_r * (1.0 - 0.55 * gal);
    let glow_amt = (0.28 + 0.72 * ignite) * vis;
    let rad = (0.38 + 0.30 * ignite) * scale_r;
    // The halo fades outward into rust, never into a pale dome: the reference
    // glow is warm at the core and disappears in the grey mist.
    let in_disk_shot = (9.0..27.5).contains(&t);
    let halo = (1.0 - 0.92 * gal).clamp(0.0, 1.0) * if in_disk_shot { 0.22 } else { 1.0 };
    // Corona from warm dust points: a soft_disc here paints a flat plate of
    // the low sky colour and hides the stars behind the glow.
    if glow_amt > 0.02 && halo > 0.02 {
        s.group = FX;
        let focal = s.lens * 640.0 / 36.0;
        let dist = (pos - s.cam).dot(vw.fwd).max(0.1);
        let px = dist / focal;
        let n = 900;
        for i in 0..n {
            let u = h1(i + 44_100).powf(0.50);
            let rr = rad * 0.40 * u;
            let a = h2(i + 44_100) * 2.0 * PI;
            let fall = (1.0 - u).powf(2.6);
            let k =
                (0.16 * glow_amt * halo * fall * (0.55 + 0.45 * h3(i + 44_100))).clamp(0.0, 1.0);
            let c = mix_col(0x7d8798, 0xffd79a, k);
            let p =
                pos + vw.right * (a.cos() * rr) + vw.up * (a.sin() * rr * 0.92) + vw.fwd * (-0.03);
            dot(s, vw, p, px * (0.7 + 1.6 * h3(i + 44_200)), c);
        }
    }
    // Emissive body: flat discs, never shaded like a planet, never shadow-casting.
    s.group = OVERLAY;
    disc(s, vw, pos, r * 0.82, r * 0.82, un(0xff9f42), 96);
    disc(s, vw, pos, r * 0.66, r * 0.66, un(0xffc46a), 96);
    disc(s, vw, pos, r * 0.40, r * 0.40, un(0xffeab2), 96);
}

pub fn stage(s: &mut Scene, t: &mut Beat) {
    let now = t.seconds;
    let opening_wrap = t.shot == 2 && now >= 75.55;
    let vshot = if opening_wrap { 0usize } else { t.shot };
    let vt = if opening_wrap {
        (now - TOTAL_SECS + 1.3).clamp(0.0, 1.3)
    } else {
        now
    };
    s.sun = v(-0.45, 0.75, 0.5);
    // No contact shadows in space: the projected disk turned into a grey sheet over the sun.
    s.shadows = false;

    if vshot == 1 {
        stage_collision(s, vt, 0x0a101c, 0x2b3a55);
        return;
    }

    if vshot == 0 {
        let keys: [(f64, V, V, f64); 8] = [
            (0.0, v(0.0, 0.62, 7.2), v(0.0, 0.50, 0.0), 34.0),
            (3.0, v(0.0, 0.72, 7.2), v(0.0, 0.55, 0.0), 34.0),
            (5.8, v(0.0, 0.95, 7.3), v(0.0, 0.58, 0.0), 34.0),
            (7.4, v(0.0, 1.60, 6.4), v(0.0, 0.40, 0.0), 33.5),
            (12.0, v(0.0, 3.55, 4.35), v(0.0, 0.30, 0.0), 33.0),
            (17.0, v(0.0, 3.80, 4.65), v(0.0, 0.26, 0.0), 33.0),
            (22.0, v(0.0, 4.10, 4.95), v(0.0, 0.30, 0.0), 33.0),
            (26.75, v(0.0, 4.40, 5.30), v(0.0, 0.35, 0.0), 33.0),
        ];
        let (eye, look, lens) = cam_at(&keys, vt);
        s.camera(eye, look, lens);
        let warm = smooth(0.0, 5.0, vt);
        let high = mix_col(0x02040a, 0x081020, warm);
        let low = mix_col(0x232c3c, 0x2b3650, warm);
        s.high = rgb(high);
        s.low = rgb(low);
        s.far_fog = mix(34.0, 30.0, warm);
        let settle = smooth(1.2, 6.9, vt);
        let vw = view_of(s);
        let bg = low;
        let band = smooth(0.0, 0.35, vt) * (1.0 - smooth(2.4, 4.4, vt));
        canopy(s, &vw, 152.0 - 90.0 * smooth(2.4, 4.4, vt), band);
        let fog = smooth(0.0, 2.2, vt);
        fog_patch(
            s,
            &vw,
            5.2,
            55.0,
            300.0,
            190.0,
            130.0,
            0xa8b2c0,
            0.20 * fog,
            bg,
            1,
            3200,
        );
        let lamp = smooth(8.6, 12.0, vt) * (1.0 - smooth(24.0, 27.4, vt));
        if lamp > 0.01 {
            fog_patch(
                s,
                &vw,
                9.0,
                38.0,
                70.0,
                280.0,
                240.0,
                0xdce6f2,
                0.20 * lamp * fog,
                bg,
                7,
                2600,
            );
        }
        fog_patch(
            s,
            &vw,
            6.4,
            305.0,
            415.0,
            160.0,
            150.0,
            0x99a5b6,
            0.17 * fog,
            bg,
            2,
            2600,
        );
        fog_patch(
            s,
            &vw,
            7.2,
            180.0,
            560.0,
            280.0,
            130.0,
            0x8c99ab,
            0.16 * fog,
            bg,
            3,
            2800,
        );
        fog_patch(
            s,
            &vw,
            8.0,
            180.0,
            628.0,
            330.0,
            90.0,
            0x95a2b4,
            0.12 * fog,
            bg,
            4,
            2200,
        );
        draw_stars(s, &vw, 0.70 * settle, bg);
        draw_sun(s, &vw, v(0.0, 0.02, 0.0), vt, 1.0, 1.0, 0.0, bg);
        let bright = smooth(5.2, 8.6, vt);
        draw_disk(s, &vw, vt, 0.0, bright, 0.72, settle);
        // Concentric ripples in the mist around the disk.
        let rip = (1.0 - 0.55 * smooth(12.0, 22.0, vt)).clamp(0.0, 1.0);
        s.group = FX;
        for (rr, aa) in [
            (0.62, 0.34),
            (0.95, 0.30),
            (1.35, 0.26),
            (1.80, 0.22),
            (2.35, 0.19),
            (3.10, 0.16),
            (4.00, 0.13),
            (5.10, 0.10),
            (6.40, 0.07),
        ] {
            dot_ring(s, &vw, rr, 320, 0.007, dim_col(0xb8c8dc, aa * rip), 0.02);
        }
        orbit_scene(s, &vw, vt, 0.0, bg, 1.0);
        // Jupiter crossing the foreground in the disk close-up.
        let jup = smooth(11.2, 13.0, vt) * (1.0 - smooth(25.6, 26.6, vt));
        if jup > 0.01 {
            let focal = s.lens * 640.0 / 36.0;
            let dist = 1.6;
            let jc = s.cam
                + vw.fwd * dist
                + vw.right * ((44.0 - 180.0) * dist / focal)
                + vw.up * ((320.0 - 470.0) * dist / focal);
            let jr = 0.019 * jup;
            s.group = LEAD;
            ball_at(s, jc, jr, 0xc9a88c, 20);
            s.group = BACKDROP;
            glow(
                s,
                &vw,
                jc + vw.right * (-0.25 * jr) + vw.up * (0.3 * jr),
                jr * 1.5,
                mix_col(bg, 0xf3e2c8, 0.16 * jup),
                bg,
                8,
            );
            s.group = FX;
            for i in 0..60u32 {
                let aa = h1(i + 8800) * 2.0 * PI;
                let rr = 0.85 * h2(i + 8800).sqrt();
                let p = jc
                    + vw.right * (aa.cos() * jr * rr - 0.15 * jr)
                    + vw.up * (aa.sin() * jr * rr * 0.9 + 0.20 * jr)
                    + vw.fwd * (-0.02 * jup);
                dot(s, &vw, p, jr * 0.07, dim_col(0xd9c2a4, 0.55 * jup));
            }
        }
        return;
    }

    // Shot 3: orbits, galaxy, black hole, collapse and the newborn sun.
    let keys: [(f64, V, V, f64); 17] = [
        (33.25, v(0.00, 3.55, 11.4), v(0.0, 0.03, 0.0), 31.5),
        (36.8, v(0.12, 3.50, 11.1), v(0.0, 0.02, 0.0), 31.5),
        (39.3, v(0.08, 3.48, 11.2), v(0.0, 0.02, 0.0), 32.0),
        (42.2, v(0.00, 3.20, 11.2), v(0.0, -2.20, 0.0), 32.0),
        (47.0, v(0.22, 3.18, 11.0), v(0.0, -2.62, 0.0), 32.0),
        (56.0, v(0.18, 3.10, 10.8), v(0.0, -2.55, 0.0), 32.0),
        (58.0, v(0.10, 3.30, 10.9), v(0.0, -1.06, 0.0), 32.0),
        (59.4, v(0.05, 4.30, 10.2), v(0.0, -2.30, 0.0), 31.5),
        (60.8, v(0.00, 4.90, 9.8), v(0.0, -3.80, 0.0), 31.5),
        (62.0, v(0.00, 5.20, 9.5), v(0.0, -4.36, -0.2), 31.5),
        (64.0, v(0.00, 5.25, 9.4), v(0.0, -4.39, -0.2), 31.5),
        (67.6, v(0.32, 5.15, 9.3), v(0.0, -4.30, -0.2), 31.5),
        (68.8, v(0.15, 4.30, 10.4), v(0.0, -2.18, 0.0), 31.5),
        (69.8, v(0.00, 3.60, 11.0), v(0.0, -0.36, 0.0), 32.0),
        (71.8, v(0.00, 3.50, 10.9), v(0.0, -0.38, 0.0), 32.0),
        (73.3, v(0.00, 2.95, 10.3), v(0.0, 0.05, 0.0), 31.0),
        (75.55, v(0.00, 2.70, 9.9), v(0.0, 0.02, 0.0), 30.5),
    ];
    let (eye, look, lens) = cam_at(&keys, vt);
    s.camera(eye, look, lens);

    let gal = smooth(40.4, 42.9, vt) * (1.0 - smooth(56.8, 60.2, vt));
    let bh_deep = smooth(57.2, 61.5, vt) * (1.0 - smooth(67.2, 69.8, vt));
    let bh_draw = smooth(57.6, 61.0, vt) * (1.0 - smooth(67.8, 69.6, vt));
    let cloud = smooth(68.0, 69.8, vt) * (1.0 - smooth(72.2, 73.2, vt));
    let fog_t = smooth(72.1, 74.0, vt);
    let depth = 0.55 + 0.95 * gal + 6.4 * bh_deep;
    let sigma = 4.6 + 0.25 * gal - 2.10 * bh_deep;
    let plane_y = -depth;

    let g1 = smooth(40.4, 42.9, vt);
    let mut high = mix_col(0x080d16, 0x05080f, g1);
    let mut low = mix_col(0x3d4a5e, 0x2a3852, g1);
    high = mix_col(high, 0x05070e, bh_deep);
    low = mix_col(low, 0x1d283c, bh_deep);
    high = mix_col(high, 0x06090f, fog_t);
    low = mix_col(low, 0x232e44, fog_t);
    low = mix_col(low, 0x33415a, cloud * 0.7);
    let mut ff = 52.0;
    ff = mix(ff, 64.0, g1);
    ff = mix(ff, 58.0, bh_deep);
    ff = mix(ff, 60.0, fog_t);
    s.high = rgb(high);
    s.low = rgb(low);
    s.far_fog = ff;
    let bg = low;

    let line_vis = if vt < 72.2 {
        (0.28 + 0.08 * smooth(33.25, 42.0, vt) - 0.10 * bh_deep).max(0.12)
    } else {
        0.34 * (1.0 - smooth(75.2, 76.3, vt))
    };
    let spacing = 0.80 - 0.10 * bh_deep;
    draw_grid(
        s, depth, sigma, low, 0x93a9c8, line_vis, spacing, 38.0, 0.012,
    );

    let star_vis = if vt < 40.4 {
        0.30
    } else if vt < 57.0 {
        0.85
    } else if vt < 69.5 {
        0.55
    } else if vt < 72.2 {
        0.22
    } else {
        0.18
    };
    let vw = view_of(s);
    draw_stars(s, &vw, star_vis, bg);

    // Mist patches per phase.
    let fo = (1.0 - smooth(40.2, 42.6, vt)).clamp(0.0, 1.0);
    let fg = smooth(41.0, 43.5, vt) * (1.0 - smooth(56.8, 60.5, vt));
    let fb = smooth(57.8, 60.5, vt) * (1.0 - smooth(67.5, 69.8, vt));
    let fc = cloud;
    let ft = fog_t;
    if fo > 0.01 {
        fog_patch(
            s,
            &vw,
            5.6,
            70.0,
            250.0,
            180.0,
            170.0,
            0x9aa8bb,
            0.28 * fo,
            bg,
            11,
            2600,
        );
        fog_patch(
            s,
            &vw,
            7.4,
            310.0,
            470.0,
            150.0,
            140.0,
            0x8f9eb2,
            0.18 * fo,
            bg,
            12,
            2000,
        );
        fog_patch(
            s,
            &vw,
            8.6,
            80.0,
            600.0,
            220.0,
            100.0,
            0x8898ae,
            0.18 * fo,
            bg,
            13,
            1700,
        );
        fog_patch(
            s,
            &vw,
            5.0,
            170.0,
            120.0,
            300.0,
            80.0,
            0xa2aec0,
            0.15 * fo,
            bg,
            14,
            1700,
        );
    }
    if fg > 0.01 {
        fog_patch(
            s,
            &vw,
            6.2,
            90.0,
            330.0,
            190.0,
            180.0,
            0x93a1b5,
            0.42 * fg,
            bg,
            31,
            3000,
        );
        fog_patch(
            s,
            &vw,
            7.5,
            310.0,
            540.0,
            150.0,
            140.0,
            0x8e9cb0,
            0.34 * fg,
            bg,
            32,
            2200,
        );
        fog_patch(
            s,
            &vw,
            8.5,
            170.0,
            130.0,
            280.0,
            70.0,
            0x98a5b8,
            0.30 * fg,
            bg,
            33,
            2000,
        );
    }
    if fb > 0.01 {
        fog_patch(
            s,
            &vw,
            5.0,
            40.0,
            150.0,
            180.0,
            160.0,
            0x7b8aa4,
            0.20 * fb,
            bg,
            61,
            2200,
        );
        fog_patch(
            s,
            &vw,
            6.5,
            340.0,
            600.0,
            160.0,
            140.0,
            0x8291aa,
            0.18 * fb,
            bg,
            62,
            2000,
        );
    }
    if fc > 0.01 {
        fog_patch(
            s,
            &vw,
            5.8,
            60.0,
            260.0,
            170.0,
            160.0,
            0x93a2b6,
            0.40 * fc,
            bg,
            41,
            2600,
        );
        fog_patch(
            s,
            &vw,
            7.0,
            310.0,
            520.0,
            150.0,
            140.0,
            0x8b9bb0,
            0.30 * fc,
            bg,
            42,
            2000,
        );
    }
    if ft > 0.01 {
        let cover = 182.0 + 260.0 * (1.0 - smooth(72.6, 73.5, vt));
        canopy(s, &vw, cover, ft);
        fog_patch(
            s,
            &vw,
            4.6,
            180.0,
            330.0,
            320.0,
            210.0,
            0xc4ccd6,
            0.42 * ft,
            bg,
            50,
            5200,
        );
        fog_patch(
            s,
            &vw,
            5.0,
            120.0,
            300.0,
            260.0,
            200.0,
            0xb6c0cc,
            0.22 * ft,
            bg,
            51,
            4800,
        );
        fog_patch(
            s,
            &vw,
            5.4,
            250.0,
            380.0,
            220.0,
            170.0,
            0xaeb9c6,
            0.18 * ft,
            bg,
            54,
            4200,
        );
        fog_patch(
            s,
            &vw,
            6.8,
            55.0,
            560.0,
            220.0,
            150.0,
            0x96a2b2,
            0.12 * ft,
            bg,
            52,
            2600,
        );
        fog_patch(
            s,
            &vw,
            5.8,
            315.0,
            170.0,
            170.0,
            130.0,
            0xa6b0be,
            0.30 * ft,
            bg,
            53,
            2600,
        );
    }

    let centre = v(0.0, plane_y, 0.0);

    // Face-on spiral galaxy.
    if gal > 0.01 {
        draw_galaxy(
            s,
            &vw,
            centre,
            vt,
            2.70 * (0.82 + 0.18 * smooth(40.4, 43.2, vt)) * (1.0 + 0.10 * smooth(44.0, 55.0, vt)),
            gal,
            bg,
            1.0,
            1.0,
        );
    }

    // Sun until swallowed; galaxy core shrinks.
    let sun_vis = 1.0 - smooth(57.22, 60.8, vt);
    if vt < 68.0 {
        draw_sun(
            s,
            &vw,
            centre,
            vt,
            sun_vis,
            1.0 + 0.5 * (1.0 - smooth(40.0, 45.0, vt)),
            gal,
            bg,
        );
    }

    // Planets / orbit guides.
    let planet_orbit_vis = if vt < 40.2 {
        1.0
    } else {
        (1.0 - smooth(40.2, 41.8, vt)).clamp(0.0, 1.0)
    };
    if planet_orbit_vis > 0.01 {
        orbit_scene(s, &vw, vt, plane_y, bg, planet_orbit_vis);
    }

    // Observed / predicted rotation arcs under the galaxy.
    let arcs_amt = smooth(47.5, 49.0, vt) * (1.0 - smooth(55.0, 57.5, vt));
    matter_arcs(s, &vw, centre, vt, arcs_amt, bg);

    // Collapsing cloud: dense spiral with a warm core.
    if cloud > 0.01 {
        let shrink = smooth(69.8, 72.2, vt);
        let cr = 1.85 * (1.0 - 0.34 * shrink);
        draw_galaxy(s, &vw, centre, vt, cr, cloud * 1.25, bg, 1.25, 0.55);
        let core_r = mix(0.24, 0.15, shrink) * (0.5 + 0.5 * cloud);
        s.group = BACKDROP;
        glow(
            s,
            &vw,
            centre,
            0.34,
            mix_col(bg, 0xffe6b0, 0.55 * cloud),
            bg,
            10,
        );
        glow(
            s,
            &vw,
            centre,
            0.18,
            mix_col(bg, 0xfff7de, 0.90 * cloud),
            bg,
            10,
        );
        s.group = LEAD;
        ball_at(s, centre, core_r, 0xfff0c0, 16);
    }

    // Black hole and tidal disruption.
    if bh_draw > 0.01 {
        bh_scene(s, &vw, vt, centre, bg, bh_draw);
        tidal_stream(s, &vw, vt, centre, bg);
    }

    // Newborn sun in clear fog, then the loop cut back to the opening.
    let new_sun_vis = smooth(72.45, 73.5, vt);
    if new_sun_vis > 0.01 {
        s.group = BACKDROP;
        new_sun_dots(s, &vw, plane_y, vt, new_sun_vis, bg);
        s.group = LEAD;
        ball_at(s, centre, 0.10 * new_sun_vis, 0xfff8ea, 22);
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
                length: 185,
                stage,
            },
            Shot {
                name: "Orbits to black hole",
                length: 1319,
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
