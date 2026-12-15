//! ffmpeg filter chains: burn-in, subtitles, styles, LUTs.
#![allow(unused_imports)]

use crate::*;

/// ffmpeg video-filter chain for a named grade style (`--grade` maps to warm).
pub(crate) fn style_vf(name: &str) -> Option<&'static str> {
    match name {
        "warm" => Some("eq=saturation=1.18:contrast=1.06,vignette=PI/5"),
        "noir" => Some("eq=saturation=0.25:contrast=1.18,vignette=PI/4"),
        "pop" => Some("eq=saturation=1.55:contrast=1.08"),
        "soft" => Some("eq=saturation=0.92:contrast=0.94:gamma=1.08"),
        "poster" => Some("elbg=l=8:n=1:seed=7"),
        "blueprint" => Some("eq=saturation=0.15:contrast=1.20,negate"),
        _ => None,
    }
}

/// Escape a path for ffmpeg's `subtitles='path'` filter value.
pub(crate) fn escape_subtitles_path(p: &str) -> String {
    p.replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}
