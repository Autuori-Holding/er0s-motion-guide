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
/// Emissive faces drawn last with depth test off (sun core, halo).
pub const OVERLAY: u32 = 14;

/// Packed material sentinel for the stylised flat look used by built-in films.
pub const MAT_LEGACY: u32 = 0;
const MAT_PBR: u32 = 0x8000_0000;
const MAT_UNIT: f32 = 255.0;

/// Pack a glTF-style metallic/roughness material into a `u32` carried by every
/// face. Bit 31 marks the PBR path, so `MAT_LEGACY` keeps old films identical.
pub fn pack_material(roughness: f32, metallic: f32, emissive: f32) -> u32 {
    let byte = |x: f32| ((x.clamp(0.0, 1.0)) * MAT_UNIT).round() as u32 & 255;
    MAT_PBR | byte(roughness) | (byte(metallic) << 8) | (byte(emissive) << 16)
}

pub fn is_pbr(mat: u32) -> bool {
    mat & MAT_PBR != 0
}

pub fn material_roughness(mat: u32) -> f64 {
    (mat & 255) as f64 / MAT_UNIT as f64
}

pub fn material_metallic(mat: u32) -> f64 {
    ((mat >> 8) & 255) as f64 / MAT_UNIT as f64
}

pub fn material_emissive(mat: u32) -> f64 {
    ((mat >> 16) & 255) as f64 / MAT_UNIT as f64
}

#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub a: V,
    pub b: V,
    pub c: V,
    pub col: u32,
    pub group: u32,
    /// `MAT_LEGACY` or a `pack_material` value.
    pub mat: u32,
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
    /// Planar contact shadows; space scenes switch them off.
    pub shadows: bool,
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
            shadows: true,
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
        self.tri_mat(a, b, c, col, MAT_LEGACY);
    }
    pub fn tri_mat(&mut self, a: V, b: V, c: V, col: u32, mat: u32) {
        self.triangles.push(Face {
            a,
            b,
            c,
            col,
            group: self.group,
            mat,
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
        // Latitude rings from the south pole to the north pole. Every band
        // is two triangles per quad: the old code emitted one triangle per
        // quad (and a degenerate one in the lower half), which left diamond
        // holes all over the sphere. Fixed-size stack rings (n <= 32) keep
        // particle-heavy scenes allocation-free.
        let mut rings = [[O; 32]; 17];
        for (j, row) in rings.iter_mut().enumerate().take(n / 2 + 1) {
            let a = PI * (j as f64 / (n / 2) as f64 - 0.5);
            for (i, slot) in row.iter_mut().enumerate().take(n) {
                let b = 2.0 * PI * i as f64 / n as f64;
                *slot = t.apply(v(a.cos() * b.sin(), a.sin(), a.cos() * b.cos()).times(size));
            }
        }
        for j in 0..n / 2 {
            for i in 0..n {
                let i2 = (i + 1) % n;
                let a = rings[j][i];
                let b = rings[j][i2];
                let c = rings[j + 1][i2];
                let d = rings[j + 1][i];
                self.tri(d, c, b, col);
                self.tri(d, b, a, col);
            }
        }
    }

    // Film-author API: unused by the bundled films.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn beam(&mut self, f: Frame, a: V, b: V, r: f64, s: f64, k: u32, n: i32, d: f64) {
        self.tube(f.apply(a), f.apply(b), r, s, k, n, d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ball_is_watertight() {
        let mut s = Scene::new(false);
        s.ball(
            Frame::default(),
            O,
            v(1.0, 1.0, 1.0),
            0xff0000,
            Basis::default(),
            8,
        );
        // 4 latitude bands x 8 segments x 2 triangles per quad.
        assert_eq!(s.triangles.len(), 64);
        let area: f64 = s
            .triangles
            .iter()
            .map(|f| (f.b - f.a).cross(f.c - f.a).len() * 0.5)
            .sum();
        // Inscribed polyhedron area is just under the sphere's 4*pi.
        assert!(area > 10.0 && area < 12.6, "area {area}");
    }

    #[test]
    fn ball_at_min_segments_still_draws() {
        let mut s = Scene::new(false);
        s.ball(
            Frame::default(),
            O,
            v(1.0, 1.0, 1.0),
            0xff0000,
            Basis::default(),
            4,
        );
        assert_eq!(s.triangles.len(), 16);
    }
}
