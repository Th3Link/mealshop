# ADR 0046: Interdata derives nutrition tags from stated rules and publishes the rule with the tag

Status: Accepted for F43 slice 5b (nutrition tags); the low-carb threshold awaits the customer's
confirmation
Date: 2026-11-29

## Context
F43 criterion 10 wants nutrition tags (`high-protein`, `high-fibre`, `low-fat`, `low-carb`)
derived from calculated nutrition against a threshold that names its primary source. The
customer decided F43-THRESHOLDS on 2026-11-29: the EU regulation where it defines the claim, a
pragmatic own rule for "low carb", and this must be very transparent in the documentation and
in every client that shows the tags (the app, the Nextcloud app and the standalone web client).
The project forbids invented nutrition or health claims; evidence and uncertainty belong in
the model and the UI.

Read in the primary sources on 2026-11-29 (EUR-Lex, consolidated texts):
- Regulation (EC) No 1924/2006, Annex. *High protein*: at least 20 % of the energy value is
  provided by protein. *High fibre*: at least 6 g of fibre per 100 g or at least 3 g per
  100 kcal. *Low fat*: no more than 3 g of fat per 100 g for solids or 1.5 g per 100 ml for
  liquids. The Annex has no claim about low carbohydrate.
- Regulation (EU) No 1169/2011, Annex XIV: protein 4 kcal/g, carbohydrate (except polyols)
  4 kcal/g.

Interdata knows the mass of the ingredients as entered, not of the prepared dish, and
reference compositions, not the products used (ADR 0041).

## Alternatives
- *Keep nutrition tags as declared by contributors.* No rule to explain, but the tag then
  states something nobody checked.
- *Thresholds as constants in code.* Simple, but the text a client shows and the number the
  code compares could drift apart.
- *Derive per 100 g of the entered ingredients throughout.* One basis, but water that cooks
  off or is added changes the result; energy-based rules do not have that weakness.
- *Cite a research definition for "low carb".* A definition from the literature could not be
  read from its source on the day of this decision, and an unverified citation would lend the
  rule an authority it does not have.

## Decision
- The rule of each nutrition tag lives in the tag vocabulary (`interdata/tags.json`,
  `interdata-tags-2`): kind, nutrient, comparison, threshold and unit, its `authority`
  (`regulation` or `mealshop`), the source with URL, version and retrieval date, a `statement`
  and its `limits`, each with a German translation. The code reads the numbers from there, so
  what `GET /v1/tags` shows is what is compared. A general `derivation` text states the basis
  and that the tags are neither product claims nor advice.
- Rules: `high-protein` at least 20 % of energy from protein; `high-fibre` at least 3 g per
  100 kcal (the per-100-g alternative is not evaluated); `low-fat` at most 3 g per 100 g of
  ingredients as entered (the solids threshold; the liquids threshold is not applied);
  `low-carb` at most 25 % of energy from available carbohydrate. The last is Mealshop's own
  convention, labelled as such, with no source.
- Comparisons use the exact sums of ADR 0041; a value exactly on the threshold counts. The
  energy of the recipe is the sum of the catalogue's energy readings.
- The outcome per tag is `met`, `not_met` or `unknown`. It is unknown whenever the nutrition
  is incomplete or an ingredient lacks the reading the rule needs. Unknown never becomes
  "not met".
- A nutrition tag is published only when derived, with `basis: "derived"` and the rule id.
  A contributor's nutrition tag never publishes one; it only produces a finding: confirmed,
  contradicted (open) or unconfirmed (open). Composition and condition tags stay declared.
- Clients that show a derived tag must show its statement, limits and source from the
  vocabulary and the general derivation text. This is a requirement on the client features,
  recorded in the F43 specification; no client reads Interdata yet.

## Consequences
- The regulation's thresholds are applied to recipes, for which it was not written. The
  vocabulary says so.
- `low-fat` can be wrong for the prepared dish in both directions; the vocabulary says so.
- Recipes with one unresolved line get no nutrition tag at all. That will be common until
  more lines can be read (slice 6).
- Changing a threshold is a new vocabulary version. Published items keep the tags derived at
  acceptance under the version named in their rule id; they are not recomputed.
- Composition tags and contradiction rules for condition tags remain unbuilt; they need diet
  and allergen identity in the ingredient catalogue.
