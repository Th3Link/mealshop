#!/usr/bin/env python3
"""Build the on-device dictation library from the pinned whisper.cpp source (F42, ADR 0046)."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / 'clients/flutter'
CONFIG = json.loads((APP / 'toolchain.json').read_text())
PIN = json.loads((APP / 'speech.json').read_text())['engine']
ABIS = ['x86_64', 'arm64-v8a', 'armeabi-v7a']
BASE = ROOT / 'var/mobile'
SOURCE = BASE / 'speech-src'
MANIFEST = APP / 'android/app/src/main/assets/mealshop-speech-build.json'
NAME = 'libmealshop_speech.so'


def fingerprint():
    digest = hashlib.sha256()
    for file in [APP / 'speech.json', APP / 'toolchain.json', Path(__file__).resolve(),
                 *sorted((APP / 'android/speech').iterdir())]:
        digest.update(str(file.relative_to(ROOT)).encode() + b'\0')
        digest.update(file.read_bytes() + b'\0')
    return digest.hexdigest()


def source():
    def head():
        return subprocess.run(['git', '-C', str(SOURCE), 'rev-parse', 'HEAD'],
                              capture_output=True, text=True).stdout.strip()
    if not (SOURCE / '.git').is_dir() or head() != PIN['commit']:
        shutil.rmtree(SOURCE, ignore_errors=True)
        subprocess.run(['git', 'init', '-q', str(SOURCE)], check=True)
        subprocess.run(['git', '-C', str(SOURCE), 'fetch', '-q', '--depth=1', PIN['repository'],
                        PIN['commit']], check=True)
        subprocess.run(['git', '-C', str(SOURCE), '-c', 'advice.detachedHead=false', 'checkout',
                        '-q', '--detach', 'FETCH_HEAD'], check=True)
    if head() != PIN['commit']:
        raise SystemExit('Speech engine source differs from the pinned commit; refusing this build')
    if subprocess.run(['git', '-C', str(SOURCE), 'status', '--porcelain'], capture_output=True,
                      text=True, check=True).stdout.strip():
        raise SystemExit('Speech engine source has local changes; refusing this build')


def verify(abis):
    if not MANIFEST.is_file():
        raise SystemExit('Build the dictation library with scripts/native_speech.py first')
    metadata = json.loads(MANIFEST.read_text())
    current = fingerprint()
    for abi in abis:
        binary = APP / 'android/app/src/main/jniLibs' / abi / NAME
        record = metadata.get(abi, {})
        if not binary.is_file() or record.get('source_sha256') != current:
            raise SystemExit('Missing or stale dictation library for ' + abi
                             + '; run python3 scripts/native_speech.py')
        with binary.open('rb') as stream:
            if hashlib.file_digest(stream, 'sha256').hexdigest() != record.get('binary_sha256'):
                raise SystemExit('Dictation library checksum differs for ' + abi)
    print('PASS: dictation libraries match the pinned engine:', ', '.join(abis))


def build(abis):
    source()
    current = fingerprint()
    sdk = BASE / 'android-sdk'
    ndk = sdk / 'ndk' / CONFIG['android_ndk']
    tools = ndk / 'toolchains/llvm/prebuilt/linux-x86_64/bin'
    cmake = sdk / 'cmake/3.22.1/bin'
    metadata = json.loads(MANIFEST.read_text()) if MANIFEST.exists() else {}
    for abi in abis:
        output = BASE / 'speech-build' / abi
        if metadata.get(abi, {}).get('source_sha256') != current:
            shutil.rmtree(output, ignore_errors=True)
        subprocess.run([
            str(cmake / 'cmake'), '-S', str(APP / 'android/speech'), '-B', str(output), '-G', 'Ninja',
            '-DCMAKE_MAKE_PROGRAM=' + str(cmake / 'ninja'),
            '-DCMAKE_TOOLCHAIN_FILE=' + str(ndk / 'build/cmake/android.toolchain.cmake'),
            '-DANDROID_ABI=' + abi, f"-DANDROID_PLATFORM=android-{CONFIG['android_min_sdk']}",
            '-DCMAKE_BUILD_TYPE=Release', '-DMEALSHOP_WHISPER=' + str(SOURCE),
        ], check=True, stdout=subprocess.DEVNULL)
        subprocess.run([str(cmake / 'cmake'), '--build', str(output), '-j', '4',
                        '--target', 'mealshop_speech'], check=True, stdout=subprocess.DEVNULL)
        binary = output / NAME
        destination = APP / 'android/app/src/main/jniLibs' / abi / NAME
        destination.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([str(tools / 'llvm-strip'), '-o', str(destination), str(binary)], check=True)
        headers = subprocess.check_output([str(tools / 'llvm-readelf'), '-lW', str(destination)],
                                          text=True)
        loads = [line.split() for line in headers.splitlines() if line.strip().startswith('LOAD ')]
        if not loads or any(int(row[-1], 16) < 16384 for row in loads):
            raise SystemExit('Dictation library does not support 16 KiB memory pages')
        destination.chmod(0o755)
        with destination.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        metadata[abi] = {'source_sha256': current, 'binary_sha256': digest,
                         'engine': PIN['commit'], 'bytes': destination.stat().st_size}
        MANIFEST.write_text(json.dumps(metadata, indent=2) + '\n')
        print('Installed dictation library for', abi, flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--abi', choices=ABIS, action='append')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    if args.check:
        verify(args.abi or ABIS)
    else:
        build(args.abi or ABIS)
