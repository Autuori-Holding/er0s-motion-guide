//! ffmpeg filter chains: burn-in, subtitles, styles, LUTs.
#![allow(unused_imports)]

use crate::media::{FfmpegMedia, MediaBackend};
use crate::*;

/// ffmpeg video-filter chain for a named grade style (`--grade` maps to warm).
pub(crate) fn style_vf(name: &str) -> Option<String> {
    FfmpegMedia.style_filter(name)
}

/// Escape a path for ffmpeg's `subtitles='path'` filter value.
pub(crate) fn escape_subtitles_path(p: &str) -> String {
    FfmpegMedia.escape_subtitles_path(p)
}
