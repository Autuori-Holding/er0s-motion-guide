---
modello: auto
tipo: file
file:
  - src/shotqa.rs
---
GOAL: Create src/shotqa.rs with shot-vocabulary classification and occlusion QA helpers, plus unit tests.

1. Create `src/shotqa.rs` with exactly this code:

```rust
//! Shot vocabulary and occlusion QA for scene facts. Pure functions, no I/O.
use crate::math::*;
use crate::scene::Face;

/// Shot size name from the fraction of frame height the subject fills.
pub fn classify_size(fill: f64) -> &'static str {
    if fill >= 0.80 {
        "extreme close-up"
    } else if fill >= 0.55 {
        "close-up"
    } else if fill >= 0.35 {
        "medium close-up"
    } else if fill >= 0.22 {
        "medium shot"
    } else if fill >= 0.12 {
        "medium long shot"
    } else if fill >= 0.05 {
        "long shot"
    } else {
        "extreme long shot"
    }
}

/// View name from camera azimuth around the subject in degrees.
/// Azimuth is atan2(cam.x - subj.x, cam.z - subj.z): 0 means the camera sits
/// on the +Z side. The subject is assumed to face +Z, so a camera at +90
/// degrees sees its left profile.
pub fn classify_view(azimuth_deg: f64) -> String {
    let a = (azimuth_deg + 180.0).rem_euclid(360.0) - 180.0;
    let abs = a.abs();
    let side = if a >= 0.0 { "left" } else { "right" };
    if abs <= 22.5 {
        "front".to_string()
    } else if abs <= 67.5 {
        format!("three-quarter front ({side})")
    } else if abs <= 112.5 {
        format!("{side} profile")
    } else if abs <= 157.5 {
        format!("three-quarter back ({side})")
    } else {
        "back".to_string()
    }
}

/// Camera level name from heights: `dy` is camera height minus target height in metres.
pub fn classify_level(dy: f64) -> &'static str {
    if dy < -1.5 {
        "low angle (knee level)"
    } else if dy < 0.5 {
        "eye level"
    } else if dy < 2.5 {
        "high angle"
    } else {
        "overhead"
    }
}

/// Moller-Trumbore ray/triangle test. Returns the hit distance along `dir`
/// (not normalised) or None on miss, parallel, or behind the origin.
pub fn ray_triangle(origin: V, dir: V, a: V, b: V, c: V) -> Option<f64> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let tv = origin - a;
    let u = tv.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tv.cross(e1);
    let v = q.dot(dir) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = q.dot(e2) * inv;
    if t > 1e-6 { Some(t) } else { None }
}

/// True when any face blocks the eye-to-target segment (0.35 m tolerance for
/// the subject's own surface).
pub fn occluded(eye: V, target: V, faces: &[Face]) -> bool {
    let dir = target - eye;
    let dist = dir.len();
    if dist < 1e-6 {
        return false;
    }
    let unit = dir * (1.0 / dist);
    faces
        .iter()
        .filter_map(|f| ray_triangle(eye, unit, f.a, f.b, f.c))
        .any(|t| t < dist - 0.35)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri(a: V, b: V, c: V) -> Face {
        Face { a, b, c, col: 0, group: 0 }
    }

    #[test]
    fn size_bands() {
        assert_eq!(classify_size(0.9), "extreme close-up");
        assert_eq!(classify_size(0.6), "close-up");
        assert_eq!(classify_size(0.4), "medium close-up");
        assert_eq!(classify_size(0.25), "medium shot");
        assert_eq!(classify_size(0.15), "medium long shot");
        assert_eq!(classify_size(0.08), "long shot");
        assert_eq!(classify_size(0.02), "extreme long shot");
    }

    #[test]
    fn view_bands() {
        assert_eq!(classify_view(0.0), "front");
        assert_eq!(classify_view(45.0), "three-quarter front (left)");
        assert_eq!(classify_view(-45.0), "three-quarter front (right)");
        assert_eq!(classify_view(90.0), "left profile");
        assert_eq!(classify_view(-90.0), "right profile");
        assert_eq!(classify_view(180.0), "back");
    }

    #[test]
    fn level_bands() {
        assert_eq!(classify_level(-2.0), "low angle (knee level)");
        assert_eq!(classify_level(0.0), "eye level");
        assert_eq!(classify_level(1.5), "high angle");
        assert_eq!(classify_level(4.0), "overhead");
    }

    #[test]
    fn ray_hits_misses_and_behind() {
        let (a, b, c) = (v(-1.0, -1.0, 5.0), v(1.0, -1.0, 5.0), v(0.0, 1.0, 5.0));
        let hit = ray_triangle(v(0.0, 0.0, 0.0), v(0.0, 0.0, 1.0), a, b, c).unwrap();
        assert!((hit - 5.0).abs() < 1e-9, "{hit}");
        assert!(ray_triangle(v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), a, b, c).is_none());
        assert!(ray_triangle(v(0.0, 0.0, 0.0), v(0.0, 0.0, -1.0), a, b, c).is_none());
    }

    #[test]
    fn occlusion_wall_blocks_target() {
        let wall = tri(v(-2.0, -2.0, 3.0), v(2.0, -2.0, 3.0), v(0.0, 2.0, 3.0));
        let target_tri = tri(v(-0.5, -0.5, 6.0), v(0.5, -0.5, 6.0), v(0.0, 0.5, 6.0));
        let (eye, tgt) = (v(0.0, 0.0, 0.0), v(0.0, 0.0, 6.0));
        assert!(occluded(eye, tgt, &[wall.clone(), target_tri.clone()]));
        assert!(!occluded(eye, tgt, &[target_tri]));
    }
}
```

2. Do nothing else. Do not edit any other file. Do not add the module to main.rs (the coordinator wires it in).

CHECK:
- `src/shotqa.rs` exists with the 5 tests listed above (size_bands, view_bands, level_bands, ray_hits_misses_and_behind, occlusion_wall_blocks_target)
- the only file touched is `src/shotqa.rs`
