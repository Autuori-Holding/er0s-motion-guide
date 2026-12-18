//! WebAssembly exports (wasm32 only).
#![allow(unused_imports)]

use crate::*;

#[cfg(target_arch = "wasm32")]
pub(crate) static FRAME_BUF: std::sync::OnceLock<std::sync::Mutex<Vec<u8>>> =
    std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_film_count() -> u32 {
    films::all().len() as u32
}

/// Render one frame with the CPU rasteriser into a reusable buffer.
/// Returns a pointer to RGB24 pixels (width*height*3 bytes), valid until the
/// next call. Returns null on an empty registry, zero size, or a bad frame.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_render_frame(film: u32, frame: u32, width: u32, height: u32) -> *mut u8 {
    let all = films::all();
    if all.is_empty() || width == 0 || height == 0 {
        return std::ptr::null_mut();
    }
    let film = &all[(film as usize) % all.len()].1;
    let fmt = render::Format {
        w: width as usize,
        h: height as usize,
    };
    let Ok((cam, faces)) = render::sample(film, frame, 0, false, &fmt, render::MAX_TRIANGLES)
    else {
        return std::ptr::null_mut();
    };
    let mut raster = render::Raster::new();
    raster.frame(&cam, &faces);
    let mut buf = FRAME_BUF
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap();
    *buf = raster.rgb;
    buf.as_mut_ptr()
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn er0s_frame_bytes() -> u32 {
    FRAME_BUF
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .map(|b| b.len() as u32)
        .unwrap_or(0)
}
