# Roadmap di er0s-motion-guide

## Fatto il 16 dicembre 2026

- **Skinning GLB runtime.** `src/glb.rs` legge il contenitore GLB, gli accessor, i nodi e le skin, e disegna con linear blend skinning (`glb::draw`). Il fixture `fixtures/rigged-bar.glb` (3 ossa, 16 vertici, 28 triangoli) nasce da `tools/make_glb_fixture.py`; `rig-demo` piega la barra nella prima inquadratura. Tre test dedicati, 92 test totali.
- **Lip-sync.** `src/lipsync.rs` legge un WAV PCM 8/16 bit o float 32, mono o stereo, e restituisce una bocca per fotogramma: apertura dall'RMS con attacco rapido e rilascio lento, larghezza dallo zero crossing. `assets/lipsync-demo.wav` muove `Pose::mouth` nella seconda inquadratura di `rig-demo`: a 3,47 s la bocca è aperta, a 3,73 s è chiusa.
- **Interactive editor.** `er0s-motion-guide edit <film>` avvia un server locale (`src/editor.rs` piu `assets/editor.html`). La pagina elenca le inquadrature, ha il cursore del tempo, i tasti freccia, spazio per la riproduzione e un fotogramma vero per ogni momento (`/frame.png`). Su `spacetime-benchmark` un fotogramma a 270x480 con stile cosmic e `--ss 2` esce in 0,7 s.

## Pianificato

- Adattatore BoneDry per le animazioni.
- Direzione a testo libero.
- Voci registrate o sintetizzate, non solo il WAV di prova.
- Montaggio multi traccia dentro l'editor (oggi si guarda e si salta, non si modifica).
- Materia volumetrica per il film Spacetime: alpha nel motore oppure render headless da Blender 5.3, il cui ponte MCP e gia installato e ha disegnato un primo fotogramma.
