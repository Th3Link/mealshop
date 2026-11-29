import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../connection/nextcloud.dart';
import '../content/api.dart';
import 'activity.dart';
import 'common.dart';
import 'content_common.dart';
import 'messages.dart';
import 'person_tour.dart';

/// Wording version of the health-data confirmation stored with a goal (ADR 0043).
const healthWording = 1;

/// Exact weight as typed: a decimal comma becomes a point, digits are never changed or rounded.
String? normalWeight(String input) {
  final text = input.trim().replaceAll(',', '.');
  if (!RegExp(r'^(0|[1-9][0-9]{0,2})(\.[0-9]{1,2})?$').hasMatch(text) ||
      !text.contains(RegExp('[1-9]'))) {
    return null;
  }
  return text;
}

String _today() {
  final now = DateTime.now();
  String two(int v) => v.toString().padLeft(2, '0');
  return '${now.year.toString().padLeft(4, '0')}-${two(now.month)}-${two(now.day)}';
}

/// A person's optional coarse intention with optional weight and target weight.
/// Protected like activities: nothing is readable or writable without an explicit grant.
class GoalScreen extends StatefulWidget {
  const GoalScreen(this.api, this.person, {super.key});
  final HouseholdApi api;
  final Json person;
  @override
  State<GoalScreen> createState() => _GoalScreenState();
}

class _GoalScreenState extends State<GoalScreen> {
  final form = GlobalKey<FormState>();
  final weight = TextEditingController(), target = TextEditingController();
  Json? cap, data;
  String? failure;
  String intention = 'none', unit = 'kg';
  bool busy = false, confirmed = false;
  String get path => '/people/${widget.person['id']}/activity';
  Json? get goal => data?['goal'] == null ? null : object(data!['goal']);
  Json? get consent => goal == null ? null : object(goal!['consent']);
  bool get consented => consent?['wording'] == healthWording;
  String shown(String amount) => widget.api.controller.language == 'de'
      ? amount.replaceAll('.', ',')
      : amount;

  @override
  void initState() {
    super.initState();
    unawaited(load());
  }

  @override
  void dispose() {
    weight.dispose();
    target.dispose();
    super.dispose();
  }

  Future<void> load() async {
    setState(() => failure = null);
    try {
      final caps = await widget.api.household('/people/access');
      final mine = objects(caps['people'])
          .where((c) => c['person_id'] == widget.person['id'])
          .toList();
      if (mine.isEmpty) throw const ApiFailure('person_not_found', 404);
      final value = mine.first['can_read'] == true
          ? await widget.api.household('$path/goal')
          : null;
      if (!mounted) return;
      setState(() {
        cap = mine.first;
        data = value;
        final saved = goal;
        intention = saved?['intention'] as String? ?? 'none';
        final w = saved?['weight'] == null ? null : object(saved!['weight']);
        final t = saved?['target'] == null ? null : object(saved!['target']);
        weight.text = w == null ? '' : shown(w['amount'] as String);
        target.text = t == null ? '' : shown(t['amount'] as String);
        unit = (w ?? t)?['unit'] as String? ?? 'kg';
      });
    } catch (e) {
      if (mounted) {
        setState(() => failure = e is ApiFailure ? e.code : 'request_failed');
      }
    }
  }

  /// The owner (on a device: its only account) explicitly gives this account edit access.
  Future<void> allow() async {
    setState(() => busy = true);
    try {
      final profiles = await widget.api.household('/profiles');
      final access = await widget.api.household('$path/access');
      await widget.api.household(
        '$path/access',
        method: 'PUT',
        body: {
          'expected_profile_revision': profiles['revision'],
          'expected_generation': access['generation'],
          'expected_access_revision': access['access_revision'],
          'grants': {
            for (final g in objects(access['grants']))
              if (g['active'] == true) g['user'] as String: g['permission'],
            widget.api.credential.user: 'edit',
          },
          'confirm_self_access': true,
        },
      );
      await load();
    } catch (e) {
      if (mounted) await showFailure(context, e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> save() async {
    if (!form.currentState!.validate()) return;
    setState(() => busy = true);
    try {
      if (intention == 'none') {
        if (goal != null) {
          await widget.api.household(
            '$path/goal',
            method: 'DELETE',
            body: activityGuard(data!),
          );
        }
      } else {
        final w = normalWeight(weight.text), t = normalWeight(target.text);
        final old = goal?['weight'] == null ? null : object(goal!['weight']);
        final unchanged =
            old != null && old['amount'] == w && old['unit'] == unit;
        await widget.api.household(
          '$path/goal',
          method: 'PUT',
          body: {
            ...activityGuard(data!),
            'goal': {
              'intention': intention,
              if (w != null) 'weight': {'amount': w, 'unit': unit},
              if (w != null)
                'weight_measured_on': unchanged
                    ? goal!['weight_measured_on']
                    : _today(),
              if (t != null) 'target': {'amount': t, 'unit': unit},
              'consent': consented
                  ? consent
                  : {
                      'wording': healthWording,
                      'language': widget.api.controller.language,
                      'given_on': _today(),
                    },
            },
          },
        );
      }
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      if (mounted) await showFailure(context, e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Widget amount(TextEditingController controller, String label) =>
      TextFormField(
        controller: controller,
        keyboardType: const TextInputType.numberWithOptions(decimal: true),
        decoration: InputDecoration(
          labelText: context.t(label),
          suffixText: unit,
        ),
        validator: (v) => (v ?? '').trim().isEmpty || normalWeight(v!) != null
            ? null
            : context.t('goal_weight_invalid'),
      );

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final editable = cap?['can_edit'] == true && widget.api.current;
    return Scaffold(
      appBar: AppBar(title: Text(context.t('goal'))),
      body: SafeArea(
        child: failure != null
            ? EmptyContent(
                icon: Icons.cloud_off_outlined,
                title: failure!,
                action: 'retry',
                onAction: load,
              )
            : cap == null
            ? const Center(child: CircularProgressIndicator())
            : Form(
                key: form,
                child: ListView(
                  padding: const EdgeInsets.all(20),
                  children: [
                    Text(
                      widget.person['name'] as String,
                      style: text.titleLarge,
                    ),
                    const SizedBox(height: 8),
                    Text(context.t('goal_body')),
                    Note(context.t('goal_private')),
                    if (!editable && cap!['can_manage'] == true) ...[
                      Note(context.t('goal_allow_body'), warning: true),
                      FilledButton(
                        onPressed: busy ? null : allow,
                        child: Text(context.t('goal_allow')),
                      ),
                    ] else if (!editable)
                      Note(context.t('goal_owner_needed'), warning: true),
                    if (!editable && goal != null)
                      Text(
                        [
                          context.t('goal_${goal!['intention']}'),
                          for (final key in ['weight', 'target'])
                            if (goal![key] != null)
                              '${context.t('goal_$key')}: ${shown(object(goal![key])['amount'] as String)} ${object(goal![key])['unit']}',
                        ].join('\n'),
                      ),
                    if (editable) ...[
                      const SizedBox(height: 8),
                      for (final (key, icon) in const [
                        ('none', Icons.do_not_disturb_alt_outlined),
                        ('balanced', Icons.eco_outlined),
                        ('lose', Icons.trending_down),
                        ('gain', Icons.trending_up),
                        ('keep', Icons.trending_flat),
                      ])
                        OptionCard(
                          key: ValueKey('goal_$key'),
                          icon: icon,
                          title: context.t('goal_$key'),
                          selected: intention == key,
                          onTap: busy
                              ? null
                              : () => setState(() => intention = key),
                        ),
                      if (intention != 'none') ...[
                        const SizedBox(height: 12),
                        Text(context.t('goal_weight_optional')),
                        const SizedBox(height: 8),
                        amount(weight, 'goal_weight'),
                        const SizedBox(height: 12),
                        amount(target, 'goal_target'),
                        Choice('goal_unit', unit, const {
                          'kg': 'kg',
                          'lb': 'lb',
                        }, (v) => setState(() => unit = v)),
                        Note(context.t('goal_no_claim')),
                        if (consented)
                          Note(
                            '${context.t('health_confirmed')}: ${consent!['given_on']}',
                          )
                        else
                          CheckboxListTile(
                            contentPadding: EdgeInsets.zero,
                            controlAffinity: ListTileControlAffinity.leading,
                            value: confirmed,
                            onChanged: busy
                                ? null
                                : (v) => setState(() => confirmed = v == true),
                            title: Text(context.t('health_confirm')),
                          ),
                      ],
                      const SizedBox(height: 16),
                      FilledButton(
                        onPressed:
                            busy ||
                                (intention != 'none' &&
                                    !consented &&
                                    !confirmed)
                            ? null
                            : save,
                        child: Text(context.t('save')),
                      ),
                      if (goal != null)
                        TextButton.icon(
                          onPressed: busy
                              ? null
                              : () async {
                                  if (!await confirm(context, 'goal_delete')) {
                                    return;
                                  }
                                  setState(() => intention = 'none');
                                  await save();
                                },
                          icon: const Icon(Icons.delete_outline),
                          label: Text(context.t('goal_delete')),
                        ),
                    ],
                    TextButton(
                      onPressed: busy ? null : () => Navigator.pop(context),
                      child: Text(context.t(editable ? 'skip' : 'back')),
                    ),
                  ],
                ),
              ),
      ),
    );
  }
}
