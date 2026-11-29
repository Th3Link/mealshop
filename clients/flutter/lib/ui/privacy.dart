import 'package:material_ui/material_ui.dart';

import '../capture/dictation.dart';
import '../shopping/controller.dart';
import 'content_common.dart';
import 'messages.dart';

/// Asks once, neutrally, whether own recipes may be shared publicly. Nothing is sent from here.
class SharingConsentScreen extends StatefulWidget {
  const SharingConsentScreen(this.controller, {super.key});
  final ShoppingController controller;
  @override
  State<SharingConsentScreen> createState() => _SharingConsentScreenState();
}

class _SharingConsentScreenState extends State<SharingConsentScreen> {
  bool busy = false;
  Future<void> decide(bool agreed) async {
    setState(() => busy = true);
    await runAction(context, () async {
      await widget.controller.recordSharing(agreed);
      if (mounted) Navigator.pop(context, agreed);
    });
    if (mounted) setState(() => busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(title: Text(context.t('sharing_consent'))),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 520),
            child: ListView(
              padding: const EdgeInsets.all(24),
              children: [
                Text(
                  context.t('sharing_consent_question'),
                  style: text.headlineSmall,
                ),
                const SizedBox(height: 12),
                Text(context.t('sharing_consent_what')),
                const SizedBox(height: 12),
                Text(context.t('sharing_consent_never')),
                Note(context.t('sharing_consent_not_yet')),
                Text(context.t('sharing_consent_revoke')),
                const SizedBox(height: 20),
                OutlinedButton(
                  key: const ValueKey('sharing_no'),
                  onPressed: busy ? null : () => decide(false),
                  child: Text(context.t('sharing_no')),
                ),
                const SizedBox(height: 8),
                OutlinedButton(
                  key: const ValueKey('sharing_yes'),
                  onPressed: busy ? null : () => decide(true),
                  child: Text(context.t('sharing_yes')),
                ),
                TextButton(
                  onPressed: busy
                      ? null
                      : () => openPage<void>(
                          context,
                          PrivacyScreen(widget.controller, decision: false),
                        ),
                  child: Text(context.t('privacy_page')),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Plain summary of where data lives, what a backup holds and how to export or erase it.
class PrivacyScreen extends StatelessWidget {
  const PrivacyScreen(this.controller, {super.key, this.decision = true});
  final ShoppingController controller;
  final bool decision;
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final agreed = controller.sharingAgreed;
      final records = controller.sharingRecords;
      return Scaffold(
        appBar: AppBar(title: Text(context.t('privacy_page'))),
        body: ListView(
          padding: const EdgeInsets.all(20),
          children: [
            for (final key in [
              controller.isDevice ? 'privacy_device' : 'privacy_connected',
              'privacy_health',
              if (controller.isDevice) 'privacy_backup',
              controller.isDevice ? 'privacy_erase' : 'privacy_erase_connected',
            ]) ...[
              Text(
                context.t('${key}_title'),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 4),
              Text(context.t(key)),
              const SizedBox(height: 16),
            ],
            if (Dictation.offered) const SpeechModelTile(),
            if (decision && controller.selected != null) ...[
              Text(
                context.t('sharing_consent'),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              ListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(
                  context.t(
                    agreed == null
                        ? 'sharing_undecided'
                        : agreed
                        ? 'sharing_agreed'
                        : 'sharing_declined',
                  ),
                ),
                subtitle: Text(
                  [
                    if (records.isNotEmpty)
                      (records.last['at'] as String).substring(0, 10),
                    context.t('sharing_consent_not_yet'),
                  ].join(' · '),
                ),
              ),
              OutlinedButton(
                onPressed: () =>
                    openPage<void>(context, SharingConsentScreen(controller)),
                child: Text(
                  context.t(agreed == true ? 'sharing_change' : 'sharing_ask'),
                ),
              ),
            ],
          ],
        ),
      );
    },
  );
}

/// Shows whether the dictation model is on the device and removes it on request (F42 adrs D3).
class SpeechModelTile extends StatefulWidget {
  const SpeechModelTile({super.key});
  @override
  State<SpeechModelTile> createState() => _SpeechModelTileState();
}

class _SpeechModelTileState extends State<SpeechModelTile> {
  /// Models with a complete or partial file on this device; null while unknown or unavailable.
  List<SpeechModel>? present;
  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    final found = <SpeechModel>[];
    for (final model in speechModels) {
      final status = await Dictation.instance.status(model);
      if (status['available'] != true) return;
      if (status['ready'] == true || (status['downloaded'] as int? ?? 0) > 0) {
        found.add(model);
      }
    }
    if (mounted) setState(() => present = found);
  }

  @override
  Widget build(BuildContext context) {
    final models = present;
    if (models == null) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          context.t('speech_model_title'),
          style: Theme.of(context).textTheme.titleMedium,
        ),
        const SizedBox(height: 4),
        if (models.isEmpty) Text(context.t('speech_model_absent')),
        for (final model in models) ...[
          Text(
            context
                .t('speech_model_present')
                .replaceFirst('{size}', '${model.megabytes}'),
          ),
          OutlinedButton(
            key: ValueKey('speech_model_remove_${model.id}'),
            onPressed: () => runAction(context, () async {
              await Dictation.instance.remove(model);
              await load();
            }),
            child: Text(
              context
                  .t('speech_model_remove')
                  .replaceFirst('{size}', '${model.megabytes}'),
            ),
          ),
        ],
        const SizedBox(height: 16),
      ],
    );
  }
}
