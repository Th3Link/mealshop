import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/content/api.dart';
import 'package:mealshop/ui/add_recipe.dart';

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

void main() {
  suggestionTests();
  for (final language in ['en', 'de']) {
    testWidgets(
      'add recipe offers four ways and fits 320 dp at 200 % in $language',
      (tester) async {
        final f = ContentFixture();
        await f.start(language: language);
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          app(
            AddRecipe(HouseholdApi(f.controller)),
            language: language,
            scale: 2,
          ),
        );
        await tester.pumpAndSettle();
        for (final way in ['empty', 'link', 'photo', 'text']) {
          await tester.scrollUntilVisible(
            find.byKey(Key('add_recipe_$way')),
            way == 'empty' ? 200 : -200,
          );
          expect(tester.takeException(), isNull);
        }
        expect(tester.takeException(), isNull);
        await tester.ensureVisible(find.byKey(const Key('add_recipe_text')));
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(const Key('add_recipe_text')));
        await tester.pumpAndSettle();
        await tester.enterText(
          find.byKey(const ValueKey('add_recipe_text_field')),
          language == 'de'
              ? 'Brei\n2 Portionen\n2,5 kg Haferflocken\n3 Tomaten'
              : 'Porridge\n2 servings\n2.5 kg oats\n3 tomatoes',
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(
          find.textContaining(language == 'de' ? '2,5 kg' : '2.5 kg'),
          findsWidgets,
        );
        await tester.pumpWidget(const SizedBox());
        f.controller.dispose();
      },
    );
  }

  testWidgets(
    'typed text is previewed, reviewed line by line and saved as the household\'s own recipe',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      // Tall enough that the lazily built lists show every row.
      tester.view.physicalSize = const Size(600, 4000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      Json? saved;
      f.respond = (request) async {
        if (!request.url.path.endsWith('/recipes')) return null;
        if (request.method == 'POST') {
          saved = object(jsonDecode(request.body));
          return http.Response(jsonEncode({'id': 'recipe-00000007'}), 201);
        }
        return http.Response(jsonEncode({'recipes': <Json>[]}), 200);
      };
      String? result;
      await tester.pumpWidget(
        app(
          Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await Navigator.push<String>(
                context,
                MaterialPageRoute(
                  builder: (_) => RecipeTextEntry(HouseholdApi(f.controller)),
                ),
              ),
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(find.text('What is read from your text appears here.'), findsOne);
      await tester.enterText(
        find.byKey(const ValueKey('add_recipe_text_field')),
        [
          'Synthetic porridge',
          'For 2 servings',
          'Ingredients:',
          '200 g oats',
          '1-2 eggs',
          '1 synthetic alias',
          '3 tomatoes',
          'Method',
          '1. Mix carefully.',
        ].join('\n'),
      );
      await tester.pumpAndSettle();
      expect(find.text('Synthetic porridge'), findsOneWidget);
      expect(find.text('Servings: 2'), findsOneWidget);
      expect(find.text('200 g · ingredient found'), findsOneWidget);
      // A range is not one amount, so the whole line stays unresolved.
      expect(
        find.text('amount not clear · you choose the ingredient in the review'),
        findsOneWidget,
      );
      // An alias shared by two ingredients and an unknown food identify nothing.
      expect(
        find.text('1 piece · you choose the ingredient in the review'),
        findsOneWidget,
      );
      expect(
        find.text('3 piece · you choose the ingredient in the review'),
        findsOneWidget,
      );
      expect(find.text('1. Mix carefully.'), findsOneWidget);

      await tester.ensureVisible(find.byKey(const Key('add_recipe_review')));
      await tester.tap(find.byKey(const Key('add_recipe_review')));
      await tester.pumpAndSettle();
      expect(find.text('Review recipe'), findsOneWidget);
      expect(find.text('Mapped · check amount below'), findsOneWidget);
      expect(find.text('Choose matching ingredient'), findsNWidgets(3));
      final save = find.widgetWithText(FilledButton, 'Save');
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      // Lines that are not identified are removed on purpose, never dropped silently.
      for (final line in [1, 2, 3]) {
        final tile = find.byKey(Key('source_line_$line'));
        await tester.tap(
          find.descendant(of: tile, matching: find.byType(IconButton)),
        );
        await tester.pumpAndSettle();
      }
      await tester.tap(save);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(result, 'recipe-00000007');
      expect(saved!['title'], 'Synthetic porridge');
      expect(saved!['servings'], 2);
      expect(saved!.containsKey('origin'), isFalse);
      expect(saved!['lines'], [
        {
          'id': 'line-text-0',
          'ingredient_id': 'oats',
          'quantity': {'amount': '200', 'unit': 'g'},
        },
      ]);
      expect(objects(saved!['steps']).single['instruction'], 'Mix carefully.');
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );
}

/// A liked starter dish as it waits in the inbox.
Json waitingSuggestion() => {
  'id': 'suggestion-${'1'.padLeft(32, '0')}',
  'actor': 'alice',
  'received_at': 1795996800,
  'source_url': 'https://mealshoprecipes.luehr.dev/v1/recipes/rec-${'7' * 32}',
  'note': 'Liked at setup. Published under CC0-1.0.',
  'original': {
    'title': 'Synthetic oat bowl',
    'author': 'Synthetic cook',
    'language': 'en',
    'yield_text': '4 servings',
    'ingredients': ['200 g oats', '3 tomatoes'],
    'steps': [
      {'text': 'Cook gently.', 'section': null},
    ],
    'prep_time': null,
    'cook_time': null,
    'total_time': null,
  },
};

void suggestionTests() {
  testWidgets(
    'a waiting suggestion is reviewed like an import, saved with its source and then leaves',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      tester.view.physicalSize = const Size(600, 4000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      f.suggestions.add(waitingSuggestion());
      String? result;
      await tester.pumpWidget(
        app(
          Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await Navigator.push<String>(
                context,
                MaterialPageRoute(
                  builder: (_) => AddRecipe(HouseholdApi(f.controller)),
                ),
              ),
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(find.text('Waiting for your review (1)'), findsOneWidget);
      expect(
        find.text('2 Ingredients · mealshoprecipes.luehr.dev'),
        findsOneWidget,
      );
      await tester.tap(find.text('Synthetic oat bowl'));
      await tester.pumpAndSettle();
      // The exactly named ingredient is filled in with its exact amount; the other line is not.
      expect(find.text('Review recipe'), findsOneWidget);
      expect(find.text('Mapped · check amount below'), findsOneWidget);
      expect(find.text('Choose matching ingredient'), findsOneWidget);
      final save = find.widgetWithText(FilledButton, 'Save');
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      expect(f.imported, isEmpty);
      expect(f.suggestions, hasLength(1));
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
      expect(result, isNull);
    },
  );

  testWidgets('a suggestion can be removed and the list hides when empty', (
    tester,
  ) async {
    final f = ContentFixture();
    await f.start();
    f.suggestions.add(waitingSuggestion());
    await tester.pumpWidget(app(AddRecipe(HouseholdApi(f.controller))));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Remove suggestion'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Remove suggestion'));
    await tester.pumpAndSettle();
    expect(f.suggestions, isEmpty);
    expect(find.textContaining('Waiting for your review'), findsNothing);
    expect(find.byKey(const Key('add_recipe_text')), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    f.controller.dispose();
  });
}
