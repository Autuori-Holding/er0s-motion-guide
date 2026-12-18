# er0s-motion-guide

Rust port of [cth9191/cpp-motion-guide](https://github.com/cth9191/cpp-motion-guide) (MIT).
Block a short film with boxes, tubes and balls, then export a silent 1920x1080 H.264 MP4 locally.

- **One GPU path** via `wgpu` (Vulkan, Metal, DX12) instead of separate Direct3D 11 and Metal backends.
- **CPU fallback**, a Rust port of `engine/cpu.cpp`, used automatically when no GPU is found.
- Same scene API, shading, shadows, and `shaded / clean / wire / depth / ids` passes.
- Only runtime tool: `ffmpeg` with libx264 on PATH.

```sh
cargo run --release -- --check                    # ffmpeg, NVENC and GPU adapter report
cargo run --release -- --new my-film              # scaffold src/films/my_film.rs
cargo run --release -- my-film --info
cargo run --release -- my-film                    # renderer auto: GPU, else CPU
cargo run --release -- my-film --encoder vulkan   # x264 (default) | nvenc | vulkan
cargo run --release -- my-film --backend vulkan   # wgpu backend: auto | vulkan | metal | dx12 | gl
cargo run --release -- my-film --vram-gb 6          # VRAM budget tier (default: adapter-aware, else 6 GB)
cargo run --release -- my-film --pack                # AI reference zip (reference.mp4 + prompt.txt + scene-facts.json)
cargo run --release -- my-film --describe            # scene facts as JSON, no render
cargo run --release -- my-film --mcp                 # MCP server over stdio for coding agents
cargo run --release -- my-film --style noir --subtitles caps.srt --audio music.mp3   # grade + burned captions
cargo run --release -- my-film --score --burnin --shot 2          # synth soundtrack + production burn-in
cargo run --release -- my-film --compare starter                  # shot-by-shot diff of two films as JSON
cargo run --release -- my-film --stills --shot-packs --contact-sheet   # stills, per-shot packs, contact sheet
cargo run --release -- my-film --map map.svg --describe           # top-down camera-path map plus facts JSON
cargo run --release -- example.mp4 --ingest --as plaza-template   # analyze a video into a reusable film template
cargo run --release -- --project examples/cafe.json --out cafe.mp4 # Project IR JSON: built-in characters, scene, moves, clips
cargo run --release -- --project examples/cafe.json --gltf static.gltf --out cafe.mp4 # same with a static glTF set piece
cargo run --release -- my-film --score --burnin --shot 2          # synth soundtrack + production burn-in
cargo run --release -- my-film --score                 # synthesized chord-pad soundtrack, muxed in
cargo run --release -- my-film --shot 2 --burnin       # production-reference burn-in (shot, lens, frame)
cargo run --release -- my-film --compare starter       # shot-by-shot diff of two films as JSON
cargo run --release -- my-film --stills --shot-packs --contact-sheet   # PNG stills, per-shot packs, contact sheet
cargo run --release -- my-film --map map.svg --describe    # top-down camera-path map plus facts JSON
cargo run --release -- my-film --renderer gpu     # fail if no GPU (auto | gpu | cpu)
cargo run --release -- my-film --shot 2 --out renders/take-02.mp4
cargo run --release -- my-film --start 0 --frames 24
cargo run --release -- my-film --pass wire        # clean | wire | depth | ids | normal
cargo run --release -- my-film --pass depth --depth-curve log --depth-range 0.1,40
cargo run --release -- my-film --aspect 9:16      # 16:9 | 2.39:1 | 9:16 | 1:1 | 4:3 | 12:7 | fal 480P
cargo run --release -- my-film --shot 1 --usd camera.usda   # animated UsdGeomCamera layer
cargo run --release -- --take examples/motion-spec.json --out take.json   # CozyClay motion spec -> take v3
cargo test
```

## --new
Copies the starter scene to `src/films/<name>.rs`. `build.rs` registers every file in `src/films/`
on the next build, so there is nothing else to edit. `my-film` becomes `my_film.rs`. Run it from the
folder containing `Cargo.toml`. It refuses names that already exist and Rust reserved words.
Each film file must expose `pub fn film() -> Film`.

## Encoders and Vulkan
Encoding is the usual bottleneck, so it is selectable:

| `--encoder` | ffmpeg codec | Notes |
| --- | --- | --- |
| `x264` (default) | `libx264` | `--x264-preset veryfast` (default), `--crf 18` (default) |
| `nvenc` (or `--nv`) | `h264_nvenc` | NVIDIA. `--nv-preset p1..p7` (p7), `--nv-cq 1..51` (18), `--nv-tune hq\|ll\|ull\|lossless` (hq) |
| `vulkan` | `h264_vulkan` | Vulkan video encode via `-init_hw_device vulkan` and `hwupload` (NV12). `--vk-qp 0..255` (20) |

The run stops early if your ffmpeg build does not list the chosen encoder. A listed encoder can still fail at
encode time if the GPU or driver lacks support; ffmpeg's error is printed.

Measured here (2 CPU cores, ffmpeg 8.0.1, 48 synthetic 1080p flat-shaded frames, crf 18, encode only):

| libx264 preset | time | speed |
| --- | --- | --- |
| medium (old default) | 1.62 s | 29.6 fps |
| fast | 1.08 s | 44.6 fps |
| veryfast (new default) | 0.66 s | 72.8 fps |
| ultrafast | 0.42 s | 114.7 fps |

RGBA input costs no more than RGB24 input to ffmpeg (about 0.67 s each for veryfast). Numbers are for the encoder only,
not for the Rust renderer.

Vulkan for rendering: `--backend auto|vulkan|metal|dx12|gl` picks the wgpu backend (`auto` = Vulkan, Metal, DX12).
`--check` lists which backends find an adapter. Needs Rust 1.87 or newer.

The JSON next to each MP4 records `renderer`, `adapter` and `export_seconds`.
Build without wgpu: `cargo build --release --no-default-features`.

## Props and environments with Sculta
[Sculta](https://github.com/wrong-nebula/sculta) (GPL-3.0, separate tool) builds 3D parts from a short script.
1. Write `assets/crate.sculta` (see `assets/flange.sculta`).
2. `cargo run --release -- --assets` runs `sculta eval --strict --out assets/crate.obj` for every script
   (uses the `sculta` binary bundled next to the executable first, then PATH, else `npx -y sculta-3d`).
   Renders also rebuild missing or stale outputs automatically.
3. In a film: `s.mesh(Frame::default(), "assets/crate.obj", v(x, y, z), v(1.0, 1.0, 1.0), 0x557282, rx(-PI / 2.0));`
4. `cargo run --release -- props-demo` shows an orbit around the sample flange.
If a prop lies on its side, change the rotation (`rx(-PI / 2.0)` for Z-up meshes, `Basis::default()` for Y-up).
A missing file draws a magenta box and prints the path. Only the `v` and `f` lines of OBJ files are read.

## Animating props
`src/anim.rs` adds `Prop`, a mesh plus its motion. Everything is computed from time, so frames still render in any order.

```rust
let scout = Prop::new("assets/crate.obj", 0xe75a27)
    .at(v(0.0, 0.5, 0.0))            // base position
    .scale(v(0.5, 0.5, 0.5))
    .fix(rx(-PI / 2.0))              // mesh orientation fix
    .spin(v(0.0, 1.2, 0.0))          // rad/s around x, y, z
    .bob(0.15, 0.5)                  // float: amplitude m, frequency Hz
    .track(Track::new(vec![
        Key::at(0.0, v(-3.0, 0.2, 0.0)).ease(Ease::Linear),
        Key::at(2.0, v( 3.0, 0.2, 0.0)).rot(v(0.0, PI, 0.0)),
    ]))
    .looped()                        // repeat; make last key = first for a seamless loop
    .heading();                      // face the direction of travel
s.prop(&scout, t.seconds);           // or t.time for time since the cut
```
Easing per key (applies to the move to the next key): `Linear`, `In`, `Out`, `InOut` (default), `Smooth`.
Keys can also carry `.rot(v(rx, ry, rz))` in radians and `.scale(v(..))`. Before the first key and after the
last key the pose is held. `props-demo` shows a hovering spinner and a looping patrol.

## Characters, skeleton and clips

Characters are reusable assets, independent of any single film. `src/character.rs` holds `CharacterSpec` (name, species, height, build, skin/hair/shirt/pants/shoe colours, hair style) with presets `marco`, `luca`, `sofia`, `nino` and the cat `micio`; specs validate and round-trip as JSON via `to_json`/`from_json`. `src/skeleton.rs` computes world joints (pelvis, spine, neck, head, shoulders, elbows, hands, hips, knees, feet) from joint angles for standing or sitting builds. `src/animation.rs` is the clip library — `Idle`, `Walk` and `Carry` (distance-driven, so previews and exports agree), `Wave`, `Talk`, `Point`, `SitTalk`, `Reach`, `Drink`, `AngryPoint`, `Laugh` — with smooth `transition` blends between clips. `src/face.rs` draws expressions (`Neutral`, `Happy`, `Angry`, `Surprised`, `Sad`, `Innocent`), blinking and mouth openness for speech. `draw` returns the skeleton, so props can follow the hands: the demo carrier's crate and the cafe sketch's cup are placed from the rig.

`cafe-sketch` is the first end-to-end short: 20 seconds, four shots, two seated characters at a cafe table. Marco orders, Luca reaches over and drinks from the wrong cup, Marco reacts angrily, and both finish laughing; the beat timeline and dialogue live in `src/films/cafe_sketch.rs` (`script()`).

```sh
cargo run --release -- cafe-sketch --score --subtitles dialoghi.srt   # 20s sketch with soundtrack
cargo run --release -- demo-reel                                      # plaza cast on the same engine
```

Production contracts land in the same direction: `src/project.rs` is the versioned Project IR v2 (project, characters, shots, actions, dialogue, render profile — validated, with the cafe sketch as data in `ProjectDocument::cafe_sketch()`), and `src/projectrender.rs` renders it through the normal camera, environment, clip, CPU/GPU and encode paths. `cargo run --release -- --project examples/cafe.json --out cafe.mp4` is the quick route: describe characters by id/preset, import the real meshes with the `asset` field of a character or with the `--gltf` static set piece, use built-in scenes (`cafe`, `studio`, `exterior`, `empty`, `solid`), camera moves and existing action clips. `src/assets.rs` plus `assets/registry.json` identify every external file by id, license, version, provenance and SHA-256. The first GLB fixture lives at `fixtures/triangle.gltf`.

Static character meshes are imported now: a glTF path in the `asset` field of a character renders as that model, and `--gltf` adds a static set piece. The route to a real rigged character is still planned: GLB skinning/BoneDry adapter, free-text story direction, recorded/synthesised voices with lip-sync audio, and an interactive studio editor.

## VRAM budgets
`--vram-gb N` selects a budget tier. Without it, the adapter kind decides (integrated GPUs get Tier C; anything else gets the prudent Tier B).
Tier A (>= 8 GB): 20M triangles per frame, shadow maps up to 4096, full-detail props. Tier B (6 GB): 8M triangles, shadow maps up to 2048, props decimated to 50% on rebuild. Tier C (< 6 GB): 2M triangles, planar shadows only, props decimated to 20%. With `--renderer auto`, a software adapter goes straight to the CPU rasteriser. Asset builds close the loop on the per-asset cap (budget/4) with extra `decimate(ratio=...)` passes until the counted triangles fit.

## AI reference pack
`--pack` renders the reference pass and writes one zip: `reference.mp4` (1280 wide at the shot aspect, even height; every shot opens with a light mosaic frame, 96 columns; the frames between are heavily blurred on purpose), `prompt.txt` (built only from facts the engine owns: cut times, lens, classified camera moves, and what each group does in frame: where, how big, when it enters or leaves, which way it moves), `scene-facts.json` (shots, cuts, camera move, in-frame spans and groups per shot) and `README.txt`. The reference keeps camera, cuts and blocking while withholding figure detail, so a video model fills in look and motion itself. `--pass ref` renders the same blurmove look without the zip. If the timeline is longer than 30 s, the pack README warns that some video tools cap reference clips there.

The export helpers are Rust ports of CozyClay's pure modules (`src/cozy.rs`): blurmove sizing, depth ramps (`--depth-curve linear|inverse|log|ratio`, `--depth-range near,far`), the normal pass (`--pass normal`), export name sanitizing and free-name writing, aspect presets (`--aspect`), keyframe pack names and README (`--shot-packs` writes `cozyclay-shot-<n>-<slug>.zip` with folder `<n>-<slug>`), the USDA camera (`--usd`), the AI reference scene facts, export framing coverage (`export_framing` in `--describe`), camera presets and startup defaults, and the camera-move vocabulary. The MCP server adds `export_usd` and `export_otio`. See `docs/COZYCLAY-REVERSE.md` for the REA and rust-anything evidence.

## Motion take (CozyClay motion3 port)
`--take <spec.json> [--rig x-bot-tpose|y-bot-tpose] [--placement x,y,z,yaw] [--out take.json]` compiles a CozyClay motion spec (`cozyclay.motion-spec.v1`, keyed channels) into a `cozyclay.take.v3` JSON: local quaternions per bone per frame (`rot`), hips position per frame (`hips`), `bones`, `rig`, `fps`, `frameCount` and `placement`. The X Bot and Y Bot rigs are bundled under `assets/motion3/`; `examples/motion-spec.json` is a 48-frame wave. The port covers keyed channels, PCHIP baking, FK/IK pose, feet, spine, head, wrists and fingers; skills, anchors, props, fits, objects, generators, flow/overlap, idle, auto rules, fixes and QA are not ported yet. MCP exposes the same as `compile_take`.

## Agent surface
`--describe <film>` prints scene facts as JSON: per-shot size, view, level, lens, distance, focus, subject fill and QA flags (camera below ground, steep down angle, subject occluded, heavy frame), all computed from the sampler. `--prompt <film>` prints the prompt text. `--compare <film>` prints a shot-by-shot diff of two films as JSON. `--burnin` (with `--shot`) burns film, shot, lens and frame number into the corner. `--score` synthesizes a deterministic chord-pad soundtrack and muxes it in. `--otio <path>` writes an OpenTimelineIO cut list (hand-written JSON, no library; per-clip camera, lens, range and blocking metadata). `--usd <path>` writes the selected shot's camera as an animated USDA `UsdGeomCamera` layer. `--stills` extracts first/last PNG stills plus per-shot `camera.json`; `--shot-packs` adds per-shot folders and zips (stills, camera, prompt, README); `--contact-sheet` tiles the shot first frames into one PNG; `--map <path>` writes a top-down SVG of camera paths. `--mcp` serves MCP over stdio with eleven tools (`list_films`, `describe_film`, `describe_shot`, `render_prompt`, `compare_films`, `check`, `build_assets`, `render_film`, `ingest_video`, `reproduce`, `from_ir`); the render tools spawn this binary, so CLI and MCP share one implementation and cannot drift. `--check` also test-encodes one tiny clip per listed encoder and reports the failure reason when one cannot start.

## Styles and subtitles
`--style <name>` applies an ffmpeg grade (`--grade` alone means `warm`); filters are skipped with a note on the Vulkan encoder.

| style | look |
| --- | --- |
| `warm` | saturation e contrast leggeri, vignetta |
| `noir` | quasi monocromo, contrasto alto, vignetta forte |
| `pop` | saturazione spinta per contenuti social |
| `soft` | contrasto basso e gamma alzata |

`--subtitles <file.srt>` burns SRT captions into the MP4 and chains with the style filter. The active style is recorded in the sidecar JSON and in pack prompts. `--lut <file.cube>` chains a 3D LUT after the style filter (see `assets/lut/warm.cube`).

## Ingest: video to template
`--ingest <video.mp4> [--as <name>] [--scene-threshold 0.05..0.95]` analyzes an example video and writes a reusable film template to `src/films/<name>.rs` (refuses to overwrite). Detection is deterministic and offline: ffprobe for size/fps/duration, frame-difference cuts on sampled frames (ffmpeg scene-score as fallback), dominant palette and luma from a mid-shot frame, and block-matched content shift for pan/tilt labels. The JSON report printed to stdout lists cuts, per-shot frames, palette, motion label and luminance. The generated film encodes the detected shot lengths, palette and camera-move labels as starting points to tune — structure and timing transfer, look does not. The same analysis is exposed as the MCP `ingest_video` tool.

## WebAssembly status
Both feature sets compile-check for `wasm32-unknown-unknown` (locally and in the dedicated CI `wasm` job): the CPU rasteriser core with `--no-default-features`, and the wgpu GPU path with default features. The CPU-only binary already executes standalone in a WASM engine (verified in Node: instantiate plus `main` returns cleanly with zero imports), and `er0s_render_frame` renders real film frames to a caller buffer (see `examples/wasm-render.mjs`); OBJ props degrade to magenta placeholders without a filesystem. The GPU build needs wasm-bindgen-generated JS glue before it can instantiate in a browser, and a library target plus canvas loop remains future work for a browser viewer. We deliberately do not build on `unrust` (unmaintained since 2018, nightly-era APIs) or on `webglue` 0.1 (a thin WebGL2 wrapper we do not need while wgpu already covers WebGPU/WebGL2). The framework-free Rust/WASM direction itself follows the analysis in community write-ups: our Rust core is the renderer, so a future viewer needs no JavaScript framework layer.

## GPU performance notes
- One non-instanced draw per pass (3 vertices per triangle) instead of one instance per triangle.
- Storage buffers and bind groups are reused and only grow when a scene gets bigger.
- Three staging buffers: frame N renders while frame N-1 is read back, and a sampler thread builds frame N+1.
- RGBA readback goes straight to ffmpeg, with no per-pixel conversion on the CPU.
- With `--renderer gpu` the encoder is usually the bottleneck now: try `--nv` (NVIDIA) for faster encodes.
- Scenes are uploaded in chunks, each within the GPU's storage-buffer limit, so one big buffer no longer caps the scene. The per-frame limit is `MAX_TRIANGLES` in `src/render.rs` (20 million, was 4 million in the original); RAM is the real limit (about 80 bytes per triangle per queued frame).

## Reels, Stories and Shorts
Presets set the size and frame rate in one flag (the film is re-timed from its own fps; scenes are written in seconds so they do not change):

| `--preset` | Size | fps |
| --- | --- | --- |
| `reel`, `story`, `short` | 1080x1920 (9:16) | 30 |
| `square` | 1080x1080 | 30 |
| `wide` (default without preset) | 1920x1080 | film fps |
| `all` | renders reel, square and wide, one file each | |

Other flags: `--scale 0.5` (fast drafts, 540x960), `--size 720x1280`, `--fps 60`, `--safe-zones` (tints the top bar, bottom caption area
and right-hand button rail on vertical frames), `--audio track.mp3` (AAC, padded or cut to the video length), `--social`
(caps the bitrate at 20 Mbps for x264 and nvenc). Every MP4 gets `+faststart` so playback starts immediately.
Output goes to `renders/<film>/<film>-<preset>.mp4`. A vertical film longer than 3 minutes prints a note about the YouTube Shorts limit.
Lens: `s.camera(.., mm)` is defined on the long side of the frame, so landscape output is identical to the original and a vertical frame
keeps the same vertical field of view. The JSON next to the MP4 records preset and size.

```sh
cargo run --release -- my-film --preset reel --scale 0.5 --encoder x264 --x264-preset ultrafast   # fast draft
cargo run --release -- my-film --preset reel --safe-zones --out renders/check.mp4                 # framing check
cargo run --release -- my-film --preset all --audio music.mp3 --social                            # all three formats
```

## Shadows
`--shadows plane` (default) projects casters onto the ground, as in the original. `--shadows map` (GPU only) renders a
depth map from the sun and filters it with 3x3 PCF, so columns, walls and props shade each other and the ground.
`--shadow-res 256..8192` (default 2048). Ground, FX and backdrop groups do not cast. The CPU renderer always uses planar shadows.

## Paths
`Track::new(keys).spline().closed()` smooths a path through the keys (Catmull-Rom). `.closed()` wraps the last key onto the
first, so a looped patrol has no corner at the seam. The spline follows key times and ignores per-key easing.

## Docs and CI
- `WORKFLOW.md` and `PROMPT.md`: shot-list workflow and a ready prompt for a coding assistant.
- `.github/workflows/ci.yml`: builds on Linux, macOS and Windows, runs `cargo test`, renders the starter on the CPU and checks the MP4.
  Push the repo to GitHub to get a real compile check.

## Layout
- `src/preview.wgsl`: WGSL port of `preview.hlsl` (one instance per triangle, storage-buffer input).
- `src/gpu.rs`: wgpu 31 offscreen renderer (sky, shadow and surface draws in one pass, RGBA readback).
- `src/render.rs`: scene sampling plus the CPU rasteriser.
- `src/scene.rs`, `src/math.rs`, `src/film.rs`: scene API.
- `src/films/`: your films, auto-registered by `build.rs`.

## Status
Verified locally and in CI: unit tests in debug and release (72 CPU / 75 GPU), end-to-end matrices of 88, 19 and 16 cases (123 total) covering passes, presets, encoders, audio, pack, OTIO, stills, shot packs, contact sheet, map, score, burn-in, compare and MCP, CPU/GPU parity above 46 dB PSNR on every pass, deterministic frame hashes on repeated renders, and `--shadows map` on a Vulkan adapter. CI additionally asserts sizes and frame counts with ffprobe, verifies the packaged `sculta` checksum, smoke-tests the packaged binaries, and compile-checks both feature sets for wasm32-unknown-unknown.
