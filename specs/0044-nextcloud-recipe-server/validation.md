# F44 validation evidence

Date: 2026-11-30. Slices 1 and 2.

| Criterion | Evidence |
| --- | --- |
| AC 1, 6 | `src/exapp/interdata_tests.rs`: only the owner stores tokens, answers never contain them, the file is 0600, an editor and a reader are refused where stated. |
| AC 2, 4 | Same test against the real `mealshop-interdata` router on a loopback port: preview equals the sent body, the dedication is required, a repeat returns the same submission, state and rule report are read back. |
| AC 3 | `only_what_the_cook_entered_is_sent_and_foreign_recipes_are_refused`: imported and photo recipes are refused; household ingredients carry no id; spoons and pieces stay as entered. |
| AC 5 | Queue, detail, accept, a second decision refused, withdrawal, model check without a configured model, and paths outside the offered part answer 404. |
| AC 7 | `an_unreachable_service_is_reported_and_nothing_is_marked_uploaded`; a refused token answers `interdata_token_rejected`. |
| AC 1–5 in the browser | `clients/nextcloud/e2e/recipe-server.spec.ts` in Nextcloud 35.0.2 through the `AppAPI` proxy against a local recipe service: share with preview and dedication, state, rule report, review, accept, withdraw; axe WCAG 2.2 AA without violations on the share and review views; no horizontal overflow at 390 and 1440 px; German heading. |
| AC 9 | `published_recipes_are_browsed_and_read_by_members_who_may_add_recipes` against the real service (list, title search, one item with its check, readers and strangers refused, malformed queries and ids refused, withdrawn item answers 410); `clients/nextcloud/tests/published-recipe.test.ts` (ids only where matched, exact amounts only); the browser test takes a published recipe over into the review, saves it and axe finds no violations. |

Not verified: the customer's public service with real tokens (only `/health`, the empty
published list and `401` without a token were read there); a model check with a configured
model; several moderators at once; dark theme and screen readers by a person.
