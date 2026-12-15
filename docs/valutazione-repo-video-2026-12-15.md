# Valutazione repo video per er0s-motion-guide, 15 dicembre 2026

Metodo: ho letto README, SKILL.md, liste dei file, package.json e requirements dei quattro repo tramite le API GitHub. Nessun codice di quei repo è stato installato o eseguito su questo PC. I numeri qui sotto sono quelli dichiarati dai README o letti dall'API il 15/12. Vanno trattati come dichiarazioni degli autori, in attesa di una prova nostra.

## Sintesi

| Repo | Che cosa è | Dimensione | Dipendenze | Aggancio con motion-guide | Verdetto |
| --- | --- | --- | --- | --- | --- |
| doorlessai/explainer-video | 132 modelli Three.js e Canvas che imitano canali YouTube come Vox e Kurzgesagt, con render MP4 e controllo automatico delle sovrapposizioni | 787 file, circa 118 MB di albero di lavoro | Node, three, playwright-core | Motore diverso dal nostro: pagine HTML contro il nostro Rust e wgpu. Utile per video finali di divulgazione, in parallelo al blocking | Da provare come strumento separato, con un solo modello. Nessuna fusione nel codice Rust |
| maobao-ai/banana3-25d-parallax | Una immagine piatta diventa video 2.5D a 60 fps: separazione in 3-6 strati RGBA, allineamento ECC, ricucitura dei pixel originali, sei movimenti di camera | 12 file, circa 2,3 MB | Python, Pillow, numpy, opencv-python, ffmpeg. La separazione degli strati chiede Nano Banana 3 dentro Antigravity | motion-guide muove già una camera vera in 3D. Qui il valore è la ricucitura con verifica SSIM e il preset dolly zoom | Tenere come riferimento di progetto. Il passo di separazione è bloccato fuori da Antigravity |
| zhenbai123/GPT-code-video-skills | Indice di 662 skill video open source in 10 categorie, con un manuale per scomporre i video di riferimento e due script Python senza dipendenze | 22 file, circa 0,9 MB | Solo Python 3 e ffmpeg per gli script inclusi | Il nostro ingest taglia e analizza già i video. Manca lo storyboard visivo e l'analisi dell'audio | Il migliore dei quattro per questo repo. Portare le idee dello script di analisi nel nostro ingest |
| walidboulanouar/freefall | Agente vocale e dello schermo per macOS: parli, lui clicca. Brain Python, app Swift, server MCP | Circa 160 file, 6,6 MB | macOS 14 o superiore, Python 3.11 o uv | Su questo PC Linux l'app non gira. Il nostro MCP esiste già | Scartare per motion-guide. Resta una idea utile sul cancello di sicurezza MCP, scritta sotto |

## doorlessai/explainer-video

Il repo dichiara 132 scene deterministiche in HTML, Canvas e Three.js, voce con edge-tts, effetti sonori procedurali, sottotitoli e uscita 1080p in 16:9 o 9:16. Il controllo readcheck misura sovrapposizioni e testi tagliati prima del render finale. La licenza è MIT. Le stelle lette il 15/12 sono 1274, con creazione il 6 dicembre 2026.

Da prendere, come idee da portare nel nostro flusso di lavoro:

- Il controllo automatico delle sovrapposizioni tra testi e oggetti, da affiancare al nostro controllo di inquadratura e occlusione in shotqa.rs.
- Il catalogo di stili come riferimento visivo quando scriviamo un brief per AutCir, tenendo il nostro motore Rust per il blocking e lo storyboard.

Da lasciare fuori, per ora:

- Il motore intero dentro questo repo. Sarebbe un secondo sistema di render da mantenere, con Node e un browser senza finestre in più.
- L'installazione come skill in ~/.agents/skills. Serve una prova con un modello solo e un render vero, prima di chiedere il via libera per uno strumento nuovo.

## maobao-ai/banana3-25d-parallax

Il flusso è chiaro e ben documentato: analisi della profondità, prompt salvati in prompts.md e prompts.json, strati RGBA generati a lotti da al massimo tre chiamate, allineamento ECC, ricucitura dei pixel originali sugli strati in primo piano, rapporto SSIM con mappa di calore delle differenze, poi render multi-processo con sei preset di camera. Il README dichiara SSIM del soggetto da 0,81 a 0,9685 dopo la ricucitura e un render 6,3 volte più veloce dopo il multi-processo. Sono numeri dell'autore, su un caso solo. Licenza MIT, repo creato il 9 dicembre 2026.

Da prendere, come disegno da riusare nel nostro codice:

- La ricucitura dei pixel originali con verifica quantitativa, prima del render. Nel nostro loop reproduce calcoliamo già SSIM dopo il render: spostare una verifica simile prima costerebbe meno.
- Il preset dolly zoom, assente dai nostri movimenti di camera e utile per i primi piani con tensione.

Da lasciare fuori, per ora:

- La generazione degli strati con Nano Banana 3. Quello strumento vive dentro Antigravity e qui non è disponibile come tool verificato.
- Il render a carte piatte come sostituto del nostro 3D. Per le tavole disegnate resta utile, ma il nostro motore resta la strada principale.

## zhenbai123/GPT-code-video-skills

Questo repo non porta un motore nuovo. Porta un indice: 662 skill censite con categoria, stelle, licenza e un giudizio di sicurezza, 640 SAFE e 22 CAUTION secondo il catalogo con data 11 dicembre 2026. Porta anche lo script reverse_video_probe.py, che con ffmpeg e la sola libreria standard produce storyboard del film, tre fotogrammi per inquadratura, misure di loudness e silenzi audio, e uno scheletro VIDEO.md per il ragionamento sul contenuto. Licenza MIT, repo creato il 12 dicembre 2026.

Da prendere, con una modifica mirata al nostro ingest:

- Storyboard in una immagine e strisce di tre fotogrammi per shot, da aggiungere a --ingest come uscite visive accanto al JSON attuale.
- Analisi dell'audio con loudness e intervalli di silenzio, assente dal nostro ingest e utile per girare intorno a un parlato esistente.

Da lasciare fuori, per ora:

- Il catalogo JSON intero dentro questo repo. È una fotografia del 11 dicembre e invecchia in fretta, con collegamenti a repo altrui.
- L'installazione della skill video-code-studio come router generale. Qui abbiamo già HyperFrames e le skill dei progetti video, e un router in cinese e inglese va provato sul campo prima di occupare spazio nel catalogo locale.

## walidboulanouar/freefall

Freefall è un agente per macOS 14 o superiore: microfono push-to-talk, cattura dello schermo, un modello pianificatore, un modello veloce per i giudizi brevi, e un cancello di sicurezza che chiede conferma prima di invii, cancellazioni, pagamenti e password. Ha anche un server MCP con gli stessi controlli. Su Linux e Windows il README dice che per ora non c'è nulla. Il repo è stato creato il 15 dicembre 2026, il giorno stesso di questa valutazione, con 1512 stelle lette dall'API.

Per motion-guide il verdetto è scarto, con una sola nota da conservare: quando il nostro MCP avrà strumenti che scrivono o cancellano file, il loro cancello di conferma e la loro modalità di prova a secco sono il disegno giusto da copiare. Oggi i nostri strumenti MCP rendono, descrivono e confrontano. Il rischio è basso e un cancello pesante rallenterebbe il lavoro senza protezione reale.

## Azioni proposte, in ordine

1. Portare storyboard, strisce di tre fotogrammi e misure audio nel nostro --ingest, come uscite opzionali accanto al JSON. È il guadagno più concreto dei quattro repo e riusa ffmpeg, che abbiamo già.
2. Provare explainer-video come strumento separato, con un modello solo e un render completo guardato a schermo. Decidere dopo quella prova se installarlo nelle skill locali.
3. Tenere banana3-25d-parallax come riferimento per la verifica prima del render e per il preset dolly zoom, senza installare nulla finché la generazione degli strati non è disponibile qui.
4. Non fare nulla con freefall su questo PC. Riprendere solo l'idea del cancello di sicurezza se il nostro MCP acquista strumenti distruttivi.

## Avviso sui numeri

Tutti e quattro i repo sono nati tra il 6 e il 15 dicembre 2026 e hanno raccolto tra 865 e 1512 stelle in pochi giorni. È una velocità rara e coerente con una ondata di lanci coordinati. Le misure di qualità e velocità nei README non sono state replicate qui. Prima di adottare uno di questi strumenti, la prova minima è una installazione isolata, un giro completo su un caso nostro, e il confronto con una uscita del nostro motore sugli stessi fotogrammi.
