# Recipe server in the Nextcloud app: share recipes and moderate

Status: In progress
Priority: Must
Origin: Customer
Milestone: M4

## User value
A household shares its own recipes with the public recipe collection (Interdata, F43) from the
Nextcloud app, and the customer reviews what was shared without a command line.

## Customer request
2026-11-30: "Full integration of the Nextcloud app against the recipe server. There is a
public one: mealshoprecipes.luehr.dev. It needs one token for upload and one for moderation. I
need a moderation interface and recipe upload." The customer also asked whether an MCP
exists to bring recipes in through an assistant; see Assistant tools below.

## Acceptance criteria
1. Given a household owner, the two tokens are stored in the app, never shown again, and can be
   replaced or removed. Nobody else can store or read them.
2. Given a stored upload token, a member who may edit opens one of the household's own recipes,
   sees exactly what will be sent, confirms the CC0 1.0 dedication and uploads it. Without the
   confirmation nothing is sent.
3. Given an imported recipe or a recipe from a photo, sharing is not offered and the server
   refuses it: such content keeps its source and sharing rules.
4. Given an upload, the household sees its state (waiting, published, returned, rejected,
   withdrawn), the moderator's reason, the public id and the rule report's open points. Uploading
   the same recipe revision again does not create a second submission, also after a failed attempt.
5. Given the owner and a stored moderator token, the app lists what waits for a decision, shows
   one upload with its content and rule report, and accepts, returns or rejects it with a
   stated reviewer name; return and reject need a reason. A published item can be withdrawn
   with a reason.
6. Given a reader, uploads are visible but nothing can be shared; given a member who is not the
   owner, moderation and tokens are unavailable.
7. Given an unreachable service or a refused token, the app says which of the two it is and
   changes nothing.
8. Nothing but the previewed recipe leaves the household: no member names, profiles, plans,
   images or household ingredients' data. The upload names no uploader.
9. Given a member who may add recipes, "Add recipe" offers the published recipes of the recipe
   server: search by words in the title and by language, look at one, and use it as the
   starting point of the usual review. Nothing is saved before that review; an ingredient is
   identified only where the recipe server's own check matched it exactly, an amount is kept
   only when it is an exact decimal with a known unit, and everything else stays as written.
   Readers cannot browse. A withdrawn recipe is reported as withdrawn.

## Proposals recorded for this slice (not customer decisions)
- Tokens belong to a household and only its owner moderates. A second moderator needs their own
  household with the token, or the API.
- The service address is the operator's setting (`MEALSHOP_INTERDATA_URL`), by default the
  customer's public service; a household cannot point the server at another address.
- Recipes from a photo are treated like imported ones.
- The uploaded recipe carries no tags. Composition and nutrition tags are derived by the
  service; condition tags stated by a household are left for a later slice.
- The copy taken from the recipe server is an ordinary household recipe without a link back; it
  is public domain, so no source or licence note is stored with it.
- Derived tags and nutrition values of the rule report are not shown yet, because a client that
  shows a derived tag must show its rule text with it (F43).

## Out of scope
Accepting with a corrected version, corrections of
published items (`revises`), ingredient uploads, tags, images, the Flutter client, and an MCP
tool that uploads.

## Assistant tools
The household MCP endpoint (F17) exists: an assistant with the owner's grant searches, reads,
previews and creates recipes in the household. A recipe created that way is shared with the
recipe server by a person through this feature. The recipe service itself has no MCP endpoint,
and no assistant tool uploads or dedicates a recipe.

Customer decision F44-MCP of 2026-11-30 (A): it stays that way. An assistant creates recipes
only in the household; sharing and the dedication are done by a person in the app.

## Links
Requirement: [F44](../../docs/requirements.md). Delivery tasks: [plan.md](plan.md). Decisions:
[adrs.md](adrs.md). UX: [ux-notes.md](ux-notes.md). Evidence: [validation.md](validation.md).
Service: [F43](../0043-interdata-intake/specification.md), [guide](../../docs/guides/interdata.md).
