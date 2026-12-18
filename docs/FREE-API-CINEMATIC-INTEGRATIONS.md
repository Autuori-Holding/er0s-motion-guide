# EROS Motion: free API and open-service integration plan

**Status:** proposal for implementation, not an integration claim.  
**Target:** EROS Motion repository, Rust 2024 engine, CLI, Project IR, Asset Registry and stdio MCP.  
**Baseline:** current `main` and published `v0.5.0`.  
**Scope:** source discovery, reference ingestion, optional AI assistance, metadata and reproducible asset intake. The renderer and motion runtime remain native EROS components.

## 1. Product boundary

EROS Motion owns:
- Project IR, shot/action timing, camera and environment semantics.
- Deterministic scene evaluation and CPU/GPU rendering.
- GLB/glTF import, motion take compilation and exports.
- Asset provenance, content hashes, validation and local project files.
- MCP tools that expose engine-owned capabilities.

External services may supply:
- Searchable reference images, video, audio and metadata.
- Optional hosted inference or transcription.
- Publicly available datasets and catalog metadata.

External services must not become runtime dependencies for rendering. A render from an already prepared project must work offline.

## 2. Candidate services

The following are candidates, not promises of permanent free access. Before enabling a provider, verify its current official pricing, quotas, commercial-use terms, attribution rules, data retention and API version. A directory listing is discovery evidence only.

| Candidate | Intended use | Constraints / gate |
|---|---|---|
| [Openverse](https://openverse.org/) | Search openly licensed images and audio for visual/audio reference boards | License metadata must be retained per item; verify the source license, attribution and commercial permissions before use |
| [Pexels API](https://www.pexels.com/api/) | Stock photo/video reference search for moodboards and previs inspiration | API key, rate limits, attribution and platform-specific restrictions; never treat search results as redistributable production assets without checking terms |
| [Groq](https://console.groq.com/docs/overview) | Optional text/vision/audio inference where supported, e.g. brief parsing and transcription | Free quotas and available models change; require explicit opt-in and server-side secret storage |
| [OpenRouter](https://openrouter.ai/docs) | Optional model routing to models with a free tier | Free models have usage limits and availability can change; cost ceiling must be enforced |
| [Jina Reader](https://jina.ai/reader/) | Convert public reference pages into normalized text for research notes | Respect robots, source terms, privacy, rate limits and copyright; do not ingest private pages |
| [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) | Audio metadata lookup for a user-supplied track or sound reference | Identify client with User-Agent and respect service rate limits; metadata is not a music license |
| [Freesound](https://freesound.org/docs/api/) | Discover sound effects for a reference board | API access and licensing vary; free API access is not a blanket commercial-use grant; check each sound's license |
| [Wikimedia Commons](https://commons.wikimedia.org/wiki/Commons:API) | Discover public-domain and openly licensed visual references | License and attribution must be resolved at file level; obey API etiquette and caching guidance |

### Not approved as universal production dependencies

- Public Nominatim: unrelated to the core rendering workflow; its public endpoint has strict usage rules and must not be used as an unrestricted autocomplete backend.
- Open-Meteo free tier: not a general commercial-production API entitlement; use only for compliant reference experiments, not paid product functionality without the appropriate terms.
- Any provider offering only non-commercial free access: blocked from commercial deliverables unless a separate suitable license is obtained.

## 3. Use cases inside EROS Motion

### 3.1 Reference Board

Add a separate reference-board data model, not raw URLs embedded in shots.

Each reference record should store:
- Provider and provider item ID.
- Canonical source URL and retrieval timestamp.
- Media type, MIME type, dimensions/duration, file size.
- Creator/author and attribution text where supplied.
- SPDX identifier or original license URL, plus a normalized license decision.
- Whether commercial use, modification and redistribution are permitted or unknown.
- SHA-256 for any locally cached file.
- User intent: inspiration-only, approved project asset, or rejected.

Reference items default to **inspiration-only**. They must never be copied into release packages automatically.

### 3.2 AI-assisted shot breakdown

An optional provider may convert a user brief into a *proposal* containing:
- scene and shot descriptions;
- characters and dialogue candidates;
- camera/lens suggestions;
- action and duration suggestions;
- search phrases for references;
- uncertainties and unsupported assumptions.

The proposal must be converted into the existing Project IR and pass the existing server-side validation. The provider cannot directly mutate a project or trigger rendering.

### 3.3 Audio research

Use MusicBrainz for metadata and an explicitly configured audio provider for transcription. Freesound can be a discovery source only after a license check. EROS must not synthesize or distribute a soundtrack based on a metadata lookup alone.

### 3.4 Asset intake

A downloaded file passes a quarantine pipeline:
1. Validate HTTPS origin and allowlisted provider host.
2. Enforce byte, pixel, duration and decompression limits.
3. Detect actual MIME type from bytes, not file extension.
4. Calculate SHA-256.
5. Scan/parse in a constrained process.
6. Record provenance and license evidence.
7. Require explicit user approval before adding to the project's production asset registry.

Existing glTF/GLB importer caps and project-root confinement remain in force. External-buffer references must not escape the asset root.

## 4. Architecture

Implement a provider layer with no dependency from the renderer to HTTP clients.

Suggested module layout:
- `src/integrations/mod.rs`: feature registry and provider contract.
- `src/integrations/openverse.rs`: search and license metadata.
- `src/integrations/pexels.rs`: optional stock search.
- `src/integrations/jina.rs`: public-page extraction.
- `src/integrations/llm.rs`: optional structured inference adapter.
- `src/integrations/audio_metadata.rs`: MusicBrainz lookup.
- `src/reference.rs`: provider-neutral reference records.
- `src/reference_store.rs`: local persistence and content-addressed cache.
- `docs/INTEGRATIONS.md`: supported providers, terms and operational setup.

The exact module split must follow existing crate conventions after inspecting the current source tree. Do not create duplicate asset registries.

Provider contract requirements:
- Typed request/response structures.
- Explicit timeout and response-size limits.
- Retry only safe idempotent operations, with bounded exponential backoff and jitter.
- Per-provider rate limiter and cache.
- User-agent and attribution support.
- Structured error categories: disabled, unavailable, quota-exceeded, unauthorized, license-blocked, invalid-response, timeout.
- No silent fallback that changes licensing or incurs charges.

## 5. Configuration

All providers are disabled by default.

Configuration is read from environment variables or a local ignored config file. Never commit credentials.

Example names:
- `ER0S_PROVIDER_OPENVERSE_ENABLED`
- `ER0S_PROVIDER_PEXELS_ENABLED`
- `ER0S_PROVIDER_PEXELS_API_KEY`
- `ER0S_PROVIDER_GROQ_ENABLED`
- `ER0S_PROVIDER_GROQ_API_KEY`
- `ER0S_PROVIDER_OPENROUTER_ENABLED`
- `ER0S_PROVIDER_OPENROUTER_API_KEY`
- `ER0S_PROVIDER_JINA_ENABLED`

The names above are proposals, not currently implemented configuration keys. Secrets must never appear in logs, MCP output, command-line arguments, crash reports, fixture files or screenshots.

## 6. MCP and CLI integration

Do not expose an unrestricted generic HTTP proxy as an MCP tool.

Add narrow, auditable tools only after the provider modules and license model exist:
- `search_references`: returns metadata and license status, no file download by default.
- `get_reference_details`: resolves license/attribution/source metadata.
- `download_reference`: opt-in, allowlisted host, bounded size, quarantine only.
- `propose_shot_breakdown`: inference-only, returns a proposal and does not write Project IR.
- `approve_project_asset`: explicit local approval, validates file and updates registry.

Every write tool must preserve the existing `ER0S_MCP_ALLOW_WRITE=1` gate and project-root path confinement. Respect subprocess timeouts and do not leak credentials.

## 7. Implementation roadmap

### P0: provider and license foundations
- Write provider policy, config parsing and typed error model.
- Add a license decision model: `allowed`, `allowed_with_attribution`, `non_commercial_only`, `unknown`, `blocked`.
- Extend or link the current Asset Registry without breaking version 1 compatibility.
- Add tests for license gates, disabled providers, timeouts, oversized responses and malicious URLs.
- Confirm offline render and current package behavior remain unchanged.

### P1: reference discovery
- Implement Openverse metadata search first.
- Add Pexels as an opt-in provider after official terms review.
- Build Reference Board export (JSON + HTML/contact sheet) without bundling the underlying media.
- Add cache and attribution report.

### P2: AI assistance
- Add one optional structured-output provider adapter.
- Validate every proposed Project IR through existing validation.
- Add deterministic fixtures and provider-mocked unit tests; do not use mocks as proof of live provider availability.
- Add live integration tests behind explicit credentials and a separate CI secret.

### P3: audio and broader catalog
- Add MusicBrainz metadata.
- Add Freesound discovery only with per-file license gating.
- Add transcription only after provider retention and commercial terms are checked.

## 8. Required validation

Local required checks:
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --locked`
- Existing CPU rendering smoke tests and output metadata checks.
- Offline render with all providers disabled.
- Provider error and rate-limit tests.
- Asset registry integrity and SHA-256 verification.
- MCP write-gate and project-root traversal regression tests.

CI:
- Preserve Linux, macOS, Windows and WASM jobs.
- Unit tests must not require API keys or network.
- Live provider checks are opt-in and must never fail ordinary PR CI because a third-party free service is unavailable.

## 9. Definition of Done

- [ ] Provider disabled by default and no network request during ordinary render.
- [ ] Provider terms and review date documented.
- [ ] License and attribution captured per reference.
- [ ] Non-commercial/unknown licenses blocked from commercial project assets.
- [ ] Download limits, MIME validation, hashing and quarantine implemented.
- [ ] Secrets kept out of logs and repository.
- [ ] MCP operations are narrowly scoped and write-gated.
- [ ] Offline render remains deterministic and passes existing tests.
- [ ] Cross-platform CI green.
- [ ] No existing CLI or Project IR compatibility regressions.

## 10. Explicit non-goals

This plan does not claim that free APIs provide AAA characters, mocap, production-ready rigs, PBR materials, animation retargeting, IK, cloth, physics, volumetric rendering or Unreal-quality output. Those are engine/runtime/asset-pipeline engineering tasks.

It also does not authorize scraping websites, bypassing provider quotas, redistributing stock media, or using non-commercial resources in paid customer work.

## 11. Sources and review record

Provider discovery: [FindFreeAPI](https://findfreeapi.com/en). Verify all current provider terms from official documentation linked in the table before implementation and again before each release.

Review record:
- 2026-12-18: initial repository-specific proposal.
- No provider integration is implied by this document.
