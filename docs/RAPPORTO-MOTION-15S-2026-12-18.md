# Prova movimento vero Lollo & Andy — 15 secondi, 18/12/2026

Vince il percorso **A: clip video Flow/Veo dalle schede personaggio, montate in HyperFrames**. Il percorso B (rig/IK di `er0s-motion-guide`) e' vero movimento, ma i personaggi sono cubi/tubi 3D low-poly: non sembra Lollo & Andy e non e' un cartone animato anime. Nessun video e' stato pubblicato. I vecchi collage di `ep03-lollo-andy` / `ep03-short-lollo-andy` restano scartati e non sono usati qui.

## File prove (15,0 s ciascuno)

- **Percorso A (scelto):** `~/Work/lollo-andy/uscita_motion/proof_flow_15s.mp4` — 1280x720, 24 fps, 360 frame, H.264 + AAC, 14,6 MB, loudness -16,5 LUFS.
  - Clip grezze: `~/Work/lollo-andy/uscita_motion/flow/lollo_clip1.mp4` (8,04 s) e `andy_clip2.mp4` (8,04 s), 1280x720, 24 fps, audio AAC.
  - Montaggio: progetto `~/Projects/onde-granata/motion-proof-flow` (HyperFrames 0.9.19, titoli/etichette + sigla audio, due clip tagliate a 7,5 s ciascuna).
- **Percorso B (scartato):** `~/Work/lollo-andy/uscita_motion/proof_rig_15s.mp4` — 1280x720, 30 fps, 450 frame, H.264 + AAC, 2,6 MB, loudness -16,6 LUFS.
  - Sorgente: `src/films/football_rig.rs` in `er0s-motion-guide` (scheletro, clip animazione, IK a due ossa per la presa di Andy, pallone e porta 3D).

## Come sono stati generati e tempi misurati

### A — Flow/Veo
- Account Google Flow di Ciro (`autcir@gmail.com`), UI Flow attuale (`flow.google.com`, Flussi rapidi > Crea video). Il vecchio `browser-media.mjs` non e' piu' allineato alla nuova home e il servizio locale `er0s-attuale` su :8080 risponde 404 su `/api/v1/google/video`; la prova e' stata fatta dalla stessa UI Flow usando le schede come immagine di riferimento.
- Riferimenti: `08_Scheda_Lollo_10.jpeg` per lo scatto/tiro di Lollo; `09_Scheda_Andy_1.jpeg` per la parata di Andy.
- Prompt: cartone animato anime 2D a 24 fps, movimento continuo del corpo (corsa, dribbling, tiro; tuffo, presa, rialzata), divieto esplicito di immagine ferma/Ken Burns/presentazione.
- Conferma costo: Flow chiede «Generare 1 video, al costo di 24 crediti?»; clic su «Approva» (non «Approva sempre»).
- Clip 2 (Andy): da approvazione a file pronto in **35 s** (misurato), 24 crediti.
- Clip 1 (Lollo): 24 crediti; il primo script ha perso il browser dopo l'avvio, il video era pronto alla riapertura del progetto e scaricato con il pulsante «Scarica» (stesso formato 8,04 s).
- Spesa in denaro: **0 €**. Crediti usati: **48** (2 x 24). Quota free giornaliera indicata nei documenti Google Flow: 50 crediti/giorno, non cumulabili.
- Montaggio HyperFrames: **11,3 s** per 15 s a 1280x720 con 2 worker (wall 12 s, picco 1,5 GB RAM), incluso audio sigla.

### B — Rig/IK er0s-motion-guide
- Build release una tantum: **1 min 32 s**; render CPU (8 worker): **3,81 s** per 15 s a 1280x720, 450 frame, picco 630 MB RAM; costo **0 €, 0 crediti**.
- Due inquadrature da 7,5 s: Lollo (granata) corre, calcia; Andy (petrolio) prende il pallone con IK a due ossa per il braccio destro e festeggia.
- Limite: i personaggi procedurali sono blocchi/tubi; manca lo stile disegnato, il volto anime, la divisa/numero leggibili e la somiglianza con le schede Lollo/Andy. Non e' un collage, ma non e' il cartone animato delle schede.

## Giudizio per criterio

Giudice: **gemini-2.5-flash** (API Gemini, chiave giudice), stesso prompt e stessi 20 fotogrammi per entrambi i percorsi, uno ogni 0,75 s (0 ... 14,25 s). Nota: il tentativo con video caricato via Files API e' andato in timeout lato giudice; `gemini-3.5-flash` e' andato in timeout sui 20 fotogrammi. I voti sono interi 0-10; soglia di passaggio: ogni criterio >= 9.

| # | Criterio | A Flow/Veo | B Rig/IK |
|---|---|---:|---:|
| 1 | Gancio | 8 | 3 |
| 2 | Un solo messaggio e risultato visibile | 9 | 4 |
| 3 | Immagini leggibili | 10 | 6 |
| 4 | Movimento (mai posa fissa > 4 s) | 10 | 7 |
| 5 | Sottotitoli | 8 | 0 |
| 6 | Audio | 8 | 5 |
| 7 | Chiusura / CTA | 7 | 2 |
| 8 | Durata 15-35 s | 10 | 10 |
| 9 | Verita' | 10 | 8 |
| 10 | Marchio | 10 | 6 |
| 11 | **Cartone animato, non presentazione di immagini (collage <= 4)** | **10** | **8** |
| | **Media** | **9,0** | **5,36** |
| | **Passa (tutti >= 9)** | no | no |

Cosa dicono i voti:
- **A** vince su cartone animato (10 vs 8), movimento (10 vs 7), immagini (10 vs 6), marchio (10 vs 6) e messaggio (9 vs 4). Non passa la soglia 9 perche' la prova non ha voce, sottotitoli a frase intera e CTA: sono i tre passi editoriali da aggiungere, non un limite del percorso video.
- **B** non e' un collage (8, non <= 4), ma il giudizio complessivo e' 5,36: i personaggi non sembrano il cartone animato Lollo & Andy e il messaggio/CTA mancano.
- Un giudizio precedente di A con soli 10 fotogrammi ogni 1,5 s (gemini-3.5-flash) aveva dato 6 su «cartone animato» e media 5,73: la finestra temporale rada non mostrava il movimento reale. Con i fotogrammi ogni 0,75 s il movimento continuo e' verificato (10). Resta il limite dichiarato: il giudice ha visto fotogrammi, non il file video a 24 fps.

## Scelta e costo per episodio

**Percorso scelto: A (Flow/Veo + HyperFrames).**

Per l'episodio EP003 (133 s, 16:9) servono circa **17 clip da 8 s** (136 s, tagliate a 133 s):

| Voce | A Flow/Veo | B Rig/IK |
|---|---|---|
| Crediti per episodio | 17 x 24 = **408 crediti** | 0 |
| Costo in denaro | **0 €** entro i 50 crediti/giorno free; altrimenti serve piano/crediti | 0 € |
| Tempo generazione | ~35 s/clip misurato = **~10 min** in serie | 0 (asset gia' nel motore) |
| Render/montaggio | 11,3 s per 15 s; ~**2 min** stimati per 133 s 720p + montaggio | ~34 s stimati CPU per 133 s 720p (3,81 s per 15 s) |
| Limite free | 50 crediti/giorno = 2 clip/giorno: 17 clip richiedono 9 giorni se non c'è un piano con piu' crediti | nessuna quota esterna |
| Qualita' visiva | anime coerente con le schede, movimento vero | low-poly 3D, non Lollo & Andy, non anime |

Per la prova da 15 s: A = 48 crediti, 0 €, ~35 s per clip + 11 s di montaggio; B = 0 €, 0 crediti, 3,81 s di render CPU (piu' 1 min 32 s di build una tantum).

## Prossimi passi per portare A a 9 su tutti i criteri

1. Voce naturale: usare Kokoro funzionante (`~/.local/lib/kokoro-onnx-0.6.1/venv/bin/python`) o riparare VoxCPM2; servono battute e SRT a frase intera sincronizzati.
2. Aggiungere CTA esplicita negli ultimi 3 s e un gancio con numero/parola concreta nei primi 2 s.
3. Generare le clip da 5-8 s per tutte le scene partendo da ogni scheda; verificare crediti disponibili prima di partire (50/giorno free).
4. Non pubblicare finche' il giudice non da' >= 9 a ogni criterio; il collage vecchio resta scartato.

## PR e consegne collegate
- PR #11 `lavoro/character-ik-contacts` (IK a due ossa) e PR #13 `lavoro/rapporto-reel1` (rapporto reel1): CI verde, fuse in main il 18/12.
