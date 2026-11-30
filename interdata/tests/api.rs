//! Acceptance tests for F43 slices 1–4.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use mealshop_interdata::{
    Config, MAX_BODY_BYTES, ModelApi, ModelConfig, ModerationView, ReadAccess, router,
};
use serde_json::{Value, json};
use std::path::PathBuf;
use tower::ServiceExt;

const SECRET: &str = "test-secret-test-secret-test-secret";
const MODERATOR: &str = "moderator-secret-moderator-secret-x";

fn dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("interdata-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    path
}

fn app_in(data_dir: PathBuf, cdn: Option<&str>, capacity: usize, per_minute: u32) -> Router {
    router(Config {
        upload_secret: Some(SECRET.to_owned()),
        moderator_secret: Some(MODERATOR.to_owned()),
        access_token: None,
        read_access: ReadAccess::Public,
        read_token: None,
        moderation_view: ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir,
        cdn_origin: cdn.map(str::to_owned),
        capacity,
        uploads_per_minute: per_minute,
    })
    .unwrap()
}

fn app(name: &str) -> Router {
    app_in(dir(name), Some("https://cdn.example"), 100, 100)
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn upload(path: &str, key: &str, body: String) -> Request<Body> {
    Request::post(path)
        .header("authorization", format!("Bearer {SECRET}"))
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .body(Body::from(body))
        .unwrap()
}

async fn post(app: &Router, path: &str, key: &str, body: &Value) -> (StatusCode, Value) {
    send(app, upload(path, key, body.to_string())).await
}

fn recipe() -> Value {
    json!({
        "license": "CC0-1.0",
        "title": "Linsensuppe",
        "language": "de",
        "servings": 4,
        "ingredients": [
            {"text": "250 g rote Linsen", "ingredient_id": "red-lentils", "amount": "250", "unit": "g"},
            {"text": "1 Prise Salz"}
        ],
        "steps": [{"text": "Alles 20 Minuten kochen."}],
        "tags": ["vegan", "fatty-liver"],
        "image_links": [{"url": "https://cdn.example/r/1.jpg", "alt": "Suppe im Teller"}]
    })
}

type Change = Box<dyn Fn(&mut Value)>;

const RECIPES: &str = "/v1/submissions/recipes";
const INGREDIENTS: &str = "/v1/submissions/ingredients";
const KEY: &str = "0123456789abcdef-1";

fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn upload_is_buffered_unchanged_and_readable() {
    let app = app("buffered");
    // Unusual spacing and key order must survive: the original is kept as sent.
    let original = r#"{ "ingredients":[{"text":"1 Ei"}],   "title":"Ei", "license":"CC0-1.0" }"#;
    let (status, body) = send(&app, upload(RECIPES, KEY, original.to_owned())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["status"], "received");
    assert_eq!(body["kind"], "recipe");
    let id = body["id"].as_str().unwrap().to_owned();

    let stored = std::fs::read_to_string(
        dir_path("buffered")
            .join("submissions")
            .join(format!("{id}.json")),
    )
    .unwrap();
    let record: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(record["original"], original);

    let request = Request::get(format!("/v1/submissions/{id}"))
        .header("authorization", format!("Bearer {SECRET}"))
        .body(Body::empty())
        .unwrap();
    let (status, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["content"]["title"], "Ei");
    assert_eq!(body["status"], "received");
}

fn dir_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("interdata-{}-{name}", std::process::id()))
}

#[tokio::test]
async fn full_recipe_and_ingredient_are_accepted() {
    let app = app("full");
    let (status, _) = post(&app, RECIPES, KEY, &recipe()).await;
    assert_eq!(status, StatusCode::CREATED);
    let ingredient = json!({
        "name": "Red lentils",
        "aliases": ["Rote Linsen"],
        "category": "legumes",
        "source": {
            "name": "Example table", "url": "https://data.example/1", "record_id": "1",
            "version": "4.0", "retrieved_on": "2026-11-28", "license": "CC-BY-4.0"
        },
        "nutrients_per_100g": {"protein": {"amount": "23.9", "unit": "g"}},
        "tags": ["vegan"]
    });
    let (status, body) = post(&app, INGREDIENTS, "0123456789abcdef-2", &ingredient).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["kind"], "ingredient");
}

#[tokio::test]
async fn upload_needs_the_secret() {
    let app = app("secret");
    for authorization in [None, Some("Bearer wrong"), Some(SECRET)] {
        let mut request = Request::post(RECIPES)
            .header("content-type", "application/json")
            .header("idempotency-key", KEY);
        if let Some(value) = authorization {
            request = request.header("authorization", value);
        }
        let request = request.body(Body::from(recipe().to_string())).unwrap();
        let (status, body) = send(&app, request).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&body), "upload_secret_required");
    }
    let request = Request::get("/v1/submissions/sub-00000000000000000000000000000000")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, request).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn short_secret_and_bad_cdn_origin_refuse_to_start() {
    let config = |secret: &str, cdn: Option<&str>| Config {
        upload_secret: Some(secret.to_owned()),
        moderator_secret: None,
        access_token: None,
        read_access: ReadAccess::Public,
        read_token: None,
        moderation_view: ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir: dir("start"),
        cdn_origin: cdn.map(str::to_owned),
        capacity: 1,
        uploads_per_minute: 1,
    };
    assert!(router(config("short", None)).is_err());
    assert!(router(config(SECRET, Some("http://cdn.example"))).is_err());
}

#[tokio::test]
async fn replay_returns_the_same_submission_and_changed_body_conflicts() {
    let app = app("replay");
    let (_, first) = post(&app, RECIPES, KEY, &recipe()).await;
    let (status, again) = post(&app, RECIPES, KEY, &recipe()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["id"], first["id"]);

    let mut changed = recipe();
    changed["title"] = json!("Andere Suppe");
    let (status, body) = post(&app, RECIPES, KEY, &changed).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&body), "idempotency_conflict");
}

#[tokio::test]
async fn replay_survives_restart() {
    let data = dir("restart");
    let first = app_in(data.clone(), None, 100, 100);
    let body = json!({"license": "CC0-1.0", "title": "Ei", "ingredients": [{"text": "1 Ei"}]});
    let (_, created) = post(&first, RECIPES, KEY, &body).await;
    let second = app_in(data, None, 100, 100);
    let (status, again) = post(&second, RECIPES, KEY, &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["id"], created["id"]);
}

#[tokio::test]
async fn idempotency_key_is_required_and_safe() {
    let app = app("key");
    for key in [
        "short",
        "../../../../etc/passwd-0123",
        "has space 0123456789",
    ] {
        let (status, body) = post(&app, RECIPES, key, &recipe()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}");
        assert_eq!(code(&body), "idempotency_key_required");
    }
}

#[tokio::test]
async fn invalid_recipes_are_rejected_with_a_reason() {
    let app = app("invalid");
    let cases: Vec<(&str, Change)> = vec![
        ("invalid_recipe", Box::new(|r| r["title"] = json!("  "))),
        (
            "license_required",
            Box::new(|r| r["license"] = json!("CC-BY-4.0")),
        ),
        ("license_required", Box::new(|r| r["license"] = Value::Null)),
        (
            "invalid_ingredients",
            Box::new(|r| r["ingredients"] = json!([])),
        ),
        (
            "invalid_ingredients",
            Box::new(|r| r["ingredients"] = json!([{"amount": "1"}])),
        ),
        (
            "invalid_amount",
            Box::new(|r| r["ingredients"][0]["amount"] = json!("1/2")),
        ),
        (
            "invalid_json",
            Box::new(|r| r["ingredients"][0]["amount"] = json!(0.5)),
        ),
        ("invalid_json", Box::new(|r| r["surprise"] = json!(true))),
        (
            "invalid_tags",
            Box::new(|r| r["tags"] = json!(["Gut bei Fettleber"])),
        ),
        (
            "invalid_source_url",
            Box::new(|r| r["source_url"] = json!("http://example.org/r")),
        ),
        (
            "invalid_image_links",
            Box::new(|r| r["image_links"][0]["url"] = json!("https://evil.example/1.jpg")),
        ),
        (
            "invalid_image_links",
            Box::new(|r| r["image_links"][0]["url"] = json!("https://cdn.example.evil.test/1.jpg")),
        ),
    ];
    for (index, (expected, change)) in cases.iter().enumerate() {
        let mut body = recipe();
        change(&mut body);
        let key = format!("0123456789abcdef-{index}");
        let (status, answer) = post(&app, RECIPES, &key, &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "case {index}");
        assert_eq!(code(&answer), *expected, "case {index}");
        assert_ne!(answer["error"]["message"].as_str().unwrap(), "");
    }
    assert_eq!(
        std::fs::read_dir(dir_path("invalid").join("submissions"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn image_links_wait_for_a_cdn_origin() {
    let app = app_in(dir("nocdn"), None, 100, 100);
    let (status, body) = post(&app, RECIPES, KEY, &recipe()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code(&body), "image_links_unavailable");
}

#[tokio::test]
async fn ingredient_nutrients_need_a_source() {
    let app = app("ingredient");
    let body =
        json!({"name": "Mystery", "nutrients_per_100g": {"protein": {"amount": "1", "unit": "g"}}});
    let (status, answer) = post(&app, INGREDIENTS, KEY, &body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code(&answer), "nutrients_need_source");
    let (status, _) = post(&app, INGREDIENTS, KEY, &json!({"name": "Mystery"})).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn oversized_and_non_json_uploads_are_refused() {
    let app = app("bounds");
    let big = format!(r#"{{"title":"{}"}}"#, "a".repeat(MAX_BODY_BYTES));
    let (status, _) = send(&app, upload(RECIPES, KEY, big)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let request = Request::post(RECIPES)
        .header("authorization", format!("Bearer {SECRET}"))
        .header("content-type", "text/plain")
        .header("idempotency-key", KEY)
        .body(Body::from(recipe().to_string()))
        .unwrap();
    let (status, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(code(&body), "json_required");
}

#[tokio::test]
async fn rate_limit_and_capacity_refuse_new_uploads_but_not_replays() {
    let body = json!({"license": "CC0-1.0", "title": "Ei", "ingredients": [{"text": "1 Ei"}]});

    let limited = app_in(dir("rate"), None, 100, 1);
    assert_eq!(
        post(&limited, RECIPES, KEY, &body).await.0,
        StatusCode::CREATED
    );
    let (status, answer) = post(&limited, RECIPES, "0123456789abcdef-2", &body).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code(&answer), "too_many_uploads");
    assert_eq!(post(&limited, RECIPES, KEY, &body).await.0, StatusCode::OK);

    let full = app_in(dir("capacity"), None, 1, 100);
    assert_eq!(
        post(&full, RECIPES, KEY, &body).await.0,
        StatusCode::CREATED
    );
    let (status, answer) = post(&full, RECIPES, "0123456789abcdef-2", &body).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(code(&answer), "buffer_full");
}

#[tokio::test]
async fn unknown_submission_is_not_found() {
    let app = app("missing");
    for id in ["sub-00000000000000000000000000000000", "..%2Fkeys%2Fx"] {
        let request = Request::get(format!("/v1/submissions/{id}"))
            .header("authorization", format!("Bearer {SECRET}"))
            .body(Body::empty())
            .unwrap();
        let (status, body) = send(&app, request).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(code(&body), "submission_not_found");
    }
}

async fn get(app: &Router, path: &str, secret: bool) -> (StatusCode, Value) {
    let mut request = Request::get(path);
    if secret {
        request = request.header("authorization", format!("Bearer {SECRET}"));
    }
    send(app, request.body(Body::empty()).unwrap()).await
}

#[tokio::test]
async fn rule_report_is_read_per_submission_and_changes_nothing() {
    let app = app("checks");
    let (_, created) = post(&app, RECIPES, KEY, &recipe()).await;
    let id = created["id"].as_str().unwrap();
    let (status, report) = get(&app, &format!("/v1/submissions/{id}/checks"), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["id"], id);
    assert_eq!(report["stage"], "rules");
    assert_eq!(report["settled"], false);
    // The catalogue has no `red-lentils`; the declared id is reported, not replaced.
    assert_eq!(report["lines"][0]["ingredient"]["status"], "unknown_id");
    assert_eq!(report["lines"][0]["grams"], "250");
    assert_eq!(report["lines"][1]["ingredient"]["status"], "unmatched");
    let kinds: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "unknown_ingredient_id",
            "ingredient_unmatched",
            "nutrition_incomplete",
            "declared_tag_unconfirmed",
            "condition_tag_unverified"
        ]
    );
    let (_, stored) = get(&app, &format!("/v1/submissions/{id}"), true).await;
    assert_eq!(stored["status"], "received");
    assert_eq!(stored["content"], recipe());

    let (_, ingredient) = post(
        &app,
        INGREDIENTS,
        "0123456789abcdef-2",
        &json!({"name": "Olivenöl"}),
    )
    .await;
    let path = format!(
        "/v1/submissions/{}/checks",
        ingredient["id"].as_str().unwrap()
    );
    let (_, report) = get(&app, &path, true).await;
    assert_eq!(report["findings"][0]["kind"], "already_in_catalogue");
    assert_eq!(report.get("lines"), None);

    assert_eq!(get(&app, &path, false).await.0, StatusCode::UNAUTHORIZED);
    let missing = "/v1/submissions/sub-00000000000000000000000000000000/checks";
    assert_eq!(get(&app, missing, true).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tag_vocabulary_is_listed() {
    let app = app("tags");
    // The vocabulary explains published tags and is read like the published data set.
    let (status, body) = get(&app, "/v1/tags", false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["version"], "interdata-tags-3");
    let tags = body["tags"].as_array().unwrap();
    assert_eq!(tags.len(), 15);
    let hashimoto = tags.iter().find(|t| t["id"] == "hashimoto").unwrap();
    assert_eq!(hashimoto["class"], "condition");
    assert_eq!(hashimoto["translations"]["de"], "Hashimoto");
}

#[tokio::test]
async fn api_description_is_public_and_its_examples_are_accepted() {
    let app = app("openapi");
    let (status, doc) = send(
        &app,
        Request::get("/openapi.json").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut paths: Vec<&str> = doc["paths"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "/health",
            "/openapi.json",
            "/v1/ingredients",
            "/v1/ingredients/{id}",
            "/v1/moderation/queue",
            "/v1/moderation/stats",
            "/v1/moderation/submissions/{id}",
            "/v1/moderation/submissions/{id}/decision",
            "/v1/moderation/submissions/{id}/model-checks",
            "/v1/moderation/submissions/{id}/withdrawal",
            "/v1/recipes",
            "/v1/recipes/{id}",
            INGREDIENTS,
            RECIPES,
            "/v1/submissions/{id}",
            "/v1/submissions/{id}/checks",
            "/v1/tags"
        ]
    );
    let mut key = 0;
    for path in [RECIPES, INGREDIENTS] {
        let content = &doc["paths"][path]["post"]["requestBody"]["content"]["application/json"];
        for (name, example) in content["examples"].as_object().unwrap() {
            key += 1;
            let (status, body) = post(
                &app,
                path,
                &format!("openapi-example-{key:04}"),
                &example["value"],
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{path} {name}: {body}");
        }
    }
    assert_eq!(key, 3);

    let decisions = &doc["paths"]["/v1/moderation/submissions/{id}/decision"]["post"]["requestBody"]
        ["content"]["application/json"]["examples"];
    for (name, example) in decisions.as_object().unwrap() {
        key += 1;
        let id = submitted(
            &app,
            RECIPES,
            &format!("openapi-example-{key:04}"),
            &recipe(),
        )
        .await;
        let (status, body) = decide(&app, &id, &example["value"]).await;
        assert_eq!(status, StatusCode::CREATED, "decision {name}: {body}");
    }
    assert_eq!(key, 6);
}

async fn moderator(app: &Router, path: &str) -> (StatusCode, Value) {
    let request = Request::get(path)
        .header("authorization", format!("Bearer {MODERATOR}"))
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

async fn decide(app: &Router, id: &str, body: &Value) -> (StatusCode, Value) {
    let request = Request::post(format!("/v1/moderation/submissions/{id}/decision"))
        .header("authorization", format!("Bearer {MODERATOR}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn submitted(app: &Router, path: &str, key: &str, body: &Value) -> String {
    let (status, answer) = post(app, path, key, body).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    answer["id"].as_str().unwrap().to_owned()
}

fn kinds(report: &Value) -> Vec<&str> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"].as_str().unwrap())
        .collect()
}

const QUEUE: &str = "/v1/moderation/queue";
const NOBODY: &str = "sub-00000000000000000000000000000000";

#[tokio::test]
async fn moderation_needs_its_own_secret() {
    let app = app("moderator-secret");
    for secret in [None, Some(SECRET)] {
        let mut request = Request::get(QUEUE);
        if let Some(secret) = secret {
            request = request.header("authorization", format!("Bearer {secret}"));
        }
        let (status, body) = send(&app, request.body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&body), "moderator_secret_required");
    }
    // The moderator secret does not admit uploads.
    let request = Request::post(RECIPES)
        .header("authorization", format!("Bearer {MODERATOR}"))
        .header("content-type", "application/json")
        .header("idempotency-key", KEY)
        .body(Body::from(recipe().to_string()))
        .unwrap();
    assert_eq!(send(&app, request).await.0, StatusCode::UNAUTHORIZED);

    let config = |moderator: Option<&str>| Config {
        upload_secret: Some(SECRET.to_owned()),
        moderator_secret: moderator.map(str::to_owned),
        access_token: None,
        read_access: ReadAccess::Public,
        read_token: None,
        moderation_view: ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir: dir("moderator-start"),
        cdn_origin: None,
        capacity: 1,
        uploads_per_minute: 1,
    };
    assert!(router(config(Some("short"))).is_err());
    assert!(router(config(Some(SECRET))).is_err());
    let off = router(config(None)).unwrap();
    for path in [
        QUEUE.to_owned(),
        format!("/v1/moderation/submissions/{NOBODY}"),
    ] {
        let (status, body) = moderator(&off, &path).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(code(&body), "moderation_unavailable");
    }
}

#[tokio::test]
async fn queue_lists_undecided_submissions_with_their_open_findings() {
    let app = app("queue");
    let egg = json!({"license": "CC0-1.0", "title": "Ei", "ingredients": [{"text": "1 Ei"}]});
    let lentil = json!({"name": "Red lentils"});
    let mut ids = vec![
        submitted(&app, RECIPES, "queue-key-00000001", &recipe()).await,
        submitted(&app, RECIPES, "queue-key-00000002", &egg).await,
        submitted(&app, INGREDIENTS, "queue-key-00000003", &lentil).await,
    ];
    ids.sort();

    let (status, all) = moderator(&app, QUEUE).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["pending"], 3);
    assert_eq!(all["next"], Value::Null);
    let rows = all["submissions"].as_array().unwrap();
    let mut listed: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    listed.sort_unstable();
    assert_eq!(listed, ids);
    let soup = rows.iter().find(|r| r["title"] == "Linsensuppe").unwrap();
    assert_eq!(soup["kind"], "recipe");
    assert_eq!(soup["status"], "received");
    assert_eq!(soup["settled"], false);
    assert!(soup["open_findings"].as_u64().unwrap() > 0);
    assert!(rows.iter().any(|r| r["title"] == "Red lentils"));
    let (_, only) = moderator(&app, &format!("{QUEUE}?kind=ingredient")).await;
    assert_eq!(only["submissions"].as_array().unwrap().len(), 1);
    assert_eq!(only["submissions"][0]["title"], "Red lentils");

    // Paging walks the same order without gaps or repeats.
    let (_, first) = moderator(&app, &format!("{QUEUE}?limit=2")).await;
    let first_rows = first["submissions"].as_array().unwrap();
    assert_eq!(first_rows.len(), 2);
    assert_eq!(first["next"], first_rows[1]["id"]);
    let cursor = first["next"].as_str().unwrap();
    let (_, second) = moderator(&app, &format!("{QUEUE}?limit=2&after={cursor}")).await;
    assert_eq!(second["next"], Value::Null);
    let paged: Vec<&Value> = first_rows
        .iter()
        .chain(second["submissions"].as_array().unwrap())
        .map(|r| &r["id"])
        .collect();
    assert_eq!(paged, rows.iter().map(|r| &r["id"]).collect::<Vec<_>>());

    // A cursor stays usable after its submission was decided.
    let reject = json!({"decision": "reject", "reviewer": "test", "reason": "Duplicate"});
    assert_eq!(decide(&app, cursor, &reject).await.0, StatusCode::CREATED);
    let (_, rest) = moderator(&app, &format!("{QUEUE}?after={cursor}")).await;
    assert_eq!(rest["submissions"], second["submissions"]);
    assert_eq!(rest["pending"], 2);

    for query in ["limit=0", "limit=101", "kind=soup", "page=2"] {
        let (status, body) = moderator(&app, &format!("{QUEUE}?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(code(&body), "invalid_query");
    }
}

#[tokio::test]
async fn a_decision_is_final_and_its_reason_reaches_the_uploader() {
    let app = app("decision");
    let id = submitted(&app, RECIPES, KEY, &recipe()).await;
    let back = json!({"decision": "return", "reviewer": "Test moderator", "reason": "Amounts are missing"});

    let invalid: [(Value, &str); 6] = [
        (
            json!({"decision": "return", "reviewer": "x"}),
            "reason_required",
        ),
        (
            json!({"decision": "reject", "reviewer": "x"}),
            "reason_required",
        ),
        (
            json!({"decision": "reject", "reviewer": "x", "reason": "r", "content": recipe()}),
            "invalid_decision",
        ),
        (
            json!({"decision": "accept", "reviewer": ""}),
            "invalid_decision",
        ),
        (
            json!({"decision": "accept", "reviewer": "x", "publish": true}),
            "invalid_decision",
        ),
        (
            json!({"decision": "maybe", "reviewer": "x"}),
            "invalid_decision",
        ),
    ];
    for (body, expected) in &invalid {
        let (status, answer) = decide(&app, &id, body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(code(&answer), *expected, "{body}");
    }
    let (status, answer) = decide(&app, NOBODY, &back).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code(&answer), "submission_not_found");
    assert_eq!(moderator(&app, QUEUE).await.1["pending"], 1);

    let (status, answer) = decide(&app, &id, &back).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["status"], "returned");
    assert_eq!(answer["decision"]["decision"], "return");
    assert_eq!(answer["decision"]["reviewer"], "Test moderator");
    assert_eq!(answer["decision"]["content"], Value::Null);
    assert_eq!(answer["decision"]["report"]["id"], id.as_str());

    // The same decision again is a replay; another one is refused.
    let (status, replay) = decide(&app, &id, &back).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay, answer);
    let accept = json!({"decision": "accept", "reviewer": "x"});
    let (status, body) = decide(&app, &id, &accept).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&body), "already_decided");

    // Decisions survive a restart; the uploader reads status and reason, not the reviewer.
    let restarted = app_in(dir_path("decision"), Some("https://cdn.example"), 100, 100);
    assert_eq!(moderator(&restarted, QUEUE).await.1["pending"], 0);
    let (_, seen) = get(&restarted, &format!("/v1/submissions/{id}"), true).await;
    assert_eq!(seen["status"], "returned");
    assert_eq!(seen["reason"], "Amounts are missing");
    assert_eq!(seen["decided_at"], answer["decision"]["decided_at"]);
    assert_eq!(seen["content"], recipe());
    assert_eq!(seen.get("reviewer"), None);
    let (status, again) = post(&restarted, RECIPES, KEY, &recipe()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["status"], "returned");
}

#[tokio::test]
async fn accepting_keeps_the_upload_and_records_the_corrected_version_with_its_report() {
    let app = app("accept");
    let id = submitted(&app, RECIPES, KEY, &recipe()).await;
    let mut corrected = recipe();
    corrected["ingredients"] = json!([
        {"text": "250 g Olivenöl", "ingredient_id": "olive-oil", "amount": "250", "unit": "g"}
    ]);

    // A correction must be a valid upload itself.
    let mut unlicensed = corrected.clone();
    unlicensed.as_object_mut().unwrap().remove("license");
    let ruling = json!({"decision": "accept", "reviewer": "x", "content": unlicensed});
    let (status, body) = decide(&app, &id, &ruling).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code(&body), "license_required");

    let ruling = json!({
        "decision": "accept",
        "reviewer": "Test moderator",
        "reason": "Fixed the ingredient",
        "content": corrected
    });
    let (status, answer) = decide(&app, &id, &ruling).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["status"], "accepted");

    let (status, seen) = moderator(&app, &format!("/v1/moderation/submissions/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seen["status"], "accepted");
    assert_eq!(seen["content"], recipe());
    assert!(kinds(&seen["report"]).contains(&"unknown_ingredient_id"));
    let decision = &seen["decision"];
    assert_eq!(decision["content"], corrected);
    assert_eq!(decision["reviewer"], "Test moderator");
    let line = &decision["report"]["lines"][0];
    assert_eq!(line["ingredient"]["status"], "matched");
    assert_eq!(line["grams"], "250");
    assert!(!kinds(&decision["report"]).contains(&"unknown_ingredient_id"));
    assert!(decision["report"]["versions"]["catalogue"].is_string());
    assert!(decision["report"]["versions"]["rules"].is_string());

    // The stored upload is untouched; the decision is its own record.
    let file = format!("{id}.json");
    let stored = std::fs::read_to_string(dir_path("accept").join("submissions").join(&file));
    let record: Value = serde_json::from_str(&stored.unwrap()).unwrap();
    assert_eq!(record["original"], recipe().to_string());
    assert_eq!(record["status"], "received");
    assert!(dir_path("accept").join("decisions").join(&file).exists());

    // Accepting without corrections decides on the upload as sent.
    let plain = submitted(&app, RECIPES, "0123456789abcdef-2", &recipe()).await;
    let accept = json!({"decision": "accept", "reviewer": "x"});
    let (status, answer) = decide(&app, &plain, &accept).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["decision"]["content"], Value::Null);
    assert!(kinds(&answer["decision"]["report"]).contains(&"unknown_ingredient_id"));
}

#[tokio::test]
async fn an_ingredient_without_a_source_is_accepted_as_an_identity_only() {
    let app = app("identity");
    let id = submitted(&app, INGREDIENTS, KEY, &json!({"name": "Bergkäse"})).await;
    let with_values = json!({
        "name": "Bergkäse",
        "nutrients_per_100g": {"protein": {"amount": "27", "unit": "g"}}
    });
    let ruling = json!({"decision": "accept", "reviewer": "x", "content": with_values});
    let (status, body) = decide(&app, &id, &ruling).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code(&body), "nutrients_need_source");

    let accept = json!({"decision": "accept", "reviewer": "x"});
    let (status, answer) = decide(&app, &id, &accept).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(kinds(&answer["decision"]["report"]).contains(&"identity_only"));
}

#[tokio::test]
async fn capacity_counts_only_undecided_submissions() {
    let app = app_in(dir("capacity-decided"), None, 1, 100);
    let body = json!({"license": "CC0-1.0", "title": "Ei", "ingredients": [{"text": "1 Ei"}]});
    let id = submitted(&app, RECIPES, KEY, &body).await;
    let second = "0123456789abcdef-2";
    assert_eq!(
        post(&app, RECIPES, second, &body).await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );
    let reject = json!({"decision": "reject", "reviewer": "x", "reason": "Test"});
    assert_eq!(decide(&app, &id, &reject).await.0, StatusCode::CREATED);
    assert_eq!(
        post(&app, RECIPES, second, &body).await.0,
        StatusCode::CREATED
    );
}

/// Reads without any secret, as an app would.
async fn public(app: &Router, path: &str) -> (StatusCode, Value) {
    get(app, path, false).await
}

fn published_id(prefix: &str, submission: &str) -> String {
    format!("{prefix}-{}", submission.trim_start_matches("sub-"))
}

async fn withdraw(app: &Router, id: &str, body: &Value) -> (StatusCode, Value) {
    let request = Request::post(format!("/v1/moderation/submissions/{id}/withdrawal"))
        .header("authorization", format!("Bearer {MODERATOR}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

fn ids_of(list: &Value) -> Vec<String> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_accepted_submission_is_published_and_read_without_a_secret() {
    let app = app("published");
    let id = submitted(&app, RECIPES, KEY, &recipe()).await;
    let public_id = published_id("rec", &id);

    // Nothing is visible before a moderator accepts.
    assert_eq!(public(&app, "/v1/recipes").await.1["items"], json!([]));
    let (status, body) = public(&app, &format!("/v1/recipes/{public_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code(&body), "not_found");

    let mut corrected = recipe();
    corrected["ingredients"] = json!([
        {"text": "250 g Olivenöl", "ingredient_id": "olive-oil", "amount": "250", "unit": "g"}
    ]);
    corrected["tags"] = json!(["vegan", "made-up", "fatty-liver"]);
    corrected["source_url"] = json!("https://example.org/original");
    let ruling = json!({
        "decision": "accept",
        "reviewer": "Test moderator",
        "reason": "Internal note",
        "content": corrected
    });
    let (status, answer) = decide(&app, &id, &ruling).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["published"], public_id.as_str());

    let (status, item) = public(&app, &format!("/v1/recipes/{public_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item["id"], public_id.as_str());
    assert_eq!(item["kind"], "recipe");
    assert_eq!(item["revision"], 1);
    assert_eq!(item["license"], "CC0-1.0");
    assert_eq!(item["published_at"], answer["decision"]["decided_at"]);
    // The accepted version is published, with its source URL; the upload as sent is not.
    assert_eq!(item["content"], corrected);
    // Only vocabulary tags are published. A condition tag is marked as declared; the corrected
    // recipe is olive oil only, so the rules derive its composition and low-carb.
    assert_eq!(
        item["tags"],
        json!([
            {"id": "fatty-liver", "class": "condition", "basis": "declared"},
            {"id": "gluten-free", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/gluten-free"},
            {"id": "lactose-free", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/lactose-free"},
            {"id": "low-carb", "class": "nutrition", "basis": "derived", "rule": "interdata-tags-3/low-carb"},
            {"id": "vegan", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/vegan"},
            {"id": "vegetarian", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/vegetarian"}
        ])
    );
    assert_eq!(item["checks"]["lines"][0]["ingredient"]["id"], "olive-oil");
    assert_eq!(item["checks"]["lines"][0]["grams"], "250");
    assert!(item["checks"]["versions"]["catalogue"].is_string());
    // Neither the reviewer nor the moderator's note nor the submission id is public.
    let text = item.to_string();
    assert!(!text.contains("Test moderator"));
    assert!(!text.contains("Internal note"));
    assert!(!text.contains(&id));

    let (_, list) = public(&app, "/v1/recipes").await;
    assert_eq!(
        list,
        json!({"next": null, "items": [{
            "id": public_id,
            "revision": 1,
            "published_at": item["published_at"],
            "revised_at": item["published_at"],
            "title": "Linsensuppe",
            "language": "de",
            "tags": ["fatty-liver", "gluten-free", "lactose-free", "low-carb", "vegan", "vegetarian"]
        }]})
    );

    // The id is bound to its kind; a rejected submission is never published.
    let other = published_id("ing", &id);
    let (status, _) = public(&app, &format!("/v1/ingredients/{other}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let rejected = submitted(&app, RECIPES, "0123456789abcdef-2", &recipe()).await;
    let reject = json!({"decision": "reject", "reviewer": "x", "reason": "Test"});
    assert_eq!(
        decide(&app, &rejected, &reject).await.0,
        StatusCode::CREATED
    );
    let path = format!("/v1/recipes/{}", published_id("rec", &rejected));
    assert_eq!(public(&app, &path).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        public(&app, "/v1/recipes/nonsense").await.0,
        StatusCode::NOT_FOUND
    );

    // The uploader finds the published id on the submission.
    let (_, seen) = get(&app, &format!("/v1/submissions/{id}"), true).await;
    assert_eq!(seen["published"], public_id.as_str());
}

#[tokio::test]
async fn published_lists_filter_by_tag_and_language_and_survive_a_restart() {
    let app = app("published-list");
    let accept = json!({"decision": "accept", "reviewer": "x"});
    let variants = [
        ("Suppe", "de", json!(["fatty-liver", "vegan"])),
        ("Salad", "en", json!(["fatty-liver", "hashimoto"])),
        ("Brot", "de", json!([])),
    ];
    let mut by_title = std::collections::BTreeMap::new();
    for (number, (title, language, tags)) in variants.iter().enumerate() {
        let mut body = recipe();
        body["title"] = json!(title);
        body["language"] = json!(language);
        body["tags"] = tags.clone();
        let key = format!("published-list-{number:04}");
        let id = submitted(&app, RECIPES, &key, &body).await;
        assert_eq!(decide(&app, &id, &accept).await.0, StatusCode::CREATED);
        by_title.insert(*title, published_id("rec", &id));
    }
    let lentil = submitted(&app, INGREDIENTS, KEY, &json!({"name": "Red lentils"})).await;
    assert_eq!(decide(&app, &lentil, &accept).await.0, StatusCode::CREATED);

    let listed = |query: &'static str| {
        let app = app.clone();
        async move {
            let mut ids = ids_of(&public(&app, &format!("/v1/recipes{query}")).await.1);
            ids.sort();
            ids
        }
    };
    let of = |titles: &[&str]| {
        let mut ids: Vec<String> = titles.iter().map(|t| by_title[t].clone()).collect();
        ids.sort();
        ids
    };
    assert_eq!(listed("").await, of(&["Suppe", "Salad", "Brot"]));
    assert_eq!(listed("?tag=fatty-liver").await, of(&["Suppe", "Salad"]));
    assert_eq!(
        listed("?tag=fatty-liver&tag=hashimoto").await,
        of(&["Salad"])
    );
    // A nutrition or composition tag is never published from a declaration; the recipe has a
    // line the catalogue does not know, so neither can be derived.
    assert_eq!(listed("?tag=low-fat").await, of(&[]));
    assert_eq!(listed("?tag=vegan").await, of(&[]));
    assert_eq!(listed("?language=de").await, of(&["Suppe", "Brot"]));
    assert_eq!(listed("?language=de&tag=fatty-liver").await, of(&["Suppe"]));
    assert_eq!(listed("?tag=diabetes").await, of(&[]));

    for query in ["tag=made-up", "limit=0", "limit=101", "page=2", "after=x"] {
        let (status, body) = public(&app, &format!("/v1/recipes?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(code(&body), "invalid_query");
    }

    // Paging walks the same order without gaps or repeats.
    let (_, all) = public(&app, "/v1/recipes").await;
    let (_, first) = public(&app, "/v1/recipes?limit=2").await;
    let cursor = first["next"].as_str().unwrap();
    let (_, second) = public(&app, &format!("/v1/recipes?limit=2&after={cursor}")).await;
    assert_eq!(second["next"], Value::Null);
    let mut paged = ids_of(&first);
    paged.extend(ids_of(&second));
    assert_eq!(paged, ids_of(&all));

    // Recipes and ingredients are separate lists.
    let (_, ingredients) = public(&app, "/v1/ingredients").await;
    assert_eq!(ids_of(&ingredients), [published_id("ing", &lentil)]);
    assert_eq!(ingredients["items"][0]["title"], "Red lentils");
    let path = format!("/v1/ingredients/{}", published_id("ing", &lentil));
    let (status, item) = public(&app, &path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item["content"], json!({"name": "Red lentils"}));
    assert_eq!(item.get("license"), None);

    let restarted = app_in(
        dir_path("published-list"),
        Some("https://cdn.example"),
        100,
        100,
    );
    assert_eq!(public(&restarted, "/v1/recipes").await.1, all);
    assert_eq!(public(&restarted, "/v1/ingredients").await.1, ingredients);
}

#[tokio::test]
async fn a_withdrawal_takes_a_published_item_out_for_good() {
    let app = app("withdrawal");
    let id = submitted(&app, RECIPES, KEY, &recipe()).await;
    let waiting = submitted(&app, RECIPES, "0123456789abcdef-2", &recipe()).await;
    let accept = json!({"decision": "accept", "reviewer": "x"});
    assert_eq!(decide(&app, &id, &accept).await.0, StatusCode::CREATED);
    let path = format!("/v1/recipes/{}", published_id("rec", &id));
    assert_eq!(public(&app, &path).await.0, StatusCode::OK);

    let removal = json!({"reviewer": "Test moderator", "reason": "Rights complaint"});
    let request = Request::post(format!("/v1/moderation/submissions/{id}/withdrawal"))
        .header("authorization", format!("Bearer {SECRET}"))
        .header("content-type", "application/json")
        .body(Body::from(removal.to_string()))
        .unwrap();
    assert_eq!(send(&app, request).await.0, StatusCode::UNAUTHORIZED);
    for body in [
        json!({"reviewer": "x"}),
        json!({"reviewer": "", "reason": "r"}),
        json!({"reviewer": "x", "reason": "r", "undo": true}),
    ] {
        let (status, answer) = withdraw(&app, &id, &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(code(&answer), "invalid_withdrawal");
    }
    let (status, answer) = withdraw(&app, &waiting, &removal).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&answer), "not_published");
    assert_eq!(
        withdraw(&app, NOBODY, &removal).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(public(&app, &path).await.0, StatusCode::OK);

    let (status, answer) = withdraw(&app, &id, &removal).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["status"], "withdrawn");
    assert_eq!(answer["withdrawal"]["reason"], "Rights complaint");
    let (status, again) = withdraw(&app, &id, &json!({"reviewer": "y", "reason": "z"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, answer);

    // Replaying the acceptance does not publish it again, and neither does a restart.
    assert_eq!(decide(&app, &id, &accept).await.0, StatusCode::OK);
    let restarted = app_in(
        dir_path("withdrawal"),
        Some("https://cdn.example"),
        100,
        100,
    );
    for app in [&app, &restarted] {
        let (status, body) = public(app, &path).await;
        assert_eq!(status, StatusCode::GONE);
        assert_eq!(code(&body), "withdrawn");
        assert_eq!(public(app, "/v1/recipes").await.1["items"], json!([]));
    }

    let (_, seen) = get(&app, &format!("/v1/submissions/{id}"), true).await;
    assert_eq!(seen["status"], "withdrawn");
    assert_eq!(seen["withdrawal_reason"], "Rights complaint");
    assert_eq!(seen.get("published"), None);
    let (_, review) = moderator(&app, &format!("/v1/moderation/submissions/{id}")).await;
    assert_eq!(review["published"], Value::Null);
    assert_eq!(review["withdrawal"]["reviewer"], "Test moderator");
}

#[tokio::test]
async fn nutrition_tags_are_published_only_when_derived_and_name_their_rule() {
    let app = app("derived-tags");
    // 200 g dry lentils: per 100 g 323 kcal, 23.357 g protein, 1.7 g fat, 17.6 g fibre and
    // 44.8 g available carbohydrate. The contributor claims low-carb, which the numbers refute.
    let body = json!({
        "license": "CC0-1.0",
        "title": "Linsen",
        "language": "de",
        "servings": 2,
        "ingredients": [{"ingredient_id": "lentils-dry", "amount": "200", "unit": "g"}],
        "steps": [{"text": "Kochen."}],
        "tags": ["low-carb", "high-protein", "diabetes"]
    });
    let id = submitted(&app, RECIPES, KEY, &body).await;
    let (_, report) = get(&app, &format!("/v1/submissions/{id}/checks"), true).await;
    let derived = |tag: &str| {
        report["derived_tags"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == tag)
            .unwrap()
            .clone()
    };
    // Per serving of 100 g: 28.93 % of energy and 23.36 g protein; 5.45 g fibre per 100 kcal
    // and 17.6 g; 4.74 % of energy and 1.7 g fat; 55.48 % of energy and 44.8 g carbohydrate.
    assert_eq!(
        derived("high-protein"),
        json!({"id": "high-protein", "class": "nutrition", "status": "met",
        "rule": "interdata-tags-3/high-protein",
        "conditions": [
            {"kind": "energy_share", "nutrient": "protein", "compare": "at_least",
                "threshold": "20", "unit": "% of energy", "status": "met", "value": "28.93"},
            {"kind": "per_serving", "nutrient": "protein", "compare": "at_least",
                "threshold": "20", "unit": "g per serving", "status": "met", "value": "23.36"}
        ]})
    );
    assert_eq!(derived("high-fibre")["status"], "met");
    assert_eq!(derived("low-fat")["status"], "met");
    assert_eq!(derived("low-carb")["status"], "not_met");
    assert_eq!(derived("low-carb")["conditions"][0]["value"], "55.48");
    assert_eq!(derived("low-carb")["conditions"][1]["value"], "44.8");
    let found = kinds(&report);
    assert!(found.contains(&"tag_contradicted"));
    assert!(found.contains(&"tag_confirmed"));
    assert_eq!(report["settled"], false);

    let accept = json!({"decision": "accept", "reviewer": "x"});
    assert_eq!(decide(&app, &id, &accept).await.0, StatusCode::CREATED);
    let path = format!("/v1/recipes/{}", published_id("rec", &id));
    let (_, item) = public(&app, &path).await;
    assert_eq!(
        item["tags"],
        json!([
            {"id": "diabetes", "class": "condition", "basis": "declared"},
            {"id": "gluten-free", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/gluten-free"},
            {"id": "high-fibre", "class": "nutrition", "basis": "derived", "rule": "interdata-tags-3/high-fibre"},
            {"id": "high-protein", "class": "nutrition", "basis": "derived", "rule": "interdata-tags-3/high-protein"},
            {"id": "lactose-free", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/lactose-free"},
            {"id": "low-fat", "class": "nutrition", "basis": "derived", "rule": "interdata-tags-3/low-fat"},
            {"id": "vegan", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/vegan"},
            {"id": "vegetarian", "class": "composition", "basis": "derived", "rule": "interdata-tags-3/vegetarian"}
        ])
    );
    assert_eq!(
        ids_of(&public(&app, "/v1/recipes?tag=high-fibre").await.1).len(),
        1
    );
    assert_eq!(
        ids_of(&public(&app, "/v1/recipes?tag=low-carb").await.1).len(),
        0
    );
}

/// The vocabulary carries what a client must show next to a derived tag.
#[tokio::test]
async fn the_vocabulary_states_the_rule_of_every_derived_tag() {
    let app = app("vocabulary-rules");
    let (_, vocabulary) = get(&app, "/v1/tags", true).await;
    assert_eq!(vocabulary["version"], "interdata-tags-3");
    assert!(vocabulary["derivation"]["statement"].is_string());
    assert!(vocabulary["derivation"]["translations"]["de"]["statement"].is_string());
    assert!(vocabulary["composition"]["statement"].is_string());
    assert!(vocabulary["composition"]["translations"]["de"]["statement"].is_string());
    assert_eq!(
        vocabulary["composition"]["identity"]["version"],
        "composition-identity-1"
    );
    for tag in vocabulary["tags"].as_array().unwrap() {
        let rule = &tag["rule"];
        if tag["class"] == "condition" {
            assert_eq!(rule, &Value::Null, "{tag}");
            continue;
        }
        for field in ["statement", "limits"] {
            assert!(rule[field].is_string(), "{tag}");
            assert!(rule["translations"]["de"][field].is_string(), "{tag}");
        }
        if tag["class"] == "composition" {
            // A composition rule is Mealshop's own, names its check and shows the legal
            // definition where one exists.
            assert_eq!(rule["authority"], "mealshop", "{tag}");
            assert!(rule["composition"]["check"].is_string(), "{tag}");
            assert_eq!(
                rule["legal_definition"].is_object(),
                tag["id"] == "gluten-free",
                "{tag}"
            );
            continue;
        }
        // Every rule is Mealshop's own, has two conditions and shows the legal definition
        // for comparison, or says that there is none.
        assert_eq!(rule["authority"], "mealshop", "{tag}");
        assert_eq!(rule["conditions"].as_array().unwrap().len(), 2, "{tag}");
        let legal = &rule["legal_definition"];
        if tag["id"] == "low-carb" {
            assert_eq!(legal, &Value::Null);
        } else {
            assert!(legal["statement"].is_string(), "{tag}");
            assert!(
                legal["translations"]["de"]["statement"].is_string(),
                "{tag}"
            );
            let url = legal["source"]["url"].as_str().unwrap();
            assert!(url.starts_with("https://eur-lex.europa.eu/"), "{tag}");
        }
    }
}

const GENERAL: &str = "general-token-general-token-general";

fn access(
    name: &str,
    upload: Option<&str>,
    moderator: Option<&str>,
    general: Option<&str>,
    read_access: ReadAccess,
) -> Result<Router, String> {
    access_with(name, upload, moderator, general, read_access, None)
}

const READER: &str = "reader-token-reader-token-reader-tok";

fn access_with(
    name: &str,
    upload: Option<&str>,
    moderator: Option<&str>,
    general: Option<&str>,
    read_access: ReadAccess,
    reader: Option<&str>,
) -> Result<Router, String> {
    router(Config {
        upload_secret: upload.map(str::to_owned),
        moderator_secret: moderator.map(str::to_owned),
        access_token: general.map(str::to_owned),
        read_access,
        read_token: reader.map(str::to_owned),
        moderation_view: ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir: dir(name),
        cdn_origin: None,
        capacity: 10,
        uploads_per_minute: 10,
    })
}

async fn with_token(
    app: &Router,
    request: axum::http::request::Builder,
    token: Option<&str>,
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let request = match token {
        Some(token) => request.header("authorization", format!("Bearer {token}")),
        None => request,
    };
    let request = request
        .header("content-type", "application/json")
        .header("idempotency-key", KEY);
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    send(app, request.body(body).unwrap()).await
}

fn viewing(name: &str, view: ModerationView, read_access: ReadAccess) -> Router {
    router(Config {
        upload_secret: Some(SECRET.to_owned()),
        moderator_secret: Some(MODERATOR.to_owned()),
        access_token: None,
        read_access,
        read_token: (read_access == ReadAccess::Token).then(|| READER.to_owned()),
        moderation_view: view,
        micro_model: None,
        frontier_model: None,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir: dir(name),
        cdn_origin: None,
        capacity: 10,
        uploads_per_minute: 10,
    })
    .unwrap()
}

#[tokio::test]
async fn the_moderation_state_can_be_looked_at_by_readers_without_being_changed() {
    let app = viewing(
        "moderation-view",
        ModerationView::Readers,
        ReadAccess::Public,
    );
    let id = submitted(&app, RECIPES, KEY, &open_recipe()).await;
    let review = format!("/v1/moderation/submissions/{id}");
    for path in [QUEUE, "/v1/moderation/stats", review.as_str()] {
        let (answer, body) = public(&app, path).await;
        assert_eq!(answer, StatusCode::OK, "{path}");
        assert!(body.is_object());
    }
    // Looking never lets anyone decide, withdraw or ask a model.
    for (path, body) in [
        (
            format!("{review}/decision"),
            json!({"decision": "accept", "reviewer": "x"}),
        ),
        (
            format!("{review}/withdrawal"),
            json!({"reviewer": "x", "reason": "x"}),
        ),
        (
            format!("{review}/model-checks"),
            json!({"stage": "frontier", "reviewer": "x"}),
        ),
    ] {
        let (answer, reply) = post(&app, &path, KEY, &body).await;
        assert_eq!(answer, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(code(&reply), "moderator_secret_required");
    }
    // The default keeps the state to moderators.
    let closed = viewing(
        "moderation-closed",
        ModerationView::Moderators,
        ReadAccess::Public,
    );
    let id = submitted(&closed, RECIPES, KEY, &open_recipe()).await;
    for path in [
        QUEUE,
        "/v1/moderation/stats",
        &format!("/v1/moderation/submissions/{id}"),
    ] {
        assert_eq!(
            public(&closed, path).await.0,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }
    // Readers means those who may read: with token-only reading, a read token is needed.
    let tokens = viewing(
        "moderation-readers",
        ModerationView::Readers,
        ReadAccess::Token,
    );
    assert_eq!(public(&tokens, QUEUE).await.0, StatusCode::UNAUTHORIZED);
    let request = Request::get(QUEUE)
        .header("authorization", format!("Bearer {READER}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&tokens, request).await.0, StatusCode::OK);
}

#[tokio::test]
async fn the_viewer_is_served_without_a_secret_and_only_loads_its_own_files() {
    let app = app("viewer");
    for (path, kind) in [
        ("/ui", "text/html"),
        ("/ui/app.js", "text/javascript"),
        ("/ui/app.css", "text/css"),
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let headers = response.headers();
        assert!(headers["content-type"].to_str().unwrap().starts_with(kind));
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("default-src 'none'") && policy.contains("frame-ancestors 'none'"));
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }
    let root = app
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(root.headers()["location"], "/ui");
}

#[tokio::test]
async fn moderators_see_how_many_lines_the_rules_leave_open() {
    let app = app("open-line-counts");
    let open = submitted(&app, RECIPES, KEY, &open_recipe()).await;
    let structured = json!({
        "license": "CC0-1.0",
        "title": "Strukturiert",
        "ingredients": [{"ingredient_id": "olive-oil", "amount": "10", "unit": "g"}]
    });
    submitted(&app, RECIPES, "0123456789abcdef-2", &structured).await;

    let (answer, stats) = moderator(&app, "/v1/moderation/stats").await;
    assert_eq!(answer, StatusCode::OK);
    assert_eq!(stats["recipes"], 2);
    assert_eq!(stats["recipes_with_open_lines"], 1);
    assert_eq!(stats["open_lines"], 2);
    assert_eq!(
        stats["open_lines"].as_u64().unwrap(),
        stats["unmatched_lines"].as_u64().unwrap()
            + stats["lines_without_amount"].as_u64().unwrap()
    );
    // Only written lines count; a line that arrives structured is never open.
    assert_eq!(stats["lines"], 2);

    let (_, queue) = moderator(&app, QUEUE).await;
    let row = queue["submissions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == open.as_str())
        .unwrap();
    assert_eq!(row["open_lines"], 2);
    // Counts only: no recipe text in the statistics.
    assert!(!stats.to_string().contains("Linsen"));

    let anonymous = Request::get("/v1/moderation/stats")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, anonymous).await.0, StatusCode::UNAUTHORIZED);
}

fn plain_recipe() -> Value {
    json!({"license": "CC0-1.0", "title": "Ei", "ingredients": [{"text": "1 Ei"}]})
}

#[tokio::test]
async fn one_access_token_runs_a_personal_service() {
    let app = access("general", None, None, Some(GENERAL), ReadAccess::Public).unwrap();
    let recipe = plain_recipe();

    let (status, body) = with_token(&app, Request::post(RECIPES), None, Some(&recipe)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&body), "upload_secret_required");
    let (status, _) = with_token(&app, Request::post(RECIPES), Some(SECRET), Some(&recipe)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) =
        with_token(&app, Request::post(RECIPES), Some(GENERAL), Some(&recipe)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = body["id"].as_str().unwrap().to_owned();
    let (status, _) = with_token(&app, Request::get("/v1/tags"), Some(GENERAL), None).await;
    assert_eq!(status, StatusCode::OK);

    // The same token moderates: no moderator secret is set and moderation is still on.
    let (status, body) = with_token(&app, Request::get(QUEUE), None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&body), "moderator_secret_required");
    let (status, body) = with_token(&app, Request::get(QUEUE), Some(GENERAL), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["pending"], 1);
    let (status, body) = with_token(
        &app,
        Request::post(format!("/v1/moderation/submissions/{id}/decision")),
        Some(GENERAL),
        Some(&json!({"decision": "accept", "reviewer": "me"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Reading stays public unless the operator asks for a token.
    let (status, body) = with_token(&app, Request::get("/v1/recipes"), None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_access_token_works_next_to_separate_secrets() {
    let app = access(
        "general-beside",
        Some(SECRET),
        Some(MODERATOR),
        Some(GENERAL),
        ReadAccess::Public,
    )
    .unwrap();
    let recipe = plain_recipe();
    for token in [SECRET, GENERAL] {
        let (status, _) =
            with_token(&app, Request::post(RECIPES), Some(token), Some(&recipe)).await;
        assert!(status.is_success(), "{token}");
    }
    for (token, expected) in [
        (MODERATOR, StatusCode::OK),
        (GENERAL, StatusCode::OK),
        (SECRET, StatusCode::UNAUTHORIZED),
    ] {
        let (status, _) = with_token(&app, Request::get(QUEUE), Some(token), None).await;
        assert_eq!(status, expected, "{token}");
    }
    // The moderator secret still does not upload.
    let (status, _) =
        with_token(&app, Request::post(RECIPES), Some(MODERATOR), Some(&recipe)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn reading_can_be_limited_to_token_holders() {
    let app = access(
        "private",
        Some(SECRET),
        Some(MODERATOR),
        Some(GENERAL),
        ReadAccess::Token,
    )
    .unwrap();
    let id = submitted(&app, RECIPES, KEY, &plain_recipe()).await;
    let (status, _) = decide(&app, &id, &json!({"decision": "accept", "reviewer": "me"})).await;
    assert_eq!(status, StatusCode::CREATED);
    let item = format!("/v1/recipes/{}", published_id("rec", &id));

    for path in [
        "/v1/recipes",
        "/v1/ingredients",
        item.as_str(),
        "/v1/ingredients/ing-0",
        "/v1/tags",
    ] {
        for wrong in [None, Some("wrong-token-wrong-token-wrong-token")] {
            let (status, body) = with_token(&app, Request::get(path), wrong, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
            assert_eq!(code(&body), "access_token_required");
        }
    }
    for token in [SECRET, MODERATOR, GENERAL] {
        let (status, body) = with_token(&app, Request::get("/v1/recipes"), Some(token), None).await;
        assert_eq!(status, StatusCode::OK, "{token}");
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        let (status, _) = with_token(&app, Request::get(&item), Some(token), None).await;
        assert_eq!(status, StatusCode::OK, "{token}");
    }
    // What describes the service stays open.
    for path in ["/health", "/openapi.json"] {
        let (status, _) = with_token(&app, Request::get(path), None, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
}

#[test]
fn access_settings_that_cannot_work_refuse_to_start() {
    let start = |upload, moderator, general| {
        access(
            "access-start",
            upload,
            moderator,
            general,
            ReadAccess::Public,
        )
    };
    // Nothing that admits an upload.
    assert!(start(None, None, None).is_err());
    assert!(start(None, Some(MODERATOR), None).is_err());
    assert!(start(None, None, Some("short")).is_err());
    // One value in two roles: the access token alone is the way to have one token.
    assert!(start(Some(SECRET), None, Some(SECRET)).is_err());
    assert!(start(Some(SECRET), Some(MODERATOR), Some(MODERATOR)).is_err());
    assert!(start(None, None, Some(GENERAL)).is_ok());
    // A read token that protects nothing, or that is another secret again.
    let reader = |read_access, reader| {
        access_with(
            "access-start",
            Some(SECRET),
            None,
            None,
            read_access,
            Some(reader),
        )
    };
    assert!(reader(ReadAccess::Public, READER).is_err());
    assert!(reader(ReadAccess::Token, SECRET).is_err());
    assert!(reader(ReadAccess::Token, "short").is_err());
    assert!(reader(ReadAccess::Token, READER).is_ok());
    assert_eq!("public".parse(), Ok(ReadAccess::Public));
    assert_eq!("token".parse(), Ok(ReadAccess::Token));
    assert!("open".parse::<ReadAccess>().is_err());
}

#[tokio::test]
async fn a_read_token_reads_and_does_nothing_else() {
    let app = access_with(
        "reader",
        Some(SECRET),
        Some(MODERATOR),
        None,
        ReadAccess::Token,
        Some(READER),
    )
    .unwrap();
    let id = submitted(&app, RECIPES, KEY, &plain_recipe()).await;
    let (status, _) = decide(&app, &id, &json!({"decision": "accept", "reviewer": "me"})).await;
    assert_eq!(status, StatusCode::CREATED);
    let item = format!("/v1/recipes/{}", published_id("rec", &id));

    for path in ["/v1/recipes", "/v1/ingredients", item.as_str(), "/v1/tags"] {
        let (status, _) = with_token(&app, Request::get(path), Some(READER), None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
    let submission = format!("/v1/submissions/{id}");
    let checks = format!("/v1/submissions/{id}/checks");
    let moderated = format!("/v1/moderation/submissions/{id}");
    for path in [
        submission.as_str(),
        checks.as_str(),
        QUEUE,
        moderated.as_str(),
    ] {
        let (status, _) = with_token(&app, Request::get(path), Some(READER), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    let (status, _) = with_token(
        &app,
        Request::post(RECIPES),
        Some(READER),
        Some(&plain_recipe()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = with_token(
        &app,
        Request::post(format!("/v1/moderation/submissions/{id}/withdrawal")),
        Some(READER),
        Some(&json!({"reviewer": "me", "reason": "no"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

async fn accept(app: &Router, id: &str, content: Option<&Value>) -> (StatusCode, Value) {
    let mut ruling = json!({"decision": "accept", "reviewer": "me"});
    if let Some(content) = content {
        ruling["content"] = content.clone();
    }
    decide(app, id, &ruling).await
}

fn titled(title: &str, revises: Option<&str>) -> Value {
    let mut recipe = plain_recipe();
    recipe["title"] = json!(title);
    if let Some(item) = revises {
        recipe["revises"] = json!(item);
    }
    recipe
}

#[tokio::test]
async fn a_corrected_recipe_becomes_the_next_revision_of_the_same_item() {
    let app = app("revisions");
    let first = submitted(&app, RECIPES, "revisions-key-0001", &titled("Ei", None)).await;
    let (_, answer) = accept(&app, &first, None).await;
    let item = published_id("rec", &first);
    assert_eq!(answer["published"], item.as_str());
    assert_eq!(answer["revision"], 1);
    let path = format!("/v1/recipes/{item}");

    // A correction is an upload that names the item. It waits like every upload.
    let second = submitted(
        &app,
        RECIPES,
        "revisions-key-0002",
        &titled("Ei, weich", Some(&item)),
    )
    .await;
    let (_, queue) = moderator(&app, QUEUE).await;
    assert_eq!(queue["submissions"][0]["revises"], item.as_str());
    assert_eq!(public(&app, &path).await.1["content"]["title"], "Ei");

    let (status, answer) = accept(&app, &second, None).await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["published"], item.as_str());
    assert_eq!(answer["revision"], 2);
    let revised_at = answer["decision"]["decided_at"].clone();

    // One item under the same id, showing the new revision; the link is not content.
    let (_, list) = public(&app, "/v1/recipes").await;
    assert_eq!(ids_of(&list), std::slice::from_ref(&item));
    assert_eq!(list["items"][0]["revision"], 2);
    assert_eq!(list["items"][0]["title"], "Ei, weich");
    assert_eq!(list["items"][0]["revised_at"], revised_at);
    let (_, latest) = public(&app, &path).await;
    assert_eq!(latest["revision"], 2);
    assert_eq!(latest["latest_revision"], 2);
    assert_eq!(latest["content"], titled("Ei, weich", None));
    assert!(latest["published_at"].as_u64() <= latest["revised_at"].as_u64());
    // The first revision stays readable and unchanged.
    let (status, old) = public(&app, &format!("{path}?revision=1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(old["revision"], 1);
    assert_eq!(old["latest_revision"], 2);
    assert_eq!(old["content"]["title"], "Ei");
    for (query, expected) in [
        ("revision=3", StatusCode::NOT_FOUND),
        ("revision=0", StatusCode::NOT_FOUND),
        ("revision=x", StatusCode::BAD_REQUEST),
        ("version=1", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            public(&app, &format!("{path}?{query}")).await.0,
            expected,
            "{query}"
        );
    }
    // The correction is not an item of its own, and its uploader learns where it went.
    let own = format!("/v1/recipes/{}", published_id("rec", &second));
    assert_eq!(public(&app, &own).await.0, StatusCode::NOT_FOUND);
    let (_, submission) = get(&app, &format!("/v1/submissions/{second}"), true).await;
    assert_eq!(submission["published"], item.as_str());
    assert_eq!(submission["revision"], 2);

    // The same after a restart.
    let again = app_in(dir_path("revisions"), Some("https://cdn.example"), 100, 100);
    assert_eq!(public(&again, &path).await.1, latest);
    assert_eq!(public(&again, "/v1/recipes").await.1, list);

    // Withdrawing the correction shows the first revision again; numbers do not move.
    let gone = json!({"reviewer": "me", "reason": "wrong"});
    assert_eq!(withdraw(&app, &second, &gone).await.0, StatusCode::CREATED);
    let (_, back) = public(&app, &path).await;
    assert_eq!(back["revision"], 1);
    assert_eq!(back["latest_revision"], 1);
    assert_eq!(
        public(&app, &format!("{path}?revision=2")).await.0,
        StatusCode::GONE
    );
    let third = submitted(
        &app,
        RECIPES,
        "revisions-key-0003",
        &titled("Ei, hart", Some(&item)),
    )
    .await;
    assert_eq!(accept(&app, &third, None).await.1["revision"], 3);
    assert_eq!(public(&app, &path).await.1["revision"], 3);
}

#[tokio::test]
async fn a_revision_needs_a_published_item_of_its_kind() {
    let app = app("revision-target");
    for (path, body, expected) in [
        (RECIPES, titled("Ei", Some("rec-1")), "invalid_revises"),
        (
            RECIPES,
            titled("Ei", Some(&format!("ing-{}", "0".repeat(32)))),
            "invalid_revises",
        ),
        (
            INGREDIENTS,
            json!({"name": "Egg", "revises": "rec-x"}),
            "invalid_revises",
        ),
    ] {
        let (status, answer) = post(&app, path, "revision-target-0000", &body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{answer}");
        assert_eq!(code(&answer), expected);
    }

    let first = submitted(&app, RECIPES, "revision-target-0001", &titled("Ei", None)).await;
    accept(&app, &first, None).await;
    let item = published_id("rec", &first);
    let second = submitted(
        &app,
        RECIPES,
        "revision-target-0002",
        &titled("Ei 2", Some(&item)),
    )
    .await;
    accept(&app, &second, None).await;

    // Nothing published under the id, and a revision is not an item to revise.
    let nothing = format!("rec-{}", "0".repeat(32));
    let revision = published_id("rec", &second);
    for (number, target) in [nothing, revision].iter().enumerate() {
        let key = format!("revision-target-1{number:03}");
        let id = submitted(&app, RECIPES, &key, &titled("Ei 3", Some(target))).await;
        let (status, answer) = accept(&app, &id, None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(code(&answer), "revision_target_not_published");
        // The moderator can still publish it as a new item by dropping the link.
        let (status, answer) = accept(&app, &id, Some(&titled("Ei 3", None))).await;
        assert_eq!(status, StatusCode::CREATED, "{answer}");
        assert_eq!(answer["published"], published_id("rec", &id).as_str());
        assert_eq!(answer["revision"], 1);
    }

    // A withdrawn item takes no further revision.
    let gone = json!({"reviewer": "me", "reason": "wrong"});
    withdraw(&app, &first, &gone).await;
    withdraw(&app, &second, &gone).await;
    assert_eq!(
        public(&app, &format!("/v1/recipes/{item}")).await.0,
        StatusCode::GONE
    );
    let late = submitted(
        &app,
        RECIPES,
        "revision-target-0003",
        &titled("Ei 4", Some(&item)),
    )
    .await;
    assert_eq!(accept(&app, &late, None).await.0, StatusCode::CONFLICT);
    // Rejecting it needs no published item.
    let reject =
        json!({"decision": "reject", "reviewer": "me", "reason": "The recipe was withdrawn"});
    assert_eq!(decide(&app, &late, &reject).await.0, StatusCode::CREATED);
}

type Calls = std::sync::Arc<std::sync::Mutex<Vec<(String, axum::http::HeaderMap, Value)>>>;

/// A stand-in model endpoint on a local port. It speaks both request shapes, answers every
/// call with `answer` as the model's text and records what it was sent.
async fn stub_model(status: StatusCode, answer: String) -> (String, Calls) {
    use axum::{Json, extract::State, http::HeaderMap, routing::post};
    let calls = Calls::default();
    let reply = |path: &'static str| {
        let answer = answer.clone();
        post(
            move |State(calls): State<Calls>, headers: HeaderMap, Json(body): Json<Value>| async move {
                calls.lock().unwrap().push((path.to_owned(), headers, body));
                let body = if path == "/chat/completions" {
                    json!({"choices": [{"message": {"role": "assistant", "content": answer}}]})
                } else {
                    json!({"stop_reason": "end_turn", "content": [
                        {"type": "thinking", "thinking": ""},
                        {"type": "text", "text": answer}
                    ]})
                };
                (status, Json(body))
            },
        )
    };
    let app = Router::new()
        .route("/chat/completions", reply("/chat/completions"))
        .route("/v1/messages", reply("/v1/messages"))
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, calls)
}

fn with_models(name: &str, micro: Option<ModelConfig>, frontier: Option<ModelConfig>) -> Router {
    router(Config {
        upload_secret: Some(SECRET.to_owned()),
        moderator_secret: Some(MODERATOR.to_owned()),
        access_token: None,
        read_access: ReadAccess::Public,
        read_token: None,
        moderation_view: ModerationView::Moderators,
        micro_model: micro,
        frontier_model: frontier,
        reads_per_minute: 0,
        cors_origins: None,
        data_dir: dir(name),
        cdn_origin: None,
        capacity: 10,
        uploads_per_minute: 10,
    })
    .unwrap()
}

fn endpoint(api: ModelApi, url: &str, model: &str) -> ModelConfig {
    ModelConfig {
        api,
        url: url.to_owned(),
        model: model.to_owned(),
        key: None,
    }
}

/// Two lines the rules cannot settle and one they can.
fn open_recipe() -> Value {
    json!({
        "license": "CC0-1.0",
        "title": "Linsen",
        "ingredients": [
            {"text": "1/2 TL Kümmel, ganz"},
            {"text": "250 g rote Linsen vom Markt"},
            {"ingredient_id": "olive-oil", "amount": "10", "unit": "g"}
        ]
    })
}

async fn model_check(
    app: &Router,
    id: &str,
    stage: &str,
    token: Option<&str>,
) -> (StatusCode, Value) {
    with_token(
        app,
        Request::post(format!("/v1/moderation/submissions/{id}/model-checks")),
        token,
        Some(&json!({"stage": stage, "reviewer": "me"})),
    )
    .await
}

fn candidates(question: &Value, line: usize) -> Vec<String> {
    question["lines"][line]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_frontier_model_runs_only_when_a_moderator_asks_and_only_suggests() {
    // The answer mixes what was asked with what must be dropped: an id that was not offered,
    // a line that was not sent, a second answer for a line and an amount that is no decimal.
    let answer = json!({"lines": [
        {"line": 1, "ingredient_id": "caraway-seed", "amount": "0.5", "unit": "tsp"},
        {"line": 2, "ingredient_id": "olive-oil", "amount": "about 250", "unit": "g"},
        {"line": 3, "ingredient_id": "olive-oil", "amount": "10", "unit": "g"},
        {"line": 1, "ingredient_id": null, "amount": "1", "unit": null}
    ]});
    let (url, calls) = stub_model(StatusCode::OK, answer.to_string()).await;
    let app = with_models(
        "frontier",
        None,
        Some(endpoint(ModelApi::Anthropic, &url, "frontier-test")),
    );
    let id = submitted(&app, RECIPES, KEY, &open_recipe()).await;
    // Nothing is sent on upload or by reading; only the moderator's request calls the model.
    moderator(&app, &format!("/v1/moderation/submissions/{id}")).await;
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(
        model_check(&app, &id, "frontier", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        model_check(&app, &id, "frontier", Some(SECRET)).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, body) = model_check(&app, &id, "micro", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "model_not_configured");
    assert!(calls.lock().unwrap().is_empty());

    let (status, check) = model_check(&app, &id, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::CREATED, "{check}");
    assert_eq!(check["stage"], "frontier");
    assert_eq!(check["model"], "frontier-test");
    assert_eq!(check["approved_by"], "me");
    assert_eq!(check["asked_lines"], json!([1, 2]));
    assert_eq!(
        check["suggestions"],
        json!([
            {"line": 1, "text": "1/2 TL Kümmel, ganz", "ingredient_id": "caraway-seed", "amount": "0.5", "unit": "tsp"},
            {"line": 2, "text": "250 g rote Linsen vom Markt", "ingredient_id": null, "amount": null, "unit": "g"}
        ])
    );
    assert_eq!(check["dropped"], 4);

    // What was sent: the Messages API shape, the open lines only, candidates from the catalogue.
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let (path, headers, sent) = &calls[0];
        assert_eq!(path, "/v1/messages");
        assert_eq!(headers["anthropic-version"], "2026-10-21");
        assert!(headers.get("x-api-key").is_none() && headers.get("authorization").is_none());
        assert_eq!(sent["model"], "frontier-test");
        assert_eq!(sent["output_config"]["format"]["type"], "json_schema");
        assert!(sent.get("temperature").is_none() && sent.get("thinking").is_none());
        assert!(
            sent["system"]
                .as_str()
                .unwrap()
                .contains("A similar food is not the same food")
        );
        let question: Value =
            serde_json::from_str(sent["messages"][0]["content"].as_str().unwrap()).unwrap();
        assert_eq!(question["lines"].as_array().unwrap().len(), 2);
        assert!(candidates(&question, 0).contains(&"caraway-seed".to_owned()));
        assert!(candidates(&question, 1).contains(&"red-lentils-dry".to_owned()));
        assert!(!candidates(&question, 1).contains(&"olive-oil".to_owned()));
        assert!(candidates(&question, 1).len() <= 12);
    }

    // Stored once: a repeat answers from the record and does not call the model again.
    let (status, again) = model_check(&app, &id, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again, check);
    assert_eq!(calls.lock().unwrap().len(), 1);
    // The moderator sees it next to the rule report; the submission itself is untouched.
    let (_, review) = moderator(&app, &format!("/v1/moderation/submissions/{id}")).await;
    assert_eq!(review["model_checks"], json!([check]));
    assert_eq!(review["content"], open_recipe());
    assert_eq!(
        review["report"]["lines"][0]["ingredient"]["id"],
        Value::Null
    );

    // Nothing to ask when the rules settled every line, and nothing after a decision.
    let settled = json!({"license": "CC0-1.0", "title": "Öl", "ingredients": [
        {"ingredient_id": "olive-oil", "amount": "10", "unit": "g"}]});
    let other = submitted(&app, RECIPES, "model-check-key-0002", &settled).await;
    let (status, body) = model_check(&app, &other, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&body), "nothing_to_check");
    let third = submitted(&app, RECIPES, "model-check-key-0003", &titled("Ei", None)).await;
    accept(&app, &third, None).await;
    let (status, body) = model_check(&app, &third, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code(&body), "already_decided");
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_micro_model_runs_by_itself_and_the_frontier_model_gets_the_rest() {
    let micro_answer = json!({"lines": [
        {"line": 1, "ingredient_id": "caraway-seed", "amount": "0.5", "unit": "tsp"},
        {"line": 2, "ingredient_id": null, "amount": null, "unit": null}
    ]});
    let frontier_answer = json!({"lines": [
        {"line": 2, "ingredient_id": "red-lentils-dry", "amount": "250", "unit": "g"}
    ]});
    let (micro_url, micro_calls) = stub_model(StatusCode::OK, micro_answer.to_string()).await;
    let (frontier_url, frontier_calls) =
        stub_model(StatusCode::OK, frontier_answer.to_string()).await;
    let app = with_models(
        "micro",
        Some(endpoint(ModelApi::OpenAi, &micro_url, "micro-test")),
        Some(endpoint(
            ModelApi::Anthropic,
            &frontier_url,
            "frontier-test",
        )),
    );
    let id = submitted(&app, RECIPES, KEY, &open_recipe()).await;
    let path = format!("/v1/moderation/submissions/{id}");
    let mut review = Value::Null;
    for _ in 0..200 {
        review = moderator(&app, &path).await.1;
        if review["model_checks"]
            .as_array()
            .is_some_and(|checks| !checks.is_empty())
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let micro = &review["model_checks"][0];
    assert_eq!(micro["stage"], "micro");
    assert_eq!(micro["model"], "micro-test");
    assert_eq!(micro["approved_by"], Value::Null);
    assert_eq!(micro["suggestions"].as_array().unwrap().len(), 1);
    {
        let calls = micro_calls.lock().unwrap();
        let (path, _, sent) = &calls[0];
        assert_eq!(path, "/chat/completions");
        assert_eq!(sent["response_format"]["type"], "json_object");
        assert_eq!(sent["temperature"], 0);
        assert_eq!(sent["messages"][0]["role"], "system");
    }
    // The paid model was not called by any of this.
    assert!(frontier_calls.lock().unwrap().is_empty());

    // On approval it is asked only about the line the micro model had nothing for.
    let (status, check) = model_check(&app, &id, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::CREATED, "{check}");
    assert_eq!(check["asked_lines"], json!([2]));
    assert_eq!(check["suggestions"][0]["ingredient_id"], "red-lentils-dry");
    let (_, review) = moderator(&app, &path).await;
    assert_eq!(review["model_checks"].as_array().unwrap().len(), 2);
    // A fully settled upload is never sent to the micro model.
    let before = micro_calls.lock().unwrap().len();
    let settled = json!({"license": "CC0-1.0", "title": "Öl", "ingredients": [
        {"ingredient_id": "olive-oil", "amount": "10", "unit": "g"}]});
    let other = submitted(&app, RECIPES, "model-check-key-0004", &settled).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(micro_calls.lock().unwrap().len(), before);
    let (_, review) = moderator(&app, &format!("/v1/moderation/submissions/{other}")).await;
    assert_eq!(review["model_checks"], json!([]));
}

#[tokio::test]
async fn a_failing_or_rambling_model_stores_nothing() {
    for (number, (status, answer)) in [
        (StatusCode::INTERNAL_SERVER_ERROR, "{}".to_owned()),
        (
            StatusCode::OK,
            "Sure! Here are the lines you asked for.".to_owned(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (url, calls) = stub_model(status, answer).await;
        let app = with_models(
            &format!("model-fails-{number}"),
            None,
            Some(endpoint(ModelApi::OpenAi, &url, "frontier-test")),
        );
        let id = submitted(&app, RECIPES, KEY, &open_recipe()).await;
        for attempt in 1..=2 {
            let (status, body) = model_check(&app, &id, "frontier", Some(MODERATOR)).await;
            assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
            assert_eq!(code(&body), "model_failed");
            // Not stored, so the request can be repeated and asks again.
            assert_eq!(calls.lock().unwrap().len(), attempt);
        }
        let (_, review) = moderator(&app, &format!("/v1/moderation/submissions/{id}")).await;
        assert_eq!(review["model_checks"], json!([]));
    }
    // An endpoint that is not there.
    let app = with_models(
        "model-absent",
        None,
        Some(endpoint(
            ModelApi::OpenAi,
            "http://127.0.0.1:1",
            "frontier-test",
        )),
    );
    let id = submitted(&app, RECIPES, KEY, &open_recipe()).await;
    let (status, body) = model_check(&app, &id, "frontier", Some(MODERATOR)).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(!body.to_string().contains("127.0.0.1"));
}

#[test]
fn model_settings_that_would_leak_a_key_or_cannot_work_refuse_to_start() {
    let start = |url: &str, model: &str, key: Option<&str>| {
        router(Config {
            upload_secret: Some(SECRET.to_owned()),
            moderator_secret: None,
            access_token: None,
            read_access: ReadAccess::Public,
            read_token: None,
            moderation_view: ModerationView::Moderators,
            micro_model: None,
            frontier_model: Some(ModelConfig {
                api: ModelApi::Anthropic,
                url: url.to_owned(),
                model: model.to_owned(),
                key: key.map(str::to_owned),
            }),
            reads_per_minute: 0,
            cors_origins: None,
            data_dir: dir("model-start"),
            cdn_origin: None,
            capacity: 1,
            uploads_per_minute: 1,
        })
    };
    assert!(start("https://api.example", "m", Some("key")).is_ok());
    assert!(start("http://models.internal:11434", "m", None).is_ok());
    // A key would travel unencrypted.
    assert!(start("http://models.internal:11434", "m", Some("key")).is_err());
    assert!(start("ftp://models.internal", "m", None).is_err());
    assert!(start("not a url", "m", None).is_err());
    assert!(start("https://api.example", " ", None).is_err());
    assert_eq!("openai".parse(), Ok(ModelApi::OpenAi));
    assert_eq!("anthropic".parse(), Ok(ModelApi::Anthropic));
    assert!("ollama".parse::<ModelApi>().is_err());
}

fn read_side(name: &str, reads_per_minute: u32, cors: Option<&str>) -> Result<Router, String> {
    router(Config {
        upload_secret: Some(SECRET.to_owned()),
        moderator_secret: Some(MODERATOR.to_owned()),
        access_token: None,
        read_access: ReadAccess::Public,
        read_token: None,
        moderation_view: ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        reads_per_minute,
        cors_origins: cors.map(str::to_owned),
        data_dir: dir(name),
        cdn_origin: None,
        capacity: 10,
        uploads_per_minute: 10,
    })
}

#[tokio::test]
async fn published_recipes_can_be_searched_by_their_ingredients() {
    let app = app("ingredient-search");
    let written = json!({
        "license": "CC0-1.0", "title": "Tomatensalat",
        "ingredients": [{"text": "300 g Tomaten"}, {"text": "1 EL Olivenöl"}]
    });
    let structured = json!({
        "license": "CC0-1.0", "title": "Linsen pur",
        "ingredients": [{"ingredient_id": "red-lentils-dry", "amount": "250", "unit": "g"}]
    });
    for (key, body) in [
        ("ingredient-key-000001", &written),
        ("ingredient-key-000002", &structured),
    ] {
        let id = submitted(&app, RECIPES, key, body).await;
        accept(&app, &id, None).await;
    }
    let found = |query: &'static str| {
        let app = app.clone();
        async move {
            let (status, list) = public(&app, &format!("/v1/recipes?{query}")).await;
            assert_eq!(status, StatusCode::OK, "{query}");
            list["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["title"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(found("ingredient=tomaten").await, ["Tomatensalat"]);
    assert_eq!(found("ingredient=OLIVEN%20tomat").await, ["Tomatensalat"]);
    // A line that names a catalogue ingredient is found by that ingredient's name and id.
    assert_eq!(found("ingredient=lentils").await, ["Linsen pur"]);
    assert_eq!(found("ingredient=pizza").await, Vec::<String>::new());
    assert_eq!(
        found("ingredient=tomaten&q=linsen").await,
        Vec::<String>::new()
    );
    for query in ["ingredient=", "ingredient=a&ingredient=b"] {
        let (status, body) = public(&app, &format!("/v1/recipes?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(code(&body), "invalid_query");
    }
}

#[tokio::test]
async fn published_titles_can_be_searched() {
    let app = app("search");
    let mut ids = std::collections::BTreeMap::new();
    for (number, title) in ["Rote Linsensuppe", "Linsensalat mit Feta", "Ofengemüse"]
        .iter()
        .enumerate()
    {
        let key = format!("search-key-{number:06}");
        let id = submitted(&app, RECIPES, &key, &titled(title, None)).await;
        accept(&app, &id, None).await;
        ids.insert(*title, published_id("rec", &id));
    }
    let found = |query: &'static str| {
        let app = app.clone();
        async move {
            let (status, list) = public(&app, &format!("/v1/recipes?{query}")).await;
            assert_eq!(status, StatusCode::OK, "{query}");
            let mut titles: Vec<String> = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["title"].as_str().unwrap().to_owned())
                .collect();
            titles.sort();
            titles
        }
    };
    // Part of a word, any case; every word must occur; other filters still apply.
    assert_eq!(
        found("q=linsen").await,
        ["Linsensalat mit Feta", "Rote Linsensuppe"]
    );
    assert_eq!(found("q=LINSEN%20rote").await, ["Rote Linsensuppe"]);
    assert_eq!(found("q=%20ofengem%C3%BCse%20").await, ["Ofengemüse"]);
    assert_eq!(found("q=linsen&language=en").await, Vec::<String>::new());
    assert_eq!(found("q=pizza").await, Vec::<String>::new());
    for query in ["q=", "q=%20", "q=a&q=b", &format!("q={}", "a".repeat(101))] {
        let (status, body) = public(&app, &format!("/v1/recipes?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(code(&body), "invalid_query");
    }
    // A revision is found by its own title, not by the one it replaced.
    let item = &ids["Ofengemüse"];
    let next = submitted(
        &app,
        RECIPES,
        "search-key-revision",
        &titled("Blechgemüse", Some(item)),
    )
    .await;
    accept(&app, &next, None).await;
    assert_eq!(found("q=ofen").await, Vec::<String>::new());
    assert_eq!(found("q=blech").await, ["Blechgemüse"]);
}

#[tokio::test]
async fn reading_has_a_ceiling_per_minute() {
    let app = read_side("read-limit", 3, None).unwrap();
    for path in ["/v1/recipes", "/v1/tags", "/v1/ingredients"] {
        assert_eq!(public(&app, path).await.0, StatusCode::OK, "{path}");
    }
    let response = app
        .clone()
        .oneshot(Request::get("/v1/recipes").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()["retry-after"], "60");
    assert_eq!(code(&public(&app, "/v1/tags").await.1), "too_many_reads");
    // Uploading, moderating and the service description are not readers.
    assert_eq!(public(&app, "/health").await.0, StatusCode::OK);
    assert_eq!(public(&app, "/openapi.json").await.0, StatusCode::OK);
    assert_eq!(moderator(&app, QUEUE).await.0, StatusCode::OK);
    submitted(&app, RECIPES, KEY, &plain_recipe()).await;
}

async fn from_origin(
    app: &Router,
    request: axum::http::request::Builder,
    origin: &str,
) -> axum::response::Response {
    app.clone()
        .oneshot(
            request
                .header("origin", origin)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn browsers_of_configured_origins_may_call_the_api() {
    const APP: &str = "https://app.example";
    let header = |response: &axum::response::Response, name: &str| {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    };
    // Off by default: no header, and a preflight is just an unknown method.
    let off = read_side("cors-off", 0, None).unwrap();
    let response = from_origin(&off, Request::get("/v1/recipes"), APP).await;
    assert_eq!(header(&response, "access-control-allow-origin"), None);

    let listed = read_side(
        "cors-list",
        0,
        Some("https://app.example, http://localhost:5173"),
    )
    .unwrap();
    let response = from_origin(&listed, Request::get("/v1/recipes"), APP).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header(&response, "access-control-allow-origin").as_deref(),
        Some(APP)
    );
    assert_eq!(header(&response, "vary").as_deref(), Some("origin"));
    let response = from_origin(&listed, Request::get("/v1/recipes"), "https://evil.example").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, "access-control-allow-origin"), None);
    // The preflight of an upload or a moderation call, and an error answer, carry it too.
    let preflight = Request::builder()
        .method("OPTIONS")
        .uri(RECIPES)
        .header("access-control-request-method", "POST")
        .header(
            "access-control-request-headers",
            "authorization,content-type,idempotency-key",
        );
    let response = from_origin(&listed, preflight, "http://localhost:5173").await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        header(&response, "access-control-allow-origin").as_deref(),
        Some("http://localhost:5173")
    );
    assert_eq!(
        header(&response, "access-control-allow-headers").as_deref(),
        Some("authorization, content-type, idempotency-key")
    );
    let response = from_origin(&listed, Request::get(QUEUE), APP).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        header(&response, "access-control-allow-origin").as_deref(),
        Some(APP)
    );

    let any = read_side("cors-any", 0, Some("*")).unwrap();
    let response = from_origin(
        &any,
        Request::get("/v1/recipes"),
        "https://anything.example",
    )
    .await;
    assert_eq!(
        header(&response, "access-control-allow-origin").as_deref(),
        Some("*")
    );
    assert_eq!(header(&response, "access-control-allow-credentials"), None);

    for wrong in [
        "app.example",
        "https://app.example/path",
        "https://app.example/",
        "ftp://x",
        "https://a.example,",
    ] {
        assert!(read_side("cors-wrong", 0, Some(wrong)).is_err(), "{wrong}");
    }
}
