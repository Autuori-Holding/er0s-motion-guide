use std::ops::{Add, Mul, Neg, Sub};

pub const PI: f64 = std::f64::consts::PI;

pub fn sat(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let x = sat((x - a) / (b - a));
    x * x * (3.0 - 2.0 * x)
}
#[allow(dead_code)] // film-author helper
pub fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
#[allow(dead_code)] // film-author helper
pub fn noise(mut i: u32) -> f64 {
    i ^= i >> 16;
    i = i.wrapping_mul(0x7feb352d);
    i ^= i >> 15;
    i = i.wrapping_mul(0x846ca68b);
    i ^= i >> 16;
    i as f64 / 4294967296.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v(x: f64, y: f64, z: f64) -> V {
    V { x, y, z }
}
pub const X: V = v(1.0, 0.0, 0.0);
pub const Y: V = v(0.0, 1.0, 0.0);
pub const Z: V = v(0.0, 0.0, 1.0);
pub const O: V = v(0.0, 0.0, 0.0);

impl Add for V {
    type Output = V;
    fn add(self, b: V) -> V {
        v(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, b: V) -> V {
        v(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}
impl Mul<f64> for V {
    type Output = V;
    fn mul(self, k: f64) -> V {
        v(self.x * k, self.y * k, self.z * k)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        v(-self.x, -self.y, -self.z)
    }
}

impl V {
    pub fn times(self, b: V) -> V {
        v(self.x * b.x, self.y * b.y, self.z * b.z)
    }
    pub fn dot(self, b: V) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }
    pub fn cross(self, b: V) -> V {
        v(
            self.y * b.z - self.z * b.y,
            self.z * b.x - self.x * b.z,
            self.x * b.y - self.y * b.x,
        )
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> V {
        self * (1.0 / self.len().max(1e-10))
    }
    pub fn lerp(self, b: V, t: f64) -> V {
        self + (b - self) * t
    }
}

pub fn vmix(a: V, b: V, t: f64) -> V {
    a.lerp(b, t)
}

/// Rotation basis (columns x, y, z). Default is identity.
#[derive(Clone, Copy, Debug)]
pub struct Basis {
    pub x: V,
    pub y: V,
    pub z: V,
}
impl Default for Basis {
    fn default() -> Self {
        Basis { x: X, y: Y, z: Z }
    }
}

impl Basis {
    pub fn apply(&self, p: V) -> V {
        self.x * p.x + self.y * p.y + self.z * p.z
    }
    pub fn compose(&self, b: Basis) -> Basis {
        Basis {
            x: self.apply(b.x),
            y: self.apply(b.y),
            z: self.apply(b.z),
        }
    }
}
pub fn rx(a: f64) -> Basis {
    Basis {
        x: X,
        y: v(0.0, a.cos(), a.sin()),
        z: v(0.0, -a.sin(), a.cos()),
    }
}
pub fn ry(a: f64) -> Basis {
    Basis {
        x: v(a.cos(), 0.0, -a.sin()),
        y: Y,
        z: v(a.sin(), 0.0, a.cos()),
    }
}
pub fn rz(a: f64) -> Basis {
    Basis {
        x: v(a.cos(), a.sin(), 0.0),
        y: v(-a.sin(), a.cos(), 0.0),
        z: Z,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub o: V,
    pub b: Basis,
}
impl Frame {
    pub fn apply(&self, p: V) -> V {
        self.o + self.b.apply(p)
    }
    pub fn at(&self, p: V, r: Basis) -> Frame {
        Frame {
            o: self.apply(p),
            b: self.b.compose(r),
        }
    }
}

/// 0xRRGGBB -> components in 0..255
pub fn rgb(c: u32) -> V {
    v(
        ((c >> 16) & 255) as f64,
        ((c >> 8) & 255) as f64,
        (c & 255) as f64,
    )
}
