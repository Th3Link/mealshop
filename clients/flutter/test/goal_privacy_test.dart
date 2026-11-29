import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:mealshop/connection/nextcloud.dart';
import 'package:mealshop/content/api.dart';
import 'package:mealshop/shopping/controller.dart';
import 'package:mealshop/ui/goal.dart';
import 'package:mealshop/ui/person_tour.dart';
import 'package:mealshop/ui/privacy.dart';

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
const person = {'id': 'person', 'name': 'Synthetic person'};

/// A page below the screen under test, so that saving can return to it.
class Host extends StatelessWidget {
  const Host(this.page, {super.key});
  final Widget Function() page;
  @override
  Widget build(BuildContext context) => Scaffold(
    body: Center(
      child: TextButton(
        onPressed: () => Navigator.push<void>(
          context,
          MaterialPageRoute(builder: (_) => page()),
        ),
        child: const Text('open'),
      ),
    ),
  );
}

Future<void> show(WidgetTester tester, Finder finder) async {
  await tester.dragUntilVisible(
    finder,
    find.byType(ListView).last,
    const Offset(0, -150),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('weights keep their digits and reject anything inexact', () {
    expect(normalWeight('72,5'), '72.5');
    expect(normalWeight(' 72.50 '), '72.50');
    expect(normalWeight('150'), '150');
    for (final bad in [
      '',
      '0',
      '0.00',
      '072',
      '72.555',
      '1000',
      '7e1',
      '-70',
    ]) {
      expect(normalWeight(bad), isNull, reason: bad);
    }
  });

  testWidgets(
    'a goal needs explicit access and a health confirmation and saves exact German input',
    (tester) async {
      final f = ContentFixture();
      await f.start(language: 'de');
      f.people = {
        ...f.people,
        'members': [person],
      };
      await tester.pumpWidget(
        app(
          Host(() => GoalScreen(HouseholdApi(f.controller), person)),
          language: 'de',
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      // No automatic access, not even for the owner.
      expect(find.text('Abnehmen'), findsNothing);
      await tester.tap(find.text('Mir Zugriff geben'));
      await tester.pumpAndSettle();
      expect(f.goalAccess, {'person'});
      await tester.tap(find.byKey(const ValueKey('goal_lose')));
      await tester.pumpAndSettle();
      final current = find.widgetWithText(TextFormField, 'Aktuelles Gewicht');
      await show(tester, current);
      await tester.enterText(current, '72,5');
      final wanted = find.widgetWithText(TextFormField, 'Zielgewicht');
      await show(tester, wanted);
      await tester.enterText(wanted, '68');
      final save = find.widgetWithText(FilledButton, 'Speichern');
      await show(tester, save);
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      await show(tester, find.byType(CheckboxListTile));
      await tester.tap(find.byType(Checkbox));
      await tester.pumpAndSettle();
      await show(tester, save);
      await tester.tap(save);
      await tester.pumpAndSettle();
      final goal = f.goals['person']!;
      expect(goal['intention'], 'lose');
      expect(goal['weight'], {'amount': '72.5', 'unit': 'kg'});
      expect(goal['target'], {'amount': '68', 'unit': 'kg'});
      expect(object(goal['consent'])['wording'], healthWording);
      expect(object(goal['consent'])['language'], 'de');
      expect(goal.keys, isNot(contains('energy')));
      // Reopening shows the saved values in German notation; "no goal" erases the record.
      expect(find.text('open'), findsOneWidget);
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await show(tester, find.text('72,5'));
      expect(find.text('72,5'), findsOneWidget);
      expect(find.byType(CheckboxListTile), findsNothing);
      await tester.dragUntilVisible(
        find.byKey(const ValueKey('goal_none')),
        find.byType(ListView).last,
        const Offset(0, 150),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('goal_none')));
      await tester.pumpAndSettle();
      await show(tester, save);
      await tester.tap(save);
      await tester.pumpAndSettle();
      expect(f.goals, isEmpty);
      final sent = f.requests.where((r) => r.url.path.endsWith('/goal'));
      expect(sent.last.method, 'DELETE');
      expect(
        object(jsonDecode(sent.last.body)).keys,
        containsAll(['expected_generation', 'expected_revision']),
      );
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    },
  );

  testWidgets('allergies are saved only after the separate confirmation', (
    tester,
  ) async {
    final f = ContentFixture();
    await f.start();
    final member = {
      'id': 'person',
      'name': 'Synthetic person',
      'allergies': ['Synthetic allergy'],
      'allergen_ids': <String>[],
      'intolerances': <String>[],
      'excluded_ingredients': <String>[],
      'disliked_ingredients': <String>[],
    };
    f.people = {
      ...f.people,
      'members': [member],
    };
    final before = f.people['revision'];
    await tester.pumpWidget(
      app(Host(() => PersonTour(HouseholdApi(f.controller), person: member))),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // An existing person opens at the summary.
    final save = find.widgetWithText(FilledButton, 'Save');
    expect(tester.widget<FilledButton>(save).onPressed, isNull);
    await show(tester, find.byKey(const ValueKey('health_confirm')));
    await tester.tap(find.byType(Checkbox));
    await tester.pumpAndSettle();
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(f.people['revision'], isNot(before));
    await tester.pumpWidget(const SizedBox());
    f.controller.dispose();
  });

  testWidgets('without owner rights the goal stays closed', (tester) async {
    final f = ContentFixture();
    await f.start(role: 'editor');
    f.people = {
      ...f.people,
      'members': [person],
    };
    await tester.pumpWidget(
      app(GoalScreen(HouseholdApi(f.controller), person)),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('You have no access'), findsOneWidget);
    expect(find.text('Give me access'), findsNothing);
    expect(find.text('Lose weight'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    f.controller.dispose();
  });

  testWidgets(
    'sharing is undecided by default, dated, revocable and survives a restart',
    (tester) async {
      final f = ContentFixture();
      await f.start();
      final c = f.controller;
      expect(c.sharingAgreed, isNull);
      await tester.pumpWidget(app(PrivacyScreen(c)));
      await tester.pumpAndSettle();
      expect(find.textContaining('Not answered'), findsOneWidget);
      await show(tester, find.text('Answer the question'));
      await tester.tap(find.text('Answer the question'));
      await tester.pumpAndSettle();
      await show(tester, find.byKey(const ValueKey('sharing_yes')));
      await tester.tap(find.byKey(const ValueKey('sharing_yes')));
      await tester.pumpAndSettle();
      expect(c.sharingAgreed, true);
      expect(find.text('You agreed'), findsOneWidget);
      await show(tester, find.text('Change or withdraw'));
      await tester.tap(find.text('Change or withdraw'));
      await tester.pumpAndSettle();
      await show(tester, find.byKey(const ValueKey('sharing_no')));
      await tester.tap(find.byKey(const ValueKey('sharing_no')));
      await tester.pumpAndSettle();
      expect(c.sharingAgreed, false);
      // Withdrawal is a new record; the earlier agreement stays on file.
      expect(c.sharingRecords.map((r) => r['agreed']), [true, false]);
      expect(
        c.sharingRecords.last['wording'],
        ShoppingController.sharingWording,
      );
      expect(DateTime.parse(c.sharingRecords.last['at'] as String).isUtc, true);
      // Nothing about the decision left the device.
      expect(f.requests.where((r) => r.body.contains('agreed')), isEmpty);
      final restarted = ShoppingController(c.api, f.vault);
      await restarted.initialize();
      expect(restarted.sharingAgreed, false);
      await tester.pumpWidget(const SizedBox());
      restarted.dispose();
      c.dispose();
    },
  );

  for (final language in ['en', 'de']) {
    testWidgets('goal, consent and privacy fit 320 dp at 200 % in $language', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final f = ContentFixture();
      await f.start(language: language);
      f.people = {
        ...f.people,
        'members': [person],
      };
      f.goalAccess.add('person');
      for (final screen in <Widget>[
        GoalScreen(HouseholdApi(f.controller), person),
        SharingConsentScreen(f.controller),
        PrivacyScreen(f.controller),
      ]) {
        await tester.pumpWidget(
          app(
            KeyedSubtree(key: UniqueKey(), child: screen),
            language: language,
            scale: 2,
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      }
      await tester.tap(find.byType(Scrollable).first, warnIfMissed: false);
      await tester.pumpWidget(const SizedBox());
      f.controller.dispose();
    });
  }
}
