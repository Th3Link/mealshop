# Plan for Interdata

Slices 1 to 5c and the access settings are implemented: a recipe can be uploaded, checked by rules with its nutrition
calculated and its nutrition tags derived, accepted and read by an app. The customer runs the service at `mealshoprecipes.luehr.dev`.
The customer asked on 2026-11-29 for slice 5c, revisions, the model stages and the read-side gaps, in that order.

## Where this is going
One path from an upload to a recipe the apps can read. Each slice adds one step and is usable
on its own.

```text
upload ─▶ buffer ─▶ checks ───────────────────────────────▶ moderation ─▶ published ─▶ apps
          slice 1   stage 1 rules          slice 2           slice 3       slice 4
                    stage 2 micro model    slice 6           (accept /
                    stage 3 frontier model slice 7            reject /
                      (per item, moderator-approved)          return)
                    nutrition and nutrition tags: slice 5a, 5b
```

A submission is `received` until a moderator decides. Checks never change it; they only add
findings. Nothing is published without a moderator (F43-AI proposal "a person accepts").

## Slices
| # | Goal | Delivers | Criteria | Needs first | Status |
|---|---|---|---|---|---|
| 1 | Take uploads safely | `POST`/`GET` submissions, upload secret, idempotency, bounds, image-link rule, container image, `OpenAPI` description | 1–4, 13 | — | Done |
| 2 | Tell what the rules can settle | `GET /v1/submissions/{id}/checks`: exact ingredient match, unit normalization, mass with evidence, basic plausibility, nutrition completeness; closed tag vocabulary at `GET /v1/tags` | 5 (stage a), 6, 7, 10 (vocabulary) | — | Done |
| 3 | Let a moderator decide | REST only: queue of submissions with their reports; accept with corrections, reject with reason, return; moderator secret | 9 (decisions), 11 | — | Done |
| 4 | Let the apps read | Published items from accepted decisions; `GET` recipes and ingredients by tag and language without a secret; withdrawal | 9 (published revision), 12 | — | Done |
| 5a | Calculate nutrition | Exact nutrition per recipe and serving from matched lines in the rule report; unknown stays unknown | 8 | — | Done |
| 5d | Calculate with ranges and the pinch | `mass_basis` per line, mass and nutrient totals as ranges, tags decided on the whole range, `Prise` = 0.1–0.5 g (ADR 0055, F43-UNITS) | 8, 10 | — | Designed |
| 5e | Density classes for spoons | `data/density-classes.json` from USDA SR Legacy, verifier, spoon mass as `rough_estimate` | 8 | USDA SR Legacy archive (13.5 MB, pinned sha256) | Designed |
| 5f | Estimate missing readings | Group estimates for missing nutrients, flagged `estimated` with group and count (F43-NUTRITION) | 8 | 5d | Designed |
| 5b | Derive nutrition tags | `high-protein`, `high-fibre`, `low-fat`, `low-carb` by the customer's rules (energy share or grams per 100 kcal, and an amount per serving), stated with legal comparison and limits in the vocabulary; published only when derived | 10 (nutrition class) | — | Done |
| Access | Let the operator choose who reaches what | `INTERDATA_ACCESS_TOKEN` (one token for upload, moderation and reading), `INTERDATA_READ_ACCESS` (`public` or `token`) and `INTERDATA_READ_TOKEN` (reads only); the vocabulary is read like published items | 1, 9, 12 (admission) | — | Done |
| 5c | Derive composition tags | `data/composition.json` classifies 280 of 313 catalogue ingredients by identity; vegan, vegetarian, fish, beef, lactose-free, gluten-free derived from matched ingredients and published only when derived | 10 (composition) | — | Done |
| Revisions | Correct a published item | Upload field `revises`; acceptance publishes the next revision under the same id; `?revision=`; withdrawal per revision | 9, 12 | — | Done |
| Read side | Make the data set usable from web clients | `q` on titles; `INTERDATA_READS_PER_MINUTE`; `INTERDATA_CORS_ORIGINS` | 12, 13 | — | Done |
| Viewer | Look at the data set before the clients exist | `/ui` read-only page (ADR 0054) | 12 | — | Done |
| Clients | Show the data set | Read published recipes in the app, the Nextcloud client and the standalone client, with the transparency requirement of F43-THRESHOLDS | — | Own feature and `ux-notes.md` | Not started |
| 6 | Settle more without a person | Micro stage: a configured self-hosted model suggests ingredient, amount and unit for lines the rules left open; automatic after upload | 5 (stage b), 6 | A model named by the operator | Done, not run against a real model |
| 7 | Escalate the rest, on approval | Frontier stage: `POST …/model-checks` is the moderator's approval of one call for one submission; asked only about what the micro stage left | 5 (stage c) | A model named by the operator | Done, not run against a real model |
| UI | Moderate without an HTTP client | A moderator view in the Vue web client (Nextcloud `ExApp` shell and standalone shell); not in the Flutter app | 9 | Slice 3; customer go-ahead; `ux-notes.md` | Undecided (F43-MODERATION) |

Order rationale: slices 3 and 4 come before more checking because they are the shortest way to a
first published recipe that the apps can consume. That path is complete with slice 4. Slices 5–7 then reduce moderator work; they do
not change the path.

Not a slice of this plan: wiring the Mealshop clients to the read API (own feature once slice 4
exists), registration (F43-RIGHTS, replaces the upload secret), and the CDN.

## Decisions that block a slice
| ID | Blocks | Whose | Proposal |
|---|---|---|---|
| F43-MODELS: which models the deployment uses | nothing in code | Customer | Name them in the environment file; see the guide, Model checks. |

## Affected modules
`interdata/` (`src/checks.rs`, `src/decimal.rs`, `src/moderation.rs`, `src/store.rs`, `tags.json`,
`openapi.json`), `interdata/Dockerfile` (copies the reference data the checks embed),
`src/published.rs`, `src/lib.rs`, `src/main.rs`, `deploy/interdata/compose.yaml`, `docs/guides/interdata.md`, ADR 0040, ADR 0041,
ADR 0044, ADR 0045, ADR 0047, ADR 0048, ADR 0049, ADR 0050, ADR 0051, ADR 0052; `src/models.rs`; `data/composition.json`, `scripts/verify_composition.py`.

## Validation
`interdata/tests/api.rs` and unit tests in `interdata/src/{model,checks,decimal}.rs`:

| AC | Tests |
|---|---|
| 1 | `upload_is_buffered_unchanged_and_readable`, `full_recipe_and_ingredient_are_accepted`, `upload_needs_the_secret`, `short_secret_and_bad_cdn_origin_refuse_to_start`, `invalid_recipes_are_rejected_with_a_reason` (including a missing or different licence) |
| 2 | `replay_returns_the_same_submission_and_changed_body_conflicts`, `replay_survives_restart`, `idempotency_key_is_required_and_safe` |
| 3 | `upload_is_buffered_unchanged_and_readable` (stored body equals the bytes sent), `decimals_are_exact_strings`, `ingredient_nutrients_need_a_source` |
| 4 | `invalid_recipes_are_rejected_with_a_reason` (foreign and look-alike hosts), `image_links_wait_for_a_cdn_origin`, `cdn_origin_rejects_paths_and_plain_http` |
| 5 (stage a) | `rule_report_is_read_per_submission_and_changes_nothing` (stage, rule and versions on the report; submission unchanged), `a_fully_resolved_recipe_is_settled` |
| 6 | `nearby_or_ambiguous_names_are_never_substituted`, `exact_match_normalizes_and_converts_only_with_evidence`, `ingredient_uploads_are_compared_with_the_catalogue` |
| 7 | `exact_match_normalizes_and_converts_only_with_evidence` (kg to g; a spoon without retained evidence stays unknown), `written_lines_are_read_without_guessing`, `decimals_round_trip_and_multiply_exactly` |
| 8 | `nutrition_is_summed_exactly_from_matched_lines_and_rounded_once` (values calculated by hand), `nutrition_is_incomplete_instead_of_guessed`, `nutrient_units_match_the_household_server`, `division_rounds_half_up_to_two_places` |
| 9 (decisions) | `a_decision_is_final_and_its_reason_reaches_the_uploader`, `accepting_keeps_the_upload_and_records_the_corrected_version_with_its_report`, `queue_lists_undecided_submissions_with_their_open_findings`, `moderation_needs_its_own_secret`, `capacity_counts_only_undecided_submissions` |
| 9 (published revision), 12 | `an_accepted_submission_is_published_and_read_without_a_secret` (accepted version, checks and catalogue version; no reviewer, note or submission id), `published_lists_filter_by_tag_and_language_and_survive_a_restart`, `a_withdrawal_takes_a_published_item_out_for_good` |
| 11 | `an_ingredient_without_a_source_is_accepted_as_an_identity_only`, `ingredient_nutrients_need_a_source` |
| 10 (nutrition class) | `nutrition_tags_need_the_energy_share_and_the_amount_per_serving` (values by hand, both conditions required), `nutrition_tags_stay_unknown_instead_of_being_guessed` (missing reading, unresolved line, no servings, threshold boundary), `nutrition_tags_are_published_only_when_derived_and_name_their_rule` (published basis and rule; every rule has two conditions, statement, limits, German text and the legal definition or its absence) |
| 10 (composition class) | `composition_tags_follow_the_identity_of_every_matched_ingredient`, `composition_tags_stay_unknown_instead_of_being_guessed` (unmatched, unclassified, rennet, lactose, oats), `every_catalogue_ingredient_is_classified_or_explicitly_left_open`, `an_accepted_submission_is_published_and_read_without_a_secret` (published as derived), `scripts/verify_composition.py` |
| 10 (vocabulary) | `tag_vocabulary_is_listed`, `tags_are_compared_with_the_vocabulary_by_class` |
| 13 | `oversized_and_non_json_uploads_are_refused`, `rate_limit_and_capacity_refuse_new_uploads_but_not_replays`, `unknown_submission_is_not_found`; no submitted URL is fetched and nothing is logged per request |
| 5 (stages b, c) | `the_micro_model_runs_by_itself_and_the_frontier_model_gets_the_rest`, `the_frontier_model_runs_only_when_a_moderator_asks_and_only_suggests` (request shape, candidates, dropped answers, stored once, submission untouched), `a_failing_or_rambling_model_stores_nothing`, `model_settings_that_would_leak_a_key_or_cannot_work_refuse_to_start`; all against a stand-in endpoint |
| 12, 13 (read side) | `published_titles_can_be_searched`, `reading_has_a_ceiling_per_minute`, `browsers_of_configured_origins_may_call_the_api` |
| Revisions | `a_corrected_recipe_becomes_the_next_revision_of_the_same_item` (same id, numbers, earlier revision readable, restart, withdrawal of one revision), `a_revision_needs_a_published_item_of_its_kind` (shape, unknown item, revision as target, withdrawn item) |
| Access (F43-ACCESS) | `one_access_token_runs_a_personal_service`, `the_access_token_works_next_to_separate_secrets`, `reading_can_be_limited_to_token_holders`, `a_read_token_reads_and_does_nothing_else`, `access_settings_that_cannot_work_refuse_to_start`, `tag_vocabulary_is_listed` (public by default) |
| API description | `api_description_is_public_and_its_examples_are_accepted` (upload and decision examples) |

Commands and results are recorded in the pull request.

Not covered or not built in slices 2 and 5: fish and beef in the catalogue (the two tags cannot be met yet); product-level facts such as rennet or the lactose of butter and cheese; nutrition per
100 g of the prepared dish, cooking losses and ranges of uncertainty;
contradiction rules for condition tags; reading ranges, fractions, plurals or inflected names
from text lines by rules (the micro stage suggests them); time plausibility (times are free text); allergen ids
of ingredient uploads; concurrent instances on one directory and the crash window of ADR 0040.

Not built in slices 3 and 4: undoing a decision or a withdrawal; per-moderator identities; a
moderator user interface; a diff between revisions; search in ingredients or steps; a read limit per client.
Not built with the access settings: upload or moderation without any token; per-client tokens.
The endpoints were exercised through the router in tests, not against the deployed instance.
Not built with the model stages: a run against a real model and any measurement of suggestion
quality; retries; cost accounting; model checks for ingredient uploads and condition tags;
sending a key over plain HTTP (refused at start).
