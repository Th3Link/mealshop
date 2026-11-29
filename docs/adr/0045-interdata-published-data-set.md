# ADR 0045: Interdata publishes accepted decisions directly, read without a secret

Status: Accepted for F43 slice 4; public reading is a proposal until the customer confirms it
(F43-READ)
Date: 2026-11-29

## Context
F43 slice 4 makes accepted submissions readable for the apps, filtered by tag and language
(criterion 12), and completes criterion 9: acceptance creates an immutable published revision.
ADR 0044 stores each decision as an immutable file with the accepted version and its rule
report and left identifiers, later revisions, withdrawal and the index to this slice.
Recipes are dedicated to the public domain on upload (F43-LICENCE); no contributor identity is
kept (F43-RIGHTS). A public data set also needs a way to take an item down, for example after
a rights complaint.

## Alternatives
- *Copy each accepted item into its own published file.* A self-contained record, but a second
  write per acceptance with a crash window between the two, and two places that must agree.
- *Read behind the upload secret.* Keeps the data set closed, but every app would have to ship
  a secret that also admits uploads, for data that is CC0 by decision.
- *A separate read secret or accounts.* Possible later; registration is undecided.
- *A database index.* Needed for full-text search or large sets; filtering by tag and language
  over an in-memory list does not need it.
- *Deleting withdrawn items.* Frees the data, but loses the record of what was published and
  why it was taken out, and breaks the rule that nothing is removed.

## Decision
- A published item **is** the accepted decision: its content is the accepted version (the
  corrected one, or the upload as sent), its checks are the stored rule report, its time is
  the decision time. Nothing is copied. Acceptance therefore publishes atomically with the
  create-new write of the decision.
- The public id is `rec-<n>` or `ing-<n>`, where `<n>` is the number of the submission id.
  Every item is `revision` 1. A changed recipe is a new submission and a new item; revisions
  of one item are not built.
- `GET /v1/recipes`, `/v1/recipes/{id}`, `/v1/ingredients`, `/v1/ingredients/{id}` need no
  secret (proposal F43-READ). They never return the reviewer, the moderator's reason or the
  upload as sent when it was corrected.
- Published tags are the declared tags that are in the vocabulary, each marked
  `basis: "declared"`. Tags outside the vocabulary are not published. Nothing is derived or
  verified until slice 5; the vocabulary's class texts say what a declared tag means.
- Lists are ordered by publication time, filtered by `tag` (all given tags must be declared)
  and `language` (the code stated in the content), and paged with an opaque cursor that stays
  valid when items are withdrawn.
- The list index is in memory: id, kind, time, title, language and tags per item, rebuilt at
  start from the decision files. Reading one item reads its two files.
- A moderator withdraws an accepted submission with a reason; the withdrawal is its own
  immutable file. The item then answers `410` and leaves the lists; nothing is deleted. A
  withdrawal is final.

## Consequences
- No new dependency and no second copy of the data.
- Start-up reads every decision file; memory grows with the number of published items. Fine
  for thousands; tens of thousands or search need a new decision.
- Public endpoints have no rate limit of their own; page size is bounded and a list request
  reads no files. Limiting belongs to the reverse proxy.
- No CORS headers are sent, so a browser client on another origin cannot read the API yet;
  that is decided with the web client that needs it.
- Withdrawn content stays on disk. Erasing it for legal reasons is an operator action on the
  data volume, not an API call.
- The rule report of an item is the one from acceptance; it is not recomputed when the
  catalogue changes.
- If the customer decides against public reading, the four routes get a secret check; nothing
  else changes.
