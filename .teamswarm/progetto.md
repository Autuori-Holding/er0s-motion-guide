# er0s-motion-guide

Rust CLI (edition 2024): local 3D blocking previs rendered to MP4.
Optional wgpu 31 (`gpu` feature), pollster, serde_json. No other dependencies: never add one.

Rules for every worker:

- Touch only the files named in your order. No other edits, no renames, no deletions.
- You have no terminal and no network: write exactly the ordered code, nothing else.
- The coordinator reruns cargo gates (tests in both feature modes, clippy, fmt) after the giro.
- Style: compact rustfmt code, short English comments, no `unwrap()` in production paths.
- Std-only code unless the order says otherwise.
- Key APIs: `crate::math::{V, v, Basis, Frame, PI, smooth}`, `crate::scene::{Scene, Face}`,
  `crate::render::{Format, MAX_TRIANGLES, Budget, GpuKind, sample}`.
- `sample(film, frame, layer, clean, fmt, max_triangles)` returns `(Cam, Vec<Face>)`;
  `Face` has pub fields `a, b, c, col, group`.
