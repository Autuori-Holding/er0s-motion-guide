//! Renderer backends: CPU workers and wgpu adapters.
#![allow(unused_imports)]

use crate::*;

pub(crate) enum Backend {
    Cpu(Vec<render::Raster>),
    #[cfg(feature = "gpu")]
    Gpu(Box<gpu::Gpu>),
}

pub(crate) fn cpu_backend(count: u32) -> (Backend, String) {
    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
        .min(count as usize);
    (
        Backend::Cpu((0..workers).map(|_| render::Raster::new()).collect()),
        format!("CPU (Rust software rasteriser, {workers} workers)"),
    )
}

#[cfg(feature = "gpu")]
pub(crate) fn gpu_backend(
    backend: &str,
    shadow_map: bool,
    shadow_res: u32,
    w: usize,
    h: usize,
) -> Result<(Backend, String), String> {
    let backends = gpu::parse_backend(backend)?;
    // wgpu reports some device errors by panicking; turn them into a normal Err.
    let r = std::panic::catch_unwind(|| gpu::Gpu::new(backends, shadow_map, shadow_res, w, h));
    match r {
        Ok(Ok(g)) => {
            let name = g.adapter_name.clone();
            Ok((Backend::Gpu(Box::new(g)), name))
        }
        Ok(Err(e)) => Err(e),
        Err(_) => Err("wgpu initialisation panicked".into()),
    }
}

#[cfg(not(feature = "gpu"))]
pub(crate) fn gpu_backend(
    _backend: &str,
    _shadow_map: bool,
    _shadow_res: u32,
    _w: usize,
    _h: usize,
) -> Result<(Backend, String), String> {
    Err("built without the `gpu` feature".into())
}

#[cfg(feature = "gpu")]
pub(crate) fn probe_backends() -> Vec<(&'static str, String)> {
    ["vulkan", "metal", "dx12", "gl"]
        .iter()
        .map(|b| {
            let r = std::panic::catch_unwind(|| gpu::parse_backend(b).and_then(gpu::probe));
            let text = match r {
                Ok(Ok(n)) => n,
                Ok(Err(e)) => format!("unavailable ({e})"),
                Err(_) => "unavailable (initialisation panicked)".to_string(),
            };
            (*b, text)
        })
        .collect()
}

#[cfg(not(feature = "gpu"))]
pub(crate) fn probe_backends() -> Vec<(&'static str, String)> {
    Vec::new()
}

#[cfg(feature = "gpu")]
pub(crate) fn probe_adapter_kind(backend: &str, skip: bool) -> Option<render::GpuKind> {
    if skip {
        return None;
    }
    // Same catch_unwind as gpu_backend: probing must never panic the CLI.
    let r = std::panic::catch_unwind(|| gpu::parse_backend(backend).and_then(gpu::probe_adapter));
    match r {
        Ok(Ok(p)) => Some(p.kind),
        _ => None,
    }
}

#[cfg(not(feature = "gpu"))]
pub(crate) fn probe_adapter_kind(_backend: &str, _skip: bool) -> Option<render::GpuKind> {
    None
}
