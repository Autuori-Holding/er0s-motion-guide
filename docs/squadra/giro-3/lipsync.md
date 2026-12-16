---
modello: auto
tipo: file
file:
  - src/lipsync.rs
---
GOAL: Create src/lipsync.rs: turn a WAV voice track into one mouth shape per video frame.

1. Create `src/lipsync.rs` with exactly this code:

```rust
//! Lip-sync: the mouth follows the voice.
//!
//! `mouth_curve` reads a WAV file and returns one `Mouth` per video frame:
//! openness from the RMS envelope, width from the zero-crossing rate. The face
//! layer draws these two numbers, so a film only needs the frame index.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mouth {
    /// 0 closed, 1 wide open.
    pub open: f64,
    /// 0.45 round (u, o), 1.0 wide (a, e).
    pub wide: f64,
}

pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// PCM 8/16 bit and IEEE float 32, mono or stereo (averaged to mono).
pub fn parse_wav(bytes: &[u8]) -> Result<Wav, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let mut i = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let len = u32_at(bytes, i + 4) as usize;
        let body = i + 8;
        if body + len > bytes.len() {
            break;
        }
        if id == b"fmt " && len >= 16 {
            fmt = Some((
                u16_at(bytes, body),
                u16_at(bytes, body + 2),
                u32_at(bytes, body + 4),
                u16_at(bytes, body + 14),
            ));
        } else if id == b"data" {
            data = Some(&bytes[body..body + len]);
        }
        i = body + len + (len & 1);
    }
    let (format, channels, rate, bits) = fmt.ok_or("WAV without fmt chunk")?;
    let data = data.ok_or("WAV without data chunk")?;
    if channels == 0 {
        return Err("WAV with zero channels".into());
    }
    if rate == 0 {
        return Err("WAV with zero sample rate".into());
    }
    let mut samples = Vec::new();
    match (format, bits) {
        (1, 8) => {
            for &c in data {
                samples.push((c as f32 - 128.0) / 128.0);
            }
        }
        (1, 16) => {
            for c in data.chunks_exact(2) {
                samples.push(i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0);
            }
        }
        (3, 32) => {
            for c in data.chunks_exact(4) {
                samples.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            }
        }
        _ => return Err(format!("unsupported WAV: format {format}, {bits} bits")),
    }
    if channels > 1 {
        let ch = channels as usize;
        samples = samples
            .chunks(ch)
            .map(|f| f.iter().sum::<f32>() / ch as f32)
            .collect();
    }
    Ok(Wav {
        rate,
        channels,
        samples,
    })
}

/// One mouth per video frame, from frame 0 to the end of the audio.
pub fn mouth_curve(bytes: &[u8], fps: u32) -> Result<Vec<Mouth>, String> {
    if fps == 0 {
        return Err("fps must be positive".into());
    }
    let wav = parse_wav(bytes)?;
    let step = wav.rate as f64 / fps as f64;
    let total = (wav.samples.len() as f64 / step).ceil() as usize;
    let mut out = Vec::with_capacity(total);
    let mut smooth = 0.0;
    for f in 0..total {
        let a = ((f as f64 * step) as usize).min(wav.samples.len());
        let b = (((f + 1) as f64 * step) as usize).min(wav.samples.len());
        let win = &wav.samples[a..b];
        let rms = if win.is_empty() {
            0.0
        } else {
            (win.iter().map(|s| (s * s) as f64).sum::<f64>() / win.len() as f64).sqrt()
        };
        let db = 20.0 * (rms + 1e-6).log10();
        // -45 dB is the noise floor, -12 dB is a full open mouth.
        let level = ((db + 45.0) / 33.0).clamp(0.0, 1.0);
        // Fast attack, slow release, like a real jaw.
        smooth += (level - smooth) * if level > smooth { 0.75 } else { 0.25 };
        let zc = if win.len() > 1 {
            win.windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count() as f64
                / win.len() as f64
        } else {
            0.0
        };
        let wide = (0.45 + zc * 3.0).clamp(0.45, 1.0);
        out.push(Mouth {
            open: smooth,
            wide,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(samples: &[f32], rate: u32, channels: u16) -> Vec<u8> {
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|s| ((s * 32767.0) as i16).to_le_bytes())
            .collect();
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn tone(freq: f64, amp: f32, seconds: f64, rate: u32) -> Vec<f32> {
        let n = (seconds * rate as f64) as usize;
        (0..n)
            .map(|i| {
                let p = 2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64;
                amp * p.sin() as f32
            })
            .collect()
    }

    #[test]
    fn silence_keeps_the_mouth_closed() {
        let bytes = wav(&vec![0.0; 16000], 16000, 1);
        let curve = mouth_curve(&bytes, 25).unwrap();
        assert!(curve.iter().all(|m| m.open < 0.01));
    }

    #[test]
    fn a_loud_tone_opens_the_mouth() {
        let bytes = wav(&tone(440.0, 0.9, 1.0, 16000), 16000, 1);
        let curve = mouth_curve(&bytes, 25).unwrap();
        assert!(curve[10..].iter().any(|m| m.open > 0.8));
        assert!(curve.iter().all(|m| (0.45..=1.0).contains(&m.wide)));
    }

    #[test]
    fn stereo_is_averaged_and_bad_headers_fail() {
        let mut stereo = Vec::new();
        for s in tone(300.0, 0.5, 0.2, 8000) {
            stereo.push(s);
            stereo.push(s);
        }
        let curve = mouth_curve(&wav(&stereo, 8000, 2), 20).unwrap();
        assert!(!curve.is_empty());
        assert!(parse_wav(b"RIFF....").is_err());
        assert!(parse_wav(b"not a wav at all").is_err());
    }
}
```

2. Do nothing else. Do not create any other file and do not edit any other file.

CHECK:
- `src/lipsync.rs` exists with the code above
- the three tests (silence, loud tone, stereo/errors) pass
- the only file touched is `src/lipsync.rs`
