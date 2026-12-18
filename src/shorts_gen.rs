//! Five-block vertical Shorts generator driven by full-screen screenshots.
//!
//! Structure (calibrated on the 9/10 reference): opening hook, one promise,
//! three feature cards with one highlighted item at a time, a fixed title and
//! the full screens (never cropped, only the highlighted region changes), and
//! a closing CTA card. Visual composition and text are rendered through
//! ffmpeg/libass; voice and score reuse the engine's deterministic audio.
#![allow(dead_code)]

use crate::project::{
    ActionRef, AudioTimeline, CharacterDefinition, DialogueLine, PROJECT_IR_VERSION,
    ProjectDocument, RenderProfile, ShotDefinition,
};
use crate::shorts_qa::{self, ShortsQaReport};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

const BASE_W: f64 = 1080.0;
const BASE_H: f64 = 1920.0;
const SCREEN_X: f64 = 40.0;
const SCREEN_Y: f64 = 300.0;
const SCREEN_W: f64 = 1000.0;
const SCREEN_H: f64 = 1080.0;

fn d_open() -> f64 {
    2.5
}
fn d_promise() -> f64 {
    4.0
}
fn d_three() -> f64 {
    3.0
}
fn d_fps() -> u32 {
    30
}
fn d_true() -> bool {
    true
}
fn d_voice() -> String {
    "it_m_m1".to_string()
}
fn d_version() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShortsSpec {
    #[serde(default = "d_version")]
    pub version: u32,
    pub title: String,
    #[serde(default)]
    pub brand: String,
    #[serde(default = "d_voice")]
    pub voice: String,
    #[serde(default = "d_true")]
    pub music: bool,
    #[serde(default = "d_fps")]
    pub fps: u32,
    #[serde(default = "d_open")]
    pub opening_s: f64,
    #[serde(default)]
    pub opening: Opening,
    #[serde(default = "d_promise")]
    pub promise_s: f64,
    #[serde(default)]
    pub promise: Promise,
    #[serde(default = "d_three")]
    pub card_s: f64,
    #[serde(default)]
    pub cards: Vec<Card>,
    #[serde(default = "d_three")]
    pub screen_s: f64,
    #[serde(default)]
    pub screens_title: String,
    pub screens: Vec<Screen>,
    #[serde(default = "d_three")]
    pub closing_s: f64,
    #[serde(default)]
    pub closing: Closing,
    #[serde(default)]
    pub narration: Vec<NarrationLine>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Opening {
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub sub: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Promise {
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub keyword: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Card {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub items: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Highlight {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Screen {
    pub image: String,
    #[serde(default)]
    pub highlight: Option<Highlight>,
    #[serde(default)]
    pub caption: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Closing {
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub proof: String,
    #[serde(default)]
    pub price: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub devices: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NarrationLine {
    pub start_s: f64,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Timeline {
    pub opening: (f64, f64),
    pub promise: (f64, f64),
    pub cards: (f64, f64),
    pub screens: (f64, f64),
    pub closing: (f64, f64),
    pub total: f64,
    pub shots: Vec<f64>,
}

impl Timeline {
    pub fn from_spec(spec: &ShortsSpec) -> Timeline {
        let mut t = 0.0;
        let mut shots = Vec::new();
        let opening = (t, t + spec.opening_s);
        t += spec.opening_s;
        shots.push(spec.opening_s);
        let promise = (t, t + spec.promise_s);
        t += spec.promise_s;
        shots.push(spec.promise_s);
        let cards_start = t;
        for _ in &spec.cards {
            shots.push(spec.card_s);
            t += spec.card_s;
        }
        let cards = (cards_start, t);
        let screens_start = t;
        for _ in &spec.screens {
            shots.push(spec.screen_s);
            t += spec.screen_s;
        }
        let screens = (screens_start, t);
        let closing = (t, t + spec.closing_s);
        shots.push(spec.closing_s);
        t += spec.closing_s;
        Timeline {
            opening,
            promise,
            cards,
            screens,
            closing,
            total: t,
            shots,
        }
    }
}

fn png_dimensions(path: &Path) -> Result<(u32, u32), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(format!("{}: not a PNG image", path.display()));
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 {
        return Err(format!("{}: zero-sized PNG", path.display()));
    }
    Ok((w, h))
}

fn resolve_image(spec_path: &Path, image: &str) -> Result<PathBuf, String> {
    let path = Path::new(image);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        spec_path.parent().unwrap_or(Path::new(".")).join(path)
    };
    if !joined.is_file() {
        return Err(format!("screen image not found: {}", joined.display()));
    }
    Ok(joined)
}

#[allow(clippy::type_complexity)]
fn validate_spec(
    spec: &ShortsSpec,
    spec_path: &Path,
) -> Result<(Timeline, Vec<(PathBuf, u32, u32)>), String> {
    if spec.version != 1 {
        return Err(format!("unsupported shorts spec version {}", spec.version));
    }
    if spec.title.trim().is_empty() {
        return Err("shorts spec needs a title".into());
    }
    if !(1..=240).contains(&spec.fps) {
        return Err("fps outside 1..=240".into());
    }
    if spec.opening.headline.trim().is_empty() {
        return Err("opening headline must not be empty".into());
    }
    if spec.promise.lines.is_empty() || spec.promise.lines.iter().any(|l| l.trim().is_empty()) {
        return Err("promise needs at least one non-empty line".into());
    }
    if spec.cards.is_empty() || spec.cards.len() > 4 {
        return Err("cards needs 1..=4 cards".into());
    }
    for (i, card) in spec.cards.iter().enumerate() {
        if card.title.trim().is_empty() || card.items.is_empty() || card.items.len() > 6 {
            return Err(format!("card {} needs a title and 1..=6 items", i + 1));
        }
    }
    if spec.screens.is_empty() || spec.screens.len() > 8 {
        return Err("screens needs 1..=8 full-screen images".into());
    }
    if spec.closing.cta.trim().is_empty() {
        return Err("closing needs a CTA".into());
    }
    for (name, d) in [
        ("opening_s", spec.opening_s),
        ("promise_s", spec.promise_s),
        ("card_s", spec.card_s),
        ("screen_s", spec.screen_s),
        ("closing_s", spec.closing_s),
    ] {
        if !d.is_finite() || !(2.0..=4.0).contains(&d) {
            return Err(format!("{name} must be within 2..=4 seconds"));
        }
    }
    if !spec.screens.iter().all(|_| spec.screen_s <= 3.05) {
        return Err("screen_s must be 2..=3 seconds (full-screen readable)".into());
    }
    let timeline = Timeline::from_spec(spec);
    if !(20.0..=35.0).contains(&timeline.total) {
        return Err(format!(
            "total duration {:.2} s outside 20..=35 s (adjust block durations or screen count)",
            timeline.total
        ));
    }
    let mut images = Vec::new();
    for (i, screen) in spec.screens.iter().enumerate() {
        let path = resolve_image(spec_path, &screen.image)?;
        let (w, h) = png_dimensions(&path)?;
        images.push((path, w, h));
        if let Some(hs) = &screen.highlight {
            let vals = [hs.x, hs.y, hs.w, hs.h];
            if vals.iter().any(|v| !v.is_finite())
                || hs.w <= 0.0
                || hs.h <= 0.0
                || hs.x < 0.0
                || hs.y < 0.0
                || hs.x + hs.w > 1.001
                || hs.y + hs.h > 1.001
            {
                return Err(format!(
                    "screen {} highlight must stay inside 0..=1 with positive w/h",
                    i + 1
                ));
            }
        }
    }
    if spec.narration.is_empty() {
        return Err("narration needs at least one complete sentence".into());
    }
    for (i, line) in spec.narration.iter().enumerate() {
        if !line.start_s.is_finite() || line.start_s < 0.0 || line.start_s >= timeline.total {
            return Err(format!("narration line {} is outside the timeline", i + 1));
        }
        let t = line.text.trim();
        let last = t.chars().last().unwrap_or(' ');
        if !matches!(last, '.' | '!' | '?' | '…') {
            return Err(format!(
                "narration line {} is not a complete sentence: '{}'",
                i + 1,
                t
            ));
        }
    }
    Ok((timeline, images))
}

/// Synthetic Project IR used to apply the same Shorts QA gate to the generated
/// five-block timeline (cuts, hook with number, subtitles, CTA, loudness).
pub fn synthetic_project(
    spec: &ShortsSpec,
    timeline: &Timeline,
    width: usize,
    height: usize,
) -> ProjectDocument {
    let mut shots = Vec::new();
    let mut at = 0.0;
    let labels = spec
        .opening
        .headline
        .split_whitespace()
        .next()
        .unwrap_or("hook")
        .to_string();
    let mut push = |name: &str, dur: f64| {
        let start = at;
        let end = at + dur;
        at = end;
        shots.push(ShotDefinition {
            name: name.to_string(),
            start_s: start,
            end_s: end,
            camera: "static".to_string(),
            lens_mm: 35.0,
            actions: vec![ActionRef {
                character: "voce".to_string(),
                clip: "talk".to_string(),
                start_s: start,
                end_s: end,
                target: None,
            }],
        });
    };
    push(&labels, spec.opening_s);
    push("promessa", spec.promise_s);
    for (i, _) in spec.cards.iter().enumerate() {
        push(&format!("scheda {}", i + 1), spec.card_s);
    }
    for (i, _) in spec.screens.iter().enumerate() {
        push(&format!("schermata {}", i + 1), spec.screen_s);
    }
    push("chiusura", spec.closing_s);
    let _ = timeline;
    ProjectDocument {
        version: PROJECT_IR_VERSION,
        title: spec.title.clone(),
        duration_s: at,
        fps: spec.fps,
        width: width as u32,
        height: height as u32,
        seed: 20261218,
        environment: "studio".to_string(),
        assets: Vec::new(),
        characters: vec![CharacterDefinition {
            id: "voce".to_string(),
            preset: "marco".to_string(),
            asset: None,
            voice: Some(spec.voice.clone()),
        }],
        shots,
        audio: AudioTimeline {
            lines: spec
                .narration
                .iter()
                .map(|l| DialogueLine {
                    speaker: "voce".to_string(),
                    text: l.text.clone(),
                    start_s: l.start_s,
                })
                .collect(),
            music: if spec.music {
                Some("synth_pad".to_string())
            } else {
                None
            },
        },
        render: RenderProfile {
            renderer: "cpu".to_string(),
            width: width as u32,
            height: height as u32,
        },
    }
}

fn ass_time(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    let h = cs / 360000;
    let m = (cs / 6000) % 60;
    let s = (cs / 100) % 60;
    let c = cs % 100;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

fn ass_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N")
}

/// Shrink a font size so a single line fits the safe width without clipping.
fn fit_fs(base: i32, text: &str, max_w: f64) -> i32 {
    let chars = text.chars().count().max(1) as f64;
    // Liberation Sans bold averages about 0.57 em per glyph; keep a margin.
    let by_width = (max_w / (chars * 0.57)).floor() as i32;
    base.min(by_width.max(24))
}

fn colored_keyword(text: &str, keyword: &str, color: &str) -> String {
    if keyword.is_empty() {
        return ass_escape(text);
    }
    let low = text.to_ascii_lowercase();
    let key = keyword.to_ascii_lowercase();
    if let Some(pos) = low.find(&key) {
        let a = ass_escape(&text[..pos]);
        let b = ass_escape(&text[pos..pos + keyword.len()]);
        let c = ass_escape(&text[pos + keyword.len()..]);
        format!("{a}{{\\c&H{color}&}}{b}{{\\c&HFFFFFF&}}{c}")
    } else {
        ass_escape(text)
    }
}

/// Build the ASS script with titles, promise keyword, card highlights, fixed
/// screen title, closing fields and narration subtitles.
pub fn build_ass(spec: &ShortsSpec, timeline: &Timeline) -> String {
    const ACCENT: &str = "FFB27F"; // #7fb2ff in ASS BGR
    let mut out = String::new();
    out.push_str(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 1080\nPlayResY: 1920\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\n",
    );
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str("Style: Title,Liberation Sans,92,&H00FFFFFF,&H00FFFFFF,&H00151B28,&H80000000,-1,0,0,0,100,100,0,0,1,5,2,5,40,40,40,1\n");
    out.push_str("Style: Big,Liberation Sans,150,&H00FFFFFF,&H00FFFFFF,&H00151B28,&H80000000,-1,0,0,0,100,100,0,0,1,6,3,5,40,40,40,1\n");
    out.push_str("Style: Body,Liberation Sans,64,&H00FFFFFF,&H00FFFFFF,&H00151B28,&H80000000,-1,0,0,0,100,100,0,0,1,4,2,5,40,40,40,1\n");
    out.push_str("Style: Small,Liberation Sans,46,&H00FFFFFF,&H00FFFFFF,&H00151B28,&H80000000,-1,0,0,0,100,100,0,0,1,3,1,5,40,40,40,1\n");
    out.push_str("Style: Sub,Liberation Sans,56,&H00FFFFFF,&H00FFFFFF,&H00151B28,&H66000000,-1,0,0,0,100,100,0,0,1,4,2,2,80,80,300,1\n");
    out.push_str("\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");

    // 1. Opening: large word + optional subline.
    {
        let (s, e) = timeline.opening;
        let fs = fit_fs(150, &spec.opening.headline, 920.0);
        out.push_str(&format!(
            "Dialogue: 0,{},{},Big,,0,0,0,,{{\\an5\\pos(540,760)\\fs{fs}}}{}\n",
            ass_time(s),
            ass_time(e),
            ass_escape(&spec.opening.headline)
        ));
        if !spec.opening.sub.trim().is_empty() {
            let fs = fit_fs(64, &spec.opening.sub, 900.0);
            out.push_str(&format!(
                "Dialogue: 0,{},{},Body,,0,0,0,,{{\\an5\\pos(540,980)\\fs{fs}\\c&H{}&}}{}\n",
                ass_time(s),
                ass_time(e),
                ACCENT,
                ass_escape(&spec.opening.sub)
            ));
        }
        if !spec.brand.trim().is_empty() {
            out.push_str(&format!(
                "Dialogue: 0,{},{},Small,,0,0,0,,{{\\an5\\pos(540,1160)\\fs40\\alpha&H40&}}{}\n",
                ass_time(s),
                ass_time(e),
                ass_escape(&spec.brand)
            ));
        }
    }

    // 2. Promise: two lines, keyword colored.
    {
        let (s, e) = timeline.promise;
        let n = spec.promise.lines.len().min(3);
        let start_y = if n == 1 { 820 } else { 700 };
        let fs = spec
            .promise
            .lines
            .iter()
            .take(n)
            .map(|l| fit_fs(92, l, 940.0))
            .min()
            .unwrap_or(92);
        for (i, line) in spec.promise.lines.iter().take(n).enumerate() {
            let text = colored_keyword(line, &spec.promise.keyword, ACCENT);
            out.push_str(&format!(
                "Dialogue: 0,{},{},Title,,0,0,0,,{{\\an5\\pos(540,{})\\fs{fs}}}{}\n",
                ass_time(s),
                ass_time(e),
                start_y + i * 140,
                text
            ));
        }
    }

    // 3. Three cards, four items that light up one at a time.
    {
        for (ci, card) in spec.cards.iter().enumerate() {
            let a = timeline.cards.0 + ci as f64 * spec.card_s;
            let b = a + spec.card_s;
            let tfs = fit_fs(92, &card.title, 940.0);
            out.push_str(&format!(
                "Dialogue: 0,{},{},Title,,0,0,0,,{{\\an5\\pos(540,480)\\fs{tfs}}}{}\n",
                ass_time(a),
                ass_time(b),
                ass_escape(&card.title)
            ));
            let items = &card.items;
            let slots = items.len().max(1);
            let slot_dur = (b - a) / slots as f64;
            for slot in 0..slots {
                let sa = a + slot as f64 * slot_dur;
                let sb = if slot + 1 == slots { b } else { sa + slot_dur };
                for (j, item) in items.iter().enumerate() {
                    let y = 760 + j * 130;
                    let style = if j == slot {
                        format!("{{\\an5\\pos(540,{y})\\fs62\\b1\\c&H{ACCENT}&\\u1}}")
                    } else {
                        format!("{{\\an5\\pos(540,{y})\\fs54\\alpha&H90&}}")
                    };
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},Body,,0,0,0,,{}{}\n",
                        ass_time(sa),
                        ass_time(sb),
                        style,
                        ass_escape(item)
                    ));
                }
            }
        }
    }

    // 4. Screens block: fixed title and per-screen caption.
    {
        let (s, e) = timeline.screens;
        let title = if spec.screens_title.trim().is_empty() {
            spec.title.clone()
        } else {
            spec.screens_title.clone()
        };
        let tfs = fit_fs(92, &title, 940.0);
        out.push_str(&format!(
            "Dialogue: 0,{},{},Title,,0,0,0,,{{\\an5\\pos(540,225)\\fs{tfs}}}{}\n",
            ass_time(s),
            ass_time(e),
            ass_escape(&title)
        ));
        for (i, screen) in spec.screens.iter().enumerate() {
            let sa = s + i as f64 * spec.screen_s;
            let sb = sa + spec.screen_s;
            if !screen.caption.trim().is_empty() {
                let cfs = fit_fs(46, &screen.caption, 920.0);
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Small,,0,0,0,,{{\\an5\\pos(540,1450)\\fs{cfs}}}{}\n",
                    ass_time(sa),
                    ass_time(sb),
                    ass_escape(&screen.caption)
                ));
            }
        }
    }

    // 5. Closing card: name, devices, address, proof, price and CTA last.
    {
        let (s, e) = timeline.closing;
        let mut y = 430;
        let mut rows: Vec<(String, i32, bool, bool)> = Vec::new();
        if !spec.closing.headline.trim().is_empty() {
            rows.push((spec.closing.headline.clone(), 58, false, false));
        }
        if !spec.closing.devices.is_empty() {
            rows.push((spec.closing.devices.join("  ·  "), 44, false, true));
        }
        if !spec.closing.address.trim().is_empty() {
            rows.push((spec.closing.address.clone(), 54, true, false));
        }
        if !spec.closing.proof.trim().is_empty() {
            rows.push((spec.closing.proof.clone(), 48, false, false));
        }
        if !spec.closing.price.trim().is_empty() {
            rows.push((spec.closing.price.clone(), 52, false, false));
        }
        if !spec.closing.cta.trim().is_empty() {
            rows.push((spec.closing.cta.clone(), 72, true, true));
        }
        for (line, size, accent, bold) in rows {
            let fs = fit_fs(size, &line, 900.0);
            let color = if accent {
                format!("\\c&H{ACCENT}&")
            } else {
                String::new()
            };
            let weight = if bold { "\\b1" } else { "" };
            out.push_str(&format!(
                "Dialogue: 0,{},{},Body,,0,0,0,,{{\\an5\\pos(540,{y})\\fs{fs}{color}{weight}}}{}\n",
                ass_time(s),
                ass_time(e),
                ass_escape(&line)
            ));
            y += if bold { 130 } else { 104 };
        }
    }

    // Narration subtitles, complete sentences, in the safe bottom zone.
    for line in &spec.narration {
        let dur = crate::voice::line_duration_s(&line.text, &spec.voice).min(6.0);
        let end = (line.start_s + dur).min(timeline.total);
        let sfs = fit_fs(56, &line.text, 900.0);
        out.push_str(&format!(
            "Dialogue: 1,{},{},Sub,,0,0,0,,{{\\fs{sfs}}}{}\n",
            ass_time(line.start_s),
            ass_time(end),
            ass_escape(&line.text)
        ));
    }
    out
}

fn fit_rect(img_w: u32, img_h: u32, scale: f64) -> (i32, i32, i32, i32) {
    let area_x = SCREEN_X * scale;
    let area_y = SCREEN_Y * scale;
    let area_w = SCREEN_W * scale;
    let area_h = SCREEN_H * scale;
    let iw = img_w as f64;
    let ih = img_h as f64;
    let k = (area_w / iw).min(area_h / ih);
    let w = (iw * k).round().max(1.0);
    let h = (ih * k).round().max(1.0);
    let x = area_x + (area_w - w) * 0.5;
    let y = area_y + (area_h - h) * 0.5;
    (x.round() as i32, y.round() as i32, w as i32, h as i32)
}

/// Build the ffmpeg filter_complex for the slideshow plus text and highlights.
pub fn build_filter(
    spec: &ShortsSpec,
    images: &[(PathBuf, u32, u32)],
    timeline: &Timeline,
    width: usize,
    height: usize,
) -> String {
    let scale = width as f64 / BASE_W;
    let mut parts: Vec<String> = Vec::new();
    parts.push("[0:v]format=rgb24[bg]".to_string());
    let mut last = "bg".to_string();
    for (i, (_, iw, ih)) in images.iter().enumerate() {
        let (x, y, w, h) = fit_rect(*iw, *ih, scale);
        parts.push(format!(
            "[{}:v]scale={w}:{h}:flags=lanczos,format=rgb24[img{i}]",
            i + 1
        ));
        let a = timeline.screens.0 + i as f64 * spec.screen_s;
        let b = a + spec.screen_s;
        let next = format!("v{i}");
        parts.push(format!(
            "[{last}][img{i}]overlay=x={x}:y={y}:enable='between(t,{a:.3},{b:.3})'[{next}]"
        ));
        last = next;
    }
    // Spotlight: dim everything outside the highlighted region, then outline it.
    for (i, screen) in spec.screens.iter().enumerate() {
        let Some(hs) = &screen.highlight else {
            continue;
        };
        let (_, iw, ih) = &images[i];
        let (sx, sy, sw, sh) = fit_rect(*iw, *ih, scale);
        let hx = sx + (hs.x * sw as f64).round() as i32;
        let hy = sy + (hs.y * sh as f64).round() as i32;
        let hw = (hs.w * sw as f64).round().max(2.0) as i32;
        let hh = (hs.h * sh as f64).round().max(2.0) as i32;
        let a = timeline.screens.0 + i as f64 * spec.screen_s;
        let b = a + spec.screen_s;
        let en = format!("enable='between(t,{a:.3},{b:.3})'");
        let mut boxes: Vec<String> = Vec::new();
        let w = width as i32;
        let h = height as i32;
        if hy > 0 {
            boxes.push(format!(
                "drawbox=x=0:y=0:w={w}:h={hy}:color=black@0.45:t=fill:{en}"
            ));
        }
        let bottom = hy + hh;
        if bottom < h {
            boxes.push(format!(
                "drawbox=x=0:y={bottom}:w={w}:h={}:color=black@0.45:t=fill:{en}",
                h - bottom
            ));
        }
        if hx > 0 {
            boxes.push(format!(
                "drawbox=x=0:y={hy}:w={hx}:h={hh}:color=black@0.45:t=fill:{en}"
            ));
        }
        let right = hx + hw;
        if right < w {
            boxes.push(format!(
                "drawbox=x={right}:y={hy}:w={}:h={hh}:color=black@0.45:t=fill:{en}",
                w - right
            ));
        }
        let border = (8.0 * scale).round().max(2.0) as i32;
        boxes.push(format!(
            "drawbox=x={hx}:y={hy}:w={hw}:h={hh}:color=0xFFD24A@0.95:t={border}:{en}"
        ));
        let next = format!("spot{i}");
        parts.push(format!("[{last}]{}[{}]", boxes.join(","), next));
        last = next;
    }
    parts.push(format!(
        "[{last}]subtitles=filename='{}':charenc=UTF-8[vout]",
        crate::filters::escape_subtitles_path(SHORTS_ASS_PLACEHOLDER)
    ));
    parts.join(";")
}

// Placeholder replaced by render_spec with the real escaped ASS path.
const SHORTS_ASS_PLACEHOLDER: &str = "__ER0S_SHORTS_ASS__";

fn cache_dir(spec_text: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".cache")
        .join("er0s-shorts-gen")
        .join(format!("{:016x}", crate::edit::fnv(spec_text)))
}

/// Validate a spec file and return the static QA report without rendering.
pub fn check_spec(spec_path: &str) -> Result<(ShortsSpec, Timeline, ShortsQaReport), String> {
    let text = std::fs::read_to_string(spec_path).map_err(|e| format!("{spec_path}: {e}"))?;
    let spec: ShortsSpec = serde_json::from_str(&text).map_err(|e| format!("spec JSON: {e}"))?;
    let (timeline, _) = validate_spec(&spec, Path::new(spec_path))?;
    let doc = synthetic_project(&spec, &timeline, 1080, 1920);
    doc.validate()?;
    let report = shorts_qa::check_project(&doc, 1080, 1920);
    if !report.passed {
        return Err(format!(
            "Shorts QA failed before render: {}",
            report.failures.join("; ")
        ));
    }
    Ok((spec, timeline, report))
}

/// Render the five-block Shorts spec to `out` at `scale`, run the QA gate and
/// write `<out>.qa.json` plus the ASS sidecar.
pub fn render_spec(spec_path: &str, out: &str, scale: f64) -> Result<ShortsQaReport, String> {
    if !(0.1..=1.0).contains(&scale) {
        return Err("--scale must be from 0.1 to 1.0".into());
    }
    let spec_text = std::fs::read_to_string(spec_path).map_err(|e| format!("{spec_path}: {e}"))?;
    let (spec, timeline, static_report) = check_spec(spec_path)?;
    let (_, images) = validate_spec(&spec, Path::new(spec_path))?;
    let width = (((BASE_W * scale) / 2.0).round() as usize * 2).max(64);
    let height = (((BASE_H * scale) / 2.0).round() as usize * 2).max(64);

    let cache = cache_dir(&spec_text);
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let ass_path = cache.join("overlay.ass");
    let ass = build_ass(&spec, &timeline);
    std::fs::write(&ass_path, &ass).map_err(|e| e.to_string())?;
    if let Some(dir) = Path::new(out).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let ass_sidecar = Path::new(out).with_extension("ass");
    let _ = std::fs::write(&ass_sidecar, &ass);

    let total = timeline.total;
    let total_frames = (total * spec.fps as f64).round().max(1.0) as u32;
    let shot_frames: Vec<u32> = timeline
        .shots
        .iter()
        .map(|d| (d * spec.fps as f64).round().max(1.0) as u32)
        .collect();
    let doc = synthetic_project(&spec, &timeline, width, height);

    // Deterministic voice + optional score, mixed and normalized to -16 LUFS.
    let voice_path = cache.join("voice.wav");
    crate::voice::write_project_wav(&doc, total, &voice_path.to_string_lossy())?;
    let mut inputs_audio = vec![voice_path.to_string_lossy().to_string()];
    if spec.music {
        let score_path = cache.join("score.wav");
        let samples: Vec<i16> = crate::score::synth_score(&shot_frames, spec.fps)
            .into_iter()
            .map(|s| (s as f32 * 0.25) as i16)
            .collect();
        crate::score::write_wav(
            &score_path.to_string_lossy(),
            &samples,
            crate::score::SAMPLE_RATE,
        )?;
        inputs_audio.push(score_path.to_string_lossy().to_string());
    }
    let mixed = if inputs_audio.len() == 1 {
        inputs_audio[0].clone()
    } else {
        let p = cache.join("mix.wav");
        crate::edit::mix_files(&inputs_audio, total, &p)?
    };
    let master = cache.join("master-16lufs.wav");
    if !master.is_file() {
        shorts_qa::normalize_audio(&mixed, &master.to_string_lossy(), shorts_qa::TARGET_LUFS)?;
    }

    let mut argv: Vec<String> = vec!["-y".into(), "-loglevel".into(), "error".into()];
    argv.push("-f".into());
    argv.push("lavfi".into());
    argv.push("-i".into());
    argv.push(format!(
        "color=c=0x101826:s={width}x{height}:r={}:d={total:.3}",
        spec.fps
    ));
    for (path, _, _) in &images {
        argv.push("-loop".into());
        argv.push("1".into());
        argv.push("-framerate".into());
        argv.push(spec.fps.to_string());
        argv.push("-t".into());
        argv.push(format!("{total:.3}"));
        argv.push("-i".into());
        argv.push(path.to_string_lossy().to_string());
    }
    let audio_index = images.len() + 1;
    argv.push("-i".into());
    argv.push(master.to_string_lossy().to_string());

    let filter = build_filter(&spec, &images, &timeline, width, height).replace(
        &crate::filters::escape_subtitles_path(SHORTS_ASS_PLACEHOLDER),
        &crate::filters::escape_subtitles_path(&ass_path.to_string_lossy()),
    );
    argv.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        format!("{audio_index}:a:0"),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "19".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "160k".into(),
        "-t".into(),
        format!("{total:.3}"),
        "-movflags".into(),
        "+faststart".into(),
        out.into(),
    ]);
    let result = Command::new("ffmpeg")
        .args(&argv)
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    if total_frames == 0 {
        return Err("shorts has zero frames".into());
    }
    let lufs = shorts_qa::measure_loudness(out).ok();
    let duration = shorts_qa::probe_duration(out);
    let report = shorts_qa::finish(static_report, lufs, duration);
    let qa_path = Path::new(out).with_extension("qa.json");
    let _ = std::fs::write(&qa_path, report.to_json());
    if !report.passed {
        return Err(format!("Shorts QA failed: {}", report.failures.join("; ")));
    }
    Ok(report)
}

pub fn command(args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "shorts <spec.json> [--out file.mp4] [--scale 0.25] [--check]\n\
             Spec JSON: opening, promise, cards, screens[] (full-screen PNG), closing, narration."
        );
        return Ok(());
    }
    let mut spec_path: Option<String> = None;
    let mut out: Option<String> = None;
    let mut scale = 1.0f64;
    let mut check = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => {
                out = Some(it.next().ok_or("--out needs a value")?.clone());
            }
            "--scale" => {
                scale = it
                    .next()
                    .ok_or("--scale needs a value")?
                    .parse()
                    .map_err(|_| "Bad --scale")?;
            }
            "--check" => check = true,
            s if s.starts_with("--") => return Err(format!("Unknown shorts option '{s}'")),
            s => {
                if spec_path.is_some() {
                    return Err(format!("Unexpected argument '{s}' after the spec"));
                }
                spec_path = Some(s.to_string());
            }
        }
    }
    let spec_path = spec_path.ok_or("shorts needs a spec JSON path")?;
    if check {
        let (_, timeline, report) = check_spec(&spec_path)?;
        println!("{}", report.to_json());
        eprintln!(
            "Shorts spec ok: {:.2} s, {} shots",
            timeline.total,
            timeline.shots.len()
        );
        return Ok(());
    }
    let out = out.unwrap_or_else(|| "renders/shorts/shorts.mp4".to_string());
    let report = render_spec(&spec_path, &out, scale)?;
    eprintln!(
        "Shorts QA: PASS ({} criteri, {:.1} LUFS) -> {}",
        report.criteria.len(),
        report.loudness_lufs.unwrap_or(0.0),
        Path::new(&out).with_extension("qa.json").display()
    );
    println!("{out}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_path() -> String {
        format!("{}/examples/shorts-er0s.json", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn sample_spec_has_five_blocks_and_passes_gate() {
        let (spec, timeline, report) = check_spec(&spec_path()).unwrap();
        assert_eq!(spec.screens.len(), 5);
        assert_eq!(spec.cards.len(), 3);
        assert!(report.passed, "{:?}", report.failures);
        assert!((timeline.opening.1 - 2.5).abs() < 1e-6);
        assert!((timeline.total - 33.5).abs() < 0.01, "{}", timeline.total);
        // Every shot is 2..4 s and the 5 screens occupy 15 s.
        for d in &timeline.shots {
            assert!((2.0..=4.0).contains(d), "{d}");
        }
        assert_eq!(timeline.shots.len(), 1 + 1 + 3 + 5 + 1);
        assert!((timeline.screens.1 - timeline.screens.0 - 15.0).abs() < 1e-6);
    }

    #[test]
    fn ass_contains_structure_text_and_keyword_colour() {
        let (spec, timeline, _) = check_spec(&spec_path()).unwrap();
        let ass = build_ass(&spec, &timeline);
        assert!(ass.contains(&spec.opening.headline), "{ass}");
        assert!(ass.contains("\\c&HFFB27F&"), "keyword colour override");
        assert!(ass.contains(&spec.closing.cta), "closing CTA");
        assert!(ass.contains("Salva e prova"), "subtitle narration");
        assert_eq!(ass.matches("Style: Sub").count(), 1);
        // Five screen captions get their own events.
        for screen in &spec.screens {
            if !screen.caption.is_empty() {
                assert!(ass.contains(&screen.caption), "{}", screen.caption);
            }
        }
    }

    #[test]
    fn filter_scales_full_screen_without_crop_and_highlights() {
        let (spec, timeline, _) = check_spec(&spec_path()).unwrap();
        let (_, images) = validate_spec(&spec, Path::new(&spec_path())).unwrap();
        let filter = build_filter(&spec, &images, &timeline, 270, 480);
        assert!(filter.contains("scale=250:156"), "{filter}");
        assert!(filter.contains("overlay=x=10:y=132"), "{filter}");
        assert!(filter.contains("drawbox=x="), "{filter}");
        assert!(filter.contains("subtitles=filename='__ER0S_SHORTS_ASS__'"));
        assert_eq!(filter.matches("overlay=").count(), 5);
    }

    #[test]
    fn validation_rejects_cropped_or_missing_screens_and_bad_duration() {
        let mut spec: ShortsSpec =
            serde_json::from_str(&std::fs::read_to_string(spec_path()).unwrap()).unwrap();
        spec.screens[0].image = "fixtures/screens/missing.png".into();
        assert!(validate_spec(&spec, Path::new(&spec_path())).is_err());
        let mut spec: ShortsSpec =
            serde_json::from_str(&std::fs::read_to_string(spec_path()).unwrap()).unwrap();
        spec.screens[0].highlight = Some(Highlight {
            x: 0.9,
            y: 0.9,
            w: 0.3,
            h: 0.1,
        });
        assert!(validate_spec(&spec, Path::new(&spec_path())).is_err());
        let mut spec: ShortsSpec =
            serde_json::from_str(&std::fs::read_to_string(spec_path()).unwrap()).unwrap();
        spec.screens.clear();
        assert!(validate_spec(&spec, Path::new(&spec_path())).is_err());
    }

    #[test]
    fn highlighting_keeps_edge_inside_image_bounds() {
        let (x, y, w, h) = fit_rect(1600, 1000, 0.25);
        assert!(x >= 0 && y >= 0 && w > 0 && h > 0);
        assert!(x + w <= 270 && y + h <= 480);
        // 1000x1080 box at 0.25: the 1600x1000 image scales to 250x156.25.
        assert_eq!((w, h), (250, 156));
    }
}
