//! Facial animation for the blocky character engine: expressions are small
//! feature transforms (brow angle, eye height, mouth shape) drawn on the
//! front (+z) face of the head box.
#![allow(dead_code)]

use crate::math::*;
use crate::scene::Scene;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expression {
    Neutral,
    Happy,
    Angry,
    Surprised,
    Sad,
    Innocent,
}

/// Decoded feature sizes in head-local units (head box is 0.30 wide).
#[derive(Clone, Copy, Debug)]
pub struct FaceFeatures {
    pub eye_h: f64,
    pub brow_angle: f64,
    pub brow_dy: f64,
    pub mouth_w: f64,
    pub mouth_h: f64,
    pub mouth_dy: f64,
    pub corner_raise: f64,
}

pub fn features(expr: Expression, mouth_open: f64) -> FaceFeatures {
    let open = mouth_open.clamp(0.0, 1.0);
    match expr {
        Expression::Neutral => FaceFeatures {
            eye_h: 0.06,
            brow_angle: 0.0,
            brow_dy: 0.0,
            mouth_w: 0.12,
            mouth_h: 0.03 + 0.05 * open,
            mouth_dy: -0.09,
            corner_raise: 0.0,
        },
        Expression::Happy => FaceFeatures {
            eye_h: 0.055,
            brow_angle: -0.15,
            brow_dy: 0.01,
            mouth_w: 0.17,
            mouth_h: 0.05 + 0.05 * open,
            mouth_dy: -0.075,
            corner_raise: 0.035,
        },
        Expression::Angry => FaceFeatures {
            eye_h: 0.04,
            brow_angle: 0.7,
            brow_dy: -0.015,
            mouth_w: 0.10,
            mouth_h: 0.025 + 0.03 * open,
            mouth_dy: -0.095,
            corner_raise: -0.02,
        },
        Expression::Surprised => FaceFeatures {
            eye_h: 0.085,
            brow_angle: -0.1,
            brow_dy: 0.03,
            mouth_w: 0.07,
            mouth_h: 0.08 + 0.03 * open,
            mouth_dy: -0.09,
            corner_raise: 0.0,
        },
        Expression::Sad => FaceFeatures {
            eye_h: 0.05,
            brow_angle: -0.55,
            brow_dy: 0.015,
            mouth_w: 0.11,
            mouth_h: 0.03,
            mouth_dy: -0.105,
            corner_raise: -0.03,
        },
        Expression::Innocent => FaceFeatures {
            eye_h: 0.07,
            brow_angle: -0.2,
            brow_dy: 0.02,
            mouth_w: 0.09,
            mouth_h: 0.04 + 0.04 * open,
            mouth_dy: -0.09,
            corner_raise: 0.015,
        },
    }
}

/// Blink cycle: eyes close for a short beat every few seconds.
pub fn blink_amount(t: f64, phase: f64) -> f64 {
    let c = (t * 0.45 + phase).fract();
    if c < 0.04 { 1.0 } else { 0.0 }
}

/// Draw eyes, brows and mouth on `head` (origin at head centre, +z front).
/// `scale` multiplies every size so taller characters get bigger features.
pub fn draw(s: &mut Scene, head: Frame, expr: Expression, mouth_open: f64, blink: f64, scale: f64) {
    let f = features(expr, mouth_open);
    let ink = 0x241d18u32;
    let z = 0.155 * scale;
    let eye_h = f.eye_h * scale * (1.0 - 0.85 * blink.clamp(0.0, 1.0));
    for side in [-1.0f64, 1.0] {
        // Eye.
        s.cuboid(
            head,
            v(side * 0.07 * scale, 0.03 * scale, z),
            v(0.05 * scale, eye_h.max(0.012), 0.02),
            ink,
        );
        // Brow, rotated in the face plane (inner end down = angry).
        let brow = head.at(
            v(side * 0.07 * scale, (0.105 + f.brow_dy) * scale, z),
            rz(side * f.brow_angle),
        );
        s.cuboid(brow, O, v(0.09 * scale, 0.022 * scale, 0.02), ink);
    }
    // Mouth bar plus raised/dropped corners sell the expression curve.
    s.cuboid(
        head,
        v(0.0, f.mouth_dy * scale, z),
        v(f.mouth_w * scale, f.mouth_h * scale, 0.02),
        ink,
    );
    for side in [-1.0f64, 1.0] {
        s.cuboid(
            head,
            v(
                side * (f.mouth_w * 0.5 + 0.012) * scale,
                (f.mouth_dy + f.corner_raise) * scale,
                z,
            ),
            v(0.03 * scale, 0.03 * scale, 0.02),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angry_brows_and_happy_mouth_differ() {
        let angry = features(Expression::Angry, 0.0);
        let happy = features(Expression::Happy, 0.0);
        assert!(angry.brow_angle > 0.5 && happy.brow_angle <= 0.0);
        assert!(happy.mouth_w > angry.mouth_w);
        assert!(happy.corner_raise > 0.0 && angry.corner_raise < 0.0);
    }

    #[test]
    fn talking_opens_the_mouth() {
        let shut = features(Expression::Neutral, 0.0);
        let open = features(Expression::Neutral, 1.0);
        assert!(open.mouth_h > shut.mouth_h + 0.03);
    }

    #[test]
    fn blink_is_periodic_and_brief() {
        assert_eq!(blink_amount(0.0, 0.0), 1.0);
        assert_eq!(blink_amount(1.0, 0.0), 0.0);
        assert_eq!(blink_amount(0.0, 0.0), blink_amount(20.0, 0.0));
    }
}
