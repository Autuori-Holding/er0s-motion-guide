//! Deterministic geometric eyes: motion segmentation of subjects per shot.
//! Background subtraction on small grayscale samples plus a ground-plane
//! projection through the template's virtual default camera. Std-only.

use crate::math::*;

pub const TEMPLATE_EYE: [f64; 3] = [0.0, 2.8, 9.0];
pub const TEMPLATE_LOOK: [f64; 3] = [0.0, 1.0, 0.0];
pub const TEMPLATE_FOCAL_MM: f64 = 35.0;

#[derive(Clone, Debug)]
pub struct Blob {
    pub centre_px: [f64; 2],
    pub bbox_px: [f64; 4], // min_x, min_y, max_x, max_y
    pub area: usize,
    pub conf: f64,
}

/// Segment moving subjects: pixels differing from the first sample
/// (background) by more than `thresh` gray levels in any later sample.
/// Returns 4-connected blobs sorted by area descending.
pub fn segment_subjects(
    frames: &[Vec<u8>],
    w: usize,
    h: usize,
    thresh: u8,
    min_area: usize,
) -> Vec<Blob> {
    if frames.is_empty() || w == 0 || h == 0 {
        return Vec::new();
    }
    let bg = &frames[0];
    let mut mask = vec![false; w * h];
    for f in &frames[1..] {
        if f.len() < w * h {
            continue;
        }
        for i in 0..w * h {
            if (f[i] as i32 - bg[i] as i32).abs() > thresh as i32 {
                mask[i] = true;
            }
        }
    }
    let mut seen = vec![false; w * h];
    let mut blobs = Vec::new();
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut minx, mut miny, mut maxx, mut maxy) = (w, h, 0usize, 0usize);
        let (mut area, mut sx, mut sy) = (0usize, 0f64, 0f64);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            area += 1;
            sx += x as f64;
            sy += y as f64;
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx >= w || ny >= h {
                    continue;
                }
                let j = ny * w + nx;
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if area >= min_area {
            let bbox_area = ((maxx - minx + 1) * (maxy - miny + 1)) as f64;
            blobs.push(Blob {
                centre_px: [sx / area as f64, sy / area as f64],
                bbox_px: [minx as f64, miny as f64, maxx as f64, maxy as f64],
                area,
                conf: (area as f64 / bbox_area.max(1.0)).clamp(0.0, 1.0),
            });
        }
    }
    blobs.sort_by_key(|b| std::cmp::Reverse(b.area));
    blobs
}

/// Project a sample pixel through a virtual camera onto the ground plane
/// y=0. Returns None when the ray misses the ground in front of the camera.
pub fn ground_point(px: f64, py: f64, w: f64, h: f64, eye: V, look: V, focal_mm: f64) -> Option<V> {
    let fwd = (look - eye).unit();
    let right = fwd.cross(Y).unit();
    let up = right.cross(fwd);
    let focal_px = focal_mm * w / 36.0;
    let dir = (fwd + right * ((px - w / 2.0) / focal_px) + up * ((h / 2.0 - py) / focal_px)).unit();
    if dir.y >= -1e-6 {
        return None;
    }
    let t = -eye.y / dir.y;
    if !(0.5..=60.0).contains(&t) {
        return None;
    }
    Some(eye + dir * t)
}

#[derive(Clone, Debug)]
pub struct WorldSubject {
    pub centre: [f64; 3],
    pub size: [f64; 3],
    pub depth_m: f64,
    pub conf: f64,
}

/// Convert pixel blobs to standing world subjects via the template camera.
pub fn blobs_to_world(blobs: &[Blob], w: f64, h: f64) -> Vec<WorldSubject> {
    let eye = v(TEMPLATE_EYE[0], TEMPLATE_EYE[1], TEMPLATE_EYE[2]);
    let look = v(TEMPLATE_LOOK[0], TEMPLATE_LOOK[1], TEMPLATE_LOOK[2]);
    let focal_px = TEMPLATE_FOCAL_MM * w / 36.0;
    let mut out = Vec::new();
    for b in blobs {
        let Some(g) = ground_point(
            b.centre_px[0],
            b.bbox_px[3],
            w,
            h,
            eye,
            look,
            TEMPLATE_FOCAL_MM,
        ) else {
            continue;
        };
        let dist = (g - eye).len();
        let hh = ((b.bbox_px[3] - b.bbox_px[1] + 1.0) * dist / focal_px).max(0.05);
        let ww = ((b.bbox_px[2] - b.bbox_px[0] + 1.0) * dist / focal_px).max(0.05);
        out.push(WorldSubject {
            centre: [g.x, hh / 2.0, g.z],
            size: [ww, hh, ww * 0.6],
            depth_m: dist,
            conf: b.conf,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(w: usize, h: usize, v: u8) -> Vec<u8> {
        vec![v; w * h]
    }

    #[test]
    fn segments_a_moving_rectangle() {
        let (w, h) = (32usize, 24usize);
        let bg = blank(w, h, 0);
        let mut fg = bg.clone();
        for y in 8..14 {
            for x in 10..16 {
                fg[y * w + x] = 200;
            }
        }
        let blobs = segment_subjects(&[bg, fg], w, h, 24, 10);
        assert_eq!(blobs.len(), 1);
        let b = &blobs[0];
        assert_eq!(b.bbox_px, [10.0, 8.0, 15.0, 13.0]);
        assert!((b.centre_px[0] - 12.5).abs() < 0.01, "{b:?}");
        assert!((b.centre_px[1] - 10.5).abs() < 0.01, "{b:?}");
        assert!((b.conf - 1.0).abs() < 0.01, "{b:?}");
    }

    #[test]
    fn static_scene_has_no_subjects() {
        let (w, h) = (32usize, 24usize);
        let frames = vec![blank(w, h, 90), blank(w, h, 90), blank(w, h, 95)];
        assert!(segment_subjects(&frames, w, h, 24, 10).is_empty());
        assert!(segment_subjects(&[], w, h, 24, 10).is_empty());
    }

    #[test]
    fn ground_projection_hits_plane_beyond_look() {
        let eye = v(0.0, 2.8, 9.0);
        let look = v(0.0, 1.0, 0.0);
        let p = ground_point(80.0, 45.0, 160.0, 90.0, eye, look, 35.0).unwrap();
        assert!(p.y.abs() < 1e-6, "{p:?}");
        assert!(p.z < 0.0, "centre ray continues past the look point: {p:?}");
        assert!(ground_point(80.0, 2.0, 160.0, 90.0, eye, look, 35.0).is_none());
    }
}
