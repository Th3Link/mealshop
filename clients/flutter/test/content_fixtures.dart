import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/content/api.dart' show objects;
import 'package:mealshop/shopping/controller.dart';

import 'fixtures.dart';

Json ingredient(
  String id,
  String name, {
  String? german,
  bool group = false,
  String? parent,
}) => {
  'id': id,
  'name': name,
  'aliases': ['synthetic alias'],
  'form': 'Synthetic declared form',
  'translations': {
    'de': {'name': german ?? name, 'aliases': <String>[]},
  },
  'organization': {
    'is_group': group,
    'group_id': parent,
    'diet': 'unknown',
    'origin': 'unknown',
    'production': 'unknown',
    'nutrition': {'mode': 'reference'},
  },
  'source': {
    'name': 'Synthetic reference',
    'url': 'https://example.org/source',
    'record_id': 'synthetic',
    'version': '1',
    'license': 'CC0-1.0',
  },
  'tags': <String>[],
  'components': <String>[],
  'declared_allergens': <String>[],
  'archived': false,
  'favorite': false,
  'nutrients': <String, dynamic>{},
  'constituents': <String, dynamic>{},
  'nutrition_estimates': <Json>[],
};
Json catalogue() => {
  'revision': 0,
  'catalogue_version': 'synthetic',
  'language': 'en',
  'ingredients': [
    ingredient('oats', 'Oats', german: 'Haferflocken'),
    ingredient('egg', 'Egg', german: 'Ei'),
  ],
  'nutrient_definitions': [
    {'id': 'protein', 'label': 'Protein', 'unit': 'g', 'group': 'macro'},
  ],
};
Json profiles() => {'schema_version': 1, 'revision': 0, 'members': <Json>[]};
Json nutrition() => {
  'nutrients': [
    {
      'id': 'protein',
      'label': 'Protein',
      'group': 'macro',
      'unit': 'g',
      'status': 'complete',
      'per_serving': '2.500000',
      'total': '5',
      'known_per_serving': '2.5',
      'known_total': '5',
      'missing_ingredients': <String>[],
      'uncertainty': <String>[],
      'range': {
        'status': 'complete',
        'total': {'lower': '4', 'upper': '6'},
        'per_serving': {'lower': '2', 'upper': '3'},
        'estimated_ingredients': ['oats'],
      },
    },
  ],
  'ingredients': <Json>[],
  'constituents': <Json>[],
  'warning_codes': <String>[],
};
Json recipeRecord() => {
  'id': 'recipe-00000001',
  'revision': 1,
  'recipe': {
    'title': 'Synthetic porridge',
    'language': 'en',
    'author': '',
    'servings': 2,
    'preparation': 'as_recorded',
    'parts': <Json>[],
    'lines': [
      {
        'id': 'line-1',
        'ingredient_id': 'oats',
        'grams': '200.000001',
        'quantity': {'amount': '200.000001', 'unit': 'g'},
      },
    ],
    'steps': [
      {
        'instruction': 'Mix carefully',
        'active_seconds': 60,
        'passive_seconds': 0,
        'ingredient_line_ids': ['line-1'],
      },
    ],
  },
  'nutrition': nutrition(),
  'display_lines': [
    {
      'ingredient_id': 'oats',
      'name': 'Oats',
      'translations': {
        'de': {'name': 'Haferflocken'},
      },
      'amount': '200.000001',
      'unit': 'g',
    },
  ],
};

class ContentFixture {
  final vault = MemoryVault();
  final List<http.Request> requests = [];
  Future<http.Response?> Function(http.Request)? respond;
  late final ShoppingController controller;
  Json people = profiles(), foods = catalogue();
  Json shared = {'items': <Json>[], 'total': 0, 'page': 1, 'per_page': 50};
  bool activityDenied = false;
  Json activity = {
    'generation': 1,
    'access_revision': 1,
    'revision': 0,
    'can_edit': true,
    'energy': null,
    'total': 0,
    'entries': <Json>[],
  };

  /// Declared starting preferences per person, the evaluation the core would return, and the
  /// published recipes of a synthetic recipe server (`null`: unreachable).
  final Map<String, Json> taste = {};
  int tasteRevision = 0;
  final List<Json> evaluations = [];
  Json Function(Json body)? evaluate;
  List<Json>? published = [];

  /// Recipe suggestions waiting for review and the recipes saved through an import.
  final List<Json> suggestions = [];
  final List<Json> imported = [];

  /// People whose protected goal this account may edit, and the saved goals.
  final Set<String> goalAccess = {};
  final Map<String, Json> goals = {};
  int goalRevision = 0;
  Future<void> start({String language = 'en', String role = 'owner'}) async {
    controller = ShoppingController(
      Nextcloud(
        client: MockClient((request) async {
          requests.add(request);
          final overridden = await respond?.call(request);
          if (overridden != null) return overridden;
          final path = request.url.path;
          Object value;
          if (request.url.host == 'mealshoprecipes.luehr.dev') {
            if (published == null) throw const ApiFailure('request_failed');
            final wanted = request.url.queryParameters['language'];
            if (path == '/v1/recipes') {
              value = {
                'items': [
                  for (final item in published!)
                    if (wanted == null ||
                        object(item['content'])['language'] == wanted)
                      {
                        'id': item['id'],
                        'revision': 1,
                        'published_at': 1,
                        'title': object(item['content'])['title'],
                        'language': object(item['content'])['language'],
                        'tags': item['list_tags'] ?? <String>[],
                      },
                ],
                'next': null,
              };
            } else {
              value = published!.firstWhere(
                (item) => path.endsWith('/${item['id']}'),
              );
            }
          } else if (path.endsWith('/api/households')) {
            value = membership(role: role);
          } else if (path.endsWith('/shopping/mobile')) {
            value = capability(0, role: role);
          } else if (path.endsWith('/profiles')) {
            if (request.method == 'PUT') {
              people = {
                ...object(jsonDecode(request.body)),
                'schema_version': 1,
                'revision': (people['revision'] as int) + 1,
              }..remove('expected_revision');
            }
            value = people;
          } else if (path.endsWith('/api/shared')) {
            value = shared;
          } else if (path.endsWith('/allergens')) {
            value = {'groups': <Json>[]};
          } else if (path.endsWith('/ingredients')) {
            value = foods;
          } else if (path.endsWith('/conversions')) {
            value = {'entries': <Json>[]};
          } else if (path.endsWith('/people/access')) {
            value = {
              'version': 1,
              'people': [
                for (final m in objects(people['members']))
                  {
                    'person_id': m['id'],
                    'generation': 1,
                    'access_revision': goalAccess.contains(m['id']) ? 1 : 0,
                    'can_read': goalAccess.contains(m['id']),
                    'can_edit': goalAccess.contains(m['id']),
                    'can_manage': role == 'owner',
                  },
              ],
            };
          } else if (path.endsWith('/activity/access')) {
            final id = path.split('/')[path.split('/').length - 3];
            if (request.method == 'PUT') {
              final body = object(jsonDecode(request.body));
              if (body['confirm_self_access'] != true) {
                return http.Response(
                  jsonEncode({
                    'code': 'person_self_grant_confirmation_required',
                  }),
                  422,
                );
              }
              goalAccess.add(id);
            }
            value = {
              'generation': 1,
              'access_revision': goalAccess.contains(id) ? 1 : 0,
              'grants': <Json>[],
              'accounts': {'alice': 'owner'},
            };
          } else if (path.endsWith('/suggestions')) {
            if (request.method == 'POST') {
              final body = object(jsonDecode(request.body));
              final same = suggestions.where(
                (s) => s['source_url'] == body['source_url'],
              );
              if (same.isNotEmpty) {
                return http.Response(
                  jsonEncode({'id': same.first['id'], 'replayed': true}),
                  200,
                );
              }
              suggestions.add({
                'id':
                    'suggestion-${'${suggestions.length + 1}'.padLeft(32, '0')}',
                'actor': 'alice',
                'received_at': 1795996800,
                ...body,
              });
              return http.Response(
                jsonEncode({'id': suggestions.last['id'], 'replayed': false}),
                201,
              );
            }
            value = {
              'revision': suggestions.length,
              'capacity': 50,
              'suggestions': suggestions,
            };
          } else if (path.contains('/suggestions/')) {
            suggestions.removeWhere((s) => path.endsWith('/${s['id']}'));
            value = {'discarded': path.split('/').last};
          } else if (path.endsWith('/imports/preview')) {
            final body = object(jsonDecode(request.body));
            final suggestion = suggestions.firstWhere(
              (s) => s['id'] == body['id'],
            );
            value = {
              'preview_id': 'import-${'b' * 64}',
              'expires_at': 1,
              'requested_url': suggestion['source_url'],
              'final_url': null,
              'method': 'manual',
              'retrieved_at': null,
              'candidates': [suggestion['original']],
            };
          } else if (path.endsWith('/imports')) {
            imported.add(object(jsonDecode(request.body)));
            return http.Response(jsonEncode({'id': 'recipe-00000009'}), 201);
          } else if (path.endsWith('/evaluate')) {
            final body = object(jsonDecode(request.body));
            evaluations.add(body);
            value =
                evaluate?.call(body) ??
                {
                  'status': 'review_required',
                  'unknown_ingredients': <String>[],
                  'dietary_rules': <Json>[],
                };
          } else if (path.endsWith('/taste')) {
            if (request.method != 'GET') {
              final id = path.split('/')[path.split('/').length - 2];
              final body = object(jsonDecode(request.body));
              if (body['expected_revision'] != tasteRevision) {
                return http.Response(
                  jsonEncode({'code': 'taste_conflict'}),
                  409,
                );
              }
              tasteRevision++;
              if (request.method == 'DELETE') {
                taste.remove(id);
              } else {
                taste[id] = {
                  'declared_at': 1795996800,
                  'source': body['source'],
                  'dishes': body['dishes'],
                };
              }
            }
            value = {
              'revision': tasteRevision,
              'max_dishes': 24,
              'basis': 'declared_at_setup',
              'people': taste,
            };
          } else if (path.endsWith('/activity/goal')) {
            final id = path.split('/')[path.split('/').length - 3];
            if (!goalAccess.contains(id)) {
              return http.Response(
                jsonEncode({'code': 'person_activity_access_required'}),
                403,
              );
            }
            if (request.method == 'PUT') {
              goals[id] = object(object(jsonDecode(request.body))['goal']);
              goalRevision++;
            } else if (request.method == 'DELETE') {
              goals.remove(id);
              goalRevision++;
            }
            value = {
              'generation': 1,
              'access_revision': 1,
              'revision': goalRevision,
              'can_edit': true,
              'goal': goals[id],
            };
          } else if (path.contains('/people/') && path.endsWith('/activity')) {
            if (activityDenied) {
              return http.Response(
                jsonEncode({'code': 'person_activity_access_required'}),
                403,
              );
            }
            value = activity;
          } else if (path.contains('/activity/activity-')) {
            value = activity;
          } else if (path.endsWith('/recipes')) {
            value = {'recipes': <Json>[]};
          } else if (path.contains('/recipes/')) {
            value = recipeRecord();
          } else {
            value = capability(0, role: role);
          }
          return http.Response(
            jsonEncode(value),
            200,
            headers: {'content-type': 'application/json; charset=utf-8'},
          );
        }),
      ),
      vault,
    );
    await controller.initialize(deviceLanguage: language);
    await controller.signIn(
      Credential(Server('https://cloud.example.org'), 'alice', 'synthetic'),
    );
  }
}
