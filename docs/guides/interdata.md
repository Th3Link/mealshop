# Interdata service

Interdata is a separate service that receives recipes and ingredients for a shared data set
([F43](../../specs/0043-interdata-intake/specification.md)). **Intake, the rule checks, moderation and the published data set exist today:**
uploads are validated for shape and size and buffered unchanged, a rule report can be read for
each, a moderator decides each one, and accepted ones are readable by anyone. Nutrition is
calculated for fully resolved recipes and nutrition tags are derived from it; no model is
involved.
Accepted recipes will be published under CC0 1.0.

## Use it from the Nextcloud app
The Nextcloud app has a **Recipe server** page per household
([F44](../../specs/0044-nextcloud-recipe-server/specification.md)):
- The household owner stores the upload token and the moderator token under *Connection*. They
  are kept on the Mealshop server in the household's `interdata.json` (mode 0600), are part of
  its backups and are never shown again. For a service with one general token, store it in
  both fields.
- A member who may edit opens a recipe, chooses *Share on recipe server*, sees exactly what is
  sent, confirms the CC0 dedication and uploads. Imported recipes and recipes from a photo
  cannot be shared. *Our uploads* shows the state, the moderator's reason and the open points
  of the rule report.
- The owner reviews under *Moderation*: accept (publishes), return or reject (with a reason),
  withdraw a published item, and ask a configured model for suggestions.
- The Mealshop server calls the service named in `MEALSHOP_INTERDATA_URL` (an HTTPS origin;
  default `https://mealshoprecipes.luehr.dev`). The browser never calls the service, so no
  CORS origin is needed for this.

- *Add recipe → Choose from the recipe server* searches the published recipes (words in the
  title, language). A recipe you open becomes the starting point of the usual review; nothing
  is saved before you confirm it there, and ingredients are identified only where the
  service's own check matched them.

Not in the app yet: accepting with a corrected version, corrections of published items,
ingredient uploads, tags, and showing the derived tags of published recipes.

## Run locally
```sh
INTERDATA_UPLOAD_SECRET="$(head -c 32 /dev/urandom | base64)" \
  cargo run --package mealshop-interdata
```

| Variable | Default | Meaning |
|---|---|---|
| `INTERDATA_UPLOAD_SECRET` | required unless `INTERDATA_ACCESS_TOKEN` is set | Shared upload secret, at least 32 bytes. |
| `INTERDATA_MODERATOR_SECRET` | unset | Moderator secret, at least 32 bytes, different from the other secrets. Without it and without an access token moderation answers `503`. |
| `INTERDATA_ACCESS_TOKEN` | unset | One general token, at least 32 bytes, accepted for uploading, moderating and reading. See Access. |
| `INTERDATA_READ_ACCESS` | `public` | `public`: anyone reads the published data set and the tag vocabulary. `token`: reading needs one of the configured tokens. |
| `INTERDATA_READ_TOKEN` | unset | Token that only reads, at least 32 bytes. Allowed only with `INTERDATA_READ_ACCESS=token`. |
| `INTERDATA_MICRO_MODEL`, `_URL`, `_API`, `_KEY` | unset | Self-hosted model for the automatic check stage. See Model checks. |
| `INTERDATA_FRONTIER_MODEL`, `_URL`, `_API`, `_KEY` | unset | Model that runs only on a moderator's request. See Model checks. |
| `INTERDATA_LISTEN_ADDR` | `127.0.0.1:3100` | Listen address. Terminate TLS in front of it. |
| `INTERDATA_DATA_DIR` | `var/interdata` | Submission buffer directory. |
| `INTERDATA_CDN_ORIGIN` | unset | HTTPS origin image links must use. Unset: image links are rejected. |
| `INTERDATA_CAPACITY` | `10000` | Buffered submissions after which uploads are refused. |
| `INTERDATA_UPLOADS_PER_MINUTE` | `60` | New submissions per minute across all uploaders. |
| `INTERDATA_READS_PER_MINUTE` | `6000` | Reads of published items and the vocabulary per minute across all readers; `0` switches the ceiling off. |
| `INTERDATA_CORS_ORIGINS` | unset | Web origins whose pages may call the API from a browser: `*`, or a comma-separated list such as `https://app.example,http://localhost:5173`. Unset: no cross-origin headers. |

## Run in a container
```sh
docker compose -f deploy/interdata/compose.yaml --env-file /path/to/private.env up -d --build
```
The private environment file sets `INTERDATA_UPLOAD_SECRET` or `INTERDATA_ACCESS_TOKEN` and
optionally `INTERDATA_MODERATOR_SECRET`, `INTERDATA_READ_ACCESS`,
`INTERDATA_CDN_ORIGIN`, `INTERDATA_CAPACITY`, `INTERDATA_UPLOADS_PER_MINUTE`,
`INTERDATA_BIND_ADDR` (default `127.0.0.1`) and `INTERDATA_PORT` (default `3100`). The
container speaks plain HTTP on that port: put a TLS-terminating reverse proxy for the public
host in front of it and do not publish the port directly. Submissions and decisions live in the
`submissions` volume; back it up. The image runs as an unprivileged user on a read-only root
file system. Without compose: `docker build -f interdata/Dockerfile .` from the repository root.

The upload secret admits uploads and identifies nobody; who uploaded what is not recorded. One process
owns the data directory.

## Access
Two settings decide who may do what (customer decision F43-ACCESS):

| Set-up | Settings | Upload | Moderation | Reading published items |
|---|---|---|---|---|
| Shared service (default) | `INTERDATA_UPLOAD_SECRET`, `INTERDATA_MODERATOR_SECRET` | upload secret | moderator secret | anyone |
| Your own service, one token | `INTERDATA_ACCESS_TOKEN` | access token | access token | anyone |
| Token only | either of the above plus `INTERDATA_READ_ACCESS=token`, optionally `INTERDATA_READ_TOKEN` | as above | as above | any configured token |

- The access token is accepted wherever the upload secret or the moderator secret is. It can
  stand alone or next to them. Whoever holds it can publish and withdraw, so keep it to the
  operator; it is not meant for an app that many people install.
- With `INTERDATA_READ_ACCESS=token` the lists and items under `/v1/recipes` and
  `/v1/ingredients` and the vocabulary at `/v1/tags` answer `401 access_token_required`
  without a token. Every configured token is accepted for reading. `/health` and
  `/openapi.json` stay open; they show no content.
- `INTERDATA_READ_TOKEN` is the token to give to an app that only reads: it cannot upload,
  see submissions or moderate. The service refuses to start with a read token while reading
  is public, because it would protect nothing.
- The service refuses to start when neither an upload secret nor an access token is set, when
  a secret is shorter than 32 bytes or when two of them are equal.
- There is no setting that lets anyone upload or moderate without a token.

## API
Reading the published data set (`/v1/recipes`, `/v1/ingredients`) needs no secret unless the
operator set `INTERDATA_READ_ACCESS=token`. All other
`/v1` requests need `Authorization: Bearer <secret>`: the upload secret, or the moderator
secret under `/v1/moderation`, or the access token for both (see Access). The tag vocabulary is read like
the published data set. Uploads also need
`Content-Type: application/json` and an `Idempotency-Key` of 16–128 letters, digits, hyphens or
underscores (a UUID fits). Bodies are limited to 256 KiB. Unknown fields are rejected.

The machine-readable description is [`interdata/openapi.json`](../../interdata/openapi.json)
(`OpenAPI` 3.1). A running service serves the same file at `GET /openapi.json` without a secret;
load it into an API client or a code generator. A test uploads every example in it.

| Request | Result |
|---|---|
| `GET /health` | `200`, no secret needed. |
| `GET /openapi.json` | The API description, no secret needed. |
| `POST /v1/submissions/recipes` | `201` with `id`, `kind`, `status: "received"`, `received_at`. |
| `POST /v1/submissions/ingredients` | Same for an ingredient. |
| `GET /v1/submissions/{id}` | The same fields plus the uploaded `content`; once decided also `decided_at` and `reason`. |
| `GET /v1/submissions/{id}/checks` | The rule report, see below. |
| `GET /v1/tags` | The tag vocabulary: ids, class, English name, translations; no secret needed by default. |
| `GET /ui` | A page to look at the published recipes, see Viewer. |
| `GET /v1/moderation/queue` | Undecided submissions, see Moderation. |
| `GET /v1/moderation/stats` | Counts of written lines the rules leave open, see Moderation. |
| `GET /v1/moderation/submissions/{id}` | Upload, current rule report and decision. |
| `POST /v1/moderation/submissions/{id}/decision` | Accept, reject or return. |
| `POST /v1/moderation/submissions/{id}/withdrawal` | Take an accepted submission out again. |
| `POST /v1/moderation/submissions/{id}/model-checks` | Ask a model about the lines the rules left open. |
| `GET /v1/recipes`, `GET /v1/ingredients` | Published items; no secret needed by default. |
| `GET /v1/recipes/{id}`, `GET /v1/ingredients/{id}` | One published item; no secret needed by default. |

Repeating an upload with the same key and body returns `200` and the first submission; the same
key with a different body returns `409`. Errors are `{"error": {"code", "message"}}` with a
stable `code`: `401 upload_secret_required`, `400 idempotency_key_required`, `415 json_required`,
`422` for content (`license_required`, `invalid_json`, `invalid_recipe`, `invalid_ingredients`, `invalid_amount`,
`invalid_steps`, `invalid_tags`, `invalid_source_url`, `invalid_image_links`,
`image_links_unavailable`, `invalid_ingredient`, `invalid_source`, `nutrients_need_source`,
`invalid_nutrients`), `429 too_many_uploads`, `507 buffer_full`.

### Recipe
```json
{
  "license": "CC0-1.0",
  "title": "Linsensuppe",
  "language": "de",
  "author": "optional",
  "source_url": "https://example.org/original-recipe",
  "servings": 4,
  "ingredients": [
    {"text": "250 g rote Linsen", "ingredient_id": "red-lentils", "amount": "250", "unit": "g"},
    {"text": "1 Prise Salz"}
  ],
  "steps": [{"text": "Alles 20 Minuten kochen.", "section": "optional"}],
  "tags": ["vegan", "fatty-liver"],
  "image_links": [{"url": "https://cdn.example/r/1.jpg", "alt": "Suppe im Teller"}]
}
```
`license`, `title` and 1–100 `ingredients` are required. `"license": "CC0-1.0"` is your
confirmation that you may dedicate the recipe to the public domain; for someone else's recipe,
write it in your own words and give its `source_url`. Each line needs its original `text` or an
`ingredient_id`. `amount` is an exact decimal **string** with at most six fractional digits;
JSON numbers, ranges and fractions are rejected, so keep those in `text`. `unit` is kept as
written; nothing is converted. Optional texts: `yield_text`, `prep_time`, `cook_time`,
`total_time`. Tags are lowercase ids; intake accepts any, the rule report flags ids outside
`GET /v1/tags`. A health-related tag is an unverified hint, not a medical statement.

### Ingredient
```json
{
  "name": "Red lentils",
  "language": "en",
  "aliases": ["Rote Linsen"],
  "form": "dried",
  "category": "legumes",
  "source": {
    "name": "…", "url": "https://…", "record_id": "…",
    "version": "…", "retrieved_on": "2026-11-28", "license": "…"
  },
  "nutrients_per_100g": {"protein": {"amount": "23.9", "unit": "g"}},
  "declared_allergens": [],
  "tags": ["vegan"],
  "note": "optional"
}
```
Only `name` is required. Nutrient readings need the `source` record they come from; without a
source the ingredient is accepted as an identity with unknown nutrition. An ingredient keeps
the licence of its source record; it is not relabelled as CC0.

## Rule report
`GET /v1/submissions/{id}/checks` is the first check stage: deterministic rules, computed on
request, never changing the submission. `settled` is `true` when no finding is `open`. Open
findings wait for a moderator; the model stages do not exist yet.

For a recipe, `lines` holds one entry per ingredient line:
- `ingredient.status` is `matched` for a known `ingredient_id` or when exactly one catalogue
  ingredient has that name or alias (any language, case ignored; the whole name or the part
  before a comma or parenthesis). Several hits are `ambiguous` with `candidates`. Everything
  else is `unmatched`; a similar food is never substituted.
- A line without `amount` and `unit` is read from `text` if it looks like
  `<decimal> [unit] <name>`: `250 g Olivenöl`, `1,5 kg Mehl`, `2 EL Olivenöl`. Fractions and
  ranges are not read.
- Known units are `g kg ml l tsp tbsp pinch piece` and common English and German spellings
  (`EL`, `TL`, `Prise`, `Stück`). `normalized` turns kg into g and l into ml exactly.
- `mass_basis` says what a line's mass rests on (ADR 0055). `grams` is the exact mass: stated
  (`weighed`) or a spoon or piece converted with the sourced portion in `grams_evidence`
  (`source_portion`). Where there is no sourced portion the mass can be a `rough_estimate`, given
  as `grams_range` (`min`, `max`) with `grams` `null`: a **pinch** is 0.1 to 0.5 g (a rule of
  thumb the customer set, not a measurement); a **spoon** (the metric 5 or 15 ml) or **millilitres**
  of an ingredient in a density class (liquid oils, water and milk, flour of wheat, spelt, rye and
  barley, white sugar, table salt, butter and margarine, cocoa) is the volume times the range of
  grams per millilitre of named USDA SR Legacy foods (`data/density-classes.json`, with every
  portion retained). Any other ingredient stays `unknown`, and `grams` is then `null` too.

Finding kinds: `ingredient_unmatched`, `ingredient_ambiguous`, `unknown_ingredient_id`,
`unknown_unit`, `zero_amount`, `amount_implausible` (more than 2000 g of one ingredient per
serving even at its lowest mass), `mass_estimated` (a line's mass is a rough estimate, with
its evidence), `nutrition_incomplete` (which lines lack an ingredient, a mass or a nutrition
profile), `servings_missing`, `steps_missing`, `unknown_tag`, `declared_tag_unconfirmed`
(a composition or nutrition tag that could not be derived), `tag_confirmed` and
`tag_contradicted` (a declared composition or nutrition tag against what was derived) and
`condition_tag_unverified`. For an
ingredient upload: `already_in_catalogue`, `identity_only`, `unknown_nutrient`.

### Nutrition
For a recipe the report has a `nutrition` block. It is `complete` only when every line has a
matched ingredient, a mass and a catalogue profile; otherwise it is `incomplete`, names the
lines and what each lacks, and holds no values. A line whose mass is a rough estimate counts
as resolved (see Estimates below); an ingredient reading that is missing is never estimated yet.

A complete block lists per nutrient its `unit`, the `total` of the recipe and the value
`per_serving` (`null` without servings). A nutrient for which one of the ingredients has no
reading is listed under `unknown` with those ingredients; it is never a partial sum or zero.
Values are line mass times the catalogue reading per 100 g edible portion, summed exactly and
rounded once to two decimal places, half up. They describe the ingredients as entered:
reference compositions, not measurements of the products used, without cooking losses or
yield. `carbohydrate` (includes fibre) and `available_carbohydrate` (excludes fibre) are
different nutrients and are never merged.

#### Estimates
When a line has only a rough mass, the sums are **ranges**: the nutrient has `estimated: true`,
`total` and `per_serving` are `null`, and `total_range` and `per_serving_range` give the lowest
and highest value (rounded outward). `estimated_lines` names the lines. Exact masses give the
single values above, unchanged. A reported reading always wins over a guess, and a range is never
replaced by its midpoint.

### Nutrition tags
With rough masses a condition is judged on the **whole range**: it is met only when every value in the range meets it, not met only when none does, and otherwise `unknown` (with `reason` and the `range` it was judged on). Nothing is decided on a midpoint.

The four nutrition tags are **Mealshop's own classification of recipes as main meals**. They
are not legal definitions and not nutrition claims. Each tag needs two conditions at once: a
relative one and an absolute amount per serving.

| Tag | Relative condition | And per serving | Legal definition for comparison (Regulation (EC) No 1924/2006) |
|---|---|---|---|
| `high-protein` | at least 20 % of the energy from protein | at least 20 g protein | at least 20 % of the energy from protein |
| `high-fibre` | at least 3 g fibre per 100 kcal | at least 6 g fibre | at least 6 g per 100 g or at least 3 g per 100 kcal |
| `low-carb` | at most 20 % of the energy from available carbohydrate | at most 30 g | none; "low carb" is not an authorised claim |
| `low-fat` | at most 20 % of the energy from fat | at most 15 g fat | at most 3 g per 100 g (solids) or 1.5 g per 100 ml (liquids) |

Why this basis: the energy share compares macronutrients independently of water content and
portion size, grams per 100 kcal does the same for fibre, and the amount per serving adds what
a meal really delivers. The amounts per serving are proposed rules for main meals.

`derived_tags` in the rule report holds the outcome per tag and per condition: `met`,
`not_met` or `unknown`, with the calculated `value`, the `threshold` and the `unit`. A tag is
`not_met` as soon as one condition fails and `met` when both hold. It is `unknown` when the
nutrition is incomplete, an ingredient lacks the reading a condition needs, or the recipe
states no servings; unknown never means "not met".

Energy shares use 4 kcal per gram of protein and of carbohydrate and 9 kcal per gram of fat
(Regulation (EU) No 1169/2011, Annex XIV). "Carbohydrate" is available carbohydrate, without
fibre. A value exactly on a threshold counts.

What these tags are not:
- Not legal definitions. For commercial nutrition claims Regulation (EC) No 1924/2006
  governs. `low-fat` in particular differs from the legal "low fat": a recipe can carry the
  tag without meeting the legal definition.
- Not measurements. They are calculated from reference compositions of the ingredients as
  entered, not from the products used or the prepared dish; cooking losses, absorbed fat and
  yield are ignored.
- Not independent of the contributor: the amount per serving follows the stated servings.
- Not dietary or medical advice.

`GET /v1/tags` carries all of this per tag (`rule.statement`, `rule.limits`,
`rule.legal_definition`, `rule.conditions`, with German translations) and in general
(`derivation`). **A client that shows a derived tag must show that text with it.**

A nutrition tag is never taken from a contributor. A declared one only produces a finding:
`tag_confirmed`, `tag_contradicted` or `declared_tag_unconfirmed`.

### Composition tags
`vegan`, `vegetarian`, `fish`, `beef`, `lactose-free` and `gluten-free` are derived from what
the matched ingredients are. They are **Mealshop's own classification by ingredient identity**,
not a declaration of the products used and never a clearance for an allergy, an intolerance or
coeliac disease.

[`data/composition.json`](../../data/composition.json) classifies each catalogue ingredient by
the identity of its source record: `origin` (plant, fungus, other non-animal, milk, egg,
poultry, beef, fish), `gluten_cereal`, `lactose` and `slaughter_products`. Of 313 ingredients
280 are classified; 33 compound, fortified or unspecified products are listed as unclassified
with the reason. `python3 scripts/verify_composition.py` checks that every catalogue
ingredient is in one of the two lists and that no entry contradicts `data/allergens.json`.

| Tag | Derived when |
|---|---|
| `vegan` | every line is a plant, a fungus or another non-animal substance |
| `vegetarian` | every line is non-animal, milk or egg, and none may contain products of slaughter |
| `fish`, `beef` | at least one line is fish, or meat of cattle (the catalogue has neither yet) |
| `lactose-free` | no line is a milk product, except one its record names as lactose-free |
| `gluten-free` | no line is, or is made of, wheat, rye, barley, oats, spelt or kamut |

A tag is `met` or `not_met` only on what is known. A line that is not matched, or whose
ingredient is unclassified, keeps every tag `unknown` unless another line already decides it
(one wheat flour makes a recipe not gluten-free whatever the rest is). Unknown never means
"not met". Deliberately unknown: cheese, quark, skyr and whey for `vegetarian` (rennet may
come from calves), and butter, cheese and protein powders for `lactose-free`.

`derived_tags` in the rule report names, per tag, the `lines` that decide the outcome or keep
it open, with the reason. `GET /v1/tags` carries the rule text, its limits and, for
`gluten-free`, the legal statement of Regulation (EU) No 828/2014 for comparison (20 mg/kg in
the food as sold, which no ingredient list can show), in English and German, plus a general
`composition` text. **A client that shows a derived tag must show that text with it.**

Not covered: additives, flavourings, processing aids such as fining agents, traces,
cross-contact and the product actually used. A composition tag is never taken from a
contributor; a declared one only produces a finding, like a nutrition tag.

## Moderation
Set `INTERDATA_MODERATOR_SECRET` and send it as the bearer token. It must differ from the upload
secret; keep it out of clients that upload. On a service of your own the access token does the
same (see Access).

```sh
curl -H "Authorization: Bearer $MODERATOR" https://<host>/v1/moderation/queue
curl -H "Authorization: Bearer $MODERATOR" https://<host>/v1/moderation/submissions/<id>
curl -H "Authorization: Bearer $MODERATOR" -H "Content-Type: application/json" \
  -d '{"decision": "return", "reviewer": "Your name", "reason": "Please add amounts."}' \
  https://<host>/v1/moderation/submissions/<id>/decision
```

- The queue lists undecided submissions oldest first with `title`, `settled` and
  `open_findings`; `pending` counts all of them. Filter with `kind=recipe|ingredient`; page with
  `limit` (1–100, default 50) and `after=<next>`. A recipe row also has `lines` (written
  ingredient lines) and `open_lines` (lines without a matched ingredient or a readable amount).
- `GET /v1/moderation/stats` counts these over all recipe uploads, decided or not: `recipes`,
  `recipes_with_open_lines`, `lines`, `open_lines`, `unmatched_lines`, `lines_without_amount`.
  Numbers only. Recipes whose lines arrive structured from the device add nothing to them. The
  open lines are what a model stage could still help with: if they stay rare, no model is needed.
- A decision is `accept`, `reject` or `return` with a `reviewer` name. `reject` and `return`
  need a `reason`; the uploader reads it on the submission. `accept` may carry `content`: the
  corrected recipe or ingredient in the upload shape, validated like an upload. The upload
  itself is never changed.
- The decision stores the rule report of what was decided on, including open findings: the
  moderator may accept despite them.
- **A decision is final.** Sending the same one again returns it (`200`); a different one is
  refused with `409 already_decided`.
- `reviewer` is a stated name, not a login. Everyone with the moderator secret can decide.
- Decided submissions no longer count against `INTERDATA_CAPACITY`.

**Accepting publishes.** The answer names the public id in `published`.

To take a published item out again:
```sh
curl -H "Authorization: Bearer $MODERATOR" -H "Content-Type: application/json" \
  -d '{"reviewer": "Your name", "reason": "Rights complaint"}' \
  https://<host>/v1/moderation/submissions/<id>/withdrawal
```
A withdrawal is final. The item answers `410 withdrawn` and leaves the lists; its files stay
in the data volume until the operator removes them.

## Model checks
The rules settle what they can and never guess. Two optional model stages help a moderator
with the rest (F43-AI). Both are **off until the operator names a model**, and both only
**suggest**: they change no submission, match no ingredient and publish nothing.

| Stage | Runs | Meant for |
|---|---|---|
| `micro` | by itself after a recipe upload, for lines the rules left open; also on request | a small model you host yourself |
| `frontier` | only when a moderator asks for it for one submission | a large, paid model |

A line is open when it has text and either no matched ingredient or no amount the rules could
read (a fraction, a range, an inflected name). The model gets the line's text and up to twelve
candidate ingredients from the catalogue: the rule report's candidates, or catalogue names that
share a word with the line. It answers per line an ingredient, an amount and a unit, or nothing.
The service keeps of that answer only a candidate it offered for that line, an exact decimal
and a known unit; everything else is dropped and counted in `dropped`.

```sh
curl -X POST https://<host>/v1/moderation/submissions/<id>/model-checks \
  -H "Authorization: Bearer $INTERDATA_MODERATOR_SECRET" -H 'Content-Type: application/json' \
  -d '{"stage": "frontier", "reviewer": "Marc"}'
```
- For `frontier` this request is the approval of that one call, stored with the reviewer's
  name. Nothing else ever calls the frontier model. It is asked only about lines the micro
  stage had no suggestion for.
- A result is stored once per stage and submission and returned on a repeat without asking
  again. `GET /v1/moderation/submissions/{id}` shows the results as `model_checks`.
- `409 nothing_to_check` when no line is left, `409 already_decided` after a decision,
  `503 model_not_configured`, `502 model_failed` (nothing stored, repeat the request).
- To use a suggestion, the moderator accepts with a corrected version that carries it. The rule
  report of that version is then stored with the decision as always.

Settings, each stage on its own (`MICRO` or `FRONTIER` for `<STAGE>`):

| Variable | Meaning |
|---|---|
| `INTERDATA_<STAGE>_MODEL` | Model name as the endpoint knows it. Naming it switches the stage on. |
| `INTERDATA_<STAGE>_MODEL_API` | `openai`: `POST <url>/chat/completions`, as Ollama, llama.cpp, vLLM and others offer it (default for `MICRO`). `anthropic`: `POST <url>/v1/messages`, the Claude API (default for `FRONTIER`). |
| `INTERDATA_<STAGE>_MODEL_URL` | Base URL. Required for `openai` (for example `http://ollama:11434/v1`); defaults to `https://api.anthropic.com` for `anthropic`. |
| `INTERDATA_<STAGE>_MODEL_KEY` | Key, if the endpoint needs one. Only accepted with an `https` URL. |

For example a Claude model as the frontier stage: `INTERDATA_FRONTIER_MODEL=claude-opus-5-5`
and `INTERDATA_FRONTIER_MODEL_KEY`. Which models to use is the operator's choice; nothing is
built in.

What leaves the service: the text of the open lines and catalogue names, to the endpoint you
configured. No secret of the service, no reviewer name and no other part of the recipe. Recipe
uploads are public-domain dedications, but a line can still hold whatever an uploader typed.

Limits:
- Verified against a stand-in endpoint only. No real model was run; how good the suggestions
  of a given model are is not known.
- One call per stage, up to 60 open lines; `truncated` says when a recipe had more.
- The micro stage does not retry. A failure is written to standard error with the submission
  id and no content; the moderator can ask for the run.
- A refusal or a cut-off answer of the Claude API counts as a failure; no fallback model is
  requested.
- Ingredient uploads are not sent to a model.

## Viewer

`https://<host>/` opens `/ui`, a small page that lists, searches (title), filters (tag,
language) and shows published recipes through the read API (ADR 0054). Derived tags carry an
outline and open to the rule behind them and its limits. Light and dark themes follow the
system and can be switched; the choice is remembered in the browser. If reading needs a token
(`INTERDATA_READ_ACCESS=token`), the page asks for it and keeps it only in that tab. The page
only reads: it cannot upload or moderate. It shows no images and, for structured lines, the
catalogue id instead of a name.

## Published data set
```sh
curl 'https://<host>/v1/recipes?tag=vegan&language=de'
curl https://<host>/v1/recipes/rec-<n>
```
No secret is needed unless the operator limits reading (see Access). Lists are ordered by first
publication, oldest first, and return `id`, `revision`, `published_at`, `revised_at`, `title`,
`language` and `tags` of the newest revision. Repeat `tag` to require several; page with
`limit` (1–100, default 50) and `after=<next>`. `q=<words>` keeps the items whose title
contains every word; case is ignored and a word may be part of a longer one (`q=linsen` finds
"Rote Linsensuppe"). Only the title of the newest revision is searched, not ingredients or
steps, and nothing is ranked. Ingredients work the same under `/v1/ingredients`.

Reading has one ceiling per minute for all readers together (`INTERDATA_READS_PER_MINUTE`);
above it the answer is `429 too_many_reads` with `Retry-After: 60`. It protects the service
and does not share it fairly: one busy client can use it up. Limit per client in the reverse
proxy, which knows the client address.

A web page on another origin can call the API only when its origin is listed in
`INTERDATA_CORS_ORIGINS`. That covers the whole API including uploads and moderation,
because the tokens travel in the `Authorization` header and never in cookies; a page can
only use a token it was given. Credentials mode is not offered.

One item holds:
- `content`: the accepted version in the upload shape (the moderator's corrected version if
  there was one), including `source_url` and `author` if stated.
- `checks`: the rule report stored at acceptance: matched ingredient ids, normalized amounts,
  masses with their evidence, the `nutrition` block (items accepted before this existed have
  none), findings that were still open, and the rule-set and catalogue
  versions.
- `tags`: each with its `class` and `basis`. Nutrition tags appear only with
  `basis: "derived"` and the `rule` that produced them (see Nutrition tags), and so do
  composition tags (see Composition tags). Condition tags are the declared ones that are in
  the vocabulary, with `basis: "declared"`: not derived and not verified, an unverified
  suitability hint, not a medical statement. A "free from" tag is never an allergy clearance.
- `license: "CC0-1.0"` for recipes. An ingredient keeps the licence named in its `source`.

The reviewer, the moderator's reason and a replaced original are never part of it. The public
id is `rec-` or `ing-` plus the number of the submission that started the item.

### Revisions
A correction of a published item is an ordinary upload that names it:
`"revises": "rec-<n>"` (or `ing-<n>` for an ingredient). It is buffered, checked and
moderated like every upload; the queue row shows `revises`. When a moderator accepts it, it
becomes the next revision of that item: same id, `revision` one higher, `published_at`
unchanged, `revised_at` set. Lists and `GET /v1/recipes/{id}` show the newest revision;
`?revision=<number>` reads an earlier one, which never changes. The item also states
`latest_revision`. `revises` is the link, not content, and is left out of the published
`content`.

- Accepting needs a published item of the same kind under that id, otherwise
  `409 revision_target_not_published`: a revision cannot itself be revised by its own
  submission number, and a fully withdrawn item takes no further revision. The moderator can
  accept a corrected version without `revises` as a new item instead.
- A withdrawal takes out one revision. The item then shows its newest remaining revision;
  numbers do not move, and reading the withdrawn number answers `410`. When no revision is
  left the item answers `410`.
- Anyone who may upload may propose a revision of any item; nobody owns an item, because no
  contributor is recorded. The moderator decides.
- The uploader reads `published` (the item's id) and `revision` on the submission.
