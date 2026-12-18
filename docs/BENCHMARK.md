# Benchmark: Spacetime Art, from a cloud to a black hole

Stato: **beta non dichiarata**. Il 15 dicembre il titolare ha dato **voto 4** al render con SHA `8e2e02f6` e ha indicato come debole tutto l'impianto: disco e sole, collisione, galassia, buco nero, luce e materia, titoli. La richiesta è tornata in corso. Sotto ci sono le correzioni del secondo giro e le misure del render nuovo. La beta si dichiara solo dopo un voto alto del titolare.

## Riferimento

| Campo | Valore |
| --- | --- |
| File | `Spacetime Art — From a Cloud to a Black Hole 🌌 [640p].mp4` |
| SHA-256 | `9fa9813e8522df280647f4ed0599f8e658da2424784dcadcccdb5b64dd0c26b3` |
| Formato | verticale 360x640, 30 fps, 2304 fotogrammi, 76,8 s, H.264 più AAC |
| Tagli rilevati da `--ingest` | 26,75 s e 33,25 s |
| Audio misurato | presente, volume medio -16,0 dB, massimo -1,2 dB, nessun silenzio sopra mezzo secondo |

Palette misurate sul riferimento: shot 1 `#2b3447` con luma 71,5, shot 2 `#182235` con luma 43,2, shot 3 `#0b182a` con luma 51,2.

## Perché il 4

Il motore disegna particelle e primitive piatte. Il riferimento ha luce volumetrica: foschia continua, aloni che sfumano, materia che si compenetra. Nel nostro render i puntini restano puntini, i bordi dei dischi sfumati si vedono e la foschia è un velo piatto. Il voto 4 dice che la somiglianza di fase non basta se la materia non è credibile.

## Correzioni del secondo giro

Il grado `cosmic` ora sfoca di un pixel prima del contrasto e del bloom. I puntini diventano grana fine e la scena legge come ripresa, non come grafico.

L'alone solare sfuma nel colore della nebbia. I titoli sono in `assets/spacetime-benchmark.ass` con le misure del riferimento: Title 22, Mid 17, Small 13, wordmark 12, Box 19. Il trattino lungo non c'è.

La tavolozza del primo shot è più scura, la galassia è più piccola con il nucleo più netto, la griglia è più discreta, il sole è un disco emissivo e non una sfera ombreggiata.

Il disco ha più particelle di anello, più grandi e più calde, e la polvere di fondo più spenta. Il cielo del primo shot non è più lavato dalla nebbia in alto.

## Sesto giro, motore (16 dicembre)

Il pass di post-produzione ora gira dentro la GPU, in `src/post.wgsl`: bloom a soglia con un anello largo e nebbia di profondità letta dal buffer di profondità. Flag nuovi: `--bloom`, `--bloom-threshold`, `--bloom-radius`, `--fog`. Il pass prima falliva su tre errori di validazione wgpu (uniform dichiarato senza `var<uniform>`, texture colore senza `TEXTURE_BINDING`, bind group con quattro binding su un layout vuoto). Il render cadeva sulla CPU senza dirlo. Corretti, ora il renderer stampa `gpu`.

Le facce emissive hanno un pass di overlay (`OVERLAY = 14`, `src/scene.rs`): si disegnano per ultime, senza test di profondità, e scrivono una profondità vicina. Il sole non viene più tagliato dal disco.

Il disco protoplanetario usa 160mila particelle su 13 anelli con jitter di 0,045 unità. La galassia è fatta di tre strati: disco diffuso, quattro bracci, nucleo caldo con disco pieno. Il `glow` esterno dipingeva un disco opaco color sfondo davanti alla galassia e la svuotava: tolto. Il buco nero ha banda inclinata con beaming, ombra nera piatta, anello fotonico e arco lensato sopra.

Preset nuovo `radente`: verticale 1080x1920 a 30 fps con la camera abbassata a terra (`render::set_graze(0.85)`), per i piani radenti da reel. Prova a 28 s: due pianeti all'altezza dell'occhio, griglia di fondo, nessun taglio. Anche `--preset all` lo include.

`--ingest` ora scrive una `description` per ogni shot nel report JSON e in VIDEO.md: movimento, soggetti con posizione in metri, profondità, confidenza, luma e palette principale. Provato su una clip di 12 s del riferimento: sei soggetti, `pos=(0.04, 2.14, 6.23)m depth=3.9m`.

### Misure

| Prova | Esito |
| --- | --- |
| Render completo con bloom e nebbia | 2306 fotogrammi, 184,90 s su GPU Vulkan, 720x1280 ridotti a 360x640, 76,87 s |
| Pack completo | 2306 fotogrammi, 420,21 s, zip 11.323.494 byte, SHA-256 `41d8ba9fbb6a51a8b057b434fbaa7ae8c92ed1d3537a5ca5d9d743c7f0d57ff0` |
| Pass misurati su 30 fotogrammi (`tools/bench_pass.sh`) | shaded 2,67 s (11,24 fps), ref 6,08 s (4,93 fps), clean 2,75 s (10,91 fps) |
| QA SSIM contro il riferimento (`tools/qa_ref.py`) | media 0,6785, minimo 0,5789 a 54,2 s, massimo 0,9008 |
| Dettaglio (varianza laplaciana, riferimento prima) | 12 s 1535→1073, 47 s 1613→1655, 54 s 2300→2245, 63 s 1267→1290, 75 s 1152→572 |
| Movimento (differenza media fra fotogrammi a 47 s) | riferimento 2,12, nostro 1,89 (prima 1,23) |
| SHA-256 del render | `0e2de919e1bccbdee72545c257a575dd5192f20a717c8fb4e18463cfcd157843` |

Il pack perde tempo nel pass `ref`, che sfoca ogni fotogramma e mette una griglia ogni quattro. Il box blur era un ciclo per pixel su 13 campioni: ora è a finestra scorrevole, con un test che lo confronta al vecchio risultato entro 0,001. Il pack è sceso da 1049,33 s a 382,49 s. Il resto è la catena `cosmic` di ffmpeg, che è il look voluto.

## Settimo giro, resa visiva (16 dicembre)

Correzioni dopo il confronto a otto fotogrammi contro il riferimento:

- Il primo piano del disco ora è dall'alto come nel riferimento (camera a 3,55 unità, prima 2,10), il disco riempie il fotogramma e due bracci stretti sostituiscono gli anelli larghi. Il jitter degli anelli è passato da 0,045 a 0,16 e la quota di particelle in anello dal 75% al 55%, così i vuoti sono solchi e non bande nere.
- L'alone del sole non si dipinge più con `soft_disc`: era una piastra opaca color fondo che spegneva stelle e polvere (visibile a 12 s e 33 s). Ora è un pulviscolo caldo di punti, spento nel primo piano del disco.
- Il buco nero è più stretto: disco da 0,90 a 1,95 raggi dell'ombra (prima 3,0), un solo arco lensato sottile sopra l'ombra al posto di due ellissi spesse.
- La chiusura è calda come il riferimento: cielo verso il beige, nube larga 2,35 unità con 9mila punti, camera più bassa. L'etichetta «NEW SUN» è stata tolta, resta solo «ANOTHER SUN BEGINS».
- La collisione è stata anticipata a 32,9 s con camera più larga e i pianeti già in posizione al taglio.

SSIM medio da 0,6835 a 0,6929, minimo da 0,5835 a 0,5957. Il punto peggiore resta 54,2 s: la galassia del riferimento è vista quasi di taglio, la nostra di faccia.

## Ottavo giro, texture e definizione (16 dicembre)

Ciro ha detto che il riferimento ha texture e animazioni leggibili, mentre il nostro sembra «riggato ma non definito». Misurato: la varianza laplaciana dei nostri fotogrammi era 2-4 volte sotto il riferimento e il movimento fra fotogrammi la metà.

- Disco da 160mila a 300mila particelle, più piccole (0,60 invece di 0,80), con sfarfallio per particella. Galassia: grana ingrandita (0,010-0,026 unità, prima 0,006-0,016, quindi sotto il pixel e spalmata in foschia), 46mila punti nei bracci, 1800 scintille bianche, nucleo meno piatto.
- Nebbia: la piastra liscia è scesa al 76% e la grana è passata da n/6 a n/3 con punti da 0,62 px.
- Sole a tre dischi graduati con 96 segmenti e alone ridotto; era un poligono piatto.
- Chiusura rifatta sul riferimento vero: cielo blu scuro, nube sul piano, etichetta «NEW SUN» ristabilita e «ANOTHER SUN BEGINS» più corta.
- Catena `cosmic`: gblur 1,0→0,45, unsharp 0,5→0,9, rumore 3→2.

La varianza laplaciana ora è pari o sopra il riferimento a 12, 47, 54, 63, 70 e 75 secondi. L'SSIM scende da 0,6929 a 0,6613 perché la grana cambia i pixel e la somiglianza per pixel non è più il metro giusto: il riferimento è più definito di quanto l'SSIM racconti. Il movimento resta sotto (1,23 contro 2,12) e va alzato nel prossimo giro.

## Nono giro, antialiasing e galassia in prospettiva (16 dicembre)

Il film aveva un limite di disegno, non di contenuto: i fotogrammi uscivano a 360x640 senza antialiasing, e la galassia era una piastra di punti rivolta alla camera, quindi sempre di faccia, mentre il riferimento la mostra coricata sul piano con i bracci in prospettiva.

- `--ss 2` (o 3): si disegna a 720x1280 e ffmpeg riduce a 360x640 con Lanczos prima della gradazione. Il testo resta nitido perché i sottotitoli si bruciano dopo la riduzione. Costo: 184,90 s contro 162,65 s.
- Galassia sul piano del mondo (X, Z), non sul piano della camera: 112mila punti nei quattro bracci con vento 10,5 e dispersione 0,34-0,64, alone da 52mila punti con bordo sfumato, nucleo caldo da 20mila punti, 4200 scintille da 1-2 px. Nucleo con alone `soft_disc` più largo e più caldo.
- Griglia più quieta (0,28 invece di 0,34) per lasciare leggere la galassia.

SSIM medio 0,6613 → 0,6785, minimo 0,5621 → 0,5789. Movimento a 47 s 1,23 → 1,89 contro 2,12 del riferimento. La definizione a 12 e 75 secondi scende (1073 e 572 contro 1535 e 1152) perché la riduzione toglie il rumore da un pixel: è antialiasing vero, non perdita di dettaglio.

Resta un divario di materia: il riferimento ha pulviscolo volumetrico e aloni morbidi, noi quadrati opachi. Le strade sono due: dare alpha alle particelle nel motore, oppure far renderizzare la scena a Blender headless (5.3 è installato) con materiali veri, motion blur, profondità di campo e volumetria.

## La nostra ricreazione

Film: `spacetime-benchmark`, in `src/films/spacetime_benchmark.rs`. Titoli bruciati dall'ASS, stile `cosmic`, colonna sonora dalla sintesi deterministica con `--score`. L'audio del riferimento non è riusato.

```sh
cargo run --release -- spacetime-benchmark --size 360x640 --style cosmic \
    --subtitles assets/spacetime-benchmark.ass --score \
    --out renders/spacetime-benchmark.mp4
```

Uscita del quinto giro, 16 dicembre: 2306 fotogrammi a 30 fps, 360x640, 76,87 s, renderer GPU Vulkan su RTX 5060, libx264 più AAC, export in 60,1 s, 26.159.671 byte. SHA-256: `d9f69a794d0884d48ad076cb5a0eb2e15075e811b44ce780e674cbbb89a7517b`. I giri precedenti hanno SHA `c9fe1857`, `229bfb4b`, `e26175a5` e `8e2e02f6`; il primo era risultato identico su due esecuzioni dello stesso codice.

## Post-produzione e consegna

Il render non è grezzo. `--style cosmic` fa, in quest'ordine: sfocatura di un pixel, contrasto, saturazione, bloom su due scale, vignetta, grana, nitidezza finale. I titoli sono bruciati da `libass` sull'ASS. La musica è la sintesi deterministica di `--score`, scritta anche in `renders/spacetime-benchmark.wav`; il mux è AAC mono a 44,1 kHz.

I materiali di consegna stanno accanto al film:

| Materiale | Percorso |
| --- | --- |
| Film finale | `renders/spacetime-benchmark.mp4` |
| Colonna sonora | `renders/spacetime-benchmark.wav` |
| Pack AI | `renders/spacetime-benchmark-ai-reference.zip` |
| Mappa camera | `renders/post/spacetime-benchmark-map.svg` |
| Timeline OTIO | `renders/post/spacetime-benchmark.otio` |
| Stills e contact sheet | `renders/stills/` |

Il pack contiene `reference.mp4` (offuscato di proposito), `prompt.txt`, `scene-facts.json` e `README.txt`. La timeline OTIO ha tre clip: Cloud to planets 802 frame, Collision 195, Orbits to black hole 1309.

Comandi:

```sh
./target/release/er0s-motion-guide spacetime-benchmark --size 360x640 --style cosmic \
    --subtitles assets/spacetime-benchmark.ass --score --out renders/spacetime-benchmark.mp4
./target/release/er0s-motion-guide spacetime-benchmark --size 360x640 --style cosmic \
    --pack --map renders/post/spacetime-benchmark-map.svg \
    --otio renders/post/spacetime-benchmark.otio --stills --contact-sheet
```

L'ingest sulla nostra uscita legge un taglio, a 75,5 s, luma media 46,4, colore dominante `#091726`. Audio presente, medio -19,8 dB, massimo -10,2 dB, nessun silenzio.

## Fasi, con gli stessi tempi del riferimento

| Tempo | Riferimento | Nostra ricreazione |
| --- | --- | --- |
| 0-3 s | camera radente sul piano, sole arancio piccolo, anelli concentrici scuri, titolo sul mass bends spacetime | camera radente, sole arancio con anelli concentrici chiari, stesso titolo |
| 3-10 s | il sole si accende, il gas lasciato si solleva e si dispone a disco | accensione con `smooth`, gas che si appiattisce in disco, anelli che si formano |
| 10-26 s | anelli del disco e pianeti che crescono, da Giove a Venere ed Earth | anelli di densità nel disco, sette pianeti ai tempi delle etichette, Saturno con anello |
| 26,75-33,25 s | collisione: nucleo luminoso, pianeta blu, corrente di detriti | Terra con macchie di terra, pennacchio caldo all'impatto, corrente di detriti, Luna |
| 33,25-42 s | pianeti in orbita con scie, titoli sul cadere sempre | orbite con scie di particelle e anelli punteggiati |
| 42-58 s | zoom indietro a galassia a spirale, archi observed e predicted | camera che sale, galassia a quattro bracci, archi con marcatori bianchi e arancio |
| 58-66 s | Sagittarius A*: buco nero con anello di accrescimento | ombra nera, anello fotonico bianco, arco caldo sotto, archi lensati verticali |
| 66-70 s | una stella viene strappata in una corrente | stella che si avvicina e si stringe, corrente di particelle verso il centro |
| 70-76,8 s | una nuvola collassa di nuovo, poi un nuovo sole nella nebbia | disco che ritorna, cielo che schiarisce, sole piccolo che rinasce e loop sui primi 1,3 s |

## Confronto fotogrammi

| Istante | Riferimento | Nostra uscita |
| --- | --- | --- |
| 3 s | `benchmark/ref-3s.png` | `benchmark/ours-3s.png` |
| 14 s | `benchmark/ref-14s.png` | `benchmark/ours-14s.png` |
| 30 s | `benchmark/ref-30s.png` | `benchmark/ours-30s.png` |
| 47 s | `benchmark/ref-47s.png` | `benchmark/ours-47s.png` |
| 63 s | `benchmark/ref-63s.png` | `benchmark/ours-63s.png` |

A 3 s la camera ora è radente come il riferimento, con il sole arancio e gli anelli concentrici; il nostro sole è più grande e gli anelli più chiari. A 14 s il titolo ha la stessa larghezza e il disco ha anelli netti, ma resta più chiaro e regolare del riferimento. A 30 s il titolo coincide e il pennacchio parte dall'impatto, ma la Terra resta una sfera liscia. A 47 s la galassia ha quattro bracci fini e un disco diffuso, ma resta più regolare e più fredda del riferimento. A 63 s il buco nero ha ombra e anello bianco, ma gli archi lensati sono solo accennati.

## Differenze note, dichiarate

L'apertura è radente come il riferimento, ma il nostro sole è più grande, gli anelli sono più regolari e chiari, e la nebbia in alto è meno nera. A 14 s Giove è piccolo e a sinistra come nel riferimento, ma il disco resta più chiaro. La galassia resta a quattro bracci regolari, con nucleo più piccolo e freddo del riferimento, che ha una spirale più ampia e flocculenta. A 47 s il riferimento mostra l'etichetta OBSERVED accanto agli archi, la nostra non c'è. La collisione ha un pennacchio di particelle, non un'eruzione continua. Il buco nero ha archi lensati accennati.

Le etichette dei pianeti sono nel file ASS a posizioni fisse, prese dal riferimento. I nostri pianeti si muovono su orbite diverse, quindi l'etichetta non sempre cade accanto al pianeta giusto. È un difetto noto, non ancora corretto.

Il taglio a 33,25 s da noi è una transizione continua, e il grado più morbido ha fatto sparire anche il taglio a 26,75 s dall'ingest. Resta quello del loop a 75,5 s.

La musica del riferimento non è riusata. La nostra traccia è la sintesi deterministica di `--score`.

## Difetto del motore trovato dal benchmark

Le sfere disegnate da `Scene::ball` erano bucherellate: una sola triangolazione per quad e una degenere nella metà bassa lasciavano diamanti vuoti, visibili sul sole come macchie scure casuali. Il benchmark ha forzato la diagnosi, con ingrandimento del fotogramma. La sfera ora emette due triangoli per quad su anelli fissi in stack, senza allocazioni, e due test in `src/scene.rs` verificano conteggio triangoli e area della superficie a 4 e a 8 segmenti. Tutti gli altri film beneficiano della correzione.

## Criterio

La beta si dichiara quando il titolare dà un voto alto a un render completo. Il 15 dicembre il voto è 4 e la beta resta non dichiarata.

Per salire oltre il 4 serve una nebbia volumetrica vera: foschia campionata lungo la vista, aloni che sommano luce senza coprire, materia con profondità. È un lavoro sul renderer, non un ritocco di palette.
