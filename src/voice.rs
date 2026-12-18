//! Offline character voices: a deterministic Italian formant synthesizer.
//!
//! No network, no model files and no external TTS binary: text is mapped to
//! Italian phonemes (digraphs, vowels, stops, fricatives), then each segment
//! drives a small glottal source through three formant resonances shaped by
//! the voice profile. Each character gets a different pitch and vocal tract,
//! so two speakers in the same scene stay distinct. The WAV also drives
//! `crate::lipsync::mouth_curve`, so mouths follow the generated voices.
#![allow(dead_code)]

use crate::edit::{AudioTrack, srt_time};
use crate::lipsync::{Mouth, mouth_curve};
use crate::project::ProjectDocument;
use crate::score;

pub const RATE: u32 = 44100;

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceProfile {
    pub id: String,
    /// Base pitch in Hz.
    pub base_hz: f64,
    /// Vocal tract scale applied to all formants.
    pub formant_scale: f64,
    /// Speech rate multiplier (1.0 = normal, 0.9 slower).
    pub rate: f64,
}

/// Voice id to profile. Unknown ids fall back on a stable profile chosen from
/// the name, so project JSON never fails because of a missing voice id.
pub fn profile(id: &str) -> VoiceProfile {
    let low = id.to_ascii_lowercase();
    let (base_hz, formant_scale, rate) = if low.contains("female") || low.contains("donna") {
        if low.contains("02") {
            (182.0, 1.10, 1.0)
        } else {
            (198.0, 1.13, 1.0)
        }
    } else if low.contains("child") || low.contains("bambin") || low.contains("nino") {
        (252.0, 1.24, 1.05)
    } else if low.contains("cat") || low.contains("micio") {
        (320.0, 1.35, 0.95)
    } else if low.contains("02") {
        (98.0, 0.93, 0.98)
    } else if low.contains("male") || low.contains("uomo") || low.contains("marco") {
        (114.0, 0.96, 1.0)
    } else {
        let h = crate::edit::fnv(&low);
        let pick = h % 4;
        match pick {
            0 => (112.0, 0.96, 1.0),
            1 => (184.0, 1.10, 1.0),
            2 => (102.0, 0.93, 0.97),
            _ => (164.0, 1.06, 1.02),
        }
    };
    VoiceProfile {
        id: id.to_string(),
        base_hz,
        formant_scale,
        rate,
    }
}

pub fn default_voice_for_preset(preset: &str) -> String {
    match preset {
        "sofia" => "italian_female_01".to_string(),
        "luca" => "italian_male_02".to_string(),
        "nino" => "italian_child_01".to_string(),
        "micio" => "italian_cat_01".to_string(),
        _ => "italian_male_01".to_string(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg {
    Vowel(u8),
    /// Stop consonant: index kind (p,t,k,b,d,g) and voiced flag.
    Stop(u8, bool),
    /// Fricative/affricate: kind (s,sh,f,z,ch,j) and voiced flag.
    Fric(u8, bool),
    Nasal(u8),
    Liquid(u8),
    Pause,
}

const VOWELS: [[f64; 3]; 5] = [
    [720.0, 1240.0, 2600.0], // a
    [420.0, 1980.0, 2560.0], // e
    [290.0, 2240.0, 2900.0], // i
    [460.0, 860.0, 2550.0],  // o
    [330.0, 740.0, 2380.0],  // u
];

fn norm_char(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        c => c.to_ascii_lowercase(),
    }
}

fn vowel_idx(c: char) -> Option<u8> {
    match c {
        'a' => Some(0),
        'e' => Some(1),
        'i' => Some(2),
        'o' => Some(3),
        'u' => Some(4),
        _ => None,
    }
}

fn phonemes(text: &str) -> Vec<Seg> {
    let chars: Vec<char> = text
        .chars()
        .map(norm_char)
        .filter(|c| {
            c.is_ascii_alphabetic()
                || *c == ' '
                || *c == ','
                || *c == '.'
                || *c == '!'
                || *c == '?'
                || *c == ';'
                || *c == ':'
        })
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        let next2 = chars.get(i + 2).copied().unwrap_or(' ');
        if let Some(v) = vowel_idx(c) {
            out.push(Seg::Vowel(v));
            i += 1;
            continue;
        }
        match c {
            ' ' => {
                if !matches!(out.last(), Some(Seg::Pause)) {
                    out.push(Seg::Pause);
                }
                i += 1;
            }
            ',' | ';' | ':' => {
                out.push(Seg::Pause);
                i += 1;
            }
            '.' | '!' | '?' => {
                out.push(Seg::Pause);
                out.push(Seg::Pause);
                i += 1;
            }
            'c' => {
                if next == 'h' && matches!(next2, 'e' | 'i') {
                    out.push(Seg::Stop(0, false));
                    i += 2;
                } else if matches!(next, 'e' | 'i') {
                    out.push(Seg::Fric(4, false));
                    i += 1;
                } else {
                    out.push(Seg::Stop(0, false));
                    i += 1;
                }
            }
            'q' => {
                out.push(Seg::Stop(0, false));
                i += 1;
            }
            'g' => {
                if next == 'h' && matches!(next2, 'e' | 'i') {
                    out.push(Seg::Stop(3, true));
                    i += 2;
                } else if next == 'n' {
                    out.push(Seg::Nasal(1));
                    i += 2;
                } else if matches!(next, 'e' | 'i') {
                    out.push(Seg::Fric(5, true));
                    i += 1;
                } else {
                    out.push(Seg::Stop(3, true));
                    i += 1;
                }
            }
            's' => {
                if next == 'c' && matches!(next2, 'e' | 'i') {
                    out.push(Seg::Fric(1, false));
                    i += 2;
                } else {
                    out.push(Seg::Fric(0, false));
                    i += 1;
                }
            }
            'z' => {
                out.push(Seg::Fric(3, false));
                i += 1;
            }
            'p' => {
                out.push(Seg::Stop(0, false));
                i += 1;
            }
            't' => {
                out.push(Seg::Stop(1, false));
                i += 1;
            }
            'k' => {
                out.push(Seg::Stop(2, false));
                i += 1;
            }
            'b' => {
                out.push(Seg::Stop(3, true));
                i += 1;
            }
            'd' => {
                out.push(Seg::Stop(4, true));
                i += 1;
            }
            'f' => {
                out.push(Seg::Fric(2, false));
                i += 1;
            }
            'v' => {
                out.push(Seg::Fric(2, true));
                i += 1;
            }
            'm' => {
                out.push(Seg::Nasal(0));
                i += 1;
            }
            'n' => {
                out.push(Seg::Nasal(0));
                i += 1;
            }
            'l' => {
                out.push(Seg::Liquid(0));
                i += 1;
            }
            'r' => {
                out.push(Seg::Liquid(1));
                i += 1;
            }
            'j' | 'y' => {
                out.push(Seg::Liquid(2));
                i += 1;
            }
            'w' => {
                out.push(Seg::Liquid(3));
                i += 1;
            }
            'x' => {
                out.push(Seg::Stop(2, false));
                out.push(Seg::Fric(0, false));
                i += 1;
            }
            'h' => {
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    if out.is_empty() {
        out.push(Seg::Pause);
    }
    out
}

fn seg_duration(seg: Seg, rate: f64) -> f64 {
    let base = match seg {
        Seg::Vowel(_) => 0.082,
        Seg::Stop(_, _) => 0.050,
        Seg::Fric(_, _) => 0.072,
        Seg::Nasal(_) => 0.060,
        Seg::Liquid(_) => 0.052,
        Seg::Pause => 0.055,
    };
    base / rate.clamp(0.5, 2.0)
}

/// Estimated spoken duration of one line in seconds (used for subtitles and
/// to schedule dialogue lines).
pub fn line_duration_s(text: &str, voice_id: &str) -> f64 {
    let p = profile(voice_id);
    phonemes(text)
        .into_iter()
        .map(|s| {
            let d = seg_duration(s, p.rate);
            if matches!(s, Seg::Pause) { d * 1.8 } else { d }
        })
        .sum::<f64>()
        + 0.08
}

fn seg_formants(seg: Seg) -> Option<[f64; 3]> {
    match seg {
        Seg::Vowel(v) => Some(VOWELS[v as usize]),
        Seg::Nasal(_) => Some([260.0, 1150.0, 2300.0]),
        Seg::Liquid(k) => match k {
            0 => Some([360.0, 1250.0, 2750.0]), // l
            1 => Some([420.0, 1500.0, 2100.0]), // r
            2 => Some(VOWELS[2]),               // j
            _ => Some(VOWELS[4]),               // w
        },
        _ => None,
    }
}

fn synth_seg(
    seg: Seg,
    dur: f64,
    prof: &VoiceProfile,
    f0: f64,
    prev_formants: [f64; 3],
    noise_state: &mut u64,
    out: &mut Vec<f32>,
) -> [f64; 3] {
    let n = (dur * RATE as f64).round().max(1.0) as usize;
    let scale = prof.formant_scale;
    let target = seg_formants(seg).map(|f| [f[0] * scale, f[1] * scale, f[2] * scale]);
    let current = target.unwrap_or(prev_formants);
    let noise = |state: &mut u64| -> f64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        ((*state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let mut prev_noise = 0.0;
    for i in 0..n {
        let u = i as f64 / n.max(1) as f64;
        let env = {
            let attack = (i as f64 / (0.012 * RATE as f64)).min(1.0);
            let release = ((n.saturating_sub(i)) as f64 / (0.016 * RATE as f64)).min(1.0);
            attack * release
        };
        let sample = match seg {
            Seg::Pause => 0.0,
            Seg::Vowel(v) => {
                // Short glide from the previous vowel target, then hold.
                let glide = (u / 0.35).min(1.0);
                let f = |k: usize| prev_formants[k] + (current[k] - prev_formants[k]) * glide;
                let (f1, f2, f3) = (f(0), f(1), f(2));
                let _ = v;
                let mut s = 0.0;
                let mut norm = 0.0;
                let vibrato =
                    1.0 + 0.012 * (2.0 * std::f64::consts::PI * 5.1 * i as f64 / RATE as f64).sin();
                let pitch = f0 * vibrato;
                let max_k = (5200.0 / pitch) as usize;
                for k in 1..=max_k.clamp(1, 22) {
                    let freq = pitch * k as f64;
                    let bw = 1.0 / (1.0 + (freq / 4000.0).powi(2)) + 0.25 / k as f64;
                    let res = 1.0 * (-0.5 * ((freq - f1) / 85.0).powi(2)).exp()
                        + 0.65 * (-0.5 * ((freq - f2) / 115.0).powi(2)).exp()
                        + 0.32 * (-0.5 * ((freq - f3) / 170.0).powi(2)).exp();
                    let amp = bw * res / (k as f64).powf(0.55);
                    s += amp * (2.0 * std::f64::consts::PI * freq * i as f64 / RATE as f64).sin();
                    norm += amp * amp;
                }
                let gain = if norm > 1e-12 {
                    0.38 / norm.sqrt().max(1.0)
                } else {
                    0.0
                };
                (s * gain) as f32
            }
            Seg::Nasal(_) => {
                let (f1, f2, f3) = (current[0], current[1], current[2]);
                let mut s = 0.0;
                for k in 1..=10 {
                    let freq = f0 * k as f64;
                    let res = 1.0 * (-0.5 * ((freq - f1) / 90.0).powi(2)).exp()
                        + 0.35 * (-0.5 * ((freq - f2) / 110.0).powi(2)).exp()
                        + 0.08 * (-0.5 * ((freq - f3) / 160.0).powi(2)).exp();
                    let amp = res / (k as f64);
                    s += amp * (2.0 * std::f64::consts::PI * freq * i as f64 / RATE as f64).sin();
                }
                (s * 0.34) as f32
            }
            Seg::Liquid(kind) => {
                let (f1, f2, f3) = (current[0], current[1], current[2]);
                let mut s = 0.0;
                let max_k = (5000.0 / f0) as usize;
                for k in 1..=max_k.clamp(1, 14) {
                    let freq = f0 * k as f64;
                    let res = 1.0 * (-0.5 * ((freq - f1) / 100.0).powi(2)).exp()
                        + 0.55 * (-0.5 * ((freq - f2) / 130.0).powi(2)).exp()
                        + 0.22 * (-0.5 * ((freq - f3) / 180.0).powi(2)).exp();
                    let amp = res / (k as f64).powf(0.7);
                    s += amp * (2.0 * std::f64::consts::PI * freq * i as f64 / RATE as f64).sin();
                }
                let trill = if kind == 1 {
                    0.65 + 0.35 * (2.0 * std::f64::consts::PI * 26.0 * i as f64 / RATE as f64).sin()
                } else {
                    1.0
                };
                (s * 0.22 * trill) as f32
            }
            Seg::Fric(kind, voiced) => {
                let nz = noise(noise_state);
                let shape = match kind {
                    0 => nz - prev_noise,          // s: bright hiss
                    1 => (nz - prev_noise) * 0.8,  // sc: sh
                    2 => nz * 0.35,                // f/v: flat breath
                    3 => (nz - prev_noise) * 0.9,  // z: ts
                    4 => (nz - prev_noise) * 0.85, // c: ch
                    _ => (nz - prev_noise) * 0.75, // g: gi
                };
                let mut s = shape * 0.26;
                if voiced || matches!(kind, 4 | 5) {
                    let buzz = (2.0 * std::f64::consts::PI * f0 * i as f64 / RATE as f64).sin()
                        + 0.4
                            * (2.0 * std::f64::consts::PI * f0 * 2.0 * i as f64 / RATE as f64)
                                .sin();
                    s += buzz * if voiced { 0.10 } else { 0.04 };
                }
                prev_noise = nz;
                s as f32
            }
            Seg::Stop(kind, voiced) => {
                // Short closure, then a burst; voiced stops carry a low buzz after it.
                let burst_at = 0.62;
                if u < burst_at {
                    if voiced && u > 0.25 {
                        let buzz =
                            (2.0 * std::f64::consts::PI * f0 * 0.8 * i as f64 / RATE as f64).sin();
                        (buzz * 0.06) as f32
                    } else {
                        0.0
                    }
                } else {
                    let nz = noise(noise_state);
                    let bright = (nz - prev_noise) * 0.24;
                    prev_noise = nz;
                    let decay = (1.0 - (u - burst_at) / (1.0 - burst_at)).max(0.0);
                    let tone = if voiced {
                        (2.0 * std::f64::consts::PI * f0 * i as f64 / RATE as f64).sin() * 0.10
                    } else {
                        let center = match kind {
                            0 | 3 => 900.0,
                            1 | 4 => 2600.0,
                            _ => 1700.0,
                        };
                        (2.0 * std::f64::consts::PI * center * i as f64 / RATE as f64).sin() * 0.05
                    };
                    ((bright + tone) * decay) as f32
                }
            }
        };
        out.push(sample * env as f32);
    }
    current
}

/// Raw mono float samples for one line (22.05-44.1 kHz: `RATE`).
pub fn synth_line_f32(text: &str, prof: &VoiceProfile) -> Vec<f32> {
    let segs = phonemes(text);
    let mut out = Vec::new();
    let mut prev = [
        500.0 * prof.formant_scale,
        1500.0 * prof.formant_scale,
        2600.0 * prof.formant_scale,
    ];
    let mut seed =
        0x9e3779b97f4a7c15u64 ^ crate::edit::fnv(text) ^ crate::edit::fnv(&prof.id).rotate_left(17);
    let total_dur: f64 = segs.iter().map(|s| seg_duration(*s, prof.rate)).sum();
    let mut t = 0.0;
    for seg in &segs {
        let mut dur = seg_duration(*seg, prof.rate);
        if matches!(seg, Seg::Pause) {
            dur *= 1.8;
        }
        // Declination: lines fall gently from start to end, with a small accent
        // on each vowel so speech does not sound monotone.
        let frac = if total_dur > 0.0 { t / total_dur } else { 0.0 };
        let mut f0 = prof.base_hz * (1.10 - 0.18 * frac);
        if let Seg::Vowel(v) = seg {
            f0 *= 1.0 + 0.05 * ((t * 3.7 + *v as f64).sin());
        }
        prev = synth_seg(*seg, dur, prof, f0, prev, &mut seed, &mut out);
        t += dur;
    }
    // Normalize to a comfortable level and apply short fades to avoid clicks.
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak > 1e-6 {
        let g = 0.55 / peak;
        for x in &mut out {
            *x *= g;
        }
    }
    let fade = (0.008 * RATE as f64) as usize;
    for i in 0..fade.min(out.len() / 2) {
        let k = i as f32 / fade as f32;
        out[i] *= k;
        let j = out.len() - 1 - i;
        out[j] *= k;
    }
    out
}

pub fn synth_line(text: &str, voice_id: &str) -> Vec<i16> {
    let prof = profile(voice_id);
    synth_line_f32(text, &prof)
        .into_iter()
        .map(|x| (x.clamp(-1.0, 1.0) * 30000.0) as i16)
        .collect()
}

pub fn voice_of(doc: &ProjectDocument, speaker: &str) -> String {
    doc.characters
        .iter()
        .find(|c| c.id == speaker)
        .and_then(|c| c.voice.clone())
        .unwrap_or_else(|| "italian_male_01".to_string())
}

/// Synthesize every dialogue line at its timeline position and mix them into
/// one PCM16 mono track as long as `total_s`.
pub fn render_project(doc: &ProjectDocument, total_s: f64) -> Vec<i16> {
    render_lines(doc, total_s, None)
}

/// One speaker's voice only, for per-character mouth sync.
pub fn render_character(doc: &ProjectDocument, speaker: &str, total_s: f64) -> Vec<i16> {
    render_lines(doc, total_s, Some(speaker))
}

fn render_lines(doc: &ProjectDocument, total_s: f64, only: Option<&str>) -> Vec<i16> {
    let total = (total_s.max(0.0) * RATE as f64).round() as usize;
    let mut mix = vec![0f32; total];
    for line in &doc.audio.lines {
        if let Some(who) = only {
            if line.speaker != who {
                continue;
            }
        }
        let vid = voice_of(doc, &line.speaker);
        let prof = profile(&vid);
        let samples = synth_line_f32(&line.text, &prof);
        let start = (line.start_s.max(0.0) * RATE as f64).round() as usize;
        for (i, s) in samples.iter().enumerate() {
            let at = start + i;
            if at >= mix.len() {
                break;
            }
            // Keep speech below clipping when two lines overlap.
            mix[at] += *s * 0.95;
        }
    }
    mix.into_iter()
        .map(|x| (x.clamp(-1.0, 1.0) * 30000.0) as i16)
        .collect()
}

pub fn character_wav_bytes(doc: &ProjectDocument, speaker: &str, total_s: f64) -> Vec<u8> {
    score::wav_bytes(&render_character(doc, speaker, total_s), RATE)
}

/// Mouth curve for one speaker only (empty when the character has no lines).
pub fn character_mouth_curve(
    doc: &ProjectDocument,
    speaker: &str,
    total_s: f64,
    fps: u32,
) -> Vec<Mouth> {
    if !doc.audio.lines.iter().any(|l| l.speaker == speaker) {
        return Vec::new();
    }
    let bytes = character_wav_bytes(doc, speaker, total_s);
    mouth_curve(&bytes, fps).unwrap_or_default()
}

pub fn project_wav_bytes(doc: &ProjectDocument, total_s: f64) -> Vec<u8> {
    let samples = render_project(doc, total_s);
    score::wav_bytes(&samples, RATE)
}

pub fn write_project_wav(doc: &ProjectDocument, total_s: f64, path: &str) -> Result<(), String> {
    let samples = render_project(doc, total_s);
    score::write_wav(path, &samples, RATE)
}

/// Mouth shapes for the synthesized project voices, one per video frame.
pub fn project_mouth_curve(doc: &ProjectDocument, total_s: f64, fps: u32) -> Vec<Mouth> {
    let bytes = project_wav_bytes(doc, total_s);
    mouth_curve(&bytes, fps).unwrap_or_default()
}

/// SubRip captions from the project dialogue, timed with the synthesized voices.
pub fn project_srt(doc: &ProjectDocument) -> String {
    let mut out = String::new();
    for (i, line) in doc.audio.lines.iter().enumerate() {
        let vid = voice_of(doc, &line.speaker);
        let dur = line_duration_s(&line.text, &vid).min(6.0);
        let start = line.start_s.max(0.0);
        let end = (start + dur).min(doc.duration_s).max(start + 0.2);
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            srt_time(start),
            srt_time(end),
            line.text.trim()
        ));
    }
    out
}

/// Audio tracks for an edit list describing the synthesized project voices.
pub fn project_audio_track(_doc: &ProjectDocument, path: &str) -> AudioTrack {
    AudioTrack {
        name: "voices".to_string(),
        path: path.to_string(),
        start_s: 0.0,
        gain: 1.0,
        mute: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::ProjectDocument;

    fn rms(samples: &[i16]) -> f64 {
        if samples.is_empty() {
            return 0.0;
        }
        (samples.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn voices_are_deterministic_and_differ_by_profile() {
        let a = synth_line("Ciao, come stai?", "italian_male_01");
        let b = synth_line("Ciao, come stai?", "italian_male_01");
        let c = synth_line("Ciao, come stai?", "italian_female_01");
        assert_eq!(a, b);
        assert!(rms(&a) > 100.0, "voice must sound: rms {}", rms(&a));
        assert!(a.len().min(c.len()) > 2205);
        let n = a.len().min(c.len());
        assert_ne!(a[..n], c[..n]);
        let zero_crossings = |s: &[i16]| s.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!(
            zero_crossings(&c[..n]) > zero_crossings(&a[..n]) * 6 / 10,
            "female voice should carry more cycles"
        );
    }

    #[test]
    fn vowels_differ_and_text_length_changes_duration() {
        let a = synth_line("a", "italian_male_01");
        let i = synth_line("i", "italian_male_01");
        assert_ne!(a, i);
        let short = line_duration_s("ciao", "italian_male_01");
        let long = line_duration_s("ciao, come stai oggi?", "italian_male_01");
        assert!(long > short * 2.0, "{short} {long}");
    }

    #[test]
    fn project_voice_track_and_mouth_follow_the_lines() {
        let doc = ProjectDocument::cafe_sketch();
        let samples = render_project(&doc, doc.duration_s);
        assert_eq!(samples.len(), (doc.duration_s * RATE as f64) as usize);
        assert!(
            rms(&samples[..RATE as usize]) > 50.0,
            "first line starts at 0.6s"
        );
        let curve = project_mouth_curve(&doc, doc.duration_s, doc.fps);
        assert!(
            curve.iter().any(|m| m.open > 0.5),
            "mouth should open on speech"
        );
        assert!(curve.iter().all(|m| (0.45..=1.0).contains(&m.wide)));
        let srt = project_srt(&doc);
        assert!(srt.contains("Un cappuccino, per favore."));
        assert!(srt.contains("00:00:00,600 -->"));
    }

    #[test]
    fn unknown_voice_id_falls_back_deterministically() {
        let p = profile("voce_sconosciuta");
        assert!(p.base_hz > 80.0 && p.base_hz < 340.0);
        assert_eq!(profile("voce_sconosciuta"), p);
    }
}
