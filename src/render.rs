use crate::film::{Beat, Film};
use crate::math::*;
use crate::scene::{Face, Scene};

/// Output size in pixels. Both sides are even so yuv420p works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub w: usize,
    pub h: usize,
}

impl Format {
    pub const LANDSCAPE: Format = Format { w: 1920, h: 1080 };
    pub const VERTICAL: Format = Format { w: 1080, h: 1920 };
    pub const SQUARE: Format = Format { w: 1080, h: 1080 };

    /// Scale both sides and round to even numbers (minimum 64).
    pub fn scaled(self, s: f64) -> Format {
        let even = |x: usize| (((x as f64 * s) / 2.0).round() as usize * 2).max(64);
        Format {
            w: even(self.w),
            h: even(self.h),
        }
    }
}

/// Per-frame triangle limit (the original engine stopped at 4 million). Each triangle costs about
/// 80 bytes of RAM while a frame is queued, so 20 million is about 1.6 GB per queued frame.
pub const MAX_TRIANGLES: usize = 20_000_000;

/// Kind of GPU adapter, mirrored from wgpu so the CPU-only build stays free of wgpu types.
/// Variants are constructed only in the GPU build (`gpu.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum GpuKind {
    Discrete,
    Integrated,
    Virtual,
    Software,
    Unknown,
}

/// VRAM tiers. A allows the full scene cap with large shadow maps, B is the
/// prudent 6 GB default, C is for small or shared-memory GPUs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tier {
    A,
    B,
    C,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub tier: Tier,
    /// Hard per-frame triangle cap for GPU renders (`MAX_TRIANGLES` on Tier A).
    pub max_triangles: usize,
    /// Largest shadow-map resolution allowed on this tier.
    pub shadow_cap: u32,
    /// Tier C renders planar shadows only.
    pub planar_only: bool,
}

impl Budget {
    /// Explicit VRAM in GB wins. Without it, integrated adapters get Tier C
    /// and every other case gets the prudent Tier B.
    pub fn resolve(vram_gb: Option<f64>, kind: Option<GpuKind>) -> Budget {
        if let Some(gb) = vram_gb {
            if gb >= 8.0 {
                return Budget {
                    tier: Tier::A,
                    max_triangles: MAX_TRIANGLES,
                    shadow_cap: 4096,
                    planar_only: false,
                };
            }
            if gb >= 6.0 {
                return Budget {
                    tier: Tier::B,
                    max_triangles: 8_000_000,
                    shadow_cap: 2048,
                    planar_only: false,
                };
            }
            return Budget {
                tier: Tier::C,
                max_triangles: 2_000_000,
                shadow_cap: 2048,
                planar_only: true,
            };
        }
        match kind {
            Some(GpuKind::Integrated) => Budget {
                tier: Tier::C,
                max_triangles: 2_000_000,
                shadow_cap: 2048,
                planar_only: true,
            },
            _ => Budget {
                tier: Tier::B,
                max_triangles: 8_000_000,
                shadow_cap: 2048,
                planar_only: false,
            },
        }
    }

    pub fn label(&self) -> &'static str {
        match self.tier {
            Tier::A => "a",
            Tier::B => "b",
            Tier::C => "c",
        }
    }

    /// Initial decimation ratio applied when (re)building Sculta props on this tier.
    pub fn initial_decimate(&self) -> Option<f64> {
        match self.tier {
            Tier::A => None,
            Tier::B => Some(0.5),
            Tier::C => Some(0.2),
        }
    }

    /// Per-asset triangle ceiling for the closed-loop decimation in `--assets`.
    pub fn asset_cap(&self) -> usize {
        self.max_triangles / 4
    }

    /// Queued scenes between sampler and GPU. Each queued scene costs about
    /// 80 bytes of RAM per triangle, so large budgets keep the queue shallow.
    /// Called only from the GPU producer thread.
    #[allow(dead_code)]
    pub fn queue_depth(&self) -> usize {
        if self.max_triangles > 2_000_000 { 1 } else { 3 }
    }
}

/// Per-frame camera and look constants (same data the C++ `Constants` carried).
#[derive(Clone, Copy)]
pub struct Cam {
    pub eye: V,
    pub right: V,
    pub up: V,
    pub forward: V,
    pub sun: V,
    pub sky: V,
    pub horizon: V,
    pub focal: f64,
    pub far_fog: f64,
    pub dist: f64,
    pub near_z: f64,
    pub shadows: bool,
    pub width: usize,
    pub height: usize,
    /// 0 shaded, 1 wire, 2 depth, 3 ids
    pub layer: u32,
}

use std::sync::atomic::{AtomicU64, Ordering};

static GRAZE: AtomicU64 = AtomicU64::new(0);

/// 0 keeps the film's camera; 0.85 skims the ground. Set by `--preset radente`
/// or `--graze`.
pub fn set_graze(v: f64) {
    GRAZE.store(v.clamp(0.0, 0.95).to_bits(), Ordering::Relaxed);
}

fn graze() -> f64 {
    f64::from_bits(GRAZE.load(Ordering::Relaxed))
}

pub fn sample(
    film: &Film,
    f: u32,
    layer: u32,
    clean: bool,
    fmt: &Format,
    max_triangles: usize,
) -> Result<(Cam, Vec<Face>), String> {
    let mut t = film.beat(f)?;
    sample_beat(&mut t, layer, clean, fmt, max_triangles, |s, t| {
        (film.shots[t.slot].stage)(s, t)
    })
}

/// Build one frame from an explicit beat and scene builder. Project IR films use
/// this entry point, because their shots are data, not compiled `Stage` pointers.
pub fn sample_beat<F>(
    beat: &mut Beat,
    layer: u32,
    clean: bool,
    fmt: &Format,
    max_triangles: usize,
    build: F,
) -> Result<(Cam, Vec<Face>), String>
where
    F: FnOnce(&mut Scene, &mut Beat),
{
    let mut s = Scene::new(clean);
    build(&mut s, beat);
    // Grazing rig: drop the camera and flatten its aim together, so the preset
    // skims the ground instead of looking down at it.
    let graze = graze();
    if graze > 0.0 {
        let g = graze.clamp(0.0, 0.95);
        s.cam.y *= 1.0 - g;
        s.look.y = s.cam.y + (s.look.y - s.cam.y) * (1.0 - g);
    }
    let forward = (s.look - s.cam).unit();
    let mut right = forward.cross(Y).unit();
    let mut up = right.cross(forward);
    if !(right.len() > 0.99
        && s.lens > 0.0
        && s.far_fog > 0.0
        && s.sun.len() > 1e-6
        && s.roll.is_finite())
    {
        return Err(
            "Choose a valid lens, sun and camera. Avoid looking straight up or down.".into(),
        );
    }
    right = right * s.roll.cos() + up * s.roll.sin();
    up = right.cross(forward);
    if s.triangles.len() > max_triangles {
        return Err(format!(
            "Too many triangles ({} > {max_triangles}). Reduce the scene or raise --vram-gb.",
            s.triangles.len()
        ));
    }
    let sun = s.sun.unit();
    let cam = Cam {
        eye: s.cam,
        right,
        up,
        forward,
        sun,
        sky: s.high,
        horizon: s.low,
        // The lens is defined on the long side of the frame (36 mm gate), so a landscape frame
        // matches the original and a vertical frame keeps the same vertical field of view.
        focal: s.lens * fmt.w.max(fmt.h) as f64 / 36.0,
        far_fog: s.far_fog,
        dist: (s.look - s.cam).len(),
        near_z: 0.035,
        shadows: beat.shadows && s.shadows && sun.y > 0.0001,
        width: fmt.w,
        height: fmt.h,
        layer,
    };
    Ok((cam, s.triangles))
}

fn matte(g: u32) -> V {
    match g {
        0 | 11 => v(0.0, 0.0, 0.0),
        1 => v(26.0, 38.0, 51.0),
        2 | 3 => v(219.0, 71.0, 43.0),
        4..=7 => v(255.0, 203.0, 108.0),
        8 => v(41.0, 217.0, 212.0),
        9 => v(46.0, 120.0, 189.0),
        10 | 14 => v(130.0, 76.0, 163.0),
        12 => v(82.0, 148.0, 171.0),
        _ => v(240.0, 117.0, 33.0),
    }
}

fn channel(x: f64) -> u8 {
    x.clamp(0.0, 255.0) as u8
}

pub struct Raster {
    cam: Cam,
    w: usize,
    h: usize,
    inv_depth: Vec<f32>,
    pub rgb: Vec<u8>,
}

/// Cook-Torrance metallic/roughness lighting for a flat face. `base` is 0..255
/// like `Scene` colours; `eye`, `p` and `sun` are world space. Used by the CPU
/// rasteriser and mirrored by `pbr_shade` in `preview.wgsl`/`shadowmap.wgsl`.
#[allow(clippy::too_many_arguments)]
pub fn pbr_shade(base: V, normal: V, eye: V, p: V, sun: V, horizon: V, sky: V, mat: u32) -> V {
    let n = normal.unit();
    let l = sun.unit();
    let view = (eye - p).unit();
    let light = v(1.72, 1.64, 1.50);
    let roughness = crate::scene::material_roughness(mat).clamp(0.045, 1.0);
    let metallic = crate::scene::material_metallic(mat).clamp(0.0, 1.0);
    let emissive = crate::scene::material_emissive(mat).clamp(0.0, 1.0);
    let albedo = v(base.x / 255.0, base.y / 255.0, base.z / 255.0);
    let ndl = n.dot(l).max(0.0);
    let ndv = n.dot(view).max(1e-4);
    let h = (l + view).unit();
    let ndh = n.dot(h).max(0.0);
    let vdh = view.dot(h).max(0.0);
    let f0 = v(0.04, 0.04, 0.04).lerp(albedo, metallic);
    let fres = |c: V| c + (v(1.0, 1.0, 1.0) - c) * (1.0 - vdh).clamp(0.0, 1.0).powi(5);
    let f = fres(f0);
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * (denom * denom).max(1e-7));
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let g1 = |x: f64| x / (x * (1.0 - k) + k).max(1e-6);
    let g = g1(ndl) * g1(ndv);
    let spec = f * (d * g / (4.0 * ndl * ndv).max(1e-5) * ndl);
    let diffuse = albedo * (1.0 - metallic) * (ndl / PI);
    let direct = (diffuse + spec).times(light);
    // Hemisphere ambient plus a cheap environment reflection for metals.
    let env = vmix(horizon, sky, sat(0.5 + 0.5 * n.y)) * (1.0 / 255.0);
    let amb_diff = albedo.times(env) * ((1.0 - metallic) * 0.44);
    let r = n * (2.0 * ndv) - view;
    let refl = vmix(horizon, sky, sat(0.5 + 0.5 * r.y)) * (1.0 / 255.0);
    let fres_amb = fres(f0);
    let amb_spec = fres_amb.times(refl) * (0.58 * (1.0 - roughness * 0.45));
    let glow = albedo * (emissive * 1.55);
    (direct + amb_diff + amb_spec + glow) * 255.0
}

/// Circle of confusion radius in pixels for a depth `z` (metres), focus
/// distance `focus` and strength 0..1. Mirrors the GPU DoF post pass.
pub fn dof_coc_px(z: f64, focus: f64, strength: f64, width: usize, height: usize) -> f64 {
    if !(z.is_finite() && focus > 0.0 && strength > 0.0) {
        return 0.0;
    }
    let ratio = (1.0 - focus / z.max(0.05)).abs().min(1.5);
    (strength * ratio).clamp(0.0, 1.0) * width.min(height) as f64 * 0.018
}

/// One step of the volumetric single-scattering integral used by the GPU post
/// pass and the CPU rasteriser: extinction `sigma` over `dt`, scattering toward
/// the viewer with a Henyey-Greenstein phase (g = 0.55).
pub fn scatter_step(
    sigma: f64,
    dt: f64,
    cos_theta: f64,
    sun: V,
    ambient: V,
    transmittance: &mut f64,
    scattered: &mut V,
) {
    let g = 0.55;
    let denom = (1.0 + g * g - 2.0 * g * cos_theta.clamp(-1.0, 1.0)).powf(1.5);
    let phase = (1.0 - g * g) / (4.0 * PI * denom.max(1e-4));
    let sigma = sigma.max(0.0);
    let step = sigma * dt;
    *scattered = *scattered + sun * phase * (*transmittance * step);
    *scattered = *scattered + ambient * (*transmittance * step * 0.32);
    *transmittance *= (-step).exp();
}

impl Raster {
    pub fn new() -> Self {
        let cam = Cam {
            eye: O,
            right: X,
            up: Y,
            forward: Z,
            sun: Y,
            sky: O,
            horizon: O,
            focal: 1.0,
            far_fog: 1.0,
            dist: 1.0,
            near_z: 0.035,
            shadows: false,
            width: 1,
            height: 1,
            layer: 0,
        };
        Raster {
            cam,
            w: 0,
            h: 0,
            inv_depth: Vec::new(),
            rgb: Vec::new(),
        }
    }

    fn ensure(&mut self, w: usize, h: usize) {
        if self.w != w || self.h != h {
            self.w = w;
            self.h = h;
            self.inv_depth = vec![0.0; w * h];
            self.rgb = vec![0; w * h * 3];
        }
    }

    fn put(&mut self, i: usize, c: V) {
        let p = &mut self.rgb[3 * i..3 * i + 3];
        p[0] = channel(c.x);
        p[1] = channel(c.y);
        p[2] = channel(c.z);
    }

    fn clear(&mut self) {
        self.inv_depth.iter_mut().for_each(|d| *d = 0.0);
        let c = self.cam;
        if c.layer >= 2 {
            self.rgb.iter_mut().for_each(|b| *b = 0);
            return;
        }
        for y in 0..self.h {
            let a = c.forward.y + c.up.y * (self.h as f64 * 0.5 - y as f64) / c.focal;
            let dx = c.right.y / c.focal;
            if c.layer == 1 || dx == 0.0 {
                let row = if c.layer == 1 {
                    v(11.0, 16.0, 21.0)
                } else {
                    vmix(c.horizon, c.sky, sat(a * 1.8))
                };
                for x in 0..self.w {
                    self.put(y * self.w + x, row);
                }
            } else {
                for x in 0..self.w {
                    let m = sat((a + dx * (x as f64 - self.w as f64 * 0.5)) * 1.8);
                    self.put(y * self.w + x, vmix(c.horizon, c.sky, m));
                }
            }
        }
    }

    fn camera(&self, world: V) -> V {
        let p = world - self.cam.eye;
        v(
            p.dot(self.cam.right),
            p.dot(self.cam.up),
            p.dot(self.cam.forward),
        )
    }

    fn project(&self, p: V) -> V {
        let f = self.cam.focal / p.z;
        v(
            self.w as f64 * 0.5 + f * p.x,
            self.h as f64 * 0.5 - f * p.y,
            1.0 / p.z,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn triangle(
        &mut self,
        a: V,
        b: V,
        c: V,
        color: V,
        g: u32,
        split_a: bool,
        split_c: bool,
        behind: bool,
    ) {
        let (a, b, c) = (self.project(a), self.project(b), self.project(c));
        let e = b - a;
        let f = c - a;
        let det = e.x * f.y - e.y * f.x;
        if !det.is_finite() || det.abs() < 1e-10 {
            return;
        }
        let left = a.x.min(b.x).min(c.x).max(0.0);
        let top = a.y.min(b.y).min(c.y).max(0.0);
        let rightmost = a.x.max(b.x).max(c.x).min(self.w as f64 - 1.0);
        let bottom = a.y.max(b.y).max(c.y).min(self.h as f64 - 1.0);
        if left > rightmost || top > bottom {
            return;
        }
        let (x0, x1) = (left.ceil() as i32, rightmost as i32);
        let (y0, y1) = (top.ceil() as i32, bottom as i32);
        let (ux, uy, vx, vy) = (f.y / det, -f.x / det, -e.y / det, e.x / det);
        let du = (ux.abs() + uy.abs()).max(1e-6);
        let dv = (vx.abs() + vy.abs()).max(1e-6);
        let dw = ((ux + vx).abs() + (uy + vy).abs()).max(1e-6);
        let actor = (2..=9).contains(&g);
        let cam = self.cam;
        let ink = vmix(
            v(0.025, 0.049, 0.059),
            v(0.063, 0.109, 0.125),
            sat(color.x / 235.0),
        ) * 255.0;
        let line = if actor {
            vmix(matte(g), v(0.93, 0.96, 1.0) * 255.0, 0.47)
        } else {
            v(0.28, 0.46, 0.53) * 255.0
        };
        for y in y0..=y1 {
            let mut u = ux * (x0 as f64 - a.x) + uy * (y as f64 - a.y);
            let mut w = vx * (x0 as f64 - a.x) + vy * (y as f64 - a.y);
            for x in x0..=x1 {
                let (cu, cv) = (u, w);
                u += ux;
                w += vx;
                if cu < -1e-9 || cv < -1e-9 || cu + cv > 1.000000001 {
                    continue;
                }
                let i = y as usize * self.w + x as usize;
                let inv = (a.z + e.z * cu + f.z * cv) as f32;
                if !matches!(
                    inv.partial_cmp(&self.inv_depth[i]),
                    Some(std::cmp::Ordering::Greater)
                ) {
                    continue;
                }
                self.inv_depth[i] = inv;
                let inv = inv as f64;
                match cam.layer {
                    0 => {
                        let mut m = 1.0 / (1.0 + cam.far_fog * inv);
                        m = m * m * (2.0 - m);
                        if g == 0 {
                            m = sat(m * 1.7);
                        }
                        self.put(i, vmix(color, cam.horizon, m));
                    }
                    1 => {
                        let mut d = (1.0 - cu - cv) / dw;
                        if !split_a {
                            d = d.min(cu / du);
                        }
                        if !split_c {
                            d = d.min(cv / dv);
                        }
                        if behind {
                            d = 0.0;
                        }
                        let fade = 1.0 - 0.94 * smooth(1.5, 6.0, 1.0 / (inv * cam.dist));
                        let weight =
                            (1.0 - smooth(0.10, if actor { 1.15 } else { 0.72 }, d)) * fade;
                        let col = vmix(ink, line, weight * if actor { 0.87 } else { 0.58 })
                            + v(0.5, 0.5, 0.5);
                        self.put(i, col);
                    }
                    2 => {
                        let k = 255.0 / (1.0 + (1.0 / (1.07 * cam.dist * inv)).powf(2.4));
                        self.put(i, v(k + 0.5, k + 0.5, k + 0.5));
                    }
                    4 => self.put(i, color),
                    _ => self.put(i, matte(g)),
                }
            }
        }
    }

    fn draw(&mut self, t: &Face, shadow: bool) {
        let cam = self.cam;
        let (mut a, mut b, mut c) = (t.a, t.b, t.c);
        let mut group = t.group;
        let near = cam.near_z;
        let color;
        if shadow {
            if group <= 1 || group == 10 || group == 11 || group == 13 || a.y > 9.0 || a.y < 0.015 {
                return;
            }
            let cast =
                |s: &Self, p: V| s.camera(p - cam.sun * (p.y / cam.sun.y) + v(0.0, 0.004, 0.0));
            a = cast(self, a);
            b = cast(self, b);
            c = cast(self, c);
            if a.z.min(b.z).min(c.z) < near {
                return;
            }
            color = v(74.0, 73.0, 76.0);
            group = 0;
        } else {
            let mut col = rgb(t.col);
            if cam.layer == 4 {
                let mut n = (b - a).cross(c - a);
                let sgn = if n.dot(a - cam.eye) > 0.0 { -1.0 } else { 1.0 };
                n = n * (sgn / n.dot(n).sqrt().max(1e-10));
                col = v(
                    (n.x * 0.5 + 0.5) * 255.0,
                    (n.y * 0.5 + 0.5) * 255.0,
                    (n.z * 0.5 + 0.5) * 255.0,
                );
            } else if t.col < 0x1000000 && cam.layer < 2 {
                let mut n = (b - a).cross(c - a);
                let sgn = if n.dot(a - cam.eye) > 0.0 { -1.0 } else { 1.0 };
                n = n * (sgn / n.dot(n).sqrt().max(1e-10));
                if crate::scene::is_pbr(t.mat) {
                    let center = (a + b + c) * (1.0 / 3.0);
                    col = pbr_shade(
                        col,
                        n,
                        cam.eye,
                        center,
                        cam.sun,
                        cam.horizon,
                        cam.sky,
                        t.mat,
                    );
                } else {
                    col = col * (0.52 + 0.14 * n.y + 0.47 * n.dot(cam.sun).max(0.0))
                        + v(3.0, 5.0, 8.0);
                }
            }
            color = col;
            a = self.camera(a);
            b = self.camera(b);
            c = self.camera(c);
        }
        if a.z >= near && b.z >= near && c.z >= near {
            self.triangle(a, b, c, color, group, false, false, false);
            return;
        }
        // Clip against the near plane before the perspective divide.
        let mut pts = [O; 4];
        let mut prev = c;
        let mut count = 0usize;
        for p in [a, b, c] {
            if (prev.z >= near) != (p.z >= near) {
                pts[count] = vmix(prev, p, (near - prev.z) / (p.z - prev.z));
                count += 1;
            }
            if p.z >= near {
                pts[count] = p;
                count += 1;
            }
            prev = p;
        }
        let behind = a.z.min(b.z).min(c.z) <= 0.0;
        for k in 2..count {
            self.triangle(
                pts[0],
                pts[k - 1],
                pts[k],
                color,
                group,
                k + 1 < count,
                k > 2,
                behind,
            );
        }
    }

    pub fn frame(&mut self, cam: &Cam, faces: &[Face]) {
        self.ensure(cam.width, cam.height);
        self.cam = *cam;
        self.clear();
        if cam.layer == 0 && cam.shadows {
            for f in faces {
                self.draw(f, true);
            }
        }
        for f in faces {
            self.draw(f, false);
        }
    }

    /// Depth-of-field bokeh gather: blur radius grows away from `focus` on both
    /// sides, using a 16-tap golden-angle disc and the stored inv depth.
    pub fn depth_of_field(&mut self, focus: f64, strength: f64) {
        let cam = self.cam;
        if cam.layer != 0 || focus <= 0.0 || strength <= 0.0 || self.w == 0 || self.h == 0 {
            return;
        }
        let w = self.w;
        let h = self.h;
        let src = self.rgb.clone();
        let far_z = (cam.far_fog * 4.0).max(20.0);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let inv = self.inv_depth[i] as f64;
                let z = if inv > 1e-9 { 1.0 / inv } else { far_z };
                let radius = dof_coc_px(z, focus, strength, w, h);
                if radius < 0.5 {
                    continue;
                }
                let mut acc = O;
                for k in 0..16 {
                    let t = (k as f64 + 0.5) / 16.0;
                    let r = radius * t.sqrt();
                    let ang = k as f64 * 2.399_963_229_728_653;
                    let sx = (x as f64 + ang.cos() * r)
                        .round()
                        .clamp(0.0, (w - 1) as f64) as usize;
                    let sy = (y as f64 + ang.sin() * r)
                        .round()
                        .clamp(0.0, (h - 1) as f64) as usize;
                    let j = sy * w + sx;
                    acc = acc
                        + v(
                            src[3 * j] as f64,
                            src[3 * j + 1] as f64,
                            src[3 * j + 2] as f64,
                        );
                }
                self.put(i, acc * (1.0 / 16.0));
            }
        }
    }

    /// World-space volumetric height fog with single scattering toward the sun.
    /// Mirrors the 24-step raymarch in `post.wgsl`; only the shaded pass is fogged.
    pub fn volumetric_fog(&mut self, density: f64, fog_color: V, falloff: f64) {
        let cam = self.cam;
        if density <= 0.001 || cam.layer != 0 || self.w == 0 || self.h == 0 {
            return;
        }
        let sigma_scale = density * 0.085;
        let falloff = falloff.max(0.05);
        let ambient = vmix(cam.horizon, cam.sky, 0.35) * (0.55 / 255.0) + fog_color * 0.32;
        let steps = 24;
        for y in 0..self.h {
            for x in 0..self.w {
                let i = y * self.w + x;
                let inv = self.inv_depth[i] as f64;
                let sx = (x as f64 + 0.5 - self.w as f64 * 0.5) / cam.focal;
                let sy = (self.h as f64 * 0.5 - (y as f64 + 0.5)) / cam.focal;
                let ray = (cam.forward + cam.right * sx + cam.up * sy).unit();
                let max_t = if inv > 1e-9 {
                    (1.0 / inv).min(90.0)
                } else {
                    (cam.far_fog * 2.0).min(90.0)
                };
                let dt = max_t / steps as f64;
                let mut transmittance = 1.0;
                let mut scattered = O;
                let cos_theta = ray.dot(cam.sun);
                for s in 0..steps {
                    let t = (s as f64 + 0.5) * dt;
                    let p = cam.eye + ray * t;
                    let height = if p.y > 0.0 {
                        (-p.y * falloff).exp()
                    } else {
                        1.0
                    };
                    let sigma = sigma_scale * height;
                    scatter_step(
                        sigma,
                        dt,
                        cos_theta,
                        v(1.0, 0.94, 0.86),
                        ambient,
                        &mut transmittance,
                        &mut scattered,
                    );
                }
                let base = v(
                    self.rgb[3 * i] as f64,
                    self.rgb[3 * i + 1] as f64,
                    self.rgb[3 * i + 2] as f64,
                );
                let out = base * transmittance + scattered * 255.0;
                self.put(i, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_frame0_renders_a_lit_orange_ball() {
        let film = crate::films::starter::film();
        let (cam, faces) = sample(&film, 0, 0, false, &Format::LANDSCAPE, MAX_TRIANGLES).unwrap();
        let mut r = Raster::new();
        r.frame(&cam, &faces);
        let orange = r
            .rgb
            .chunks_exact(3)
            .filter(|p| p[0] > 150 && p[1] < 130 && p[2] < 90 && p[0] as i32 - p[1] as i32 > 60)
            .count();
        assert!(orange > 3000, "orange pixels: {orange}");
        assert!(r.rgb[..3] != [0, 0, 0], "sky should not be black");
    }

    #[test]
    fn normal_pass_writes_encoded_normals_on_black() {
        let film = crate::films::starter::film();
        let (cam, faces) = sample(&film, 0, 4, false, &Format::LANDSCAPE, MAX_TRIANGLES).unwrap();
        let mut r = Raster::new();
        r.frame(&cam, &faces);
        assert_eq!(&r.rgb[..3], &[0, 0, 0], "normal pass sky is black");
        let lit = r.rgb.chunks_exact(3).filter(|p| p != &[0, 0, 0]).count();
        assert!(lit > 3000, "normal pixels: {lit}");
        let distinct: std::collections::HashSet<[u8; 3]> = r
            .rgb
            .chunks_exact(3)
            .filter(|p| p != &[0, 0, 0])
            .map(|p| [p[0], p[1], p[2]])
            .collect();
        assert!(
            distinct.len() > 3,
            "normals should vary by face: {}",
            distinct.len()
        );
    }

    #[test]
    fn clean_pass_hides_subjects() {
        let film = crate::films::starter::film();
        let (_, with) = sample(&film, 0, 0, false, &Format::LANDSCAPE, MAX_TRIANGLES).unwrap();
        let (_, without) = sample(&film, 0, 0, true, &Format::LANDSCAPE, MAX_TRIANGLES).unwrap();
        assert!(with.len() > without.len());
    }

    #[test]
    fn vertical_frame_keeps_the_lens_on_the_long_side() {
        let film = crate::films::starter::film();
        let (land, _) = sample(&film, 0, 0, false, &Format::LANDSCAPE, MAX_TRIANGLES).unwrap();
        let (vert, _) = sample(&film, 0, 0, false, &Format::VERTICAL, MAX_TRIANGLES).unwrap();
        assert!(
            (land.focal - vert.focal).abs() < 1e-9,
            "{} vs {}",
            land.focal,
            vert.focal
        );
        assert_eq!((vert.width, vert.height), (1080, 1920));
    }

    #[test]
    fn vertical_render_has_the_right_buffer_size() {
        let film = crate::films::starter::film();
        let fmt = Format::VERTICAL.scaled(0.25);
        assert_eq!(fmt, Format { w: 270, h: 480 });
        let (cam, faces) = sample(&film, 0, 0, false, &fmt, MAX_TRIANGLES).unwrap();
        let mut r = Raster::new();
        r.frame(&cam, &faces);
        assert_eq!(r.rgb.len(), 270 * 480 * 3);
    }

    #[test]
    fn budget_tiers_follow_explicit_vram() {
        assert_eq!(Budget::resolve(Some(16.0), None).tier, Tier::A);
        assert_eq!(
            Budget::resolve(Some(8.0), None).max_triangles,
            MAX_TRIANGLES
        );
        assert_eq!(Budget::resolve(Some(8.0), None).shadow_cap, 4096);
        assert_eq!(Budget::resolve(Some(6.0), None).tier, Tier::B);
        assert_eq!(Budget::resolve(Some(6.0), None).max_triangles, 8_000_000);
        assert_eq!(Budget::resolve(Some(6.0), None).shadow_cap, 2048);
        let c = Budget::resolve(Some(4.0), None);
        assert_eq!(
            (c.tier, c.max_triangles, c.planar_only),
            (Tier::C, 2_000_000, true)
        );
    }

    #[test]
    fn budget_defaults_without_explicit_vram() {
        assert_eq!(
            Budget::resolve(None, Some(GpuKind::Integrated)).tier,
            Tier::C
        );
        assert_eq!(Budget::resolve(None, Some(GpuKind::Discrete)).tier, Tier::B);
        assert_eq!(Budget::resolve(None, Some(GpuKind::Virtual)).tier, Tier::B);
        assert_eq!(Budget::resolve(None, None).tier, Tier::B);
        // Explicit VRAM wins over the adapter kind.
        assert_eq!(
            Budget::resolve(Some(8.0), Some(GpuKind::Integrated)).tier,
            Tier::A
        );
    }

    #[test]
    fn pbr_materials_respond_to_metal_roughness_and_emissive() {
        use crate::scene::pack_material;
        let base = v(200.0, 40.0, 30.0);
        let n = v(0.0, 1.0, 0.0);
        let eye = v(0.0, 3.0, 0.0);
        let p = O;
        let sun = v(0.3, 0.9, 0.2).unit();
        let h = v(90.0, 120.0, 160.0);
        let s = v(220.0, 225.0, 235.0);
        let metal = pbr_shade(base, n, eye, p, sun, h, s, pack_material(0.25, 1.0, 0.0));
        let dielec = pbr_shade(base, n, eye, p, sun, h, s, pack_material(0.25, 0.0, 0.0));
        assert!(metal.x > metal.y * 2.0, "metal keeps base tint: {metal:?}");
        assert!(
            dielec.y > metal.y || dielec.x > metal.x,
            "different response"
        );
        let mirror = pbr_shade(
            base,
            n,
            v(0.0, 1.0, 1.2).unit(),
            p,
            sun,
            h,
            s,
            pack_material(0.05, 0.0, 0.0),
        );
        let matte = pbr_shade(
            base,
            n,
            v(0.0, 1.0, 1.2).unit(),
            p,
            sun,
            h,
            s,
            pack_material(0.95, 0.0, 0.0),
        );
        assert!(
            mirror.x + mirror.y + mirror.z >= matte.x + matte.y + matte.z,
            "gloss adds specular"
        );
        let glow = pbr_shade(
            base,
            n,
            eye,
            p,
            v(0.0, -1.0, 0.0),
            h,
            s,
            pack_material(0.8, 0.0, 1.0),
        );
        assert!(
            glow.x > 250.0,
            "emissive survives without direct light: {glow:?}"
        );
    }

    #[test]
    fn volumetric_fog_occludes_far_and_lights_toward_sun() {
        let cam = Cam {
            eye: v(0.0, 1.6, 4.0),
            right: v(1.0, 0.0, 0.0),
            up: v(0.0, 1.0, 0.0),
            forward: v(0.0, 0.0, -1.0),
            sun: v(0.2, 0.8, -0.5).unit(),
            sky: v(120.0, 160.0, 220.0),
            horizon: v(220.0, 230.0, 245.0),
            focal: 400.0,
            far_fog: 90.0,
            dist: 4.0,
            near_z: 0.035,
            shadows: false,
            width: 64,
            height: 64,
            layer: 0,
        };
        let base_face = |z: f64| Face {
            a: v(-0.3, 1.5, z),
            b: v(0.3, 1.5, z),
            c: v(0.0, 2.1, z),
            col: 0x808080,
            group: 1,
            mat: 0,
        };
        let mut near = Raster::new();
        near.frame(&cam, &[base_face(-1.0)]);
        let before: Vec<u8> = near.rgb.clone();
        near.volumetric_fog(0.8, v(0.02, 0.03, 0.06), 0.25);
        assert_ne!(before, near.rgb, "fog must change the frame");
        let mut far = Raster::new();
        far.frame(&cam, &[base_face(-30.0)]);
        let before_far: Vec<u8> = far.rgb.clone();
        far.volumetric_fog(0.8, v(0.02, 0.03, 0.06), 0.25);
        let lum = |b: &[u8]| b.iter().map(|x| *x as u64).sum::<u64>() as f64 / b.len() as f64;
        let delta_near = (lum(&near.rgb) - lum(&before)).abs();
        let delta_far = (lum(&far.rgb) - lum(&before_far)).abs();
        assert!(
            delta_far > delta_near,
            "longer ray scatters more: {delta_far} vs {delta_near}"
        );
        assert!(
            near.rgb.iter().all(|x| *x > 0),
            "fog keeps the image visible"
        );
        let mut off = Raster::new();
        off.frame(&cam, &[base_face(-1.0)]);
        off.volumetric_fog(0.0, v(0.02, 0.03, 0.06), 0.25);
        assert_eq!(before, off.rgb, "density zero leaves the frame untouched");
    }

    #[test]
    fn dof_blurs_out_of_focus_and_keeps_focus_plane() {
        let cam = Cam {
            eye: v(0.0, 0.0, 0.0),
            right: X,
            up: Y,
            forward: Z,
            sun: Y,
            sky: O,
            horizon: O,
            focal: 1.0,
            far_fog: 45.0,
            dist: 1.0,
            near_z: 0.035,
            shadows: false,
            width: 64,
            height: 64,
            layer: 0,
        };
        let (w, h) = (64usize, 64usize);
        let mut r = Raster::new();
        r.w = w;
        r.h = h;
        r.cam = cam;
        r.inv_depth = vec![0.2; w * h]; // z = 5 m everywhere
        r.rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let c = if (x / 4 + y / 4) % 2 == 0 {
                    240u8
                } else {
                    15u8
                };
                let i = (y * w + x) * 3;
                r.rgb[i] = c;
                r.rgb[i + 1] = c;
                r.rgb[i + 2] = c;
            }
        }
        let contrast = |rgb: &[u8]| -> f64 {
            rgb.iter().map(|x| (*x as f64 - 127.5).powi(2)).sum::<f64>() / rgb.len() as f64
        };
        let before = contrast(&r.rgb);
        let mut in_focus = Raster::new();
        in_focus.w = w;
        in_focus.h = h;
        in_focus.cam = cam;
        in_focus.inv_depth = vec![0.2; w * h];
        in_focus.rgb = r.rgb.clone();
        in_focus.depth_of_field(5.0, 1.0);
        assert_eq!(in_focus.rgb, r.rgb, "focus plane stays sharp");
        r.depth_of_field(1.0, 1.0);
        assert_ne!(r.rgb, in_focus.rgb);
        assert!(contrast(&r.rgb) < before, "out of focus lowers contrast");
        assert!(dof_coc_px(2.0, 5.0, 1.0, 1080, 1920) > dof_coc_px(3.5, 5.0, 1.0, 1080, 1920));
        assert_eq!(dof_coc_px(5.0, 5.0, 1.0, 1080, 1920), 0.0);
    }

    #[test]
    fn budget_decimation_and_queue_follow_tier() {
        let b = Budget::resolve(Some(6.0), None);
        assert_eq!(b.initial_decimate(), Some(0.5));
        assert_eq!(b.asset_cap(), 2_000_000);
        assert_eq!(b.queue_depth(), 1);
        assert_eq!(b.label(), "b");
        let c = Budget::resolve(Some(4.0), None);
        assert_eq!(c.initial_decimate(), Some(0.2));
        assert_eq!(c.asset_cap(), 500_000);
        assert_eq!(c.queue_depth(), 3);
        assert_eq!(Budget::resolve(Some(8.0), None).initial_decimate(), None);
    }
}
