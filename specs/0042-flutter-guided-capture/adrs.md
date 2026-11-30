# Decisions

All entries are proposals until the measurement in the plan is done; the accepted outcome is
recorded as a cross-cutting ADR in `docs/adr/` in the slice that adds the first model.

## D1 — Speech recognition (decided: whisper.cpp with Whisper small or base `q5_1`, ADR 0046)

Requirement: offline, German and English, embeddable, licence compatible with AGPL-3.0-only.
Candidates to measure: whisper.cpp (MIT) with multilingual tiny/base models (MIT), and
sherpa-onnx (Apache-2.0) with a small multilingual or German/English model. The platform speech
recogniser is not a candidate: it is not part of the app and may send audio to its vendor
(same reasoning as the rejected ML Kit in ADR 0031). The keyboard's own voice typing remains
usable in every text field and is the user's own choice.

Outcome 2026-11-29 (ADR 0046): whisper.cpp 1.9.6 with tiny, base and small models was measured;
sherpa-onnx was not, because it would run the same Whisper weights behind a second runtime. The
app offers *small* (more accurate, 190 MB) and *base* (60 MB); *base* alone is too weak in German.

## D2 — Handwriting recognition candidates (proposed)

Tesseract stays for printed text and is known to be weak on handwriting. Candidates to measure:
`PaddleOCR` mobile recognition models (Apache-2.0) through an ONNX runtime, and a TrOCR-style
handwritten model (MIT) exported to ONNX. Open risks: German handwriting coverage, model size
(tens to hundreds of MB), memory on older phones, and the licence of each model's training data.
One on-device inference runtime should serve both speech and handwriting if possible.

## D3 — Model delivery (decided: FL-MODELS B, 2026-11-28)

Bundling keeps first use offline but grows every APK; fetching needs a pinned, checksummed
source, explicit consent, resumable download and a place to host or mirror the files.
Decision: fetch after consent. The speech model is pinned to an immutable upstream revision and
can be removed under More → Privacy (ADR 0046). The customer decided to serve the files from
their own server (FL-MIRROR B, 2026-11-29); the app downloads from `models.luehr.dev` with
the same checksums, and `speech.json` keeps the upstream address as `source`.

## D4 — One recipe-text reader for two clients (proposed)

F39 implements deterministic reading in TypeScript. Proposal: move the rules into the shared Rust
core (already inside the app and the server) and call them from both clients, instead of a second
Dart implementation that drifts. Needs agreement with the F39 workstream before it starts.

Interim, 2026-11-29 (slice A): `clients/flutter/lib/capture/recipe_text.dart` is a Dart twin of
`clients/nextcloud/src/recipe-text.ts`. Drift is caught by `tests/recipe-text/vectors.json`,
generated from the TypeScript reader and run by both test suites; a rule change must update the
vectors and both readers in one change. Known difference: Dart has no Unicode normalisation, so
accents are folded with a table of Latin letters; any other letter compares as written, which
can only make an ingredient match stricter. The proposal above stays open.
