//! Media boundary: tool checks, encoder plans, probe encodes and ffmpeg
//! style/subtitle filter helpers live behind this trait so the encoder can
//! later become a native Rust binding without touching the CLI, the MCP server
//! or the render pipeline. `FfmpegMedia` is the current behaviour; ingest,
//! pack and reproduce pipelines still spawn ffmpeg/ffprobe directly.
#![allow(dead_code)]

use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct EncoderOpts {
    pub encoder: String,
    pub x264_preset: String,
    pub crf: String,
    pub nv_preset: String,
    pub nv_cq: String,
    pub nv_tune: String,
    pub vk_qp: String,
}

/// ffmpeg codec name plus the args that go before and after the input.
#[derive(Clone, Debug, PartialEq)]
pub struct EncoderPlan {
    pub codec: &'static str,
    pub pre_args: Vec<String>,
    pub post_args: Vec<String>,
}

pub trait MediaBackend {
    fn tool_ok(&self, tool: &str) -> bool;
    fn encoder_listed(&self, codec: &str) -> bool;
    fn encoder_plan(&self, opts: &EncoderOpts) -> Result<EncoderPlan, String>;
    /// ffmpeg video-filter chain for a named grade style (`--grade` maps to warm).
    fn style_filter(&self, name: &str) -> Option<String>;
    /// Escape a path for ffmpeg's `subtitles='path'` filter value.
    fn escape_subtitles_path(&self, path: &str) -> String;
    /// One-frame test encode per codec; failures name a reason.
    fn probe_encode(&self, codec: &str) -> String;
}

/// The current subprocess backend. Every method is the old `main.rs` body.
pub struct FfmpegMedia;

impl MediaBackend for FfmpegMedia {
    fn tool_ok(&self, tool: &str) -> bool {
        Command::new(tool)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn encoder_listed(&self, codec: &str) -> bool {
        Command::new("ffmpeg")
            .args(["-hide_banner", "-encoders"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(codec))
            .unwrap_or(false)
    }

    fn encoder_plan(&self, o: &EncoderOpts) -> Result<EncoderPlan, String> {
        let s = |x: &[&str]| x.iter().map(|t| t.to_string()).collect::<Vec<String>>();
        match o.encoder.as_str() {
            "x264" => {
                const P: [&str; 9] = [
                    "ultrafast",
                    "superfast",
                    "veryfast",
                    "faster",
                    "fast",
                    "medium",
                    "slow",
                    "slower",
                    "veryslow",
                ];
                if !P.contains(&o.x264_preset.as_str()) {
                    return Err("--x264-preset must be ultrafast ... veryslow".into());
                }
                let crf: u32 = o
                    .crf
                    .parse()
                    .map_err(|_| "--crf must be an integer from 0 to 51")?;
                if crf > 51 {
                    return Err("--crf must be an integer from 0 to 51".into());
                }
                Ok(EncoderPlan {
                    codec: "libx264",
                    pre_args: vec![],
                    post_args: s(&[
                        "-c:v",
                        "libx264",
                        "-preset",
                        &o.x264_preset,
                        "-crf",
                        &o.crf,
                        "-pix_fmt",
                        "yuv420p",
                    ]),
                })
            }
            "nvenc" | "nv" => {
                let cq: f32 = o
                    .nv_cq
                    .parse()
                    .map_err(|_| "--nv-cq must be a number from 1 to 51")?;
                if !(1.0..=51.0).contains(&cq) {
                    return Err("--nv-cq must be from 1 (best) to 51".into());
                }
                if !["p1", "p2", "p3", "p4", "p5", "p6", "p7"].contains(&o.nv_preset.as_str()) {
                    return Err("--nv-preset must be p1 (fastest) to p7 (best quality)".into());
                }
                if !["hq", "ll", "ull", "lossless"].contains(&o.nv_tune.as_str()) {
                    return Err("--nv-tune must be hq, ll, ull or lossless".into());
                }
                // Constant-quality VBR: rc vbr + cq + b:v 0, with AQ and lookahead.
                Ok(EncoderPlan {
                    codec: "h264_nvenc",
                    pre_args: vec![],
                    post_args: s(&[
                        "-c:v",
                        "h264_nvenc",
                        "-preset",
                        &o.nv_preset,
                        "-tune",
                        &o.nv_tune,
                        "-rc",
                        "vbr",
                        "-cq",
                        &o.nv_cq,
                        "-b:v",
                        "0",
                        "-spatial-aq",
                        "1",
                        "-rc-lookahead",
                        "32",
                        "-pix_fmt",
                        "yuv420p",
                    ]),
                })
            }
            "vulkan" | "vk" => {
                let qp: u32 = o
                    .vk_qp
                    .parse()
                    .map_err(|_| "--vk-qp must be an integer from 0 to 255")?;
                if qp > 255 {
                    return Err("--vk-qp must be an integer from 0 to 255".into());
                }
                // Vulkan video encode needs frames uploaded to a Vulkan device as NV12.
                Ok(EncoderPlan {
                    codec: "h264_vulkan",
                    pre_args: s(&["-init_hw_device", "vulkan=vk:0", "-filter_hw_device", "vk"]),
                    post_args: s(&[
                        "-vf",
                        "format=nv12,hwupload",
                        "-c:v",
                        "h264_vulkan",
                        "-qp",
                        &o.vk_qp,
                    ]),
                })
            }
            e => Err(format!("Unknown encoder '{e}' (x264, nvenc, vulkan)")),
        }
    }

    fn style_filter(&self, name: &str) -> Option<String> {
        match name {
            "warm" => Some("eq=saturation=1.18:contrast=1.06,vignette=PI/5".to_string()),
            "noir" => Some("eq=saturation=0.25:contrast=1.18,vignette=PI/4".to_string()),
            "pop" => Some("eq=saturation=1.55:contrast=1.08".to_string()),
            "soft" => Some("eq=saturation=0.92:contrast=0.94:gamma=1.08".to_string()),
            "poster" => Some("elbg=l=8:n=1:seed=7".to_string()),
            "blueprint" => Some("eq=saturation=0.15:contrast=1.20,negate".to_string()),
            "cosmic" => Some(
                "format=rgb24,gblur=sigma=0.45,eq=contrast=1.09:brightness=-0.015:saturation=1.04,format=gbrp,split=3[base][b1][b2];\
                 [b1]curves=all='0/0 0.30/0.03 0.68/0.66 1/1',gblur=sigma=5[bl1];\
                 [b2]curves=all='0/0 0.45/0.01 0.85/0.62 1/1',gblur=sigma=20[bl2];\
                 [base][bl1]blend=all_mode=screen:all_opacity=0.26[x];\
                 [x][bl2]blend=all_mode=screen:all_opacity=0.18,vignette=PI/7,noise=alls=2:allf=t,unsharp=5:5:0.9,format=rgb24"
                    .to_string(),
            ),
            _ => None,
        }
    }

    fn escape_subtitles_path(&self, path: &str) -> String {
        path.replace('\\', "/")
            .replace(':', "\\:")
            .replace('\'', "\\'")
    }

    fn probe_encode(&self, codec: &str) -> String {
        let plan_name = match codec {
            "libx264" => "x264",
            "h264_nvenc" => "nvenc",
            "h264_vulkan" => "vulkan",
            other => other,
        };
        let opts = EncoderOpts {
            encoder: plan_name.to_string(),
            x264_preset: "veryfast".to_string(),
            crf: "18".to_string(),
            nv_preset: "p7".to_string(),
            nv_cq: "18".to_string(),
            nv_tune: "hq".to_string(),
            vk_qp: "20".to_string(),
        };
        let plan = match self.encoder_plan(&opts) {
            Ok(p) => p,
            Err(e) => return format!("plan failed: {e}"),
        };
        let out = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x180:d=0.5:r=25",
            ])
            .args(&plan.pre_args)
            .args(&plan.post_args)
            .args(["-f", "null", "-"])
            .output();
        match out {
            Ok(o) if o.status.success() => "ok".to_string(),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                err.lines()
                    .last()
                    .unwrap_or("failed")
                    .trim()
                    .chars()
                    .take(140)
                    .collect()
            }
            Err(e) => format!("spawn failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(encoder: &str) -> EncoderOpts {
        EncoderOpts {
            encoder: encoder.to_string(),
            x264_preset: "veryfast".to_string(),
            crf: "18".to_string(),
            nv_preset: "p7".to_string(),
            nv_cq: "18".to_string(),
            nv_tune: "hq".to_string(),
            vk_qp: "20".to_string(),
        }
    }

    #[test]
    fn plan_x264_defaults() {
        let p = FfmpegMedia.encoder_plan(&opts("x264")).unwrap();
        assert_eq!(p.codec, "libx264");
        assert!(p.pre_args.is_empty());
        let i = p.post_args.iter().position(|a| a == "-preset").unwrap();
        assert_eq!(p.post_args[i + 1], "veryfast");
        let j = p.post_args.iter().position(|a| a == "-crf").unwrap();
        assert_eq!(p.post_args[j + 1], "18");
    }

    #[test]
    fn plan_vulkan_pre_args_hold_hw_device() {
        let p = FfmpegMedia.encoder_plan(&opts("vulkan")).unwrap();
        assert_eq!(p.codec, "h264_vulkan");
        assert_eq!(p.pre_args[0], "-init_hw_device");
        assert!(p.post_args.iter().any(|a| a == "h264_vulkan"));
    }

    #[test]
    fn plan_rejects_bad_values() {
        let mut bad = opts("x264");
        bad.x264_preset = "bogus".to_string();
        assert!(
            FfmpegMedia
                .encoder_plan(&bad)
                .unwrap_err()
                .contains("x264-preset")
        );
        assert!(
            FfmpegMedia
                .encoder_plan(&opts("nope"))
                .unwrap_err()
                .contains("Unknown encoder")
        );
    }

    #[test]
    fn style_filter_and_subtitle_escape() {
        assert!(
            FfmpegMedia
                .style_filter("warm")
                .unwrap()
                .contains("saturation=1.18")
        );
        assert!(
            FfmpegMedia
                .style_filter("noir")
                .unwrap()
                .contains("vignette=PI/4")
        );
        assert!(FfmpegMedia.style_filter("unknown").is_none());
        assert_eq!(FfmpegMedia.escape_subtitles_path("a:b'c\\d"), "a\\:b\\'c/d");
    }
}
