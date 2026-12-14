---
modello: auto
file:
  - src/main.rs
---
GOAL: Remove the duplicated --burnin drawtext block so the filter is added once.

1. In `src/main.rs`, find the SECOND of the two identical consecutive blocks that start with `    if burnin {` and build the drawtext filter (it follows the first identical block, right before `    if !vf_parts.is_empty() && codec != "h264_vulkan" {`).
2. Delete exactly that second block, all 16 lines, nothing else:

    if burnin {
        let n = shot.unwrap_or(1);
        if let Ok(facts) = shot_facts(film, &fmt) {
            if let Some(f) = facts.get((n - 1) as usize) {
                let focal = f.focal_mm.round() as i64;
                let static_part = format!("{name} · Shot {n} · {focal}mm · frame ");
                let esc = static_part
                    .replace('\\', "\\\\")
                    .replace(':', "\\:")
                    .replace('\'', "\\'");
                vf_parts.push(format!(
                    "drawtext=text='{esc}%{{frame_num}}':x=24:y=h-64:fontsize=28:fontcolor=white:box=1:boxcolor=black@0.45"
                ));
            }
        }
    }

3. Do nothing else. Do not touch the first block.

CHECK:
- `src/main.rs` contains exactly one `if burnin {` block that pushes drawtext
- the only change is the deletion of the duplicated block
