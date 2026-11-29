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
