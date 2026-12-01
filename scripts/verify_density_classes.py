#!/usr/bin/env python3
"""Checks data/density-classes.json (ADR 0055) without the network.

Every class range is recomputed from its retained USDA portions, every ingredient exists in the
catalogue, belongs to one class and has no sourced portion of its own (a sourced portion wins).
With an archive path the retained portions are also compared with the pinned USDA archive:
    python3 scripts/verify_density_classes.py [FoodData_Central_sr_legacy_food_json_2018-04.zip]
"""
import hashlib
import json
import sys
import zipfile
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
data = json.loads((ROOT / 'data/density-classes.json').read_text())
pinned = json.loads((ROOT / 'data/sources/usda-selected.json').read_text())
catalogue = {entry['id'] for entry in json.loads((ROOT / 'data/catalogue.json').read_text())['ingredients']}
with_portion = {e['evidence']['ingredient_id'] for e in json.loads((ROOT / 'data/conversions.json').read_text())['entries']}
errors = []


def check(condition, message):
    if not condition:
        errors.append(message)


def floor3(value):
    return Fraction(int(value * 1000), 1000)


def ceil3(value):
    whole = int(value * 1000)
    return Fraction(whole + (1 if value * 1000 > whole else 0), 1000)


check(data['version'] == 'density-classes-1', 'unexpected version')
check(data['source']['archive_sha256'] == pinned['archive_sha256'], 'source differs from the pinned archive')
check(data['source']['download_url'] == pinned['download_url'], 'download url differs from the pinned one')
ml = {unit: Fraction(value) for unit, value in data['ml_per_unit'].items()}
check(set(ml) == {'tsp', 'tbsp', 'fl oz', 'cup'}, 'unexpected volume units')
seen = {}
archive_foods = None
if len(sys.argv) > 1:
    raw = Path(sys.argv[1]).read_bytes()
    check(hashlib.sha256(raw).hexdigest() == pinned['archive_sha256'], 'archive checksum differs from the pinned one')
    with zipfile.ZipFile(sys.argv[1]) as zf:
        archive_foods = {f['fdcId']: f for f in json.loads(zf.read(zf.namelist()[0]))['SRLegacyFoods']}
for cls in data['classes']:
    cid = cls['id']
    densities = []
    for row in cls['evidence']:
        density = Fraction(row['gram_weight']) / (Fraction(row['amount']) * ml[row['modifier']])
        densities.append(density)
        check(abs(Fraction(row['g_per_ml']) - density) <= Fraction(1, 20000),
              f"{cid}: shown density of portion {row['portion_id']} is wrong")
        if archive_foods is not None:
            food = archive_foods.get(row['fdc_id'])
            portion = next((p for p in (food or {}).get('foodPortions', []) if p['id'] == row['portion_id']), None)
            check(portion is not None and food['description'] == row['description']
                  and str(portion['gramWeight']) == row['gram_weight']
                  and str(portion['amount']) == row['amount'] and portion['modifier'] == row['modifier'],
                  f"{cid}: portion {row['portion_id']} differs from the archive")
    check(len(cls['evidence']) >= 2, f'{cid}: needs at least two portions')
    check(Fraction(cls['g_per_ml']['min']) == floor3(min(densities)), f'{cid}: minimum is not the lowest portion rounded down')
    check(Fraction(cls['g_per_ml']['max']) == ceil3(max(densities)), f'{cid}: maximum is not the highest portion rounded up')
    for ingredient in cls['ingredients']:
        check(ingredient in catalogue, f'{cid}: {ingredient} is not in the catalogue')
        check(ingredient not in with_portion, f'{cid}: {ingredient} has a sourced portion, which wins')
        check(ingredient not in seen, f'{ingredient} is in {seen.get(ingredient)} and {cid}')
        seen[ingredient] = cid
print(f"density classes: {len(data['classes'])} classes, {len(seen)} ingredients" if not errors else '')
for error in errors:
    print('ERROR', error)
sys.exit(1 if errors else 0)
