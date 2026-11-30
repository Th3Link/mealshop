# ADR 0048: Interdata access is set by the operator: a general token, optional token-only reading and a read token

Status: Accepted for F43 (access settings)
Date: 2026-11-29

## Context
Interdata admits uploads by an upload secret (ADR 0040), moderation by a separate moderator
secret that must differ from it (ADR 0044), and lets anyone read the published data set
(ADR 0045, F43-READ). That fits one shared service. The customer asked on 2026-11-29 for
settings so that the service can also run "with access token only", and with "moderation and
upload open, or rather with one general token, so that one can run one's own recipe service"
(F43-ACCESS).

## Alternatives
- *Allow the moderator secret to equal the upload secret.* One token for both without a new
  setting, but the same configuration could then be a mistake on a shared service, and nothing
  would say which was meant.
- *A switch that removes the token from upload and moderation.* The literal "open". Anyone
  reaching the port could then publish and withdraw; a reverse proxy would have to be the only
  protection. Not built; the customer named the general token as the intended form.
- *A mode variable (`shared`, `personal`, `private`).* Readable, but each mode is only a
  combination of two independent questions.
- *Token-only reading without a read-only token.* Fewer settings, but every reading client
  would hold a token that can also upload or publish.
- *Keep the tag vocabulary behind the upload secret.* It was so until now. A client that
  shows published tags must show their rules from the vocabulary (F43-THRESHOLDS), and a
  reading client has no upload secret.

## Decision
- `INTERDATA_ACCESS_TOKEN` is an optional general token. It is accepted wherever the upload
  secret or the moderator secret is, and for reading. It may stand alone: the upload secret is
  then not needed, and moderation is on without a moderator secret.
- `INTERDATA_READ_ACCESS` is `public` (default, F43-READ unchanged) or `token`. With `token`
  the published lists and items need any configured token and answer
  `401 access_token_required` otherwise. `/health` and `/openapi.json` stay open.
- `GET /v1/tags` follows the same rule as the published data set: public by default. The
  vocabulary is part of the repository and holds nothing secret.
- `INTERDATA_READ_TOKEN` is an optional token that only reads the published data set and the
  vocabulary. It is refused at start while reading is public, where it would protect nothing.
- At least one of upload secret and access token must be set. Every secret needs 32 bytes and
  no two may be equal; one token for everything is the access token alone.
- All configured secrets a route accepts are compared in constant time, each of them on every
  request.
- Existing deployments keep working unchanged: both new settings are optional.

Amended 2026-11-30: `INTERDATA_MODERATION_VIEW=readers` lets everyone who may read the
published data set look at the moderation state (queue, counts, one upload with its report,
decision and model checks) read-only, for an operator who wants the review to be open to see.
The default `moderators` is unchanged. Decisions, withdrawals and model calls stay behind the
moderator secret or access token. The view shows what was uploaded before it is accepted and
the reviewer names moderators typed into their decisions; the operator accepts that by
choosing `readers`.

## Consequences
- A personal service has one token that can upload, publish and withdraw. It belongs to the
  operator, not into an app handed to others.
- One read token is shared by all reading clients; it identifies nobody and is changed for
  all of them at once.
- `GET /v1/tags` no longer answers `401 upload_secret_required` on a public service.
- The error codes `upload_secret_required` and `moderator_secret_required` keep their names
  although the access token also satisfies them; their messages name both.
- Registration (F43-RIGHTS) will replace the upload secret; these settings do not anticipate it.
