//! Household link to the shared recipe service (F44, ADR 0053): the tokens stay on this
//! server, a cook uploads a recipe after seeing exactly what is sent, and the household owner
//! moderates. Nothing here decides anything; every decision is the recipe service's.
use super::{App, Failure, Shared, input, library, reply, user};
use crate::membership::Role;
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::OnceLock,
    time::Duration,
};

/// The customer's public recipe service; `MEALSHOP_INTERDATA_URL` names another one.
pub(super) const DEFAULT_URL: &str = "https://mealshoprecipes.luehr.dev";
const MAX_UPLOADS: usize = 500;
const SHOWN_UPLOADS: usize = 25;
const MAX_ANSWER_BYTES: usize = 2_097_152;

/// Accepts an HTTPS origin, or plain HTTP on the loopback interface for local development.
pub(super) fn service_url(value: &str) -> Result<reqwest::Url, String> {
    let invalid = || {
        "MEALSHOP_INTERDATA_URL must be an HTTPS origin without path, credentials, query or \
         fragment (plain HTTP only for localhost)"
            .to_owned()
    };
    let url = reqwest::Url::parse(value).map_err(|_| invalid())?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(url.scheme() == "https" || (url.scheme() == "http" && local))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/households/{id}/interdata", get(view))
        .route("/api/households/{id}/interdata/tokens", put(configure))
        .route(
            "/api/households/{id}/interdata/recipes/{recipe}/{revision}",
            get(preview),
        )
        .route(
            "/api/households/{id}/interdata/uploads",
            get(uploads).post(upload),
        )
        .route(
            "/api/households/{id}/interdata/uploads/{submission}/checks",
            get(checks),
        )
        .route("/api/households/{id}/interdata/published", get(published))
        .route(
            "/api/households/{id}/interdata/published/{item}",
            get(published_item),
        )
        .route(
            "/api/households/{id}/interdata/moderation/{*rest}",
            get(moderate).post(moderate),
        )
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    recipe_id: String,
    revision: u64,
    title: String,
    /// Replay key, stored before the first attempt so that a retry cannot upload twice.
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    submission: Option<String>,
}
impl Upload {
    /// What a member sees of an upload; the replay key stays on the server.
    fn shown(&self) -> Value {
        json!({"recipe_id": self.recipe_id, "revision": self.revision, "title": self.title,
            "submission": self.submission})
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    upload_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moderator_token: Option<String>,
    #[serde(default)]
    uploads: Vec<Upload>,
}

fn path(app: &App, home: &str) -> PathBuf {
    app.config.directory.join(home).join("interdata.json")
}
fn load(app: &App, home: &str) -> Result<Link, &'static str> {
    let path = path(app, home);
    if !path.exists() {
        return Ok(Link {
            schema_version: 1,
            ..Link::default()
        });
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .map_err(|_| "interdata_storage_failed")?
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "interdata_storage_failed")?;
    let link: Link = serde_json::from_slice(&bytes).map_err(|_| "interdata_storage_failed")?;
    if bytes.len() > 1_048_576 || link.schema_version != 1 {
        return Err("interdata_storage_failed");
    }
    Ok(link)
}
fn save(app: &App, home: &str, link: &Link) -> Result<(), &'static str> {
    let target = path(app, home);
    let pending = target.with_file_name(".interdata.pending");
    let bytes = serde_json::to_vec(link).map_err(|_| "interdata_storage_failed")?;
    let persist = || -> std::io::Result<()> {
        // A household that has not stored a recipe yet has no directory.
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&pending)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&pending, &target)
    };
    persist().map_err(|_| "interdata_storage_failed")
}
/// Reads the household's link, lets `action` change it and stores it when `action` says so.
async fn with_link<T: Send + 'static>(
    app: Shared,
    home: String,
    action: impl FnOnce(&mut Link) -> Result<(T, bool), &'static str> + Send + 'static,
) -> Result<T, Failure> {
    let outcome = tokio::task::spawn_blocking(move || {
        let _guard = app
            .interdata
            .lock()
            .map_err(|_| "interdata_storage_failed")?;
        let mut link = load(&app, &home)?;
        let (value, changed) = action(&mut link)?;
        if changed {
            save(&app, &home, &link)?;
        }
        Ok::<_, &'static str>(value)
    })
    .await
    .map_err(|_| "interdata_storage_failed")
    .and_then(|result| result);
    outcome.map_err(|code| {
        Failure(
            if code == "interdata_storage_failed" {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            },
            code,
        )
    })
}

/// The caller's role in the household, once the service link is available at all.
fn member(app: &App, request: &Request, home: &str) -> Result<Role, Failure> {
    let actor = user(app, request)?;
    if app.config.interdata.is_none() {
        return Err(Failure(StatusCode::UNPROCESSABLE_ENTITY, "requires_server"));
    }
    app.membership
        .lock()
        .map_err(|_| Failure(StatusCode::SERVICE_UNAVAILABLE, "membership_storage_failed"))?
        .role(home, &actor)
        .ok_or(Failure(StatusCode::FORBIDDEN, "household_access_denied"))
}
fn writer(app: &App, request: &Request, home: &str) -> Result<(), Failure> {
    if member(app, request, home)? == Role::Reader {
        return Err(Failure(StatusCode::FORBIDDEN, "household_read_only"));
    }
    Ok(())
}
fn owner(app: &App, request: &Request, home: &str) -> Result<(), Failure> {
    if member(app, request, home)? != Role::Owner {
        return Err(Failure(StatusCode::FORBIDDEN, "interdata_owner_required"));
    }
    Ok(())
}
fn answer(value: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

async fn view(State(app): State<Shared>, Path(home): Path<String>, request: Request) -> Response {
    let role = match member(&app, &request, &home) {
        Ok(role) => role,
        Err(failure) => return failure.into_response(),
    };
    let service = app
        .config
        .interdata
        .as_ref()
        .map(|url| url.as_str().trim_end_matches('/').to_owned());
    match with_link(app, home, |link| Ok((link.clone(), false))).await {
        Ok(link) => answer(json!({
            "service": service,
            "owner": role == Role::Owner,
            "writer": role != Role::Reader,
            "upload_ready": link.upload_token.is_some(),
            "moderation_ready": link.moderator_token.is_some(),
        })),
        Err(failure) => failure.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tokens {
    /// Absent keeps the stored token, an empty string removes it.
    #[serde(default)]
    upload_token: Option<String>,
    #[serde(default)]
    moderator_token: Option<String>,
}
/// The recipe service wants at least 32 bytes; anything a header cannot carry is refused.
fn token(value: &str) -> bool {
    (32..=200).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
}
async fn configure(
    State(app): State<Shared>,
    Path(home): Path<String>,
    request: Request,
) -> Response {
    if let Err(failure) = owner(&app, &request, &home) {
        return failure.into_response();
    }
    let tokens: Tokens = match input(request).await {
        Ok(tokens) => tokens,
        Err(failure) => return failure.into_response(),
    };
    if [&tokens.upload_token, &tokens.moderator_token]
        .into_iter()
        .flatten()
        .any(|value| !value.is_empty() && !token(value))
    {
        return reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_token_invalid");
    }
    let stored = with_link(app, home, move |link| {
        for (slot, value) in [
            (&mut link.upload_token, tokens.upload_token),
            (&mut link.moderator_token, tokens.moderator_token),
        ] {
            if let Some(value) = value {
                *slot = (!value.is_empty()).then_some(value);
            }
        }
        Ok((
            json!({"upload_ready": link.upload_token.is_some(),
                "moderation_ready": link.moderator_token.is_some()}),
            true,
        ))
    })
    .await;
    match stored {
        Ok(value) => answer(value),
        Err(failure) => failure.into_response(),
    }
}

fn catalogue_ids() -> &'static BTreeSet<String> {
    static IDS: OnceLock<BTreeSet<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        serde_json::from_str::<Value>(include_str!("../../data/catalogue.json"))
            .ok()
            .and_then(|catalogue| {
                Some(
                    catalogue["ingredients"]
                        .as_array()?
                        .iter()
                        .filter_map(|ingredient| ingredient["id"].as_str().map(str::to_owned))
                        .collect(),
                )
            })
            .unwrap_or_default()
    })
}
/// The decimal spelling the recipe service accepts: no leading zeros.
fn decimal(amount: &str) -> String {
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    if fraction.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{fraction}")
    }
}
fn unit_text(unit: &str, language: &str) -> &'static str {
    match (unit, language) {
        ("g", _) => "g",
        ("kg", _) => "kg",
        ("ml", _) => "ml",
        ("l", _) => "l",
        ("tsp", "de") => "TL",
        ("tbsp", "de") => "EL",
        ("piece", "de") => "Stück",
        ("tsp", _) => "tsp",
        ("tbsp", _) => "tbsp",
        _ => "piece",
    }
}
/// Turns one household recipe revision into the upload the recipe service expects. Nothing is
/// converted or estimated: a line keeps the quantity the cook entered, and only ingredients
/// of the shared catalogue are named by id.
pub(super) fn content(detail: &Value) -> Result<Value, &'static str> {
    let imported =
        |origin: &Value| matches!(origin["kind"].as_str(), Some("imported" | "captured"));
    let recipe = &detail["recipe"];
    if imported(&detail["sharing_origin"]) || imported(&recipe["origin"]) {
        return Err("interdata_source_only");
    }
    let language = recipe["language"].as_str().unwrap_or("en");
    let lines = recipe["lines"]
        .as_array()
        .ok_or("interdata_recipe_invalid")?;
    let shown = detail["display_lines"]
        .as_array()
        .ok_or("interdata_recipe_invalid")?;
    let mut ingredients = Vec::new();
    for (line, shown) in lines.iter().zip(shown) {
        if !line["prepared_part"].is_null() {
            continue;
        }
        let id = line["ingredient_id"]
            .as_str()
            .ok_or("interdata_recipe_invalid")?;
        let name = shown["translations"][language]["name"]
            .as_str()
            .or_else(|| shown["name"].as_str())
            .unwrap_or(id);
        let quantity = match (line["quantity"].as_object(), line["grams"].as_str()) {
            (Some(quantity), _) => quantity["amount"]
                .as_str()
                .zip(quantity["unit"].as_str())
                .map(|(amount, unit)| (decimal(amount), unit.to_owned())),
            (None, Some(grams)) => Some((decimal(grams), "g".to_owned())),
            (None, None) => None,
        };
        let mut entry = json!({});
        if catalogue_ids().contains(id) {
            entry["ingredient_id"] = json!(id);
        }
        entry["text"] = match &quantity {
            Some((amount, unit)) => {
                json!(format!("{amount} {} {name}", unit_text(unit, language)))
            }
            None => json!(name),
        };
        if let Some((amount, unit)) = quantity {
            entry["amount"] = json!(amount);
            entry["unit"] = json!(unit);
        }
        ingredients.push(entry);
    }
    if ingredients.is_empty() {
        return Err("interdata_recipe_invalid");
    }
    let parts = recipe["parts"].as_array().cloned().unwrap_or_default();
    let steps: Vec<Value> = recipe["steps"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| {
            let mut entry = json!({"text": step["instruction"]});
            let section = parts
                .iter()
                .find(|part| !step["part_id"].is_null() && part["id"] == step["part_id"])
                .and_then(|part| part["name"].as_str());
            if let Some(section) = section {
                entry["section"] = json!(section);
            }
            entry
        })
        .collect();
    let mut upload = json!({
        "license": "CC0-1.0",
        "title": recipe["title"],
        "language": language,
        "ingredients": ingredients,
    });
    if recipe["author"].as_str().is_some_and(|a| !a.is_empty()) {
        upload["author"] = recipe["author"].clone();
    }
    if recipe["servings"].as_u64().is_some_and(|s| s > 0) {
        upload["servings"] = recipe["servings"].clone();
    }
    if !steps.is_empty() {
        upload["steps"] = json!(steps);
    }
    Ok(upload)
}
async fn prepared(
    app: &Shared,
    home: &str,
    recipe_id: String,
    revision: u64,
) -> Result<Value, Failure> {
    let reference = crate::library::RecipeRef {
        recipe_id,
        revision,
    };
    let detail = library::source(app.clone(), home.to_owned(), &reference)
        .await
        .map_err(|_| Failure(StatusCode::NOT_FOUND, "interdata_recipe_not_found"))?;
    content(&detail).map_err(|code| Failure(StatusCode::UNPROCESSABLE_ENTITY, code))
}
async fn preview(
    State(app): State<Shared>,
    Path((home, recipe, revision)): Path<(String, String, u64)>,
    request: Request,
) -> Response {
    if let Err(failure) = writer(&app, &request, &home) {
        return failure.into_response();
    }
    let content = match prepared(&app, &home, recipe.clone(), revision).await {
        Ok(content) => content,
        Err(failure) => return failure.into_response(),
    };
    let found = with_link(app, home, move |link| {
        let submission = link
            .uploads
            .iter()
            .find(|u| u.recipe_id == recipe && u.revision == revision)
            .and_then(|u| u.submission.clone());
        Ok(((submission, link.upload_token.is_some()), false))
    })
    .await;
    match found {
        Ok((submission, ready)) => {
            answer(json!({"content": content, "submission": submission, "upload_ready": ready}))
        }
        Err(failure) => failure.into_response(),
    }
}

fn new_key() -> Result<String, &'static str> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|_| "interdata_storage_failed")?;
    let mut key = String::from("mealshop-");
    for byte in bytes {
        write!(&mut key, "{byte:02x}").map_err(|_| "interdata_storage_failed")?;
    }
    Ok(key)
}
fn submission_id(id: &str) -> bool {
    id.strip_prefix("sub-")
        .is_some_and(|hex| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// One request to the recipe service. The token travels only in the header and is never
/// logged; redirects are not followed.
async fn call(
    app: &App,
    method: Method,
    path: &str,
    token: &str,
    body: Option<&Value>,
    key: Option<&str>,
    patient: bool,
) -> Result<(StatusCode, Value), Failure> {
    let unreachable = || Failure(StatusCode::BAD_GATEWAY, "interdata_unreachable");
    let base = app
        .config
        .interdata
        .as_ref()
        .ok_or(Failure(StatusCode::UNPROCESSABLE_ENTITY, "requires_server"))?;
    let url = base.join(path).map_err(|_| unreachable())?;
    let mut request = app
        .client
        .request(method, url)
        .header(header::ACCEPT, "application/json");
    // Reading the published recipes needs no token unless the operator limits it.
    if !token.is_empty() {
        request = request.bearer_auth(token);
    }
    if patient {
        // A model check waits for the model the operator configured.
        request = request.timeout(Duration::from_secs(90));
    }
    if let Some(key) = key {
        request = request.header("Idempotency-Key", key);
    }
    if let Some(body) = body {
        request = request.json(body);
    }
    let mut response = request.send().await.map_err(|_| unreachable())?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unreachable())? {
        if bytes.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(Failure(StatusCode::BAD_GATEWAY, "interdata_answer_invalid"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let value = serde_json::from_slice(&bytes)
        .map_err(|_| Failure(StatusCode::BAD_GATEWAY, "interdata_answer_invalid"))?;
    Ok((status, value))
}
/// Passes an answer of the recipe service on. Its error codes keep their meaning under an
/// `interdata_` prefix; a refused token is reported as such, not as a Nextcloud sign-in problem.
fn relay(status: StatusCode, value: Value) -> Response {
    if status.is_success() {
        return answer(value);
    }
    let code = value
        .pointer("/error/code")
        .and_then(Value::as_str)
        .filter(|code| {
            code.len() <= 60 && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .unwrap_or("failed");
    match status.as_u16() {
        401 | 403 => reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_token_rejected"),
        404 | 409 | 410 | 422 | 429 => reply(status, &format!("interdata_{code}")),
        503 if code == "model_not_configured" => reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "interdata_model_not_configured",
        ),
        _ => reply(StatusCode::BAD_GATEWAY, &format!("interdata_{code}")),
    }
}
fn missing(code: &'static str) -> Failure {
    Failure(StatusCode::UNPROCESSABLE_ENTITY, code)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Share {
    recipe_id: String,
    revision: u64,
    /// The cook's confirmation of the public-domain dedication; never assumed.
    dedicate: bool,
}
async fn upload(State(app): State<Shared>, Path(home): Path<String>, request: Request) -> Response {
    if let Err(failure) = writer(&app, &request, &home) {
        return failure.into_response();
    }
    let share: Share = match input(request).await {
        Ok(share) => share,
        Err(failure) => return failure.into_response(),
    };
    if !share.dedicate {
        return reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "interdata_dedication_required",
        );
    }
    match send(app, home, share).await {
        Ok(response) => response,
        Err(failure) => failure.into_response(),
    }
}
async fn send(app: Shared, home: String, share: Share) -> Result<Response, Failure> {
    let content = prepared(&app, &home, share.recipe_id.clone(), share.revision).await?;
    let title = content["title"].as_str().unwrap_or_default().to_owned();
    let (recipe_id, revision) = (share.recipe_id, share.revision);
    let wanted = recipe_id.clone();
    let (token, record) = with_link(app.clone(), home.clone(), move |link| {
        let token = link
            .upload_token
            .clone()
            .ok_or("interdata_upload_token_missing")?;
        if let Some(known) = link
            .uploads
            .iter()
            .find(|u| u.recipe_id == wanted && u.revision == revision)
        {
            return Ok(((token, known.clone()), false));
        }
        let record = Upload {
            recipe_id: wanted,
            revision,
            title,
            key: new_key()?,
            submission: None,
        };
        link.uploads.push(record.clone());
        if link.uploads.len() > MAX_UPLOADS {
            link.uploads.remove(0);
        }
        Ok(((token, record), true))
    })
    .await?;
    if record.submission.is_some() {
        return Ok(answer(json!({"upload": record.shown(), "repeated": true})));
    }
    let (status, value) = call(
        &app,
        Method::POST,
        "v1/submissions/recipes",
        &token,
        Some(&content),
        Some(&record.key),
        false,
    )
    .await?;
    let Some(id) = value["id"]
        .as_str()
        .filter(|id| status.is_success() && submission_id(id))
        .map(str::to_owned)
    else {
        return Ok(if status.is_success() {
            reply(StatusCode::BAD_GATEWAY, "interdata_answer_invalid")
        } else {
            relay(status, value)
        });
    };
    let stored = with_link(app, home, move |link| {
        let record = link
            .uploads
            .iter_mut()
            .find(|u| u.recipe_id == recipe_id && u.revision == revision)
            .ok_or("interdata_storage_failed")?;
        record.submission = Some(id);
        Ok((record.clone(), true))
    })
    .await?;
    Ok(answer(json!({"upload": stored.shown(), "repeated": false})))
}

/// The household's newest uploads with what the recipe service says about each.
async fn uploads(
    State(app): State<Shared>,
    Path(home): Path<String>,
    request: Request,
) -> Response {
    if let Err(failure) = member(&app, &request, &home) {
        return failure.into_response();
    }
    let (token, records) = match with_link(app.clone(), home, |link| {
        let newest: Vec<Upload> = link
            .uploads
            .iter()
            .rev()
            .take(SHOWN_UPLOADS)
            .cloned()
            .collect();
        Ok(((link.upload_token.clone(), newest), false))
    })
    .await
    {
        Ok(found) => found,
        Err(failure) => return failure.into_response(),
    };
    let mut reachable = token.is_some();
    let mut rows = Vec::new();
    for record in records {
        let mut row = json!({"recipe_id": record.recipe_id, "revision": record.revision,
            "title": record.title, "submission": record.submission, "state": Value::Null});
        if let (true, Some(token), Some(id)) = (reachable, &token, &record.submission) {
            let path = format!("v1/submissions/{id}");
            match call(&app, Method::GET, &path, token, None, None, false).await {
                Ok((status, value)) if status.is_success() => {
                    let mut state = json!({});
                    for field in [
                        "status",
                        "received_at",
                        "decided_at",
                        "reason",
                        "published",
                        "revision",
                        "withdrawn_at",
                        "withdrawal_reason",
                    ] {
                        if !value[field].is_null() {
                            state[field] = value[field].clone();
                        }
                    }
                    row["state"] = state;
                }
                // One failed lookup is not repeated for every row.
                _ => reachable = false,
            }
        }
        rows.push(row);
    }
    answer(json!({"uploads": rows, "reachable": reachable}))
}

async fn checks(
    State(app): State<Shared>,
    Path((home, submission)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(failure) = member(&app, &request, &home) {
        return failure.into_response();
    }
    let wanted = submission.clone();
    let token = with_link(app.clone(), home, move |link| {
        if !link
            .uploads
            .iter()
            .any(|u| u.submission.as_deref() == Some(wanted.as_str()))
        {
            return Err("interdata_upload_unknown");
        }
        Ok((link.upload_token.clone(), false))
    })
    .await;
    let token = match token {
        Ok(Some(token)) => token,
        Ok(None) => return missing("interdata_upload_token_missing").into_response(),
        Err(failure) => return failure.into_response(),
    };
    let path = format!("v1/submissions/{submission}/checks");
    match call(&app, Method::GET, &path, &token, None, None, false).await {
        Ok((status, value)) => relay(status, value),
        Err(failure) => failure.into_response(),
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Accept,
    Reject,
    Return,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ruling {
    decision: Verdict,
    reviewer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Withdrawal {
    reviewer: String,
    reason: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Micro,
    Frontier,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ModelCheck {
    stage: Stage,
    reviewer: String,
}
/// The part of the moderation API the app offers; everything else is not forwarded.
enum Action {
    Read(String),
    Decide(String),
    Withdraw(String),
    Model(String),
}
fn action(method: &Method, rest: &str, query: Option<&str>) -> Option<Action> {
    let parts: Vec<&str> = rest.split('/').collect();
    let known = |id: &str| submission_id(id);
    match (method.as_str(), parts.as_slice()) {
        ("GET", ["queue"]) => {
            let query = query.unwrap_or_default();
            // Only the three documented filters, spelled with harmless characters.
            let plain = query
                .split('&')
                .filter(|pair| !pair.is_empty())
                .all(|pair| {
                    pair.split_once('=').is_some_and(|(name, value)| {
                        matches!(name, "kind" | "limit" | "after")
                            && value.len() <= 40
                            && value
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    })
                });
            plain.then(|| Action::Read(format!("v1/moderation/queue?{query}")))
        }
        ("GET", ["stats"]) => Some(Action::Read("v1/moderation/stats".to_owned())),
        ("GET", ["submissions", id]) if known(id) => {
            Some(Action::Read(format!("v1/moderation/submissions/{id}")))
        }
        ("POST", ["submissions", id, "decision"]) if known(id) => Some(Action::Decide(format!(
            "v1/moderation/submissions/{id}/decision"
        ))),
        ("POST", ["submissions", id, "withdrawal"]) if known(id) => Some(Action::Withdraw(
            format!("v1/moderation/submissions/{id}/withdrawal"),
        )),
        ("POST", ["submissions", id, "model-checks"]) if known(id) => Some(Action::Model(format!(
            "v1/moderation/submissions/{id}/model-checks"
        ))),
        _ => None,
    }
}
async fn body<T: serde::de::DeserializeOwned + Serialize>(
    request: Request,
) -> Result<Value, Failure> {
    let parsed: T = input(request).await?;
    serde_json::to_value(parsed).map_err(|_| Failure(StatusCode::BAD_REQUEST, "invalid_request"))
}
async fn moderate(
    State(app): State<Shared>,
    Path((home, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(failure) = owner(&app, &request, &home) {
        return failure.into_response();
    }
    let Some(action) = action(request.method(), &rest, request.uri().query()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = match with_link(app.clone(), home, |link| {
        Ok((link.moderator_token.clone(), false))
    })
    .await
    {
        Ok(Some(token)) => token,
        Ok(None) => return missing("interdata_moderator_token_missing").into_response(),
        Err(failure) => return failure.into_response(),
    };
    let (method, path, payload, patient) = match action {
        Action::Read(path) => (Method::GET, path, None, false),
        Action::Decide(path) => match body::<Ruling>(request).await {
            Ok(value) => (Method::POST, path, Some(value), false),
            Err(failure) => return failure.into_response(),
        },
        Action::Withdraw(path) => match body::<Withdrawal>(request).await {
            Ok(value) => (Method::POST, path, Some(value), false),
            Err(failure) => return failure.into_response(),
        },
        Action::Model(path) => match body::<ModelCheck>(request).await {
            Ok(value) => (Method::POST, path, Some(value), true),
            Err(failure) => return failure.into_response(),
        },
    };
    match call(&app, method, &path, &token, payload.as_ref(), None, patient).await {
        Ok((status, value)) => relay(status, value),
        Err(failure) => failure.into_response(),
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Browse {
    q: Option<String>,
    after: Option<String>,
    language: Option<String>,
}
/// Percent-encodes everything but unreserved characters, for one query value.
fn encoded(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
fn published_id(id: &str) -> bool {
    id.strip_prefix("rec-")
        .is_some_and(|hex| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}
/// The token to present for reading: the upload token when one is stored, else none.
async fn reading_token(app: &Shared, home: String) -> Result<String, Failure> {
    with_link(app.clone(), home, |link| {
        Ok((link.upload_token.clone().unwrap_or_default(), false))
    })
    .await
}
/// Published recipes of the recipe service, for a member who may add recipes to the household.
async fn published(
    State(app): State<Shared>,
    Path(home): Path<String>,
    query: Result<axum::extract::Query<Browse>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    if let Err(failure) = writer(&app, &request, &home) {
        return failure.into_response();
    }
    let Ok(axum::extract::Query(query)) = query else {
        return reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_query_invalid");
    };
    let mut path = String::from("v1/recipes?limit=20");
    if let Some(words) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        if words.len() > 100 || words.chars().any(char::is_control) {
            return reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_query_invalid");
        }
        let _ = write!(path, "&q={}", encoded(words));
    }
    if let Some(after) = query.after.as_deref().filter(|a| !a.is_empty()) {
        if after.len() > 64
            || !after
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_query_invalid");
        }
        let _ = write!(path, "&after={after}");
    }
    match query.language.as_deref() {
        None | Some("") => {}
        Some(language @ ("en" | "de")) => {
            let _ = write!(path, "&language={language}");
        }
        Some(_) => return reply(StatusCode::UNPROCESSABLE_ENTITY, "interdata_query_invalid"),
    }
    let token = match reading_token(&app, home).await {
        Ok(token) => token,
        Err(failure) => return failure.into_response(),
    };
    match call(&app, Method::GET, &path, &token, None, None, false).await {
        Ok((status, value)) => relay(status, value),
        Err(failure) => failure.into_response(),
    }
}
async fn published_item(
    State(app): State<Shared>,
    Path((home, item)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(failure) = writer(&app, &request, &home) {
        return failure.into_response();
    }
    if !published_id(&item) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let token = match reading_token(&app, home).await {
        Ok(token) => token,
        Err(failure) => return failure.into_response(),
    };
    let path = format!("v1/recipes/{item}");
    match call(&app, Method::GET, &path, &token, None, None, false).await {
        Ok((status, value)) => relay(status, value),
        Err(failure) => failure.into_response(),
    }
}
