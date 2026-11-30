import 'package:material_ui/material_ui.dart';

import '../capture/import.dart';
import '../capture/recipe_text.dart';
import '../connection/nextcloud.dart';
import '../content/api.dart';
import 'common.dart';
import 'content_common.dart';
import 'messages.dart';
import 'recipe_editor.dart';
import 'recipe_import.dart';

/// One entry for a new recipe (F42 AC1): take what is nearest, look over it once, save.
/// Every way ends in the existing editor or import review; their rules are unchanged.
class AddRecipe extends StatelessWidget {
  const AddRecipe(this.api, {super.key});
  final HouseholdApi api;

  Future<void> open(BuildContext context, Widget page) async {
    final id = await openPage<String>(context, page);
    if (context.mounted && id != null) Navigator.pop(context, id);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(context.t('add_recipe'))),
    body: ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Text(context.t('add_recipe_intro')),
        const SizedBox(height: 12),
        SuggestionInbox(api),
        for (final (key, icon, page) in [
          ('text', Icons.notes, RecipeTextEntry(api) as Widget),
          (
            'photo',
            Icons.document_scanner_outlined,
            RecipeImport(api, startWithPhoto: true),
          ),
          ('link', Icons.link, RecipeImport(api)),
          ('empty', Icons.edit_note, RecipeEditor(api)),
        ])
          Card(
            margin: const EdgeInsets.symmetric(vertical: 6),
            child: ListTile(
              key: Key('add_recipe_$key'),
              contentPadding: const EdgeInsets.symmetric(
                horizontal: 16,
                vertical: 8,
              ),
              leading: Icon(icon),
              title: Text(context.t('add_recipe_$key')),
              subtitle: Text(context.t('add_recipe_${key}_body')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => open(context, page),
            ),
          ),
      ],
    ),
  );
}

/// Typed, pasted or dictated text with a live preview of what was read from it.
class RecipeTextEntry extends StatefulWidget {
  const RecipeTextEntry(this.api, {super.key});
  final HouseholdApi api;
  @override
  State<RecipeTextEntry> createState() => _RecipeTextEntryState();
}

class _RecipeTextEntryState extends State<RecipeTextEntry> {
  String text = '';
  List<Json>? catalogue;
  bool failed = false;
  String get language => widget.api.controller.language;
  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    try {
      final value = await widget.api.household('/ingredients');
      if (mounted) setState(() => catalogue = objects(value['ingredients']));
    } catch (_) {
      // Without the ingredient list nothing is identified; every line is then chosen in review.
      if (mounted) setState(() => failed = true);
    }
  }

  Future<void> review(TextRecipe read) async {
    final id = await openPage<String>(
      context,
      RecipeEditor(
        widget.api,
        text: TextSeed(read, catalogue ?? const [], language),
      ),
    );
    if (mounted && id != null) Navigator.pop(context, id);
  }

  @override
  Widget build(BuildContext context) {
    final read = parseRecipeText(text, language);
    final empty =
        read.title.isEmpty && read.ingredients.isEmpty && read.steps.isEmpty;
    final tooLong = read.ingredients.length > 100 || read.steps.length > 100;
    final small = Theme.of(context).textTheme.bodySmall;
    return DraftGuard(
      dirty: () => text.trim().isNotEmpty,
      child: Scaffold(
        appBar: AppBar(title: Text(context.t('add_recipe_text'))),
        body: ListView(
          padding: const EdgeInsets.all(20),
          children: [
            EditText(
              'add_recipe_text_field',
              text,
              (v) => setState(() => text = v),
              lines: 8,
              max: 20000,
              hint: 'add_recipe_text_hint',
              dictation: true,
            ),
            if (failed) Note(context.t('add_recipe_no_catalogue')),
            if (empty)
              Note(context.t('add_recipe_text_empty'))
            else ...[
              SectionTitle(context.t('add_recipe_preview')),
              Text(
                read.title.isEmpty
                    ? context.t('add_recipe_no_title')
                    : read.title,
                style: Theme.of(context).textTheme.titleMedium,
              ),
              Text(
                read.servings == null
                    ? context.t('add_recipe_no_servings')
                    : '${context.t('servings')}: ${read.servings}',
              ),
              SectionTitle(
                '${context.t('ingredients')} (${read.ingredients.length})',
              ),
              for (final line in read.ingredients)
                Builder(
                  builder: (context) {
                    final known =
                        matchIngredient(line.name, catalogue ?? const []) !=
                        null;
                    final amount = line.amount == null
                        ? context.t('add_recipe_amount_open')
                        : '${inputDecimal(line.amount!, language)} ${line.unit}';
                    return ListTile(
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      leading: Icon(
                        known && line.amount != null
                            ? Icons.check_circle_outline
                            : Icons.help_outline,
                      ),
                      title: Text(line.raw.trim()),
                      subtitle: Text(
                        '$amount · ${context.t(known ? 'add_recipe_known' : 'add_recipe_choose')}',
                        style: small,
                      ),
                    );
                  },
                ),
              SectionTitle('${context.t('steps')} (${read.steps.length})'),
              for (final (i, step) in read.steps.indexed)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: Text('${i + 1}. $step'),
                ),
              const SizedBox(height: 16),
              if (tooLong) Note(context.t('add_recipe_too_long')),
              FilledButton(
                key: const Key('add_recipe_review'),
                onPressed: tooLong ? null : () => review(read),
                child: Text(context.t('capture_review')),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Recipe suggestions waiting for review (F39 slice 2; liked starter dishes, F41). A suggestion
/// is never a recipe by itself: it is saved only through the same review as an import.
class SuggestionInbox extends StatefulWidget {
  const SuggestionInbox(this.api, {super.key});
  final HouseholdApi api;
  @override
  State<SuggestionInbox> createState() => _SuggestionInboxState();
}

class _SuggestionInboxState extends State<SuggestionInbox> {
  List<Json> waiting = [];
  bool busy = false;
  @override
  void initState() {
    super.initState();
    load();
  }

  Future<void> load() async {
    if (!widget.api.writable) return;
    try {
      final value = await widget.api.household('/suggestions');
      if (mounted) setState(() => waiting = objects(value['suggestions']));
    } catch (_) {
      // The four ways below stay usable without the waiting list.
    }
  }

  Future<void> review(Json suggestion) async {
    setState(() => busy = true);
    String? saved;
    try {
      final original = object(suggestion['original']);
      final language = widget.api.controller.language;
      List<Json> known = [];
      try {
        known = objects(
          (await widget.api.household('/ingredients'))['ingredients'],
        );
      } catch (_) {}
      if (!mounted) return;
      if (suggestion['source_url'] == null) {
        // Without a source it is the household's own text, read like typed text.
        final read = (
          title: original['title'] as String? ?? '',
          servings: readServings(original['yield_text'] as String?),
          ingredients: [
            for (final line in original['ingredients'] as List)
              parseIngredientLine(line as String, language),
          ],
          steps: [
            for (final step in objects(original['steps']))
              step['text'] as String,
          ],
        );
        saved = await openPage<String>(
          context,
          RecipeEditor(widget.api, text: TextSeed(read, known, language)),
        );
      } else {
        final preview = await widget.api.household(
          '/imports/preview',
          method: 'POST',
          body: {'mode': 'suggestion', 'id': suggestion['id']},
        );
        final session = ImportSession(widget.api, preview, 0);
        await session.retain(session.seed(catalogue: known));
        if (!mounted) return;
        saved = await openPage<String>(
          context,
          RecipeEditor(widget.api, importSession: session),
        );
      }
      if (saved != null) {
        await widget.api.household(
          '/suggestions/${suggestion['id']}',
          method: 'DELETE',
        );
      }
    } catch (e) {
      if (mounted) await showFailure(context, e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
    if (!mounted) return;
    if (saved != null) {
      Navigator.pop(context, saved);
    } else {
      await load();
    }
  }

  Future<void> remove(Json suggestion) async {
    if (!await confirm(
      context,
      'suggestion_remove',
      body: 'suggestion_remove_body',
    )) {
      return;
    }
    try {
      await widget.api.household(
        '/suggestions/${suggestion['id']}',
        method: 'DELETE',
      );
    } catch (e) {
      if (mounted) await showFailure(context, e);
    }
    await load();
  }

  @override
  Widget build(BuildContext context) {
    if (waiting.isEmpty) return const SizedBox.shrink();
    // One protected import draft exists per device; finish or discard it first.
    final blocked = widget.api.controller.draft(ImportSession.key) != null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SectionTitle('${context.t('suggestions_waiting')} (${waiting.length})'),
        Note(context.t(blocked ? 'suggestion_draft_open' : 'suggestions_help')),
        for (final suggestion in waiting)
          Builder(
            builder: (context) {
              final original = object(suggestion['original']);
              final host = Uri.tryParse(
                suggestion['source_url'] as String? ?? '',
              )?.host;
              return ListTile(
                key: Key('suggestion_${suggestion['id']}'),
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.inbox_outlined),
                title: Text(
                  original['title'] as String? ??
                      context.t('suggestion_untitled'),
                ),
                subtitle: Text(
                  [
                    '${(original['ingredients'] as List).length} ${context.t('ingredients')}',
                    if (host != null && host.isNotEmpty) host,
                  ].join(' · '),
                ),
                trailing: IconButton(
                  tooltip: context.t('suggestion_remove'),
                  icon: const Icon(Icons.delete_outline),
                  onPressed: busy ? null : () => remove(suggestion),
                ),
                onTap: busy || blocked ? null : () => review(suggestion),
              );
            },
          ),
        const SizedBox(height: 12),
      ],
    );
  }
}
