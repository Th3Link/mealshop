# Implementation and verification plan

Status: In progress. Slice B (dictation) is delivered ahead of slice A at the customer's request
of 2026-11-29; everything else is not implemented.

- [x] Speech spike: synthetic spoken set (`tests/dictation/spoken.json`), measurement of the D1
      candidates with `scripts/measure_dictation.py`, licences, ADR 0046.
- [ ] Handwriting spike: test pages and measurement of the D2 candidates.
- [ ] Agree D4 with the F39 workstream; shared reader and test vectors.
- [ ] Slice A: Add-recipe assistant with paste, link, empty and the existing printed-text photo
      path, shared review screen.
- [x] Slice B: on-device dictation on the F41 free-text answers and recipe step instructions:
      pinned engine build, consented resumable model download with checksum, microphone purpose
      and permission, review before insertion, removal under More → Privacy, licence notices.
- [ ] Dictation into the paste field of the Add-recipe assistant (needs slice A).
- [ ] Handset timing and memory, `TalkBack`, real voices; customer mirror for the model.
- [ ] Slice C: handwriting model, if the measurement supports it.
- [ ] Guide, licence notices, emulator and handset evidence.

## Verification

Slice B, 2026-11-29, pinned Flutter 3.50.0 and NDK 28.2: `flutter analyze` without findings,
`flutter test` 110 passed (7 in `test/dictation_test.dart`: pinned models equal `speech.json`,
nothing fetched or recorded before consent, purpose before the permission, reviewed text
appended, refusal keeps typing, failed download, removal, DE/EN at 320 dp and 200 % text).
`python3 scripts/native_speech.py` built the library for `x86_64`, `arm64-v8a` and `armeabi-v7a` with
16 KiB page alignment. `python3 scripts/mobile.py integration --dictation --host-gpu` passed on
the dedicated synthetic AVD for both models (interrupted and resumed download, checksum, offline
recognition of a synthetic clip, removal); figures are in ADR 0046. Not covered: a real
microphone recording and the Android permission dialog, a physical handset (speed, memory, 32-bit
ARM), `TalkBack`, real voices and kitchen noise, and CI, which builds the library but does not
download a model.

## Customer decisions

Open: FL-MIRROR-URL — the HTTPS address under which the customer serves the two model files
(`docs/guides/mobile.md`, "Mirror the speech models"). Until it is known the app keeps
downloading from the pinned upstream revision; the switch is one URL per model in `speech.json`
and `lib/capture/dictation.dart` plus the source named on the download sheet.

Answered 2026-11-28: FL-MODELS — B, fetched once after explicit consent (adrs D3).
Answered 2026-11-29: FL-SPEECH — A, both speech models stay on offer (ADR 0046).
Answered 2026-11-29: FL-MIRROR — B, the models are served from the customer's server (not
implemented yet, see above).
