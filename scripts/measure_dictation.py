#!/usr/bin/env python3
"""Measure offline speech-recognition candidates on the synthetic spoken set (F42 AC6).

Development tool, not part of the gate. It needs, outside the repository:
  --cli      a built whisper.cpp `whisper-cli`
  --models   ggml model files to compare
  --voices   a directory with Piper voices named <voice>.onnx
and the Python packages `piper-tts` and `jiwer`, plus `sox` for the noisy variant.
Synthetic speech is cleaner than a person in a kitchen: results are an upper bound, not a promise.
"""
import argparse
import json
import re
import resource
import subprocess
import sys
import time
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VOICES = {'de': ['de_DE-thorsten-medium', 'de_DE-kerstin-low'],
          'en': ['en_US-lessac-medium', 'en_GB-alba-medium']}
UNITS = {'g': 'gramm', 'gr': 'gramm', 'gram': 'gramm', 'grams': 'gramm', 'ml': 'milliliter',
         'milliliters': 'milliliter', 'millilitres': 'milliliter', 'millilitre': 'milliliter',
         'l': 'liter', 'litre': 'liter', 'el': 'esslöffel', 'tl': 'teelöffel',
         'tbsp': 'tablespoons', 'tablespoon': 'tablespoons', 'tsp': 'teaspoon',
         'teaspoons': 'teaspoon', 'min': 'minuten'}


def words(text):
    text = re.sub(r'(\d)([a-zäöü]+)', r'\1 \2', text.lower())
    text = re.sub(r'[^\w\s]', ' ', text)
    return ' '.join(UNITS.get(w, w) for w in text.split())


def synthesize(items, voices, out):
    from piper import PiperVoice
    clips = []
    for language, names in VOICES.items():
        for name in names:
            voice = PiperVoice.load(str(voices / f'{name}.onnx'))
            for item in (i for i in items if i['language'] == language):
                clean = out / f"{item['id']}.{name}.clean.wav"
                raw = out / f"{item['id']}.{name}.raw.wav"
                if not clean.exists():
                    with wave.open(str(raw), 'wb') as target:
                        voice.synthesize_wav(item['text'], target)
                    subprocess.run(['sox', str(raw), '-r', '16000', '-c', '1', '-b', '16',
                                    str(clean)], check=True)
                    raw.unlink()
                noisy = out / f"{item['id']}.{name}.noisy.wav"
                if not noisy.exists():
                    # Pink noise about 15 dB below the speech, as a stand-in for a kitchen.
                    subprocess.run(
                        f"sox -m '{clean}' \"|sox '{clean}' -p synth pinknoise vol 0.06\" '{noisy}'",
                        shell=True, check=True, stderr=subprocess.DEVNULL)
                clips += [(item, 'clean', clean), (item, 'noisy', noisy)]
    return clips


def seconds(path):
    with wave.open(str(path)) as clip:
        return clip.getnframes() / clip.getframerate()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--cli', required=True, type=Path)
    parser.add_argument('--models', required=True, nargs='+', type=Path)
    parser.add_argument('--voices', required=True, type=Path)
    parser.add_argument('--work', required=True, type=Path)
    parser.add_argument('--threads', default='4')
    args = parser.parse_args()
    import jiwer
    args.work.mkdir(parents=True, exist_ok=True)
    items = json.loads((ROOT / 'tests/dictation/spoken.json').read_text())['items']
    clips = synthesize(items, args.voices, args.work)
    rows = []
    for model in args.models:
        for language in VOICES:
            for kind in ('clean', 'noisy'):
                chosen = [c for c in clips if c[0]['language'] == language and c[1] == kind]
                references, results, audio, spent, numbers, found = [], [], 0.0, 0.0, 0, 0
                for item, _, clip in chosen:
                    started = time.monotonic()
                    done = subprocess.run(
                        [str(args.cli), '-m', str(model), '-l', language, '-t', args.threads,
                         '-nt', '-np', '-f', str(clip)],
                        capture_output=True, text=True, check=True)
                    spent += time.monotonic() - started
                    audio += seconds(clip)
                    reference, result = words(item['text']), words(done.stdout)
                    references.append(reference)
                    results.append(result)
                    wanted = re.findall(r'\d+', reference)
                    got = re.findall(r'\d+', result)
                    numbers += len(wanted)
                    for number in wanted:
                        if number in got:
                            got.remove(number)
                            found += 1
                rows.append({
                    'model': model.name, 'bytes': model.stat().st_size, 'language': language,
                    'audio': kind, 'clips': len(chosen),
                    'wer': round(jiwer.wer(references, results), 4),
                    'cer': round(jiwer.cer(references, results), 4),
                    'numbers_kept': f'{found}/{numbers}',
                    'time_per_audio_second': round(spent / audio, 3),
                })
                print(json.dumps(rows[-1]), flush=True)
    peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    print(json.dumps({'peak_child_rss_kib_all_models': peak}))
    return 0


if __name__ == '__main__':
    sys.exit(main())
