# Installazione senza Rust

er0s-motion-guide si scarica come cartella pronta: binario, Sculta, asset e documenti. Non serve compilare e non serve Rust.

## Cosa serve

- `ffmpeg` con `libx264` e `ffprobe` nel PATH. Su Linux: pacchetto della distribuzione. Su macOS: `brew install ffmpeg`. Su Windows: `choco install ffmpeg` o il pacchetto ufficiale.
- Una GPU Vulkan, Metal o DX12 e' opzionale: senza GPU il renderer usa da solo il percorso CPU.
- Sculta e' gia' dentro il pacchetto.
- BoneDry non e' incluso nel pacchetto. L'adattatore lo cerca con questo ordine: accanto al binario, poi nel PATH, poi con `npx -y bonedry-3d`. Per usare uno script `.bd` senza rete, scarica `bonedry` dalla pagina Releases di `wrong-nebula/bonedry` e mettilo nella cartella del pacchetto o nel PATH.
- Le voci sono sintetizzate in locale dal binario: non servono servizi esterni.

## Linux e macOS: script di installazione

```sh
curl -fsSL https://raw.githubusercontent.com/Autuori-Holding/er0s-motion-guide/main/install.sh | bash
```

Lo script sceglie il pacchetto per sistema e architettura, verifica lo SHA-256 con `SHA256SUMS.txt` e installa in `~/.local/er0s-motion-guide`. Per una versione precisa aggiungi il tag:

```sh
curl -fsSL https://raw.githubusercontent.com/Autuori-Holding/er0s-motion-guide/main/install.sh | bash -s -- v0.5.0
```

Oppure scarica lo script e lancialo con `ER0S_MOTION_GUIDE_DIR=/opt/er0s ./install.sh`.

## Installazione manuale

1. Apri la pagina Releases del repo e scarica il file giusto: `er0s-motion-guide-linux-x86_64.tar.gz`, `er0s-motion-guide-macos-arm64.tar.gz` (o `macos-x86_64`), `er0s-motion-guide-windows-x86_64.zip`.
2. Verifica il checksum con `SHA256SUMS.txt` allegato alla release.
3. Scompatta e entra nella cartella.

Linux e macOS:

```sh
tar -xzf er0s-motion-guide-linux-x86_64.tar.gz
cd er0s-motion-guide
./er0s-motion-guide --check
```

Windows (PowerShell):

```powershell
Expand-Archive -Path er0s-motion-guide-windows-x86_64.zip -DestinationPath .
cd er0s-motion-guide
.\er0s-motion-guide.exe --check
```

La cartella e' il progetto: `assets/` e `sculta` devono stare accanto al binario. Lancia i comandi da dentro la cartella, oppure copia `assets/` nella cartella in cui lavori.

## Primi film

```sh
./er0s-motion-guide starter --out renders/primo.mp4
./er0s-motion-guide cafe-sketch --out renders/caffe.mp4
./er0s-motion-guide edit cafe-sketch --port 7791
```

Regia da testo, voci sintetizzate e sottotitoli:

```sh
cat > brief.txt <<'EOF'
durata: 6 secondi
personaggi: marco, sofia
voce marco: italian_male_02
MARCO: Ciao Sofia, cammino verso il bar.
SOFIA: Ti aspetto qui.
scena [3s]: campo largo sul bar, Marco cammina.
scena [3s]: primo piano su Sofia, parla.
EOF
./er0s-motion-guide --direct brief.txt --voices --out renders/diretto.mp4
./er0s-motion-guide --direct brief.txt --project-out progetto.json --voices --out renders/diretto.mp4
```

BoneDry per un personaggio animato da GLB:

```sh
./er0s-motion-guide bonedry assets/biped-walk.bd --out renders/walk.glb
# nel brief: asset marco: renders/walk.glb   (oppure un id di assets/registry.json)
```

Look volumetrico e grade cinematografico sono nel render GPU:

```sh
./er0s-motion-guide --direct brief.txt --bloom 0.35 --fog 0.2 --out renders/volumetrico.mp4
./er0s-motion-guide starter --out renders/piatto.mp4 --flat
```

`--godrays 0..3` regola i raggi di luce, `--flat` spegne grade e raggi per un'anteprima piatta.

## Studio di montaggio

`edit <film>` apre un server locale (default `127.0.0.1:7787`) con anteprima a fotogrammia, timeline e pannello di montaggio. Puoi tagliare entrata e uscita, riordinare, dividere, duplicare o eliminare inquadrature, aggiungere sottotitoli e tracce audio. Il montaggio si salva in `~/.cache/er0s-editor/<film>/edit.json`.

```sh
./er0s-motion-guide edit cafe-sketch --port 7791 --size 480x270
# dal browser apri http://127.0.0.1:7791/
./er0s-motion-guide cafe-sketch --edit ~/.cache/er0s-editor/cafe-sketch/edit.json --out renders/montato.mp4
```

## Compilare dal sorgente

Serve Rust 1.87 o piu' recente e ffmpeg.

```sh
cargo build --release
cargo test --release
cargo run --release -- starter --out renders/ci.mp4
```

Senza GPU: `cargo build --release --no-default-features`.

## Problemi comuni

- `ffmpeg not found on PATH`: installa ffmpeg con libx264 e riprova.
- `BoneDry not found`: metti `bonedry` accanto al binario o nel PATH; in alternativa funziona `npx -y bonedry-3d` se hai Node e rete.
- `No assets/ folder here`: lancia il comando dalla cartella del pacchetto che contiene `assets/`.
- Il browser non apre lo studio: controlla la porta con `ss -ltnp` e usa `--port` per cambiarla.
