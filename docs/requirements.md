# Product requirements

Origin: customer vision, 2026-11-07. Mealshop is a working name.
The [feature index](../specs/README.md) maps F01–F32 one-to-one to acceptance contracts.

## Cross-cutting requirements
- N01: Rust/Axum/Tokio backend and Flutter client; standalone and free Nextcloud `ExApp` deployment.
- N02: Selectable Git/file, PostgreSQL, SQLite or MariaDB persistence, with portable versioned data.
- N03: Precise quantities, configurable presentation, reproducible nutrition and explicit unknowns.
- N04: Household isolation, dietary exclusions above recommendations, consented calendar/learning use.
- N05: AGPL-3.0-only complete software; paid official app, self-build allowed, free/paid hosted tiers.
- N06: Imported recipes share their source URL only, including via collections, MCP and federation.
- N07: Multi-day processes and reminders survive restart and explain delivery limitations.
- N08: Spec-driven development, ADRs and CI with Renovate, builds, docs/Pages, audit, SBOM, metrics and MSRV.

- N09: English is the coded/canonical base with stable language-independent IDs and separate translations. German/English i18n from the outset: UI, content names/search, exact locale-aware quantity input and number/date/plural formatting; preserve source language when translations are absent.
- N10: Vue 3 product web clients for Nextcloud and standalone hosting. The existing framework-free web surface is a pragmatic demo only; significant UX/UI work belongs in the product workflow.

## Scope and unresolved decisions
M0 delivered the bootstrap. F02 adds a read-only, versioned nutrition starter catalogue and
stateless demo accepted in PR #4. Its USDA snapshots are CC0; long-term provider coverage/refresh, identity/authentication,
calendar provider, database migration/sync details, payment provider, attestation feasibility,
notification transport, federation protocol and concrete paid tiers remain open. No customer
price, health guarantee or provider commitment is inferred from the vision.

## Traceability
N01 → F01/F18; N02 → F18; N03 → F02/F03/F04; N04 → F09/F10/F11;
N05 → F19; N06 → F05/F16/F17/F20; N07 → F12/F13/F14; N08 → F01.
Each feature plan must link its tests to its numbered acceptance criteria before Done.

N09 → F21 (all client features); N10 → F22/F18. F02 is Done following customer merge of PR #4.

F23 expands the kitchen reference catalogue from the customer ingredient list with exact BLS/USDA
source mappings; unresolved product profiles remain explicitly unknown.

F23 is accepted through PR #5. F04/F18 now starts local recipe authoring and immutable file
revisions with pinned nutrition inputs; authenticated ownership, scaling and other adapters
remain future work. See [recipe guide](guides/recipes.md).

F25 adds household ingredient groups/subtypes, exact declared nutrients with explicit inheritance,
and separate dietary/origin declarations; see its acceptance contract. N03 → F25, N04 → F25.

F26 refines native authoring, recipe-owned preparation parts, optional constituents and explicit
sorbitol intolerance declarations. N03/N04/N09/N10 → F26. Full catalogue grouping follows separately.

F27 organizes every bundled ingredient through a complete exact-ID mapping, after F26 verification.
Groups provide discovery and optional explicit household declarations, without shared source nutrition.

F28 reviews all shipped native views and improves draft protection, profile editing, discovery,
error recovery and review focus. N03/N04/N09/N10 → F28.

F06/F07/F08 deliver protected shopping provenance, optional household shop ordering and manual/native
barcode product capture. N03/N04/N09/N10 apply. F21/F22 close only the delivered Nextcloud scope
by explicit customer decision. F29/F30 retain the complete original cross-client acceptance contracts
unchanged; standalone/Flutter localization, versioned content translations and standalone shell remain open.
N09 → F21/F29; N10 → F22/F30/F18.

F12/F13 deliver native Nextcloud guided cooking and reviewed multi-day baking with durable UTC deadlines,
IANA/DST resolution and personal `AppAPI` reminders. N03/N04/N07/N09/N10 apply; accepted delivery is not
guaranteed device delivery. See [cooking guide](guides/cooking.md) and ADR 0016.

F31 records the customer-approved unified Nextcloud meal/preparation calendar, mealprep allocations, multipart authoring and typed ingredient-line extensions for future device consumption. N03/N07/N09/N10 apply; see specs/0031-unified-preparation. Implementation status is tracked there.

F32 refines household shopping discovery, item tiles, exact quantity entry and check-off/undo within
the native Nextcloud shell, following the supplied Bring interaction reference. N03/N04/N09/N10 apply.

F33 refines recipe reading/editing against the approved screens: compact always-open composition,
optional plus actions and explicit homemade outputs with measured base inputs. N03/N04/N07/N09/N10
apply. See [F33](../specs/0033-compact-recipe-preparation/specification.md) and ADR 0018.

### F34 — Source-backed nutrition ranges
The customer authorizes comparative estimates for missing composition, separate from original
source facts. Freeze selected reference observations and matching rationale, distinguish reported
supplements from estimated/group/declared ranges, aggregate exact bounds and show native warning
indicators with complete/partial totals and provenance. Do not infer constituents, allergy safety,
density, nutrient definitions or population confidence. The customer explicitly authorized private
household ingredient review in memory only, without household audit copies or record logging.
See [F34](../specs/0034-evidence-nutrition-ranges/specification.md) and ADR 0019.


## F05 Nextcloud delivery boundary
Recipes remain household-owned. Private collections preserve ordered recipe/revision references;
source owners manage named-account grants, addressed invitations to household owners and direct
grants to another household they own. Current recipient membership gates every shared read.
Imported recipes share only their retained original HTTPS source URL, including historical revisions
and collection entries. Revocation prevents later server access, without claiming to remove copies.
See [F05](../specs/0005-sharing-collections/specification.md) and
[the sharing guide](guides/sharing.md). Payments, public links, federation and other clients remain
outside this Nextcloud delivery.

## F11 Nextcloud delivery boundary
Explicit manual or verified completed-session history, household-reported ratings, owner-managed
local learning epochs and explained whole-pool suggestions reuse existing household authorization
and dietary/time/quantity checks. Reset removes learned state without silently replaying retained
ratings. Model changes have a versioned synthetic baseline comparison; real-world effectiveness
is not inferred from offline proxies. See [F11](../specs/0011-recommendation-feedback/specification.md).

F17 delivers disabled-by-default per-account MCP grants within current Nextcloud household roles,
source-only imported projections, canonical nonpersistent recipe previews and atomically audited,
idempotent confirmed creation. The supplied stdio bridge uses existing Nextcloud app passwords;
hosted OAuth and per-client delegated credentials are outside this authentication slice.
N03/N04/N06/N09/N10 apply. See [MCP guide](guides/mcp.md) and ADR 0022.

F16 delivers customer-operated public HTTPS recipe retrieval, bounded structured previews, explicit
native ingredient/quantity/source review and manual private fallback. DNS/peer/redirect/robots bounds
protect the fetch surface. Atomic first-revision import receipts retain original fields separately
from reviewed values and preserve source-only sharing through later edits, collections and MCP.
N03/N04/N06/N09/N10 apply; see [import guide](guides/recipe-import.md) and ADR 0023.

## F15 Nextcloud delivery boundary

F15 delivers exact household lots, reviewed reservations, explicit purchase/completed-cooking stock
bookings, durable idempotency/reversals and manual shop offers with current dietary checks. Plans and
shopping check-off never consume physical stock. No offer provider, scraping or automatic purchasing
is implied. N03/N04/N09/N10 apply; see [inventory guide](guides/inventory.md) and ADR 0024.

## F14 Nextcloud delivery boundary

F14 implements source-linked beer methods plus independently researched cider, white/red wine and
traditional mead processes, immutable recipes with exact liquid quantities, reviewed
independent batches/equipment reservations, recipe-specific pre-brew reminders and original manual/
instrument readings with append-only corrections on the shared durable scheduler. BIAB is all-grain;
strategy/layout/heat/sparging are distinct, including the requested named and DIY systems. No fake food
servings, unconfigured live connector, automatic equipment control or non-beer chemistry is implied.
Separate typed fermentation methods and phase orders satisfy the original AC 5 independent-validation
guard; no grain-processing assumptions are reused for these drinks. N03/N07/N09/N10 apply; see
[brewing guide](guides/brewing.md), research and ADR 0025. Acceptance evidence is tracked in F14.

## F35 Flutter delivery

The customer supplied a mobile target specification on 2026-11-13 and requested fewer, larger PRs,
with a smartphone-usable result from the first implementation delivery. F35 imports the unchanged
reference pack, audits the current server/web contracts and proposes five complete phone releases.
The customer merged the plan and P1–P3, then authorized P4. Android includes the connection/shopping,
person rules/private activity/content library and reviewed household week/physical-preparation boundaries.
P4 is in progress; P5, physical-phone
acceptance and the original F18/F29/F30 cross-client criteria remain open; see F35 verification.
N01/N03/N04/N06–N10 apply. See [F35](../specs/0035-flutter-mobile-client/specification.md) and
[the plan](../specs/0035-flutter-mobile-client/plan.md).

F36 adds customer-requested stable-tag GHCR images and an OCI Helm chart for Flux-managed Nextcloud
installations. N01/N08 apply. Versioned artifacts and existing-secret/persistent single-writer deployment
extend F18 AC3 without closing its remaining adapters or implying acceptance on a customer's cluster.
See [F36](../specs/0036-release-images-helm/specification.md).

F37 adds the customer's app-only Android mode with persistent local records and encrypted portable
backup/validated restore. It replaces the requested demo, reuses domain rules, separates local and
remote datasets and does not introduce automatic cloud sync or local-to-server uploads. N01/N03/N04/
N06–N10 apply; see [F37](../specs/0037-app-only-backups/specification.md).

F38 refreshes reviewed Dart/native Rust licence identities before self-hosted Renovate commits
Cargo/Pub updates. New or changed licence material retains explicit review and existing CI gates.
N05/N08 apply; see [F38](../specs/0038-renovate-licence-inventories/specification.md).

F39 starts the customer's requested guided Nextcloud recipe entry (2026-11-27): one add-recipe
entry for pasted/dictated text, pictures, links and the empty form; household-declared unit weights
instead of evidence forms; recipe ratings from completed cooks; a readable nutrition overview.
Customer decisions of 2026-11-28: assistants and a customer-operated Instagram companion hand
recipes in through a reviewed suggestion inbox; general unit-weight estimates are allowed when
clearly marked; speech and pictures are transcribed through Nextcloud Task Processing where the instance offers it (ADR 0042), while model-based structuring is not delivered. N03/N04/N06/N09/N10 apply; see
[F39](../specs/0039-guided-recipe-capture/specification.md) and ADR 0038. Quantities may be saved
without a known mass; nutrition then reports itself incomplete instead of guessing (ADR 0039). The
customer prefers small, low-cost AI models, with larger ones only where needed (2026-11-28).

F40 reworks the Nextcloud meal plan at the customer's request (2026-11-28): one typed or spoken
sentence plans, removes, suggests or shows a meal and always stops at F10's reviewed apply; the
sentence is read deterministically without a model. N03/N04/N09/N10 apply; see
[F40](../specs/0040-guided-meal-plan/specification.md).

## F41/F42 Flutter guided start and capture

F41 records the customer's request of 2026-11-28 for an on-device app without visible households,
a skippable start assistant for people, goals and dislikes, a ranked dish calibration as the
starting point for suggestions, and recorded consent for public recipe sharing. F42 records the
guided Add-recipe assistant with on-device text recognition, handwriting and dictation using
embeddable open models. Numbers F39/F40 are used by parallel Nextcloud work. F41 delivers the
invisible household, the start assistant, an optional protected goal with exact weights (ADR 0043),
the sharing question, a privacy summary and the calibration step that records rated starter
dishes from the recipe server as a declared statement per person and hands liked ones in as
recipe suggestions for review (ADR 0048); meal suggestions give recipes with the same ingredient-derived composition tags a bounded plus (ADR 0053). F42 delivers on-device dictation for free-text
answers and recipe steps (ADR 0046: whisper.cpp, a model fetched after consent) and the
Add-recipe assistant for typed, pasted or dictated text with the F39 reading rules as a twin
held equal by shared test vectors, also applied to printed text recognised from a photo;
a suggestion list in the app, handwriting and the single shared reader are
specified, not delivered. N01/N03/N04/N05/N06/N09 apply; see
[F41](../specs/0041-flutter-guided-onboarding/specification.md) and
[F42](../specs/0042-flutter-guided-capture/specification.md).


F43 records the customer's request (2026-11-28) for a separate Rust REST service at
`interdata.mealshop.luehr.dev` that buffers uploaded recipes and ingredients and publishes them
only after half-automatic, AI-assisted checking; recipes carry tags and CDN image links instead
of images. Customer decisions of the same day: condition tags need no evidence and are
plausibility-checked and labelled unverified; uploads are open to registered users without stored
authorship, registration itself being separate and undecided; checks escalate from rules to a
self-hosted micro model to a moderator-approved frontier model; a fixed operator-configured
upload secret admits uploads until registration exists. Slice 1 delivers intake and buffering
([guide](guides/interdata.md), ADR 0040) and runs at the customer's `mealshoprecipes.luehr.dev`;
slice 2 adds a rule report per submission and a closed tag vocabulary (ADR 0041); slice 3 adds
moderation as a REST API behind a separate moderator secret (ADR 0044; customer decision of
2026-11-29: not in the app, a view at most in the existing web client); slice 4 publishes
accepted submissions for reading by tag and language and lets a moderator withdraw them
(ADR 0045; reading needs no secret, customer decision of 2026-11-29). Slice 5a calculates exact nutrition per recipe and
serving in the rule report when every line is resolved. Slice 5b derives the four nutrition
tags from that by rules stated in the tag vocabulary (ADR 0047; customer decision
F43-THRESHOLDS of 2026-11-29: Mealshop's own classification for main meals, a relative
condition and an amount per serving, with the legal definitions shown for comparison and full
transparency in documentation and clients). The operator chooses the access: separate upload
and moderator secrets or one general token, and public or token-only reading (ADR 0048,
F43-ACCESS). Slice 5c derives the composition tags from a curated identity of each catalogue
ingredient (ADR 0049) and publishes them only when derived. A correction of a published item
is an upload that names it and becomes its next revision when accepted (ADR 0050). The model stages exist as optional, operator-configured endpoints that only suggest
(ADR 0051): a self-hosted micro model by itself, a frontier model per moderator approval;
they were tested against a stand-in endpoint. Published titles can be searched, reading has
a ceiling per minute and web origins are admitted by configuration (ADR 0052). Contradiction rules for condition tags are not
implemented. Recipes are published under CC0 1.0 with a mandatory dedication on upload;
ingredients keep their source licence. A container image definition and compose file exist;
deployment is the customer's. N03/N05/N06/N09 apply; see
[F43](../specs/0043-interdata-intake/specification.md).

F44 records the customer's request (2026-11-30) to integrate the Nextcloud app with the recipe
service: recipe upload and a moderation interface, with one token for uploading and one for
moderating, against the public service at `mealshoprecipes.luehr.dev`. Slice 1 delivers a
"Recipe server" page: the household owner stores the tokens on the Mealshop server, members who
may edit upload one of the household's own recipes after a preview and an explicit CC0
dedication, the household follows the state of its uploads, and the owner accepts, returns,
rejects and withdraws (ADR 0053). Proposals, not customer decisions: tokens per household,
moderation by the owner only, the service address as an operator setting, no tags on upload.
Slice 2 adds "Choose from the recipe server" to Add recipe: search the published recipes, look at one and review a copy before it is saved. Corrected acceptance and revisions are open. The
household MCP endpoint (F17) creates recipes in the household; no assistant tool uploads to
the recipe service. The customer decided on 2026-11-30 (F44-MCP = A) that this stays so: sharing
is done by a person. N03/N06/N09 apply; see
[F44](../specs/0044-nextcloud-recipe-server/specification.md).
