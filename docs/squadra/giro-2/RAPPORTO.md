# Giro 2 report

Outcome: the three orders were executed and verified, but not by free workers.
When the giro launched, another giro (`giro-porting-1`, PID 2955455) held the
single TeamSwarm slot; its compile step was running remotely on soliso for
about 30 minutes at check time. It was not killed.

The coordinator therefore applied the orders verbatim in the main worktree:

- `burnin`: removed the duplicated `--burnin` drawtext block in `src/main.rs`
  (now exactly one block; verified in source and in a rendered frame).
- `project-ir`: created `src/project.rs` (Project IR v2) from the order code.
- `assets`: created `src/assets.rs` (SHA-256 + asset registry) from the order
  code; `assets/registry.json` entries verify against `fixtures/triangle.gltf`.

Verification by the coordinator: tests 72 CPU / 75 GPU, clippy clean in both
feature modes, fmt clean, cafe-sketch CI smoke (480x270, 30 fps, 30 frames),
burn-in frame inspected, matrices 88 + 19 + 16 passing.

When the TeamSwarm slot frees up, relaunching this giro should skip the
already-applied orders.
