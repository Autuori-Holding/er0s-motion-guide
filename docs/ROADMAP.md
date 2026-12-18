# Roadmap di er0s-motion-guide

## Fatto il 16 dicembre 2026

- **Skinning GLB runtime.** `src/glb.rs` legge il contenitore GLB, gli accessor, i nodi e le skin, e disegna con linear blend skinning (`glb::draw`). Il fixture `fixtures/rigged-bar.glb` (3 ossa, 16 vertici, 28 triangoli) nasce da `tools/make_glb_fixture.py`; `rig-demo` piega la barra nella prima inquadratura. Tre test dedicati, 92 test totali.
- **Lip-sync.** `src/lipsync.rs` legge un WAV PCM 8/16 bit o float 32, mono o stereo, e restituisce una bocca per fotogramma: apertura dall'RMS con attacco rapido e rilascio lento, larghezza dallo zero crossing. `assets/lipsync-demo.wav` muove `Pose::mouth` nella seconda inquadratura di `rig-demo`: a 3,47 s la bocca è aperta, a 3,73 s è chiusa.
- **Interactive editor.** `er0s-motion-guide edit <film>` avvia un server locale (`src/editor.rs` piu `assets/editor.html`). La pagina elenca le inquadrature, ha il cursore del tempo, i tasti freccia, spazio per la riproduzione e un fotogramma vero per ogni momento (`/frame.png`). Su `spacetime-benchmark` un fotogramma a 270x480 con stile cosmic e `--ss 2` esce in 0,7 s.

## Fatto il 16 dicembre 2026, seconda consegna

- **Studio di montaggio multi traccia.** `src/edit.rs`, `src/editor.rs`, `assets/editor.html`: taglio entrata/uscita, riordino con frecce e trascinamento, divisione al cursore, duplicato, eliminazione, sottotitoli, tracce audio, timeline, salvataggio in `~/.cache/er0s-editor/<film>/edit.json` e render con `--edit`. Prova browser headless CDP desktop 1280x800 e mobile 390x844 senza errori HTTP o console; render `cafe-sketch --edit` 60 fotogrammi 320x180 con sottotitoli.
- **Adattatore BoneDry.** `src/bonedry.rs` cerca `bonedry` accanto all'eseguibile, poi nel PATH, poi con `npx -y bonedry-3d`; `bonedry <script.bd>` converte in GLB e stampa il riepilogo; `src/glb.rs` legge animazioni glTF e campiona step/linear/nlerp; `src/project_film.rs` disegna un GLB animato esterno per personaggio. Prova con BoneDry 0.2.0 vero su `assets/biped-walk.bd`: 18 nodi, 16 ossa, animazione `walk` 0,50 s, 3240 triangoli.
- **Regia a testo libero e voci sintetizzate.** `src/director.rs` converte un brief italiano o inglese in ProjectDocument v2 validato con `--direct`, `--project`, `--project-out`; `src/voice.rs` sintetizza voci deterministiche offline, WAV, SRT, profili di voce e bocche per personaggio. Prova: render diretto 180 fotogrammi 6,0 s con BoneDry, audio AAC 44100 mono, sottotitoli e griglia guardata a vista.
- **Look volumetrico e grade cinematografico.** `src/post.wgsl` aggiunge raggi di luce screen-space con occlusione dalla profondita', bloom con alone largo, nebbia di profondita', spalla filmica, split tone e vignetta; nuovi flag `--godrays` e `--flat`. Prova: volumetrico contro piatto SSIM 0,9521, default contro piatto 0,9784, confronto affiancato guardato a vista.
- **Distribuzione per chi non usa Rust.** `.github/workflows/release.yml` con permesso di scrittura solo sul job release, pacchetto con binario, Sculta, `assets/` e documenti, `install.sh` con verifica SHA-256, `docs/INSTALL.md`. Prova locale: pacchetto, smoke test `props-demo` 480x270 6 fotogrammi, render diretto 12 fotogrammi, installazione da archivio locale e `cafe-sketch` 6 fotogrammi.
- **Rapporto beta onesto.** `docs/BETA.md` elenca i sei problemi, le prove misurate, i cancelli eseguiti, i limiti noti e i punti aperti: utenti esterni non ancora verificati, approvazione beta non concessa.

## Fatto il 18 dicembre 2026, terza consegna

- **Materiali PBR da glTF/GLB.** `src/scene.rs` impacchetta roughness, metallic ed emissive in `Face::mat`; `src/render.rs` e `src/preview.wgsl`/`src/shadowmap.wgsl` usano Cook-Torrance GGX con ambiente emisferico e riflessione per i metalli; `src/glb.rs` e `src/gltf.rs` leggono `pbrMetallicRoughness`, `emissiveFactor` e `KHR_materials_emissive_strength`; i nodi GLB senza skin ora vengono disegnati. I film esistenti restano sul percorso legacy finche' non dichiarano un materiale PBR.
- **Nebbia volumetrica con scattering reale.** `--fog` esegue un raymarch di 24 passi verso la depth buffer con densita' esponenziale per altezza, fase Henyey-Greenstein verso il sole ed estinzione esponenziale, uguale su CPU (`Raster::volumetric_fog`) e GPU (`src/post.wgsl` con uniform camera dedicata); la depth attachment GPU ora usa `StoreOp::Store` cosi' il post pass la legge davvero.
- **Prove.** Test CPU 158 e default 162 verdi; fmt e clippy `-D warnings` puliti in entrambe le modalita'; render CPU e GPU di `cafe-sketch --fog 0.5` (320x180) e di `examples/cafe.json --gltf fixtures/triangle.gltf --fog 0.5` (270x480, 1 frame), fotogrammi guardati a vista. Restano aperti texture UV/baseColor/normal/AO, trasparenze, motion blur, DoF e volumi mesh.

## Fatto il 18 dicembre 2026, quarta consegna

- **IK di interazione e contatti.** `skeleton::solve_right_arm_ik` risolve il braccio destro con seed analitico e coordinate descent clamps; `project_film` la usa su `reach`/`drink` con `ActionRef.target` verso la tazza o la bocca prima di disegnare il personaggio, e le tazze seguono mano/labbra. Test: bersaglio raggiungibile < 0,03 m, bersaglio lontano al limite del braccio senza NaN, bocca del drink < 0,03 m; fotogrammi `cafe-sketch` a 10,5 s (braccio teso) e 12,5 s (tazza alla bocca) guardati.

## Pianificato

- Prova con utenti esterni non Rust e correzione degli attriti raccolti.
- Tag `v0.5.0`, workflow di release verde su Linux, macOS e Windows e prova del pacchetto pubblicato.
- Approvazione formale beta da parte di Ciro dopo la prova esterna.
- Materia volumetrica vera per il film Spacetime: alpha nel motore oppure render headless da Blender 5.3, il cui ponte MCP e gia installato e ha disegnato un primo fotogramma.
