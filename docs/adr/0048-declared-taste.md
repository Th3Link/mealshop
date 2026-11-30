# Declared starting preferences as a household record beside the profiles

Status: Accepted
Date: 2026-11-29
Scope: F41 (acceptance 9, 10), F11, F43

## Context

The customer wants a new user to rate a few real dishes at setup so that suggestions have a
starting point, repeatable later ("train again"). FL-STARTER fixed that the dishes come from the
customer's recipe server and are not bundled. F11 learns only from completed cooking, per
household, opt-in and in epochs (ADR 0021); a statement made at setup is not an observation and
must not look like one. The dietary profile is replaced as a whole by its clients and rejects
unknown fields, so a new profile field would be dropped by the Vue client's next save.

## Alternatives

- A field on the household member: rejected, see above; it would also mix a soft statement into
  the document that carries the hard rules.
- Writing synthetic ratings into the cooking history: rejected. It fabricates observations and
  would be deleted or rebuilt by the learning epochs.
- A device-local record like the "this is me" marker: rejected. The planner lives in the core and
  in connected mode on the server; a second phone and a backup would not have the statement.
- Sending the profile to the recipe server so that it filters: rejected. Dietary rules and
  allergies stay on the device or the household's own server.

## Decision

A separate household file `taste.json` holds at most one statement per person: when it was
declared (set by the service), the HTTPS origin the dishes came from, and up to 24 dishes in the
person's own order with the published id, title, language and declared tags copied as published,
and a rating `like`, `neutral` or `dislike`. `GET /api/household/taste` is readable like the
profiles and labels the data `declared_at_setup`; `PUT` and `DELETE
/api/household/people/{person}/taste` need a writing role and the file's revision. Saving replaces
that person's statement, erasing removes it alone; neither touches the cooking history, the
learning setting or its aggregates. Statements of people who no longer exist are not shown and
leave with the next write. The file is part of the household directory and therefore of backups.

The app fetches the dishes with the recipe server's public read API after an explicit tap that
names the host; no secret, account or personal data is sent. A dish is offered only when the
person's hard rules allow it, decided on the household's side by the existing evaluation
(`POST /api/household/evaluate`) over the ingredient ids the recipe server identified. A dish with
a line that is not identified, an ingredient the catalogue does not know or a diet that cannot be
judged is not offered to a person who has any hard rule; the number left out is shown. For a
person without hard rules every published dish is offered.

## Consequences

- No new crate, no profile schema change, no change to the learning model.
- The statement is recorded and inspectable; **no ranking reads it yet**. Using it as a prior
  next to observed history, its explanation and the offline evaluation against the F11 baseline
  are a separate slice.
- FL-TASTE-USE A (2026-11-30): the app hands every liked dish in as a recipe suggestion
  (`POST /api/household/suggestions`, the inbox of F39) with its public source link, author and
  original wording. It becomes a recipe only through the reviewed import; nothing is saved
  unreviewed.
- FL-RECIPE-TAGS B (2026-11-30): the order of suggestions reads the statement through
  composition tags derived from a recipe's ingredients
  ([ADR 0053](0053-household-composition-tags.md)). The sentence above, "no ranking reads it
  yet", is superseded by that.
- The check is as good as the published identification and the catalogue: it is not an allergy
  clearance, and the UI says so.
- Derived nutrition tags are not shown on the cards, because their mandatory rule text
  (ADR 0047) is only served with the upload secret; declared tags are stored, not displayed.
- Titles are copied, so a withdrawn dish stays readable in the statement. It is household
  content from a CC0 source; no private data leaves with it.
