# Shorts soglia 9: struttura del riferimento e template

Riferimento scelto da Ciro il 18/12/2026:
`~/Videos/riferimenti/lancio-prodotto-esempio-9.mp4` (lancio di un prodotto di
terzi, solo la struttura si copia). Misure verificate: 45,167 s, 1920x1080,
30 fps, audio integrato -14,0 LUFS, nessun silenzio. I fotogrammi sono stati
guardati a campione; voce e musica non sono state ascoltate.

## I 5 blocchi del riferimento

1. **0-3 s, apertura**: parola grande che dice subito di cosa si parla, con i
   loghi che fluttuano.
2. **3-8 s, promessa**: una promessa in due righe, con la parola chiave
   colorata.
3. **8-20 s, tre schede**: tre schede con quattro elementi reali ciascuna che
   si accendono uno alla volta.
4. **20-38 s, schermate intere**: titolo fisso e la schermata INTERA del
   prodotto, una per volta (5 schermate da 3 s), mai tagliata; cambia solo cio'
   che e' evidenziato.
5. **38-45 s, chiusura**: scheda "disponibile su", nome, indirizzo, prova
   sociale e prezzo, con invito all'azione.

## Cosa adattiamo per er0s / verticale (SOGLIA-9.md)

- 9:16 verticale, 20-35 s invece di 45 s.
- Gancio nei primi 2 s con un numero concreto e vero.
- Sottotitoli a frasi intere nella zona sicura, sincronizzati col parlato.
- Audio a -16 LUFS circa, musica sotto la voce, niente silenzi.
- CTA precisa negli ultimi 3 s (cosa fare e dove).
- Dati veri di er0s, mai gergo interno (niente PR, collaudo, CBO).
- Un solo elemento evidenziato per schermata; schermate intere mai tagliate.

## Template eseguibile

`examples/shorts-er0s.json` implementa i 5 blocchi in 33,5 s:
apertura 2,5 s, promessa 4 s, 3 schede da 3 s, 5 schermate intere da 3 s,
chiusura da 3 s. Le schermate di esempio sono in `fixtures/screens/` e sono
mockup generati da `tools/make_screen_fixtures.py`; in produzione si sostituisce
`image` con il percorso di una schermata intera reale e `highlight` con il
riquadro normalizzato (0..1) dell'elemento da evidenziare.

Comando:

```bash
er0s-motion-guide shorts examples/shorts-er0s.json --out renders/shorts-er0s.mp4
# prova veloce e solo controllo statico:
er0s-motion-guide shorts examples/shorts-er0s.json --scale 0.25 --out renders/shorts-er0s-prova.mp4
er0s-motion-guide shorts examples/shorts-er0s.json --check
```

Il generatore valida struttura e tempi, compone le schermate intere con
ffmpeg (scala senza crop, dimming fuori dal riquadro e bordo evidenziato),
genera sottotitoli ASS con frasi intere, sintetizza voce e colonna sonora
deterministiche, normalizza a -16 LUFS e scrive `<out>.qa.json` con i 10
criteri automatici. La calibrazione del giudice (t1h, in er0s_harness) deve
dare >= 9 a questo esempio e 3 a `campagna-er0s-reel1.mp4` (avatar fisso,
schermate tagliate, sottotitoli spezzati, audio a -30 dB, nessun gancio/CTA).
Questo documento e l'esempio sono il riferimento per il template dei video di
marchio.

Prova del 18/12: render pieno 1080x1920 30 fps, 33,5 s (1005 frame), H.264 +
AAC, QA PASS su 10 criteri, -16,3 LUFS; prova a `--scale 0.25` 270x480 idem.
