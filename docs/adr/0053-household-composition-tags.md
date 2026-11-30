# Household recipes get derived composition tags for the declared-taste plus

Status: Accepted
Date: 2026-11-30
Scope: F41 (acceptance 9, 10), F11; amends ADR 0048 (declared taste) and ADR 0049

## Context

The customer decided that a liked starter dish also gives "dishes with the same tags" a soft plus
(FL-TASTE-USE A, 2026-11-30). Household recipes carry no tags, so there was nothing to compare
with. Asked where recipe tags come from, the customer first chose to copy the starter dish's tags
onto the saved recipe and then corrected that to FL-RECIPE-TAGS B (2026-11-30): tags are derived
from the ingredients (vegan, vegetarian, fish, beef), for all recipes, only when every ingredient
is known.

ADR 0049 already derives exactly these tags on the recipe server from `data/composition.json`
and the published rules in `interdata/tags.json`, and stated that the household server does not
read that file. F11 ranks by declared dislikes, then by learned history when the owner opted in
(ADR 0021); declared taste is a statement, not an observation (ADR 0048).

## Alternatives

- Copy the published tags onto the saved recipe (FL-RECIPE-TAGS A): rejected by the customer.
  It would cover only recipes that came from the recipe server and keep a tag after the cook
  changed the ingredients.
- Store derived tags in the recipe: rejected. They follow from the lines and the identity file;
  a stored copy would go stale with either.
- A second rule set in the household server: rejected. The four rules are read from the same
  vocabulary file the recipe server publishes, so both derive the same tag from the same lines.
- Also derive `lactose-free` and `gluten-free`: rejected here. Next to a person's allergies and
  intolerances they would read like a clearance; hard rules stay with F25/F27.
- Feeding the statement into the learned aggregates, or raising the model version: rejected.
  Without a statement the order is unchanged, so `rules-v1` and `history-v1` keep their meaning
  and their offline evaluation; the plus is reported as its own, separately versioned part.

## Decision

The household server derives `vegan`, `vegetarian`, `fish` and `beef` for a recipe revision from
the ingredient ids of all its lines, with `data/composition.json` and the composition rules of
`interdata/tags.json` compiled in. "Vegan" and "vegetarian" need every line classified and
agreeing; a household-declared ingredient, an unclassified product or possible rennet leaves them
underived. "Fish" and "beef" need one such line. The tags are computed when candidates are
ranked. They are not stored, not part of the recipe, never used by the dietary evaluation and
not an allergy clearance.

For each attendee of the meal, a tag counts as liked when their statement has more liked than
disliked starter dishes with that tag. A candidate gets `40 × (attendees who liked one of the
recipe's derived tags) / (attendees)` points, rounded down: at most 40, less than one five-star
rating adds (66). Within the group of equal declared ingredient dislikes, rule mode orders by
these points before recipe identity; learned mode adds them to the score. Hard rules filter
before ranking as before, and the discovery position is unchanged.

Each explanation carries `declared` with the points, the shared tags and the rule version
(`<vocabulary>/<identity>`), and the reason `declared_taste` when points were given. The week
planner lists `declared_taste` among its criteria. Erasing or replacing a statement changes the
next ranking; nothing is kept from the old one.

## Consequences

- No new crate and no stored data. The server binary embeds two more data files; the identity
  file's verifier already runs in CI.
- ADR 0049's sentence "the household server does not read the file" no longer holds: it reads
  it for this plus only. Diet in a household still is what the household sets.
- The catalogue has no fish and no beef, so in practice only `vegan` and `vegetarian` can match.
  Recipes with cheese or quark are never `vegetarian`, and a recipe with one household
  ingredient gets no tag. Nutrition and condition tags of starter dishes are not compared.
- The plus works without the learning opt-in, like declared dislikes. It has not been evaluated
  against real choices; the tests show the order on synthetic recipes only.
- The Nextcloud client shows the reason with the shared tags. The Flutter app has no suggestion
  list yet, so the plus is not visible there.
