import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:mealshop/capture/import.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/content/api.dart';
import 'package:mealshop/ui/recipe_editor.dart';
import 'package:mealshop/ui/label_capture.dart';
import 'package:mealshop/ui/capture_classify.dart';
import 'package:mealshop/ui/content_common.dart';

import 'content_fixtures.dart';
import 'people_library_test.dart' show app;

Json preview() => {
  'preview_id': 'import-${'a' * 64}',
  'expires_at': 1,
  'requested_url': 'https://example.org/original',
  'final_url': null,
  'method': 'manual',
  'retrieved_at': null,
  'candidates': [
    {
      ...blankCandidate(),
      'title': 'Synthetic source',
      'language': 'de',
      'ingredients': ['1 cup oats', '0,250001 g salt'],
      'steps': [
        {'text': 'Mix', 'section': null},
      ],
    },
  ],
};
void main() {
  test('metric suggestions keep exact precision and leave cups ranges and separators unresolved', () {
    expect(metricSuggestion('0,250001 g Salz', 'de'), {
      'amount': '0.250001',
      'unit': 'g',
    });
    expect(metricSuggestion('1 cup oats', 'en'), isNull);
    expect(metricSuggestion('1-2 g salt', 'en'), isNull);
    expect(metricSuggestion('1,000 g salt', 'en'), isNull);
    expect(metricSuggestion('1.000 g salt', 'de'), isNull);
    expect(metricSuggestion('50 ml water', 'en'), isNull);
  });
  test('lost import response survives process recreation with identical frozen key and body', () async {
    final f = ContentFixture();
    await f.start();
    final bodies = <String>[];
    f.respond = (request) async {
      if (request.url.path.endsWith('/imports')) {
        bodies.add(request.body);
        if (bodies.length == 1) throw const ApiFailure('request_failed');
        return http.Response(jsonEncode({'id': 'recipe-00000042'}), 201);
      }
      return null;
    };
    final api = HouseholdApi(f.controller),
        session = ImportSession(HouseholdApi(f.controller), preview(), 0);
    final recipe = object(recipeRecord()['recipe']);
    await expectLater(session.submit(recipe), throwsA(isA<ApiFailure>()));
    final recovered = ImportSession.restore(api)!;
    expect(recovered.frozen, isTrue);
    expect(
      await recovered.submit({
        ...recipe,
        'title': 'Must not change the dispatched request',
      }),
      'recipe-00000042',
    );
    expect(bodies[1], bodies[0]);
    expect(f.controller.draft(ImportSession.key), isNull);
    f.controller.dispose();
  });
  test('current role and household guard retained imports and unsupported draft formats', () async {
    final f = ContentFixture();
    await f.start();
    final api = HouseholdApi(f.controller),
        session = ImportSession(HouseholdApi(f.controller), preview(), 0);
    await session.retain(session.seed());
    f.controller.selected = 'home-other';
    await expectLater(
      session.submit(object(recipeRecord()['recipe'])),
      throwsA(isA<ApiFailure>()),
    );
    expect(api.current, isFalse);
    f.controller.selected = 'home-1';
    await f.controller.saveDraft(ImportSession.key, {'version': 99});
    expect(
      () => ImportSession.restore(HouseholdApi(f.controller)),
      throwsA(isA<ApiFailure>()),
    );
    f.controller.dispose();
  });
  testWidgets(
    'import review shows unresolved source lines and cannot save an incomplete mapping',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      final session = ImportSession(HouseholdApi(f.controller), preview(), 0);
      await tester.pumpWidget(
        app(RecipeEditor(HouseholdApi(f.controller), importSession: session)),
      );
      await tester.pumpAndSettle();
      expect(find.text('1 cup oats'), findsWidgets);
      expect(find.text('Choose matching ingredient'), findsWidgets);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );
  testWidgets(
    'label review at narrow width and 200 percent scale keeps original unknown basis visible',
    (tester) async {
      final f = ContentFixture();
      await f.start(language: 'de');
      tester.view.physicalSize = const Size(320, 1000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        app(
          MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(2)),
            child: LabelCapture(HouseholdApi(f.controller)),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Declared label values'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );
  testWidgets(
    'readers can inspect label declarations without an editable or save control',
    (tester) async {
      final f = ContentFixture();
      await f.start(role: 'reader');
      final value = {
        'basis': 'per 100 ml',
        'photo': {
          'image_id': 'image-00000001.png',
          'text': 'Synthetic salt label',
          'engine': 'manual_transcription',
          'score': null,
        },
        'values': [
          {
            'name': 'Salt',
            'value': '0.250001',
            'unit': 'g',
            'qualifier': 'less_than',
            'definition': null,
          },
        ],
        'reviewed': true,
      };
      await tester.pumpWidget(
        app(LabelCapture(HouseholdApi(f.controller), value: value)),
      );
      await tester.pumpAndSettle();
      expect(find.text('per 100 ml'), findsOneWidget);
      expect(find.textContaining('0.250001'), findsOneWidget);
      expect(find.byType(TextFormField), findsNothing);
      expect(find.text('Use reviewed label'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );
  testWidgets(
    'recognised photo lines are pre-assigned by the text rules and stay correctable',
    (tester) async {
      tester.view.physicalSize = const Size(600, 2000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      Json? result;
      await tester.pumpWidget(
        app(
          Builder(
            builder: (context) => TextButton(
              onPressed: () async => result = await Navigator.push<Json>(
                context,
                MaterialPageRoute(
                  builder: (_) => const CaptureClassify(
                    'Synthetic title\nFor 4 servings\nIngredients:\n- 1 cup oats\n'
                    '• 2,5 kg salt\nMethod\n1. Mix gently\nPrinted by a synthetic press',
                  ),
                ),
              ),
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      // Headings stay with the original; list markers are removed, wording is not changed.
      expect(find.text('Original only'), findsNWidgets(2));
      expect(find.text('Title'), findsOneWidget);
      expect(find.text('Servings'), findsOneWidget);
      expect(find.text('Ingredients'), findsNWidgets(2));
      expect(find.text('1 cup oats'), findsOneWidget);
      // The footer was read as a step; the cook takes it out again.
      await tester.tap(find.byType(PopupMenuButton<String>).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Original only').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(result!['title'], 'Synthetic title');
      expect(result!['yield_text'], 'For 4 servings');
      expect(result!['ingredients'], ['1 cup oats', '2,5 kg salt']);
      expect(objects(result!['steps']).map((s) => s['text']), ['Mix gently']);
      await tester.pumpWidget(const SizedBox());
    },
  );
  test('photo and suggestion text is seeded by the text rules, a website import is not', () async {
    final f = ContentFixture();
    await f.start();
    final api = HouseholdApi(f.controller);
    final items = objects(catalogue()['ingredients']);
    Json source(bool photo, {String method = 'json_ld'}) => {
      ...preview(),
      'method': photo ? 'photo' : method,
      if (photo) 'capture': {'image_id': 'image-1', 'text': 'synthetic'},
      'candidates': [
        {
          ...blankCandidate(),
          'title': 'Synthetic source',
          'language': 'de',
          'yield_text': 'Für 4 Personen',
          'ingredients': [
            '2,5 kg Haferflocken',
            '1-2 Eier',
            '3 Ei',
            '2 EL synthetic alias',
            '1.500 g Haferflocken',
          ],
          'steps': <Json>[],
        },
      ],
    };
    final photo = ImportSession(api, source(true), 0).seed(catalogue: items);
    expect(photo['servings'], 4);
    // Exact German decimal; a count without a weight; an ambiguous separator stays empty.
    // A range and an alias shared by two ingredients identify nothing.
    expect(photo['lines'], [
      {
        'id': 'line-import-0',
        'ingredient_id': 'oats',
        'quantity': {'amount': '2.5', 'unit': 'kg'},
      },
      {
        'id': 'line-import-2',
        'ingredient_id': 'egg',
        'quantity': {'amount': '3', 'unit': 'piece'},
      },
      {
        'id': 'line-import-4',
        'ingredient_id': 'oats',
        'quantity': {'amount': '', 'unit': 'g'},
      },
    ]);
    // Without the ingredient list nothing is identified.
    expect(ImportSession(api, source(true), 0).seed()['lines'], isEmpty);
    final link = ImportSession(api, source(false), 0).seed(catalogue: items);
    expect(link['servings'], isNull);
    expect(link['lines'], isEmpty);
    // A suggestion handed in as text is read like the photo's text.
    final suggested = ImportSession(
      api,
      source(false, method: 'manual'),
      0,
    ).seed(catalogue: items);
    expect(suggested['servings'], 4);
    expect(suggested['lines'], photo['lines']);
    f.controller.dispose();
  });
  testWidgets(
    'wide original photos keep both source edges visible and open a zoomable view',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      final png = await tester.runAsync(() async {
        final r = ui.PictureRecorder(), c = ui.Canvas(r);
        c.drawColor(const ui.Color(0xffffffff), ui.BlendMode.src);
        c.drawRect(
          const ui.Rect.fromLTWH(0, 0, 40, 100),
          ui.Paint()..color = const ui.Color(0xffff0000),
        );
        c.drawRect(
          const ui.Rect.fromLTWH(360, 0, 40, 100),
          ui.Paint()..color = const ui.Color(0xff0000ff),
        );
        final p = r.endRecording(), image = await p.toImage(400, 100);
        p.dispose();
        final b = (await image.toByteData(format: ui.ImageByteFormat.png))!
            .buffer
            .asUint8List();
        image.dispose();
        return b;
      });
      f.respond = (request) async =>
          request.url.path.endsWith('/images/image-00000001.png')
          ? http.Response.bytes(
              png!,
              200,
              headers: {'content-type': 'image/png'},
            )
          : null;
      const key = ValueKey('source-boundary');
      await tester.pumpWidget(
        app(
          Scaffold(
            body: RepaintBoundary(
              key: key,
              child: SizedBox(
                width: 320,
                child: PrivateImage(
                  HouseholdApi(f.controller),
                  '${HouseholdApi(f.controller).domain}/household/images/image-00000001.png',
                  original: true,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.runAsync(() async {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      });
      await tester.pumpAndSettle();
      expect(find.byType(Image), findsOneWidget);
      await tester.runAsync(
        () => precacheImage(
          tester.widget<Image>(find.byType(Image)).image,
          tester.element(find.byType(Image)),
        ),
      );
      await tester.pumpAndSettle();
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      await tester.runAsync(() async {
        final raster = await boundary.toImage();
        expect(raster.width, 320);
        final pixels = await raster.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        );
        expect(
          pixels!.getUint8((100 * raster.width + 2) * 4),
          greaterThan(200),
        );
        expect(
          pixels.getUint8((100 * raster.width + 317) * 4 + 2),
          greaterThan(200),
        );
        raster.dispose();
      });
      await tester.tap(find.text('Open original image'));
      await tester.pumpAndSettle();
      expect(find.byType(InteractiveViewer), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );
}
