import 'dart:async';

import '../connection/nextcloud.dart';
import 'api.dart';

/// The customer's public recipe server (F43). Only its public read API is used: no secret, no
/// account and nothing about the household or a person is sent (F41 AC9, decision D5).
const recipeServer = 'https://mealshoprecipes.luehr.dev';

/// At most this many starter dishes are offered at once.
const starterDishes = 12;

/// A published recipe reduced to what calibration shows and keeps.
typedef StarterDish = ({
  String id,
  String title,
  String? language,
  List<String> tags,
  List<String> lines,
  List<String> ingredientIds,
  bool identified,
  Json content,
});

/// The published dish as an unreviewed import candidate with its source link. Lines keep their
/// original wording; nothing is matched or converted here.
Json starterSuggestion(StarterDish dish) {
  String? text(Object? value) => value is String && value.isNotEmpty
      ? (value.length > 200 ? value.substring(0, 200) : value)
      : null;
  final servings = dish.content['servings'];
  return {
    'source_url': '$recipeServer/v1/recipes/${dish.id}',
    'note': 'Liked at setup. Published under CC0-1.0.',
    'original': {
      'title': text(dish.title),
      'author': text(dish.content['author']),
      'language': text(dish.language),
      'yield_text':
          text(dish.content['yield_text']) ??
          (servings is int ? '$servings servings' : null),
      'ingredients': [
        for (final line in dish.lines.take(100))
          if (line.trim().isNotEmpty) line,
      ],
      'steps': [
        for (final step in objects(dish.content['steps'] ?? const []).take(100))
          {'text': step['text'], 'section': step['section']},
      ],
      'prep_time': text(dish.content['prep_time']),
      'cook_time': text(dish.content['cook_time']),
      'total_time': text(dish.content['total_time']),
    },
  };
}

/// Does this person state any hard rule (allergy, intolerance, exclusion or diet)?
bool hasHardRules(Json member) =>
    [
      'allergies',
      'allergen_ids',
      'intolerances',
      'excluded_ingredients',
      'excluded_tags',
    ].any((field) => (member[field] as List? ?? const []).isNotEmpty) ||
    (object(member['rules'] ?? <String, dynamic>{})['preset'] ??
            'unrestricted') !=
        'unrestricted';

class StarterResult {
  StarterResult(this.dishes, this.hidden);
  final List<StarterDish> dishes;

  /// Published dishes left out because they break a hard rule or cannot be checked.
  final int hidden;
}

class Starter {
  Starter(this.api);
  final HouseholdApi api;

  Future<Json> _get(String path) async {
    try {
      return object(
        await api.controller.api
            .request(Uri.parse('$recipeServer$path'))
            .timeout(const Duration(seconds: 15)),
      );
    } on ApiFailure {
      throw const ApiFailure('starter_unreachable');
    } on TimeoutException {
      throw const ApiFailure('starter_unreachable');
    } catch (_) {
      throw const ApiFailure('starter_unreachable');
    }
  }

  StarterDish _dish(Json entry, Json detail) {
    final content = object(detail['content']);
    final checked = objects(object(detail['checks'])['lines'] ?? const []);
    final ids = [
      for (final line in checked)
        if (object(line['ingredient'])['status'] == 'matched' &&
            object(line['ingredient'])['id'] is String)
          object(line['ingredient'])['id'] as String,
    ];
    final written = objects(content['ingredients']);
    return (
      id: entry['id'] as String,
      title: content['title'] as String,
      language: content['language'] as String?,
      tags: List<String>.from(entry['tags'] as List? ?? const []),
      lines: [
        for (final line in written)
          (line['text'] ??
                  [
                    line['amount'],
                    line['unit'],
                    line['ingredient_id'],
                  ].whereType<String>().join(' '))
              as String,
      ],
      ingredientIds: ids,
      // Every written line must be identified, or the hard rules cannot be checked.
      identified:
          checked.length == written.length && ids.length == written.length,
      content: content,
    );
  }

  /// Does the dish satisfy every hard rule of this person? Decided by the same evaluation the
  /// planner uses; an ingredient that cannot be judged counts as not satisfied.
  Future<bool> _allowed(StarterDish dish, Json member) async {
    if (!hasHardRules(member)) return true;
    if (!dish.identified) return false;
    final review = await api.household(
      '/evaluate',
      method: 'POST',
      body: {
        'member_ids': [member['id']],
        'ingredient_ids': dish.ingredientIds.toSet().toList(),
      },
    );
    return review['status'] != 'blocked' &&
        (review['unknown_ingredients'] as List? ?? const []).isEmpty &&
        objects(review['dietary_rules'] ?? const []).every(
          (rule) => (rule['unknown_ingredients'] as List? ?? const []).isEmpty,
        );
  }

  /// Reads published recipes, in the app language first, and keeps those that fit [member].
  Future<StarterResult> load(Json member, String language) async {
    var entries = objects(
      (await _get('/v1/recipes?language=$language&limit=50'))['items'],
    );
    if (entries.isEmpty) {
      entries = objects((await _get('/v1/recipes?limit=50'))['items']);
    }
    final dishes = <StarterDish>[];
    var hidden = 0;
    // Bounded: at most 36 detail requests for one calibration.
    for (final entry in entries.take(36)) {
      if (dishes.length == starterDishes) break;
      final id = entry['id'];
      if (id is! String || !RegExp(r'^rec-[0-9a-f]{32}$').hasMatch(id)) {
        continue;
      }
      final StarterDish dish;
      try {
        dish = _dish(entry, await _get('/v1/recipes/$id'));
      } on ApiFailure {
        rethrow;
      } catch (_) {
        hidden++;
        continue;
      }
      if (await _allowed(dish, member)) {
        dishes.add(dish);
      } else {
        hidden++;
      }
    }
    return StarterResult(dishes, hidden);
  }
}
