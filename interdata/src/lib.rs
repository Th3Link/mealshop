//! Interdata: buffered intake, rule checks and moderation of shared Mealshop recipes and
//! ingredients (F43).
//!
//! Uploads are validated for shape and size and stored unchanged. A rule report can be read
//! per submission, and a moderator decides each one once. Accepted submissions are readable
//! as the published data set until a moderator withdraws them; the operator chooses whether
//! that reading needs a token.
mod checks;
mod decimal;
mod model;
mod models;
mod moderation;
mod published;
mod store;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as Segment, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
pub use models::{ModelApi, ModelConfig};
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

/// Who may read the published data set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAccess {
    /// Anyone, without a token (F43-READ).
    Public,
    /// Only a request that presents one of the configured tokens.
    Token,
}

impl std::str::FromStr for ReadAccess {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "public" => Ok(Self::Public),
            "token" => Ok(Self::Token),
            _ => Err("Read access is \"public\" or \"token\"".to_owned()),
        }
    }
}

/// Who may look at the moderation state: the queue, its counts and the review of an upload.
/// Deciding, withdrawing and asking a model always need the moderator secret or access token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModerationView {
    /// Only the moderator secret or the access token.
    Moderators,
    /// Everyone who may read the published data set (see [`ReadAccess`]), read-only.
    Readers,
}

impl std::str::FromStr for ModerationView {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "moderators" => Ok(Self::Moderators),
            "readers" => Ok(Self::Readers),
            _ => Err("The moderation view is \"moderators\" or \"readers\"".to_owned()),
        }
    }
}

/// Operator configuration of one service instance.
pub struct Config {
    /// Who may look at the moderation state without being able to change it.
    pub moderation_view: ModerationView,
    /// Shared secret an upload presents as a bearer token (F43-ADMISSION). Needed unless an
    /// access token is set.
    pub upload_secret: Option<String>,
    /// Secret a moderator presents as a bearer token; without it and without an access token
    /// moderation is switched off.
    pub moderator_secret: Option<String>,
    /// One general token that admits uploading, moderating and reading (F43-ACCESS), for an
    /// operator who runs the service for themselves.
    pub access_token: Option<String>,
    /// Whether reading the published data set and the tag vocabulary needs a token.
    pub read_access: ReadAccess,
    /// Token that only reads, for clients of a service whose reading needs a token.
    pub read_token: Option<String>,
    /// Self-hosted model asked about lines the rules left open; no model stage without it.
    pub micro_model: Option<ModelConfig>,
    /// Model asked only when a moderator approves it for one submission.
    pub frontier_model: Option<ModelConfig>,
    /// Directory that holds the submission buffer.
    pub data_dir: PathBuf,
    /// HTTPS origin image links must point to; image links are rejected while it is absent.
    pub cdn_origin: Option<String>,
    /// Number of buffered submissions after which uploads are refused.
    pub capacity: usize,
    /// New submissions accepted per minute across all uploaders.
    pub uploads_per_minute: u32,
    /// Reads of the published data set and the vocabulary answered per minute across all
    /// readers; 0 switches the ceiling off.
    pub reads_per_minute: u32,
    /// Web origins whose pages may call the API from a browser: `*` for any, or a
    /// comma-separated list of origins. No cross-origin headers are sent without it.
    pub cors_origins: Option<String>,
}

struct Shared {
    secret: Option<Vec<u8>>,
    moderator: Option<Vec<u8>>,
    general: Option<Vec<u8>>,
    reader: Option<Vec<u8>>,
    read_access: ReadAccess,
    moderation_view: ModerationView,
    cors: Cors,
    reads_per_minute: u32,
    /// The minute being counted and the reads answered in it.
    reads: Mutex<(u64, u32)>,
    micro: Option<models::Model>,
    frontier: Option<models::Model>,
    /// Submissions waiting for the automatic micro stage; absent without a micro model.
    micro_queue: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    cdn: Option<model::CdnOrigin>,
    rules: checks::Rules,
    store: Mutex<Store>,
    /// What the list endpoints read; follows the decisions and withdrawals in the store.
    published: Mutex<published::Index>,
}

/// Refuses access settings that cannot work or that give one value two roles.
fn secrets(config: &Config) -> Result<(), String> {
    let secrets = [
        ("upload secret", &config.upload_secret),
        ("moderator secret", &config.moderator_secret),
        ("access token", &config.access_token),
        ("read token", &config.read_token),
    ];
    if config.read_token.is_some() && config.read_access == ReadAccess::Public {
        return Err(
            "A read token has no effect while reading is public; set read access to \"token\" or remove it"
                .to_owned(),
        );
    }
    if config.upload_secret.is_none() && config.access_token.is_none() {
        return Err("Set an upload secret or an access token".to_owned());
    }
    for (index, (name, secret)) in secrets.iter().enumerate() {
        let Some(secret) = secret else { continue };
        if secret.len() < MIN_SECRET_BYTES {
            return Err(format!(
                "The {name} needs at least {MIN_SECRET_BYTES} bytes"
            ));
        }
        for (other, earlier) in &secrets[..index] {
            if earlier.as_ref() == Some(secret) {
                return Err(format!(
                    "The {name} must differ from the {other}; one token for everything is the access token alone"
                ));
            }
        }
    }
    Ok(())
}

/// Builds the HTTP API.
///
/// # Errors
/// Returns an operator-facing message when neither an upload secret nor an access token is
/// set, a secret is too short, two secrets are equal, the CDN origin is not a
/// plain HTTPS origin, the data directory cannot be prepared or the embedded reference data
/// cannot be read.
pub fn router(config: Config) -> Result<Router, String> {
    secrets(&config)?;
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
        .published(&mut |record, decision, live| index.insert(&rules, record, decision, live))
        .map_err(|e| format!("Cannot read the decisions: {e}"))?;
    let micro = config
        .micro_model
        .map(|model| models::Model::new(model, "micro"))
        .transpose()?;
    let frontier = config
        .frontier_model
        .map(|model| models::Model::new(model, "frontier"))
        .transpose()?;
    // The automatic stage needs a runtime to work in; without one (or without a micro model)
    // a moderator can still ask for a run.
    let waiting = store.undecided();
    let worker = micro
        .as_ref()
        .and_then(|_| tokio::runtime::Handle::try_current().ok())
        .map(|runtime| (runtime, tokio::sync::mpsc::unbounded_channel()));
    let (micro_queue, start) = match worker {
        Some((runtime, (sender, receiver))) => (Some(sender), Some((runtime, receiver))),
        None => (None, None),
    };
    let shared = Arc::new(Shared {
        cors: Cors::parse(config.cors_origins.as_deref())?,
        reads_per_minute: config.reads_per_minute,
        reads: Mutex::new((0, 0)),
        micro,
        frontier,
        micro_queue,
        secret: config.upload_secret.map(String::into_bytes),
        moderator: config.moderator_secret.map(String::into_bytes),
        general: config.access_token.map(String::into_bytes),
        reader: config.read_token.map(String::into_bytes),
        read_access: config.read_access,
        moderation_view: config.moderation_view,
        cdn,
        rules,
        store: Mutex::new(store),
        published: Mutex::new(index),
    });
    if let Some((runtime, receiver)) = start {
        runtime.spawn(models::worker(Arc::downgrade(&shared), receiver));
        for id in waiting {
            shared.enqueue(&id);
        }
    }
    Ok(routes(shared))
}

/// One file of the viewer. It loads only its own script and style and talks only to this
/// origin, so the scripts of other sites cannot run in it and it cannot be framed.
fn page(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
                 base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

fn routes(shared: Arc<Shared>) -> Router {
    Router::new()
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
        .route("/", get(|| async { Redirect::temporary("/ui") }))
        .route(
            "/ui",
            get(|| async {
                page(
                    "text/html; charset=utf-8",
                    include_str!("../web/index.html"),
                )
            }),
        )
        .route(
            "/ui/app.js",
            get(|| async {
                page(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/ui/app.css",
            get(|| async { page("text/css; charset=utf-8", include_str!("../web/app.css")) }),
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
        .route("/v1/moderation/stats", get(moderation::stats))
        .route("/v1/moderation/submissions/{id}", get(moderation::read))
        .route(
            "/v1/moderation/submissions/{id}/decision",
            post(moderation::decide),
        )
        .route(
            "/v1/moderation/submissions/{id}/model-checks",
            post(moderation::model_check),
        )
        .route(
            "/v1/moderation/submissions/{id}/withdrawal",
            post(moderation::withdraw),
        )
        .route(
            "/v1/recipes",
            get(
                |State(s): State<Arc<Shared>>, h: HeaderMap, Query(q)| async move {
                    published::list(&s, &h, Kind::Recipe, q)
                },
            ),
        )
        .route(
            "/v1/recipes/{id}",
            get(|s, h, p, q| published::read(s, h, p, q, Kind::Recipe)),
        )
        .route(
            "/v1/ingredients",
            get(
                |State(s): State<Arc<Shared>>, h: HeaderMap, Query(q)| async move {
                    published::list(&s, &h, Kind::Ingredient, q)
                },
            ),
        )
        .route(
            "/v1/ingredients/{id}",
            get(|s, h, p, q| published::read(s, h, p, q, Kind::Ingredient)),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(axum::middleware::from_fn_with_state(shared.clone(), cors))
        .with_state(shared)
}

impl Shared {
    /// Hands a submission to the automatic micro stage, if there is one.
    fn enqueue(&self, id: &str) {
        if let Some(queue) = &self.micro_queue {
            // A closed queue only means the worker is gone; the upload itself is stored.
            let _ = queue.send(id.to_owned());
        }
    }
}

fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

/// Whether the request presents one of the given secrets. Every configured secret is
/// compared, so the time taken does not tell which one matched.
fn bearer(headers: &HeaderMap, secrets: &[&Option<Vec<u8>>]) -> bool {
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "))
    else {
        return false;
    };
    secrets
        .iter()
        .filter_map(|secret| secret.as_deref())
        .fold(false, |found, secret| {
            found | bool::from(token.ct_eq(secret))
        })
}

fn admitted(shared: &Shared, headers: &HeaderMap) -> bool {
    bearer(headers, &[&shared.secret, &shared.general])
}

/// The response that turns a reader of the published data set or the vocabulary away, or
/// `None`.
fn unread(shared: &Shared, headers: &HeaderMap) -> Option<Response> {
    let allowed = shared.read_access == ReadAccess::Public
        || bearer(
            headers,
            &[
                &shared.secret,
                &shared.moderator,
                &shared.general,
                &shared.reader,
            ],
        );
    if !allowed {
        return Some(challenge(
            "access_token_required",
            "This service is not public: send a token as \"Authorization: Bearer <token>\"",
        ));
    }
    // One ceiling for all readers: it protects the service, it does not share it fairly.
    if shared.reads_per_minute > 0 {
        let minute = now() / 60;
        let mut reads = shared.reads.lock().ok()?;
        if reads.0 != minute {
            *reads = (minute, 0);
        }
        if reads.1 >= shared.reads_per_minute {
            let mut response = problem(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_reads",
                "Too many reads right now; try again in a minute",
            );
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            return Some(response);
        }
        reads.1 += 1;
    }
    None
}

/// Which web origins may call the API from a browser.
enum Cors {
    Off,
    Any,
    Origins(Vec<String>),
}

impl Cors {
    fn parse(setting: Option<&str>) -> Result<Self, String> {
        match setting.map(str::trim) {
            None | Some("") => Ok(Self::Off),
            Some("*") => Ok(Self::Any),
            Some(list) => list
                .split(',')
                .map(|origin| {
                    let origin = origin.trim();
                    // An origin is scheme, host and port: what a browser sends, no path.
                    url::Url::parse(origin)
                        .ok()
                        .filter(|url| {
                            matches!(url.scheme(), "http" | "https")
                                && url.origin().ascii_serialization() == origin
                        })
                        .map(|_| origin.to_owned())
                        .ok_or_else(|| {
                            format!(
                                "CORS origin \"{origin}\" is not an origin like https://app.example"
                            )
                        })
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Self::Origins),
        }
    }

    /// The value of `Access-Control-Allow-Origin` for a request from this origin, if allowed.
    fn allow(&self, origin: &HeaderValue) -> Option<HeaderValue> {
        match self {
            Self::Off => None,
            Self::Any => Some(HeaderValue::from_static("*")),
            Self::Origins(origins) => origins
                .iter()
                .any(|allowed| allowed.as_bytes() == origin.as_bytes())
                .then(|| origin.clone()),
        }
    }
}

/// Lets pages of the configured origins call the API. Tokens travel in the `Authorization`
/// header, never in cookies, so no credentials mode is offered.
async fn cors(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let allowed = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|origin| shared.cors.allow(origin));
    let preflight = request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut response = if preflight && allowed.is_some() {
        let mut response = StatusCode::NO_CONTENT.into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type, idempotency-key"),
        );
        headers.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
        response
    } else {
        next.run(request).await
    };
    if let Some(origin) = allowed {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("retry-after"),
        );
        if matches!(shared.cors, Cors::Origins(_)) {
            headers.append(header::VARY, HeaderValue::from_static("origin"));
        }
    }
    response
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
        "Send the upload secret or the access token as \"Authorization: Bearer <secret>\"",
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

/// The public id and revision number under which a submission is published, if it is.
fn located(shared: &Shared, record: &Record) -> Option<(String, usize)> {
    shared
        .published
        .lock()
        .ok()?
        .locate(record.kind, &record.id)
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
    match with_store(shared.clone(), move |store| {
        store.submit(kind, &key, &original, now)
    })
    .await
    {
        Ok(Outcome::Created(record)) => {
            if kind == Kind::Recipe {
                shared.enqueue(&record.id);
            }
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
    match with_store(shared.clone(), move |store| store.get(&id)).await {
        Ok(entry) => {
            let Ok(content) = serde_json::from_str::<Value>(&entry.record.original) else {
                return storage(&store::Error::Storage);
            };
            let mut body = summary(&entry.record);
            body["content"] = content;
            if let Some((public, revision)) = located(&shared, &entry.record) {
                body["published"] = json!(public);
                body["revision"] = json!(revision);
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
    // The vocabulary explains the tags of published items, so it is read like them.
    if let Some(response) = unread(&shared, &headers) {
        return response;
    }
    Json(shared.rules.vocabulary()).into_response()
}
