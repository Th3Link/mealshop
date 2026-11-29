import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:mealshop/capture/dictation.dart';

import 'dictation_clip.dart';

/// Local evidence only (`scripts/mobile.py integration --dictation`): it fetches the real model.
void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  testWidgets(
    'pinned model download resumes, is verified, recognises offline and can be removed',
    (tester) async {
      const device = Dictation();
      // MEALSHOP_SPEECH_MODEL=compact measures the smaller model instead.
      final model = speechModels.firstWhere(
        (m) => m.id == const String.fromEnvironment('MEALSHOP_SPEECH_MODEL'),
        orElse: () => speechModels.first,
      );
      Future<void> wait(bool Function(Map<String, dynamic>) done) async {
        for (var attempt = 0; attempt < 1200; attempt++) {
          if (done(await device.status(model))) return;
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 250)),
          );
        }
        fail('The speech model step did not finish in time');
      }

      await device.remove(model);
      var status = await device.status(model);
      expect(status['available'], true);
      expect(status['ready'], false);
      await device.download(model);
      await wait(
        (s) => (s['downloaded'] as int) > 4000000 || s['downloading'] != true,
      );
      await device.cancelDownload();
      await wait((s) => s['downloading'] != true);
      status = await device.status(model);
      expect(status['ready'], false);
      final partial = status['downloaded'] as int;
      expect(partial, greaterThan(0));
      await device.download(model);
      await wait((s) => s['downloading'] != true);
      status = await device.status(model);
      expect(status['error'], isNull);
      expect(status['ready'], true);
      expect(status['downloaded'], model.bytes);
      final started = DateTime.now();
      final text = await device.recognize(
        base64Decode(dictationClip),
        'de',
        model,
      );
      final spent = DateTime.now().difference(started).inMilliseconds;
      // Synthetic sentence only; real dictation is never printed or logged.
      // ignore: avoid_print
      print(
        'MEALSHOP_VERIFY_DICTATION model=${model.id} resumed_from=$partial ms=$spent text=$text',
      );
      expect(text.toLowerCase(), contains('mehl'));
      expect(text, contains('200'));
      await device.remove(model);
      expect((await device.status(model))['ready'], false);
    },
    timeout: const Timeout(Duration(minutes: 8)),
  );
}
