# CozyClay reverse and Rust port

Source studied: `https://github.com/HaD0Yun/CozyClay` at commit
`ea8f5ff4eda043c8a7aeda7dee7b4ef34a6537de` (v3.3.10, AGPL-3.0-or-later),
cloned shallow into `/tmp/opencode/CozyClay`.

## Evidence

- **REA `inspect_artifact`** on the repository directory: evidence
  `ev_365fde5e799c9a6a40ba671d4851d43cddaa3bc77548bc22439710fc14bb7e8f`
  (2857 nodes, 2702 files, 165 directories, 0 integrity contradictions).
- **REA `analyze_javascript_application`** on the 15 export modules
  (`ai-reference-*`, `blurmove-ref`, `export-frame-size`, `export-workspace`,
  `keyframe-pack`, `offscreen-export`, `otio`, `render-passes`, `scenes`,
  `stage-startup-defaults`, `studio-export-framing`, `usd-camera`): evidence
  `ev_aa959e6863a47535e09f05f31e09a3d9300ebd16597c456ebb37ab57045d196b`
  (2315 observations, static graph; 2414 files outside the selected scope).
- **rust-anything `analyze --whole-app`** on the same clone: 4 packages, 1141
  source files, 159506 lines, 490 units (340 ready, 24 caution, 8 blocked,
  118 keep), `start_here` starts with `src/blurmove-ref.js`. The plan JSON was
  written to `/tmp/opencode/ra-analyze.json` during the run.

## Ported into Rust (`src/cozy.rs`)

| CozyClay module | Rust port | CLI / output | Test |
| --- | --- | --- | --- |
| `blurmove-ref.js` | `blurmove_ref_size`, `grid_rows`, constants | `--pack` renders 1280 wide even height | `blurmove_ref_size_is_1280_wide_even_height` |
| `render-passes.js` | `depth_grey`, `depth_grey_byte`, `grey_distance`, `remap_depth_frame`, normal pass (CPU layer 4 + WGSL) | `--pass depth --depth-curve linear\|inverse\|log\|ratio --depth-range near,far`, `--pass normal` | `depth_ramps_round_trip`, `remap_depth_frame_keeps_near_white_and_far_black`, `normal_pass_writes_encoded_normals_on_black` |
| `export-workspace.js` | `sanitize_export_name`, `collision_name`, `free_export_name`, `write_export_file` | pure helpers | `export_names_are_sanitized_and_collide`, `workspace_names_and_frame_ranges` |
| `offscreen-export.js` | `normalize_frame_range` | frame range helper | `workspace_names_and_frame_ranges` |
| `stage-startup-defaults.js`, `export-frame-size.js` | `SHOT_ASPECT_PRESETS`, `aspect_preset`, `export_output`, `export_frame_sizes`, `CAMERA_PRESETS`, `camera_preset`, `editor_frame_for_subject`, `DEFAULT_CAMERA_POSITION`, `CAST_COLOURS`, `default_character_colour`, `default_character_tint`, `GIZMO_HOTKEYS` | `--aspect 16:9\|2.39:1\|9:16\|1:1\|4:3\|12:7\|fal 480P` | `aspect_presets_match_cozyclay`, `startup_defaults_and_sensor_tables` |
| `scenes.js` | `TIMELINE_FRAME_FPS`, `SCENES_VERSION`, storage keys, character model ids, `POSTURES` | constants | `startup_defaults_and_sensor_tables` |
| `shot.js` | `SENSOR_FORMATS`, `sensor_format`, `shot_aspect_ratio`, `used_sensor_height_mm`, `fov_to_focal_mm`, `focal_mm_to_fov`, `nearest_prime`, `slate_line` | lens vocabulary | `startup_defaults_and_sensor_tables` |
| `keyframe-pack.js` | `keyframe_pack_name`, `keyframe_pack_folder`, `keyframe_pack_readme` | `--shot-packs` writes `cozyclay-shot-<n>-<slug>.zip` with folder `<n>-<slug>` | `keyframe_pack_names_and_readme` |
| `usd-camera.js` | `usd_number`, `orient_quaternion`, `serialize_usd_camera` | `--shot N --usd camera.usda`, MCP `export_usd` | `usd_camera_matches_snapshot_shape` |
| `ai-reference-scene.js`, `camera-hold-body.js` (`screenBox`) | `screen_box`, `shot_scene`, `shot_scene_text` | `in_frame` in `--describe` / `scene-facts.json`, sentences in `prompt.txt` | `screen_box_and_scene_facts` |
| `ai-reference-prompt.js`, `ai-reference-pack.js` | `build_ai_reference_prompt`, `PromptShot` | `--prompt`, `--pack` | `prompt_has_roles_cuts_and_in_frame_text` |
| `camera-move.js`, `shot.js` (`deriveShot`) | `derive_shot`, `classify_move`, `move_sequence_phrase` | `camera`, `camera_move`, `camera_label` in facts and prompt | `camera_move_vocabulary` |
| `studio-export-framing.js` | `export_sample_frames`, `sample_spans`, `landing`, `export_framing` | `export_framing` in `--describe` / `scene-facts.json` | `export_framing_samples_and_spans` |
| `otio.js` | OTIO schema fields (`effects`, `markers`, `metadata`) | `--otio`, MCP `export_otio` | `starter_facts_prompt_and_otio_are_consistent` |
| `tool-handlers.mjs` | MCP tools `export_usd`, `export_otio`, `compile_take`, `render_film` pack/aspect/depth options | `--mcp` | `mcp_dispatch_covers_core_methods` |
| `motion3/compiler/{math,skeleton,channels,pose,limbs}.js`, `motion3/take.js`, `motion3/rigs/*.json` | `src/motion3.rs`: spec parse, PCHIP channel bake, FK/IK pose, feet, spine, head, wrists, fingers, `bakeTake` | `--take spec.json --rig x-bot-tpose --placement x,y,z,yaw --out take.json`, MCP `compile_take` | `compile_take_writes_v3_arrays`, `example_spec_compiles` |

## Not ported (browser-only or studio state)

- `export-workspace.js` IndexedDB/File System Access picker and the
  `offscreen-export.js` WebCodecs encoder loop: the CLI writes files and pipes
  frames to ffmpeg instead.
- `scenes.js` document migration and `stage-startup-defaults.js` DOM layout /
  localStorage loading: the Rust engine has no Studio document store.
- `studio-export-framing.js` motion3 take joints: the Rust port measures the
  lead group's world points across the export camera instead of a v3 take.
- `render-passes.js` glass/veil material override: the Rust engine has no
  transparent materials.
- `tool-handlers.mjs` live Studio actions (`run_action` and the live hub): the
  Rust MCP server keeps its own 14 tools.
- `motion3` beyond keyed channels: skills (`use`), anchors, props, fits,
  objects, walk generators, flow/overlap, idle, auto rules, fixes and QA are
  not ported; `arm_hang` uses the full hang without the thigh-clearance
  reduction (body fit JSON not ported).

## Verification

- `cargo test --offline --no-default-features`: 92 passed.
- `cargo test --offline` (GPU feature): 95 passed.
- `cargo clippy --offline --all-targets --no-default-features -- -D warnings`:
  clean.
- `cargo clippy --offline --all-targets -- -D warnings`: clean.
- Live checks: `--prompt`, `--describe` (with `in_frame` and
  `export_framing`), `--usd`, `--otio`, `--pass depth --depth-curve log`,
  `--pass normal`, `--pack` (zip with 4 files), `--shot-packs` (zip
  `cozyclay-shot-1-wide.zip` with folder `1-wide`), `--aspect 9:16`,
  `--take examples/motion-spec.json`.
- Reference comparison: the same spec compiled with CozyClay's own
  `compileMotion` + `bakeTake` in Node matches the Rust take to 7e-15 on
  `rot` and 0 on `hips` (simple pose, and a spec with spine/head/feet/IK
  arm/wrists/fingers with `arm_hang: 0`). With `arm_hang: 1` the LeftForeArm
  differs by 0.053 quaternion component because the thigh-clearance body fit
  is not ported.
