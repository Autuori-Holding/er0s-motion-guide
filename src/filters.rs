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
            "format=rgb24,gblur=sigma=0.45,eq=contrast=1.09:brightness=-0.015:saturation=1.04,format=gbrp,split=3[base][b1][b2];\
             [b1]curves=all='0/0 0.30/0.03 0.68/0.66 1/1',gblur=sigma=5[bl1];\
             [b2]curves=all='0/0 0.45/0.01 0.85/0.62 1/1',gblur=sigma=20[bl2];\
             [base][bl1]blend=all_mode=screen:all_opacity=0.26[x];\
             [x][bl2]blend=all_mode=screen:all_opacity=0.18,vignette=PI/7,noise=alls=2:allf=t,unsharp=5:5:0.9,format=rgb24",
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
