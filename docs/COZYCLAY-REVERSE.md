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
| `render-passes.js` | `depth_grey`, `depth_grey_byte`, `grey_distance`, `remap_depth_frame` | `--pass depth --depth-curve linear\|inverse\|log\|ratio --depth-range near,far` | `depth_ramps_round_trip`, `remap_depth_frame_keeps_near_white_and_far_black` |
| `export-workspace.js` | `sanitize_export_name`, `collision_name` | pure helpers | `export_names_are_sanitized_and_collide` |
| `stage-startup-defaults.js`, `export-frame-size.js` | `SHOT_ASPECT_PRESETS`, `aspect_preset`, `export_output`, `export_frame_sizes` | `--aspect 16:9\|2.39:1\|9:16\|1:1\|4:3\|12:7\|fal 480P` | `aspect_presets_match_cozyclay` |
| `keyframe-pack.js` | `keyframe_pack_name`, `keyframe_pack_folder`, `keyframe_pack_readme` | `--shot-packs` writes `cozyclay-shot-<n>-<slug>.zip` with folder `<n>-<slug>` | `keyframe_pack_names_and_readme` |
| `usd-camera.js` | `usd_number`, `orient_quaternion`, `serialize_usd_camera` | `--shot N --usd camera.usda` | `usd_camera_matches_snapshot_shape` |
| `ai-reference-scene.js`, `camera-hold-body.js` (`screenBox`) | `screen_box`, `shot_scene`, `shot_scene_text` | `in_frame` in `--describe` / `scene-facts.json`, sentences in `prompt.txt` | `screen_box_and_scene_facts` |
| `ai-reference-prompt.js`, `ai-reference-pack.js` | `build_ai_reference_prompt`, `PromptShot` | `--prompt`, `--pack` | `prompt_has_roles_cuts_and_in_frame_text` |
| `camera-move.js`, `shot.js` (`deriveShot`) | `derive_shot`, `classify_move`, `move_sequence_phrase` | `camera`, `camera_move`, `camera_label` in facts and prompt | `camera_move_vocabulary` |
| `otio.js` | OTIO schema fields (`effects`, `markers`, `metadata`) | `--otio` | `starter_facts_prompt_and_otio_are_consistent` |

## Not ported (browser-only or studio state)

- `offscreen-export.js`, `export-workspace.js` IndexedDB/File System Access
  parts, `scenes.js` storage keys and `stage-startup-defaults.js` DOM layout.
- `studio-export-framing.js` depends on the motion3 take rig and the Studio
  command state; the Rust engine has no motion3 take yet.
- `tool-handlers.mjs` is the live Studio MCP surface; the Rust CLI keeps its
  own 11-tool MCP server.
- `render-passes.js` normal pass and glass/veil material override are tied to
  three.js materials; the depth ramp is ported.

## Verification

- `cargo test --offline --no-default-features`: 82 passed.
- `cargo test --offline` (GPU feature): 85 passed.
- `cargo clippy --offline --all-targets --no-default-features -- -D warnings`:
  clean.
- `cargo clippy --offline --all-targets -- -D warnings`: clean.
- Live checks: `--prompt`, `--describe`, `--usd`, `--pass depth
  --depth-curve log`, `--pack` (zip with 4 files), `--shot-packs` (zip
  `cozyclay-shot-1-wide.zip` with folder `1-wide`), `--aspect 9:16`.
