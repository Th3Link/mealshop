# ADR 0049: Interdata derives composition tags from a curated ingredient identity file

Status: Accepted for F43 slice 5c (composition tags)
Date: 2026-11-29

## Context
F43 criterion 10 wants composition tags (vegan, vegetarian, fish, beef, lactose-free,
gluten-free) derived from the matched ingredients, unknown ingredients making a tag unknown,
and a "free from" tag being information, never an allergy clearance. Until now they were
published as declared by the contributor.

The catalogue (313 ingredients) records no diet. `data/allergens.json` records 106 positive
allergen identities and states that omissions never assert absence: no cheese has a milk
entry and no pasta a gluten entry. Neither can carry a "free from" or a vegan statement.

The project forbids invented health claims and never fills an unresolved product from a
nearby food. Read on EUR-Lex on 2026-11-29:
- Regulation (EU) No 1169/2011, Annex II, point 1: "Cereals containing gluten, namely: wheat,
  rye, barley, oats, spelt, kamut or their hybridised strains, and products thereof".
- Commission Implementing Regulation (EU) No 828/2014, Annex: "gluten-free" may only be stated
  where the food as sold contains no more than 20 mg/kg of gluten; oats in such food must be
  specially produced to avoid contamination.
The European Union has no legal definition of "vegan" or "vegetarian".

## Alternatives
- *Keep composition tags declared.* Nothing to curate, but the tag states what nobody checked.
- *Infer absence from `allergens.json`.* It says itself that it must not be read that way.
- *Extend `allergens.json` to a complete matrix.* The household server treats it as allergy
  evidence and hard constraints; widening it for tags would change that feature under another
  heading. A consistency check between the two files is enough.
- *Derive origin from the catalogue category.* `legumes_protein` holds tofu and whey powder,
  `pantry` holds butter and salt; categories are for shelves, not identity.
- *Classify every product.* Margarine, fortified drinks, baking powder and "unspecified"
  records do not state what is in them.

## Decision
- `data/composition.json` (`composition-identity-1`) classifies each catalogue ingredient by
  the identity of its source record: `origin`, `gluten_cereal` (Annex II, point 1), `lactose`
  (`none`, `contains`, `free` when the record names the product lactose-free, `unknown` for
  butter, cheese and protein powders) and `slaughter_products` (`unknown` for cheese, quark,
  skyr and whey, commonly made with rennet that may come from calves).
- An ingredient is either classified or listed as `unclassified` with the reason: compound,
  fortified, flavoured or unspecified products. `scripts/verify_composition.py` requires every
  catalogue ingredient in exactly one list, checks the fields against each other and fails
  when an entry contradicts a positive allergen identity. It runs in CI.
- The six tags get a rule in the tag vocabulary (`interdata-tags-3`) with the check the code
  runs, a statement, its limits and German text; `gluten-free` shows the legal statement of
  Regulation 828/2014 for comparison. The rules are marked `authority: "mealshop"`.
- A tag needs every line matched and classified to be `met`. One known contradicting line
  makes it `not_met` even when other lines are unknown. Otherwise it is `unknown`. "Contains"
  tags (`fish`, `beef`) are `met` by one line. The report names the deciding lines.
- A composition tag is published only when derived, like a nutrition tag (ADR 0047). A
  declared one only produces `tag_confirmed`, `tag_contradicted` or
  `declared_tag_unconfirmed`. Only condition tags are still published as declared.
- Oats count as a cereal containing gluten. `gluten-free` here means "no ingredient is a
  gluten cereal", not the legal statement about the food; the vocabulary says so.
- The household server does not read the file. Diet in a household stays what the household
  sets (F25, F27).
  Amended 2026-11-30 by [ADR 0053](0053-household-composition-tags.md): the household server
  reads it to order suggestions by declared taste, not for any dietary rule.

## Consequences
- **This changes slice 4:** a declared `vegan` is no longer published. A recipe with one
  unmatched line (a pinch of salt written as text) gets no composition tag until a moderator
  corrects the line. That will be common until more lines can be read (slice 6).
- The catalogue has no fish and no beef, so those two tags cannot be `met` yet.
- Recipes with cheese or quark are never tagged `vegetarian`, and recipes with butter never
  `lactose-free`, although many would qualify. Stating them would need product data.
- A new catalogue ingredient fails the verifier until someone classifies it or lists it as
  unclassified; `catalogue_version` in the file must be raised with that review.
- The classification is Mealshop's reading of food identity. It does not cover additives,
  processing aids, traces or cross-contact, and it is never an allergy clearance.
- Published items keep the tags derived at acceptance under the rule version they name.
- Items accepted before this ADR have no derived composition tags in their stored report, so a
  composition tag they declared is no longer shown. They are not recomputed; a corrected
  revision (ADR 0050) gets the derived tags.
- Contradiction rules for condition tags remain unbuilt.
