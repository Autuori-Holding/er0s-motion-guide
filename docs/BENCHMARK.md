# Benchmark: Spacetime Art, from a cloud to a black hole

Stato: **beta dal 15 dicembre 2026**. Questo benchmark è il criterio di accettazione dichiarato nel README. La app si dice in beta perché questa ricreazione gira completa senza errori e segue il riferimento fase per fase. Se una modifica futura rompe questo render o ne sposta la struttura, la beta va ricontrollata prima di dichiararla di nuovo.

## Riferimento

| Campo | Valore |
| --- | --- |
| File | `Spacetime Art — From a Cloud to a Black Hole 🌌 [640p].mp4` |
| SHA-256 | `9fa9813e8522df280647f4ed0599f8e658da2424784dcadcccdb5b64dd0c26b3` |
| Formato | verticale 360x640, 30 fps, 2304 fotogrammi, 76,8 s, H.264 più AAC |
| Tagli rilevati da `--ingest` | 26,75 s e 33,25 s |
| Audio misurato | presente, volume medio -16,0 dB, massimo -1,2 dB, nessun silenzio sopra mezzo secondo |

Palette misurate sul riferimento: shot 1 `#2b3447` con luma 71,5, shot 2 `#182235` con luma 43,2, shot 3 `#0b182a` con luma 51,2.

## La nostra ricreazione

Film: `spacetime-benchmark`, in `src/films/spacetime_benchmark.rs`. Titoli bruciati da `assets/spacetime-benchmark.srt`. Colonna sonora dalla nostra sintesi deterministica con `--score`, niente audio del riferimento.

```sh
cargo run --release -- spacetime-benchmark --size 360x640 \
    --subtitles assets/spacetime-benchmark.srt --score \
    --out renders/spacetime-benchmark.mp4
```

Uscita verificata il 15/12: 2306 fotogrammi a 30 fps, 360x640, 76,87 s, renderer GPU Vulkan, encoder libx264 più AAC della sintesi. SHA-256 del file prodotto in quella prova: `d2b533b94118ceb57d9348a17110b537681cb55c7e7f4489e61bc54792ad7d2d`. Il file MP4 non sta nel repo, sta in `renders/`. I fotogrammi fermi sotto stanno nel repo.

L'ingest sulla nostra uscita legge un solo shot lungo (i nostri due tagli a 26,75 e 33,25 secondi hanno differenza media sotto la soglia dei tagli), palette `#283852` con luma 54,8, audio presente con medio -19,8 dB e nessun silenzio. La lista shot del film ha i due tagli agli stessi tempi del riferimento, per costruzione.

## Fasi, con gli stessi tempi del riferimento

| Tempo | Riferimento | Nostra ricreazione |
| --- | --- | --- |
| 0-3 s | griglia che si infossa, sole rosso piccolo, titolo sul mass bends spacetime | griglia con fossetta, ember rosso piccolo, stesso titolo in sottotitolo |
| 3-10 s | il sole si accende, il gas lasciato si dispone a disco | accensione con `smooth` su raggio e colore, nuvola di particelle che si appiattisce in disco |
| 10-26 s | anelli del disco e pianeti che crescono, da Giove a Venere ed Earth | sei anelli di densità nel disco, sette pianeti che compaiono ai tempi delle etichette, Saturno con anello di particelle |
| 26,75-33,25 s | collisione: nucleo luminoso, pianeta blu, corrente di detriti | sfera luminosa più pianeta blu tangente, anello di scintille, corrente su bezier che sale a sinistra e cade a destra |
| 33,25-42 s | pianeti in orbita con scie, titoli su cadere sempre | orbite con scie di particelle e anelli punteggiati, polvere del disco ridotta quasi a zero |
| 42-58 s | zoom indietro a galassia a spirale, archi observed e predicted | camera che sale e si allontana, disco con shear a due bracci, quattro archi con marcatori bianchi e arancio fermi a sud |
| 58-66 s | Sagittarius A*: buco nero con anello di accrescimento | sfera nera pura, anello inclinato di 120 particelle calde, tre corpi veloci con scie corte |
| 66-70 s | una stella viene strappata in una corrente | stella che si avvicina e si stringe, 160 particelle in spirale logaritmica verso il centro |
| 70-76,8 s | una nuvola collassa di nuovo, poi un nuovo sole nella nebbia | disco che ritorna con fattore 0,8, cielo che schiarisce, sole piccolo che rinasce |

## Confronto fotogrammi

Le griglie temporali a un fotogramma ogni quattro secondi sono state confrontate cella per cella, venti celle contro venti. Ogni fase cade nella stessa cella, con lo stesso soggetto dominante al centro e la stessa direzione di camera. I tre fermi qui sotto sono gli stessi istanti del riferimento.

| Istante | Riferimento | Nostra uscita |
| --- | --- | --- |
| 14 s | `benchmark/ref-14s.png` | `benchmark/ours-14s.png` |
| 30 s | `benchmark/ref-30s.png` | `benchmark/ours-30s.png` |
| 63 s | `benchmark/ref-63s.png` | `benchmark/ours-63s.png` |

## Differenze note, dichiarate

Il motore è un rasterizzatore di primitive piatte. Il riferimento usa volumetrie, alone e particelle con bagliore. Le nostre particelle sono palline ombreggiate, più grossolane a guardare da vicino.

I titoli del riferimento sono disegnati in alto e al centro, con la scritta SPACETIME sempre presente. I nostri sono sottotitoli SRT bruciati in basso, ai tempi giusti ma senza collegamento ai pianeti e senza la scritta fissa in alto.

Le dissolvenze del riferimento diventano tagli netti ai due tempi dei tagli rilevati. Dentro ogni shot le transizioni di fase sono continue nel tempo, come nel riferimento.

La griglia del riferimento è fatta di linee sottili su fondo quasi nero. La nostra è una scacchiera a contrasto basso su un piano infossato, perché il motore non ha texture. Nella fase del buco nero lo sfondo si scurisce per avvicinarsi.

La musica del riferimento non è riusata. La nostra traccia è la sintesi deterministica di `--score`, continua come quella originale ma con timbro diverso.

## Difetto del motore trovato dal benchmark

Le sfere disegnate da `Scene::ball` erano bucherellate: una sola triangolazione per quad e una degenere nella metà bassa lasciavano diamanti vuoti, visibili sul sole come macchie scure casuali. Il benchmark ha forzato la diagnosi, con ingrandimento del fotogramma. La sfera ora emette due triangoli per quad su anelli fissi in stack, senza allocazioni, e due test in `src/scene.rs` verificano conteggio triangoli e area della superficie a 4 e a 8 segmenti. Tutti gli altri film beneficiano della correzione.

## Criterio beta

La beta è dichiarata con queste prove, tutte del 15 dicembre 2026: render completo nativo senza errori in 42 secondi di GPU, griglie temporali confrontate cella per cella, `cargo test` a 81 verdi con GPU e 78 senza, controlli WASM verdi in entrambe le configurazioni di feature, CI di GitHub verde sul ramo.

Se una modifica futura cambia i tempi delle fasi, rompe il render completo, o fa cadere i test, questo documento va aggiornato con una nuova prova prima di ridichiarare la beta.
