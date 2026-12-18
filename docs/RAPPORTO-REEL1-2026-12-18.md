# Rapporto unico: generatore Shorts soglia 9 e campagna er0s reel 1

Data: 18 dicembre 2026. Ordine ore 7: generatore video er0s-motion con struttura
da lista di schermate intere, 9:16, 20-35 s, numero nel gancio, sottotitoli a
frasi intere, audio -16 LUFS, controllo automatico prima della pubblicazione;
rifare campagna-er0s-reel1 fino a 9 su ogni criterio (SOGLIA-9.md). Riferimento
struttura solo per er0s: `er0s_example.mp4`.

## 1. Generatore (implementato su main)

Comando: `er0s-motion-guide shorts <spec.json> [--out film.mp4] [--scale 0.25] [--check]`
(`src/shorts_gen.rs`, `src/shorts_qa.rs`). Produce i 5 blocchi del riferimento:
apertura, promessa con parola chiave, tre schede con elemento acceso uno alla
volta, schermate intere senza crop con dimming e riquadro evidenziato,
chiusura con dispositivi, indirizzo, prova e CTA. Accetta una lista di schermate
PNG intere; il testo e i sottotitoli sono ASS a frasi intere; voce e musica
sono generate dal motore; il mastering two-pass `loudnorm` porta l'audio a
-16 LUFS; prima e dopo il render il gate automatico verifica 10 criteri:
durata 15-35 s, verticale 9:16, cambi ogni 2-4 s, gancio entro 2 s con numero,
sottotitoli completi e non sovrapposti, un solo elemento evidenziato, CTA
negli ultimi 3 s, loudness `ffmpeg ebur128`, durata `ffprobe`.

Specifica, macchina di prova e report QA del generatore:
`examples/shorts-er0s.json`, `fixtures/screens/`, `docs/SHORTS-SOGLIA-9.md`,
`docs/FLOW-RUNNER-SHORTS.md`. Prova: `shorts examples/shorts-er0s.json`
33,5 s 1080x1920 30 fps H.264+AAC, QA PASS 10/10, -16,3 LUFS.

## 2. Reel 1 rifatto (candidato v2)

File: `~/Videos/campagna-er0s-reel1-v2.mp4` (1.067.745 byte), copia in
`~/.cache/campagna-er0s/reel1-9/finale/reel1-9.mp4`.
Spec: `~/.cache/campagna-er0s/reel1-9/spec.json`; QA:
`~/Videos/campagna-er0s-reel1-v2.qa.json` e copia in
`~/.cache/campagna-er0s/reel1-9/finale/reel1-9.qa.json`.
Misura: 27,5 s, 1080x1920, 30 fps, H.264 + AAC, -16,4 LUFS, 7 battute, 9
inquadrature (8 cambi), nessun silenzio. Schermate reali dell'app usate intere:
`panoramica-1440.png`, `chat-1440.png`, `giudice-1440.png` (copie con la riga
di test "Collaudo C53 KIT3" rimossa dalla barra laterale in
`~/.cache/campagna-er0s/reel1-9/riprese-clean/`). Il file vecchio
`~/Videos/campagna-er0s-reel1.mp4` resta intatto come caso di taratura 3/10.

Struttura: 0-2,5 s "11 agenti / 4 reparti, 1 giudice"; 2,5-6,5 s promessa
"Cosa decide l'AI, cosa decidi tu."; 6,5-15,5 s tre schede (11 agenti e 4
reparti; ogni lavoro ha un voto; quattro cose decidi tu); 15,5-24,5 s tre
schermate intere con riquadro giallo (panoramica, chat, pagina Giudice);
24,5-27,5 s chiusura StudioCentOS · er0s, dispositivi, studiocentos.com/app,
"11 agenti, 4 reparti, 1 giudice", CTA "Apri l'app e prova er0s.".

## 3. Verifica SOGLIA-9 (autoverifica con prova, non voto di giudice esterno)

| # | Criterio | Prova | Esito |
|---|---|---|---|
| 1 | Gancio con numero nei primi 2 s | testo "11 agenti" e voce "11 agenti, 4 reparti, un solo giudice." a 0,4 s | ok |
| 2 | Un solo messaggio e risultato visibile | "cosa decide l'AI, cosa decidi tu" + schermate reali dell'app | ok |
| 3 | Immagini leggibili, schermate intere, un solo evidenziato, no gergo | 3 schermate intere senza crop, dimming fuori dal riquadro giallo; testi e sottotitoli senza PR/CBO/collaudo; riga di test rimossa dallo screenshot | ok |
| 4 | Movimento ogni 2-4 s | 8 cambi, inquadrature 2,5-4 s (verificato da QA) | ok |
| 5 | Sottotitoli a frasi intere, zona sicura | 7 frasi complete, nessuna sovrapposizione, ASS con margine 300 px | ok |
| 6 | Audio chiaro, -16 LUFS, musica sotto, niente silenzi | -16,4 LUFS misurato con ffmpeg ebur128; musica sintetica a -12 dB; nessun silenzio; voce sintetica del motore (non neurale) | parziale: voce non naturale |
| 7 | CTA precisa negli ultimi 3 s | "Apri l'app e prova er0s." a 24,8 s, indirizzo studiocentos.com/app in chiusura | ok |
| 8 | Durata 15-35 s | 27,5 s | ok |
| 9 | Verita dei dati | 11 agenti, 4 reparti e 1 giudice da schermate app/script originale; rimosso "prova gratuita" e soglia 8,5 non piu attuale; nessun dato cliente | ok |
| 10 | Marchio | StudioCentOS · er0s, palette blu su fondo scuro, nome e indirizzo corretti | ok |

QA automatica: `passed: true`, 10/10 criteri, loudness -16,4 LUFS, durata
renderizzata 27,500 s. Fotogrammi a 1, 4,5, 8, 17, 22, 23 e 26 s guardati a
vista: testi non tagliati, gerarchia leggibile, schermate intere, CTA finale.
Resta un punto dichiarato: la voce del motore e' sintetica a formanti, non
naturale; il servizio VoxCPM2 locale non era disponibile (ambiente assente).
Per il voto ufficiale >=9 su ogni criterio serve la lettura del giudice
indipendente (t1h) con questo file come esempio buono e il vecchio reel1 come
caso 3/10.
