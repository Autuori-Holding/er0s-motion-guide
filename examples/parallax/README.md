# Parallax 2.5D da strati RGBA

Esempio minimo del renderer in `tools/parallax_render.py`. Gli strati sono immagini PNG con canale alfa, tutte allineate al fotogramma di riferimento. La profondità `z` di ogni strato decide quanto si muove con la camera: più lo strato è vicino, più si sposta.

## Generare la scena di prova

```sh
python3 tools/parallax_demo.py /tmp/parallax-demo
cp examples/parallax/scene.json /tmp/parallax-demo/scene.json
```

Il generatore scrive quattro strati disegnati da zero (cielo, montagne, sole e prato, primo piano), un `reference.png` che è la composizione a camera ferma, e un `scene.json` uguale a quello in questa cartella.

## Renderizzare

```sh
python3 tools/parallax_render.py --config /tmp/parallax-demo/scene.json \
    --verify /tmp/parallax-demo/reference.png \
    --out /tmp/parallax-demo/parallax.mp4
```

La verifica ricompone l'immagine a camera ferma e la confronta con il riferimento. Le metriche di confronto vanno nel log. Sotto la soglia PSNR indicata (20 dB per default) il render non parte. Con strati allineati il PSNR atteso è alto, perché la ricomposizione a riposo deve restituire il riferimento.

Preset di camera disponibili: `push_in`, `pull_out`, `pan_drift`, `figure8_loop`, `aerial_roll`, `dolly_zoom`. Nel dolly zoom il soggetto resta della stessa misura schermo e lo sfondo si espande o si contrae. Il campo `ping_pong: true` fa andare e tornare i preset direzionali.

## Limiti noti

- Gli strati devono essere già allineati al riferimento. Nessun riallineamento automatico viene fatto qui: la generazione native RGBA (Nano Banana) e il riallineamento ECC restano fuori da questo strumento, come descritto in `docs/valutazione-repo-video-2026-12-15.md`.
- Con la camera in movimento i bordi degli strati scoprono il vuoto. Gli strati vanno generati più larghi del fotogramma, con margine, oppure il bordo mostra la sbavatura del livello dietro.
- Servono Python 3 con numpy e ffmpeg in PATH. Nessun altro pacchetto.

## Controlli integrati

```sh
python3 tools/parallax_render.py --self-test
```

Verifica scrittura e lettura PNG, composizione a camera ferma contro il calcolo alfa atteso, chiusura del loop figure8, focale del dolly zoom e metriche su immagini identiche.
