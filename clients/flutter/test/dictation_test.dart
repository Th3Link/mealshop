import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mealshop/capture/dictation.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/ui/content_common.dart';
import 'package:mealshop/ui/privacy.dart';

class FakeDictation extends Dictation {
  final ready = <String>{};
  bool permitted = false, grant = true, recording = false;
  String? downloading, error, spoken, used;
  int asked = 0;
  final downloads = <String>[], removed = <String>[];
  String heard = 'Synthetic heard text';
  final calls = <String>[];
  @override
  Future<Json> status(SpeechModel model) async => {
    'available': true,
    'ready': ready.contains(model.id),
    'downloaded': ready.contains(model.id) ? model.bytes : 0,
    'downloading': downloading == model.id,
    'error': error,
    'recording': recording,
    'seconds': 3,
  };
  @override
  Future<void> download(SpeechModel model) async {
    downloads.add(model.id);
    downloading = model.id;
  }

  @override
  Future<void> cancelDownload() async => downloading = null;
  @override
  Future<void> remove(SpeechModel model) async {
    removed.add(model.id);
    ready.remove(model.id);
  }

  @override
  Future<bool> permission() async {
    asked++;
    return permitted = grant;
  }

  @override
  Future<void> start() async {
    if (!permitted) throw const ApiFailure('dictation_permission');
    calls.add('start');
    recording = true;
  }

  @override
  Future<void> cancel() async {
    calls.add('cancel');
    recording = false;
  }

  @override
  Future<String> finish(String language, SpeechModel model) async {
    spoken = language;
    used = model.id;
    recording = false;
    return heard;
  }

  @override
  Future<String> recognize(
    Uint8List samples,
    String language,
    SpeechModel model,
  ) async => heard;
}

Widget app(Widget child, {String language = 'en', double scale = 1}) =>
    MaterialApp(
      locale: Locale(language),
      supportedLocales: const [Locale('en'), Locale('de')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      builder: (context, page) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(scale)),
        child: page!,
      ),
      home: Scaffold(body: child),
    );

void main() {
  late FakeDictation fake;
  setUp(() => Dictation.instance = fake = FakeDictation());
  tearDown(() => Dictation.instance = const Dictation());

  test('the app fetches exactly the pinned speech models', () {
    final pins = [
      for (final pin
          in object(
                jsonDecode(File('speech.json').readAsStringSync()),
              )['models']
              as List)
        object(pin),
    ];
    expect(pins, hasLength(speechModels.length));
    for (final (index, model) in speechModels.indexed) {
      expect(pins[index]['id'], model.id);
      expect(pins[index]['name'], model.name);
      expect(pins[index]['url'], model.url);
      expect(pins[index]['sha256'], model.sha256);
      expect(pins[index]['bytes'], model.bytes);
      expect(model.url, startsWith('https://'));
      // Stored under its checksum on the operator's mirror, so the address cannot move to
      // another file; the upstream it was copied from is an immutable revision.
      expect(model.url, endsWith('/${model.sha256}'));
      expect(pins[index]['source'], isNot(contains('/resolve/main/')));
      expect(model.bytes, lessThanOrEqualTo(268435456));
    }
  });

  testWidgets(
    'nothing is fetched or recorded before consent; reviewed text is appended',
    (tester) async {
      var value = 'Typed before';
      await tester.pumpWidget(
        app(
          EditText(
            'allergy_notes',
            value,
            (v) => value = v,
            lines: 3,
            max: 4000,
            dictation: true,
          ),
        ),
      );
      await tester.tap(find.byTooltip('Dictate'));
      await tester.pumpAndSettle();
      expect(find.text('Speech recognition on this phone'), findsOneWidget);
      expect(find.text('More accurate (190 MB)'), findsOneWidget);
      expect(find.text('Smaller and faster (60 MB)'), findsOneWidget);
      expect(fake.downloads, isEmpty);
      expect(fake.asked, 0);
      await tester.ensureVisible(
        find.byKey(const ValueKey('dictation_download_compact')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('dictation_download_compact')),
      );
      await tester.pump();
      expect(fake.downloads, ['compact']);
      expect(find.text('Downloading the speech model'), findsOneWidget);
      expect(find.text('0 / 60 MB'), findsOneWidget);
      fake
        ..ready.add('compact')
        ..downloading = null;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pump();
      // The microphone purpose is stated before Android asks.
      expect(find.textContaining('only while this sheet'), findsOneWidget);
      expect(fake.asked, 0);
      await tester.tap(find.byKey(const ValueKey('dictation_allow')));
      await tester.pump();
      await tester.pump();
      expect(fake.asked, 1);
      expect(find.text('Listening – speak now'), findsOneWidget);
      await tester.tap(find.text('Deutsch'));
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('dictation_stop')));
      await tester.pumpAndSettle();
      expect(fake.spoken, 'de');
      expect(fake.used, 'compact');
      // The text is shown for correction first and is not in the answer yet.
      expect(value, 'Typed before');
      await tester.enterText(
        find.byKey(const ValueKey('dictation_text')),
        'Corrected text',
      );
      await tester.tap(find.byKey(const ValueKey('dictation_insert')));
      await tester.pumpAndSettle();
      expect(value, 'Typed before\nCorrected text');
      expect(find.text('Typed before\nCorrected text'), findsOneWidget);
    },
  );

  testWidgets('a refused microphone or model keeps typing available', (
    tester,
  ) async {
    var value = '';
    fake
      ..ready.add('accurate')
      ..grant = false;
    await tester.pumpWidget(
      app(EditText('tags', value, (v) => value = v, dictation: true)),
    );
    await tester.tap(find.byTooltip('Dictate'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('dictation_allow')));
    await tester.pumpAndSettle();
    expect(find.textContaining('microphone is not allowed'), findsOneWidget);
    expect(fake.calls, isEmpty);
    await tester.tap(find.text('Not now, I will type'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField), 'Typed instead');
    expect(value, 'Typed instead');
    // Leaving while listening discards the recording.
    fake
      ..grant = true
      ..permitted = true;
    await tester.tap(find.byTooltip('Dictate'));
    await tester.pumpAndSettle();
    expect(find.text('Listening – speak now'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(fake.calls, ['start', 'cancel']);
    expect(value, 'Typed instead');
  });

  testWidgets('a failed download says so and can be retried', (tester) async {
    await tester.pumpWidget(app(EditText('tags', '', (_) {}, dictation: true)));
    await tester.tap(find.byTooltip('Dictate'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('dictation_download_accurate')));
    await tester.pump();
    fake
      ..downloading = null
      ..error = 'dictation_model_invalid';
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump();
    expect(find.textContaining('did not match its checksum'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('dictation_download_accurate')),
      findsOneWidget,
    );
  });

  testWidgets('downloaded speech models can be removed from the privacy page', (
    tester,
  ) async {
    fake.ready.addAll(['accurate', 'compact']);
    await tester.pumpWidget(app(const SpeechModelTile()));
    await tester.pumpAndSettle();
    expect(find.textContaining('On this device: 190 MB'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('speech_model_remove_accurate')),
    );
    await tester.pumpAndSettle();
    expect(fake.removed, ['accurate']);
    expect(find.textContaining('On this device: 60 MB'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('speech_model_remove_compact')));
    await tester.pumpAndSettle();
    expect(find.textContaining('Not downloaded'), findsOneWidget);
  });

  for (final language in ['en', 'de']) {
    testWidgets('dictation sheet fits 320 dp at 200 % in $language', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      Future<void> open() async {
        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(
          app(
            EditText('tags', '', (_) {}, dictation: true),
            language: language,
            scale: 2,
          ),
        );
        await tester.tap(find.byType(IconButton));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      }

      await open(); // model consent
      fake.ready.add('accurate');
      await open(); // microphone purpose
      fake.permitted = true;
      await open(); // listening
      await tester.ensureVisible(find.byKey(const ValueKey('dictation_stop')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('dictation_stop')));
      await tester.pumpAndSettle(); // review
      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey('dictation_insert')), findsOneWidget);
    });
  }
}
