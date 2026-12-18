# Licenze, provenienza e blocco commerciale

Stato: **audit tecnico del 18 dicembre 2026, decisione legale ancora aperta**.
Questo documento non e' un parere legale: mappa i fatti del repository, indica
il conflitto da risolvere e le opzioni per chiudere il gate. La release
commerciale resta bloccata finche' il titolare non sceglie e firma una delle
opzioni.

## Licenza dichiarata oggi

- `Cargo.toml`: `license = "MIT"`.
- `LICENSE`: MIT, copyright 2026 Chase AI (cpp-motion-guide originale) e
  autori del port Rust.
- I moduli nativi del motore, CLI, Project IR, renderer, MCP e test scritti in
  questo repository non derivano da CozyClay.

## Porzioni derivate da CozyClay (AGPL-3.0-or-later)

Sorgente studiato: `https://github.com/HaD0Yun/CozyClay` al commit
`ea8f5ff4eda043c8a7aeda7dee7b4ef34a6537de` (v3.3.10), licenza
**AGPL-3.0-or-later**. La mappa completa dei moduli e' in
`docs/COZYCLAY-REVERSE.md`.

| File / area | Origine CozyClay | Tipo |
| --- | --- | --- |
| `src/cozy.rs` | `blurmove-ref.js`, `render-passes.js`, `export-workspace.js`, `offscreen-export.js`, `stage-startup-defaults.js`, `export-frame-size.js`, `scenes.js`, `shot.js`, `keyframe-pack.js`, `usd-camera.js`, `ai-reference-*.js`, `camera-move.js`, `studio-export-framing.js`, `otio.js`, `tool-handlers.mjs` | Port Rust dichiarato nel file |
| `src/motion3.rs` | `src/motion3/compiler/{math,skeleton,channels,pose,limbs}.js`, `src/motion3/take.js`, `src/motion3/rigs/*.json` | Port Rust dichiarato nel file |
| `src/shots.rs`, `src/packs.rs`, `src/cli.rs`, `src/mcp.rs` | funzioni e tool derivati dai moduli sopra (`--pack`, `--take`, `--usd`, `--otio`, `--shot-packs`, `--aspect`, fatti `--describe`, tool MCP `export_usd`, `export_otio`, `compile_take`) | Integrazione del port |

Verifica: `grep -rn "CozyClay" src docs` e il commit `4cd40d9` (unificazione,
18/12) che ha importato `cozy.rs` e `motion3.rs` in `main`.

## Analisi di compatibilita'

AGPL-3.0-or-later e' una licenza copyleft forte: se questi file sono un'opera
derivata del sorgente AGPL, distribuire il binario combinato solo sotto MIT
non rispetta gli obblighi AGPL (testo della licenza, notice di modifica,
sorgente completo dell'opera combinata e diritti garantiti agli utenti). La
coesistenza di file MIT e file AGPL in un unico eseguibile non rende il
complesso MIT. Il rischio riguarda ogni distribuzione del binario che include
`cozy.rs`/`motion3.rs`, inclusa la release `v0.5.0` (che dichiara MIT).

## Opzioni per chiudere il gate

| Opzione | Effetto | Costo / rischi |
| --- | --- | --- |
| A. Rilicenziare l'intero progetto in AGPL-3.0-or-later | Conformita' piena con il sorgente CozyClay, con attribuzione e sorgente pubblico | Decisione del titolare; cambia le condizioni per chi usa il binario in prodotti proprietari |
| B. Rimuovere o riscrivere le parti derivate con codice indipendente | Il progetto torna distribuibile sotto MIT senza codice AGPL | Serve remove/feature gate + riscrittura clean-room verificata da test, senza riusare il sorgente AGPL |
| C. Ottenere un permesso scritto dal detentore dei diritti CozyClay | Permette di mantenere MIT per le porzioni concesse | Serve accordo esplicito, documentato qui |

Fino alla scelta: niente nuova release commerciale; i prossimi tag restano
candidati interni. Questa PR non cambia la licenza ne' rimuove funzionalita'.

## Altre dipendenze e binari esterni

- `sculta` (binario separato v0.4.7, GPL-3.0-or-later): il pacchetto di
  release lo affianca come processo separato, non linkato. Distribuendo il
  binario va allegato il testo GPL e l'offerta di sorgente del progetto Sculta.
- Blender MCP, Unreal MCP, MCPFS: processi esterni opzionali, non inclusi nel
  repository; restano soggetti alle proprie licenze (vedi
  `docs/MCP-INTEGRATIONS.md`).
- `wgpu`, `serde`, `serde_json`, `pollster`: dipendenze crate con licenze
  MIT/Apache-2.0 compatibili con MIT; l'elenco esatto e' in `Cargo.lock`.
- BoneDry (MIT, `wrong-nebula/bonedry`): strumento esterno non incluso nel
  pacchetto.

## Contratti di provenienza nel codice

`src/provenance.rs` definisce `CommercialUse` (`allowed`,
`allowed_with_attribution`, `non_commercial_only`, `unknown`, `blocked`) e
`ReferenceItem`; `src/assets.rs` estende il registro v1 con `author`, `source`,
`commercial_use` e `license_url`. `--commercial` (CLI) e `commercial: true`
(MCP) bloccano l'export se un asset dichiara `unknown` o uno stato non
commerciale. `scripts/openverse.py` interroga Openverse solo su richiesta, con
filtro licenze commercial-safe di default, e non scarica file; il core non fa
chiamate di rete.
