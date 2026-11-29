# ADR 0048: Interdata access is set by the operator: a general token and optional token-only reading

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
- *A separate read-only token.* The right tool for apps of a private service, but nobody asked
  for one yet and no client reads Interdata.

## Decision
- `INTERDATA_ACCESS_TOKEN` is an optional general token. It is accepted wherever the upload
  secret or the moderator secret is, and for reading. It may stand alone: the upload secret is
  then not needed, and moderation is on without a moderator secret.
- `INTERDATA_READ_ACCESS` is `public` (default, F43-READ unchanged) or `token`. With `token`
  the published lists and items need any configured token and answer
  `401 access_token_required` otherwise. `/health` and `/openapi.json` stay open.
- At least one of upload secret and access token must be set. Every secret needs 32 bytes and
  no two may be equal; one token for everything is the access token alone.
- All configured secrets a route accepts are compared in constant time, each of them on every
  request.
- Existing deployments keep working unchanged: both new settings are optional.

## Consequences
- A personal service has one token that can upload, publish and withdraw. It belongs to the
  operator, not into an app handed to others.
- With token-only reading and no read-only token, a reading client holds a token that can also
  upload. A read-only token is the follow-up when a client needs it.
- The error codes `upload_secret_required` and `moderator_secret_required` keep their names
  although the access token also satisfies them; their messages name both.
- Registration (F43-RIGHTS) will replace the upload secret; these settings do not anticipate it.
