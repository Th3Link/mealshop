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

## Later
- [ ] Accept with a corrected version, using model suggestions.
- [ ] Corrections of published recipes (`revises`) and ingredient uploads.
- [ ] Browse and import published recipes; show derived tags with their rule text.
- [ ] Condition tags on upload.
- [ ] Decide whether an assistant may prepare an upload (customer decision F44-MCP).

Merge gate: remote CI must pass on the exact PR head.
