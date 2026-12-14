use crate::math::*;

pub const GROUND: u32 = 0;
pub const SET: u32 = 1;
pub const PROP: u32 = 2;
pub const LEAD: u32 = 4;
#[allow(dead_code)] // film-author group ids
pub const SECOND: u32 = 8;
#[allow(dead_code)]
pub const CROWD: u32 = 9;
#[allow(dead_code)]
pub const FX: u32 = 10;
#[allow(dead_code)]
pub const BACKDROP: u32 = 11;

#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub a: V,
    pub b: V,
    pub c: V,
    pub col: u32,
    pub group: u32,
}

/// Metres, Y up, right-handed.
pub struct Scene {
    pub triangles: Vec<Face>,
    pub cam: V,
    pub look: V,
    pub lens: f64,
    pub roll: f64,
    pub far_fog: f64,
    pub high: V,
    pub low: V,
    pub sun: V,
    pub group: u32,
    pub empty: bool,
}

impl Scene {
    pub fn new(empty: bool) -> Self {
        Scene {
            triangles: Vec::with_capacity(30000),
            cam: O,
            look: O,
            lens: 35.0,
            roll: 0.0,
            far_fog: 90.0,
            high: v(117.0, 133.0, 150.0),
            low: v(232.0, 225.0, 206.0),
            sun: v(0.65, 0.83, 0.42),
            group: GROUND,
            empty,
        }
    }
    pub fn camera(&mut self, c: V, l: V, mm: f64) {
        self.camera_roll(c, l, mm, 0.0)
    }
    pub fn camera_roll(&mut self, c: V, l: V, mm: f64, r: f64) {
        self.cam = c;
        self.look = l;
        self.lens = mm;
        self.roll = r;
    }
    pub fn tri(&mut self, a: V, b: V, c: V, col: u32) {
        self.triangles.push(Face {
            a,
            b,
            c,
            col,
            group: self.group,
        });
    }
    pub fn quad(&mut self, a: V, b: V, c: V, d: V, k: u32) {
        self.tri(a, b, c, k);
        self.tri(a, c, d, k);
    }

    /// Simple box, centred at `p`, size `whd`.
    pub fn cuboid(&mut self, t: Frame, p: V, whd: V, col: u32) {
        self.cuboid_ex(t, p, whd, col, Basis::default(), v(1.0, 1.0, 1.0), 0.0)
    }
    /// Box with rotation, top taper (`top`) and shear.
    #[allow(clippy::too_many_arguments)]
    pub fn cuboid_ex(&mut self, t: Frame, p: V, whd: V, col: u32, r: Basis, top: V, shear: f64) {
        let t = t.at(p, r);
        let pts: [V; 8] = core::array::from_fn(|i| {
            let mut q = v(
                if i & 1 != 0 { 0.5 } else { -0.5 },
                if i & 2 != 0 { 0.5 } else { -0.5 },
                if i & 4 != 0 { 0.5 } else { -0.5 },
            )
            .times(whd);
            if i & 2 != 0 {
                q = q.times(top);
                q.z += shear;
            }
            t.apply(q)
        });
        const Q: [[usize; 4]; 6] = [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
        ];
        for q in Q.iter() {
            self.quad(pts[q[0]], pts[q[1]], pts[q[2]], pts[q[3]], col);
        }
    }

    // Film-author API: unused by the bundled films.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn tube(&mut self, a: V, b: V, r: f64, s: f64, col: u32, n: i32, flat: f64) {
        let u = (b - a).unit();
        let vv = (if u.x.abs() < 0.96 { X } else { Y }).cross(u).unit();
        let w = u.cross(vv);
        let mut prev = vv * flat;
        for i in 1..=n {
            let th = 2.0 * PI * i as f64 / n as f64;
            let q = vv * (th.cos() * flat) + w * th.sin();
            self.quad(a + prev * r, b + prev * s, b + q * s, a + q * r, col);
            if r > 0.0 {
                self.tri(a, a + prev * r, a + q * r, col);
            }
            if s > 0.0 {
                self.tri(b, b + q * s, b + prev * s, col);
            }
            prev = q;
        }
    }

    pub fn ball(&mut self, t: Frame, p: V, size: V, col: u32, r: Basis, n: i32) {
        let t = t.at(p, r);
        let n = n.clamp(4, 32) as usize;
        let mut ring = [O; 33];
        for j in 0..=n / 2 {
            let a = PI * (j as f64 / (n / 2) as f64 - 0.5);
            let points: Vec<V> = (0..=n)
                .map(|i| {
                    let b = 2.0 * PI * i as f64 / n as f64;
                    t.apply(v(a.cos() * b.sin(), a.sin(), a.cos() * b.cos()).times(size))
                })
                .collect();
            if j > 0 {
                for (pair, prev_pair) in points.windows(2).zip(ring[..=n].windows(2)) {
                    let (prev, q) = (pair[0], pair[1]);
                    if j > 1 {
                        self.tri(prev, prev_pair[1], q, col);
                    }
                    if j < n / 2 {
                        self.tri(prev, q, pair[0], col);
                    }
                }
            }
            ring[..=n].copy_from_slice(&points);
        }
    }

    // Film-author API: unused by the bundled films.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn beam(&mut self, f: Frame, a: V, b: V, r: f64, s: f64, k: u32, n: i32, d: f64) {
        self.tube(f.apply(a), f.apply(b), r, s, k, n, d);
    }
}
