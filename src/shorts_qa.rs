//! Shorts quality gate: automatic checks for the threshold-9 checklist.
//! Static checks inspect the Project IR before rendering; loudness and
//! rendered duration are measured on the output with ffmpeg/ffprobe.
#![allow(dead_code)]

use crate::project::{DialogueLine, ProjectDocument};
use crate::voice::{line_duration_s, voice_of};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

pub const TARGET_LUFS: f64 = -16.0;
pub const LUFS_TOLERANCE: f64 = 1.0;
pub const MIN_DURATION_S: f64 = 15.0;
pub const MAX_DURATION_S: f64 = 35.0;
pub const MIN_SHOT_S: f64 = 2.0;
pub const MAX_SHOT_S: f64 = 4.0;
pub const HOOK_MAX_S: f64 = 2.0;
pub const CTA_TAIL_S: f64 = 3.0;

const CTA_WORDS: [&str; 20] = [
    "salva",
    "segui",
    "iscriviti",
    "commenta",
    "prova",
    "clicca",
    "scopri",
    "guarda",
    "condividi",
    "link",
    "save",
    "follow",
    "subscribe",
    "comment",
    "try",
    "click",
    "watch",
    "share",
    "join",
    "download",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Criterion {
    pub id: String,
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShortsQaReport {
    pub schema: String,
    pub passed: bool,
    pub duration_s: f64,
    pub shot_count: usize,
    pub cuts: usize,
    pub loudness_lufs: Option<f64>,
    pub target_lufs: f64,
    pub criteria: Vec<Criterion>,
    pub failures: Vec<String>,
}

impl ShortsQaReport {
    fn recompute(&mut self) {
        self.failures = self
            .criteria
            .iter()
            .filter(|c| !c.passed)
            .map(|c| format!("{}: {}", c.id, c.detail))
            .collect();
        self.passed = self.failures.is_empty();
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

fn add(report: &mut ShortsQaReport, id: &str, label: &str, passed: bool, detail: String) {
    report.criteria.push(Criterion {
        id: id.to_string(),
        label: label.to_string(),
        passed,
        detail,
    });
}

fn trimmed_sentence(text: &str) -> &str {
    text.trim()
        .trim_end_matches(['"', '\'', ')', ']', '”', '»'])
        .trim_end()
}

fn is_complete_sentence(text: &str) -> bool {
    let t = trimmed_sentence(text);
    if t.is_empty() {
        return false;
    }
    let last = t.chars().last().unwrap_or(' ');
    matches!(last, '.' | '!' | '?' | '…') && t.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

fn contains_cta(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    let words: Vec<String> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect();
    words.iter().any(|w| CTA_WORDS.contains(&w.as_str()))
}

fn cue_end(doc: &ProjectDocument, line: &DialogueLine) -> f64 {
    let dur = line_duration_s(&line.text, &voice_of(doc, &line.speaker)).min(6.0);
    let start = line.start_s.max(0.0);
    (start + dur).min(doc.duration_s).max(start + 0.2)
}

/// Static gate before rendering: aspect, duration, cut cadence, hook, complete
/// subtitles, single highlighted performer per shot and final CTA.
pub fn check_project(doc: &ProjectDocument, width: usize, height: usize) -> ShortsQaReport {
    let mut report = ShortsQaReport {
        schema: "er0s.shorts-qa.v1".to_string(),
        passed: false,
        duration_s: doc.duration_s,
        shot_count: doc.shots.len(),
        cuts: doc.shots.len().saturating_sub(1),
        loudness_lufs: None,
        target_lufs: TARGET_LUFS,
        criteria: Vec::new(),
        failures: Vec::new(),
    };

    add(
        &mut report,
        "duration_15_35s",
        "Durata tra 15 e 35 secondi",
        (MIN_DURATION_S..=MAX_DURATION_S).contains(&doc.duration_s),
        format!("{:.2} s", doc.duration_s),
    );

    let ratio = if height > 0 {
        width as f64 / height as f64
    } else {
        0.0
    };
    let vertical_ok = height > width && (ratio - 9.0 / 16.0).abs() <= 0.03;
    add(
        &mut report,
        "vertical_9_16",
        "Schermata intera verticale 9:16",
        vertical_ok,
        format!("{width}x{height} ({ratio:.3})"),
    );

    let lengths: Vec<f64> = doc.shots.iter().map(|s| s.end_s - s.start_s).collect();
    let min_len = lengths.iter().copied().fold(f64::INFINITY, f64::min);
    let max_len = lengths.iter().copied().fold(0.0, f64::max);
    let cadence_ok = doc.shots.len() >= 2
        && lengths
            .iter()
            .all(|len| (MIN_SHOT_S - 0.05..=MAX_SHOT_S + 0.05).contains(len));
    let cut_detail = format!(
        "{} inquadrature, {} cambi, durata {:.2}..{:.2} s",
        doc.shots.len(),
        report.cuts,
        if min_len.is_finite() { min_len } else { 0.0 },
        max_len
    );
    add(
        &mut report,
        "cut_every_2_4s",
        "Cambio inquadratura ogni 2-4 secondi",
        cadence_ok,
        cut_detail,
    );

    let mut hook: Option<(f64, String)> = None;
    for line in &doc.audio.lines {
        let candidate = (line.start_s, format!("battuta '{}'", line.speaker));
        if line.start_s >= 0.0 && hook.as_ref().is_none_or(|(t, _)| line.start_s < *t) {
            hook = Some(candidate);
        }
    }
    for shot in &doc.shots {
        for action in &shot.actions {
            let low = action.clip.to_ascii_lowercase();
            if matches!(low.as_str(), "idle" | "listen" | "ascolta") {
                continue;
            }
            if action.start_s >= 0.0
                && hook.as_ref().is_none_or(|(t, _)| action.start_s < *t)
                && !doc.audio.lines.iter().any(|l| l.start_s == action.start_s)
            {
                hook = Some((action.start_s, format!("azione '{}'", action.clip)));
            }
        }
    }
    match &hook {
        Some((t, what)) => add(
            &mut report,
            "hook_within_2s",
            "Gancio entro 2 secondi",
            *t <= HOOK_MAX_S + 1e-6,
            format!("{what} a {t:.2} s"),
        ),
        None => add(
            &mut report,
            "hook_within_2s",
            "Gancio entro 2 secondi",
            false,
            "nessuna battuta o azione nel progetto".to_string(),
        ),
    }

    let hook_line = doc
        .audio
        .lines
        .iter()
        .filter(|l| l.start_s >= 0.0 && l.start_s <= HOOK_MAX_S + 1e-6)
        .min_by(|a, b| a.start_s.total_cmp(&b.start_s));
    match hook_line {
        Some(line) => add(
            &mut report,
            "hook_number",
            "Numero concreto nel gancio",
            line.text.chars().any(|c| c.is_ascii_digit()),
            format!("'{}'", line.text),
        ),
        None => add(
            &mut report,
            "hook_number",
            "Numero concreto nel gancio",
            false,
            "nessuna battuta nei primi 2 secondi".to_string(),
        ),
    }

    let mut sub_issues: Vec<String> = Vec::new();
    if doc.audio.lines.is_empty() {
        sub_issues.push("nessuna battuta/sottotitolo".to_string());
    }
    for (i, line) in doc.audio.lines.iter().enumerate() {
        if !is_complete_sentence(&line.text) {
            sub_issues.push(format!("riga {} non e' una frase intera", i + 1));
        }
        let start = line.start_s.max(0.0);
        let end = cue_end(doc, line);
        if start < 0.0 || end > doc.duration_s + 0.05 {
            sub_issues.push(format!("riga {} fuori durata", i + 1));
        }
        if let Some(next) = doc.audio.lines.get(i + 1) {
            if end > next.start_s + 0.05 {
                sub_issues.push(format!(
                    "riga {} si sovrappone alla {} ({:.2} > {:.2})",
                    i + 1,
                    i + 2,
                    end,
                    next.start_s
                ));
            }
        }
    }
    add(
        &mut report,
        "subtitles_complete",
        "Sottotitoli a frasi intere, non spezzati",
        sub_issues.is_empty(),
        if sub_issues.is_empty() {
            format!("{} battute complete", doc.audio.lines.len())
        } else {
            sub_issues.join("; ")
        },
    );

    let mut focus_issues = Vec::new();
    for (i, shot) in doc.shots.iter().enumerate() {
        let highlights: Vec<(&str, &str)> = shot
            .actions
            .iter()
            .filter(|a| {
                !matches!(
                    a.clip.to_ascii_lowercase().as_str(),
                    "idle" | "listen" | "ascolta"
                )
            })
            .map(|a| (a.character.as_str(), a.clip.as_str()))
            .collect();
        if highlights.len() != 1 {
            focus_issues.push(format!(
                "inquadratura {} ({}): {} evidenziati",
                i + 1,
                shot.name,
                highlights.len()
            ));
        }
    }
    add(
        &mut report,
        "single_highlight",
        "Un solo soggetto evidenziato per inquadratura",
        focus_issues.is_empty(),
        if focus_issues.is_empty() {
            "una azione principale per inquadratura".to_string()
        } else {
            focus_issues.join("; ")
        },
    );

    let cta_ok = match doc.audio.lines.last() {
        Some(last) => {
            let start_ok = last.start_s >= (doc.duration_s - CTA_TAIL_S).max(0.0)
                && last.start_s < doc.duration_s;
            let text_ok = contains_cta(&last.text);
            if !start_ok {
                add(
                    &mut report,
                    "cta_final",
                    "Invito all'azione finale (CTA)",
                    false,
                    format!(
                        "ultima battuta a {:.2} s, troppo presto per gli ultimi {:.0} s",
                        last.start_s, CTA_TAIL_S
                    ),
                );
                true
            } else if !text_ok {
                add(
                    &mut report,
                    "cta_final",
                    "Invito all'azione finale (CTA)",
                    false,
                    format!("ultima battuta senza parole CTA: '{}'", last.text),
                );
                true
            } else {
                add(
                    &mut report,
                    "cta_final",
                    "Invito all'azione finale (CTA)",
                    true,
                    format!("'{}' a {:.2} s", last.text, last.start_s),
                );
                true
            }
        }
        None => false,
    };
    if !cta_ok {
        add(
            &mut report,
            "cta_final",
            "Invito all'azione finale (CTA)",
            false,
            "nessuna battuta finale".to_string(),
        );
    }

    report.recompute();
    report
}

/// Finish the report after the render with measured loudness and duration.
pub fn finish(
    mut report: ShortsQaReport,
    loudness_lufs: Option<f64>,
    rendered_duration_s: Option<f64>,
) -> ShortsQaReport {
    report.loudness_lufs = loudness_lufs;
    match loudness_lufs {
        Some(l) => add(
            &mut report,
            "loudness_16_lufs",
            "Loudness integrata a -16 LUFS",
            (l - TARGET_LUFS).abs() <= LUFS_TOLERANCE,
            format!("{l:.2} LUFS (target {TARGET_LUFS:.0} +/- {LUFS_TOLERANCE:.0})"),
        ),
        None => add(
            &mut report,
            "loudness_16_lufs",
            "Loudness integrata a -16 LUFS",
            false,
            "loudness non misurata".to_string(),
        ),
    }
    let expected = report.duration_s;
    match rendered_duration_s {
        Some(d) => {
            let detail = format!("{d:.3} s nel file, {expected:.3} s nel progetto");
            add(
                &mut report,
                "rendered_duration",
                "Durata del file renderizzato coerente",
                (d - expected).abs() <= 0.25,
                detail,
            );
        }
        None => add(
            &mut report,
            "rendered_duration",
            "Durata del file renderizzato coerente",
            false,
            "ffprobe non ha misurato il file".to_string(),
        ),
    }
    report.recompute();
    report
}

/// Parse the integrated loudness (`I: -16.0 LUFS`) from `ffmpeg -af ebur128`.
pub fn parse_ebur128_lufs(text: &str) -> Option<f64> {
    let mut last = None;
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("I:") else {
            continue;
        };
        let num = rest.split_whitespace().next()?;
        if let Ok(v) = num.parse::<f64>() {
            if v.is_finite() && v > -70.0 {
                last = Some(v);
            }
        }
    }
    last
}

pub fn measure_loudness(path: &str) -> Result<f64, String> {
    if !Path::new(path).is_file() {
        return Err(format!("file not found: {path}"));
    }
    let out = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-nostats",
            "-i",
            path,
            "-filter_complex",
            "ebur128=peak=true",
            "-f",
            "null",
            "-",
        ])
        .output()
        .map_err(|e| format!("ffmpeg ebur128: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg ebur128 failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    parse_ebur128_lufs(&String::from_utf8_lossy(&out.stderr))
        .ok_or_else(|| "ebur128 output has no integrated loudness".to_string())
}

pub fn probe_duration(path: &str) -> Option<f64> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            path,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
}

fn parse_loudnorm_json(text: &str) -> Option<serde_json::Value> {
    let start = text.rfind('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&text[start..=end]).ok()
}

fn json_f64(v: &serde_json::Value, key: &str) -> Option<f64> {
    let x = v.get(key)?;
    x.as_f64()
        .or_else(|| x.as_str().and_then(|s| s.parse::<f64>().ok()))
        .filter(|x| x.is_finite())
}

/// Two-pass loudnorm to `target` LUFS (TP -1.5 dB, LRA 11) into a PCM16 WAV.
/// Falls back to single-pass dynamic loudnorm if the first measurement fails.
pub fn normalize_audio(input: &str, out: &str, target: f64) -> Result<(), String> {
    if !Path::new(input).is_file() {
        return Err(format!("audio input not found: {input}"));
    }
    if let Some(dir) = Path::new(out).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let analyze = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-nostats",
            "-i",
            input,
            "-af",
            &format!("loudnorm=I={target:.1}:TP=-1.5:LRA=11:print_format=json"),
            "-f",
            "null",
            "-",
        ])
        .output()
        .map_err(|e| format!("ffmpeg loudnorm analysis: {e}"))?;
    let measured = if analyze.status.success() {
        parse_loudnorm_json(&String::from_utf8_lossy(&analyze.stderr))
    } else {
        None
    };
    let filter = measured
        .as_ref()
        .and_then(|m| {
            Some(format!(
                "loudnorm=I={target:.1}:TP=-1.5:LRA=11:measured_I={}:measured_LRA={}:measured_TP={}:measured_thresh={}:offset={}:linear=true",
                json_f64(m, "input_i")?,
                json_f64(m, "input_lra")?,
                json_f64(m, "input_tp")?,
                json_f64(m, "input_thresh")?,
                json_f64(m, "target_offset")?,
            ))
        })
        .unwrap_or_else(|| format!("loudnorm=I={target:.1}:TP=-1.5:LRA=11"));
    let render = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i", input, "-af", &filter])
        .args(["-ar", "44100", "-ac", "2", "-c:a", "pcm_s16le", out])
        .output()
        .map_err(|e| format!("ffmpeg loudnorm: {e}"))?;
    if !render.status.success() {
        return Err(format!(
            "ffmpeg loudnorm failed: {}",
            String::from_utf8_lossy(&render.stderr)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{ActionRef, CharacterDefinition, ShotDefinition};

    fn shot(name: &str, start: f64, end: f64, action: ActionRef) -> ShotDefinition {
        ShotDefinition {
            name: name.to_string(),
            start_s: start,
            end_s: end,
            camera: "static".to_string(),
            lens_mm: 35.0,
            actions: vec![action],
        }
    }

    fn action(character: &str, clip: &str, start: f64, end: f64) -> ActionRef {
        ActionRef {
            character: character.to_string(),
            clip: clip.to_string(),
            start_s: start,
            end_s: end,
            target: None,
        }
    }

    fn good_doc() -> ProjectDocument {
        let mut doc = ProjectDocument::cafe_sketch();
        doc.duration_s = 30.0;
        doc.characters = vec![CharacterDefinition {
            id: "marco".to_string(),
            preset: "marco".to_string(),
            asset: None,
            voice: Some("it_m_m1".to_string()),
        }];
        doc.shots = (0..10)
            .map(|i| {
                let a = i as f64 * 3.0;
                shot(
                    &format!("s{i}"),
                    a,
                    a + 3.0,
                    action(
                        "marco",
                        if i % 2 == 0 { "talk" } else { "wave" },
                        a,
                        a + 3.0,
                    ),
                )
            })
            .collect();
        doc.audio.lines = vec![
            DialogueLine {
                speaker: "marco".to_string(),
                text: "In 30 secondi l'AI accende il motore.".to_string(),
                start_s: 0.4,
            },
            DialogueLine {
                speaker: "marco".to_string(),
                text: "Sceglie inquadrature e luci.".to_string(),
                start_s: 6.8,
            },
            DialogueLine {
                speaker: "marco".to_string(),
                text: "Salva e prova il copione.".to_string(),
                start_s: 27.4,
            },
        ];
        doc
    }

    #[test]
    fn good_project_passes_static_checks() {
        let doc = good_doc();
        let r = check_project(&doc, 1080, 1920);
        assert!(r.passed, "{:?}", r.failures);
        assert_eq!(r.cuts, 9);
        assert!(
            r.criteria
                .iter()
                .any(|c| c.id == "hook_within_2s" && c.passed)
        );
    }

    #[test]
    fn bad_project_reports_each_failure() {
        let mut doc = good_doc();
        doc.duration_s = 8.0;
        doc.shots = vec![shot("lunga", 0.0, 8.0, action("marco", "idle", 0.0, 8.0))];
        doc.audio.lines = vec![DialogueLine {
            speaker: "marco".to_string(),
            text: "frase senza fine".to_string(),
            start_s: 4.0,
        }];
        let r = check_project(&doc, 1920, 1080);
        assert!(!r.passed);
        for id in [
            "duration_15_35s",
            "vertical_9_16",
            "cut_every_2_4s",
            "hook_within_2s",
            "subtitles_complete",
            "single_highlight",
            "cta_final",
        ] {
            assert!(
                r.criteria.iter().any(|c| c.id == id && !c.passed),
                "missing failure {id}: {:?}",
                r.criteria
            );
        }
    }

    #[test]
    fn ebur128_parser_reads_integrated_loudness() {
        let text = "\
Integrated loudness:
  I:         -15.84 LUFS
  Threshold: -26.00 LUFS

Loudness range:
  LRA:         2.10 LU
";
        assert_eq!(parse_ebur128_lufs(text), Some(-15.84));
        assert_eq!(parse_ebur128_lufs("nothing"), None);
        let mut report = check_project(&good_doc(), 1080, 1920);
        report = finish(report, Some(-16.2), Some(30.0));
        assert!(report.passed, "{:?}", report.failures);
        let failed = finish(
            check_project(&good_doc(), 1080, 1920),
            Some(-25.0),
            Some(30.0),
        );
        assert!(!failed.passed);
        assert!(failed.failures.iter().any(|f| f.contains("loudness")));
    }

    #[test]
    fn example_shorts_project_passes_static_gate() {
        let text = include_str!("../examples/ai-cose-vere-30s.json");
        let doc = ProjectDocument::from_json(text).unwrap();
        let r = check_project(&doc, 1080, 1920);
        assert!(r.passed, "{:?}", r.failures);
    }
}
