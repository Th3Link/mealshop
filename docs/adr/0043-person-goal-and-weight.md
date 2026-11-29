# A person's goal and weight as a protected record beside activities

Status: Accepted
Date: 2026-11-29
Scope: F41 (acceptance 8, 12), F35, F37

## Context

The customer asked for an optional diet goal in the Flutter start assistant and decided FL-GOALS C
(2026-11-28): a coarse intention plus optional current and target weight, in on-device and in
connected Nextcloud mode. ADR 0028 had explicitly approved no weight or medical fields. Weight
together with a weight goal is health data (GDPR Art. 9): it needs explicit consent, minimization,
export and erasure, and it must not become visible through household roles alone.

## Alternatives

- Fields on the public household member: every household reader would see them, and older clients
  reject unknown member fields.
- A device-local record in the app: no core change, but nothing in connected mode, no backup and
  no access control; contradicts the decision.
- An own file and access model for goals: a second grant system and cross-file deletion.
- One optional goal in the existing private person section, guarded by the activity grants.

## Decision

Store at most one goal per person in the private section of the profile document introduced by
ADR 0028, next to that person's activity entries and under the same explicit per-person grants.
Household ownership alone reads nothing; an owner grants access, including to themselves, with the
existing confirmation. Editing needs an edit grant. Public profile responses, planning snapshots,
sharing, MCP and federation never contain it.

The record holds an intention (`balanced`, `lose`, `gain`, `keep`), an optional current weight with
the day it was entered, an optional target weight, and the consent it was saved under: wording
version, language and day. "No goal" is the absence of the record. A weight is the amount exactly
as entered — a decimal string of one to three digits and at most two decimals, never a float —
with its unit (`kg` or `lb`). Nothing is converted, rounded or compared. No energy target, plan,
progress judgement or health statement is derived; the export keeps `energy: null`.

Routes extend the person activity routes, so the existing proxy exception and stale-form guards
apply unchanged: `GET`, `PUT` and `DELETE /api/household/people/{person}/activity/goal`. The
activity export contains the goal. Deleting the goal erases it alone; clearing activity entries
does not touch it; removing the person removes both. A whole-device backup is refused while a
saved goal is unreadable for the device, exactly as for activities, so nothing protected is
exported silently or omitted silently.

The app asks for the health confirmation, worded on its own, before the first save and stores it
with the record. Allergies and intolerances keep their place in the shared dietary profile
(they are hard planning constraints every household member must be able to see); the app asks for
the same confirmation before saving them but stores no separate record for it.

## Consequences

- The private section gains one optional field. A server older than this change rejects a
  document that contains a goal; do not roll the server back below this version once goals exist.
- Suggestions and plans do not read the goal. Using it later needs its own decision and evidence;
  until then the app says that it is recorded only.
- Backups made after this change contain goals of people who have one. Copies already exported
  stay outside live deletion, as for activities.
- The Vue client does not show goals; it keeps working because the public profile is unchanged.
- Weight history is not kept: saving replaces the record.
