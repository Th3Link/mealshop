import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../capture/dictation.dart';
import '../connection/nextcloud.dart';
import 'messages.dart';

/// Records, recognises on the device and returns the text the user confirmed, or null.
Future<String?> dictate(BuildContext context) => showModalBottomSheet<String>(
  context: context,
  isScrollControlled: true,
  showDragHandle: true,
  builder: (_) => const DictationSheet(),
);

enum _Stage { loading, model, downloading, purpose, listening, working, review }

class DictationSheet extends StatefulWidget {
  const DictationSheet({super.key});
  @override
  State<DictationSheet> createState() => _DictationSheetState();
}

class _DictationSheetState extends State<DictationSheet> {
  final text = TextEditingController();
  _Stage stage = _Stage.loading;
  String? problem;
  String? language;
  SpeechModel? model;
  int downloaded = 0, seconds = 0;
  Timer? timer;
  Dictation get device => Dictation.instance;

  @override
  void initState() {
    super.initState();
    unawaited(begin());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    language ??= Localizations.localeOf(context).languageCode == 'de'
        ? 'de'
        : 'en';
  }

  @override
  void dispose() {
    timer?.cancel();
    if (stage == _Stage.listening) {
      unawaited(device.cancel().catchError((Object _) {}));
    }
    text.dispose();
    super.dispose();
  }

  void show(_Stage next, {String? failure}) {
    if (!mounted) return;
    setState(() {
      stage = next;
      problem = failure;
    });
  }

  Future<void> begin() async {
    final states = [for (final m in speechModels) await device.status(m)];
    if (states.any((s) => s['available'] != true)) {
      return show(_Stage.review, failure: 'dictation_unavailable');
    }
    // A model that is already on the device wins; otherwise follow a running download.
    for (final key in ['ready', 'downloading']) {
      final found = states.indexWhere((s) => s[key] == true);
      if (found < 0) continue;
      model = speechModels[found];
      return key == 'ready' ? listen(ask: false) : watchDownload();
    }
    show(_Stage.model);
  }

  Future<void> download(SpeechModel chosen) async {
    model = chosen;
    try {
      await device.download(chosen);
      watchDownload();
    } on ApiFailure {
      show(_Stage.model, failure: 'dictation_download');
    }
  }

  void watchDownload() {
    show(_Stage.downloading);
    timer?.cancel();
    timer = Timer.periodic(const Duration(milliseconds: 400), (_) async {
      final status = await device.status(model!);
      if (!mounted || stage != _Stage.downloading) return;
      if (status['ready'] == true) {
        timer?.cancel();
        await listen(ask: false);
      } else if (status['downloading'] != true) {
        timer?.cancel();
        show(
          _Stage.model,
          failure: status['error'] as String? ?? 'dictation_download',
        );
      } else {
        setState(() => downloaded = status['downloaded'] as int? ?? 0);
      }
    });
  }

  /// The system question follows a stated purpose, never the other way round (F42 AC7).
  Future<void> listen({required bool ask}) async {
    try {
      if (!ask) {
        try {
          await device.start();
        } on ApiFailure catch (error) {
          if (error.code != 'dictation_permission') rethrow;
          return show(_Stage.purpose);
        }
      } else {
        if (!await device.permission()) {
          return show(_Stage.purpose, failure: 'dictation_permission');
        }
        await device.start();
      }
      seconds = 0;
      show(_Stage.listening);
      timer?.cancel();
      timer = Timer.periodic(const Duration(seconds: 1), (_) async {
        final status = await device.status(model!);
        if (!mounted || stage != _Stage.listening) return;
        if (status['recording'] != true) return finish();
        setState(() => seconds = status['seconds'] as int? ?? 0);
      });
    } on ApiFailure catch (error) {
      show(_Stage.review, failure: error.code);
    }
  }

  Future<void> finish() async {
    timer?.cancel();
    show(_Stage.working);
    try {
      final heard = await device.finish(language!, model!);
      text.text = [text.text, heard].where((t) => t.isNotEmpty).join('\n');
      show(_Stage.review, failure: heard.isEmpty ? 'dictation_nothing' : null);
    } on ApiFailure catch (error) {
      show(
        error.code == 'dictation_model' ? _Stage.model : _Stage.review,
        failure: error.code == 'dictation_model' ? null : error.code,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme;
    final megabytes = model?.megabytes ?? 0;
    final failure = problem == null
        ? null
        : Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Text(
              context.t(problem!),
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          );
    final spoken = SegmentedButton<String>(
      segments: const [
        ButtonSegment(value: 'de', label: Text('Deutsch')),
        ButtonSegment(value: 'en', label: Text('English')),
      ],
      selected: {language ?? 'en'},
      onSelectionChanged: (v) => setState(() => language = v.single),
    );
    final List<Widget> body = switch (stage) {
      _Stage.loading => [const Center(child: CircularProgressIndicator())],
      _Stage.model => [
        Text(context.t('dictation_model_title'), style: style.titleLarge),
        const SizedBox(height: 8),
        Text(context.t('dictation_model_what')),
        const SizedBox(height: 8),
        Text(context.t('dictation_model_private')),
        const SizedBox(height: 8),
        Text(context.t('dictation_choice')),
        const SizedBox(height: 16),
        ?failure,
        for (final candidate in speechModels)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: candidate == speechModels.first
                ? FilledButton(
                    key: ValueKey('dictation_download_${candidate.id}'),
                    onPressed: () => download(candidate),
                    child: Text(
                      context
                          .t('dictation_download_${candidate.id}')
                          .replaceFirst('{size}', '${candidate.megabytes}'),
                    ),
                  )
                : OutlinedButton(
                    key: ValueKey('dictation_download_${candidate.id}'),
                    onPressed: () => download(candidate),
                    child: Text(
                      context
                          .t('dictation_download_${candidate.id}')
                          .replaceFirst('{size}', '${candidate.megabytes}'),
                    ),
                  ),
          ),
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(context.t('dictation_not_now')),
        ),
      ],
      _Stage.downloading => [
        Text(context.t('dictation_downloading'), style: style.titleLarge),
        const SizedBox(height: 16),
        LinearProgressIndicator(
          value: (downloaded / (model?.bytes ?? 1)).clamp(0, 1).toDouble(),
        ),
        const SizedBox(height: 8),
        Text('${(downloaded / 1000000).round()} / $megabytes MB'),
        TextButton(
          onPressed: () async {
            await device.cancelDownload();
            if (context.mounted) Navigator.pop(context);
          },
          child: Text(context.t('cancel')),
        ),
      ],
      _Stage.purpose => [
        Text(context.t('dictate'), style: style.titleLarge),
        const SizedBox(height: 8),
        Text(context.t('dictation_purpose')),
        const SizedBox(height: 16),
        ?failure,
        FilledButton(
          key: const ValueKey('dictation_allow'),
          onPressed: () => listen(ask: true),
          child: Text(context.t('dictation_allow')),
        ),
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(context.t('dictation_not_now')),
        ),
      ],
      _Stage.listening => [
        Semantics(
          liveRegion: true,
          child: Row(
            children: [
              Icon(Icons.mic, color: Theme.of(context).colorScheme.error),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  context.t('dictation_listening'),
                  style: style.titleLarge,
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 8),
        Text(
          '${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')} · ${context.t('dictation_limit')}',
        ),
        const SizedBox(height: 12),
        spoken,
        const SizedBox(height: 16),
        FilledButton(
          key: const ValueKey('dictation_stop'),
          onPressed: finish,
          child: Text(context.t('dictation_stop')),
        ),
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(context.t('cancel')),
        ),
      ],
      _Stage.working => [
        Semantics(
          liveRegion: true,
          child: Text(context.t('dictation_working'), style: style.titleLarge),
        ),
        const SizedBox(height: 16),
        const LinearProgressIndicator(),
      ],
      _Stage.review => [
        Text(context.t('dictate'), style: style.titleLarge),
        const SizedBox(height: 8),
        ?failure,
        if (problem != 'dictation_unavailable') ...[
          Text(context.t('dictation_review')),
          const SizedBox(height: 8),
          TextField(
            key: const ValueKey('dictation_text'),
            controller: text,
            maxLines: 5,
            minLines: 2,
            decoration: InputDecoration(labelText: context.t('dictation_text')),
          ),
          const SizedBox(height: 12),
          FilledButton(
            key: const ValueKey('dictation_insert'),
            onPressed: () => text.text.trim().isEmpty
                ? null
                : Navigator.pop(context, text.text.trim()),
            child: Text(context.t('dictation_insert')),
          ),
          OutlinedButton(
            onPressed: () => listen(ask: false),
            child: Text(context.t('dictation_again')),
          ),
        ],
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(context.t('cancel')),
        ),
      ],
    };
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.fromLTRB(
          20,
          0,
          20,
          20 + MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: body,
          ),
        ),
      ),
    );
  }
}

/// A text field whose microphone button appends reviewed dictated text.
class DictatedField extends StatefulWidget {
  const DictatedField({
    super.key,
    required this.value,
    required this.changed,
    required this.decoration,
    required this.lines,
    required this.max,
    this.validator,
  });
  final String value;
  final ValueChanged<String> changed;
  final InputDecoration decoration;
  final int lines, max;
  final FormFieldValidator<String>? validator;
  @override
  State<DictatedField> createState() => _DictatedFieldState();
}

class _DictatedFieldState extends State<DictatedField> {
  late final controller = TextEditingController(text: widget.value);
  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  Future<void> speak() async {
    final heard = await dictate(context);
    if (heard == null || !mounted) return;
    final joined = [
      controller.text.trimRight(),
      heard,
    ].where((t) => t.isNotEmpty).join(widget.lines > 1 ? '\n' : ' ');
    final next = joined.length > widget.max
        ? joined.substring(0, widget.max)
        : joined;
    controller.text = next;
    widget.changed(next);
  }

  @override
  Widget build(BuildContext context) => TextFormField(
    controller: controller,
    onChanged: widget.changed,
    maxLines: widget.lines,
    maxLength: widget.max,
    validator: widget.validator,
    decoration: widget.decoration.copyWith(
      suffixIcon: IconButton(
        icon: const Icon(Icons.mic_none),
        tooltip: context.t('dictate'),
        onPressed: speak,
      ),
    ),
  );
}
