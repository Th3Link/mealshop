# ADR 0047: Interdata derives nutrition tags from stated rules and publishes the rule with the tag

Status: Accepted for F43 slice 5b (nutrition tags)
Date: 2026-11-29

## Context
F43 criterion 10 wants nutrition tags (`high-protein`, `high-fibre`, `low-fat`, `low-carb`)
derived from calculated nutrition against a threshold that names its source. The customer
decided F43-THRESHOLDS on 2026-11-29 in two steps: first that this must be very transparent in
the documentation and in every client that shows the tags (the app, the Nextcloud app and the
standalone web client), then the rules themselves: a relative condition combined with an
absolute amount per serving, both required. The customer's reasoning: energy share suits
macronutrients, grams per 100 kcal suits fibre, and the amount per serving adds what a meal
really delivers; per 100 g depends on water content. The amounts per serving are proposed
classification rules for main meals, not legal definitions.

The project forbids invented nutrition or health claims; evidence and uncertainty belong in
the model and the UI.

Read in the primary sources on 2026-11-29 (EUR-Lex, consolidated texts):
- Regulation (EC) No 1924/2006, Annex. *High protein*: at least 20 % of the energy value is
  provided by protein. *High fibre*: at least 6 g of fibre per 100 g or at least 3 g per
  100 kcal. *Low fat*: no more than 3 g of fat per 100 g for solids or 1.5 g per 100 ml for
  liquids (1.8 g per 100 ml for semi-skimmed milk). The Annex has no claim about low
  carbohydrate.
- Regulation (EU) No 1169/2011, Annex XIV: protein 4 kcal/g, carbohydrate (except polyols)
  4 kcal/g, fat 9 kcal/g.

Interdata knows the mass of the ingredients as entered, not of the prepared dish, and
reference compositions, not the products used (ADR 0041).

## Alternatives
- *Keep nutrition tags as declared by contributors.* No rule to explain, but the tag then
  states something nobody checked.
- *The legal definitions alone.* Authoritative for three tags, but "low fat" per 100 g cannot
  be judged without the mass of the prepared dish, a high share says nothing about the amount
  in a meal, and "low carb" has no definition. Built first and replaced by the customer's
  rules.
- *Thresholds as constants in code.* Simple, but the text a client shows and the number the
  code compares could drift apart.

## Decision
- The four tags are **Mealshop's own classification of recipes as main meals**, not nutrition
  claims within the meaning of Regulation (EC) No 1924/2006. Every rule is marked
  `authority: "mealshop"`.
- Each tag needs both of its conditions:

  | Tag | Relative | Per serving |
  |---|---|---|
  | `high-protein` | at least 20 % of energy from protein | at least 20 g protein |
  | `high-fibre` | at least 3 g fibre per 100 kcal | at least 6 g fibre |
  | `low-carb` | at most 20 % of energy from available carbohydrate | at most 30 g |
  | `low-fat` | at most 20 % of energy from fat | at most 15 g fat |

- "Carbohydrate" is the catalogue's available carbohydrate (without fibre), which is what the
  4 kcal/g factor applies to. The energy of the recipe is the sum of the catalogue's energy
  readings.
- The rules live in the tag vocabulary (`interdata/tags.json`, `interdata-tags-2`): per tag the
  conditions with kind, nutrient, comparison, threshold and unit, a `statement`, its `limits`
  and the `legal_definition` for comparison with its source, or `null` where the law has none,
  each with a German translation. The code reads the numbers from there, so what
  `GET /v1/tags` shows is what is compared. A general `derivation` text states the basis,
  that the amounts per serving are proposals and not legal definitions, that the regulation
  governs commercial claims and that "low carb" is not an authorised claim.
- Comparisons use the exact sums of ADR 0041; a value exactly on a threshold counts.
- The outcome is reported per condition and per tag. A tag is `not_met` as soon as one
  condition fails, `met` when both hold, otherwise `unknown`. It is unknown when the nutrition
  is incomplete, when an ingredient lacks the reading a condition needs, or when the recipe
  states no servings. Unknown never becomes "not met".
- A nutrition tag is published only when derived, with `basis: "derived"` and the rule id.
  A contributor's nutrition tag never publishes one; it only produces a finding: confirmed,
  contradicted (open) or unconfirmed (open). Composition and condition tags stay declared.
- Clients that show a derived tag must show its statement, limits and legal comparison from
  the vocabulary and the general derivation text. This is a requirement on the client
  features, recorded in the F43 specification; no client reads Interdata yet.

## Consequences
- `low-fat` here is not the legal "low fat": a recipe can carry the tag without meeting the
  legal definition and the other way round. The vocabulary says so.
- The amount per serving depends on the servings a contributor states; a wrong count moves a
  recipe across a threshold. Moderators see the figures in the report.
- Recipes with one unresolved line, or without servings, get no nutrition tag. That will be
  common until more lines can be read (slice 6).
- Changing a threshold is a new vocabulary version. Published items keep the tags derived at
  acceptance under the version named in their rule id; they are not recomputed.
- Composition tags and contradiction rules for condition tags remain unbuilt; they need diet
  and allergen identity in the ingredient catalogue.
