//! Moderation: the queue of undecided submissions and the one decision each of them gets.
//!
//! A decision is stored once and never changed. Accepting may carry a corrected version; the
//! upload itself stays as it was sent.
use crate::{
    Shared, challenge, json_body, model, now, problem, published, storage,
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
    row["settled"] = report["settled"].clone();
    row["open_findings"] = json!(open);
    Some(row)
}

pub(crate) async fn queue(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    page: Result<Query<Page>, QueryRejection>,
) -> Response {
    if let Some(response) = refused(&shared, &headers) {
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
    if let Some(response) = refused(&shared, &headers) {
        return response;
    }
    let entry = match with_store(shared.clone(), move |store| store.get(&id)).await {
        Ok(entry) => entry,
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
        body["published"] = json!(
            entry
                .published()
                .map(|_| published::public_id(&entry.record))
        );
        body["withdrawal"] = json!(entry.withdrawal.as_ref().map(withdrawal_body));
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
    let mut record = match with_store(shared.clone(), move |store| store.get(&lookup)).await {
        Ok(entry) => entry.record,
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
    let decision = Decision {
        schema_version: 1,
        submission: id,
        verdict: ruling.decision,
        decided_at: now(),
        reviewer: ruling.reviewer,
        reason: ruling.reason,
        content,
        report,
    };
    let stored = with_store(shared.clone(), move |store| store.decide(decision)).await;
    let (status, decision) = match stored {
        Ok(Outcome::Created(decision)) => {
            // Only a new acceptance publishes; a replay must not undo a withdrawal.
            if decision.verdict == Verdict::Accept
                && let Ok(mut index) = shared.published.lock()
            {
                index.insert(&shared.rules, &record, &decision);
            }
            (StatusCode::CREATED, decision)
        }
        Ok(Outcome::Replayed(decision)) => (StatusCode::OK, decision),
        Err(error) => return storage(&error),
    };
    record.status = decision.verdict.status();
    let Some(decided) = decision_body(&decision) else {
        return storage(&store::Error::Storage);
    };
    let mut body = summary(&record);
    body["decision"] = decided;
    body["published"] = json!(
        (decision.verdict == Verdict::Accept && status == StatusCode::CREATED)
            .then(|| published::public_id(&record))
    );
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
        index.remove(&id);
    }
    (
        status,
        Json(json!({"id": id, "status": "withdrawn", "withdrawal": withdrawal_body(&withdrawal)})),
    )
        .into_response()
}
