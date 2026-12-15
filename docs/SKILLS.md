# Skill per usare er0s-motion-guide

Tre skill in `~/.agents/skills/` guidano il lavoro senza duplicare il codice nel repo. La sorgente è `~/.agents/skills/`; `sync.sh` le collega a Claude, OpenCode e Antigravity, `teamswarm --libreria salva` le archivia nel repo TeamSwarm.

| Skill | Quando usarla | Cosa contiene |
|---|---|---|
| `er0s-motion-guide` | Scrivere, modificare, montare o esportare un film nuovo | `SKILL.md`, `references/cli.md` con flag, default, output e MCP, `references/autoria.md` con API, prop, personaggi, ricette di scena |
| `er0s-motion-guide-ricreare` | Ricreare un video di riferimento o preparare un benchmark | `SKILL.md` con il metodo in 5 passi, `scripts/analizza_riferimento.sh`, `scripts/confronta_fotogrammi.sh` |
| `er0s-motion-guide-qa` | Controllare il render prima di consegnare o diagnosticare un difetto | `SKILL.md`, `references/controlli.md`, `scripts/controlla_consegna.sh` |

## Giro tipico

```sh
# Film nuovo o modifica
~/.agents/skills/er0s-motion-guide/SKILL.md
./target/release/er0s-motion-guide --check
./target/release/er0s-motion-guide <film> --info
./target/release/er0s-motion-guide <film> --describe --preset reel

# Riferimento: scheda, griglia temporale, finale
~/.agents/skills/er0s-motion-guide-ricreare/scripts/analizza_riferimento.sh \
  /percorso/riferimento.mp4 ~/.cache/rif

# Confronto riferimento | nostro agli stessi istanti
~/.agents/skills/er0s-motion-guide-ricreare/scripts/confronta_fotogrammi.sh \
  /percorso/riferimento.mp4 ~/.cache/prove/finestra.mp4 \
  ~/.cache/prove/confronto.png 14 14.5 15

# Controllo del file consegnato
~/.agents/skills/er0s-motion-guide-qa/scripts/controlla_consegna.sh \
  renders/<film>/<film>-<preset>.mp4 \
  --bin ./target/release/er0s-motion-guide --film <film> \
  --expect-size 1080x1920 --expect-fps 30 --expect-frames 1800
```

## Cosa fanno gli script

- `analizza_riferimento.sh <video> <cartella> [inizio_s [fine_s [ogni_s]]]` scrive `info.txt` con ffprobe e SHA-256, `sheet.png` con griglia temporale etichettata e, se l'intervallo copre tutto il video, `finale.png` con gli ultimi 3 secondi ogni 0,5 s.
- `confronta_fotogrammi.sh <riferimento> <nostro> <uscita.png> <t1> [t2 ...]` estrae coppie riferimento e nostro agli stessi istanti, le etichetta e le impila in un PNG unico.
- `controlla_consegna.sh <video> [--bin BIN --film NOME] [--expect-size WxH] [--expect-fps N] [--expect-frames N] [--sidecar FILE] [--out-dir DIR] [--no-extract]` conta i frame con ffprobe, controlla codec, formato, fps, durata e audio, legge il sidecar e lo confronta col video, opzionalmente esegue `--describe` (con `--preset reel` se il video è verticale) e segnala i flag QA, estrae `primo.png`, `ultimo.png` e `tagli.png` con il frame prima e dopo ogni taglio. Esce 1 se un controllo fallisce o se ci sono flag QA da correggere o motivare.

## Come sono state provate

Il 15/12/2026, con il binario debug del ramo `lavoro/split-main` e il riferimento Spacetime (360x640, 30 fps, 76,858 s, SHA-256 `9fa9813e...0c26b3`):

- `analizza_riferimento.sh` ha prodotto scheda, griglia completa e `finale.png`; `confronta_fotogrammi.sh` ha prodotto il confronto a 14, 30 e 63 s, aperto e guardato.
- `controlla_consegna.sh` è stato provato su render `starter` e `props-demo` con sidecar, su un video senza sidecar (avviso), con attese sbagliate (errore), con flag QA (errore) e su un render senza flag (uscita 0), estraendo `primo.png`, `ultimo.png` e `tagli.png`.
- I comandi documentati sono stati eseguiti dal vivo: `--check`, `--info`, `--describe`, `--prompt`, `--compare`, `--new` (anche rifiuto di un nome riservato), render di shot e finestre, `--style` con `--subtitles` SRT e ASS, `--score` con `.wav` e stream AAC, `--map`, `--otio`, `--stills --contact-sheet`, `--pack` e `--ingest --dry-run --storyboard --tiles-* --video-md`.
- `sync.sh` ha collegato le tre skill; `verifica.sh` segnala solo un problema preesistente (`~/Tools/agents/tools` è una copia vera, non creata da questo lavoro). La libreria TeamSwarm è stata salvata e spinta in `f70cdec`.
