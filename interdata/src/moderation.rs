//! Moderation: the queue of undecided submissions and the one decision each of them gets.
//!
//! A decision is stored once and never changed. Accepting may carry a corrected version; the
//! upload itself stays as it was sent.
use crate::{
    ModerationView, Shared, challenge, json_body, model,
    models::{self, Failure, Stage},
    now, problem, published, storage,
    store::{self, Decision, Kind, Outcome, Record, Verdict, Withdrawal},
    summary, with_store,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path as Segment, Query, State, rejection::QueryRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const DEFAULT_PAGE: usize = 50;
const MAX_PAGE: usize = 100;
const MAX_REVIEWER_BYTES: usize = 100;
const MAX_REASON_BYTES: usize = 1000;

/// The response that turns a request away, or `None` for a moderator.
fn refused(shared: &Shared, headers: &HeaderMap) -> Option<Response> {
    if shared.moderator.is_none() && shared.general.is_none() {
        return Some(problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "moderation_unavailable",
            "Moderation is switched off: the operator has set neither a moderator secret nor an access token",
        ));
    }
    (!crate::bearer(headers, &[&shared.moderator, &shared.general])).then(|| {
        challenge(
            "moderator_secret_required",
            "Send the moderator secret or the access token as \"Authorization: Bearer <secret>\"",
        )
    })
}

/// The response that turns away a request to look at the moderation state, or `None`. With
/// `INTERDATA_MODERATION_VIEW=readers` that is whoever may read the published data set.
fn unseen(shared: &Shared, headers: &HeaderMap) -> Option<Response> {
    if shared.moderation_view == ModerationView::Readers {
        crate::unread(shared, headers)
    } else {
        refused(shared, headers)
    }
}

fn invalid(code: &str, message: &str) -> Response {
    problem(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

fn decision_body(decision: &Decision) -> Option<Value> {
    let content = match &decision.content {
        Some(content) => serde_json::from_str::<Value>(content).ok()?,
        None => Value::Null,
    };
    Some(json!({
        "decision": decision.verdict,
        "decided_at": decision.decided_at,
        "reviewer": decision.reviewer,
        "reason": decision.reason,
        "content": content,
        "report": decision.report,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    kind: Option<Kind>,
    after: Option<String>,
    limit: Option<usize>,
}

/// One queue row: what a moderator needs to pick a submission.
fn row(shared: &Shared, record: &Record) -> Option<Value> {
    let report = shared.rules.report(record)?;
    let open = report["findings"]
        .as_array()?
        .iter()
        .filter(|finding| finding["open"] == true)
        .count();
    let content = serde_json::from_str::<Value>(&record.original).ok()?;
    let title = match record.kind {
        Kind::Recipe => &content["title"],
        Kind::Ingredient => &content["name"],
    };
    let mut row = summary(record);
    row["title"] = title.clone();
    // The published item this upload wants to replace as its next revision, if any.
    row["revises"] = content["revises"].clone();
    row["settled"] = report["settled"].clone();
    row["open_findings"] = json!(open);
    let (lines, unmatched, no_amount) = line_counts(&report);
    row["lines"] = json!(lines);
    row["open_lines"] = json!(unmatched + no_amount);
    Some(row)
}

/// Numbers of a rule report's written lines: all, without a matched ingredient, and matched
/// but without a readable amount. Counts only; no text.
fn line_counts(report: &Value) -> (usize, usize, usize) {
    let (mut lines, mut unmatched, mut no_amount) = (0, 0, 0);
    for line in report["lines"].as_array().into_iter().flatten() {
        if line["line"].as_u64().is_none() || line["text"].as_str().is_none() {
            continue;
        }
        lines += 1;
        if line["ingredient"]["id"].is_null() {
            unmatched += 1;
        } else if line["amount"].is_null() {
            no_amount += 1;
        }
    }
    (lines, unmatched, no_amount)
}

/// How many written recipe lines the rules leave open over all uploads: the measure of how
/// much a model stage could still help.
pub(crate) async fn stats(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(response) = unseen(&shared, &headers) {
        return response;
    }
    let reports = shared.clone();
    let counted = with_store(shared, move |store| {
        let mut totals = [0usize; 5];
        store
            .submissions(&mut |record| {
                if record.kind != Kind::Recipe {
                    return;
                }
                let Some(report) = reports.rules.report(record) else {
                    return;
                };
                let (lines, unmatched, no_amount) = line_counts(&report);
                totals[0] += 1;
                totals[1] += usize::from(unmatched + no_amount > 0);
                totals[2] += lines;
                totals[3] += unmatched;
                totals[4] += no_amount;
            })
            .map_err(|_| store::Error::Storage)?;
        Ok(totals)
    })
    .await;
    match counted {
        Ok([recipes, with_open, lines, unmatched, no_amount]) => Json(json!({
            "recipes": recipes,
            "recipes_with_open_lines": with_open,
            "lines": lines,
            "open_lines": unmatched + no_amount,
            "unmatched_lines": unmatched,
            "lines_without_amount": no_amount,
        }))
        .into_response(),
        Err(error) => storage(&error),
    }
}

pub(crate) async fn queue(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    page: Result<Query<Page>, QueryRejection>,
) -> Response {
    if let Some(response) = unseen(&shared, &headers) {
        return response;
    }
    let Ok(Query(page)) = page else {
        return problem(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "Use kind=recipe|ingredient, after=<submission id> and limit=1–100",
        );
    };
    let limit = page.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return problem(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "limit must be between 1 and 100",
        );
    }
    let listed = with_store(shared.clone(), move |store| {
        let (records, more) = store.queue(page.kind, page.after.as_deref(), limit)?;
        Ok((records, more, store.pending()))
    })
    .await;
    match listed {
        Ok((records, more, pending)) => {
            let Some(rows) = records
                .iter()
                .map(|record| row(&shared, record))
                .collect::<Option<Vec<_>>>()
            else {
                return storage(&store::Error::Storage);
            };
            let next = records.last().filter(|_| more).map(|record| &record.id);
            Json(json!({"pending": pending, "submissions": rows, "next": next})).into_response()
        }
        Err(error) => storage(&error),
    }
}

pub(crate) async fn read(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
) -> Response {
    if let Some(response) = unseen(&shared, &headers) {
        return response;
    }
    let found = with_store(shared.clone(), move |store| {
        let entry = store.get(&id)?;
        let mut checks = Vec::new();
        for stage in [Stage::Micro, Stage::Frontier] {
            checks.extend(store.model_check(&id, stage.name())?);
        }
        Ok((entry, checks))
    })
    .await;
    let (entry, model_checks) = match found {
        Ok(found) => found,
        Err(error) => return storage(&error),
    };
    let body = (|| {
        let mut body = summary(&entry.record);
        body["content"] = serde_json::from_str::<Value>(&entry.record.original).ok()?;
        body["report"] = shared.rules.report(&entry.record)?;
        body["decision"] = match &entry.decision {
            Some(decision) => decision_body(decision)?,
            None => Value::Null,
        };
        let located = crate::located(&shared, &entry.record);
        body["published"] = json!(located.as_ref().map(|(public, _)| public));
        body["revision"] = json!(located.map(|(_, revision)| revision));
        body["withdrawal"] = json!(entry.withdrawal.as_ref().map(withdrawal_body));
        body["model_checks"] = json!(model_checks);
        Some(body)
    })();
    body.map_or_else(
        || storage(&store::Error::Storage),
        |body| Json(body).into_response(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ruling {
    decision: Verdict,
    reviewer: String,
    reason: Option<String>,
    content: Option<Value>,
}

/// Reads a decision request and checks everything that does not need the submission.
/// The error is the code and message of the `422` answer.
fn ruling(body: &[u8]) -> Result<Ruling, (&'static str, String)> {
    let wrong = |message: &str| Err(("invalid_decision", message.to_owned()));
    let ruling = match serde_json::from_slice::<Ruling>(body) {
        Ok(ruling) => ruling,
        Err(error) => {
            return wrong(&format!(
                "The body does not match the expected shape: {error}"
            ));
        }
    };
    if !model::text(&ruling.reviewer, MAX_REVIEWER_BYTES) || ruling.reviewer.contains(['\n', '\t'])
    {
        return wrong("reviewer must be one line of 1–100 bytes");
    }
    if ruling
        .reason
        .as_deref()
        .is_some_and(|reason| !model::text(reason, MAX_REASON_BYTES))
    {
        return wrong("reason must be 1–1000 bytes of text");
    }
    if ruling.decision != Verdict::Accept {
        if ruling.reason.is_none() {
            return Err((
                "reason_required",
                "Rejecting or returning a submission needs a reason the uploader can read"
                    .to_owned(),
            ));
        }
        if ruling.content.is_some() {
            return wrong("content is a corrected version and only goes with \"accept\"");
        }
    }
    Ok(ruling)
}

/// Whether the content can be accepted as it links: it starts a new item, or the item it
/// revises is published.
fn revisable(shared: &Shared, decided_on: &Record) -> bool {
    let Ok(content) = serde_json::from_str::<Value>(&decided_on.original) else {
        return false;
    };
    if content["revises"].is_null() {
        return true;
    }
    published::revised(decided_on.kind, &content).is_some_and(|root| {
        shared
            .published
            .lock()
            .is_ok_and(|index| index.revisable(decided_on.kind, &root))
    })
}

pub(crate) async fn decide(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
    body: Bytes,
) -> Response {
    if let Some(response) = refused(&shared, &headers) {
        return response;
    }
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            "Send the decision as application/json",
        );
    }
    let ruling = match ruling(&body) {
        Ok(ruling) => ruling,
        Err((code, message)) => return invalid(code, &message),
    };
    let lookup = id.clone();
    let (mut record, undecided) =
        match with_store(shared.clone(), move |store| store.get(&lookup)).await {
            Ok(entry) => (entry.record, entry.decision.is_none()),
            Err(error) => return storage(&error),
        };
    let content = ruling.content.map(|content| content.to_string());
    if let Some(content) = &content {
        let checked = match record.kind {
            Kind::Recipe => model::recipe(content.as_bytes(), shared.cdn.as_ref()),
            Kind::Ingredient => model::ingredient(content.as_bytes()),
        };
        if let Err(wrong) = checked {
            return invalid(wrong.code, &wrong.message);
        }
    }
    // The stored report describes what is decided on: the corrected version if there is one.
    let mut decided_on = record.clone();
    if let Some(content) = &content {
        decided_on.original.clone_from(content);
    }
    let Some(report) = shared.rules.report(&decided_on) else {
        return storage(&store::Error::Storage);
    };
    // A repeated request for a stored decision is answered from the store, not judged again.
    if undecided && ruling.decision == Verdict::Accept && !revisable(&shared, &decided_on) {
        return problem(
            StatusCode::CONFLICT,
            "revision_target_not_published",
            "\"revises\" does not name a published item of this kind: accept a corrected version without it as a new item, or reject or return the submission",
        );
    }
    let decision = Decision {
        schema_version: 1,
        submission: id,
        verdict: ruling.decision,
        decided_at: now(),
        reviewer: ruling.reviewer,
        reason: ruling.reason,
        content,
        report,
        revision: None,
    };
    // Numbering, storing and publishing happen under the store lock, so two acceptances never
    // get the same revision number. Only a new acceptance publishes; a replay must not undo a
    // withdrawal.
    let stored = with_store(shared.clone(), {
        let shared = shared.clone();
        let record = record.clone();
        let accepted = decided_on.original;
        move |store| {
            let mut decision = decision;
            let mut index = shared.published.lock().map_err(|_| store::Error::Storage)?;
            if decision.verdict == Verdict::Accept {
                decision.revision = Some(index.next_revision(&record, &accepted));
            }
            let outcome = store.decide(decision)?;
            if let Outcome::Created(decision) = &outcome
                && decision.verdict == Verdict::Accept
            {
                index.insert(&shared.rules, &record, decision, true);
            }
            Ok(outcome)
        }
    })
    .await;
    let (status, decision) = match stored {
        Ok(Outcome::Created(decision)) => (StatusCode::CREATED, decision),
        Ok(Outcome::Replayed(decision)) => (StatusCode::OK, decision),
        Err(error) => return storage(&error),
    };
    record.status = decision.verdict.status();
    let Some(decided) = decision_body(&decision) else {
        return storage(&store::Error::Storage);
    };
    let mut body = summary(&record);
    body["decision"] = decided;
    let located = (decision.verdict == Verdict::Accept && status == StatusCode::CREATED)
        .then(|| crate::located(&shared, &record))
        .flatten();
    body["published"] = json!(located.as_ref().map(|(public, _)| public));
    body["revision"] = json!(located.map(|(_, revision)| revision));
    (status, Json(body)).into_response()
}

fn withdrawal_body(withdrawal: &Withdrawal) -> Value {
    json!({
        "withdrawn_at": withdrawal.withdrawn_at,
        "reviewer": withdrawal.reviewer,
        "reason": withdrawal.reason,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Removal {
    reviewer: String,
    reason: String,
}

pub(crate) async fn withdraw(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
    body: Bytes,
) -> Response {
    if let Some(response) = refused(&shared, &headers) {
        return response;
    }
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            "Send the withdrawal as application/json",
        );
    }
    let removal = match serde_json::from_slice::<Removal>(&body) {
        Ok(removal) => removal,
        Err(error) => {
            return invalid(
                "invalid_withdrawal",
                &format!("The body does not match the expected shape: {error}"),
            );
        }
    };
    if !model::text(&removal.reviewer, MAX_REVIEWER_BYTES)
        || removal.reviewer.contains(['\n', '\t'])
        || !model::text(&removal.reason, MAX_REASON_BYTES)
    {
        return invalid(
            "invalid_withdrawal",
            "reviewer must be one line of 1–100 bytes and reason 1–1000 bytes of text",
        );
    }
    let withdrawal = Withdrawal {
        schema_version: 1,
        submission: id.clone(),
        withdrawn_at: now(),
        reviewer: removal.reviewer,
        reason: removal.reason,
    };
    let stored = with_store(shared.clone(), move |store| store.withdraw(withdrawal)).await;
    let (status, withdrawal) = match stored {
        Ok(Outcome::Created(withdrawal)) => (StatusCode::CREATED, withdrawal),
        Ok(Outcome::Replayed(withdrawal)) => (StatusCode::OK, withdrawal),
        Err(error) => return storage(&error),
    };
    if let Ok(mut index) = shared.published.lock() {
        index.withdraw(&id);
    }
    (
        status,
        Json(json!({"id": id, "status": "withdrawn", "withdrawal": withdrawal_body(&withdrawal)})),
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelRun {
    stage: Stage,
    reviewer: String,
}

/// Runs a model stage for one undecided submission because a moderator asks for it. For the
/// frontier stage this request is the approval; no frontier call happens without it.
pub(crate) async fn model_check(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
    body: Bytes,
) -> Response {
    if let Some(response) = refused(&shared, &headers) {
        return response;
    }
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            "Send the request as application/json",
        );
    }
    let run = match serde_json::from_slice::<ModelRun>(&body) {
        Ok(run)
            if model::text(&run.reviewer, MAX_REVIEWER_BYTES)
                && !run.reviewer.contains(['\n', '\t']) =>
        {
            run
        }
        _ => {
            return invalid(
                "invalid_model_check",
                "Send {\"stage\": \"micro\" or \"frontier\", \"reviewer\": one line of 1–100 bytes}",
            );
        }
    };
    match models::run(shared, id, run.stage, Some(run.reviewer)).await {
        Ok(Outcome::Created(check)) => (StatusCode::CREATED, Json(check)).into_response(),
        Ok(Outcome::Replayed(check)) => Json(check).into_response(),
        Err(Failure::NotConfigured) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "model_not_configured",
            "The operator has not configured a model for this stage",
        ),
        Err(Failure::NothingOpen) => problem(
            StatusCode::CONFLICT,
            "nothing_to_check",
            "No line is left for this stage: the rules read and matched every line, or an earlier stage already has a suggestion for each open one",
        ),
        Err(Failure::Model(reason)) => problem(
            StatusCode::BAD_GATEWAY,
            "model_failed",
            &format!("{reason}; nothing was stored and the request can be repeated"),
        ),
        Err(Failure::Storage(error)) => storage(&error),
    }
}
