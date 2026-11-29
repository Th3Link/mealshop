//! Interdata: buffered intake, rule checks and moderation of shared Mealshop recipes and
//! ingredients (F43).
//!
//! Uploads are validated for shape and size and stored unchanged. A rule report can be read
//! per submission, and a moderator decides each one once. Accepted submissions are readable
//! without a secret as the published data set until a moderator withdraws them.
mod checks;
mod decimal;
mod model;
mod moderation;
mod published;
mod store;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as Segment, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use store::{Kind, Outcome, Record, Store};
use subtle::ConstantTimeEq;

/// Largest accepted upload body in bytes.
pub const MAX_BODY_BYTES: usize = 262_144;
/// Shortest accepted upload secret in bytes.
pub const MIN_SECRET_BYTES: usize = 32;

/// Operator configuration of one service instance.
pub struct Config {
    /// Shared secret every upload presents as a bearer token (F43-ADMISSION).
    pub upload_secret: String,
    /// Secret a moderator presents as a bearer token; moderation is switched off without it.
    pub moderator_secret: Option<String>,
    /// Directory that holds the submission buffer.
    pub data_dir: PathBuf,
    /// HTTPS origin image links must point to; image links are rejected while it is absent.
    pub cdn_origin: Option<String>,
    /// Number of buffered submissions after which uploads are refused.
    pub capacity: usize,
    /// New submissions accepted per minute across all uploaders.
    pub uploads_per_minute: u32,
}

struct Shared {
    secret: Vec<u8>,
    moderator: Option<Vec<u8>>,
    cdn: Option<model::CdnOrigin>,
    rules: checks::Rules,
    store: Mutex<Store>,
    /// What the list endpoints read; follows the decisions and withdrawals in the store.
    published: Mutex<published::Index>,
}

/// Builds the HTTP API.
///
/// # Errors
/// Returns an operator-facing message when a secret is too short, the moderator secret equals
/// the upload secret, the CDN origin is not a
/// plain HTTPS origin, the data directory cannot be prepared or the embedded reference data
/// cannot be read.
pub fn router(config: Config) -> Result<Router, String> {
    if config.upload_secret.len() < MIN_SECRET_BYTES {
        return Err(format!(
            "The upload secret needs at least {MIN_SECRET_BYTES} bytes"
        ));
    }
    if let Some(moderator) = &config.moderator_secret {
        if moderator.len() < MIN_SECRET_BYTES {
            return Err(format!(
                "The moderator secret needs at least {MIN_SECRET_BYTES} bytes"
            ));
        }
        if *moderator == config.upload_secret {
            return Err("The moderator secret must differ from the upload secret".to_owned());
        }
    }
    let cdn = config
        .cdn_origin
        .as_deref()
        .map(model::CdnOrigin::parse)
        .transpose()
        .map_err(|e| format!("CDN origin: {e}"))?;
    let store = Store::open(
        &config.data_dir,
        store::Limits {
            capacity: config.capacity,
            uploads_per_minute: config.uploads_per_minute,
        },
    )
    .map_err(|e| format!("Cannot prepare the data directory: {e}"))?;
    let rules = checks::Rules::embedded().map_err(|e| format!("Reference data: {e}"))?;
    let mut index = published::Index::default();
    store
        .published(&mut |record, decision| index.insert(&rules, record, decision))
        .map_err(|e| format!("Cannot read the decisions: {e}"))?;
    let shared = Arc::new(Shared {
        secret: config.upload_secret.into_bytes(),
        moderator: config.moderator_secret.map(String::into_bytes),
        cdn,
        rules,
        store: Mutex::new(store),
        published: Mutex::new(index),
    });
    Ok(Router::new()
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .route(
            "/openapi.json",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("../openapi.json"),
                )
            }),
        )
        .route(
            "/v1/submissions/recipes",
            post(|s, h, b| submit(s, h, b, Kind::Recipe)),
        )
        .route(
            "/v1/submissions/ingredients",
            post(|s, h, b| submit(s, h, b, Kind::Ingredient)),
        )
        .route("/v1/submissions/{id}", get(read))
        .route("/v1/submissions/{id}/checks", get(report))
        .route("/v1/tags", get(tags))
        .route("/v1/moderation/queue", get(moderation::queue))
        .route("/v1/moderation/submissions/{id}", get(moderation::read))
        .route(
            "/v1/moderation/submissions/{id}/decision",
            post(moderation::decide),
        )
        .route(
            "/v1/moderation/submissions/{id}/withdrawal",
            post(moderation::withdraw),
        )
        .route(
            "/v1/recipes",
            get(|State(s): State<Arc<Shared>>, Query(q)| async move {
                published::list(&s, Kind::Recipe, q)
            }),
        )
        .route(
            "/v1/recipes/{id}",
            get(|s, p| published::read(s, p, Kind::Recipe)),
        )
        .route(
            "/v1/ingredients",
            get(|State(s): State<Arc<Shared>>, Query(q)| async move {
                published::list(&s, Kind::Ingredient, q)
            }),
        )
        .route(
            "/v1/ingredients/{id}",
            get(|s, p| published::read(s, p, Kind::Ingredient)),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(shared))
}

fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

fn bearer(headers: &HeaderMap, secret: &[u8]) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "))
        .is_some_and(|token| bool::from(token.ct_eq(secret)))
}

fn admitted(shared: &Shared, headers: &HeaderMap) -> bool {
    bearer(headers, &shared.secret)
}

fn challenge(code: &str, message: &str) -> Response {
    let mut response = problem(StatusCode::UNAUTHORIZED, code, message);
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

fn unauthorized() -> Response {
    challenge(
        "upload_secret_required",
        "Send the upload secret as \"Authorization: Bearer <secret>\"",
    )
}

fn json_body(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
        })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn storage(error: &store::Error) -> Response {
    match error {
        store::Error::Conflict => problem(
            StatusCode::CONFLICT,
            "idempotency_conflict",
            "This Idempotency-Key was already used for a different upload; use a new key",
        ),
        store::Error::Full => problem(
            StatusCode::INSUFFICIENT_STORAGE,
            "buffer_full",
            "The submission buffer is full until reviewers catch up; try again later",
        ),
        store::Error::Busy => {
            let mut response = problem(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_uploads",
                "Too many uploads right now; try again in a minute",
            );
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            response
        }
        store::Error::NotFound => problem(
            StatusCode::NOT_FOUND,
            "submission_not_found",
            "No submission has this id",
        ),
        store::Error::Decided => problem(
            StatusCode::CONFLICT,
            "already_decided",
            "This submission already has a different decision; decisions are final",
        ),
        store::Error::NotPublished => problem(
            StatusCode::CONFLICT,
            "not_published",
            "Only an accepted submission can be withdrawn",
        ),
        store::Error::Storage => problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "storage_failed",
            "The submission could not be stored or read; nothing was accepted",
        ),
    }
}

fn summary(record: &Record) -> Value {
    json!({
        "id": record.id,
        "kind": record.kind,
        "status": record.status,
        "received_at": record.received_at,
    })
}

/// Runs a store operation off the async workers; file I/O and the lock are blocking.
async fn with_store<T: Send + 'static>(
    shared: Arc<Shared>,
    operation: impl FnOnce(&mut Store) -> Result<T, store::Error> + Send + 'static,
) -> Result<T, store::Error> {
    tokio::task::spawn_blocking(move || {
        let mut store = shared.store.lock().map_err(|_| store::Error::Storage)?;
        operation(&mut store)
    })
    .await
    .unwrap_or(Err(store::Error::Storage))
}

async fn submit(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    body: Bytes,
    kind: Kind,
) -> Response {
    if !admitted(&shared, &headers) {
        return unauthorized();
    }
    if !json_body(&headers) {
        return problem(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_required",
            "Send the upload as application/json",
        );
    }
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| store::valid_key(k));
    let Some(key) = key.map(str::to_owned) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "idempotency_key_required",
            "Send an Idempotency-Key header of 16–128 letters, digits, hyphens or underscores, for example a UUID",
        );
    };
    let Ok(original) = String::from_utf8(body.to_vec()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "invalid_json",
            "The body is not UTF-8",
        );
    };
    let checked = match kind {
        Kind::Recipe => model::recipe(original.as_bytes(), shared.cdn.as_ref()),
        Kind::Ingredient => model::ingredient(original.as_bytes()),
    };
    if let Err(invalid) = checked {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            invalid.code,
            &invalid.message,
        );
    }
    let now = now();
    match with_store(shared, move |store| {
        store.submit(kind, &key, &original, now)
    })
    .await
    {
        Ok(Outcome::Created(record)) => {
            (StatusCode::CREATED, Json(summary(&record))).into_response()
        }
        Ok(Outcome::Replayed(record)) => Json(summary(&record)).into_response(),
        Err(error) => storage(&error),
    }
}

async fn read(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
) -> Response {
    if !admitted(&shared, &headers) {
        return unauthorized();
    }
    match with_store(shared, move |store| store.get(&id)).await {
        Ok(entry) => {
            let Ok(content) = serde_json::from_str::<Value>(&entry.record.original) else {
                return storage(&store::Error::Storage);
            };
            let mut body = summary(&entry.record);
            body["content"] = content;
            if entry.published().is_some() {
                body["published"] = json!(published::public_id(&entry.record));
            }
            if let Some(decision) = entry.decision {
                body["decided_at"] = json!(decision.decided_at);
                body["reason"] = json!(decision.reason);
            }
            if let Some(withdrawal) = entry.withdrawal {
                body["withdrawn_at"] = json!(withdrawal.withdrawn_at);
                body["withdrawal_reason"] = json!(withdrawal.reason);
            }
            Json(body).into_response()
        }
        Err(error) => storage(&error),
    }
}

async fn report(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
) -> Response {
    if !admitted(&shared, &headers) {
        return unauthorized();
    }
    match with_store(shared.clone(), move |store| store.get(&id)).await {
        Ok(entry) => match shared.rules.report(&entry.record) {
            Some(report) => Json(report).into_response(),
            None => storage(&store::Error::Storage),
        },
        Err(error) => storage(&error),
    }
}

async fn tags(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if !admitted(&shared, &headers) {
        return unauthorized();
    }
    Json(shared.rules.vocabulary()).into_response()
}
