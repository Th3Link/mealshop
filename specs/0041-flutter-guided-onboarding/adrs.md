# Decisions

## D1 — One implicit household in on-device mode (accepted, customer requirement 2026-11-28)

Context: the shared Rust core is household-scoped; backups, grants and every API path carry a
household ID. The customer wants no household concept in standalone use.

Alternatives: remove households from the core for app-only (large, breaks backup format and the
shared contract); keep the visible household flow (rejected by the customer); create one household
automatically and hide it.

Decision: keep the core and backup format unchanged. The app creates one household with a fixed
internal English name when an on-device dataset has none, selects it and never shows the name.
The name is not localized and not user data. Legacy datasets with several households keep a
switcher so that no saved data becomes unreachable.

Consequences: no migration, no new crate, no core change. Connected mode is untouched. A later
local-to-server migration can still map the internal household to a real one.

## D2 — Taste calibration is declared preference, not learned history (record accepted: ADR 0048)

Context: F11 learns integer preference sums from completed cooking only, owner opt-in, in epochs
(ADR 0021). A new install has no history; the customer wants a ranked start.

Proposal: store the calibration result per person as an explicit, versioned "declared at setup"
preference set (liked/disliked dish attributes with small bounded integer weights and the ranked
items). Ranking uses it as a prior next to, never instead of, observed history; hard constraints
filter first. Recalibration replaces the set. No new learning framework.

Outcome 2026-11-29: the record is its own household file, not a profile extension, because the
profile is replaced as a whole by its clients ([ADR 0048](../../docs/adr/0048-declared-taste.md)).
It stores the rated dishes with their declared tags, no weights.

Outcome 2026-11-30: ranking uses it as a bounded plus through composition tags derived from each
recipe's ingredients (FL-RECIPE-TAGS B, [ADR 0053](../../docs/adr/0053-household-composition-tags.md)).

## D3 — Consent records (accepted with slice 4, 2026-11-29)

Context: the customer wants a general, GDPR-conformant agreement to public recipe sharing in the
assistant, while the exchange with the recipe server cannot be used by the app yet.

Alternatives: a consent record in the core and its backups (a restored backup would then carry an
agreement onto another device without anyone being asked there); a device-local record.

Decision: the public-sharing decision is a device-local, append-only list in the app's protected
state: agreed or not, UTC time, wording version, language. Withdrawing adds a record; nothing is
edited. No record means no agreement. It is not part of a backup and is cleared with the local
session or a restore, after which the question simply counts as unanswered. It is transmitted
nowhere and authorizes no upload by itself: an upload additionally needs the per-recipe
confirmation the recipe server requires and never includes imported or photographed recipes.
The health-data confirmation is different: it is stored with the goal it covers (ADR 0043).

## D4 — Goal and weight data (decided: FL-GOALS C, 2026-11-28; implemented 2026-11-29)

Coarse goal plus optional weight and target weight in on-device and connected mode. The
cross-cutting decision is [ADR 0043](../../docs/adr/0043-person-goal-and-weight.md): one optional
goal per person in the private person section, under the activity grants, exact decimal weights
with unit, stored consent, separate erasure, part of the activity export and of backups, nothing
derived and never shared. The goal step follows the main user's own profile in the assistant
instead of sitting inside the person tour, because a goal can only be saved for an existing person
with an explicit grant; it is also reachable from the people overview and from Activities.

## D5 — Starter recipes come from the recipe server (decided: FL-STARTER, 2026-11-28)

Calibration fetches a small starter set from the customer's online recipe server; the app bundles
none. The client contract (endpoint, authentication, recipe format, licence and attribution,
language, filtering by hard rules) is defined by that server's API and is a dependency of the
calibration slice. Fetching is a visible, consented network request; hard rules are applied on
the device, so no dietary profile is sent to the server.

## D6 — The main user is remembered per device (accepted with slice 2)

Context: the customer's main user is "whoever is typing on this device". Household profiles are
shared; in connected mode every phone has a different main user, and the profile schema rejects
unknown fields for older clients.

Alternatives: a `main_user` flag on the household member (wrong for several devices, needs a
schema change and a Vue round trip); a device-local reference to the person ID.

Decision: store the reference in the app's protected local state per household, together with the
assistant's started/done state. No core or schema change. It is cleared with the local session and
is not part of a backup; "This is me" in a person's summary sets it again. A person is still not
a login account and the marker grants nothing.

