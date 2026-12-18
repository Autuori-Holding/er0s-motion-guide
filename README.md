# er0s-motion-guide

Rust port of [cth9191/cpp-motion-guide](https://github.com/cth9191/cpp-motion-guide) (MIT).
Block a short film with boxes, tubes and balls, then export a silent 1920x1080 H.264 MP4 locally.

- **One GPU path** via `wgpu` (Vulkan, Metal, DX12) instead of separate Direct3D 11 and Metal backends.
- **CPU fallback**, a Rust port of `engine/cpu.cpp`, used automatically when no GPU is found.
- Same scene API, shading, shadows, and `shaded / clean / wire / depth / ids` passes.
- Only required runtime tool: `ffmpeg` with libx264 on PATH. Sculta and BoneDry are optional external binaries; character voices are synthesized offline in Rust.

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
cargo run --release -- spacetime-benchmark --size 360x640 --subtitles assets/spacetime-benchmark.srt --score  # beta benchmark film (docs/BENCHMARK.md)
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
cargo run --release -- --direct brief.txt --voices --out renders/direct.mp4  # free-text direction + voices
cargo run --release -- bonedry assets/biped-walk.bd --out renders/walk.glb   # .bd script to animated GLB
cargo run --release -- edit cafe-sketch --port 7787                   # multi-track editing studio
```

Production contracts land in the same direction: `src/project.rs` is the versioned Project IR v2 (project, characters, shots, actions, dialogue, render profile — validated, with the cafe sketch as data in `ProjectDocument::cafe_sketch()`), and `src/project_film.rs` renders it through the normal camera, environment, clip, CPU/GPU and encode paths. `cargo run --release -- --project examples/cafe.json --out cafe.mp4` is the quick route: describe characters by id/preset, import the real meshes with the `asset` field of a character or with the `--gltf` static set piece, use built-in scenes (`cafe`, `studio`, `exterior`, `empty`, `solid`), camera moves and existing action clips. `ActionRef.target` names a built-in prop (`marco_cup` or `luca_cup`): on `reach` and `drink` the right arm is solved with a deterministic two-bone IK toward the cup or mouth (`solve_right_arm_ik` in `src/skeleton.rs`), clamping to the closest finite pose when the target is out of reach, while the prop moves to the hand or lips. `src/assets.rs` plus `assets/registry.json` identify every external file by id, author, source, license, commercial-use decision, version, provenance and SHA-256; `--commercial` blocks renders and exports when a referenced asset has an unknown or denied commercial decision, and `scripts/openverse.py` (plus the offline parser in `src/provenance.rs`) searches Openverse images/audio with a commercial-safe licence filter while core rendering stays offline. The GLB fixtures live at `fixtures/triangle.gltf` and `fixtures/rigged-bar.glb`.

`src/glb.rs` reads a GLB/glTF container (accessors, nodes, skins and animation channels with step/linear/nlerp sampling) and draws both skinned and unskinned meshes through `glb::draw`; material factors from glTF `pbrMetallicRoughness` and `emissiveFactor` (plus `KHR_materials_emissive_strength`) become packed per-face PBR values (`pack_material` in `src/scene.rs`). `fixtures/rigged-bar.glb` is a 3-bone bar generated by `tools/make_glb_fixture.py`, `fixtures/rigged-bar-animated.glb` adds a clip, and `rig-demo` bends the bar in the first shot. `src/lipsync.rs` turns a WAV into one mouth shape per video frame (`Pose::mouth`), proven by `assets/lipsync-demo.wav` in the second shot of `rig-demo`.

`src/gltf.rs` parses static glTF 2.0 (`.gltf` JSON with data or external buffers and node transforms, and `.glb`) into triangles and material factors (`load_gltf_pbr`); in `src/project_film.rs` a character whose asset ends in `.gltf` is drawn as a 1.6 m static figure and keeps its metallic/roughness/emissive values. `examples/cafe.json` is a hand-written Project IR v2 document to render with `--project`, and `src/media.rs` (`MediaBackend`, `FfmpegMedia`) holds the tool checks, encoder plans, probe encodes and filter helpers used by `--check` and ffmpeg encoding.

## BoneDry animations
`assets/biped-walk.bd` is a sample script. `er0s-motion-guide bonedry <script.bd> [--out file.glb]` runs `bonedry eval --strict`, loads the GLB and prints nodes, bones, animations and triangles. `src/bonedry.rs` looks for `bonedry` next to the executable first, then on PATH, then tries `npx -y bonedry-3d`. In a project brief a character can point to an animated GLB with `asset marco: renders/walk.glb` or with an id from `assets/registry.json`; `src/project_film.rs` samples the named clip through `glb::draw_animated`.

## Free-text direction and voices
`--direct brief.txt` parses an Italian or English brief with `src/director.rs` into a validated ProjectDocument v2 (duration, characters, dialogue, scenes with optional `[3s]` durations, voice profiles, assets). `--project file.json` loads the IR directly, `--project-out file.json` writes the parsed project, and `--voices` synthesizes a deterministic offline WAV per character line in `src/voice.rs`, burns matching SRT captions and drives each speaker's mouth curve from the audio. For vertical Shorts from an agent, `--project examples/ai-cose-vere-30s.json --aspect 9:16 --score --voices --renderer cpu --out renders/short.mp4` is one command: voices, music and burned subtitles on the CPU. The flow-runner contract is in [`docs/FLOW-RUNNER-SHORTS.md`](docs/FLOW-RUNNER-SHORTS.md). `src/project_film.rs` builds a playable film with the cafe set, actions, cameras and external GLB assets. See `docs/INSTALL.md` for a complete brief example.

## Shorts a 5 blocchi da schermate intere
`er0s-motion-guide shorts <spec.json> --out film.mp4` (`src/shorts_gen.rs`) produce la struttura in 5 blocchi del riferimento soglia 9 (apertura, promessa con parola chiave, tre schede con elementi accesi uno alla volta, schermate INTERE mai tagliate con un solo riquadro evidenziato, chiusura con indirizzo, prova, prezzo e CTA). Accetta `--scale 0.25` per prove rapide e `--check` per il solo controllo statico; voce e musica sono sintetizzate e normalizzate a -16 LUFS, i sottotitoli sono frasi intere in ASS, e `<out>.qa.json` registra i 10 criteri automatici. Esempio pronto: `examples/shorts-er0s.json` con schermate mockup in `fixtures/screens/`; struttura e criteri in `docs/SHORTS-SOGLIA-9.md` e `docs/FLOW-RUNNER-SHORTS.md`. Sui render Project IR `--shorts-qa` esegue gli stessi controlli prima e dopo il render.

## Editing studio
`edit <film>` or `edit --project file.json` (`src/editor.rs` plus `assets/editor.html`) serves a local page with a live preview rendered by the same engine, shot cards with in/out trim, reorder buttons and drag and drop, split at cursor, duplicate, delete, subtitle and audio track editing, a timeline with playhead, frame stepping and playback. External Project IR files can be opened from the Project Browser (`/projects.json`, `/open.json` with workspace confinement) and their edits are saved beside the project in `.er0s-edits/<stem>/edit.json` with numbered snapshots under `versions/`; built-in films stay in `~/.cache/er0s-editor/<film>/`. Undo and redo are transactional on the server (`/undo`, `/redo`, buttons and Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y) with a 100-step history. Edits are validated on the server, hashed into the frame cache, and rendered with `er0s-motion-guide <film> --edit <file> --out film.mp4` or `--project file.json --edit ...`. The page adapts to desktop and mobile widths.

## PBR materials, volumetric look and cinematic grade
Faces carry a packed material (`MAT_LEGACY` keeps the old stylised shading; `pack_material(roughness, metallic, emissive)` enables the Cook-Torrance GGX metallic/roughness path) evaluated in `src/render.rs` on the CPU and in `src/preview.wgsl`/`src/shadowmap.wgsl` on the GPU, with a hemisphere ambient and a reflection approximation for metals. Geometry textures, UVs, normal maps and alpha are not read yet.

`--fog` now enables a real world-space volumetric height fog: a 24-step single-scattering raymarch from the camera to the depth buffer with Henyey-Greenstein phase toward the sun and exponential extinction, mirrored by `Raster::volumetric_fog` on the CPU and by `src/post.wgsl` on the GPU (the GPU depth attachment is stored so the post pass can read it). The same post pass keeps screen-space light shafts marched toward the sun, soft-knee bloom with a wide halo, an ACES-like shoulder, teal/orange split tone and a soft vignette. Flags: `--bloom`, `--bloom-threshold`, `--bloom-radius`, `--fog`, `--godrays 0..3`, `--dof <focus_m>`, `--dof-strength 0..1`, and `--flat` to switch off grade and shafts for a plain preview. `--dof` applies a depth-aware 16-tap golden-angle bokeh gather whose circle of confusion grows with distance from the focus plane on both CPU (`Raster::depth_of_field`) and GPU (`src/post.wgsl`), while the focus plane stays sharp.

## VRAM budgets
`--vram-gb N` selects a budget tier. Without it, the adapter kind decides (integrated GPUs get Tier C; anything else gets the prudent Tier B).
Tier A (>= 8 GB): 20M triangles per frame, shadow maps up to 4096, full-detail props. Tier B (6 GB): 8M triangles, shadow maps up to 2048, props decimated to 50% on rebuild. Tier C (< 6 GB): 2M triangles, planar shadows only, props decimated to 20%. With `--renderer auto`, a software adapter goes straight to the CPU rasteriser. Asset builds close the loop on the per-asset cap (budget/4) with extra `decimate(ratio=...)` passes until the counted triangles fit.

## AI reference pack
`--pack` renders the reference pass and writes one zip: `reference.mp4` (1280 wide at the shot aspect, even height; every shot opens with a light mosaic frame, 96 columns; the frames between are heavily blurred on purpose), `prompt.txt` (built only from facts the engine owns: cut times, lens, classified camera moves, and what each group does in frame: where, how big, when it enters or leaves, which way it moves), `scene-facts.json` (shots, cuts, camera move, in-frame spans and groups per shot) and `README.txt`. The reference keeps camera, cuts and blocking while withholding figure detail, so a video model fills in look and motion itself. `--pass ref` renders the same blurmove look without the zip. If the timeline is longer than 30 s, the pack README warns that some video tools cap reference clips there.

The export helpers are Rust ports of CozyClay's pure modules (`src/cozy.rs`): blurmove sizing, depth ramps (`--depth-curve linear|inverse|log|ratio`, `--depth-range near,far`), the normal pass (`--pass normal`), export name sanitizing and free-name writing, aspect presets (`--aspect`), keyframe pack names and README (`--shot-packs` writes `cozyclay-shot-<n>-<slug>.zip` with folder `<n>-<slug>`), the USDA camera (`--usd`), the AI reference scene facts, export framing coverage (`export_framing` in `--describe`), camera presets and startup defaults, and the camera-move vocabulary. The MCP server adds `export_usd` and `export_otio`. See `docs/COZYCLAY-REVERSE.md` for the REA and rust-anything evidence.

## Motion take (CozyClay motion3 port)
`--take <spec.json> [--rig x-bot-tpose|y-bot-tpose] [--placement x,y,z,yaw] [--out take.json]` compiles a CozyClay motion spec (`cozyclay.motion-spec.v1`, keyed channels) into a `cozyclay.take.v3` JSON: local quaternions per bone per frame (`rot`), hips position per frame (`hips`), `bones`, `rig`, `fps`, `frameCount` and `placement`. The X Bot and Y Bot rigs are bundled under `assets/motion3/`; `examples/motion-spec.json` is a 48-frame wave. The port covers keyed channels, PCHIP baking, FK/IK pose, feet, spine, head, wrists and fingers; skills, anchors, props, fits, objects, generators, flow/overlap, idle, auto rules, fixes and QA are not ported yet. MCP exposes the same as `compile_take`.

## Agent surface
`--describe <film>` prints scene facts as JSON: per-shot size, view, level, lens, distance, focus, subject fill, the normalized subject screen box, and QA flags (camera below ground, steep down angle, subject occluded, heavy frame, subject clipped at the frame edge, subject inside a portrait unsafe zone, long static shot over 5 seconds), all computed from the sampler. `--prompt <film>` prints the prompt text. `--compare <film>` prints a shot-by-shot diff of two films as JSON. `--burnin` (with `--shot`) burns film, shot, lens and frame number into the corner. `--score` synthesizes a deterministic chord-pad soundtrack and muxes it in. `--otio <path>` writes an OpenTimelineIO cut list (hand-written JSON, no library; per-clip camera, lens, range and blocking metadata). `--usd <path>` writes the selected shot's camera as an animated USDA `UsdGeomCamera` layer. `--stills` extracts first/last PNG stills plus per-shot `camera.json`; `--shot-packs` adds per-shot folders and zips (stills, camera, prompt, README); `--contact-sheet` tiles the shot first frames into one PNG; `--map <path>` writes a top-down SVG of camera paths. `--mcp` serves MCP over stdio and `--mcp-http <port>` serves the same registry over loopback HTTP with Bearer auth (`ER0S_MCP_HTTP_TOKEN`), resources (`er0s://film/<name>/facts`, docs) and JSONL call logging (`ER0S_MCP_LOG`); the stdio server has fifteen tools (`list_films`, `describe_film`, `describe_shot`, `render_prompt`, `compare_films`, `check`, `check_provenance`, `build_assets`, `render_film`, `ingest_video`, `reproduce`, `from_ir`, `export_usd`, `export_otio`, `compile_take`); the render tools spawn this binary, so CLI and MCP share one implementation and cannot drift. Write tools are off until `ER0S_MCP_ALLOW_WRITE=1`; every path stays inside the project root (absolute escapes, `..` and symlink escapes are refused) and child processes stop after `ER0S_MCP_TIMEOUT_S` (default 300 s). See [`docs/MCP-INTEGRATIONS.md`](docs/MCP-INTEGRATIONS.md) for MCPFS, Sculta, Blender and Unreal connections. `--check` also test-encodes one tiny clip per listed encoder and reports the failure reason when one cannot start.
## Styles and subtitles
`--style <name>` applies an ffmpeg grade (`--grade` alone means `warm`); filters are skipped with a note on the Vulkan encoder.

| style | look |
| --- | --- |
| `warm` | saturation e contrast leggeri, vignetta |
| `noir` | quasi monocromo, contrasto alto, vignetta forte |
| `pop` | saturazione spinta per contenuti social |
| `soft` | contrasto basso e gamma alzata |
| `poster` | posterizzazione ELBG a 8 colori, fisso con seed, look da taglio editoriale |
| `blueprint` | quasi monocromo invertito, linee chiare su fondo scuro, per schemi tecnici |

`--subtitles <file.srt>` burns SRT captions into the MP4 and chains with the style filter. The active style is recorded in the sidecar JSON and in pack prompts. `--lut <file.cube>` chains a 3D LUT after the style filter (see `assets/lut/warm.cube`).

## Ingest: video to template
`--ingest <video.mp4> [--as <name>] [--scene-threshold 0.05..0.95]` analyzes an example video and writes a reusable film template to `src/films/<name>.rs` (refuses to overwrite). Detection is deterministic and offline: ffprobe for size/fps/duration, frame-difference cuts on sampled frames (ffmpeg scene-score as fallback), dominant palette and luma from a mid-shot frame, and block-matched content shift for pan/tilt labels. The JSON report printed to stdout lists cuts, per-shot frames, palette, motion label and luminance, plus an `audio` object (present flag, mean and max volume in dB, silence intervals) measured with one ffmpeg volumedetect and silencedetect pass. The generated film encodes the detected shot lengths, palette and camera-move labels as starting points to tune: structure and timing transfer, look does not. The same analysis is exposed as the MCP `ingest_video` tool.

Ingest options, all usable together:

| Flag | Effect |
| --- | --- |
| `--dry-run` | Analyze and print the report without writing the template or the IR |
| `--storyboard` | Also write `storyboard.png` (mid frame of every shot) and `shots/shot_NNN.png` (first, middle, last frame of each shot) under `renders/ingest-<stem>/` |
| `--storyboard-dir <dir>` | Same outputs under a chosen directory |
| `--tiles-start <s> --tiles-end <s> [--tiles-every <s>]` | Dense grid `tiles.png` over one interval (default step 0.5 s, at most 64 frames) |
| `--video-md <path>` | Write an open VIDEO.md scaffold: metadata, audio measures, per-shot facts and image/video prompt slots to fill from the strips |

The MCP `ingest_video` tool takes the same choices as `dry_run`, `storyboard`, `storyboard_dir` and `video_md` arguments.

## 2.5D parallax from RGBA layers
`tools/parallax_render.py` turns an already split stack of aligned RGBA PNG layers plus a `scene.json` (size, fps, duration, camera preset, per-layer depth `z`) into one MP4 with a moving pinhole camera: `push_in`, `pull_out`, `pan_drift`, `figure8_loop`, `aerial_roll`, `dolly_zoom`. It needs only Python 3 with numpy and ffmpeg. With `--verify <reference.png>` it first recomposes the layers at rest, reports the comparison metrics against the reference, and refuses to render below `--min-psnr` (20 dB by default). Layers must be pre-aligned and wider than the frame (overscan), or moving the camera uncovers their edges. `tools/parallax_demo.py <dir>` generates a synthetic four-layer scene with its reference frame; see `examples/parallax/README.md`. Layer generation itself (for example Nano Banana native RGBA) is external to this tool.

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

## Docs, skills and CI
- `WORKFLOW.md` and `PROMPT.md`: shot-list workflow and a ready prompt for a coding assistant.
- Three agent skills live in `~/.agents/skills/`: `er0s-motion-guide` (authoring, render, export, CLI and API references), `er0s-motion-guide-ricreare` (reference analysis and frame comparison scripts) and `er0s-motion-guide-qa` (delivery QA checklist and checker script). See `docs/SKILLS.md` for commands and the live proof.
- `.github/workflows/ci.yml`: builds on Linux, macOS and Windows, runs `cargo test`, renders the starter on the CPU and checks the MP4.
- `.github/workflows/release.yml`: on a `v*` tag builds and smoke-tests packages for Linux, macOS arm64, macOS x86_64 (`macos-13`) and Windows, includes Sculta, `assets/` and licence docs, checksums them and publishes a GitHub release with `SHA256SUMS.txt`.
- `docs/INSTALL.md` and `install.sh`: installation without Rust from GitHub releases.
- `docs/BETA.md`: objective gates, evidence, known limits and the current beta approval status.

## Layout
- `src/preview.wgsl`: WGSL port of `preview.hlsl` (one instance per triangle, storage-buffer input).
- `src/gpu.rs`: wgpu 31 offscreen renderer (sky, shadow and surface draws in one pass, RGBA readback).
- `src/render.rs`: scene sampling plus the CPU rasteriser.
- `src/scene.rs`, `src/math.rs`, `src/film.rs`: scene API.
- `src/films/`: your films, auto-registered by `build.rs`.

## Status
**Candidate beta 0.5.0 (2026-12-16), beta not approved.** The Spacetime Art benchmark in `docs/BENCHMARK.md` remains the reference gate: a 76.8 s vertical video recreated frame-timed as `spacetime-benchmark`. The full state of the six fixes, the measured gates and the open items are in `docs/BETA.md`. External users have not yet been verified and formal approval belongs to the owner; until then this is a release candidate, not an approved beta.

Verified locally on this branch: `cargo fmt --check` clean, `cargo clippy --release --all-targets -- -D warnings` clean, `cargo test --release` 114 passed and 0 failed (including live BoneDry when installed), release build on GPU feature, CPU and GPU renders of the built-in films, real headless browser test of the editing studio on desktop and mobile, directed render with voices and BoneDry asset, and a local packaged release installed through `install.sh` with checksum verification. The existing CI additionally asserts sizes and frame counts with ffprobe, verifies the packaged `sculta` checksum, smoke-tests the packaged binaries, and compile-checks both feature sets for wasm32-unknown-unknown.

Unified main (18/12): `lavoro/unificazione` is merged on `main` behind the multi-track editing studio (split-main's `assets/studio.*` console is dropped). The CozyClay modules (`src/cozy.rs`, `src/motion3.rs`) are ported into `src/shots.rs`, `src/packs.rs`, `src/cli.rs` and `src/mcp.rs`; static glTF character and set-piece assets (`.gltf`, `fixtures/triangle.gltf`) come through `src/gltf.rs`, `src/media.rs` and `src/project_film.rs` from `lavoro/rust-puro`. PR #2 adds `docs/MCP-INTEGRATIONS.md` and `scripts/mount-mcpfs.sh`. Stabilisation P0 (18/12) closes the 10/10 assessment gaps: GLB actions now sample from the action start, Project IR validates shot/action overlaps, cameras, clips, environments and assets, `environment` selects `cafe`, `studio`, `exterior`, `empty` or `solid` instead of always drawing the cafe, `ActionRef.target` moves the named cup to the actor on `reach`/`drink`, GLB/glTF readers enforce size, accessor, node and triangle caps plus external-buffer path confinement, and MCP paths, write permissions and subprocess timeouts are sandboxed. `cargo test --offline --no-default-features` passes 153 tests, default features 156 tests, `cargo fmt --check` and `cargo clippy --all-targets --no-default-features -- -D warnings` are clean; CPU renders of `examples/cafe.json` with and without `--gltf`, `--pass normal`, `--pass depth` with `--depth-curve`/`--depth-range`, `--aspect`, `--pack`, `--take`, `--usd`, `--otio`, `--shot-packs` and the MCP tools were checked. The flow-runner 30 s example renders 900 frames at 1080x1920 with voices, score and burned subtitles on the CPU.

Release v0.5.0 (18/12): tag `v0.5.0` on `aeb5dd2`; the release workflow is green on Linux, macOS and Windows and the GitHub Release publishes `er0s-motion-guide-linux-x86_64.tar.gz`, `er0s-motion-guide-macos-arm64.tar.gz`, `er0s-motion-guide-windows-x86_64.zip` and `SHA256SUMS.txt`. `install.sh` installs the package into `~/.local/er0s-motion-guide` after checking the checksum; the released binary rendered `examples/ai-cose-vere-30s.json` at 1080x1920, 900 frames, 30,000 s, H.264 + AAC with burned subtitles in 13,9 s on CPU, locally and on soliso. Beta is still not approved (`docs/BETA.md`) and the CozyClay port license review is still open (`docs/COZYCLAY-REVERSE.md`).

Giro 2 parte 1 (18/12): glTF/GLB metallic/roughness/emissive factors flow into a packed per-face PBR material shaded with Cook-Torrance GGX on CPU and GPU, unskinned GLB nodes now draw too, and `--fog` is a world-space 24-step volumetric height-fog raymarch with single scattering and Henyey-Greenstein phase on both CPU and GPU (the GPU depth target is now stored for the post pass). `cargo test --offline --no-default-features` passes 158 tests and default features 162; `cargo fmt --check` and clippy with `-D warnings` are clean in both feature modes. Live proofs: CPU and GPU 320x180 render of `cafe-sketch --fog 0.5`, CPU and GPU 270x480 render of `examples/cafe.json --gltf fixtures/triangle.gltf --fog 0.5`; frames inspected. Still open for Gate 2: image textures/UVs, normal/AO maps, transparent materials, motion blur/DoF and mesh volumetric effects.
