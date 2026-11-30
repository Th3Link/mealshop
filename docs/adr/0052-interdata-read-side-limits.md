# ADR 0052: Interdata read side: title search in memory, one read ceiling, CORS by listed origin

Status: Accepted for F43 (read-side gaps)
Date: 2026-11-29

## Context
The published data set could only be listed by tag and language, had no limit on reading
although criterion 13 asks for rate limits that work without accounts, and sent no
cross-origin headers, so the planned Vue web clients (F22) could not call it from a browser.
The customer asked on 2026-11-29 to close these gaps. The service has no database, no
accounts and sits behind the operator's reverse proxy.

## Alternatives
- *A search index or database.* Ranking, stemming and ingredient search, but a new store for a
  data set that fits in memory.
- *A read limit per client address.* Fair, but the service sees only the proxy unless it
  trusts a forwarded-address header, which a client can forge when the proxy is not set up
  for it.
- *`Access-Control-Allow-Origin: *` always.* The read API is public anyway, but the same
  header would then also cover moderation without the operator having chosen that.
- *A CORS crate.* The rules needed here are a few lines.

## Decision
- `q` on the two list endpoints keeps items whose title contains every given word, compared
  in lower case, on the title of the newest revision. It filters the in-memory index; nothing
  is ranked.
- `INTERDATA_READS_PER_MINUTE` (default 6000, 0 for off) is one ceiling for all reads of
  published items and the vocabulary. Above it the answer is `429 too_many_reads` with
  `Retry-After`. Uploading, moderating, `/health` and `/openapi.json` do not count.
- `INTERDATA_CORS_ORIGINS` is unset (no cross-origin headers, as before), `*`, or a list of
  origins checked at start. It covers the whole API and answers preflights for `GET` and
  `POST` with the three headers the API uses. No credentials mode: tokens are only ever sent
  in `Authorization`.

Amended 2026-11-30: `ingredient=<words>` on `/v1/recipes` filters the same way on the
ingredient lines of the newest revision (written text, plus catalogue name and id of a matched
line), for the viewer of ADR 0054.

## Consequences
- One busy reader can exhaust the ceiling for everyone; per-client limiting stays the reverse
  proxy's job and the guide says so.
- A listed origin can call moderation from a browser, with a token its user typed in. That is
  what a moderator view in the web client will need.
- Search finds neither ingredients nor steps nor words with different endings.
