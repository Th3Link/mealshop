import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../connection/nextcloud.dart';

typedef SpeechModel = ({
  String id,
  String name,
  String url,
  String sha256,
  int bytes,
});

// The operator's mirror (FL-MIRROR B): unchanged copies of the upstream files recorded as
// `source` in `speech.json`, stored under their SHA-256.
const _mirror = 'https://models.luehr.dev';

/// The speech models the app may fetch, most accurate first. Must equal `speech.json` (checked
/// by a test). German needs the larger one to be usable; see ADR 0046 for the measurement.
const speechModels = <SpeechModel>[
  (
    id: 'accurate',
    name: 'ggml-small-q5_1.bin',
    url:
        '$_mirror/whisper-small-q5_1/1/ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb',
    sha256: 'ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb',
    bytes: 190085487,
  ),
  (
    id: 'compact',
    name: 'ggml-base-q5_1.bin',
    url:
        '$_mirror/whisper-base-q5_1/1/422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898',
    sha256: '422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898',
    bytes: 59707625,
  ),
];

extension SpeechModelSize on SpeechModel {
  int get megabytes => (bytes / 1000000).round();
}

/// On-device dictation (F42, ADR 0046). Audio and text never leave the device.
class Dictation {
  const Dictation();
  static const channel = MethodChannel('org.mealshop/dictation');

  /// Replaced in tests.
  static Dictation instance = const Dictation();
  static bool get offered =>
      !kIsWeb && defaultTargetPlatform == TargetPlatform.android;

  Future<T?> _call<T>(
    String method,
    SpeechModel model, [
    Json extra = const {},
  ]) async {
    try {
      return await channel.invokeMethod<T>(method, {
        'name': model.name,
        ...extra,
      });
    } on MissingPluginException {
      throw const ApiFailure('dictation_unavailable');
    } on PlatformException catch (error) {
      throw ApiFailure(
        error.code == 'dictation_permission' || error.code == 'dictation_model'
            ? error.code
            : 'dictation_failed',
      );
    }
  }

  Future<Json> status(SpeechModel model) async {
    try {
      return object(
        await channel.invokeMapMethod<String, dynamic>('status', {
          'name': model.name,
        }),
      );
    } on MissingPluginException {
      return {'available': false};
    } on PlatformException {
      return {'available': false};
    }
  }

  Future<void> download(SpeechModel model) => _call<void>('download', model, {
    'url': model.url,
    'sha256': model.sha256,
    'bytes': model.bytes,
  });
  Future<void> cancelDownload() =>
      _call<void>('cancelDownload', speechModels.first);
  Future<void> remove(SpeechModel model) => _call<void>('remove', model);
  Future<bool> permission() async =>
      await _call<bool>('permission', speechModels.first) == true;
  Future<void> start() => _call<void>('start', speechModels.first);
  Future<void> cancel() => _call<void>('cancel', speechModels.first);
  Future<String> finish(String language, SpeechModel model) async =>
      await _call<String>('finish', model, {'language': language}) ?? '';
  Future<String> recognize(
    Uint8List samples,
    String language,
    SpeechModel model,
  ) async =>
      await _call<String>('recognize', model, {
        'samples': samples,
        'language': language,
      }) ??
      '';
}
