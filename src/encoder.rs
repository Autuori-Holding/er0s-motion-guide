//! ffmpeg encoder selection and argument plans.
#![allow(unused_imports)]

use crate::*;

pub(crate) fn encoder_listed(enc: &str) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(enc))
        .unwrap_or(false)
}

pub(crate) struct EncoderOpts {
    pub(crate) encoder: String,
    pub(crate) x264_preset: String,
    pub(crate) crf: String,
    pub(crate) nv_preset: String,
    pub(crate) nv_cq: String,
    pub(crate) nv_tune: String,
    pub(crate) vk_qp: String,
}

/// Returns (ffmpeg codec name, args before the input, args after the input).
pub(crate) fn encoder_plan(
    o: &EncoderOpts,
) -> Result<(&'static str, Vec<String>, Vec<String>), String> {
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
            Ok((
                "libx264",
                vec![],
                s(&[
                    "-c:v",
                    "libx264",
                    "-preset",
                    &o.x264_preset,
                    "-crf",
                    &o.crf,
                    "-pix_fmt",
                    "yuv420p",
                ]),
            ))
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
            Ok((
                "h264_nvenc",
                vec![],
                s(&[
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
            ))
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
            Ok((
                "h264_vulkan",
                s(&["-init_hw_device", "vulkan=vk:0", "-filter_hw_device", "vk"]),
                s(&[
                    "-vf",
                    "format=nv12,hwupload",
                    "-c:v",
                    "h264_vulkan",
                    "-qp",
                    &o.vk_qp,
                ]),
            ))
        }
        e => Err(format!("Unknown encoder '{e}' (x264, nvenc, vulkan)")),
    }
}

/// One-frame test encode per codec, used by `--check` so failures name a reason.
pub(crate) fn probe_encode(codec: &str) -> String {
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
    let (_codec, pre, post) = match encoder_plan(&opts) {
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
        .args(&pre)
        .args(&post)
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
