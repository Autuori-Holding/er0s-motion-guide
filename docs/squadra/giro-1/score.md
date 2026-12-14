---
modello: auto
tipo: file
file:
  - src/score.rs
---
GOAL: Create src/score.rs with a deterministic synthesized chord-pad score and a PCM16 WAV writer, plus unit tests.

1. Create `src/score.rs` with exactly this code:

```rust
//! Deterministic synthesized score: one chord pad per shot, plus a PCM16 WAV writer. Std-only.

pub const SAMPLE_RATE: u32 = 44100;

fn envelope(t: f64, dur: f64) -> f64 {
    if t < 0.0 {
        return 0.0;
    }
    let attack = (t / 0.25).min(1.0);
    let release = if t <= dur {
        1.0
    } else {
        (1.0 - (t - dur) / 0.35).max(0.0)
    };
    attack * release
}

/// Synthesize one chord pad per shot. `shot_frames` are shot lengths in
/// frames; the output is mono PCM16 samples at 44.1 kHz, as long as the film.
pub fn synth_score(shot_frames: &[u32], fps: u32) -> Vec<i16> {
    let fps = fps.max(1);
    let total_frames: u32 = shot_frames.iter().sum();
    let total = (total_frames as u64 * SAMPLE_RATE as u64 / fps as u64) as usize;
    let mut mix = vec![0f64; total];
    let roots = [196.0f64, 220.0, 174.61, 164.81, 146.83, 261.63];
    let mut start_frame = 0u32;
    for (i, &len) in shot_frames.iter().enumerate() {
        let start_s = start_frame as f64 / fps as f64;
        let dur_s = len as f64 / fps as f64;
        let root = roots[i % roots.len()];
        let freqs = [root, root * 1.2599, root * 1.4983];
        let start = (start_s * SAMPLE_RATE as f64) as usize;
        let end = (((start_s + dur_s + 0.35) * SAMPLE_RATE as f64) as usize).min(total);
        for (harm, amp) in [(1.0f64, 1.0f64), (2.0, 0.35), (3.0, 0.12)] {
            for (fi, f0) in freqs.iter().enumerate() {
                let f = *f0 * harm;
                let gain = amp * 0.11 / (1.0 + fi as f64 * 0.4);
                for n in start..end {
                    let t = n as f64 / SAMPLE_RATE as f64 - start_s;
                    let env = envelope(t, dur_s);
                    if env <= 0.0 {
                        continue;
                    }
                    mix[n] += (2.0 * std::f64::consts::PI * f * t).sin() * gain * env;
                }
            }
        }
        start_frame += len;
    }
    // Global fade-out over the last 0.1 s to avoid an end click.
    let fade = (SAMPLE_RATE / 10) as usize;
    if total > fade {
        for (k, s) in mix[total - fade..].iter_mut().enumerate() {
            *s *= 1.0 - k as f64 / fade as f64;
        }
    }
    mix.iter().map(|v| (v.clamp(-1.0, 1.0) * 30000.0) as i16).collect()
}

/// Encode mono PCM16 samples as a WAV file byte vector.
pub fn wav_bytes(samples: &[i16], rate: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + samples.len() * 2) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(samples.len() * 2) as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn write_wav(path: &str, samples: &[i16], rate: u32) -> Result<(), String> {
    std::fs::write(path, wav_bytes(samples, rate)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window_max(samples: &[i16], center: usize) -> i32 {
        let lo = center.saturating_sub(500);
        let hi = (center + 500).min(samples.len());
        samples[lo..hi].iter().map(|s| (*s as i32).abs()).max().unwrap_or(0)
    }

    #[test]
    fn synth_length_and_levels() {
        let samples = synth_score(&[48, 48], 24);
        assert_eq!(samples.len(), 176400); // 96 frames at 24 fps = 4 s at 44.1 kHz
        assert!(samples.iter().map(|s| (*s as i32).abs()).max().unwrap_or(0) > 1000);
        assert!(window_max(&samples, 44100) > 100, "first shot must sound");
        assert!(window_max(&samples, 132300) > 100, "second shot must sound");
    }

    #[test]
    fn synth_empty_and_zero_length() {
        assert!(synth_score(&[], 24).is_empty());
        assert!(synth_score(&[0], 24).is_empty());
    }

    #[test]
    fn wav_header_is_consistent() {
        let bytes = wav_bytes(&[0, 1000, -1000], 44100);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
        assert_eq!(bytes.len(), 50);
    }
}
```

2. Do nothing else. Do not edit any other file. Do not add the module to main.rs (the coordinator wires it in).

CHECK:
- `src/score.rs` exists with the 3 tests listed above (synth_length_and_levels, synth_empty_and_zero_length, wav_header_is_consistent)
- the only file touched is `src/score.rs`
