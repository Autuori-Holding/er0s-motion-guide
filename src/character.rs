//! Character Creator: reusable character assets (body, face, clothes,
//! colours) drawn through the skeleton/animation engine. A spec is plain
//! data: presets are Rust constructors, and any spec round-trips as JSON so
//! characters can be saved beside a project and reused between films.
#![allow(dead_code)]

use crate::animation::Pose;
use crate::math::*;
use crate::scene::{LEAD, Scene};
use crate::skeleton::{JointAngles, Skeleton};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    Human,
    Cat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HairStyle {
    Cap,
    Bun,
    Spiky,
    Bald,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterSpec {
    pub name: String,
    pub species: Species,
    /// Total height in metres.
    pub height: f64,
    /// Width multiplier (1.0 = standard build).
    pub build: f64,
    pub skin: u32,
    pub hair: u32,
    pub hair_style: HairStyle,
    pub shirt: u32,
    pub pants: u32,
    pub shoes: u32,
}

impl CharacterSpec {
    #[allow(clippy::too_many_arguments)]
    pub fn human(
        name: &str,
        height: f64,
        build: f64,
        skin: u32,
        hair: u32,
        hair_style: HairStyle,
        shirt: u32,
        pants: u32,
        shoes: u32,
    ) -> CharacterSpec {
        CharacterSpec {
            name: name.to_string(),
            species: Species::Human,
            height,
            build,
            skin,
            hair,
            hair_style,
            shirt,
            pants,
            shoes,
        }
    }

    /// Generic plaza actor used by the demo film (shirt colour varies).
    pub fn actor_with_shirt(shirt: u32) -> CharacterSpec {
        CharacterSpec::human(
            "actor",
            1.72,
            1.0,
            0xd9a066,
            0x3a2e26,
            HairStyle::Cap,
            shirt,
            0x2e2a33,
            0x2e2a33,
        )
    }

    pub fn marco() -> CharacterSpec {
        CharacterSpec::human(
            "marco",
            1.78,
            1.0,
            0xe0a878,
            0x2e2119,
            HairStyle::Cap,
            0x2e6fc7,
            0x33303a,
            0x6b4a2f,
        )
    }

    pub fn luca() -> CharacterSpec {
        CharacterSpec::human(
            "luca",
            1.82,
            0.92,
            0x8a5a3b,
            0x1c1611,
            HairStyle::Bun,
            0xd9a03d,
            0x3a4a6b,
            0x241d18,
        )
    }

    pub fn sofia() -> CharacterSpec {
        CharacterSpec::human(
            "sofia",
            1.65,
            0.85,
            0xf0c8a0,
            0x7a3b22,
            HairStyle::Bun,
            0xc74b6e,
            0x2e2a33,
            0x8a2f45,
        )
    }

    pub fn nino() -> CharacterSpec {
        CharacterSpec::human(
            "nino",
            1.25,
            0.8,
            0xe8b07d,
            0x4a3220,
            HairStyle::Spiky,
            0x3f8a4d,
            0x646478,
            0xd9d9d9,
        )
    }

    pub fn micio() -> CharacterSpec {
        CharacterSpec {
            name: "micio".to_string(),
            species: Species::Cat,
            height: 0.34,
            build: 1.0,
            skin: 0xe08a3c,
            hair: 0xc46a24,
            hair_style: HairStyle::Bald,
            shirt: 0xe08a3c,
            pants: 0xe08a3c,
            shoes: 0xe08a3c,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.is_empty() {
            return Err("character name must not be empty".into());
        }
        let (lo, hi) = match self.species {
            Species::Human => (0.8, 2.3),
            Species::Cat => (0.2, 0.7),
        };
        if !(lo..=hi).contains(&self.height) {
            return Err(format!(
                "character '{}' height {:.2}m outside {:.1}..={:.1}",
                self.name, self.height, lo, hi
            ));
        }
        if !(0.6..=1.6).contains(&self.build) {
            return Err(format!(
                "character '{}' build {:.2} outside 0.6..=1.6",
                self.name, self.build
            ));
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn from_json(text: &str) -> Result<CharacterSpec, String> {
        let spec: CharacterSpec = serde_json::from_str(text).map_err(|e| e.to_string())?;
        spec.validate()?;
        Ok(spec)
    }
}

fn draw_human(
    s: &mut Scene,
    spec: &CharacterSpec,
    root: V,
    yaw: f64,
    pose: &Pose,
    t: f64,
) -> Skeleton {
    let k = spec.height / 1.7;
    let sk = Skeleton::compute(
        root + v(0.0, pose.bob, 0.0),
        yaw,
        spec.height,
        spec.build,
        pose.pelvis_h_frac,
        &pose.joints,
    );
    s.group = LEAD;
    // Legs and shoes.
    for (hip, knee, foot) in [
        (sk.hip_l, sk.knee_l, sk.foot_l),
        (sk.hip_r, sk.knee_r, sk.foot_r),
    ] {
        s.tube(
            hip,
            knee,
            0.09 * k * spec.build.sqrt(),
            0.075 * k,
            spec.pants,
            6,
            1.0,
        );
        s.tube(knee, foot, 0.07 * k, 0.055 * k, spec.pants, 6, 1.0);
        let shoe = Frame::default().at(foot + v(0.0, 0.005, 0.0), ry(yaw));
        s.cuboid(
            shoe,
            v(0.0, 0.035 * k, 0.05 * k),
            v(0.10 * k, 0.07 * k, 0.24 * k),
            spec.shoes,
        );
    }
    // Pelvis, torso, neck.
    s.ball(
        Frame::default(),
        sk.pelvis,
        v(0.20, 0.15, 0.17).times(v(spec.build, 1.0, 1.0)) * k,
        spec.pants,
        Basis::default(),
        8,
    );
    let waist = sk.pelvis.lerp(sk.chest, 0.25);
    s.tube(
        waist,
        sk.neck,
        0.20 * k * spec.build,
        0.17 * k * spec.build,
        spec.shirt,
        8,
        1.0,
    );
    s.tube(sk.neck, sk.head, 0.055 * k, 0.055 * k, spec.skin, 6, 1.0);
    // Arms: shirt sleeves, skin forearms and hands.
    for (sh, el, ha) in [
        (sk.shoulder_l, sk.elbow_l, sk.hand_l),
        (sk.shoulder_r, sk.elbow_r, sk.hand_r),
    ] {
        s.tube(
            sh,
            el,
            0.065 * k * spec.build.sqrt(),
            0.055 * k,
            spec.shirt,
            6,
            1.0,
        );
        s.tube(el, ha, 0.05 * k, 0.042 * k, spec.skin, 6, 1.0);
        s.ball(
            Frame::default(),
            ha,
            v(0.055, 0.055, 0.055) * k,
            spec.skin,
            Basis::default(),
            6,
        );
    }
    // Head, hair and face.
    let head = Frame::default().at(
        sk.head,
        ry(yaw + pose.head_yaw).compose(rx(pose.head_pitch)),
    );
    s.cuboid(head, O, v(0.30, 0.34, 0.30) * k, spec.skin);
    match spec.hair_style {
        HairStyle::Cap => {
            s.cuboid(
                head,
                v(0.0, 0.145 * k, -0.02 * k),
                v(0.32, 0.11, 0.32) * k,
                spec.hair,
            );
        }
        HairStyle::Bun => {
            s.cuboid(
                head,
                v(0.0, 0.13 * k, -0.03 * k),
                v(0.32, 0.09, 0.32) * k,
                spec.hair,
            );
            s.ball(
                head,
                v(0.0, 0.17 * k, -0.16 * k),
                v(0.085, 0.085, 0.085) * k,
                spec.hair,
                Basis::default(),
                8,
            );
        }
        HairStyle::Spiky => {
            s.cuboid(
                head,
                v(0.0, 0.13 * k, -0.03 * k),
                v(0.32, 0.08, 0.32) * k,
                spec.hair,
            );
            for dx in [-0.09f64, 0.0, 0.09] {
                let a = head.apply(v(dx * k, 0.16 * k, 0.0));
                let b = head.apply(v(dx * 1.4 * k, 0.30 * k, -0.03 * k));
                s.tube(a, b, 0.035 * k, 0.008, spec.hair, 5, 1.0);
            }
        }
        HairStyle::Bald => {}
    }
    crate::face::draw(
        s,
        head,
        pose.expression,
        pose.mouth,
        crate::face::blink_amount(t, spec.name.len() as f64 * 0.37),
        k,
    );
    sk
}

fn draw_cat(s: &mut Scene, spec: &CharacterSpec, root: V, yaw: f64, t: f64) -> Skeleton {
    s.group = LEAD;
    let f = Frame::default().at(root, ry(yaw));
    let k = spec.height / 0.34;
    let trot = (t * 6.0).sin();
    let body = f.apply(v(0.0, 0.30 * k, 0.0));
    s.ball(
        f,
        v(0.0, 0.30 * k, 0.0),
        v(0.16, 0.15, 0.27) * k,
        spec.shirt,
        Basis::default(),
        10,
    );
    let head = f.apply(v(0.0, 0.40 * k, 0.34 * k));
    s.ball(
        Frame::default(),
        head,
        v(0.14, 0.13, 0.13) * k,
        spec.skin,
        Basis::default(),
        10,
    );
    for side in [-1.0f64, 1.0] {
        let a = f.apply(v(side * 0.09 * k, 0.48 * k, 0.34 * k));
        let b = f.apply(v(side * 0.11 * k, 0.60 * k, 0.33 * k));
        s.tube(a, b, 0.045 * k, 0.004, spec.hair, 5, 1.0);
    }
    for (lx, lz, ph) in [
        (-0.10f64, 0.18f64, 0.0f64),
        (0.10, 0.18, PI),
        (-0.10, -0.18, PI),
        (0.10, -0.18, 0.0),
    ] {
        let top = f.apply(v(lx * k, 0.20 * k, lz * k));
        let bot = f.apply(v(lx * k, 0.02 * k, (lz + 0.05 * (t * 6.0 + ph).sin()) * k));
        s.tube(top, bot, 0.035 * k, 0.03 * k, spec.shirt, 6, 1.0);
    }
    let tail_a = f.apply(v(0.0, 0.36 * k, -0.26 * k));
    let tail_b = f.apply(v(0.10 * trot * k, 0.52 * k, -0.38 * k));
    s.tube(tail_a, tail_b, 0.03 * k, 0.016 * k, spec.hair, 6, 1.0);
    let _ = body;
    Skeleton::compute(root, yaw, 1.7, 1.0, 0.5, &JointAngles::default())
}

/// Draw a character and return its skeleton (hand-prop placement uses it).
pub fn draw(
    s: &mut Scene,
    spec: &CharacterSpec,
    root: V,
    yaw: f64,
    pose: &Pose,
    t: f64,
) -> Skeleton {
    match spec.species {
        Species::Human => draw_human(s, spec, root, yaw, pose, t),
        Species::Cat => draw_cat(s, spec, root, yaw, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{Clip, sample};

    #[test]
    fn presets_validate_and_roundtrip_json() {
        for spec in [
            CharacterSpec::marco(),
            CharacterSpec::luca(),
            CharacterSpec::sofia(),
            CharacterSpec::nino(),
            CharacterSpec::micio(),
        ] {
            spec.validate().unwrap();
            let back = CharacterSpec::from_json(&spec.to_json()).unwrap();
            assert_eq!(back.name, spec.name);
            assert_eq!(back.shirt, spec.shirt);
            assert_eq!(back.species, spec.species);
        }
        let mut bad = CharacterSpec::marco();
        bad.height = 3.5;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn human_draws_geometry_with_head_up() {
        let mut s = Scene::new(false);
        let pose = sample(Clip::Idle, 0.0, 0.0);
        let sk = draw(
            &mut s,
            &CharacterSpec::marco(),
            v(0.0, 0.0, 0.0),
            0.0,
            &pose,
            0.0,
        );
        assert!(!s.triangles.is_empty());
        assert!(sk.head.y > 1.4, "{:?}", sk.head);
    }

    #[test]
    fn cat_draws_geometry() {
        let mut s = Scene::new(false);
        let pose = sample(Clip::Idle, 0.0, 0.0);
        draw(
            &mut s,
            &CharacterSpec::micio(),
            v(0.0, 0.0, 0.0),
            0.0,
            &pose,
            0.0,
        );
        assert!(!s.triangles.is_empty());
    }
}
