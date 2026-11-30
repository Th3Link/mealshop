# ADR 0053: The Mealshop server holds the recipe service tokens and forwards a fixed part of its API

Status: Accepted for F44 (slice 1)
Date: 2026-11-30

## Context
The customer wants to upload recipes to the recipe service (Interdata, F43) and moderate it
from the Nextcloud app. The service knows two bearer tokens, one for uploading and one for
moderating, or one general token for both. It records no uploader. The Nextcloud client is a
page inside Nextcloud; the Mealshop server already calls Nextcloud with a restricted HTTP
client.

## Alternatives
- *The browser calls the recipe service.* Needs the service to list every Nextcloud origin for
  CORS and puts the tokens into the page, where every script of the Nextcloud session can read
  them.
- *Tokens as server environment values.* Simple, but then every household on the instance
  could upload and nobody in the app decides who moderates.
- *A free service address per household.* Lets any Nextcloud user who creates a household make
  the server call an address of their choice.
- *Forward every path under `/v1`.* Less code, but new service endpoints would be reachable
  through Mealshop without anyone having decided that.

## Decision
- The service address is one operator setting, `MEALSHOP_INTERDATA_URL`: an HTTPS origin, or
  HTTP on the loopback interface for development. Unset, it is the customer's public service.
- Each household has a link file `interdata.json` beside its data, mode 0600, with the two
  tokens and the list of its uploads. Only the household owner writes tokens; no answer ever
  contains one. The same token may be stored in both places for a service with one general
  token.
- Upload is offered to members who may edit; moderation and tokens only to the owner.
- The server builds the upload from the stored recipe revision: title, language, author,
  servings, the entered quantity of each line, the catalogue id when the ingredient is a
  catalogue ingredient, and the steps. Nothing is converted or estimated. Imported recipes and
  recipes from a photo are refused. The dedication is a required field of the request, never a
  default.
- A replay key is stored before the first attempt and reused, so a retry after a failure cannot
  create a second submission.
- Moderation requests are forwarded only for the queue, the statistics, one submission, a
  decision, a withdrawal and a model check, with validated bodies. Answers of the service are
  passed on; its error codes keep their meaning under an `interdata_` prefix, and a refused
  token is reported as such rather than as a sign-in problem.
- The recipe service crate is a development dependency of the server so that the link is
  tested against the real service, not a stand-in.

## Update 2026-11-30 (slice 2)
Two more read-only requests are forwarded for members who may add recipes: the list of
published recipes (title words, language, page cursor; all other parameters refused) and one
published recipe by its `rec-` id. The upload token is presented when one is stored, which also
works for a service whose reading needs a token; without one the request is anonymous. A copy
becomes a household recipe only through the existing review, so nothing is saved unseen.

## Consequences
- The tokens are in the household's data and therefore in its backups; whoever restores a
  backup has them. Removing a token in the app removes it from the file.
- An owner's token is usable by every editor of that household for uploads, without the editor
  seeing it.
- The reviewer name is typed by the owner and sent to the service; the Nextcloud login is only
  the suggestion.
- Accepting with a corrected version, revisions and reading published recipes are not
  forwarded yet.
- On a device (Flutter core) the link is not offered.
