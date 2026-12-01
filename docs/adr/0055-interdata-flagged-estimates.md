# ADR 0055: Interdata nutrition may use flagged estimates, calculated as ranges

Status: Accepted for F43 (F43-UNITS, F43-NUTRITION, F43-COMPOSITE); slices 5d and 5e are built, 5f and 5g are designed
Date: 2026-11-30, amended 2026-12-01

## Context
Interdata calculates nutrition exactly from matched lines and leaves it incomplete when a line
has no mass or an ingredient lacks a reading (ADR 0041; slice 5a). In practice that leaves most
recipes incomplete: "1 EL Olivenöl" and "1 Prise Salz" have no mass (only 23 of 313 catalogue
ingredients have a sourced household portion, and "Prise" is not a unit at all), and an
uploaded ingredient may report only a few nutrients. On 2026-11-30 the customer decided:
- F43-UNITS C: spoons and pinches are converted to mass: from a sourced portion where there is
  one, otherwise from a density class; the pinch is a fixed rule of thumb of 0.1–0.5 g.
- F43-NUTRITION: a nutrient value that is not known exactly is estimated and flagged.
The household app already allows this under ADR 0019 (ranges, `estimated`) and ADR 0039
(`mass_basis`); AGENTS forbids inventing nutrition, so every estimate needs evidence and its
uncertainty shown.

On 2026-12-01 the customer decided F43-COMPOSITE C and allowed the download of the pinned USDA
SR Legacy archive (F43-USDA A), see Composite ingredients below.

## Alternatives
- *Keep it incomplete.* Honest, but almost no recipe ever gets a nutrition tag.
- *One number per estimate (a midpoint).* Looks exact, hides the spread and can set a tag
  wrongly.
- *Estimate by a model.* No evidence trail, not reproducible.
- *Copy the nearest food.* Forbidden: it loses identity and uncertainty.

## Decision
1. **Mass basis.** Every line's mass states its basis, as in ADR 0039: `weighed`,
   `source_portion`, `rough_estimate`, `unknown`. A rough estimate carries a minimum and a
   maximum in exact decimals, never a single number.
2. **Where a spoon's mass comes from**, in this order: a sourced portion in
   `data/conversions.json` (exact, `source_portion`); else the density class of the ingredient
   (`data/density-classes.json`: a class per kind of food with a g/ml range taken from the
   minimum and maximum of USDA SR Legacy portions of named foods of that class, with their ids,
   release and licence retained) applied to the metric spoon of 5 and 15 ml (`rough_estimate`);
   else unknown. An ingredient with no class stays unknown.
3. **The pinch** (`Prise`, `pinch`) is 0.1–0.5 g for any ingredient. It
   is a Mealshop convention set by the customer, recorded as such, not a measurement.
4. **Missing nutrient readings.** A reading the ingredient does not report is estimated, in
   this order: a same-source supplement of the household app (ADR 0019, a reported fact); else
   the minimum and maximum over the catalogue entries of the ingredient's group that report it,
   when at least five entries do (`estimated`, with the group and the count); else unknown. A
   reported reading always wins. The group is finer than the catalogue `category` where that
   category mixes unlike foods; the grouping is part of the data and reviewed.
5. **Calculation as ranges.** A nutrient total is a minimum and a maximum, computed exactly
   from the lines' mass ranges and the readings' ranges, rounded outward once. It is `exact`
   when every contributing mass and reading is exact. The rule report lists the lines and
   nutrients that are estimated and why.
6. **Tags.** A nutrition tag is *met* only when its whole range meets the threshold, *not met*
   only when the whole range misses it, and otherwise unknown. Nothing is decided on a
   midpoint. Composition tags do not use estimates.
7. **Published items and clients** show that a value is estimated and its range; a reported
   value is never replaced.

## Composite ingredients (F43-COMPOSITE C, designed, not built)
A composite ingredient such as sourdough is individual for every baker, so it is never one fixed
value. Two ways are allowed side by side:
- **Components with ranges.** An ingredient may name its components, each with a minimum and a
  maximum share of the mass (water 40-60 %, flour 40-60 %), labelled "typical, not your own". Its
  composition tags (vegan, gluten, lactose) follow exactly from its components' identities and
  are unknown when one is; its nutrients are the range over the components' readings and shares,
  through the range calculation above. This is the default.
- **Parts of the recipe.** A recipe may carry the preparation as its own part with its real lines
  (ADR 0018 of the household app), which is exact and used instead of the typical ranges.
Built after the range calculation (plan 5g); it needs a spec for the upload shape.

## Consequences
- Slices 5d and 5e are built: `mass_basis` and `grams_range` per line, nutrient totals as ranges
  (`estimated`, `total_range`, `per_serving_range`, `estimated_lines`), tags decided on the whole
  range, `Prise`/`pinch`, `data/density-classes.json` (seven classes, 48 ingredients, 50
  portions of USDA SR Legacy 2018-04) with `scripts/build_density_classes.py` and
  `scripts/verify_density_classes.py`. Rule set `interdata-rules-5`.
- A volume in `ml` of an ingredient in a class is estimated the same way as a spoon.
- More recipes reach a nutrition value or tag; wide ranges still end as unknown, which is the
  honest answer.
- Rule set and tag vocabulary versions change (`interdata-rules-5`); items accepted earlier keep
  their stored report.
- Two new reviewed data files (density classes, groups) with their sources; a verifier checks
  every entry against the retained primary records.
- Built in slices: (1) ranges in the calculation, the pinch and the `mass_basis` fields;
  (2) density classes from USDA SR Legacy; (3) nutrient group estimates; (4) composite
  ingredients.
- The full USDA SR Legacy archive (not in the repository; sha256 pinned in
  `data/sources/usda-selected.json`) is needed only to regenerate the density classes.
