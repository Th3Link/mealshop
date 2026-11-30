#![allow(clippy::unwrap_used, clippy::too_many_lines)]
use super::library_tests::{Fixture, home, join, recipe};
use super::tests::call;
use super::*;

const UPLOAD: &str = "synthetic-upload-secret-of-at-least-32-bytes";
const MODERATOR: &str = "synthetic-moderator-secret-of-at-least-32-bytes";

/// The real recipe service on a loopback port, with its own data directory.
async fn service(fixture: &Fixture) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = mealshop_interdata::router(mealshop_interdata::Config {
        upload_secret: Some(UPLOAD.to_owned()),
        moderator_secret: Some(MODERATOR.to_owned()),
        access_token: None,
        read_access: mealshop_interdata::ReadAccess::Public,
        read_token: None,
        moderation_view: mealshop_interdata::ModerationView::Moderators,
        micro_model: None,
        frontier_model: None,
        data_dir: fixture.root.join("interdata"),
        cdn_origin: None,
        capacity: 100,
        uploads_per_minute: 100,
        reads_per_minute: 0,
        cors_origins: None,
    })
    .unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn a_cook_uploads_and_the_owner_moderates_through_the_real_service() {
    let fixture = Fixture::new().await;
    let app = fixture.app_with(Some(service(&fixture).await)).await;
    let home = home(&app, "alice").await;
    let base = format!("/api/households/{home}");
    join(&app, &base, "alice", "bob", "editor").await;
    join(&app, &base, "alice", "carol", "reader").await;
    let link = format!("{base}/interdata");
    let saved = call(
        &app,
        Some("bob"),
        "POST",
        &format!("{base}/domain/api/recipes"),
        recipe(),
    )
    .await
    .1;
    let id = saved["id"].as_str().unwrap();
    let share = json!({"recipe_id": id, "revision": 1, "dedicate": true});

    // Nothing is offered to strangers, and nothing works before the owner stored a token.
    assert_eq!(
        call(&app, Some("mallory"), "GET", &link, json!({})).await.0,
        StatusCode::FORBIDDEN
    );
    let (_, view) = call(&app, Some("bob"), "GET", &link, json!({})).await;
    assert_eq!(view["upload_ready"], false);
    assert_eq!(view["owner"], false);
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "POST",
            &format!("{link}/uploads"),
            share.clone()
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"code":"interdata_upload_token_missing"})
        )
    );

    // Only the owner stores tokens; they are never handed back.
    let tokens = json!({"upload_token": UPLOAD, "moderator_token": MODERATOR});
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "PUT",
            &format!("{link}/tokens"),
            tokens.clone()
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "PUT",
            &format!("{link}/tokens"),
            json!({"upload_token": "too short"})
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"code":"interdata_token_invalid"})
        )
    );
    let (status, stored) = call(
        &app,
        Some("alice"),
        "PUT",
        &format!("{link}/tokens"),
        tokens,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stored, json!({"upload_ready":true,"moderation_ready":true}));
    let (_, view) = call(&app, Some("alice"), "GET", &link, json!({})).await;
    assert!(!view.to_string().contains("synthetic"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = fixture.root.join("data").join(&home).join("interdata.json");
        assert_eq!(
            std::fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // The preview is exactly what is sent: the entered quantity, the catalogue id, no guess.
    let (status, preview) = call(
        &app,
        Some("bob"),
        "GET",
        &format!("{link}/recipes/{id}/1"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        preview["content"],
        json!({"license":"CC0-1.0","title":"Original collection recipe","language":"en",
            "servings":2,"ingredients":[{"ingredient_id":"oats","text":"100.500000 g Oats",
            "amount":"100.500000","unit":"g"}]})
    );
    assert_eq!(preview["submission"], Value::Null);

    // A reader cannot upload, and the dedication is never assumed.
    assert_eq!(
        call(
            &app,
            Some("carol"),
            "POST",
            &format!("{link}/uploads"),
            share.clone()
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "POST",
            &format!("{link}/uploads"),
            json!({"recipe_id": id, "revision": 1, "dedicate": false})
        )
        .await
        .1,
        json!({"code":"interdata_dedication_required"})
    );
    let (status, first) = call(
        &app,
        Some("bob"),
        "POST",
        &format!("{link}/uploads"),
        share.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["repeated"], false);
    let submission = first["upload"]["submission"].as_str().unwrap().to_owned();
    let (_, again) = call(&app, Some("bob"), "POST", &format!("{link}/uploads"), share).await;
    assert_eq!(again["repeated"], true);
    assert_eq!(again["upload"]["submission"], submission.as_str());
    assert!(
        !first.to_string().contains("mealshop-"),
        "replay key stays private"
    );

    let (_, list) = call(
        &app,
        Some("carol"),
        "GET",
        &format!("{link}/uploads"),
        json!({}),
    )
    .await;
    assert_eq!(list["reachable"], true);
    assert_eq!(list["uploads"].as_array().unwrap().len(), 1);
    assert_eq!(list["uploads"][0]["state"]["status"], "received");
    let (status, report) = call(
        &app,
        Some("bob"),
        "GET",
        &format!("{link}/uploads/{submission}/checks"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["lines"][0]["ingredient"]["status"], "matched");
    let foreign = "sub-00000000000000000000000000000000";
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "GET",
            &format!("{link}/uploads/{foreign}/checks"),
            json!({})
        )
        .await
        .1,
        json!({"code":"interdata_upload_unknown"})
    );

    // Moderation is the owner's, and only the documented part of it is forwarded.
    let moderation = format!("{link}/moderation");
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "GET",
            &format!("{moderation}/queue"),
            json!({})
        )
        .await,
        (
            StatusCode::FORBIDDEN,
            json!({"code":"interdata_owner_required"})
        )
    );
    let (status, queue) = call(
        &app,
        Some("alice"),
        "GET",
        &format!("{moderation}/queue?kind=recipe&limit=10"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(queue["pending"], 1);
    assert_eq!(queue["submissions"][0]["id"], submission.as_str());
    for path in [
        "queue?limit=1&x=1",
        "queue?after=../x",
        "secrets",
        "submissions/x",
    ] {
        assert_eq!(
            call(
                &app,
                Some("alice"),
                "GET",
                &format!("{moderation}/{path}"),
                json!({})
            )
            .await
            .0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let item = format!("{moderation}/submissions/{submission}");
    let (status, detail) = call(&app, Some("alice"), "GET", &item, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["content"]["title"], "Original collection recipe");
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "POST",
            &format!("{item}/decision"),
            json!({"decision":"reject","reviewer":"Alice"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the service wants a reason"
    );
    let (_, unconfigured) = call(
        &app,
        Some("alice"),
        "POST",
        &format!("{item}/model-checks"),
        json!({"stage":"micro","reviewer":"Alice"}),
    )
    .await;
    assert_eq!(
        unconfigured,
        json!({"code":"interdata_model_not_configured"})
    );
    let (status, decided) = call(
        &app,
        Some("alice"),
        "POST",
        &format!("{item}/decision"),
        json!({"decision":"accept","reviewer":"Alice"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    let published = decided["published"].as_str().unwrap().to_owned();
    assert!(published.starts_with("rec-"));
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "POST",
            &format!("{item}/decision"),
            json!({"decision":"return","reviewer":"Alice","reason":"Changed my mind"})
        )
        .await,
        (
            StatusCode::CONFLICT,
            json!({"code":"interdata_already_decided"})
        )
    );
    let (_, list) = call(
        &app,
        Some("bob"),
        "GET",
        &format!("{link}/uploads"),
        json!({}),
    )
    .await;
    assert_eq!(list["uploads"][0]["state"]["published"], published.as_str());
    let (status, _) = call(
        &app,
        Some("alice"),
        "POST",
        &format!("{item}/withdrawal"),
        json!({"reviewer":"Alice","reason":"Synthetic withdrawal"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A token the service refuses is named as such, and the owner can remove a token again.
    let wrong = json!({"moderator_token": "another-synthetic-secret-of-at-least-32-bytes"});
    call(&app, Some("alice"), "PUT", &format!("{link}/tokens"), wrong).await;
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "GET",
            &format!("{moderation}/stats"),
            json!({})
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"code":"interdata_token_rejected"})
        )
    );
    let (_, cleared) = call(
        &app,
        Some("alice"),
        "PUT",
        &format!("{link}/tokens"),
        json!({"moderator_token": ""}),
    )
    .await;
    assert_eq!(
        cleared,
        json!({"upload_ready":true,"moderation_ready":false})
    );
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "GET",
            &format!("{moderation}/stats"),
            json!({})
        )
        .await
        .1,
        json!({"code":"interdata_moderator_token_missing"})
    );
}

#[tokio::test]
async fn published_recipes_are_browsed_and_read_by_members_who_may_add_recipes() {
    let fixture = Fixture::new().await;
    let app = fixture.app_with(Some(service(&fixture).await)).await;
    let home = home(&app, "alice").await;
    let base = format!("/api/households/{home}");
    join(&app, &base, "alice", "bob", "editor").await;
    join(&app, &base, "alice", "carol", "reader").await;
    let link = format!("{base}/interdata");
    let browse = format!("{link}/published");
    let tokens = json!({"upload_token": UPLOAD, "moderator_token": MODERATOR});
    let stored = call(
        &app,
        Some("alice"),
        "PUT",
        &format!("{link}/tokens"),
        tokens,
    )
    .await;
    assert_eq!(stored.0, StatusCode::OK, "{}", stored.1);
    let saved = call(
        &app,
        Some("bob"),
        "POST",
        &format!("{base}/domain/api/recipes"),
        recipe(),
    )
    .await
    .1;
    let (_, first) = call(
        &app,
        Some("bob"),
        "POST",
        &format!("{link}/uploads"),
        json!({"recipe_id": saved["id"], "revision": 1, "dedicate": true}),
    )
    .await;
    let submission = first["upload"]["submission"].as_str().unwrap();

    // Nothing is published yet.
    let (status, empty) = call(&app, Some("bob"), "GET", &browse, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["items"], json!([]));
    let (status, _) = call(
        &app,
        Some("alice"),
        "POST",
        &format!("{link}/moderation/submissions/{submission}/decision"),
        json!({"decision":"accept","reviewer":"Alice"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, listed) = call(
        &app,
        Some("bob"),
        "GET",
        &format!("{browse}?q=COLLECTION"),
        json!({}),
    )
    .await;
    assert_eq!(listed["items"][0]["title"], "Original collection recipe");
    let id = listed["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "GET",
            &format!("{browse}?q=nothing%20like%20it"),
            json!({})
        )
        .await
        .1["items"],
        json!([])
    );
    let (status, item) = call(
        &app,
        Some("bob"),
        "GET",
        &format!("{browse}/{id}"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        item["content"]["ingredients"][0]["text"],
        "100.500000 g Oats"
    );
    assert_eq!(item["checks"]["lines"][0]["ingredient"]["id"], "oats");
    assert_eq!(item["license"], "CC0-1.0");

    // Readers do not add recipes, strangers see nothing, and only documented queries pass.
    assert_eq!(
        call(&app, Some("carol"), "GET", &browse, json!({})).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, Some("mallory"), "GET", &browse, json!({}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    for bad in ["?x=1", "?language=fr", "?after=../x", "?q=%00"] {
        assert_eq!(
            call(
                &app,
                Some("bob"),
                "GET",
                &format!("{browse}{bad}"),
                json!({})
            )
            .await
            .1,
            json!({"code":"interdata_query_invalid"}),
            "{bad}"
        );
    }
    for bad in ["rec-1", "ing-00000000000000000000000000000000", "..%2Fv1"] {
        assert_eq!(
            call(
                &app,
                Some("bob"),
                "GET",
                &format!("{browse}/{bad}"),
                json!({})
            )
            .await
            .0,
            StatusCode::NOT_FOUND,
            "{bad}"
        );
    }
    // A withdrawn item answers 410 and leaves the list.
    call(
        &app,
        Some("alice"),
        "POST",
        &format!("{link}/moderation/submissions/{submission}/withdrawal"),
        json!({"reviewer":"Alice","reason":"Synthetic withdrawal"}),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Some("bob"),
            "GET",
            &format!("{browse}/{id}"),
            json!({})
        )
        .await
        .0,
        StatusCode::GONE
    );
    assert_eq!(
        call(&app, Some("bob"), "GET", &browse, json!({})).await.1["items"],
        json!([])
    );
}

#[tokio::test]
async fn an_unreachable_service_is_reported_and_nothing_is_marked_uploaded() {
    let fixture = Fixture::new().await;
    // A loopback port nothing listens on.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let app = fixture.app_with(Some(url)).await;
    let home = home(&app, "alice").await;
    let base = format!("/api/households/{home}");
    let saved = call(
        &app,
        Some("alice"),
        "POST",
        &format!("{base}/domain/api/recipes"),
        recipe(),
    )
    .await
    .1;
    call(
        &app,
        Some("alice"),
        "PUT",
        &format!("{base}/interdata/tokens"),
        json!({"upload_token": UPLOAD}),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "POST",
            &format!("{base}/interdata/uploads"),
            json!({"recipe_id": saved["id"], "revision": 1, "dedicate": true})
        )
        .await,
        (
            StatusCode::BAD_GATEWAY,
            json!({"code":"interdata_unreachable"})
        )
    );
    let (_, list) = call(
        &app,
        Some("alice"),
        "GET",
        &format!("{base}/interdata/uploads"),
        json!({}),
    )
    .await;
    assert_eq!(list["uploads"][0]["submission"], Value::Null);
    assert_eq!(
        call(
            &app,
            Some("alice"),
            "GET",
            &format!("{base}/interdata/recipes/recipe-00000099/1"),
            json!({})
        )
        .await
        .1,
        json!({"code":"interdata_recipe_not_found"})
    );
}

#[test]
fn only_what_the_cook_entered_is_sent_and_foreign_recipes_are_refused() {
    let detail = json!({
        "sharing_origin": {"kind":"owned"},
        "recipe": {"title":"Pfannkuchen","language":"de","author":"","servings":0,
            "parts":[{"id":"teig","name":"Teig"}],
            "lines":[
                {"ingredient_id":"oats","quantity":{"amount":"0250","unit":"g"},"grams":"0250"},
                {"ingredient_id":"oats","quantity":{"amount":"2","unit":"tbsp"}},
                {"ingredient_id":"household-rub","quantity":{"amount":"1","unit":"piece"}},
                {"ingredient_id":"oats","grams":"5","prepared_part":"teig"}],
            "steps":[{"instruction":"Verrühren.","part_id":"teig"},{"instruction":"Backen."}]},
        "display_lines":[
            {"name":"Oats","translations":{"de":{"name":"Haferkorn"}}},
            {"name":"Oats","translations":{"de":{"name":"Haferkorn"}}},
            {"name":"Hausgewürz","translations":null},
            {"name":"Oats","translations":null}]});
    assert_eq!(
        interdata::content(&detail).unwrap(),
        json!({"license":"CC0-1.0","title":"Pfannkuchen","language":"de","ingredients":[
            {"ingredient_id":"oats","text":"250 g Haferkorn","amount":"250","unit":"g"},
            {"ingredient_id":"oats","text":"2 EL Haferkorn","amount":"2","unit":"tbsp"},
            {"text":"1 Stück Hausgewürz","amount":"1","unit":"piece"}],
            "steps":[{"text":"Verrühren.","section":"Teig"},{"text":"Backen."}]})
    );
    for kind in ["imported", "captured"] {
        let mut foreign = detail.clone();
        foreign["sharing_origin"] = json!({"kind": kind});
        assert_eq!(interdata::content(&foreign), Err("interdata_source_only"));
    }
}

#[test]
fn the_service_address_is_https_or_loopback() {
    for good in ["https://mealshoprecipes.luehr.dev", "http://127.0.0.1:3100"] {
        assert!(interdata::service_url(good).is_ok(), "{good}");
    }
    for bad in [
        "http://recipes.example",
        "https://user:pw@recipes.example",
        "https://recipes.example/v1",
        "https://recipes.example/?a=1",
        "ftp://recipes.example",
    ] {
        assert!(interdata::service_url(bad).is_err(), "{bad}");
    }
    assert!(interdata::service_url(interdata::DEFAULT_URL).is_ok());
}
