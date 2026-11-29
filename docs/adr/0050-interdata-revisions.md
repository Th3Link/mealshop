# ADR 0050: A correction is an upload that names the item; acceptance numbers the revision

Status: Accepted for F43 (revisions of published items)
Date: 2026-11-29

## Context
Since slice 4 every accepted submission was its own published item, always revision 1
(ADR 0045). A corrected recipe was a second item beside the wrong one; a moderator could only
withdraw the old one, and every client holding its id lost it. The customer asked on
2026-11-29 for corrections of published recipes as a new revision under the same id.

Interdata records no contributor (F43-RIGHTS), keeps every record as an immutable file and has
no database (ADR 0040, ADR 0044). Decisions are final.

## Alternatives
- *Edit the published item in place through the moderation API.* No second upload, but it
  bypasses the buffer and the checks, and it would need a mutable record.
- *Let the moderator name the item at decision time only.* The uploader could not say what
  the upload is meant to correct, and the moderator would have to guess.
- *Number revisions by acceptance time.* Needs no stored number, but two acceptances within
  one second would be ordered by a random id, and a later acceptance could change the number
  of an earlier one.
- *A new id per revision with a "replaces" link.* Clients would have to follow chains.

## Decision
- A recipe or ingredient upload may carry `revises`: the public id of a published item of its
  kind. Its shape is validated on upload. It is part of the buffered content, so a moderator
  can add, change or remove it in the corrected version.
- When a moderator accepts content with `revises`, the submission becomes the next revision of
  that item instead of a new item. The item must be published under that id and of the same
  kind, otherwise the decision is refused with `409 revision_target_not_published` and nothing
  is stored. Rejecting or returning such an upload needs no target.
- The decision record stores the revision number (`revision`, 1 for a new item). Numbering,
  storing and adding to the published index happen under the store lock. Decisions stored
  before this ADR have no number and each started an item.
- The public id stays that of the submission that started the item. Lists and reads show the
  newest revision that is not withdrawn, with `revision`, `latest_revision`, the first
  `published_at` and the `revised_at` of the revision shown. `?revision=<n>` reads one
  revision. `revises` is left out of the published content.
- A withdrawal still names one submission and takes out that one revision (ADR 0045). Numbers
  never move. An item whose revisions are all withdrawn is gone and takes no further revision.
- Tags, checks and nutrition are those of each revision's own rule report.

## Consequences
- Anyone holding the upload secret can propose a revision of any item; the moderator is the
  only gate. There is no ownership because there is no contributor identity.
- A revision can change everything, including the title and language; the id says nothing
  about the content.
- Clients that pin a revision read it with `?revision=`; a pinned revision can still be
  withdrawn and then answers `410`.
- The published index keeps withdrawn revisions in memory to keep the numbers stable.
- There is still no undo of a decision or a withdrawal, and no diff between revisions.
