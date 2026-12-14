//! Project IR v2: the production contract for a film made by ER0S.
//! Unlike `ir.rs` (video-ingest analysis, v1), this document describes a
//! project that can be reopened and rendered without compiling new Rust:
//! characters, shots, actions, dialogue and render profile, all validated.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

pub const PROJECT_IR_VERSION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectDocument {
    pub version: u32,
    pub title: String,
    pub duration_s: f64,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    /// Explicit seed for every procedural generation in this project.
    pub seed: u64,
    /// Asset ids resolved through the asset registry (`crate::assets`).
    pub assets: Vec<String>,
    pub characters: Vec<CharacterDefinition>,
    pub shots: Vec<ShotDefinition>,
    pub audio: AudioTimeline,
    pub render: RenderProfile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterDefinition {
    pub id: String,
    /// Procedural preset name (`marco`, `luca`, ...) when no external asset.
    pub preset: String,
    /// External rigged asset id from the registry, if any.
    pub asset: Option<String>,
    /// Voice profile id for dialogue synthesis, if any.
    pub voice: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShotDefinition {
    pub name: String,
    pub start_s: f64,
    pub end_s: f64,
    /// Camera move label understood by the template cameras.
    pub camera: String,
    pub lens_mm: f64,
    pub actions: Vec<ActionRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionRef {
    pub character: String,
    /// Clip id from the animation library (`sit_talk`, `reach`, ...).
    pub clip: String,
    pub start_s: f64,
    pub end_s: f64,
    /// Optional prop or socket the action interacts with.
    pub target: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AudioTimeline {
    pub lines: Vec<DialogueLine>,
    pub music: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogueLine {
    pub speaker: String,
    pub text: String,
    pub start_s: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RenderProfile {
    /// `cpu`, `gpu` or `auto`.
    pub renderer: String,
    pub width: u32,
    pub height: u32,
}

fn even_dim(v: u32) -> bool {
    v >= 64 && v.is_multiple_of(2)
}

impl ProjectDocument {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != PROJECT_IR_VERSION {
            return Err(format!(
                "unsupported project IR version {} (expected {PROJECT_IR_VERSION})",
                self.version
            ));
        }
        if self.title.trim().is_empty() {
            return Err("project title must not be empty".into());
        }
        if !(1..=240).contains(&self.fps) {
            return Err(format!("fps {} outside 1..=240", self.fps));
        }
        if !even_dim(self.width) || !even_dim(self.height) {
            return Err(format!(
                "project size {}x{} needs even sides from 64",
                self.width, self.height
            ));
        }
        if self.duration_s.is_nan() || self.duration_s <= 0.0 {
            return Err("project duration must be positive".into());
        }
        if self.characters.is_empty() {
            return Err("project needs at least one character".into());
        }
        let mut ids: Vec<&str> = Vec::new();
        for c in &self.characters {
            if c.id.is_empty() || c.preset.is_empty() {
                return Err("character id and preset/asset must not be empty".into());
            }
            if ids.contains(&c.id.as_str()) {
                return Err(format!("duplicate character id '{}'", c.id));
            }
            ids.push(&c.id);
        }
        if self.shots.is_empty() {
            return Err("project needs at least one shot".into());
        }
        let eps = 0.01;
        for sh in &self.shots {
            if sh.end_s <= sh.start_s || sh.start_s < 0.0 || sh.end_s > self.duration_s + eps {
                return Err(format!(
                    "shot '{}' {}..{}s outside the project duration",
                    sh.name, sh.start_s, sh.end_s
                ));
            }
            if !(8.0..=200.0).contains(&sh.lens_mm) {
                return Err(format!(
                    "shot '{}' lens {}mm outside 8..=200",
                    sh.name, sh.lens_mm
                ));
            }
            for a in &sh.actions {
                if !ids.contains(&a.character.as_str()) {
                    return Err(format!(
                        "shot '{}' uses unknown character '{}'",
                        sh.name, a.character
                    ));
                }
                if a.clip.is_empty() || a.end_s <= a.start_s {
                    return Err(format!(
                        "shot '{}' has an empty or inverted action",
                        sh.name
                    ));
                }
            }
        }
        for line in &self.audio.lines {
            if !ids.contains(&line.speaker.as_str()) {
                return Err(format!(
                    "dialogue speaker '{}' is not a character",
                    line.speaker
                ));
            }
            if line.text.trim().is_empty() || line.start_s < 0.0 || line.start_s >= self.duration_s
            {
                return Err(format!(
                    "dialogue line for '{}' is empty or outside the timeline",
                    line.speaker
                ));
            }
        }
        if !matches!(self.render.renderer.as_str(), "cpu" | "gpu" | "auto") {
            return Err(format!("unknown renderer '{}'", self.render.renderer));
        }
        if !even_dim(self.render.width) || !even_dim(self.render.height) {
            return Err("render size needs even sides from 64".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn from_json(text: &str) -> Result<ProjectDocument, String> {
        let doc: ProjectDocument = serde_json::from_str(text).map_err(|e| e.to_string())?;
        doc.validate()?;
        Ok(doc)
    }

    /// The cafe sketch as data: same beats as `films/cafe_sketch.rs`.
    pub fn cafe_sketch() -> ProjectDocument {
        let act = |character: &str, clip: &str, start_s: f64, end_s: f64, target: Option<&str>| {
            ActionRef {
                character: character.to_string(),
                clip: clip.to_string(),
                start_s,
                end_s,
                target: target.map(|s| s.to_string()),
            }
        };
        ProjectDocument {
            version: PROJECT_IR_VERSION,
            title: "Una mattina al bar".to_string(),
            duration_s: 20.0,
            fps: 30,
            width: 1920,
            height: 1080,
            seed: 20261214,
            assets: Vec::new(),
            characters: vec![
                CharacterDefinition {
                    id: "marco".to_string(),
                    preset: "marco".to_string(),
                    asset: None,
                    voice: Some("italian_male_01".to_string()),
                },
                CharacterDefinition {
                    id: "luca".to_string(),
                    preset: "luca".to_string(),
                    asset: None,
                    voice: Some("italian_male_02".to_string()),
                },
            ],
            shots: vec![
                ShotDefinition {
                    name: "Wide".to_string(),
                    start_s: 0.0,
                    end_s: 5.0,
                    camera: "static".to_string(),
                    lens_mm: 35.0,
                    actions: vec![
                        act("marco", "sit_talk", 0.5, 5.0, None),
                        act("luca", "idle", 0.0, 5.0, None),
                    ],
                },
                ShotDefinition {
                    name: "Two-shot".to_string(),
                    start_s: 5.0,
                    end_s: 11.0,
                    camera: "static".to_string(),
                    lens_mm: 42.0,
                    actions: vec![
                        act("marco", "sit_talk", 5.0, 11.0, None),
                        act("luca", "reach", 8.5, 11.0, Some("marco_cup")),
                    ],
                },
                ShotDefinition {
                    name: "Luca close".to_string(),
                    start_s: 11.0,
                    end_s: 15.0,
                    camera: "static".to_string(),
                    lens_mm: 48.0,
                    actions: vec![
                        act("luca", "drink", 11.0, 15.0, Some("marco_cup")),
                        act("marco", "angry_point", 11.0, 15.0, Some("marco_cup")),
                    ],
                },
                ShotDefinition {
                    name: "Reaction".to_string(),
                    start_s: 15.0,
                    end_s: 20.0,
                    camera: "dolly_in".to_string(),
                    lens_mm: 38.0,
                    actions: vec![
                        act("luca", "reach", 15.0, 16.8, Some("marco_cup")),
                        act("marco", "laugh", 17.0, 20.0, None),
                        act("luca", "laugh", 17.0, 20.0, None),
                    ],
                },
            ],
            audio: AudioTimeline {
                lines: vec![
                    DialogueLine {
                        speaker: "marco".to_string(),
                        text: "Un cappuccino, per favore.".to_string(),
                        start_s: 0.6,
                    },
                    DialogueLine {
                        speaker: "luca".to_string(),
                        text: "Certo. Arriva, arriva.".to_string(),
                        start_s: 3.0,
                    },
                    DialogueLine {
                        speaker: "marco".to_string(),
                        text: "Luca. Quella e' la mia tazza.".to_string(),
                        start_s: 11.4,
                    },
                    DialogueLine {
                        speaker: "luca".to_string(),
                        text: "La stavo solo assaggiando per sicurezza.".to_string(),
                        start_s: 13.5,
                    },
                    DialogueLine {
                        speaker: "marco".to_string(),
                        text: "Sei impossibile. Il prossimo lo paghi tu.".to_string(),
                        start_s: 17.5,
                    },
                ],
                music: Some("synth_pad".to_string()),
            },
            render: RenderProfile {
                renderer: "auto".to_string(),
                width: 1920,
                height: 1080,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cafe_sketch_validates_and_roundtrips() {
        let doc = ProjectDocument::cafe_sketch();
        doc.validate().unwrap();
        let back = ProjectDocument::from_json(&doc.to_json()).unwrap();
        assert_eq!(back.title, doc.title);
        assert_eq!(back.shots.len(), 4);
        assert_eq!(back.characters.len(), 2);
    }

    #[test]
    fn duplicate_character_and_unknown_actor_are_rejected() {
        let mut doc = ProjectDocument::cafe_sketch();
        doc.characters.push(doc.characters[0].clone());
        assert!(doc.validate().is_err());
        let mut doc = ProjectDocument::cafe_sketch();
        doc.shots[0].actions[0].character = "nobody".to_string();
        assert!(doc.validate().is_err());
    }

    #[test]
    fn shot_beyond_duration_is_rejected() {
        let mut doc = ProjectDocument::cafe_sketch();
        doc.shots[0].end_s = 99.0;
        assert!(doc.validate().is_err());
    }
}
