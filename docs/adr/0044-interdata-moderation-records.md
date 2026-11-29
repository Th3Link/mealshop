# ADR 0044: Interdata moderation decisions are immutable files beside the buffer

Status: Accepted for F43 slice 3 (moderation); to be revisited when a second instance or
queries beyond the queue are needed
Date: 2026-11-29

## Context
F43 slice 3 lets a moderator accept (optionally with corrections), reject or return each
buffered submission. ADR 0040 stores submissions as immutable files and left the persistence
of decisions and published revisions to this slice. The customer decided that moderation is
not part of the app and gets no web app of its own (F43-MODERATION); it is a REST API first.
The service runs as one container with one data volume at the customer's host. No uploader or
moderator accounts exist; the customer prefers low running cost.

## Alternatives
- *PostgreSQL.* Queries, several writers and transactions, but an operated dependency, a
  driver crate and migrations for a queue that today is "all submissions without a decision".
- *An embedded database (`SQLite` or similar).* No operated dependency, but a new native
  crate and its licence and audit surface, for data that is written once and read by id.
- *Rewriting the submission record with a new status.* One file per submission, but it gives
  up the rule that an upload is never edited and makes a crash during the rewrite a data loss.
- *Moderator accounts with hashed tokens.* Names the reviewer reliably, but needs account
  management before a second moderator exists.

## Decision
- A decision is one JSON file `decisions/<submission id>.json`, written with create-new
  semantics and synced. It holds the verdict, the time, the stated reviewer, the reason, the
  corrected content if any, and the rule report of what was decided on. The submission record
  is not touched; its status is derived from the presence of a decision.
- One decision per submission, final. The create-new write is the arbiter: a repeated identical
  decision returns the stored one, a different one is refused. There is no undo; withdrawing
  accepted content belongs to publication (slice 4).
- A corrected version must pass the same validation as an upload of that kind. The rule report
  is computed on the corrected version and stored with the decision, because reports are
  otherwise recomputed from reference data that changes (ADR 0041). Its `versions` record the
  rule set, catalogue, conversion and vocabulary revisions.
- The queue is an in-memory set of undecided submissions ordered by receipt time, rebuilt at
  start from the two directories. Buffer capacity counts undecided submissions only.
- Moderation needs its own bearer secret (`INTERDATA_MODERATOR_SECRET`, at least 32 bytes,
  different from the upload secret, compared in constant time, never logged). Without it the
  moderation endpoints answer `503`. The secret identifies nobody: the `reviewer` in a decision
  is a stated name, stored for the record and not shown to uploaders.
- An uploader learns the outcome by reading the submission: status, decision time and reason.
  A returned submission is corrected by uploading a new one.
- Acceptance does not yet create a publicly readable record. The accepted decision is the
  immutable source from which slice 4 builds published revisions and their identifiers.

## Consequences
- No new dependency. Still one process per data directory; a second instance or a database
  needs a new decision. Slice 4 (reading by tag and language) must decide whether an in-memory
  index over accepted decisions is enough.
- Start-up reads every undecided record, bounded by the capacity (default 10,000).
- A record a crash left unreadable is skipped by the queue; it stays reachable by id and
  reports a storage error there.
- A crash between writing a decision and answering leaves the decision stored; the moderator's
  retry is answered as a replay.
- One shared moderator secret cannot tell moderators apart or be revoked per person.
- A wrong decision cannot be corrected through the API in this slice.
