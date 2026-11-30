import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/content/api.dart';
import 'package:mealshop/content/starter.dart';
import 'package:mealshop/ui/taste.dart';

import 'content_fixtures.dart';

Widget app(Widget screen, {String language = 'en', double scale = 1}) =>
    MaterialApp(
      locale: Locale(language),
      supportedLocales: const [Locale('en'), Locale('de')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(scale)),
        child: child!,
      ),
      home: screen,
    );

String rec(int n) => 'rec-${n.toRadixString(16).padLeft(32, '0')}';

/// A published recipe as the recipe server returns it; `open` leaves one line unidentified.
Json published(
  int n,
  String title,
  List<String> ingredients, {
  String language = 'en',
  bool open = false,
}) => {
  'id': rec(n),
  'kind': 'recipe',
  'revision': 1,
  'published_at': 1,
  'license': 'CC0-1.0',
  'list_tags': ['vegan'],
  'tags': <Json>[],
  'content': {
    'license': 'CC0-1.0',
    'title': title,
    'language': language,
    'author': 'Synthetic cook',
    'servings': 4,
    'steps': [
      {'text': 'Cook gently.'},
    ],
    'ingredients': [
      for (final id in ingredients) {'text': '100 g $id', 'ingredient_id': id},
      if (open) {'text': 'a pinch of something'},
    ],
  },
  'checks': {
    'lines': [
      for (final (i, id) in ingredients.indexed)
        {
          'line': i + 1,
          'ingredient': {
            'status': 'matched',
            'id': id,
            'candidates': <String>[],
          },
        },
      if (open)
        {
          'line': ingredients.length + 1,
          'ingredient': {
            'status': 'unmatched',
            'id': null,
            'candidates': <String>[],
          },
        },
    ],
  },
};

Json person({List<String> allergies = const []}) => {
  'id': 'me',
  'name': 'Synthetic main',
  'allergies': allergies,
  'excluded_ingredients': <String>[],
  'disliked_ingredients': <String>[],
};

void main() {
  test('a hard rule is any allergy, intolerance, exclusion or diet', () {
    expect(hasHardRules(person()), false);
    expect(hasHardRules(person(allergies: ['milk'])), true);
    expect(
      hasHardRules({
        ...person(),
        'excluded_tags': ['pork'],
      }),
      true,
    );
    expect(
      hasHardRules({
        ...person(),
        'rules': {'version': 1, 'preset': 'vegan'},
      }),
      true,
    );
    expect(
      hasHardRules({
        ...person(),
        'rules': {'version': 1, 'preset': 'unrestricted'},
      }),
      false,
    );
  });

  test('only dishes that pass the hard rules are offered; nothing personal is sent', () async {
    final f = ContentFixture();
    await f.start();
    f.published = [
      published(1, 'Synthetic oat bowl', ['oats']),
      published(2, 'Synthetic egg dish', ['egg']),
      published(3, 'Synthetic open dish', ['oats'], open: true),
      published(4, 'Synthetic unknown dish', ['mystery']),
    ];
    f.evaluate = (body) {
      final ids = List<String>.from(body['ingredient_ids'] as List);
      return {
        'status': ids.contains('egg') ? 'blocked' : 'review_required',
        'unknown_ingredients': ids.where((id) => id == 'mystery').toList(),
        'dietary_rules': <Json>[],
      };
    };
    final api = HouseholdApi(f.controller);
    final strict = await Starter(api).load(person(allergies: ['egg']), 'en');
    expect(strict.dishes.map((d) => d.title), ['Synthetic oat bowl']);
    // Blocked, not fully identified and not judgeable are all left out and counted.
    expect(strict.hidden, 3);
    // A line that is not identified is never sent for evaluation as if it were complete.
    expect(f.evaluations.map((e) => e['ingredient_ids']), [
      ['oats'],
      ['egg'],
      ['mystery'],
    ]);
    expect(
      f.evaluations.every((e) => (e['member_ids'] as List).single == 'me'),
      true,
    );
    final server = f.requests.where(
      (r) => r.url.host == 'mealshoprecipes.luehr.dev',
    );
    expect(server, isNotEmpty);
    for (final request in server) {
      expect(request.method, 'GET');
      expect(request.headers.containsKey('authorization'), false);
      expect(request.body, isEmpty);
      expect(request.url.toString(), isNot(contains('egg')));
      // Only the public list and the published items are requested.
      expect(
        request.url.toString(),
        anyOf(
          'https://mealshoprecipes.luehr.dev/v1/recipes?language=en&limit=50',
          matches(
            r'^https://mealshoprecipes\.luehr\.dev/v1/recipes/rec-[0-9a-f]{32}$',
          ),
        ),
      );
    }
    // Without hard rules every published dish is offered and nothing is evaluated.
    f.evaluations.clear();
    final open = await Starter(api).load(person(), 'en');
    expect(open.dishes, hasLength(4));
    expect(open.hidden, 0);
    expect(f.evaluations, isEmpty);
    // An unreachable server is a named failure, not an empty result.
    f.published = null;
    await expectLater(
      Starter(api).load(person(), 'en'),
      throwsA(
        isA<ApiFailure>().having((e) => e.code, 'code', 'starter_unreachable'),
      ),
    );
    f.controller.dispose();
  });

  testWidgets(
    'dishes are rated, saved as a statement, shown again and replaced by training again',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      tester.view.physicalSize = const Size(600, 3000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      f.published = [
        published(1, 'Synthetic oat bowl', ['oats']),
        published(2, 'Synthetic egg dish', ['egg']),
        published(3, 'Synthetic soup', ['oats']),
      ];
      await tester.pumpWidget(
        app(TasteScreen(HouseholdApi(f.controller), person())),
      );
      await tester.pumpAndSettle();
      // Nothing is fetched before the button is tapped.
      expect(
        f.requests.where((r) => r.url.host == 'mealshoprecipes.luehr.dev'),
        isEmpty,
      );
      expect(find.textContaining('mealshoprecipes.luehr.dev'), findsOneWidget);
      await tester.tap(find.byKey(const Key('taste_fetch')));
      await tester.pumpAndSettle();
      expect(find.text('Synthetic oat bowl'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('taste_save')))
            .onPressed,
        isNull,
      );
      await tester.tap(find.byKey(Key('taste_${rec(2)}_dislike')));
      await tester.tap(find.byKey(Key('taste_${rec(3)}_like')));
      await tester.tap(find.byKey(Key('taste_${rec(1)}_like')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('taste_save')));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      final saved = f.taste['me']!;
      expect(saved['source'], 'https://mealshoprecipes.luehr.dev');
      // Liked dishes first in the order shown, then the rest; unrated ones are not kept.
      expect(
        objects(saved['dishes']).map((d) => '${d['rating']} ${d['title']}'),
        [
          'like Synthetic oat bowl',
          'like Synthetic soup',
          'dislike Synthetic egg dish',
        ],
      );
      expect(objects(saved['dishes']).first['tags'], ['vegan']);
      // Liked dishes, and only those, now wait for review with their source and wording.
      expect(f.suggestions.map((s) => s['source_url']), [
        'https://mealshoprecipes.luehr.dev/v1/recipes/${rec(1)}',
        'https://mealshoprecipes.luehr.dev/v1/recipes/${rec(3)}',
      ]);
      final original = object(f.suggestions.first['original']);
      expect(original['title'], 'Synthetic oat bowl');
      expect(original['author'], 'Synthetic cook');
      expect(original['yield_text'], '4 servings');
      expect(original['ingredients'], ['100 g oats']);
      expect(objects(original['steps']).single['text'], 'Cook gently.');
      expect(find.textContaining('wait under Recipes'), findsOneWidget);
      expect(find.textContaining('Stated at setup'), findsOneWidget);
      expect(find.text('Not for me'), findsOneWidget);
      // Training again replaces the statement.
      await tester.tap(find.byKey(const Key('taste_fetch')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(Key('taste_${rec(2)}_neutral')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('taste_save')));
      await tester.pumpAndSettle();
      expect(objects(f.taste['me']!['dishes']).map((d) => d['rating']), [
        'neutral',
      ]);
      // And it can be removed on its own.
      await tester.tap(find.text('Remove statement').last);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Remove statement'));
      await tester.pumpAndSettle();
      expect(f.taste, isEmpty);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );

  for (final language in ['en', 'de']) {
    testWidgets(
      'no dishes and an unreachable server are explained at 320 dp and 200 % in $language',
      (tester) async {
        final f = ContentFixture();
        await f.start(language: language);
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        f.published = [
          published(1, 'Synthetischer Hafer mit sehr langem Titel', [
            'oats',
          ], language: 'de'),
        ];
        await tester.pumpWidget(
          app(
            TasteScreen(HouseholdApi(f.controller), person()),
            language: language,
            scale: 2,
          ),
        );
        await tester.pumpAndSettle();
        Future<void> fetch() async {
          await tester.scrollUntilVisible(
            find.byKey(const Key('taste_fetch')),
            200,
          );
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const Key('taste_fetch')));
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull);
        }

        // Dishes in another language are offered when none exist in the app language.
        await fetch();
        expect(find.byKey(Key('taste_${rec(1)}')), findsOneWidget);
        await tester.scrollUntilVisible(
          find.byKey(const Key('taste_save')),
          200,
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        f.published = [];
        await tester.pumpWidget(
          app(
            TasteScreen(HouseholdApi(f.controller), person()),
            language: language,
            scale: 2,
          ),
        );
        await tester.pumpAndSettle();
        await fetch();
        expect(find.byKey(const Key('taste_save')), findsNothing);
        await tester.pumpWidget(const SizedBox());
        f.published = null;
        await tester.pumpWidget(
          app(
            TasteScreen(HouseholdApi(f.controller), person()),
            language: language,
            scale: 2,
          ),
        );
        await tester.pumpAndSettle();
        await fetch();
        // The failure is explained and the button stays available for another try.
        await tester.scrollUntilVisible(
          find.byKey(const Key('taste_fetch')),
          200,
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        f.controller.dispose();
      },
    );
  }
}
