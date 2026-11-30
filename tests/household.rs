//! Protected household acceptance tests.
#![allow(clippy::unwrap_used)]
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;
const TOKEN: &str = "test_household_operator_token_123456789";
async fn request(
    app: &axum::Router,
    method: &str,
    path: &str,
    value: Value,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(value.to_string())).unwrap())
        .await
        .unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let status = response.status();
    (
        status,
        serde_json::from_slice(&to_bytes(response.into_body(), 1_048_576).await.unwrap()).unwrap(),
    )
}
#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn profiles_enforce_access_revision_constraints_restart_export_and_removal() {
    let path = std::env::temp_dir().join(format!("mealshop-household-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let catalogue = include_str!("../data/catalogue.json");
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    for token in [None, Some("wrong")] {
        assert_eq!(
            request(&app, "GET", "/api/household/profiles", Value::Null, token)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            request(
                &app,
                "PUT",
                "/api/household/profiles",
                json!({"expected_revision":0,"members":[]}),
                token
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
    }
    let members = json!([{"id":"parent","name":"Local parent","allergies":["milk"],"excluded_ingredients":["oats"],"disliked_ingredients":["chia"]},{"id":"child","name":"Local child","allergies":[],"excluded_ingredients":[],"disliked_ingredients":[]}]);
    let write = json!({"expected_revision":0,"members":members});
    let saved = request(
        &app,
        "PUT",
        "/api/household/profiles",
        write.clone(),
        Some(TOKEN),
    )
    .await;
    assert_eq!(saved.0, StatusCode::OK);
    assert_eq!(saved.1["revision"], 1);
    assert_eq!(
        request(&app, "PUT", "/api/household/profiles", write, Some(TOKEN))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let evaluation = json!({"member_ids":["child","parent"],"ingredient_ids":["Haferkorn","chia"]});
    let result = request(
        &app,
        "POST",
        "/api/household/evaluate",
        evaluation,
        Some(TOKEN),
    )
    .await
    .1;
    assert_eq!(result["status"], "blocked");
    assert_eq!(result["excluded_ingredients"], json!(["oats"]));
    assert_eq!(result["disliked_ingredients"], json!(["chia"]));
    let result = request(
        &app,
        "POST",
        "/api/household/evaluate",
        json!({"member_ids":["parent"],"ingredient_ids":["chia","unknown"]}),
        Some(TOKEN),
    )
    .await
    .1;
    assert_eq!(result["status"], "review_required");
    assert_eq!(result["unknown_ingredients"], json!(["unknown"]));
    assert!(mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).is_err());
    drop(app);
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/household/profiles",
            Value::Null,
            Some(TOKEN)
        )
        .await
        .1,
        saved.1
    );
    assert_eq!(
        request(
            &app,
            "PUT",
            "/api/household/profiles",
            json!({"expected_revision":1,"members":[]}),
            Some(TOKEN)
        )
        .await
        .0,
        StatusCode::OK
    );
    drop(app);
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/household/profiles",
            Value::Null,
            Some(TOKEN)
        )
        .await
        .1["members"],
        json!([])
    );
    drop(app);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn invalid_profiles_and_interrupted_writes_fail_without_exposing_or_replacing_data() {
    let path =
        std::env::temp_dir().join(format!("mealshop-household-errors-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let catalogue = include_str!("../data/catalogue.json");
    assert!(mealshop_server::household_router(catalogue, &path, "short".to_owned()).is_err());
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    let invalid = json!({"expected_revision":0,"members":[{"id":"person","name":"Test","allergies":[],"excluded_ingredients":["not-in-catalogue"],"disliked_ingredients":[]}]});
    assert_eq!(
        request(&app, "PUT", "/api/household/profiles", invalid, Some(TOKEN))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    std::fs::write(path.join(".pending"), "interrupted").unwrap();
    for _ in 0..2 {
        assert_eq!(
            request(
                &app,
                "PUT",
                "/api/household/profiles",
                json!({"expected_revision":0,"members":[]}),
                Some(TOKEN)
            )
            .await
            .0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
    assert!(!path.join("profiles.json").exists());
    drop(app);
    assert!(mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).is_err());
    assert!(!path.join(".household.lock").exists());
    std::fs::remove_file(path.join(".pending")).unwrap();
    std::fs::write(path.join("profiles.json"), "corrupt").unwrap();
    assert!(mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).is_err());
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn structured_allergens_and_reader_permissions_apply_to_all_attendees() {
    let path =
        std::env::temp_dir().join(format!("mealshop-household-roles-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let reader = "read_only_household_test_credential_12345";
    let catalogue = include_str!("../data/catalogue.json");
    let app = mealshop_server::household_router_with_reader(
        catalogue,
        &path,
        TOKEN.to_owned(),
        Some(reader.to_owned()),
    )
    .unwrap();
    let members = json!([{"id":"one","name":"Demo one","allergies":[],"allergen_ids":["milk"],"intolerances":["unmapped personal condition"],"excluded_ingredients":[],"disliked_ingredients":["milk-1-5-pasteurised"]},{"id":"two","name":"Demo two","allergies":[],"allergen_ids":["soy"],"intolerances":[],"excluded_ingredients":[],"disliked_ingredients":[]}]);
    let input = json!({"expected_revision":0,"members":members});
    assert_eq!(
        request(
            &app,
            "PUT",
            "/api/household/profiles",
            input.clone(),
            Some(reader)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, "PUT", "/api/household/profiles", input, Some(TOKEN))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/household/profiles",
            Value::Null,
            Some(reader)
        )
        .await
        .1["members"],
        members
    );
    let result=request(&app,"POST","/api/household/evaluate",json!({"member_ids":["one","two"],"ingredient_ids":["milk-1-5-pasteurised","tofu","milk-1-5-lactose-free-pasteurised"]}),Some(reader)).await;
    assert_eq!(result.0, StatusCode::OK);
    assert_eq!(result.1["status"], "blocked");
    assert_eq!(result.1["allergen_matches"].as_array().unwrap().len(), 3);
    let result = request(
        &app,
        "POST",
        "/api/household/evaluate",
        json!({"member_ids":["one"],"ingredient_ids":["drinking-water","unknown"]}),
        Some(reader),
    )
    .await
    .1;
    assert_eq!(result["status"], "review_required");
    assert_eq!(
        request(&app, "GET", "/api/household/allergens", Value::Null, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/household/allergens",
            Value::Null,
            Some(reader)
        )
        .await
        .1["groups"]
            .as_array()
            .unwrap()
            .len(),
        14
    );
    assert_eq!(
        request(
            &app,
            "PUT",
            "/api/household/profiles",
            json!({"expected_revision":1,"members":[]}),
            Some(reader)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/household/evaluate",
            json!({"member_ids":["missing"],"ingredient_ids":["tofu"]}),
            Some(reader)
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    drop(app);
    let app = mealshop_server::household_router_with_reader(
        catalogue,
        &path,
        TOKEN.to_owned(),
        Some(reader.to_owned()),
    )
    .unwrap();
    assert_eq!(
        request(
            &app,
            "GET",
            "/api/household/profiles",
            Value::Null,
            Some(reader)
        )
        .await
        .1["members"],
        members
    );
    drop(app);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn declared_taste_is_a_replaceable_statement_per_person_and_never_history() {
    let path = std::env::temp_dir().join(format!("mealshop-taste-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let catalogue = include_str!("../data/catalogue.json");
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    let person = |id: &str| json!({"id":id,"name":id,"allergies":[],"excluded_ingredients":[],"disliked_ingredients":[]});
    let saved = request(
        &app,
        "PUT",
        "/api/household/profiles",
        json!({"expected_revision":0,"members":[person("parent"),person("child")]}),
        Some(TOKEN),
    )
    .await;
    assert_eq!(saved.0, StatusCode::OK);
    let empty = request(
        &app,
        "GET",
        "/api/household/taste",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    assert_eq!(empty.0, StatusCode::OK);
    assert_eq!(empty.1["revision"], 0);
    assert_eq!(empty.1["basis"], "declared_at_setup");
    assert_eq!(empty.1["people"], json!({}));
    assert_eq!(
        request(&app, "GET", "/api/household/taste", Value::Null, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let dish = |n: u8, rating: &str| json!({"id":format!("rec-{n:032x}"),"title":format!("Synthetic dish {n}"),"language":"de","tags":["vegan","high-protein"],"rating":rating});
    let source = "https://recipes.example";
    let write = json!({"expected_revision":0,"source":source,"dishes":[dish(1,"like"),dish(2,"dislike"),dish(3,"neutral")]});
    let first = request(
        &app,
        "PUT",
        "/api/household/people/parent/taste",
        write.clone(),
        Some(TOKEN),
    )
    .await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(first.1["revision"], 1);
    let stored = &first.1["people"]["parent"];
    assert_eq!(stored["source"], source);
    assert!(stored["declared_at"].as_i64().unwrap() > 0);
    // The person's own order is kept.
    assert_eq!(stored["dishes"][1]["rating"], "dislike");
    // A stale revision, an unknown person and malformed statements change nothing.
    assert_eq!(
        request(
            &app,
            "PUT",
            "/api/household/people/parent/taste",
            write.clone(),
            Some(TOKEN)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let mut missing = write.clone();
    missing["expected_revision"] = json!(1);
    assert_eq!(
        request(
            &app,
            "PUT",
            "/api/household/people/nobody/taste",
            missing,
            Some(TOKEN)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    for (field, value) in [
        ("dishes", json!([])),
        ("dishes", json!([dish(1, "like"), dish(1, "dislike")])),
        ("dishes", json!([dish(1, "love")])),
        (
            "dishes",
            json!([{"id":"recipe-00000001","title":"Local","rating":"like"}]),
        ),
        (
            "dishes",
            json!((1..=25).map(|n| dish(n, "like")).collect::<Vec<_>>()),
        ),
        ("source", json!("http://recipes.example")),
        ("source", json!("https://recipes.example/path?x=1")),
    ] {
        let mut bad = write.clone();
        bad["expected_revision"] = json!(1);
        bad[field] = value;
        assert_eq!(
            request(
                &app,
                "PUT",
                "/api/household/people/parent/taste",
                bad,
                Some(TOKEN)
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field}"
        );
    }
    // Training again replaces the statement of that person only; it survives a restart.
    let child = request(
        &app,
        "PUT",
        "/api/household/people/child/taste",
        json!({"expected_revision":1,"source":source,"dishes":[dish(7,"like")]}),
        Some(TOKEN),
    )
    .await;
    assert_eq!(child.0, StatusCode::OK);
    let again = request(
        &app,
        "PUT",
        "/api/household/people/parent/taste",
        json!({"expected_revision":2,"source":source,"dishes":[dish(9,"like")]}),
        Some(TOKEN),
    )
    .await;
    assert_eq!(
        again.1["people"]["parent"]["dishes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        again.1["people"]["child"]["dishes"][0]["id"],
        dish(7, "like")["id"]
    );
    drop(app);
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    let reopened = request(
        &app,
        "GET",
        "/api/household/taste",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    assert_eq!(reopened.1, again.1);
    // Declared taste is not cooking history and does not switch learning on.
    let history = request(
        &app,
        "GET",
        "/api/household/history",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    assert_eq!(history.0, StatusCode::OK, "{}", history.1);
    assert!(!history.1.to_string().contains("Synthetic dish"));
    // Erasing one person leaves the other; a removed person's statement is no longer shown.
    let erased = request(
        &app,
        "DELETE",
        "/api/household/people/parent/taste",
        json!({"expected_revision":3}),
        Some(TOKEN),
    )
    .await;
    assert_eq!(erased.0, StatusCode::OK);
    assert!(erased.1["people"].get("parent").is_none());
    assert_eq!(
        request(
            &app,
            "DELETE",
            "/api/household/people/parent/taste",
            json!({"expected_revision":4}),
            Some(TOKEN)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let profiles = request(
        &app,
        "GET",
        "/api/household/profiles",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    let removed = request(
        &app,
        "PUT",
        "/api/household/profiles",
        json!({"expected_revision":profiles.1["revision"],"members":[person("parent")]}),
        Some(TOKEN),
    )
    .await;
    assert_eq!(removed.0, StatusCode::OK, "{}", removed.1);
    let after = request(
        &app,
        "GET",
        "/api/household/taste",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    assert_eq!(after.1["people"], json!({}));
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn a_client_hands_in_a_liked_dish_as_a_waiting_suggestion() {
    let path = std::env::temp_dir().join(format!("mealshop-hand-in-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let catalogue = include_str!("../data/catalogue.json");
    let app = mealshop_server::household_router(catalogue, &path, TOKEN.to_owned()).unwrap();
    let source = format!("https://recipes.example/v1/recipes/rec-{:032x}", 7);
    let body = json!({"source_url":source,"note":"Liked at setup. CC0-1.0.",
        "original":{"title":"Synthetic soup","author":"Synthetic cook","language":"de","yield_text":"4 servings",
            "ingredients":["250 g rote Linsen","1 Zwiebel"],"steps":[{"text":"Kochen.","section":null}],
            "prep_time":null,"cook_time":null,"total_time":null}});
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/household/suggestions",
            body.clone(),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let first = request(
        &app,
        "POST",
        "/api/household/suggestions",
        body.clone(),
        Some(TOKEN),
    )
    .await;
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.1);
    assert_eq!(first.1["replayed"], false);
    // Handing in the same dish again does not create a second entry.
    let again = request(
        &app,
        "POST",
        "/api/household/suggestions",
        body.clone(),
        Some(TOKEN),
    )
    .await;
    assert_eq!(again.0, StatusCode::OK);
    assert_eq!(again.1["id"], first.1["id"]);
    let listed = request(
        &app,
        "GET",
        "/api/household/suggestions",
        Value::Null,
        Some(TOKEN),
    )
    .await;
    let waiting = listed.1["suggestions"].as_array().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["source_url"], source);
    assert_eq!(
        waiting[0]["original"]["ingredients"][0],
        "250 g rote Linsen"
    );
    // It is never a recipe by itself, and an empty or unsafe candidate is refused.
    let mut empty = body.clone();
    empty["original"] = json!({"title":null,"author":null,"language":null,"yield_text":null,"ingredients":[],"steps":[],"prep_time":null,"cook_time":null,"total_time":null});
    let mut unsafe_source = body;
    unsafe_source["source_url"] = json!("http://recipes.example/x");
    for bad in [empty, unsafe_source, json!({"original":"text"})] {
        assert_eq!(
            request(&app, "POST", "/api/household/suggestions", bad, Some(TOKEN))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}
