//! Frame post-effects: safe zones, mosaic, blur.
#![allow(unused_imports)]

use crate::*;

/// Tint the areas that phone UIs cover: top bar, caption and buttons at the bottom, action rail on the right.
pub(crate) fn safe_overlay(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    let top = (h as f64 * 0.06) as usize;
    let bottom = (h as f64 * 0.87) as usize;
    let right_x = (w as f64 * 0.88) as usize;
    let right_y = (h as f64 * 0.45) as usize;
    for y in 0..h {
        for x in 0..w {
            if y < top || y >= bottom || (x >= right_x && y >= right_y) {
                let i = (y * w + x) * ch;
                let p = &mut buf[i..i + 3];
                p[0] = ((p[0] as u32 * 55 + 220 * 45) / 100) as u8;
                p[1] = ((p[1] as u32 * 55 + 40 * 45) / 100) as u8;
                p[2] = ((p[2] as u32 * 55 + 40 * 45) / 100) as u8;
            }
        }
    }
}

pub(crate) const MOSAIC_COLS: usize = 96;

pub(crate) const BLUR_COLS: usize = 32;

pub(crate) const BLUR_PLATE_WIDTH: usize = 320;

pub(crate) const BLUR_SIGMA_AT_BASE: f64 = 25.0;

pub(crate) const BLUR_BASE_WIDTH: f64 = 1280.0;

pub(crate) fn grid_rows(cols: usize, w: usize, h: usize) -> usize {
    (((cols * h) as f64 / w.max(1) as f64).round() as usize).max(1)
}

pub(crate) fn cell_averages(
    buf: &[u8],
    w: usize,
    h: usize,
    ch: usize,
    cols: usize,
    rows: usize,
) -> Vec<f32> {
    debug_assert!(buf.len() >= w * h * ch);
    let mut out = vec![0f32; cols * rows * 3];
    for r in 0..rows {
        let y0 = r * h / rows;
        let y1 = (((r + 1) * h) / rows).max(y0 + 1).min(h);
        for c in 0..cols {
            let x0 = c * w / cols;
            let x1 = (((c + 1) * w) / cols).max(x0 + 1).min(w);
            let mut sum = [0f64; 3];
            let mut n = 0f64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * ch;
                    for k in 0..3 {
                        sum[k] += buf[i + k] as f64;
                    }
                    n += 1.0;
                }
            }
            let o = (r * cols + c) * 3;
            for k in 0..3 {
                out[o + k] = (sum[k] / n.max(1.0)) as f32;
            }
        }
    }
    out
}

pub(crate) fn bilinear_up(src: &[f32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    let mut out = vec![0f32; dw * dh * 3];
    for y in 0..dh {
        let fy = (((y as f64 + 0.5) * sh as f64 / dh.max(1) as f64) - 0.5)
            .clamp(0.0, (sh.saturating_sub(1)) as f64);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh.saturating_sub(1));
        let ty = (fy - y0 as f64) as f32;
        for x in 0..dw {
            let fx = (((x as f64 + 0.5) * sw as f64 / dw.max(1) as f64) - 0.5)
                .clamp(0.0, (sw.saturating_sub(1)) as f64);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw.saturating_sub(1));
            let tx = (fx - x0 as f64) as f32;
            let (a, b, cc, d) = (
                (y0 * sw + x0) * 3,
                (y0 * sw + x1) * 3,
                (y1 * sw + x0) * 3,
                (y1 * sw + x1) * 3,
            );
            let o = (y * dw + x) * 3;
            for k in 0..3 {
                let top = src[a + k] + (src[b + k] - src[a + k]) * tx;
                let bot = src[cc + k] + (src[d + k] - src[cc + k]) * tx;
                out[o + k] = top + (bot - top) * ty;
            }
        }
    }
    out
}

pub(crate) fn box_blur_f32(src: &[f32], w: usize, h: usize, radius: i32) -> Vec<f32> {
    let mut tmp = vec![0f32; src.len()];
    let mut out = vec![0f32; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for dx in -radius..=radius {
                let xx = (x as i32 + dx).clamp(0, (w - 1) as i32) as usize;
                let i = (y * w + xx) * 3;
                for k in 0..3 {
                    acc[k] += src[i + k];
                }
                n += 1.0;
            }
            let o = (y * w + x) * 3;
            for k in 0..3 {
                tmp[o + k] = acc[k] / n;
            }
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for dy in -radius..=radius {
                let yy = (y as i32 + dy).clamp(0, (h - 1) as i32) as usize;
                let i = (yy * w + x) * 3;
                for k in 0..3 {
                    acc[k] += tmp[i + k];
                }
                n += 1.0;
            }
            let o = (y * w + x) * 3;
            for k in 0..3 {
                out[o + k] = acc[k] / n;
            }
        }
    }
    out
}

pub(crate) fn apply_mosaic(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    let cols = MOSAIC_COLS;
    let rows = grid_rows(cols, w, h);
    let cells = cell_averages(buf, w, h, ch, cols, rows);
    for y in 0..h {
        let r = (y * rows / h.max(1)).min(rows - 1);
        for x in 0..w {
            let c = (x * cols / w.max(1)).min(cols - 1);
            let o = (r * cols + c) * 3;
            let i = (y * w + x) * ch;
            for k in 0..3 {
                buf[i + k] = cells[o + k].clamp(0.0, 255.0).round() as u8;
            }
        }
    }
}

pub(crate) fn apply_blur(buf: &mut [u8], w: usize, h: usize, ch: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let cols = BLUR_COLS;
    let rows = grid_rows(cols, w, h);
    let cells = cell_averages(buf, w, h, ch, cols, rows);
    let pw = w.min(BLUR_PLATE_WIDTH);
    let ph = ((pw * h) / w).max(1);
    let mut plate = bilinear_up(&cells, cols, rows, pw, ph);
    let sigma = BLUR_SIGMA_AT_BASE * pw as f64 / BLUR_BASE_WIDTH;
    let radius = (sigma.round() as i32).max(1);
    for _ in 0..3 {
        plate = box_blur_f32(&plate, pw, ph, radius);
    }
    let up = bilinear_up(&plate, pw, ph, w, h);
    for i in 0..w * h {
        for k in 0..3 {
            buf[i * ch + k] = up[i * 3 + k].clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// Reference-video look: 1 mosaic frame in every 4 (per shot segment), heavy blur between.
pub(crate) fn apply_blurmove(buf: &mut [u8], w: usize, h: usize, ch: usize, mosaic: bool) {
    if mosaic {
        apply_mosaic(buf, w, h, ch);
    } else {
        apply_blur(buf, w, h, ch);
    }
}
