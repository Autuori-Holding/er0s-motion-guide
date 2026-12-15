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
        "cosmic" => Some(
            "format=gbrp,split=3[base][b1][b2];\
             [b1]curves=all='0/0 0.35/0.04 0.70/0.72 1/1',gblur=sigma=5[bl1];\
             [b2]curves=all='0/0 0.45/0.02 0.80/0.75 1/1',gblur=sigma=18[bl2];\
             [base][bl1]blend=all_mode=screen:all_opacity=0.42[x];\
             [x][bl2]blend=all_mode=screen:all_opacity=0.38,vignette=PI/8,noise=alls=2:allf=t,format=rgb24",
        ),
        _ => None,
    }
}

/// Escape a path for ffmpeg's `subtitles='path'` filter value.
pub(crate) fn escape_subtitles_path(p: &str) -> String {
    p.replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}
