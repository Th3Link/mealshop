# Delivery plan

## Slice 1 — tokens, upload, status, moderation
- [x] Read F43, the service guide and API, F17 and the sharing rules for imported recipes.
- [x] Server: household link with tokens (0600), preview, upload with a stored replay key,
  upload states, rule report, forwarded moderation actions (AC 1–8).
- [x] Integration tests against the real recipe service on a loopback port.
- [x] Client: Recipe server page, entry on the recipe, English and German texts.
- [x] Embedded browser check against a local recipe service; see validation.
- [ ] Check against the customer's public service with the customer's tokens.
- [ ] Helm value for `MEALSHOP_INTERDATA_URL` (the default is the public service).

## Slice 2 — browse and take over published recipes
- [x] Server: read-only forwarding of the published list and one recipe (AC 9).
- [x] Client: "Choose from the recipe server" in Add recipe, search, look at, review a copy.
- [x] Fix: storing tokens in a household without a directory failed.
- [x] Embedded browser check in `e2e/recipe-server.spec.ts`; see validation.

## Later
- [ ] Accept with a corrected version, using model suggestions.
- [ ] Corrections of published recipes (`revises`) and ingredient uploads.
- [ ] Show derived tags of published recipes with their rule text.
- [ ] Condition tags on upload.

Decided: no assistant tool prepares or sends an upload (F44-MCP = A, 2026-11-30).

Merge gate: remote CI must pass on the exact PR head.
