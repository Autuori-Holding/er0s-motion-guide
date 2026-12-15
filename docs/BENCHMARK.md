# Benchmark: Spacetime Art, from a cloud to a black hole

Stato: **beta dal 15 dicembre 2026, ridichiarata dopo il voto 2**. Il primo tentativo prendeva 2 perché la resa visiva era grossolana. Questo documento elenca le correzioni fatte e le prove rifatte sul codice finale. Se una modifica futura rompe il render o sposta le fasi, la beta va ricontrollata prima di dichiararla di nuovo.

## Riferimento

| Campo | Valore |
| --- | --- |
| File | `Spacetime Art — From a Cloud to a Black Hole 🌌 [640p].mp4` |
| SHA-256 | `9fa9813e8522df280647f4ed0599f8e658da2424784dcadcccdb5b64dd0c26b3` |
| Formato | verticale 360x640, 30 fps, 2304 fotogrammi, 76,8 s, H.264 più AAC |
| Tagli rilevati da `--ingest` | 26,75 s e 33,25 s |
| Audio misurato | presente, volume medio -16,0 dB, massimo -1,2 dB, nessun silenzio sopra mezzo secondo |

Palette misurate sul riferimento: shot 1 `#2b3447` con luma 71,5, shot 2 `#182235` con luma 43,2, shot 3 `#0b182a` con luma 51,2.

## Correzioni dopo il voto 2

Nebbia e alone non sono più nuvole di quadratini opachi. Ora sono dischi ellittici concentrici sfumati, con sopra una grana da un pixel, e l'alone solare sfuma nel colore della foschia invece di stampare un cupolone chiaro.

I titoli sono in `assets/spacetime-benchmark.ass`, con la stessa misura del riferimento: Title 22, Mid 17, Small 13, wordmark SPACETIME 12, Box 19. Il wordmark resta in alto per tutto il film. Il trattino lungo è stato tolto.

La griglia è fatta di linee sottili curve su un piano infossato. La scacchiera a contrasto basso non c'è più.

La galassia ha quattro bracci con avvolgimenti diversi per particella. Il buco nero è più grande, con anello fotonico bianco e arco caldo sotto l'ombra. La collisione ha la Terra più piccola, con macchie di terra, e il pennacchio ancorato al punto di impatto.

## La nostra ricreazione

Film: `spacetime-benchmark`, in `src/films/spacetime_benchmark.rs`. Titoli bruciati dall'ASS, stile `cosmic`, colonna sonora dalla sintesi deterministica con `--score`. L'audio del riferimento non è riusato.

```sh
cargo run --release -- spacetime-benchmark --size 360x640 --style cosmic \
    --subtitles assets/spacetime-benchmark.ass --score \
    --out renders/spacetime-benchmark.mp4
```

Uscita verificata il 15/12 sul codice finale: 2306 fotogrammi a 30 fps, 360x640, 76,87 s, renderer GPU Vulkan su RTX 5060, encoder libx264 più AAC, export in 71,9 s. SHA-256 del file: `8e2e02f6100b715eff73b5263e533b3dcd630cfb6a2bbdf4415dfd50484f79d5`. Due render dello stesso codice hanno dato lo stesso SHA. Il file MP4 non sta nel repo, sta in `renders/`. I fotogrammi fermi sotto stanno nel repo.

L'ingest sulla nostra uscita legge due tagli, a 26,75 s e 75,5 s. Palette `#394458` con luma 75,0 sul primo shot, `#1a2436` con luma 55,4 dal secondo. Audio presente, medio -19,8 dB, massimo -10,2 dB, nessun silenzio.

## Fasi, con gli stessi tempi del riferimento

| Tempo | Riferimento | Nostra ricreazione |
| --- | --- | --- |
| 0-3 s | griglia che si infossa, sole rosso piccolo, titolo sul mass bends spacetime | griglia a linee curve con fossetta, ember rosso piccolo, stesso titolo |
| 3-10 s | il sole si accende, il gas lasciato si dispone a disco | accensione con `smooth` su raggio e colore, alone caldo che sfuma nella nebbia, particelle che si appiattiscono in disco |
| 10-26 s | anelli del disco e pianeti che crescono, da Giove a Venere ed Earth | sei anelli di densità, sette pianeti ai tempi delle etichette, Saturno con anello di particelle |
| 26,75-33,25 s | collisione: nucleo luminoso, pianeta blu, corrente di detriti | Terra con macchie di terra, pennacchio caldo ancorato all'impatto, corrente di detriti, Luna |
| 33,25-42 s | pianeti in orbita con scie, titoli sul cadere sempre | orbite con scie di particelle e anelli punteggiati |
| 42-58 s | zoom indietro a galassia a spirale, archi observed e predicted | camera che sale, galassia a quattro bracci, archi con marcatori bianchi e arancio |
| 58-66 s | Sagittarius A*: buco nero con anello di accrescimento | ombra nera più grande, anello fotonico bianco, arco caldo sotto, archi lensati verticali |
| 66-70 s | una stella viene strappata in una corrente | stella che si avvicina e si stringe, corrente di particelle verso il centro |
| 70-76,8 s | una nuvola collassa di nuovo, poi un nuovo sole nella nebbia | disco che ritorna, cielo che schiarisce, sole piccolo che rinasce e loop sui primi 1,3 s |

## Confronto fotogrammi

I tre fermi sono gli stessi istanti del riferimento. Titoli, palette e soggetto dominante sono stati confrontati a vista il 15/12 sul render finale.

| Istante | Riferimento | Nostra uscita |
| --- | --- | --- |
| 14 s | `benchmark/ref-14s.png` | `benchmark/ours-14s.png` |
| 30 s | `benchmark/ref-30s.png` | `benchmark/ours-30s.png` |
| 63 s | `benchmark/ref-63s.png` | `benchmark/ours-63s.png` |

A 14 s il titolo ha la stessa larghezza del riferimento, il sole ha l'alone caldo e il disco è di particelle fini. A 30 s il titolo coincide, la Terra è più piccola e il pennacchio parte dal punto di impatto. A 63 s il buco nero ha l'ombra grande, l'anello bianco e l'arco caldo.

## Differenze note, dichiarate

Il motore è un rasterizzatore di primitive piatte. Il riferimento usa volumetrie e bagliori continui. I nostri aloni sono dischi sfumati più grana, non veri volumetrici.

La galassia resta più regolare della spirale flocculenta del riferimento. Il pennacchio della collisione è una nuvola di particelle, non un'eruzione continua. Gli archi lensati del buco nero sono accennati, non pieni come nel riferimento.

Il taglio a 33,25 s da noi è una transizione continua, quindi l'ingest legge i tagli a 26,75 s e 75,5 s. Il secondo shot è più chiaro del riferimento: luma 55,4 contro 43,2. Il primo shot è vicino: 75,0 contro 71,5.

I titoli sono disegnati con `libass` sull'ASS. Il riferimento ha la stessa impostazione, con la scritta SPACETIME fissa in alto.

La musica del riferimento non è riusata. La nostra traccia è la sintesi deterministica di `--score`, continua come quella originale ma con timbro diverso.

## Difetto del motore trovato dal benchmark

Le sfere disegnate da `Scene::ball` erano bucherellate: una sola triangolazione per quad e una degenere nella metà bassa lasciavano diamanti vuoti, visibili sul sole come macchie scure casuali. Il benchmark ha forzato la diagnosi, con ingrandimento del fotogramma. La sfera ora emette due triangoli per quad su anelli fissi in stack, senza allocazioni, e due test in `src/scene.rs` verificano conteggio triangoli e area della superficie a 4 e a 8 segmenti. Tutti gli altri film beneficiano della correzione.

## Criterio beta

La beta è ridichiarata con queste prove, tutte del 15 dicembre 2026 sul codice finale: render completo nativo senza errori in 71,9 secondi di GPU, SHA-256 `8e2e02f6` stabile su due render, ingest con tagli e palette misurati, tre fotogrammi confrontati col riferimento, `cargo fmt --check` pulito, `cargo clippy --all-targets` senza avvisi, `cargo test` a 81 verdi con GPU e 78 senza.

Se una modifica futura cambia i tempi delle fasi, rompe il render completo, o fa cadere i test, questo documento va aggiornato con una nuova prova prima di ridichiarare la beta.
