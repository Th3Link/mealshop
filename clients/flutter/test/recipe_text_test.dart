import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:mealshop/capture/recipe_text.dart';
import 'package:mealshop/content/api.dart' show objects;

void main() {
  // The same file is checked against the TypeScript reader in clients/nextcloud.
  final vectors = jsonDecode(
    File('../../tests/recipe-text/vectors.json').readAsStringSync(),
  ) as Map<String, dynamic>;
  test('amounts are exact decimals or unresolved', () {
    for (final v in objects(vectors['amounts'])) {
      expect(
        exactAmount(v['text'] as String, v['language'] as String),
        v['amount'],
        reason: '${v['text']} (${v['language']})',
      );
    }
  });
  Map<String, dynamic> line(TextIngredient i) => {
    'raw': i.raw,
    'amount': i.amount,
    'unit': i.unit,
    'name': i.name,
  };
  test('ingredient lines keep the original and never convert units', () {
    for (final v in objects(vectors['lines'])) {
      final language = v.remove('language') as String;
      expect(line(parseIngredientLine(v['raw'] as String, language)), v);
    }
  });
  test('recipes are read into title, servings, ingredients and steps', () {
    for (final v in objects(vectors['recipes'])) {
      final read = parseRecipeText(
        v['text'] as String,
        v['language'] as String,
      );
      expect({
        'title': read.title,
        'servings': read.servings,
        'ingredients': read.ingredients.map(line).toList(),
        'steps': read.steps,
      }, v['recipe']);
    }
  });
  test('lines are assigned to their part and headings are set apart', () {
    expect(
      readLines(
        'Brot\n\nfür 12 Portionen:\nZutaten\n- 500 g Mehl\nSalz\nSo geht\'s\n1) Kneten.\nfür 3 Personen',
      ).map((l) => '${l.role}: ${l.line}'),
      [
        'title: Brot',
        'servings: für 12 Portionen:',
        'heading: Zutaten',
        'ingredients: 500 g Mehl',
        'ingredients: Salz',
        'heading: So geht\'s',
        'steps: Kneten.',
        'steps: für 3 Personen',
      ],
    );
    expect(readServings('für 12 Portionen:'), 12);
    expect(readServings('0 Portionen'), isNull);
    expect(readServings('4'), isNull);
    expect(readServings(null), isNull);
  });
  test('an ingredient is identified only by exactly one exact name', () {
    for (final v in objects(vectors['folds'])) {
      expect(foldSearch(v['text'] as String), v['folded']);
    }
    final items = objects(vectors['ingredients']);
    for (final v in objects(vectors['matches'])) {
      expect(
        matchIngredient(v['name'] as String, items) ?? '',
        v['id'],
        reason: v['name'] as String,
      );
    }
  });
}
