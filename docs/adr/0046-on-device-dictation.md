# On-device dictation with whisper.cpp and a consented model download

Status: Accepted
Date: 2026-11-29
Scope: F42 (acceptance 4–7), F41 (acceptance 7), F35

## Context

The customer asked for dictation in the Flutter app, offline, in German and English, with
embeddable open models, and decided that models are fetched once after explicit consent
(FL-MODELS B, 2026-11-28). ADR 0031 fixed that recognition must not use an external service and
rejected vendor SDKs with telemetry. Spoken answers can contain allergies and other health data,
so audio and text must not leave the device, be stored as audio or reach a log. F42 requires a
measurement before any quality statement.

## Alternatives

- Android's platform speech recogniser: rejected. It is not part of the app, differs per vendor
  and may send audio to its provider. The keyboard's own voice typing stays the user's choice.
- Nextcloud Task Processing (ADR 0042): not available in on-device mode and uploads audio; it
  remains the transcription path of the Nextcloud web client only.
- sherpa-onnx with ONNX Runtime (Apache-2.0): not measured. It would run the same Whisper
  weights behind a second, general inference runtime. Reconsider when a handwriting model
  (F42 D2) needs ONNX anyway.
- Parakeet through whisper.cpp 1.9: needs a converted model of several hundred MB; not measured.
- One fixed model: rejected after the measurement. *base* is small and quick but poor in German
  (it turned a spoken allergy answer into non-words); *small* is clearly better and three times
  slower. Which wait is acceptable can only be judged on a real phone, so both are offered
  (customer decision FL-SPEECH A, 2026-11-29).
- *tiny* and unquantised files: no better than the 5-bit *base* at their size, see below.
- Bundling the model in the APK: rejected by FL-MODELS B (every install would carry it).

## Decision

Build whisper.cpp 1.9.6 (MIT, commit `96ec4d98`) from source with the pinned NDK into
`libmealshop_speech.so` behind one JNI function; CPU only, no GPU or vendor delegate. The source
is fetched by commit and refused if it differs or is modified (`scripts/native_speech.py`,
`clients/flutter/speech.json`); the build is fingerprinted like the Rust core and checked by
Gradle before packaging.

Two models are pinned, both `OpenAI` Whisper, multilingual, 5-bit quantised, MIT: *small*
(`ggml-small-q5_1.bin`, 190 085 487 bytes, offered first as "more accurate") and *base*
(`ggml-base-q5_1.bin`, 59 707 625 bytes, "smaller and faster"). Each is pinned by an immutable
revision URL of its upstream repository and by SHA-256. The app downloads one only after the
user picks it on a sheet that names size, source, purpose and the German quality difference. The
download resumes with HTTP range requests, is limited to the pinned size, verified before first
use and deleted on a mismatch. Models live in the app's no-backup storage, are not part of an
encrypted backup and can be removed under **More → Privacy**. If both are present the more
accurate one is used. The customer decided to serve the two files from their own server
(FL-MIRROR B, 2026-11-29): the app downloads from `https://models.luehr.dev/<model>/1/<sha256>`
and names that host on the consent sheet. Size and checksum are unchanged, so the mirror cannot
substitute a different file; the upstream revision each file was copied from stays recorded as
`source` in `speech.json`.

Recording uses Android `AudioRecord` at 16 kHz mono for at most two minutes, in memory only. The
microphone permission is requested at first use after the purpose is shown; refusing it or the
model leaves typing unchanged. Samples are zeroed after recognition, the engine's log output is
disabled, and the app never logs recognised text. The recognised text is always shown in an
editable field and inserted only on confirmation; it is appended, never replaces typed text.
Allergies and intolerances keep their separate confirmation before saving (ADR 0043).

## Measurement

`scripts/measure_dictation.py` on the versioned synthetic set `tests/dictation/spoken.json`
(8 German and 8 English spoken recipes and assistant answers, two synthetic voices per language,
clean and with pink noise). Synthetic speech is clearer than a person in a kitchen: the figures
are an upper bound for comparison between models, not an accuracy promise, and the UI makes none.

Development host (`x86_64`, 4 threads), 16 clips per cell, word error rate / character error rate
/ recipe numbers kept as digits, and processing time per second of audio:

| Model | Size | German clean | German noisy | English clean | English noisy | Time |
| --- | --- | --- | --- | --- | --- | --- |
| tiny `q5_1` | 32 MB | 37 % / 13 % / 66 of 76 | 35 % / 13 % / 64 | 7 % / 4 % / 46 of 78 | 8 % / 4 % / 44 | 0.08–0.14 s |
| tiny | 78 MB | 32 % / 13 % / 62 | 31 % / 12 % / 65 | 5 % / 3 % / 57 | 7 % / 4 % / 57 | 0.07–0.10 s |
| base `q5_1` | 60 MB | 22 % / 7 % / 68 | 25 % / 8 % / 66 | 3 % / 2 % / 67 | 3 % / 2 % / 62 | 0.13–0.16 s |
| base | 148 MB | 22 % / 7 % / 68 | 23 % / 8 % / 66 | 3 % / 2 % / 60 | 3 % / 2 % / 62 | 0.16–0.18 s |
| small `q5_1` | 190 MB | 9 % / 3 % / 71 | 8 % / 3 % / 69 | 4 % / 2 % / 54 | 5 % / 3 % / 45 | 0.45–0.50 s |

The word error rate counts a number written as a word, a split compound or a different unit
spelling as an error, so it overstates what a reader would call wrong; the German gap between
*base* and *small* is nevertheless plain in the transcripts ("Pationen", "Gammberg Linzen" versus
correct words). No model kept every number: all of them wrote "25 Minuten" as "5 und 20 Minuten"
for one synthetic voice, and *small* spelt English numbers as words more often. The review text
therefore names numbers. Peak memory on the host for a 19 s clip: 206 MB (*base*), 478 MB
(*small*).

Reference emulator (`Mealshop_AppOnly_API36`, `x86_64`, in the app through
`integration_test/dictation_test.dart`): each model was downloaded from its pinned URL, the
download was interrupted and resumed, the checksum verified, and a 2.5 s synthetic German clip
recognised correctly ("200 Gramm Mehl und 3 Eier") with the network unused, in 21 s (*base*) and
43 s (*small*) including loading the model. The engine works on windows of up to 30 s, so a short
clip costs about as much as a full one. The emulator is slower than a current phone; handset
time and memory are not measured yet.

## Consequences

- The APK grows by about 1.2–2.0 MB per ABI; a model costs 60 or 190 MB of storage once requested.
- *small* needs roughly half a gigabyte of memory while recognising; old phones may fail and
  then report that dictation did not work. The smaller model remains available.
- Recognition is not live: the text appears after the recording ends.
- Numbers and ingredient names are the typical errors; every use is reviewed by the user, and
  dictated text gets no special trust in the reader or the allergy rules.
- The engine and model are updated only by changing the pins, rebuilding and re-measuring.
- Open: handset timing and memory, `TalkBack` on a device, real voices and kitchen noise, and
  dictation into the future Add-recipe assistant (F42 slice A).
