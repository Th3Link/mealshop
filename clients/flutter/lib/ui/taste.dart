import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../connection/nextcloud.dart';
import '../content/api.dart';
import '../content/starter.dart';
import 'common.dart';
import 'content_common.dart';
import 'messages.dart';

const _ratings = ['like', 'neutral', 'dislike'];
const _icons = {
  'like': Icons.thumb_up_outlined,
  'neutral': Icons.remove,
  'dislike': Icons.thumb_down_outlined,
};

/// Taste calibration (F41 AC9/10): rate a few published starter dishes. The result is the
/// person's own statement at setup, never observed cooking, and can be replaced or removed.
class TasteScreen extends StatefulWidget {
  const TasteScreen(this.api, this.person, {super.key});
  final HouseholdApi api;
  final Json person;
  @override
  State<TasteScreen> createState() => _TasteScreenState();
}

class _TasteScreenState extends State<TasteScreen> {
  Json? data;
  StarterResult? offered;
  final Map<String, String> ratings = {};
  String? failure, starterFailure;

  /// Liked dishes handed in for review after the last save, and those that could not be.
  int? waiting, refused;
  bool busy = false;
  String get id => widget.person['id'] as String;
  Json? get declared {
    final people = object(data?['people'] ?? <String, dynamic>{});
    return people[id] == null ? null : object(people[id]);
  }

  @override
  void initState() {
    super.initState();
    unawaited(load());
  }

  Future<void> load() async {
    setState(() => failure = null);
    try {
      final value = await widget.api.household('/taste');
      if (mounted) setState(() => data = value);
    } catch (e) {
      if (mounted) {
        setState(() => failure = e is ApiFailure ? e.code : 'request_failed');
      }
    }
  }

  /// The one network request to the recipe server, started only by this button.
  Future<void> fetch() async {
    setState(() {
      busy = true;
      starterFailure = null;
    });
    try {
      final result = await Starter(widget.api)
          .load(widget.person, widget.api.controller.language);
      if (mounted) {
        setState(() {
          offered = result;
          ratings.clear();
        });
      }
    } catch (e) {
      if (mounted) {
        setState(
          () => starterFailure = e is ApiFailure ? e.code : 'request_failed',
        );
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> save() async {
    setState(() => busy = true);
    try {
      final value = await widget.api.household(
        '/people/$id/taste',
        method: 'PUT',
        body: {
          'expected_revision': data!['revision'],
          'source': recipeServer,
          'dishes': [
            // Liked dishes first, in the order shown; unrated dishes are not part of it.
            for (final rating in _ratings)
              for (final dish in offered!.dishes)
                if (ratings[dish.id] == rating)
                  {
                    'id': dish.id,
                    'title': dish.title,
                    'language': dish.language,
                    'tags': dish.tags,
                    'rating': rating,
                  },
          ],
        },
      );
      // A liked dish waits as a suggestion and becomes a recipe only through review (FL-TASTE-USE A).
      var handed = 0, failed = 0;
      for (final dish in offered!.dishes) {
        if (ratings[dish.id] != 'like') continue;
        try {
          await widget.api.household(
            '/suggestions',
            method: 'POST',
            body: starterSuggestion(dish),
          );
          handed++;
        } catch (_) {
          failed++;
        }
      }
      if (mounted) {
        setState(() {
          data = value;
          offered = null;
          ratings.clear();
          waiting = handed;
          refused = failed;
        });
      }
    } catch (e) {
      if (mounted) await showFailure(context, e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> remove() async {
    if (!await confirm(context, 'taste_remove', body: 'taste_remove_body')) {
      return;
    }
    setState(() => busy = true);
    try {
      final value = await widget.api.household(
        '/people/$id/taste',
        method: 'DELETE',
        body: {'expected_revision': data!['revision']},
      );
      if (mounted) setState(() => data = value);
    } catch (e) {
      if (mounted) await showFailure(context, e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  String day(int seconds) {
    final date = DateTime.fromMillisecondsSinceEpoch(seconds * 1000);
    String two(int v) => v.toString().padLeft(2, '0');
    return '${date.year}-${two(date.month)}-${two(date.day)}';
  }

  Widget dish(StarterDish item) {
    final shown = item.lines.take(4).join(' · ');
    return Card(
      key: Key('taste_${item.id}'),
      margin: const EdgeInsets.symmetric(vertical: 6),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(item.title, style: Theme.of(context).textTheme.titleMedium),
            if (shown.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 4),
                child: Text(
                  item.lines.length > 4 ? '$shown …' : shown,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 4,
              children: [
                for (final rating in _ratings)
                  ChoiceChip(
                    key: Key('taste_${item.id}_$rating'),
                    avatar: Icon(_icons[rating], size: 18),
                    label: Text(context.t('taste_$rating')),
                    selected: ratings[item.id] == rating,
                    onSelected: busy
                        ? null
                        : (on) => setState(() {
                            if (on) {
                              ratings[item.id] = rating;
                            } else {
                              ratings.remove(item.id);
                            }
                          }),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final current = declared;
    return Scaffold(
      appBar: AppBar(title: Text(context.t('taste'))),
      body: failure != null
          ? EmptyContent(
              icon: Icons.cloud_off_outlined,
              title: failure!,
              action: 'retry',
              onAction: load,
            )
          : data == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(
              padding: const EdgeInsets.all(20),
              children: [
                Text(widget.person['name'] as String, style: text.titleLarge),
                const SizedBox(height: 8),
                Text(context.t('taste_intro')),
                if (offered == null && (waiting ?? 0) > 0)
                  Note('${context.t('taste_waiting')}: $waiting'),
                if (offered == null && (refused ?? 0) > 0)
                  Note('${context.t('taste_refused')}: $refused'),
                if (current != null && offered == null) ...[
                  SectionTitle(
                    '${context.t('taste_declared')} · ${day(current['declared_at'] as int)}',
                  ),
                  Note(context.t('taste_declared_note')),
                  for (final item in objects(current['dishes']))
                    ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      leading: Icon(_icons[item['rating']]),
                      title: Text(item['title'] as String),
                      subtitle: Text(context.t('taste_${item['rating']}')),
                    ),
                ],
                if (offered == null) ...[
                  const SizedBox(height: 16),
                  Note(context.t('taste_network')),
                  if (starterFailure != null)
                    Note(
                      context.t(
                        starterFailure == 'starter_unreachable'
                            ? 'taste_unreachable'
                            : starterFailure!,
                      ),
                    ),
                  if (busy) const LinearProgressIndicator(),
                  FilledButton.icon(
                    key: const Key('taste_fetch'),
                    onPressed: busy || !widget.api.writable ? null : fetch,
                    icon: const Icon(Icons.cloud_download_outlined),
                    label: Text(
                      context.t(
                        current == null ? 'taste_fetch' : 'taste_again',
                      ),
                    ),
                  ),
                  if (current != null)
                    TextButton(
                      onPressed: busy || !widget.api.writable ? null : remove,
                      child: Text(context.t('taste_remove')),
                    ),
                  TextButton(
                    onPressed: busy ? null : () => Navigator.pop(context),
                    child: Text(context.t(current == null ? 'skip' : 'done')),
                  ),
                ] else ...[
                  if (offered!.hidden > 0)
                    Note('${context.t('taste_hidden')}: ${offered!.hidden}'),
                  if (offered!.dishes.isEmpty)
                    Note(context.t('taste_none'))
                  else ...[
                    if (hasHardRules(widget.person))
                      Note(context.t('taste_rules_note')),
                    for (final item in offered!.dishes) dish(item),
                    if (current != null) Note(context.t('taste_replace_note')),
                    const SizedBox(height: 8),
                    FilledButton(
                      key: const Key('taste_save'),
                      onPressed: busy || ratings.isEmpty ? null : save,
                      child: Text(context.t('save')),
                    ),
                  ],
                  TextButton(
                    onPressed: busy
                        ? null
                        : () => setState(() {
                            offered = null;
                            ratings.clear();
                          }),
                    child: Text(context.t('cancel')),
                  ),
                ],
              ],
            ),
    );
  }
}
