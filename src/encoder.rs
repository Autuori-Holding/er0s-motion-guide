//! ffmpeg encoder selection and argument plans.
#![allow(unused_imports)]

use crate::media::{FfmpegMedia, MediaBackend};

pub(crate) use crate::media::EncoderOpts;

pub(crate) fn encoder_listed(enc: &str) -> bool {
    FfmpegMedia.encoder_listed(enc)
}

/// Returns (ffmpeg codec name, args before the input, args after the input).
pub(crate) fn encoder_plan(
    o: &EncoderOpts,
) -> Result<(&'static str, Vec<String>, Vec<String>), String> {
    let p = FfmpegMedia.encoder_plan(o)?;
    Ok((p.codec, p.pre_args, p.post_args))
}

/// One-frame test encode per codec, used by `--check` so failures name a reason.
pub(crate) fn probe_encode(codec: &str) -> String {
    FfmpegMedia.probe_encode(codec)
}
