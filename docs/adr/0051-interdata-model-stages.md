# ADR 0051: Model stages are operator-configured endpoints that only suggest

Status: Accepted for F43 slices 6 and 7; the choice of models stays the operator's (F43-MODELS)
Date: 2026-11-29

## Context
F43 criterion 5 and the customer decision F43-AI want the checks to escalate from cheap to
expensive: rules, then a self-hosted micro model for what the rules left open, then a frontier
model only after a moderator approved that escalation; no paid call happens on its own.
F43-MODELS (which micro model, where it runs, which frontier provider) was open. The customer
asked on 2026-11-29 to build the stages now.

Criterion 6 forbids substituting a nearby food, criterion 7 forbids estimated amounts, and
findings never change a submission. The customer prefers small, constrained model tasks.
Interdata had no outbound connection at all (ADR 0040).

## Alternatives
- *Wait for F43-MODELS.* Nothing to maintain, but the decision is about deployment, not about
  what the service does with an answer.
- *Build in one provider.* Less configuration, but it decides F43-MODELS in code.
- *One protocol only.* The OpenAI-style chat endpoint is what self-hosted servers offer; the
  Claude API has its own Messages shape with schema-constrained output. One adapter each is
  about forty lines; a compatibility layer in between would hide the constrained output.
- *Let a model's answer complete the match.* Fewer steps for the moderator, but a model's
  choice would become catalogue identity and nutrition without a person.
- *Compute model results on request like the rule report.* Model calls cost time or money and
  are not reproducible.
- *Run the micro model inside the upload request.* The uploader would wait for a model and an
  outage would fail uploads.

## Decision
- Two optional stages, `micro` and `frontier`, each configured by naming a model, with an API
  (`openai` chat completions or `anthropic` Messages), a base URL and an optional key. Nothing
  is built in; without a model name the stage does not exist. A key is only accepted with an
  `https` URL. `reqwest` with the server's TLS setup is added to the crate for these calls.
- A stage is asked only about lines of a recipe that the rules left open: no matched
  ingredient, or no readable amount. It gets the line text and at most twelve candidate
  ingredients (the rule candidates, or a lexical shortlist of catalogue names).
- The task is small and closed: per line an ingredient id from the offered candidates or
  nothing, an exact decimal amount or nothing, one of seven units or nothing. The service
  drops any other answer and counts it. The instructions tell the model that a similar food is
  not the same food and that it must not calculate.
- The result is a suggestion record for the moderator, stored once per stage and submission
  as an immutable file with stage, API, model name, time, who approved it, the lines asked
  and what was dropped. It changes no submission and is not part of the rule report. A
  moderator applies a suggestion by accepting a corrected version.
- `micro` runs by itself after a recipe upload, one submission at a time in the background,
  and at start for undecided submissions without a result. `frontier` runs only on
  `POST /v1/moderation/submissions/{id}/model-checks`; that request is the approval and names
  the reviewer. It is asked only about lines the micro stage had no suggestion for.
- A failure stores nothing and is reported without the key or content.

## Consequences
- F43-MODELS becomes a deployment choice the customer can change without code. Until a model
  is named, the service behaves as before and makes no outbound call.
- The service now connects outward, to the configured endpoints only, never to a URL from an
  upload.
- Line text leaves the service to the configured endpoint. For a frontier model that is a
  third party; the per-item approval is the control.
- Suggestions are not verified facts. A wrong but well-formed suggestion (the wrong candidate
  of twelve) reaches the moderator, who decides.
- Tested against a stand-in endpoint. The request shapes follow the published APIs, but no
  real model ran, and the quality with any given model is unmeasured.
- A refusal by the Claude API is treated as a failure; server-side fallback models are not
  requested, because the model is the operator's choice and not every model accepts them.
- No retry queue, no cost accounting, no per-moderator budget, no model stage for ingredient
  uploads or for condition tags.
