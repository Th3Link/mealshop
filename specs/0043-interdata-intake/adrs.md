# Decisions for Interdata intake

- [ADR 0002](../../docs/adr/0002-quantities-and-nutrition.md)
- [ADR 0004](../../docs/adr/0004-licensing-hosting-and-sharing.md)
- [ADR 0008](../../docs/adr/0008-curated-ingredient-sources.md)
- [ADR 0040](../../docs/adr/0040-interdata-intake-service.md) — second workspace crate, file buffer, upload secret
- [ADR 0041](../../docs/adr/0041-interdata-rule-checks.md) — rule checks computed on request, embedded reference data
- [ADR 0044](../../docs/adr/0044-interdata-moderation-records.md) — decisions as immutable files, moderator secret, no database
- [ADR 0045](../../docs/adr/0045-interdata-published-data-set.md) — published items are accepted decisions, public reading, withdrawal
- [ADR 0047](../../docs/adr/0047-interdata-derived-nutrition-tags.md) — nutrition tags derived from rules in the vocabulary, published with their rule
- [ADR 0055](../../docs/adr/0055-interdata-flagged-estimates.md) — flagged estimates: mass ranges, density classes, the pinch, group estimates for missing readings
- [ADR 0054](../../docs/adr/0054-interdata-viewer.md) — read-only viewer served at `/ui`
- [ADR 0052](../../docs/adr/0052-interdata-read-side-limits.md) — title search, read ceiling, CORS by listed origin
- [ADR 0051](../../docs/adr/0051-interdata-model-stages.md) — model stages as configured endpoints that only suggest
- [ADR 0050](../../docs/adr/0050-interdata-revisions.md) — corrections as uploads that name the item, stored revision numbers
- [ADR 0049](../../docs/adr/0049-interdata-composition-identity.md) — ingredient identity file, composition tags derived and published only when derived
- [ADR 0048](../../docs/adr/0048-interdata-access-settings.md) — general access token, optional token-only reading
- [ADR 0023](../../docs/adr/0023-reviewed-recipe-link-import.md)
- ADR 0039 (unweighed recipe quantities; arrives with F39, PR #88, not on main yet)

## Customer requirements (2026-11-28)
- Separate Rust HTTP service with a REST API for uploading recipes and ingredients.
- Uploads are buffered and checked before they are entered; checking is half-automatic with AI.
- Recipes hold no images, only any number of links into a CDN whose URL is not known yet.
- Recipes have tags (health-condition, diet/composition and nutrition tags).
- First home: `interdata.mealshop.luehr.dev`.

## Customer decisions (2026-11-28, second round)
- Condition tags without evidence, checked for plausibility (F43-CLAIMS).
- Open upload for registered users; registration separate and undecided; no authorship kept
  (F43-RIGHTS).
- Check escalation: rules, self-hosted micro model, frontier model with moderator approval
  (F43-AI).

## Customer decisions (2026-11-28, third round)
- A fixed operator-configured upload secret until registration exists (F43-ADMISSION).
- CC0 1.0 for recipes with a mandatory dedication field; ingredients keep their source licence
  (F43-LICENCE).
- Dockerfile and compose file now, so the customer can deploy (F43-DOCKER).

## Customer statements (2026-11-29)
- The service is deployed at `mealshoprecipes.luehr.dev`; an API description is needed to insert
  recipes and to continue the app.
- Whether there will be an admin interface is undecided; it must not be another web app.

## Customer decision F43-MODERATION (2026-11-29)
None of the options below as proposed: moderation is **not in the app**; a user interface, if
there is one, lives in the Nextcloud `ExApp` or the standalone web UI. Consequences recorded
here as proposals:
- Moderation is first a set of REST endpoints (queue, report, accept, reject, return) behind a
  moderator secret separate from the upload secret (slice 3). They are usable with any HTTP
  client, so the path to a published recipe does not wait for a UI.
- A moderator view is a later slice in the existing Vue web client, shared by both shells. It
  must not put the moderator secret into household data or sync it to other devices; how the
  web client holds that secret is decided with that slice.

Options that were offered:
- **A — command-line tool (recommended).** A `moderate` subcommand of the same binary that
  talks to the deployed service: list the queue, show a submission beside its findings, accept
  with corrections from an edited file, reject or return with a reason. Nothing to host, works
  from any terminal, scriptable, and the endpoints stay usable by any later client.
- **B — a moderator view in the Mealshop app.** No new tool for the customer, but it puts
  moderation of a shared data set into household clients and needs UI work in two clients.
- **C — review as pull requests.** The service exports checked submissions as files to a data
  repository; merging publishes. No tool at all, but ties the data set to GitHub and makes
  every submission public before review.

## Nutrition in the rule report (slice 5a, engineering)
Recorded as an amendment to ADR 0041: exact sums, one rounding, per-nutrient unknown, no
partial results.

## Customer decision F43-THRESHOLDS (2026-11-29)
Offered: A, EU Regulation 1924/2006 for three tags and no derived low carb; B, the same plus
the customer's own low-carb rule; C, own thresholds for all four. The customer first chose B,
"pragmatic", with great transparency in the documentation, the app's information, the Nextcloud
app and the standalone client, and then gave the rules for all four tags: a relative condition
and an amount per serving, both required (table in ADR 0047). The legal definitions were built
first and replaced by these rules before anything was released. Recorded in ADR 0047.

## Customer decision F43-READ (2026-11-29)
Offered: A, read without a secret; B, read with the upload secret; C, a separate read secret.
The customer chose **A**. Recorded in ADR 0045.

## Proposals (not accepted)
- **Reuse the existing shapes.** Raw uploads use the `imports::Candidate` shape; accepted recipes
  use the existing recipe/line/quantity shape plus `tags` and `image_links`. Household servers
  can then consume published recipes without a translation layer.
- **Submission is immutable; checks and review are separate records.** Mirrors the suggestion
  inbox and the import receipt: the original stays intact, findings never overwrite it.
- **AI proposes, rules decide, a person accepts.** Models may suggest matches, conversions and
  tags, in the customer's escalation order (rules, self-hosted micro model, moderator-approved
  frontier model). Exact-match, dimension and provenance rules are deterministic code. Publication always
  needs a reviewer; whether clean submissions may ever auto-publish is a later decision.
- **Tags are a closed vocabulary with classes.** Composition and nutrition tags are derived and
  reproducible; condition tags are declared, plausibility-checked and labelled unverified (F43-CLAIMS). Free text tags would make
  filtering unreliable and health wording uncontrolled.
- **Image links are an allowlisted-origin list.** HTTPS only, configured CDN origin, never
  fetched by the service. Avoids SSRF and hotlinking arbitrary hosts.
- **No contributor accounts in this service.** Uploads carry no stored identity (F43-RIGHTS).
  Moderators still authenticate, with operator-issued tokens stored hashed. Uploads present one
  operator-configured secret until registration exists (customer decision F43-ADMISSION).

## Decisions required before later slices (need an ADR in `docs/adr/`)
- Which micro model is self-hosted and where, which frontier provider, and what data each stage
  receives (order decided in F43-AI).
- A published container image, if the customer wants one; the deployment builds locally today.

## Customer decision F43-ACCESS (2026-11-29)
The customer asked for settings: "with access token only", and "moderation and upload open, or
rather with one general token, so that one can run one's own recipe service". Built as an
optional general access token and optional token-only reading (ADR 0048). A service without
any token for upload or moderation was not built.
Added as proposals: a token that only reads, and the tag vocabulary read like the published
data set.
