//! Free-text direction: turn a short written brief (Italian or English) into
//! a validated ProjectDocument v2, with shots, camera moves, lenses, cast,
//! action clips, dialogue and automatic voice profiles. Rules-based and
//! deterministic: the same brief always produces the same project.
#![allow(dead_code)]

use crate::project::{
    ActionRef, AudioTimeline, CharacterDefinition, DialogueLine, PROJECT_IR_VERSION,
    ProjectDocument, RenderProfile, ShotDefinition,
};
use crate::voice::{default_voice_for_preset, line_duration_s};

const KNOWN_PRESETS: [&str; 5] = ["marco", "luca", "sofia", "nino", "micio"];

fn clean_name(s: &str) -> String {
    s.trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != ' ' && c != '-' && c != '_')
        .to_ascii_lowercase()
        .replace(' ', "_")
}

fn parse_number(s: &str) -> Option<f64> {
    let num: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    let num = num.replace(',', ".");
    if num.is_empty() || num == "." {
        return None;
    }
    num.parse().ok()
}

fn parse_duration(s: &str) -> Option<f64> {
    let low = s.to_ascii_lowercase();
    let n = parse_number(&low)?;
    if n <= 0.0 {
        return None;
    }
    if low.contains("min") {
        Some(n * 60.0)
    } else {
        Some(n)
    }
}

fn split_sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in line.chars() {
        cur.push(c);
        if c == '.' || c == '!' || c == '?' {
            let s = cur.trim().to_string();
            if s.chars().any(|x| x.is_alphabetic()) {
                out.push(s);
            }
            cur.clear();
        }
    }
    let last = cur.trim().to_string();
    if last.chars().any(|x| x.is_alphabetic()) {
        out.push(last);
    }
    out
}

struct Cast {
    chars: Vec<CharacterDefinition>,
    voices: Vec<(String, String)>,
}

impl Cast {
    fn new() -> Cast {
        Cast {
            chars: Vec::new(),
            voices: Vec::new(),
        }
    }

    fn voice_override(&self, id: &str) -> Option<String> {
        self.voices
            .iter()
            .find(|(n, _)| n == id)
            .map(|(_, v)| v.clone())
    }

    fn apply_voice(&mut self, who: &str, vid: &str) {
        let id = self.add(who);
        if id.is_empty() || vid.is_empty() {
            return;
        }
        self.voices.push((id.clone(), vid.to_string()));
        if let Some(c) = self.chars.iter_mut().find(|c| c.id == id) {
            c.voice = Some(vid.to_string());
        }
    }

    fn add(&mut self, raw: &str) -> String {
        let id = clean_name(raw);
        if id.is_empty() {
            return id;
        }
        if self.chars.iter().any(|c| c.id == id) {
            return id;
        }
        let preset = if KNOWN_PRESETS.contains(&id.as_str()) {
            id.clone()
        } else if id.contains("gatt") || id.contains("cat") || id == "micio" {
            "micio".to_string()
        } else if id.ends_with('a') || id.ends_with("ella") || id.ends_with("ina") {
            "sofia".to_string()
        } else {
            let pick = self.chars.len() % 4;
            ["marco", "luca", "nino", "luca"][pick].to_string()
        };
        let voice = self
            .voice_override(&id)
            .unwrap_or_else(|| default_voice_for_preset(&preset));
        self.chars.push(CharacterDefinition {
            id: id.clone(),
            preset,
            asset: None,
            voice: Some(voice),
        });
        id
    }
}

fn find_lens(text: &str) -> Option<f64> {
    let low = text.to_ascii_lowercase();
    let tokens: Vec<&str> = low
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == ','))
        .map(|t| t.trim_matches(','))
        .collect();
    for (i, t) in tokens.iter().enumerate() {
        if let Some(rest) = t.strip_suffix("mm") {
            if let Some(v) = parse_number(rest) {
                if (8.0..=200.0).contains(&v) {
                    return Some(v);
                }
            }
        }
        if *t == "mm" && i > 0 {
            if let Some(v) = parse_number(tokens[i - 1]) {
                if (8.0..=200.0).contains(&v) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn camera_for(text: &str) -> (String, f64) {
    let low = text.to_ascii_lowercase();
    let (label, default_lens) = if low.contains("primo piano")
        || low.contains("close-up")
        || low.contains("close up")
        || low.contains("close")
        || low.contains("dettaglio")
    {
        ("close", 65.0)
    } else if low.contains("campo largo")
        || low.contains("wide")
        || low.contains("establishing")
        || low.contains("dall'alto")
        || low.contains("aerial")
    {
        ("wide", 28.0)
    } else if low.contains("dolly")
        || low.contains("carrellata")
        || low.contains("zoom")
        || low.contains("push in")
        || low.contains("avvicina")
    {
        ("dolly_in", 42.0)
    } else if low.contains("panoramica") || low.contains("pan") || low.contains("segu") {
        ("pan", 35.0)
    } else if low.contains("orbita") || low.contains("orbit") || low.contains("gira") {
        ("orbit", 35.0)
    } else {
        ("static", 35.0)
    };
    (label.to_string(), find_lens(text).unwrap_or(default_lens))
}

fn action_for(text: &str) -> Option<&'static str> {
    let low = text.to_ascii_lowercase();
    let rules: [(&str, &[&str]); 11] = [
        (
            "laugh",
            &["ride", "ridono", "laugh", "sorride", "smile", "ride forte"],
        ),
        (
            "angry_point",
            &[
                "arrabb",
                "furios",
                "urla",
                "angry",
                "rimprover",
                "litiga",
                "grida",
            ],
        ),
        (
            "drink",
            &[
                "beve",
                "bevono",
                "drink",
                "sorseggia",
                "assaggia",
                "sips",
                "sorsegg",
            ],
        ),
        (
            "reach",
            &["prende", "allunga", "reach", "afferra", "raccoglie"],
        ),
        ("wave", &["saluta", "wave", "ciao", "salutano"]),
        (
            "walk",
            &[
                "cammina",
                "walk",
                "passeggia",
                "entra",
                "esce",
                "corre",
                "run",
            ],
        ),
        ("carry", &["porta", "carry", "vassoio", "tray", "trasporta"]),
        ("point", &["indica", "point", "segna"]),
        (
            "talk",
            &[
                "parla", "parlano", "dice", "racconta", "chiede", "ordina", "talk", "says",
                "risponde",
            ],
        ),
        (
            "sit_talk",
            &["siede", "seduti", "al tavolo", "al bar", "sit"],
        ),
        ("idle", &["guarda", "aspetta", "idle", "osserva"]),
    ];
    for (clip, keys) in rules {
        if keys.iter().any(|k| low.contains(k)) {
            return Some(clip);
        }
    }
    None
}

fn parse_scene_line(rest: &str) -> (String, Option<f64>) {
    // Optional leading [4s] or (4s) fixes the shot duration.
    let t = rest.trim();
    let mut dur = None;
    let mut text = t.to_string();
    if let Some(open) = t.chars().next() {
        let close = match open {
            '[' => ']',
            '(' => ')',
            _ => '\0',
        };
        if close != '\0' {
            if let Some(end) = t.find(close) {
                let inside = &t[1..end];
                if let Some(d) = parse_duration(inside) {
                    dur = Some(d);
                    text = t[end + 1..].trim().to_string();
                }
            }
        }
    }
    (text, dur)
}

/// Parse a brief into a validated ProjectDocument v2.
pub fn parse_brief(text: &str) -> Result<ProjectDocument, String> {
    let mut title: Option<String> = None;
    let mut duration: Option<f64> = None;
    let mut fps: u32 = 30;
    let mut cast = Cast::new();
    let mut scenes: Vec<(String, Option<f64>)> = Vec::new();
    let mut dialogue: Vec<(String, String)> = Vec::new();
    let mut narrative: Vec<String> = Vec::new();
    let mut asset_lines: Vec<(String, String)> = Vec::new();

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("# ") {
            if title.is_none() {
                title = Some(rest.trim().to_string());
            } else {
                narrative.push(rest.trim().to_string());
            }
            continue;
        }
        if let Some((left, right)) = line.split_once(':') {
            let key = left.trim().to_ascii_lowercase();
            let val = right.trim();
            // `scena [3s]: testo` carries the duration after the keyword.
            let first_word = key.split_whitespace().next().unwrap_or("");
            if matches!(first_word, "scena" | "scene" | "inquadratura" | "shot")
                && key.len() > first_word.len()
            {
                let rest = key[first_word.len()..].trim();
                let (text, d) = parse_scene_line(&format!("{rest} {val}"));
                if !text.is_empty() {
                    scenes.push((text, d));
                }
                continue;
            }
            // `voce marco: italian_male_02` and `asset marco: renders/walk.glb`.
            if matches!(first_word, "voce" | "voice") && key.len() > first_word.len() {
                let who = key[first_word.len()..].trim();
                cast.apply_voice(who, val);
                continue;
            }
            if matches!(first_word, "asset" | "modello" | "model") && key.len() > first_word.len() {
                let who = clean_name(key[first_word.len()..].trim());
                if !who.is_empty() && !val.is_empty() {
                    asset_lines.push((who, val.to_string()));
                }
                continue;
            }
            match key.as_str() {
                "titolo" | "title" => {
                    if !val.is_empty() {
                        title = Some(val.to_string());
                    }
                    continue;
                }
                "durata" | "duration" => {
                    if let Some(d) = parse_duration(val) {
                        duration = Some(d.clamp(3.0, 600.0));
                    }
                    continue;
                }
                "fps" => {
                    if let Some(n) = parse_number(val) {
                        if (1.0..=240.0).contains(&n) {
                            fps = n.round() as u32;
                        }
                    }
                    continue;
                }
                "personaggi" | "cast" | "characters" | "attori" => {
                    for part in val.split([',', ';', '/']) {
                        let name = clean_name(part);
                        if !name.is_empty() {
                            cast.add(&name);
                        }
                    }
                    continue;
                }
                "voce" | "voice" => {
                    // `voce: marco italian_male_02`
                    let mut parts = val.split_whitespace();
                    if let (Some(who), Some(vid)) = (parts.next(), parts.next()) {
                        cast.apply_voice(who, vid);
                    }
                    continue;
                }
                "dialogo" | "dialoghi" | "dialogue" | "dialogues" | "battute" => {
                    continue;
                }
                "asset" | "modello" | "model" => {
                    // `asset marco: renders/walk.glb` or `asset marco renders/walk.glb`
                    let (who, path) = if let Some((a, b)) = val.split_once(':') {
                        (a.trim(), b.trim())
                    } else {
                        let mut it = val.split_whitespace();
                        (
                            it.next().unwrap_or("").trim(),
                            it.next().unwrap_or("").trim(),
                        )
                    };
                    let who = clean_name(who);
                    if !who.is_empty() && !path.is_empty() {
                        asset_lines.push((who, path.to_string()));
                    }
                    continue;
                }
                "scena" | "scene" | "inquadratura" | "shot" => {
                    let (text, d) = parse_scene_line(val);
                    if !text.is_empty() {
                        scenes.push((text, d));
                    }
                    continue;
                }
                _ => {}
            }
            // Dialogue line `MARCO: testo` (one or two name words before the colon).
            let words: Vec<&str> = left.split_whitespace().collect();
            let name_like = !words.is_empty()
                && words.len() <= 2
                && left
                    .chars()
                    .all(|c| c.is_alphabetic() || c == ' ' || c == '\'' || c == '-')
                && !right.is_empty();
            if name_like {
                let id = cast.add(left);
                if id.is_empty() {
                    narrative.push(line.to_string());
                } else {
                    dialogue.push((id, right.trim().to_string()));
                }
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("- ") {
            scenes.push((rest.trim().to_string(), None));
        } else {
            narrative.push(line.to_string());
        }
    }

    // Sentences in narrative lines become shots, one sentence per shot.
    for n in &narrative {
        for s in split_sentences(n) {
            scenes.push((s, None));
        }
    }
    if scenes.is_empty() {
        for (speaker, text) in &dialogue {
            let _ = speaker;
            scenes.push((text.clone(), None));
        }
    }
    if scenes.is_empty() {
        return Err(
            "brief without scenes or dialogue: add a sentence or a line like 'MARCO: ciao'.".into(),
        );
    }
    // Dialogue speakers are in the cast even if not listed before.
    let speakers: Vec<String> = dialogue.iter().map(|(s, _)| s.clone()).collect();
    for s in &speakers {
        if !cast.chars.iter().any(|c| c.id == *s) {
            let name = s.clone();
            cast.add(&name);
        }
    }
    if cast.chars.is_empty() {
        cast.add("marco");
    }
    for (who, path) in &asset_lines {
        let id = cast.add(who);
        if let Some(c) = cast.chars.iter_mut().find(|c| c.id == id) {
            c.asset = Some(path.clone());
        }
    }

    // Shot timing.
    let n = scenes.len();
    let explicit: Vec<Option<f64>> = scenes.iter().map(|(_, d)| *d).collect();
    let any_explicit = explicit.iter().any(Option::is_some);
    let mut bounds: Vec<(f64, f64)> = Vec::with_capacity(n);
    let total_duration = if any_explicit {
        let explicit_sum: f64 = explicit.iter().filter_map(|d| *d).sum();
        let missing = explicit.iter().filter(|d| d.is_none()).count();
        let target = duration.unwrap_or(if missing > 0 {
            explicit_sum + missing as f64 * 4.0
        } else {
            explicit_sum
        });
        let filler = if missing > 0 {
            ((target - explicit_sum) / missing as f64).max(1.0)
        } else {
            0.0
        };
        let mut at = 0.0;
        for d in &explicit {
            let len = d.unwrap_or(filler).max(0.1);
            bounds.push((at, at + len));
            at += len;
        }
        at
    } else {
        let total = duration
            .unwrap_or_else(|| (n as f64 * 4.0).max(8.0))
            .max(n as f64 * 0.5);
        for i in 0..n {
            let a = total * i as f64 / n as f64;
            let b = total * (i + 1) as f64 / n as f64;
            bounds.push((a, b));
        }
        total
    };
    let total_duration = (total_duration * 1000.0).round() / 1000.0;

    // Distribute dialogue lines across shots in order, then place them inside
    // each shot with their estimated spoken duration.
    let n_lines = dialogue.len();
    let mut per_shot: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (idx, _) in dialogue.iter().enumerate() {
        let sh = if n_lines == 0 {
            0
        } else {
            idx.saturating_mul(n)
                .checked_div(n_lines)
                .unwrap_or(0)
                .min(n - 1)
        };
        per_shot[sh].push(idx);
    }
    let mut line_times: Vec<f64> = vec![0.0; n_lines];
    for (si, lines) in per_shot.iter().enumerate() {
        let (a, b) = bounds[si];
        let count = lines.len();
        if count == 0 {
            continue;
        }
        let usable_start = a + 0.30;
        let usable_end = (b - 0.20).max(usable_start + 0.1);
        let step = (usable_end - usable_start) / count as f64;
        for (k, &li) in lines.iter().enumerate() {
            let speaker = &dialogue[li].0;
            let vid = cast
                .chars
                .iter()
                .find(|c| c.id == *speaker)
                .and_then(|c| c.voice.clone())
                .unwrap_or_else(|| "italian_male_01".into());
            let dur = line_duration_s(&dialogue[li].1, &vid);
            let ideal = usable_start + k as f64 * step;
            let latest = (usable_end - dur.min(step.max(0.5))).max(usable_start);
            let t = ideal.min(latest).max(usable_start);
            line_times[li] = (t * 1000.0).round() / 1000.0;
        }
    }

    // Build shots with camera, lens and actions.
    let mut shots = Vec::with_capacity(n);
    let lead = cast.chars[0].id.clone();
    for (si, (text, _)) in scenes.iter().enumerate() {
        let (a, b) = bounds[si];
        let (camera, lens_mm) = camera_for(text);
        let low = text.to_ascii_lowercase();
        let mentioned: Vec<String> = cast
            .chars
            .iter()
            .filter(|c| low.contains(&c.id) || low.contains(&c.id.replace('_', " ")))
            .map(|c| c.id.clone())
            .collect();
        let speakers_here: Vec<String> = per_shot[si]
            .iter()
            .map(|&li| dialogue[li].0.clone())
            .collect();
        let Some(clip_word) = action_for(text) else {
            let mut actions = Vec::new();
            for c in &cast.chars {
                let clip = if speakers_here.contains(&c.id) {
                    "talk"
                } else {
                    "idle"
                };
                actions.push(ActionRef {
                    character: c.id.clone(),
                    clip: clip.to_string(),
                    start_s: a,
                    end_s: b,
                    target: None,
                });
            }
            shots.push(ShotDefinition {
                name: format!("Shot {}", si + 1),
                start_s: a,
                end_s: b,
                camera,
                lens_mm,
                actions,
            });
            continue;
        };
        let mut actions = Vec::new();
        let targets: Vec<String> = if !mentioned.is_empty() {
            mentioned
        } else if !speakers_here.is_empty() {
            speakers_here.clone()
        } else {
            vec![lead.clone()]
        };
        for c in &cast.chars {
            let clip = if targets.contains(&c.id) {
                clip_word
            } else if speakers_here.contains(&c.id) {
                "talk"
            } else {
                "idle"
            };
            actions.push(ActionRef {
                character: c.id.clone(),
                clip: clip.to_string(),
                start_s: a,
                end_s: b,
                target: None,
            });
        }
        shots.push(ShotDefinition {
            name: format!("Shot {}", si + 1),
            start_s: a,
            end_s: b,
            camera,
            lens_mm,
            actions,
        });
    }

    let lines: Vec<DialogueLine> = dialogue
        .iter()
        .enumerate()
        .map(|(i, (speaker, text))| DialogueLine {
            speaker: speaker.clone(),
            text: text.clone(),
            start_s: line_times[i],
        })
        .collect();

    let doc = ProjectDocument {
        version: PROJECT_IR_VERSION,
        title: title.unwrap_or_else(|| "Film diretto".to_string()),
        duration_s: total_duration,
        fps,
        width: 1280,
        height: 720,
        seed: 20261216,
        environment: "cafe".to_string(),
        assets: Vec::new(),
        characters: cast.chars,
        shots,
        audio: AudioTimeline {
            lines,
            music: Some("synth_pad".to_string()),
        },
        render: RenderProfile {
            renderer: "auto".to_string(),
            width: 1280,
            height: 720,
        },
    };
    doc.validate()?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italian_brief_becomes_valid_shots_and_dialogue() {
        let brief = "# Il caffè perfetto\n\
            durata: 12 secondi\n\
            personaggi: marco, sofia\n\
            MARCO: Un cappuccino, per favore.\n\
            SOFIA: Buongiorno!\n\
            scena [3s]: primo piano su Marco, sorride mentre serve.\n\
            scena [4s]: campo largo sul bar, Marco ride.\n\
            scena [5s]: dolly in su Sofia che parla.\n";
        let doc = parse_brief(brief).unwrap();
        assert_eq!(doc.title, "Il caffè perfetto");
        assert_eq!(doc.fps, 30);
        assert_eq!(doc.shots.len(), 3);
        assert!(
            (doc.shots[0].end_s - 3.0).abs() < 0.01,
            "{}",
            doc.shots[0].end_s
        );
        assert!((doc.shots[1].start_s - 3.0).abs() < 0.01);
        assert!((doc.shots[2].end_s - 12.0).abs() < 0.01);
        assert_eq!(doc.characters.len(), 2);
        assert_eq!(doc.characters[0].voice.as_deref(), Some("italian_male_01"));
        assert_eq!(
            doc.characters[1].voice.as_deref(),
            Some("italian_female_01")
        );
        assert_eq!(doc.audio.lines.len(), 2);
        assert!((doc.duration_s - 12.0).abs() < 0.01, "{}", doc.duration_s);
        assert_eq!(doc.shots[0].camera, "close");
        assert_eq!(doc.shots[0].lens_mm, 65.0);
        assert_eq!(doc.shots[1].camera, "wide");
        assert_eq!(doc.shots[2].camera, "dolly_in");
        assert_eq!(doc.shots[2].lens_mm, 42.0);
        assert!(doc.shots[1].actions.iter().any(|a| a.clip == "laugh"));
        assert!(doc.shots[2].actions.iter().any(|a| a.clip == "talk"));
        // The same brief is deterministic.
        assert_eq!(doc.to_json(), parse_brief(brief).unwrap().to_json());
    }

    #[test]
    fn asset_line_attaches_a_glb_to_a_character() {
        let doc = parse_brief(
            "durata: 4\npersonaggi: marco\nvoce marco: italian_male_02\nasset marco: renders/walk.glb\nMarco saluta.\n",
        )
        .unwrap();
        assert_eq!(doc.characters[0].asset.as_deref(), Some("renders/walk.glb"));
        assert_eq!(doc.characters[0].voice.as_deref(), Some("italian_male_02"));
    }

    #[test]
    fn english_brief_parses_lens_and_close_up() {
        let brief = "Title: Night walk\n\
            duration: 9s\n\
            dialogue:\n\
            ANNA: Ready?\n\
            - wide establishing shot, 24mm, Anna walks into the room\n\
            - close-up on Anna, she laughs, 50 mm\n";
        let doc = parse_brief(brief).unwrap();
        assert_eq!(doc.title, "Night walk");
        assert_eq!(doc.shots.len(), 2);
        assert_eq!(doc.shots[0].camera, "wide");
        assert_eq!(doc.shots[0].lens_mm, 24.0);
        assert_eq!(doc.shots[1].camera, "close");
        assert_eq!(doc.shots[1].lens_mm, 50.0);
        assert!(doc.audio.lines.iter().any(|l| l.text == "Ready?"));
        assert!(doc.characters.iter().any(|c| c.id == "anna"));
        let _ = brief;
    }

    #[test]
    fn empty_or_invalid_brief_is_rejected() {
        assert!(parse_brief("   \n").is_err());
        assert!(parse_brief("durata: 10\n").is_err());
        // Bad lens value falls back to the default, never panics.
        let doc = parse_brief("5 secondi: un uomo cammina. Marco: ciao.").unwrap();
        assert!(doc.shots[0].lens_mm >= 8.0);
    }

    #[test]
    fn dialogue_lines_stay_inside_the_timeline() {
        let brief = "durata: 6s\n\
            MARCO: Una frase abbastanza lunga per il primo secondo.\n\
            LUCA: E un'altra frase di risposta.\n\
            LUCA: Terza battuta.\n";
        let doc = parse_brief(brief).unwrap();
        for l in &doc.audio.lines {
            assert!(
                l.start_s >= 0.0 && l.start_s < doc.duration_s,
                "{:?}",
                l.start_s
            );
        }
        let starts: Vec<f64> = doc.audio.lines.iter().map(|l| l.start_s).collect();
        assert!(starts.windows(2).all(|w| w[1] >= w[0]), "{starts:?}");
    }
}
