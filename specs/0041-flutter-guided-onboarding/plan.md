# Implementation and verification plan

Branch `story/flutter-guided-onboarding`. One usable slice per PR.

## Slice 1 — invisible household (AC1–3)

- [x] Create and select the internal household automatically for an empty on-device dataset.
- [x] Remove household row, switcher and creation from on-device Home/More; keep the switcher
      only for legacy datasets with several households. Reword on-device texts.
- [x] Widget/controller tests for automatic creation, hidden UI and the legacy case.
- [x] Emulator check of a fresh install.
- [ ] Emulator check of an upgrade with an existing named household.

## Slice 2 — start assistant and people (AC4–7)

- [x] Assistant shell: welcome, main user, further people, finish; opens once for fresh on-device
      data, resumes when interrupted, skippable, reopenable from More (both modes).
- [x] Person tour as six one-topic steps with selectable diet cards, a separate dislikes and
      exclusions step, name-only save and a device-local "This is me" marker (adrs D6).
- [x] Tests: automatic opening exactly once, existing people not interrupted, interruption and
      restart, skip, name-only people, summary marker, DE/EN at 320 dp and 200 % text.
- [x] Emulator check: fresh install, forced stop inside the assistant.
- [ ] `TalkBack` order on the emulator or a handset.
- [x] Sharing-consent step inside the assistant (slice 4).
- [x] Dictation button on allergy notes, intolerance notes and excluded tags (F42 slice B).

## Slice 3 — goals and calibration (AC8–10)

- [x] Health-data ADR 0043, private goal/weight record with grants in the core, same routes in
      on-device and Nextcloud mode, goal page in the app (assistant, people overview, Activities).
- [x] Declared-preference record in the core (ADR 0048): one replaceable statement per person
      in its own household file, never cooking history.
- [x] Starter recipe client against the recipe server's public read API (F43 slice 4); hard
      rules applied through the existing evaluation, nothing personal sent.
- [x] Calibration step after the main user's goal, and for every person from the assistant's
      overview and **People & rules**; repeat and remove.
- [x] Liked dishes are handed in as waiting recipe suggestions and reviewed from
      **Add recipe** like an import, with their source link (FL-TASTE-USE A, first part).
- [x] Soft plus in the order of suggestions (FL-TASTE-USE A, second part; FL-RECIPE-TAGS B,
      ADR 0053): composition tags derived from a recipe's ingredient lines in the core, a
      bounded plus per attendee statement in rule and learned mode, explained in the answer and
      shown by the Nextcloud client. Checked on synthetic recipes only.
- [ ] Show the suggested order and its reason in the app (it has no suggestion list yet).
- [ ] Do not hand a dish in again when it was already saved as a recipe.
- [ ] Drag order of the liked dishes; pictures and tags on the cards (the tag rules are not
      publicly readable yet); starter recipes published on the customer's server.

## Slice 4 — consent, privacy, dictation hook (AC11–12, AC7)

- [x] Device-local sharing consent records, privacy summary under More, revoke path, separate
      confirmation before allergies, intolerances, goals and weight are saved.
- [ ] One-tap erase of all local data inside the app (today: Android storage settings).
- [x] Dictation button wired to the on-device recogniser delivered by F42 (ADR 0046).

## Customer decisions

Answered 2026-11-28: FL-STARTER — real starter recipes from the online recipe server, not bundled
(adrs D5); FL-GOALS — C (adrs D4). 2026-11-29: FL-NEXT — A, goals and consent before calibration,
which stayed blocked until the recipe server let apps read published recipes (F43 slice 4).

Answered 2026-11-30: FL-TASTE-USE — A, a liked starter dish becomes a waiting recipe suggestion
that is reviewed and saved like any import, plus a soft plus for dishes with the same declared
tags. FL-RECIPE-TAGS — B (first answered A, corrected the same day): recipe tags are derived from
the ingredients, for all recipes, only when every ingredient is known. Both parts are delivered.

## Verification

Liked dishes as suggestions, 2026-11-30: core test `a_client_hands_in_a_liked_dish_as_a_
waiting_suggestion` (created, replay without a second entry, listed with source, empty or
unsafe candidates refused). `flutter test` 126 passed (hand-in of liked dishes only with source,
author, servings and original wording; inbox listing, review as an import with the exactly
named ingredient prefilled and saving still blocked until every line is mapped; removal).
`python3 scripts/mobile.py integration --host-gpu` passed, including hand-in, import preview
and removal of a suggestion against the real on-device core. Not covered: a complete review
and save of a suggestion on a device, real published dishes, `TalkBack`.

Calibration, 2026-11-29: core test `declared_taste_is_a_replaceable_statement_per_person_and_
never_history` (replace, conflict, unknown person, malformed statements, restart, erase, removed
person, history untouched). `flutter test` 124 passed (5 in `test/taste_test.dart`: hard-rule
detection; blocked, unidentified and unjudgeable dishes left out and counted; only public `GET`
requests without credentials; rate, save order, inspect, train again, remove; no dishes and an
unreachable server at 320 dp and 200 % in DE/EN; the assistant test passes the new step without
any request to the recipe server). Live check: `GET https://mealshoprecipes.luehr.dev/v1/recipes`
answered 200 with an empty list, `/v1/tags` 401 without the upload secret. Not covered: the step
with real published dishes, a device, `TalkBack`.

Slice 1, 2026-11-28, pinned Flutter 3.50.0: `flutter analyze` without findings, `flutter test`
88 passed (6 new in `test/device_home_test.dart`: automatic creation exactly once, reuse of an
existing household, legacy switcher, hidden row/name in More, retry instead of household setup).
Repository gate (catalogue import/verify, i18n, fmt, Clippy, 212 nextest tests, licences, audit,
generated docs check) passed. The emulator integration test `app_only_test.dart` was adapted but
not run; fresh-install and upgrade evidence on the emulator is open and is not inferred.

Slice 2, 2026-11-28, same toolchain: `flutter analyze` without findings, `flutter test` 96 passed
(6 in `test/start_assistant_test.dart`, 2 more in `test/device_home_test.dart`). The large-text
check found and fixed an overflow of the tour's bottom actions, which now stack. Repository gate
passed. Emulator and handset evidence is open; allergen and dislike selection still uses the
existing checkbox list and ingredient search, and answers cannot be dictated in the app yet.

Emulator, 2026-11-28, dedicated synthetic AVD `Mealshop_AppOnly_API36`, verification package only:
`python3 scripts/mobile.py integration --local --host-gpu` passed (`app_only_test.dart`: one
internal household prepared by on-device mode, start assistant shown once on the real screen and
skipped, no household row, then backup, failed restore, core crash, APK update and restart). The
first run failed because the assistant covered the More page; the test and the driver now walk
through it. After the update with emptied app records the assistant is offered once more and stays
closed after the next restart; the driver fails if it returns. A scripted screen walk on cleared
verification data additionally showed: "Use on this device" opens the assistant without any
household step; "Start with me" and a name-only save lead to the overview with "You ·"; a forced
stop and relaunch resume at the overview; "Add another person" offers the same name-only step;
after "Finish" a relaunch opens Shopping, and More lists "Start assistant" but no households.
Not covered: an upgrade from a dataset with a named or several households, `TalkBack`, a handset.
The on-device empty shopping text still says "Everyone in your household sees the same list".

Goals, consent and privacy, 2026-11-29, same toolchain: `flutter analyze` without findings,
`flutter test` 103 passed (7 new in `test/goal_privacy_test.dart`: exact weight input, access and
health confirmation before a German-notation goal is saved and erased again, no form without
owner rights, allergies saved only after confirmation, sharing undecided by default, dated,
revocable and restart-safe without any request, 320 dp at 200 % in both languages; the assistant
test now passes the goal step and the sharing question). Core: `person_goal_needs_a_grant_and_
consent_keeps_exact_weights_and_is_erased_on_its_own` and `whole_device_backup_never_bypasses_the_
read_grant_of_a_saved_goal`. Not run for this slice: emulator and handset. The goal is recorded
only; no suggestion or plan reads it. The live recipe server answered `GET /health` with 200 and
`/openapi.json` and `/v1/tags` with 404 on 2026-11-29.
