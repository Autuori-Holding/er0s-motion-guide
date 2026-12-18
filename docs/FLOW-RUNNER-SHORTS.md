# Flow-runner: Shorts verticali dall'agente

Il flow-runner su soliso chiama `er0s-motion-guide` con un comando solo. Dà il copione in Project IR v2 JSON (testo delle battute dentro `audio.lines[]`, scene dentro `shots[]`) e riceve un MP4 9:16 con voce sintetica, musica, sottotitoli bruciati e niente GPU.

## Comando per l'agente

```bash
er0s-motion-guide \
  --project /percorso/copione.json \
  --aspect 9:16 \
  --score \
  --voices \
  --renderer cpu \
  --out /percorso/l-ai-fa-cose-vere.mp4
```

- `--project <file>` legge il Project IR v2 e valida tempi, azioni, clip, camere, ambiente e asset prima di renderizzare.
- `--aspect 9:16` imposta 1080x1920 (formato Shorts). `--scale 0.25` accorcia le prove a 270x480.
- `--voices` sintetizza le battute di `audio.lines[]` con le voci dei personaggi e crea da sé l'SRT dalle stesse battute; l'SRT viene bruciato nel video. Per un SRT già pronto e senza voce si può passare `--subtitles /percorso/sottotitoli.srt` e togliere `--voices`.
- `--score` genera la colonna sonora deterministica e la mixa con le voci.
- `--renderer cpu` forza il rasterizzatore CPU: nessuna GPU richiesta, funziona anche in container o su server senza display.
- `--out <file>` scrive l'MP4 finale. La durata esce da `duration_s` (30 s = 900 fotogrammi a 30 fps).

Se il binario non è in `PATH`, usa il percorso assoluto dell'installazione (per esempio `~/.local/er0s-motion-guide/er0s-motion-guide`). Per l'esempio qui sotto servono solo il binario e `ffmpeg`; se il copione usa `assets[]`, lancia il comando dalla cartella del progetto che contiene `assets/`.

## Cosa mette il flow-runner nel JSON

- `title`: titolo del film; se manca `--as`, il nome interno viene da qui.
- `environment`: `studio`, `cafe`, `exterior`, `empty` o `solid`.
- `characters`: id, preset (`marco`, `sofia`, `luca`, `nino`, `micio`) e `voice` (`it_m_m1`, `it_f_f1`).
- `shots`: inquadrature contigue senza sovrapposizioni, con `camera` (`static`, `push_in`, `pan`, `orbit`, `dolly_in`), `lens_mm` e azioni dei personaggi (`idle`, `talk`, `listen`, `walk`, `wave`, `point`, `reach`, `drink`, `laugh`, `angry_point`, `sit_talk`).
- `audio.lines`: una riga per battuta, con `speaker` uguale a un id dei personaggi, `text` e `start_s`. Testo e tempi diventano voce e sottotitoli. Tieni le battute non sovrapposte: ognuna dura in proporzione al testo e l'SRT automatico usa quei tempi (circa 0,07 s per carattere).

## Esempio da 30 secondi

Il copione completo, 9:16 e 30,0 s, è in [`examples/ai-cose-vere-30s.json`](../examples/ai-cose-vere-30s.json). Dalla cartella del progetto:

```bash
er0s-motion-guide \
  --project examples/ai-cose-vere-30s.json \
  --aspect 9:16 \
  --score \
  --voices \
  --renderer cpu \
  --out renders/ai-cose-vere-30s.mp4
```

Prova rapida a bassa risoluzione (stesso copione, 270x480):

```bash
er0s-motion-guide \
  --project examples/ai-cose-vere-30s.json \
  --aspect 9:16 \
  --scale 0.25 \
  --score \
  --voices \
  --renderer cpu \
  --out renders/ai-cose-vere-30s-prova.mp4
```

Il comando stampa `Subtitles: ...srt`, `Voices: ...wav` e `Renderer: cpu / ...; encoder: ...` su stderr; a fine render esce 0 e l'MP4 ha traccia video H.264 1080x1920 (o la dimensione di `--scale`) e audio AAC con voce e musica.

## Prova fatta il 18/12

Con il binario CPU di debug (`cargo build --offline --no-default-features`) e il copione di esempio:

```text
270x480, --scale 0.25: 900 frame, 30,000 s, 6,5 s di render, 1.450.099 byte
1080x1920, senza scale: 900 frame, 30,000 s, 52,2 s di render, 4.699.639 byte
ffprobe: h264 1080x1920 30/1 900 frame, aac 30,000 s
SRT: 7 righe da 00:00:00,800 a 00:00:29,884, nessuna sovrapposizione
```

I fotogrammi a 2 s e 8 s sono stati aperti e guardati: il testo dei sottotitoli è bruciato nel video, il formato è verticale e la scena mostra i due personaggi al tavolo dello studio.

Con il pacchetto della release `v0.5.0` installato da GitHub con `install.sh` (checksum verificato) in `~/.local/er0s-motion-guide`, il binario `~/.local/er0s-motion-guide/er0s-motion-guide` ha reso lo stesso copione in 13,9 s su CPU (1080x1920, 900 frame, 30,000 s, H.264 + AAC, 4.699.639 byte, SHA-256 `fda3957d`), con lo stesso output del build debug; su soliso il render è stato completato con lo stesso esito (900 frame, 30,000 s) e il fotogramma a 18 s mostra il sottotitolo "Poi aggiunge musica, voce e sottotitoli.". Lanciato da una cartella diversa da quella dell'installazione, con un progetto senza `assets[]`, produce lo stesso video (270x480 in 1,73 s).
