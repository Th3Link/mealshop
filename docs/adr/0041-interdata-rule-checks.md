# ADR 0041: Interdata rule checks are computed on request from embedded reference data

Status: Accepted for F43 slice 2 (check stage 1)
Date: 2026-11-29

## Context
F43 checks buffered uploads in three stages, cheap before expensive: deterministic rules, a
self-hosted micro model, a moderator-approved frontier model. Slice 2 builds the first stage.
It needs the ingredient catalogue and the retained unit conversions, which so far only the
household server reads, and a place for its results. ADR 0040 deferred sharing types with the
server and left persistence beyond the file buffer to the review slice.

## Alternatives
- *Store findings as records beside the submission.* Needed once a stage costs money or time or
  is not reproducible. For pure rules it adds a write path, a schema and stale results after
  every catalogue or rule update, with nothing gained.
- *Depend on `mealshop-server` as a library for its catalogue types.* One model, but the
  intake image would compile the household server and its dependency set for a name index.
- *Load the catalogue from a configured path or URL at runtime.* Lets the operator update data
  without a release, and lets a wrong file change every result without a version in the image.
- *Reject unknown tags and unknown ingredient ids at intake.* Simpler for consumers, but breaks
  uploads the deployed slice 1 accepts and loses input a reviewer could correct.

## Decision
- The rule report is a pure function of the stored upload, the rule set and the reference
  data. `GET /v1/submissions/{id}/checks` computes it on request; nothing is stored. Every
  report names the rule-set, catalogue, conversion and vocabulary versions it used, and every
  finding names its stage and rule revision.
- `data/catalogue.json` and `data/conversions.json` are compiled into the binary and read with
  a few private structures that take only names, aliases, translations, nutrient ids and
  conversion evidence. A catalogue update reaches the service with a release.
- Matching is exact: a declared catalogue id, or exactly one ingredient whose name or alias in
  any language equals the written name (whole, or before a comma or parenthesis) after case and
  whitespace folding. Several ingredients for one name are reported as candidates. Nothing
  else matches at this stage.
- Quantities are exact decimals in millionths. kg and l are normalized to g and ml. A mass
  comes from a stated mass, or from exactly one retained conversion record for that ingredient
  and unit when the product is exact to six fractional digits; otherwise it is unknown.
- Text lines are read only in the form `<decimal> [unit] <name>` with a point or comma as the
  decimal sign. Anything else is left unread and open.
- The tag vocabulary is `interdata/tags.json`: closed, versioned, English ids, translations,
  three classes. Intake still accepts any syntactically valid tag; the report flags unknown
  ones and marks declared composition and nutrition tags as unconfirmed.
- A finding is either informational or open. Open findings are the input of later stages and
  of the reviewer; this slice has neither.

## Amendment 2026-11-29: nutrition (F43 slice 5a, rule set `interdata-rules-2`)
- The report of a recipe carries a `nutrition` block. It has values only when every line has
  a matched ingredient, a mass and a catalogue profile with an energy reading; otherwise it
  says which lines lack what and holds no values. Partial sums were rejected: they read as
  totals.
- A nutrient is reported only when every ingredient has a reading for it. Otherwise it is
  listed as unknown with the ingredients that lack it. Different carbohydrate definitions are
  never merged.
- Sums are exact integers (line mass in millionths of a gram times reading in millionths per
  100 g). The only rounding is the final division, to two decimal places, half up, as the
  household server reports totals; per serving is divided before rounding. The report states
  the basis and the rounding.
- Values describe the ingredients as entered: reference compositions without cooking losses
  or yield, so nothing per 100 g of the prepared dish is given. The household server's ranges
  of uncertainty are not reproduced.
- Units come from a copy of the server's nutrient table; a test compares the two.
- A published item keeps the report from its acceptance (ADR 0045); items accepted under
  `interdata-rules-1` have no nutrition block.

## Consequences
- A report can change when the service is updated; the versions say why. Once a model stage
  or a moderator decision depends on a report, that stage must store what it saw (slice 3
  persistence ADR).
- The image grows by the catalogue (about 1 MB) and `interdata/Dockerfile` copies two data
  files.
- Plurals, inflected names, fractions and ranges stay open until the micro-model slice; German
  everyday names missing from the catalogue aliases are reported as unmatched.
- The two catalogue readers (server and Interdata) can drift; a renamed catalogue field breaks
  the Interdata tests, which run against the real file.
- One plausibility heuristic exists (more than 2000 g of one ingredient per serving). It only
  raises a finding.
