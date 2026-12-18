# Rapporto beta er0s-motion-guide, 16 dicembre 2026

Verdetto: **beta non approvata**. Questa e' la candidata 0.5.0 sul ramo `lavoro/valutazione-fix`. I problemi tecnici 1-4 sono implementati e provati con render e browser veri. Il problema 5 (utenti esterni) resta aperto perche' nessuna persona esterna ha ancora provato il pacchetto. Il problema 6 (approvazione formale) non e' concesso: serve la firma di Ciro dopo la prova esterna.

## I sei problemi della valutazione

| Problema | Cosa e' stato fatto | Prova | Stato |
|---|---|---|---|
| 1. Studio di montaggio multi traccia | `src/edit.rs` (EditList, validazione, SRT, mix audio), `src/editor.rs` piu' `assets/editor.html`: taglio entrata/uscita, riordino con frecce e trascinamento, divisione al cursore, duplicato, eliminazione, sottotitoli, tracce audio, timeline, salvataggio persistente e cache per hash del montaggio. `--edit <file>` renderizza il montaggio. | Test browser headless CDP su `edit cafe-sketch --port 7791 --size 480x270`, desktop 1280x800 e mobile 390x844: aggiunta sottotitolo, spostamento inquadratura, rinomina, passi avanti/indietro, play, divisione al cursore, duplicato, eliminazione, click su blocco timeline; zero errori HTTP e zero errori console; nessun overflow orizzontale su mobile. Render `cafe-sketch --edit ... --frames 60 --size 320x180`: h264 320x180, 60 fotogrammi, sottotitoli bruciati. POST non valido rifiutato con 400 (`shot 'x' uses unknown source 9`). | Risolto |
| 2. BoneDry, regia da testo libero, voci sintetizzate | `src/bonedry.rs` (`bonedry` accanto all'eseguibile, poi PATH, poi `npx -y bonedry-3d`; comando `bonedry <script.bd> [--out]`), `src/glb.rs` legge animazioni glTF e campiona step/linear/nlerp, `src/director.rs` (brief italiano e inglese), `src/project_film.rs`, `src/voice.rs` (voci formative deterministiche offline, WAV, SRT, bocche per personaggio), `assets/biped-walk.bd`. | BoneDry 0.2.0 vero: `er0s-motion-guide bonedry assets/biped-walk.bd --out walk.glb` stampa 18 nodi, 16 ossa, 1 animazione `walk` (0,50 s), 3240 triangoli; il test `sample_script_evaluates_with_real_bonedry_when_present` passa e verifica lo spostamento dei vertici. Render `--direct brief_bd.txt --voices --frames 180 --size 640x360`: 180 fotogrammi, 6,0 s, h264 640x360 con audio AAC 44100 mono; griglia dei fotogrammi guardata a vista, personaggio GLB animato, bocche e sottotitoli presenti. | Risolto, con BoneDry esterno non incluso nel pacchetto |
| 3. Volumetrico e look cinematografico | `src/post.wgsl` con depth fog, 14 campioni di luce verso il sole con occlusione dalla profondita', bloom con anello largo, grade filmico con spalla morbida, split tone e vignetta. `--bloom`, `--fog`, `--godrays 0..3`, `--flat`. `set_post` scrive 32 byte con raggi e grade. | Render `volumetric_new.mp4` (`--bloom 0.35 --fog 0.2`) contro `flat_new.mp4` (`--flat`): SSIM 0,9521 (Y 0,9372), differenza visibile di alone, luce e colore nel confronto affiancato. `default_new.mp4` contro `flat_new.mp4`: SSIM 0,9784. Griglia `confronto_volumetric.png` guardata a vista. | Risolto con volumetria screen-space, non scattering vero nella scena |
| 4. Distribuzione semplice per chi non usa Rust | `.github/workflows/release.yml` costruisce su Linux, macOS e Windows, scarica Sculta v0.4.7 con verifica SHA-256, mette binario, Sculta, `assets/` e documenti nel pacchetto, esegue smoke test e pubblica release con `SHA256SUMS.txt`; permesso `contents: write` solo sul job release. `install.sh` sceglie il pacchetto, verifica checksum e installa in `~/.local/er0s-motion-guide`. `docs/INSTALL.md` spiega Linux, macOS, Windows, regia, BoneDry, studio e compilazione. | YAML valido; `bash -n install.sh` pulito. Pacchetto locale in cache con binario finale e Sculta 0.4.7: `sculta --version` 0.4.7, `--assets --vram-gb 6` costruisce `flange.obj` 336 triangoli, `props-demo --renderer cpu --frames 6 --scale 0.25` da 480x270 24/1 6 fotogrammi, render diretto 320x180 30/1 12 fotogrammi. `install.sh` provato da archivio locale con `ER0S_MOTION_GUIDE_BASE_URL=file://...`: checksum verificato, installato, `cafe-sketch` CPU 6 fotogrammi reso. | Pronto in locale, workflow non ancora eseguito su GitHub |
| 5. Utenti esterni verificati | Non fatto: non posso inventare persone esterne. Servono almeno due utenti non Rust che seguono `docs/INSTALL.md` da zero e riferiscono attriti e tempi. | Mancante. | Aperto |
| 6. Rapporto formale di approvazione beta | Questo documento riporta solo prove reali e dichiara lo stato vero: nessuna approvazione concessa. README allineato a questo rapporto. | Decisione di Ciro non ancora presa. | Non approvata |

## Cancelli oggettivi eseguiti il 16 dicembre 2026

Comandi eseguiti nel worktree `lavoro/valutazione-fix` con build e test sotto `systemd-run --user` con limiti di memoria, `CARGO_BUILD_JOBS=2`, target in `~/.cache/target-valutazione-fix`:

- `cargo fmt -- --check`: uscita 0.
- `cargo clippy --release --all-targets -- -D warnings`: uscita 0, zero avvisi.
- `cargo test --release` con `PATH=$HOME/.cache/bonedry:$PATH`: 114 passati, 0 falliti, incluso il test dal vivo di BoneDry.
- `cargo build --release`: binario GPU costruito.
- Render GPU finali: `rig-demo` 24 fotogrammi 320x180, `cafe-sketch` 24 fotogrammi 320x180, `starter` 24 fotogrammi con bloom, `--direct brief.txt` 90 fotogrammi in tre varianti (volumetrico, default, flat), `--direct brief_bd.txt --voices` 180 fotogrammi con BoneDry.
- Test browser dello studio: log completo in `~/.cache/valutazione-fix/prove/editor_browser.log`, schermate `editor_desktop.png` e `editor_mobile.png`.
- Pacchetto locale: `~/.cache/valutazione-fix/package/` e installazione di prova in `~/.cache/valutazione-fix/package/installato/`.

## Cosa manca per dire beta

- Utenti esterni: far provare `install.sh` e il primo film a due o tre persone che non usano Rust, raccogliere i problemi reali, correggerli e allegare i rapporti.
- Release GitHub: fatta il 18/12 (tag `v0.5.0` su `aeb5dd2`, workflow verde su Linux, macOS e Windows, pacchetti e `SHA256SUMS.txt`); il pacchetto Linux e' stato installato con `install.sh` e provato dal vivo su PC e soliso (render 9:16 900 frame in 13,9 s su CPU, fotogramma a 18 s guardato). Resta il pacchetto macOS x86_64, che il runner `macos-latest` (arm64) non produce.
- Firma di Ciro: l'approvazione beta resta una sua decisione, non un esito automatico dei test.
- Prova viva su Windows e macOS: qui il pacchetto e' stato provato solo su Linux; il workflow lo provera', ma serve un riscontro umano.

## Limiti noti

- Le voci sono sintetizzate con un sintetizzatore a formanti in Rust: comprensibili ma robotiche, non una voce registrata ne' un modello neurale.
- BoneDry non e' incluso nel pacchetto: senza `bonedry` accanto al binario o nel PATH serve `npx -y bonedry-3d` con Node e rete.
- Lo studio di montaggio apre anche Project IR esterni (`edit --project file.json`, Project Browser) e ha annulla/ripristina transazionale con snapshot numerati; restano senza viewport 3D, editor di animazione/keyframe e render queue.
- La nebbia (`--fog`) e' ora uno scattering volumetrico reale con raymarch di 24 passi su height fog e fase Henyey-Greenstein in CPU e GPU; i raggi di luce resto screen-space e mancano volumi mesh, fumo, fuoco e ombre volumetriche.
- Depth of field (`--dof <metri>`) e' un gather bokeh 16 tap coerente CPU/GPU; mancano motion blur, texture/UV, trasparenze e ombre avanzate.
- I materiali PBR leggono solo i fattori di glTF/GLB (base color, metallic, roughness, emissive): mancano texture UV, mappe normal/AO, mipmap e materiali trasparenti.
- Il Character Engine ha IK a due ossa per braccio destro su `reach`/`drink` verso `ActionRef.target`; mancano retargeting, root motion, foot locking, motion matching, blendshape/visemi e fisica di abiti/capelli.
- Il pacchetto va lanciato dalla cartella che contiene `assets/`, perche' i percorsi degli asset sono relativi alla cartella di lavoro.
- I film compilati salvano in `~/.cache/er0s-editor/<film>/`; i Project IR esterni salvano accanto al progetto in `.er0s-edits/<stem>/` con `versions/NNNN.json`.
