#!/usr/bin/env python3
"""Derives data/density-classes.json from the pinned USDA SR Legacy archive (ADR 0055).

Usage: python3 scripts/build_density_classes.py <FoodData_Central_sr_legacy_food_json_2018-04.zip>

A density class gives, for a kind of food, the range of grams per millilitre found in the
household portions (teaspoon, tablespoon, cup, fluid ounce) of the named USDA foods. Which
catalogue ingredients belong to a class is decided here, by hand, and is part of the review.
"""
import hashlib
import json
import sys
import zipfile
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PINNED = json.loads((ROOT / 'data/sources/usda-selected.json').read_text())

# Exact US customary volumes in millilitres (1 US gallon = 231 cubic inches = 3785.411784 ml).
ML_PER_UNIT = {
    'tsp': Fraction('4.92892159375'),
    'tbsp': Fraction('14.78676478125'),
    'fl oz': Fraction('29.5735295625'),
    'cup': Fraction('236.5882365'),
}

CATALOGUE = json.loads((ROOT / 'data/catalogue.json').read_text())['ingredients']
IDS = [entry['id'] for entry in CATALOGUE]


def ids(*patterns):
    found = []
    for pattern in patterns:
        if pattern.endswith('*'):
            found += [i for i in IDS if i.startswith(pattern[:-1])]
        else:
            assert pattern in IDS, pattern
            found.append(pattern)
    return sorted(dict.fromkeys(found))


# class id: (label, catalogue ingredients, {USDA fdcId: [portion ids]})
CLASSES = {
    'vegetable-oil': (
        'Liquid vegetable oils',
        ids('olive-oil', 'rapeseed-oil', 'sunflower-oil', 'coconut-oil', 'sesame-oil'),
        {171413: [88668, 88669], 172336: [90374, 90375, 90376], 171412: [88664, 88665, 88666],
         171016: [87778, 87779], 171017: [87780, 87781, 87782]}),
    'water-like-liquid': (
        'Water, milk and vinegar',
        ids('drinking-water', 'milk-*', 'apple-cider-vinegar', 'spirit-vinegar'),
        {174158: [93845, 93846], 172217: [90101, 90102, 90103], 173432: [92516],
         172237: [90136, 90137, 90138], 173469: [92598, 92599, 92600]}),
    'wheat-rye-barley-flour': (
        'Flour of wheat, spelt, rye and barley',
        ids('wheat-flour-type-*', 'wheat-wholemeal-flour', 'spelt-flour-type-*',
            'spelt-wholemeal-flour', 'rye-flour-type-*', 'rye-wholemeal-flour', 'barley-flour'),
        {168893: [83943], 168894: [83944], 168885: [83935], 168886: [83936], 168887: [83937],
         169739: [85436]}),
    'granulated-sugar': (
        'White granulated sugar', ids('sugar-white'), {169655: [85287, 85288]}),
    'table-salt': (
        'Table salt', ids('table-salt', 'table-salt-iodised'), {173468: [92594, 92595, 92596]}),
    'butter-margarine': (
        'Butter and margarine of about 80 % fat',
        ids('butter-mildly-soured', 'butter-sweet-cream', 'butter-sour-cream', 'butter-salted',
            'margarine-full-fat-fortified', 'sunflower-margarine-full-fat'),
        {173410: [92457, 92458], 173430: [92512, 92513], 172346: [90401, 90402, 90403],
         172349: [90411, 90412]}),
    'cocoa-powder': (
        'Unsweetened cocoa powder', ids('cocoa-powder-partly-defatted', 'cocoa-powder-strongly-defatted'),
        {169593: [85186, 85187], 169594: [85188, 85189], 168774: [83756]}),
}


def decimal(value, places):
    """Exact decimal text of a Fraction rounded half up to `places` digits."""
    scaled = value * 10 ** places
    rounded = int(scaled + Fraction(1, 2))
    text = f'{rounded:0{places + 1}d}'
    return f'{text[:-places]}.{text[-places:]}'.rstrip('0').rstrip('.')


def floor3(value):
    return Fraction(int(value * 1000), 1000)


def ceil3(value):
    whole = int(value * 1000)
    return Fraction(whole + (1 if value * 1000 > whole else 0), 1000)


def text3(value):
    return decimal(value, 3)


def main(archive):
    raw = Path(archive).read_bytes()
    assert hashlib.sha256(raw).hexdigest() == PINNED['archive_sha256'], 'archive checksum differs from the pinned one'
    with zipfile.ZipFile(archive) as zf:
        foods = json.loads(zf.read(zf.namelist()[0]))['SRLegacyFoods']
    by_id = {food['fdcId']: food for food in foods}
    classes = []
    for class_id, (label, ingredients, wanted) in CLASSES.items():
        evidence = []
        densities = []
        for fdc_id, portion_ids in wanted.items():
            food = by_id[fdc_id]
            portions = {p['id']: p for p in food['foodPortions']}
            for portion_id in portion_ids:
                portion = portions[portion_id]
                unit = portion['modifier']
                assert unit in ML_PER_UNIT, (fdc_id, portion_id, unit)
                amount = Fraction(str(portion['amount']))
                grams = Fraction(str(portion['gramWeight']))
                density = grams / (amount * ML_PER_UNIT[unit])
                densities.append(density)
                evidence.append({
                    'fdc_id': fdc_id,
                    'description': food['description'],
                    'portion_id': portion_id,
                    'amount': str(portion['amount']),
                    'modifier': unit,
                    'gram_weight': str(portion['gramWeight']),
                    'g_per_ml': decimal(density, 4),
                })
        classes.append({
            'id': class_id,
            'label': label,
            'ingredients': ingredients,
            'g_per_ml': {'min': text3(floor3(min(densities))), 'max': text3(ceil3(max(densities)))},
            'evidence': evidence,
        })
    out = {
        'version': 'density-classes-1',
        'license': 'CC0-1.0',
        'source': {
            'dataset': PINNED['dataset'],
            'release': PINNED['release'],
            'download_url': PINNED['download_url'],
            'archive_sha256': PINNED['archive_sha256'],
            'retrieved_on': '2026-12-01',
        },
        'method': 'g_per_ml = gramWeight / (amount * ml_per_unit) for each listed household portion; the class '
                  'range is the minimum rounded down and the maximum rounded up to three decimals. A spoon '
                  'is the metric 5 ml (tsp) or 15 ml (tbsp) of ADR 0039. This is a rough estimate of an '
                  'ingredient in a class, not a measurement of the product used.',
        'ml_per_unit': {unit: decimal(value, 11) for unit, value in ML_PER_UNIT.items()},
        'classes': classes,
    }
    (ROOT / 'data/density-classes.json').write_text(json.dumps(out, indent=2, ensure_ascii=False) + '\n')
    for item in classes:
        print(item['id'], item['g_per_ml'], len(item['evidence']), 'portions', len(item['ingredients']), 'ingredients')


if __name__ == '__main__':
    main(sys.argv[1])
