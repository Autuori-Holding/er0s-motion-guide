# Five-step workflow

1. **Brief.** One paragraph: who is on screen, where, what changes. Name the lens feel (wide, normal, tele).
2. **Shot list.** Number the shots with length in whole frames at 24 fps, camera position and target in metres (Y up), and the cut reason.
3. **Block it.** `cargo run --release -- --new my-film`, then edit `src/films/my_film.rs`. Boxes, tubes and balls for people and set; props from Sculta via `assets/` and `s.prop(..)`.
4. **Preview.** For Reels, Stories or Shorts use `--preset reel --scale 0.5` for drafts and `--safe-zones` to check what the app UI will cover. `--info` for the cut list, `--shot N` to check one shot, `--pass wire|depth|ids` for structure passes, `--shadows map` for sun shadows on the GPU.
5. **Hand off.** Give the MP4 and the depth or wire pass to your AI video model as motion and framing reference. The MP4 has no sound and no final look. For a ready-to-upload reference bundle, export with `--pack` instead and hand over the zip contents (`reference.mp4`, `prompt.txt`, `scene-facts.json`).

Rules that keep it correct:
- Compute every pose from `t.seconds`, `t.time` or `t.u`. Never keep state between frames: frames render in parallel and in any order.
- Cut on whole frames. Keep camera and target apart and avoid looking straight up or down.
- Keep `s.empty` checks: the `clean` pass skips subjects, so put them after `if s.empty { return; }`.
