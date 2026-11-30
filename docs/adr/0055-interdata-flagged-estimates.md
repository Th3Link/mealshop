# ADR 0055: Interdata nutrition may use flagged estimates, calculated as ranges

Status: Proposed for F43 (F43-UNITS, F43-NUTRITION); the first slice is built after review
Date: 2026-11-30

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

## Consequences
- More recipes reach a nutrition value or tag; wide ranges still end as unknown, which is the
  honest answer.
- Rule set and tag vocabulary versions change (`interdata-rules-5`); items accepted earlier keep
  their stored report.
- Two new reviewed data files (density classes, groups) with their sources; a verifier checks
  every entry against the retained primary records.
- Built in slices: (1) ranges in the calculation, the pinch and the `mass_basis` fields;
  (2) density classes from USDA SR Legacy; (3) nutrient group estimates.
- The USDA SR Legacy release already pinned in `data/sources/usda-selected.json` (CC0) is the
  source for slice 2; it needs the full archive, which is not in the repository.
