use actix_web::{test, web, App};
use petmon::auth::AppState;
use petmon::{api, assets, mcp, middleware};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

async fn setup_pool() -> SqlitePool {
    use sqlx::sqlite::SqliteConnectOptions;
    use std::str::FromStr;
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .unwrap()
        .foreign_keys(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1) // single connection so in-memory DB is shared
        .connect_with(options)
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

#[tokio::test]
async fn migration_024_upgrades_the_released_schema_in_one_step() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations")
        .run_to(23, &pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO pets (id, name, created_at, updated_at)
             VALUES ('legacy', 'Legacy pet', '2026-06-01', '2026-06-01');
         INSERT INTO nutrition_records (id, pet_id, occurred_at, local_date, category, amount, created_at, updated_at, telegram_message_id)
             VALUES ('record', 'legacy', '2026-06-01T09:00:00', '2026-06-01', 'water', 10, '2026-06-01', '2026-06-01', 42);
         INSERT INTO elimination_records (id, pet_id, occurred_at, local_date, event_type, created_at, updated_at)
             VALUES ('offset-record', 'legacy', '2026-06-26 10:28:46.813212+00:00', '2026-06-26', 'pee', '2026-06-26', '2026-06-26');
         INSERT INTO elimination_classifiers (pet_id, model_version, model_json, sample_count, trained_at, created_at, updated_at)
             VALUES ('legacy', 2, '{\"obsolete\":true}', 42, '2026-06-01', '2026-06-01', '2026-06-01');",
    )
    .execute(&pool)
    .await
    .unwrap();

    petmon::db::run_schema_migrations(&pool).await.unwrap();
    // SQLx must recognize the combined migration on subsequent starts.
    petmon::db::run_schema_migrations(&pool).await.unwrap();
    let applied: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM _sqlx_migrations WHERE version > 23 ORDER BY version",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(applied, vec![24]);
    let record: (String, String, i64, Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT occurred_at, local_date, telegram_message_id, telegram_chat_id, telegram_thread_id, telegram_bot_id FROM nutrition_records WHERE id = 'record'",
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(
        record,
        (
            "2026-06-01T07:00:00.000000000Z".into(),
            "2026-06-01".into(),
            42,
            None,
            None,
            None
        )
    );
    let offset_timestamp: String = sqlx::query_scalar(
        "SELECT occurred_at FROM elimination_records WHERE id = 'offset-record'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(offset_timestamp, "2026-06-26T10:28:46.813212000Z");
    let classifier: (i64, String, i64, String, i64) = sqlx::query_as(
        "SELECT model_version, model_json, sample_count, trained_at, pending_retrain
         FROM elimination_classifiers WHERE pet_id = 'legacy'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(classifier, (0, "{}".into(), 0, "".into(), 1));
    sqlx::query(
        "SELECT telegram_chat_id, telegram_thread_id, telegram_bot_id FROM med_intake_records",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'idx_med_intake_telegram_delivery')")
        .fetch_one(&pool).await.unwrap());
    assert!(
        petmon::repo::instance_admins::bootstrap(&pool, &["operator".into()])
            .await
            .unwrap()
    );
    assert!(petmon::repo::instance_admins::contains(&pool, "operator")
        .await
        .unwrap());
}

/// Builds the /api/v1 slice only (used by CRUD tests).
/// Uses the same complete API registration as production.
macro_rules! build_app {
    ($state:expr) => {
        test::init_service(
            App::new().app_data($state.clone()).service(
                web::scope("/api/v1")
                    .wrap(middleware::auth::RequireAuth)
                    .configure(api::configure_full),
            ),
        )
        .await
    };
}

/// Builds the full app routing exactly as main.rs does, including MCP and assets.
/// Shared route registration prevents production/test routing drift.
macro_rules! build_full_app {
    ($state:expr) => {
        test::init_service(
            App::new()
                .wrap(actix_web::middleware::NormalizePath::trim())
                .app_data($state.clone())
                .service(
                    web::scope("/api/v1")
                        .wrap(middleware::auth::RequireAuth)
                        .configure(api::configure_full),
                )
                .service(
                    web::scope("/mcp")
                        .wrap(middleware::auth::RequireAuth)
                        .configure(mcp::transport::configure),
                )
                .configure(assets::configure),
        )
        .await
    };
}

// ── Auth behaviour ───────────────────────────────────────────────────────────

#[actix_web::test]
async fn health_is_public_when_auth_is_enabled() {
    // Simulate production: dev_mode=false, no OIDC configured yet but auth
    // middleware is active. Health must still return 200 without a token.
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get().uri("/api/v1/health").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "health endpoint must be publicly accessible"
    );
}

#[actix_web::test]
async fn protected_endpoint_returns_401_without_token() {
    let pool = setup_pool().await;
    // Seed at least one token so auth is "configured" and middleware is active
    let state = web::Data::new(AppState::new(pool.clone(), false, None, None));
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, created_at, last_used_at, active) \
         VALUES ('test-id', 'deadbeef', 'test', datetime('now'), NULL, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = build_app!(state);

    let req = test::TestRequest::get().uri("/api/v1/pets").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "pets endpoint must require auth");
}

// ── Routing: static assets must not require auth ─────────────────────────────

#[actix_web::test]
async fn frontend_root_is_served_without_auth() {
    // STATIC_DIR not set — assets::serve_frontend returns 503 with an HTML body,
    // but crucially it must NOT return 401 (i.e. auth middleware must not intercept it).
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/").to_request();
    let resp = test::call_service(&app, req).await;
    assert_ne!(
        resp.status(),
        401,
        "GET / must not be blocked by auth middleware"
    );
}

#[actix_web::test]
async fn frontend_spa_path_is_served_without_auth() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get()
        .uri("/nutrition/2025-01-01")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_ne!(
        resp.status(),
        401,
        "SPA routes must not be blocked by auth middleware"
    );
}

#[actix_web::test]
async fn frontend_static_files_include_cache_control_headers() {
    use std::fs;

    let dir = std::env::temp_dir().join(format!("petmon-static-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("index.html"), "<html></html>").unwrap();
    fs::write(dir.join("sw.js"), "// sw").unwrap();
    fs::write(dir.join("assets/app.js"), "console.log(1)").unwrap();

    let pool = setup_pool().await;
    let static_dir = dir.to_string_lossy().into_owned();
    let state = web::Data::new(AppState::new(pool, false, None, Some(static_dir)));
    let app = build_full_app!(state);

    let index_resp = test::call_service(
        &app,
        test::TestRequest::get().uri("/index.html").to_request(),
    )
    .await;
    assert_eq!(index_resp.status(), 200);
    assert_eq!(
        index_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-cache")
    );

    let sw_resp =
        test::call_service(&app, test::TestRequest::get().uri("/sw.js").to_request()).await;
    assert_eq!(sw_resp.status(), 200);
    assert_eq!(
        sw_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-cache")
    );

    let asset_resp = test::call_service(
        &app,
        test::TestRequest::get().uri("/assets/app.js").to_request(),
    )
    .await;
    assert_eq!(asset_resp.status(), 200);
    assert_eq!(
        asset_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable")
    );

    let spa_resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/nutrition/2025-01-01")
            .to_request(),
    )
    .await;
    assert_eq!(spa_resp.status(), 200);
    assert_eq!(
        spa_resp
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-cache")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[actix_web::test]
async fn mcp_endpoint_requires_auth() {
    let pool = setup_pool().await;
    // seed a token so auth is "configured"
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, created_at, last_used_at, active) \
         VALUES ('mcp-test-id', 'deadbeef2', 'mcp-test', datetime('now'), NULL, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::post()
        .uri("/mcp")
        .set_json(serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":null}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 401, "POST /mcp must require auth");
}

/// GET /mcp must not fall through to the SPA (text/html). Streamable HTTP clients
/// probe with Accept: text/event-stream after initialize.
#[actix_web::test]
async fn mcp_get_returns_method_not_allowed_not_html() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_get_00000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .insert_header(("Accept", "text/event-stream"))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 405, "GET /mcp must not return SPA HTML");
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.contains("application/json"),
        "GET /mcp must return JSON error, got content-type {ct:?}"
    );
    assert!(
        !ct.contains("text/html"),
        "GET /mcp must not return HTML (SPA fallback)"
    );
}

/// MCP notifications (no response body) use HTTP 202 per Streamable HTTP.
#[actix_web::test]
async fn mcp_notification_returns_202_accepted() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_notif_000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .insert_header(("Accept", "application/json, text/event-stream"))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized",
                "params": {}
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 202, "notifications must return 202 Accepted");
    let body = test::read_body(resp).await;
    assert!(body.is_empty(), "notification response must have no body");
}

/// tools/list must advertise MCP 2025-11-25 compliant names (no `/`).
#[actix_web::test]
async fn mcp_tools_list_names_have_no_slashes() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_toolnames_00000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/list",
                "params": null
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let tools = body["result"]["tools"].as_array().expect("tools array");
    assert!(!tools.is_empty(), "expected at least one tool");

    // MCP tool names: A-Z a-z 0-9 _ - . only (no slash). See CLAUDE.md / SEP-986.
    let is_valid_tool_name = |name: &str| -> bool {
        !name.is_empty()
            && name.len() <= 128
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    };
    for tool in tools {
        let name = tool["name"].as_str().expect("tool name");
        assert!(
            is_valid_tool_name(name),
            "tool name {name:?} must match MCP 2025-11-25 allowed characters"
        );
        assert!(
            !name.contains('/'),
            "tool name {name:?} must not contain '/'"
        );
    }
    let names: Vec<_> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"weight.records.create"));
    assert!(names.contains(&"weight.records.update"));
    assert!(names.contains(&"weight.records.tags"));
    assert!(names.contains(&"pets.list"));
    assert!(names.contains(&"health.meds.assignments.end"));
    assert!(names.contains(&"health.meds.assignments.delete"));
    assert!(names.contains(&"health.meds.bundles.list"));
    assert!(names.contains(&"health.meds.bundles.intake.create"));
    assert!(!names.iter().any(|n| n.contains('/')));
}

/// Legacy slash tool names remain callable aliases of the dotted names.
#[actix_web::test]
async fn mcp_tools_call_accepts_legacy_slash_alias() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_slash_alias_000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_full_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "pets/list",
                    "arguments": {}
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body["error"].is_null(),
        "legacy slash alias must succeed: {body}"
    );
    let text = body["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text");
    let pets: serde_json::Value = serde_json::from_str(text).expect("pets json");
    assert!(pets.is_array());
}

#[actix_web::test]
async fn sign_out_deletes_api_token() {
    let pool = setup_pool().await;
    let raw = "pm_api_signout_test_0000000000000000000000000000000000000000000000";
    let token_id = uuid::Uuid::new_v4().to_string();
    let hash = {
        let mut hasher = Sha256::new();
        hasher.update(raw.as_bytes());
        format!("{:x}", hasher.finalize())
    };
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, created_by, owner_subject, created_at, last_used_at, active) \
         VALUES (?, ?, ?, ?, ?, ?, datetime('now'), NULL, 1)",
    )
    .bind(&token_id)
    .bind(&hash)
    .bind("My Device")
    .bind("all")
    .bind("Alice")
    .bind("google-oauth2|alice")
    .execute(&pool)
    .await
    .unwrap();

    // Keep auth configured after sign-out so invalid tokens return 401, not 503.
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, created_at, last_used_at, active) \
         VALUES ('other-token', 'otherhash', 'other', 'all', datetime('now'), NULL, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = web::Data::new(AppState::new(pool.clone(), false, None, None));
    let app = build_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/auth/me")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        200,
        "token must authenticate before sign-out"
    );
    let me: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(me["kind"].as_str(), Some("api_token"));
    assert_eq!(me["subject"].as_str(), Some("google-oauth2|alice"));
    assert_eq!(me["display_name"].as_str(), Some("My Device"));
    assert_eq!(me["token_created_by"].as_str(), Some("Alice"));

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/auth/sign-out")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 204, "sign-out must return 204");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM api_tokens WHERE id = ?")
        .bind(&token_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "sign-out must permanently delete the API token");

    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/auth/me")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        401,
        "deleted token must no longer authenticate"
    );
}

#[actix_web::test]
async fn api_token_without_owner_subject_is_unauthorized() {
    let pool = setup_pool().await;
    let raw = "pm_api_no_owner_000000000000000000000000000000000000000000000000000";
    let hash = sha256_hex(raw);
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, created_at, last_used_at, active) \
         VALUES (?, ?, 'orphan', 'all', datetime('now'), NULL, 1)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&hash)
    .execute(&pool)
    .await
    .unwrap();

    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/auth/me")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        401,
        "API tokens without owner_subject must not authenticate"
    );
}

#[actix_web::test]
async fn auth_info_is_public_at_full_app_level() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/auth/info")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/auth/info must be publicly accessible"
    );
}

// ── Public routing ───────────────────────────────────────────────────────────

#[actix_web::test]
async fn api_docs_returns_swagger_html_without_auth() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/docs").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/docs must be publicly accessible"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("text/html"),
        "GET /api/docs must return HTML, got: {ct}"
    );
    let body = String::from_utf8(test::read_body(resp).await.to_vec()).unwrap();
    assert!(
        body.contains("swagger"),
        "response must contain swagger UI markup"
    );
}

#[actix_web::test]
async fn api_docs_openapi_yaml_returns_yaml_without_auth() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/docs/openapi.yaml")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/docs/openapi.yaml must be publicly accessible"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("yaml"),
        "GET /api/docs/openapi.yaml must return YAML, got: {ct}"
    );
}

#[actix_web::test]
async fn api_docs_is_not_caught_by_spa_fallback() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/docs").to_request();
    let resp = test::call_service(&app, req).await;
    // SPA fallback returns 503 (STATIC_DIR unset) or 200 with index.html.
    // Either way the body must NOT be an index.html SPA page.
    let body = String::from_utf8(test::read_body(resp).await.to_vec()).unwrap();
    assert!(
        !body.contains("<div id=\"root\">"),
        "GET /api/docs must not serve the React SPA"
    );
}

#[actix_web::test]
async fn api_docs_trailing_slash_is_not_caught_by_spa_fallback() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/docs/").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/docs/ must resolve to Swagger UI (not SPA or 404)"
    );
    let body = String::from_utf8(test::read_body(resp).await.to_vec()).unwrap();
    assert!(
        body.contains("swagger"),
        "GET /api/docs/ must return Swagger HTML, not SPA"
    );
}

#[actix_web::test]
async fn push_config_is_not_caught_by_spa_fallback() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/push/config")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/push/config must be registered (not SPA fallback)"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "GET /api/v1/push/config must return JSON, got: {ct}"
    );
    let body = String::from_utf8(test::read_body(resp).await.to_vec()).unwrap();
    assert!(
        !body.contains("<div id=\"root\">"),
        "GET /api/v1/push/config must not serve the React SPA"
    );
}

#[actix_web::test]
async fn api_docs_openapi_yaml_trailing_slash_serves_yaml() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/docs/openapi.yaml/")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/docs/openapi.yaml/ must resolve to YAML (trailing slash trimmed)"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("yaml"),
        "must return YAML content-type, got: {ct}"
    );
}

#[actix_web::test]
async fn app_info_is_public() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/v1/info").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/info must be publicly accessible"
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body.get("version").is_some(),
        "response must contain version field"
    );
    assert_eq!(body.get("demo_mode").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(body["timezone"], "UTC");
}

#[actix_web::test]
async fn app_info_reports_demo_mode() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new_with_tz(
        pool,
        false,
        None,
        None,
        chrono_tz::Asia::Tokyo,
        true,
        None,
    ));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/v1/info").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body.get("demo_mode").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(body["timezone"], "Asia/Tokyo");
}

#[actix_web::test]
async fn app_info_includes_med_intake_shortcut_icloud_url() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new_with_tz(
        pool,
        false,
        None,
        None,
        chrono_tz::UTC,
        false,
        Some("https://www.icloud.com/shortcuts/abc123def4".into()),
    ));
    let app = build_full_app!(state);

    let req = test::TestRequest::get().uri("/api/v1/info").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body.get("med_intake_shortcut_icloud_url")
            .and_then(|v| v.as_str()),
        Some("https://www.icloud.com/shortcuts/abc123def4")
    );
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Build a dev-mode app+state and return both.
macro_rules! build_dev_app {
    () => {{
        let pool = setup_pool().await;
        let state = web::Data::new(AppState::new(pool, true, None, None));
        let app = build_app!(state.clone());
        (app, state)
    }};
}

/// Create a pet via the API and return its UUID string.
/// Uses a macro so the opaque app type doesn't need to be named.
macro_rules! api_create_pet {
    ($app:expr, $name:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/pets")
            .set_json(serde_json::json!({ "name": $name, "species": "cat" }))
            .to_request();
        let resp = test::call_service($app, req).await;
        assert_eq!(resp.status(), 201, "failed to create pet '{}'", $name);
        let body: serde_json::Value = test::read_body_json(resp).await;
        body["id"].as_str().unwrap().to_string()
    }};
}

// ── CRUD ─────────────────────────────────────────────────────────────────────

#[actix_web::test]
async fn pets_crud() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    // Create
    let req = test::TestRequest::post()
        .uri("/api/v1/pets")
        .set_json(serde_json::json!({
            "name": "Whiskers",
            "species": "cat",
            "breed": "Siamese",
            "birth_date": "2021-05-10",
            "blood_type": "B",
            "color": "cream"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let pet_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["species"].as_str(), Some("cat"));
    assert_eq!(body["status"].as_str(), Some("active"));
    assert_eq!(body["breed"].as_str(), Some("Siamese"));
    assert_eq!(body["birth_date"].as_str(), Some("2021-05-10"));
    assert_eq!(body["blood_type"].as_str(), Some("B"));
    assert_eq!(body["color"].as_str(), Some("cream"));

    // Read
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/pets/{pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    // Delete
    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/pets/{pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

// ── Nutrition records ─────────────────────────────────────────────────────────

/// The server stores now as UTC while deriving the journal day in the configured zone.
#[actix_web::test]
async fn nutrition_record_default_occurred_at_uses_configured_timezone() {
    // Use Tokyo (UTC+9) — far enough from UTC that the hour differs detectably.
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new_with_tz(
        pool,
        true,
        None,
        None,
        "Asia/Tokyo".parse().unwrap(),
        false,
        None,
    ));
    let app = build_app!(state);
    let pet_id = api_create_pet!(&app, "TzTest");

    let before = chrono::Utc::now();

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "water",
            "amount": 10,
            "unit": "ml"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create failed: {body}");

    let after = chrono::Utc::now();

    let occurred_at = body["occurred_at"].as_str().expect("occurred_at missing");
    let instant = petmon::record_time::parse_instant(occurred_at).unwrap();
    assert_eq!(occurred_at, petmon::record_time::format_utc(instant));
    assert!(
        instant >= before && instant <= after,
        "occurred_at '{occurred_at}' must preserve the actual instant"
    );
    assert_eq!(
        body["local_date"],
        instant
            .with_timezone(&chrono_tz::Asia::Tokyo)
            .date_naive()
            .to_string()
    );
}

/// Omitted timestamps use canonical UTC with fixed nanosecond precision.
#[actix_web::test]
async fn nutrition_record_default_occurred_at_is_canonical_utc() {
    let (app, state) = build_dev_app!();
    let _ = state; // keep state alive
    let pet_id = api_create_pet!(&app, "TimezoneTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "water",
            "amount": 50,
            "unit": "ml"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create record failed: {body}");

    let occurred_at = body["occurred_at"].as_str().expect("occurred_at missing");
    let instant = petmon::record_time::parse_instant(occurred_at).unwrap();
    assert_eq!(occurred_at, petmon::record_time::format_utc(instant));
    assert_eq!(occurred_at.len(), 30);
}

/// When `occurred_at` is supplied explicitly it must be stored exactly as sent.
#[actix_web::test]
async fn nutrition_record_explicit_occurred_at_is_preserved() {
    let (app, state) = build_dev_app!();
    let _ = state;
    let pet_id = api_create_pet!(&app, "ExplicitTime");

    let occurred_at = "2026-03-15T09:30:00.000000000Z";
    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "wet_food",
            "amount": 80,
            "unit": "g",
            "occurred_at": occurred_at
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create record failed: {body}");
    assert_eq!(
        body["occurred_at"].as_str(),
        Some(occurred_at),
        "occurred_at must round-trip unchanged"
    );
}

/// The default journal day is derived in the pet's zone, independently of UTC's date.
#[actix_web::test]
async fn nutrition_record_local_date_uses_timezone_and_preserves_explicit_journal_day() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new_with_tz(
        pool,
        true,
        None,
        None,
        chrono_tz::Asia::Tokyo,
        false,
        None,
    ));
    let app = build_app!(state);
    let pet_id = api_create_pet!(&app, "LocalDateTest");

    let occurred_at = "2026-06-19T08:55:00+09:00";
    for (journal_day, expected_day) in [(None, "2026-06-19"), (Some("2026-06-17"), "2026-06-17")] {
        let req = test::TestRequest::post()
            .uri("/api/v1/nutrition/records")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "category": "liquids",
                "amount": 30,
                "unit": "ml",
                "occurred_at": occurred_at,
                "local_date": journal_day
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        let status = resp.status();
        let body: serde_json::Value = test::read_body_json(resp).await;
        assert_eq!(status, 201, "create record failed: {body}");
        assert_eq!(
            body["local_date"].as_str(),
            Some(expected_day),
            "journal date must remain independent of the stored UTC date"
        );
        assert_eq!(body["occurred_at"], "2026-06-18T23:55:00.000000000Z");
    }
}

/// Full nutrition record CRUD: create → read → update → list → delete.
#[actix_web::test]
async fn nutrition_record_crud() {
    let (app, state) = build_dev_app!();
    let _ = state;
    let pet_id = api_create_pet!(&app, "NutritionCRUD");

    // Create
    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "wet_food",
            "amount": 75,
            "unit": "g",
            "note": "chicken pate",
            "occurred_at": "2026-06-01T08:00:00.000000000Z",
            "local_date": "2026-06-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create failed: {body}");
    let record_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["category"].as_str(), Some("wet_food"));
    assert_eq!(body["amount"].as_f64(), Some(75.0));
    assert_eq!(body["unit"].as_str(), Some("g"));
    assert_eq!(body["note"].as_str(), Some("chicken pate"));
    assert_eq!(body["local_date"].as_str(), Some("2026-06-01"));

    // Read
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["id"].as_str(), Some(record_id.as_str()));

    // Update
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .set_json(serde_json::json!({ "amount": 90, "note": "salmon pate" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body["amount"].as_f64(),
        Some(90.0),
        "amount must be updated"
    );
    assert_eq!(body["note"].as_str(), Some("salmon pate"));

    // List — filter by pet_id and date
    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/nutrition/records?pet_id={pet_id}&date=2026-06-01"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let records = body.as_array().expect("expected array");
    assert_eq!(
        records.len(),
        1,
        "should find exactly one record for the day"
    );
    assert_eq!(records[0]["id"].as_str(), Some(record_id.as_str()));

    // Delete
    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    // Confirm gone
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

/// PATCH nutrition record with `note: null` must clear an existing note (issue #15).
#[actix_web::test]
async fn nutrition_record_patch_clears_note_when_null() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "NutritionClearNote");

    // Create a record with a note.
    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "wet_food",
            "amount": 75,
            "unit": "g",
            "note": "original note",
            "occurred_at": "2026-06-01T08:00:00.000000000Z",
            "local_date": "2026-06-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let record_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["note"].as_str(), Some("original note"));

    // PATCH with note: null — must clear the note.
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .set_json(serde_json::json!({ "note": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body["note"].is_null(),
        "note must be null after clearing, got: {}",
        body["note"]
    );

    // PATCH without note key — must leave note unchanged (still null).
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/nutrition/records/{record_id}"))
        .set_json(serde_json::json!({ "amount": 80 }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body["note"].is_null(),
        "note must remain null when not included in patch, got: {}",
        body["note"]
    );
}

/// PATCH elimination record with `note: null` must clear an existing note (issue #15).
#[actix_web::test]
async fn elimination_record_patch_clears_note_when_null() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "EliminationClearNote");

    // Create a record with a note.
    let req = test::TestRequest::post()
        .uri("/api/v1/elimination/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "event_type": "urination",
            "note": "original note",
            "occurred_at": "2026-06-01T09:00:00.000000000Z",
            "local_date": "2026-06-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let record_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["note"].as_str(), Some("original note"));

    // PATCH with note: null — must clear the note.
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/elimination/records/{record_id}"))
        .set_json(serde_json::json!({ "note": null }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body["note"].is_null(),
        "note must be null after clearing, got: {}",
        body["note"]
    );

    // PATCH without note key — must leave note unchanged (still null).
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/elimination/records/{record_id}"))
        .set_json(serde_json::json!({ "event_type": "defecation" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        body["note"].is_null(),
        "note must remain null when not included in patch, got: {}",
        body["note"]
    );
}

/// Schedule rules must not persist denormalized daily target_min/target_max fields.
#[actix_web::test]
async fn nutrition_schedule_rules_strip_stored_targets() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ScheduleTargetTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "rules": {
                "type": "liquid",
                "target_min": 79,
                "target_max": 109,
                "windows": [
                    { "from": "08:00", "to": "09:00", "min": 10, "max": 12, "note": "morning" }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let schedule_id = created["id"].as_str().unwrap();
    let rules: serde_json::Value =
        serde_json::from_str(created["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(rules["type"], "liquid");
    assert!(
        rules.get("target_min").is_none(),
        "target_min must not be stored"
    );
    assert!(
        rules.get("target_max").is_none(),
        "target_max must not be stored"
    );
    assert_eq!(rules["windows"].as_array().unwrap().len(), 1);

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/nutrition/schedules/{schedule_id}"))
        .set_json(serde_json::json!({
            "rules": {
                "type": "liquid",
                "target_min": 50,
                "target_max": 60,
                "windows": [
                    { "from": "08:00", "to": "09:00", "min": 10, "max": 12, "note": "morning" },
                    { "from": "12:00", "to": "13:00", "min": 8, "max": 10, "note": "midday" }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(resp).await;
    let rules: serde_json::Value =
        serde_json::from_str(updated["rules_json"].as_str().unwrap()).unwrap();
    assert!(
        rules.get("target_min").is_none(),
        "target_min must not be stored on update"
    );
    assert!(
        rules.get("target_max").is_none(),
        "target_max must not be stored on update"
    );
    assert_eq!(rules["windows"].as_array().unwrap().len(), 2);
}

#[actix_web::test]
async fn nutrition_schedule_rejects_legacy_array_rules() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ScheduleLegacyTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Legacy",
            "rules": [
                { "category": "liquids", "target_amount": 10.0 }
            ]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 422);
}

/// GET /nutrition/status returns cumulative intake and schedule expectations as of ts.
#[actix_web::test]
async fn nutrition_status_as_of_timestamp() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "NutritionStatusTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:00", "to": "10:00", "min": 10, "max": 100, "note": "morning" },
                    { "from": "12:00", "to": "14:00", "min": 20, "max": 50, "note": "midday" }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let schedule: serde_json::Value = test::read_body_json(resp).await;
    let schedule_id = schedule["id"].as_str().unwrap();

    for (time, category, amount) in [
        ("2026-07-18T08:30:00.000000000Z", "liquids", 60.0),
        ("2026-07-18T11:00:00.000000000Z", "water", 20.0),
        ("2026-07-18T15:00:00.000000000Z", "liquids", 999.0),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/nutrition/records")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "category": category,
                "amount": amount,
                "unit": "ml",
                "occurred_at": time,
                "local_date": "2026-07-18"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201, "failed to create record at {time}");
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/nutrition/status?pet_id={pet_id}&ts=2026-07-18T13:00:00.000000000Z"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;

    assert_eq!(body["local_date"].as_str(), Some("2026-07-18"));
    assert_eq!(
        petmon::record_time::parse_instant(body["as_of"].as_str().unwrap()).unwrap(),
        petmon::record_time::parse_instant("2026-07-18T13:00:00.000000000Z").unwrap()
    );
    assert_eq!(body["on_track"].as_bool(), Some(false));
    assert_eq!(body["intake"]["liquids_ml"].as_f64(), Some(60.0));
    assert_eq!(body["intake"]["water_ml"].as_f64(), Some(20.0));
    assert_eq!(body["intake"]["direct_liquid_ml"].as_f64(), Some(80.0));

    let schedule_body = &body["schedule"];
    assert_eq!(schedule_body["schedule_id"].as_str(), Some(schedule_id));
    assert_eq!(schedule_body["expected_ml"].as_f64(), Some(150.0));
    assert_eq!(schedule_body["daily_min_ml"].as_f64(), Some(30.0));
    assert_eq!(schedule_body["daily_max_ml"].as_f64(), Some(150.0));
    assert_eq!(schedule_body["delta_ml"].as_f64(), Some(-70.0));
}

#[actix_web::test]
async fn nutrition_status_requires_pet_id() {
    let (app, _state) = build_dev_app!();
    let req = test::TestRequest::get()
        .uri("/api/v1/nutrition/status")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn ckd_status_looks_back_across_midnight_and_grades_gaps() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "CkdTest");
    let other_pet = api_create_pet!(&app, "CkdOther");

    macro_rules! ckd {
        ($ts:expr) => {{
            let req = test::TestRequest::get()
                .uri(&format!("/api/v1/nutrition/ckd?pet_id={pet_id}&ts={}", $ts))
                .to_request();
            let resp = test::call_service(&app, req).await;
            assert_eq!(resp.status(), 200);
            let body: serde_json::Value = test::read_body_json(resp).await;
            body
        }};
    }

    let empty = ckd!("2026-07-19T00:30:00Z");
    assert_eq!(empty["liquid"]["status"], "overdue");
    assert!(empty["liquid"]["last_at"].is_null());

    for (pet, time, category, amount) in [
        (&pet_id, "2026-07-18T20:00:00Z", "liquids", 20.0),
        (&pet_id, "2026-07-18T22:00:00Z", "water", 10.0),
        (&pet_id, "2026-07-18T21:00:00Z", "dry_food", 5.0),
        // Ignored: wet food is not a drink, zero amounts, other pets, future.
        (&pet_id, "2026-07-18T21:30:00Z", "wet_food", 30.0),
        (&pet_id, "2026-07-18T23:00:00Z", "water", 0.0),
        (&other_pet, "2026-07-18T23:30:00Z", "water", 50.0),
        (&pet_id, "2026-07-19T09:00:00Z", "water", 50.0),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/nutrition/records")
            .set_json(serde_json::json!({
                "pet_id": pet, "category": category, "amount": amount, "occurred_at": time
            }))
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), 201);
    }

    let body = ckd!("2026-07-19T00:30:00Z");
    assert_eq!(body["warn_after_minutes"], 180);
    assert_eq!(body["max_interval_minutes"], 240);
    assert_eq!(body["liquid"]["last_at"], "2026-07-18T22:00:00.000000000Z");
    assert_eq!(body["liquid"]["category"], "water");
    assert_eq!(body["liquid"]["elapsed_minutes"], 150);
    assert_eq!(body["liquid"]["status"], "ok");
    assert_eq!(body["food"]["category"], "wet_food");
    assert_eq!(body["food"]["status"], "soon");

    assert_eq!(ckd!("2026-07-19T01:00:00Z")["liquid"]["status"], "soon");
    assert_eq!(ckd!("2026-07-19T02:00:00Z")["liquid"]["status"], "soon");
    assert_eq!(ckd!("2026-07-19T02:00:01Z")["liquid"]["status"], "overdue");
}

#[actix_web::test]
async fn ckd_monitoring_setting_roundtrip() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "CkdSetting");
    let uri = format!("/api/v1/pets/{pet_id}/settings/ckd_monitoring");

    macro_rules! enabled {
        () => {{
            let resp =
                test::call_service(&app, test::TestRequest::get().uri(&uri).to_request()).await;
            assert_eq!(resp.status(), 200);
            let body: serde_json::Value = test::read_body_json(resp).await;
            body["enabled"].as_bool()
        }};
    }
    assert_eq!(enabled!(), Some(false));

    for (payload, expected) in [
        (serde_json::json!({ "enabled": true }), 200),
        (serde_json::json!({}), 400),
    ] {
        let req = test::TestRequest::post()
            .uri(&uri)
            .set_json(payload)
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), expected);
    }
    assert_eq!(enabled!(), Some(true));
}

#[actix_web::test]
async fn mcp_nutrition_on_track_returns_summary() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_ontrack_000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_full_app!(state);

    let create_pet = test::TestRequest::post()
        .uri("/api/v1/pets")
        .set_json(serde_json::json!({ "name": "McpOnTrack", "species": "cat" }))
        .to_request();
    let resp = test::call_service(&app, create_pet).await;
    assert_eq!(resp.status(), 201);
    let pet: serde_json::Value = test::read_body_json(resp).await;
    let pet_id = pet["id"].as_str().unwrap();

    let create_schedule = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:00", "to": "10:00", "min": 10, "max": 100 }
                ]
            }
        }))
        .to_request();
    assert_eq!(
        test::call_service(&app, create_schedule).await.status(),
        201
    );

    let create_record = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "liquids",
            "amount": 120,
            "unit": "ml",
            "occurred_at": "2026-07-18T09:00:00.000000000Z",
            "local_date": "2026-07-18"
        }))
        .to_request();
    assert_eq!(test::call_service(&app, create_record).await.status(), 201);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "nutrition.on-track",
                    "arguments": {
                        "pet_id": pet_id,
                        "ts": "2026-07-18T09:30:00.000000000Z"
                    }
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let text = body["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text");
    let summary: serde_json::Value = serde_json::from_str(text).expect("tool json");
    assert_eq!(summary["on_track"].as_bool(), Some(true));
    assert_eq!(summary["direct_liquid_ml"].as_f64(), Some(120.0));
    assert_eq!(summary["expected_ml"].as_f64(), Some(100.0));
    assert!(summary["summary"].as_str().unwrap().contains("ahead"));
}

// ── Elimination + weight combined ────────────────────────────────────────────

/// POST /elimination/records/with-weight creates both records atomically and
/// returns the composite response. The shared timestamp must match on both.
#[actix_web::test]
async fn elimination_record_with_weight_creates_both_records() {
    let (app, state) = build_dev_app!();
    let _ = state;
    let pet_id = api_create_pet!(&app, "ComboTest");

    let occurred_at = "2026-06-01T10:00:00.000000000Z";
    let req = test::TestRequest::post()
        .uri("/api/v1/elimination/records/with-weight")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "occurred_at": occurred_at,
            "event_type": "defecation",
            "subtype": "normal",
            "weight_kg": 4.35,
            "weight_note": "post-breakfast"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create failed: {body}");

    let elim = &body["elimination"];
    let weight = &body["weight"];

    // Both records must exist with the correct fields
    assert!(elim["id"].as_str().is_some(), "elimination.id missing");
    assert_eq!(elim["event_type"].as_str(), Some("defecation"));
    assert_eq!(elim["subtype"].as_str(), Some("normal"));
    assert_eq!(elim["occurred_at"].as_str(), Some(occurred_at));
    assert_eq!(elim["local_date"].as_str(), Some("2026-06-01"));

    assert!(weight["id"].as_str().is_some(), "weight.id missing");
    assert_eq!(weight["weight_kg"].as_f64(), Some(4.35));
    assert_eq!(weight["note"].as_str(), Some("#manual post-breakfast"));
    assert_eq!(weight["measured_at"].as_str(), Some(occurred_at));
    assert_eq!(weight["local_date"].as_str(), Some("2026-06-01"));

    // Both records must belong to the same pet
    assert_eq!(elim["pet_id"].as_str(), weight["pet_id"].as_str());
}

macro_rules! api_enable_elimination_auto_categorize {
    ($app:expr, $pet_id:expr) => {{
        let req = test::TestRequest::patch()
            .uri(&format!("/api/v1/pets/{}", $pet_id))
            .set_json(serde_json::json!({ "elimination_auto_categorize_by_duration": true }))
            .to_request();
        let resp = test::call_service($app, req).await;
        assert_eq!(resp.status(), 200, "failed to enable auto-categorize");
    }};
}

macro_rules! api_create_elimination {
    ($app:expr, $pet_id:expr, $event_type:expr, $duration_seconds:expr, $occurred_at:expr) => {{
        let req = test::TestRequest::post()
            .uri("/api/v1/elimination/records")
            .set_json(serde_json::json!({
                "pet_id": $pet_id,
                "event_type": $event_type,
                "duration_seconds": $duration_seconds,
                "occurred_at": $occurred_at,
                "local_date": $occurred_at.split('T').next().unwrap()
            }))
            .to_request();
        let resp = test::call_service($app, req).await;
        assert_eq!(resp.status(), 201, "failed to create elimination record");
        test::read_body_json::<serde_json::Value, _>(resp).await
    }};
}

/// Omit occurred_at: server stamps now. With local_date, the journal day is kept
/// and the time-of-day is now.
#[actix_web::test]
async fn elimination_record_omitted_occurred_at_keeps_local_date() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ToiletNow");

    let req = test::TestRequest::post()
        .uri("/api/v1/elimination/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "event_type": "urination",
            "local_date": "2026-06-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let status = resp.status();
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status, 201, "create failed: {body}");
    assert_eq!(body["local_date"].as_str(), Some("2026-06-01"));
    let occurred_at = body["occurred_at"].as_str().expect("occurred_at missing");
    assert!(
        occurred_at.starts_with("2026-06-01T"),
        "occurred_at '{occurred_at}' should stay on the journal day"
    );
    let instant = petmon::record_time::parse_instant(occurred_at).unwrap();
    assert_eq!(occurred_at, petmon::record_time::format_utc(instant));
}

/// General elimination records with duration are auto-tagged on the backend when enabled.
#[actix_web::test]
async fn elimination_auto_categorize_by_duration() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "AutoCat");

    for (event_type, duration, hour) in [
        ("urination", 45, 8),
        ("urination", 50, 9),
        ("defecation", 120, 10),
        ("defecation", 125, 11),
    ] {
        api_create_elimination!(
            &app,
            pet_id,
            event_type,
            duration,
            format!("2026-06-01T{hour:02}:00:00.000000000Z")
        );
    }

    api_enable_elimination_auto_categorize!(&app, pet_id);

    let body = api_create_elimination!(
        &app,
        pet_id,
        "general",
        48,
        "2026-06-02T08:30:00.000000000Z"
    );
    assert_eq!(body["event_type"].as_str(), Some("urination"));
    assert_eq!(body["is_auto_categorized"].as_bool(), Some(true));
    let auto_id = body["id"].as_str().unwrap().to_string();

    let body = api_create_elimination!(
        &app,
        pet_id,
        "general",
        122,
        "2026-06-02T10:30:00.000000000Z"
    );
    assert_eq!(body["event_type"].as_str(), Some("defecation"));
    assert_eq!(body["is_auto_categorized"].as_bool(), Some(true));

    let manual = api_create_elimination!(
        &app,
        pet_id,
        "urination",
        45,
        "2026-06-02T11:00:00.000000000Z"
    );
    assert_eq!(manual["is_auto_categorized"].as_bool(), Some(false));

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/elimination/records/{auto_id}"))
        .set_json(serde_json::json!({ "event_type": "defecation" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(updated["event_type"].as_str(), Some("defecation"));
    assert_eq!(updated["is_auto_categorized"].as_bool(), Some(false));

    let body = api_create_elimination!(
        &app,
        pet_id,
        "general",
        30,
        "2026-06-02T12:00:00.000000000Z"
    );
    assert_eq!(body["event_type"].as_str(), Some("general"));
    assert_eq!(body["is_auto_categorized"].as_bool(), Some(false));
    let record_id = body["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications/unread-count")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let unread: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(unread["count"].as_i64(), Some(1));

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let notifications: serde_json::Value = test::read_body_json(resp).await;
    let first = &notifications[0];
    assert_eq!(
        first["kind"].as_str(),
        Some("elimination.auto_categorize_failed")
    );
    assert_eq!(first["read"].as_bool(), Some(false));
    assert_eq!(
        first["link_hash"].as_str(),
        Some(format!("record-{record_id}").as_str())
    );
    let notification_id = first["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/notifications/{notification_id}/read"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications/unread-count")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let unread: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(unread["count"].as_i64(), Some(0));

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/pets/{pet_id}"))
        .set_json(serde_json::json!({ "elimination_auto_categorize_by_duration": false }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);

    let body = api_create_elimination!(
        &app,
        pet_id,
        "general",
        47,
        "2026-06-02T14:00:00.000000000Z"
    );
    assert_eq!(body["event_type"].as_str(), Some("general"));
    assert_eq!(body["is_auto_categorized"].as_bool(), Some(false));
}

#[actix_web::test]
async fn elimination_duration_profile_returns_buckets() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "DurationProfile");

    api_create_elimination!(
        &app,
        pet_id,
        "urination",
        40,
        "2026-06-01T08:00:00.000000000Z"
    );
    api_create_elimination!(
        &app,
        pet_id,
        "urination",
        60,
        "2026-06-01T09:00:00.000000000Z"
    );
    api_create_elimination!(
        &app,
        pet_id,
        "defecation",
        100,
        "2026-06-01T10:00:00.000000000Z"
    );

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/elimination/duration-profile?pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;

    assert_eq!(body["pet_id"].as_str(), Some(pet_id.as_str()));
    assert_eq!(body["wee"]["sample_count"].as_i64(), Some(2));
    assert_eq!(body["wee"]["avg_duration_seconds"].as_f64(), Some(50.0));
    assert_eq!(body["poo"]["sample_count"].as_i64(), Some(1));
    assert_eq!(body["poo"]["avg_duration_seconds"].as_f64(), Some(100.0));
}

/// Contextual classifier uses rolling 24h windows to disambiguate overlapping durations.
#[actix_web::test]
async fn elimination_classifier_rolling_window_disambiguates_overlap() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ContextCat");
    let today = chrono::Utc::now().date_naive();
    let d = |n: i64| {
        (today - chrono::Duration::days(n))
            .format("%Y-%m-%d")
            .to_string()
    };
    for (event_type, duration, occurred) in [
        ("urination", 44, format!("{}T08:00:00.000000000Z", d(6))),
        ("urination", 46, format!("{}T08:00:00.000000000Z", d(5))),
        ("urination", 45, format!("{}T08:00:00.000000000Z", d(4))),
        ("urination", 47, format!("{}T08:00:00.000000000Z", d(3))),
        ("defecation", 118, format!("{}T10:00:00.000000000Z", d(6))),
        ("defecation", 122, format!("{}T10:00:00.000000000Z", d(5))),
        ("defecation", 120, format!("{}T10:00:00.000000000Z", d(4))),
        ("defecation", 119, format!("{}T10:00:00.000000000Z", d(3))),
    ] {
        api_create_elimination!(&app, pet_id, event_type, duration, occurred.as_str());
    }
    api_enable_elimination_auto_categorize!(&app, pet_id);

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/elimination/classifier/retrain?pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let retrain: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(retrain["trained"].as_bool(), Some(true));

    let defecation_ts = format!("{}T23:00:00.000000000Z", d(1));
    api_create_elimination!(&app, pet_id, "defecation", 120, defecation_ts.as_str());

    let general_ts = format!("{}T01:00:00.000000000Z", d(0));
    let body = api_create_elimination!(&app, pet_id, "general", 55, general_ts.as_str());
    assert_eq!(
        body["event_type"].as_str(),
        Some("urination"),
        "expected wee: poop already within rolling 24h and duration is ambiguous"
    );
    assert_eq!(body["is_auto_categorized"].as_bool(), Some(true));
    let confidence = body["auto_categorize_confidence"].as_f64();
    assert!(confidence.is_some(), "classifier should persist confidence");
    assert!(
        confidence.unwrap() >= 0.72,
        "confidence should meet threshold, got {confidence:?}"
    );
}

#[actix_web::test]
async fn elimination_classifier_status_and_retrain() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ClassifierStatus");
    let today = chrono::Utc::now().date_naive();
    let d = |n: i64| {
        (today - chrono::Duration::days(n))
            .format("%Y-%m-%d")
            .to_string()
    };
    for (event_type, duration, occurred) in [
        ("urination", 44, format!("{}T08:00:00.000000000Z", d(6))),
        ("urination", 46, format!("{}T08:00:00.000000000Z", d(5))),
        ("urination", 45, format!("{}T08:00:00.000000000Z", d(4))),
        ("urination", 47, format!("{}T08:00:00.000000000Z", d(3))),
        ("defecation", 118, format!("{}T10:00:00.000000000Z", d(6))),
        ("defecation", 122, format!("{}T10:00:00.000000000Z", d(5))),
        ("defecation", 120, format!("{}T10:00:00.000000000Z", d(4))),
        ("defecation", 119, format!("{}T10:00:00.000000000Z", d(3))),
    ] {
        api_create_elimination!(&app, pet_id, event_type, duration, occurred.as_str());
    }
    api_enable_elimination_auto_categorize!(&app, pet_id);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/elimination/classifier/status?pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let status: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(status["enabled"].as_bool(), Some(true));
    assert!(status["baselines"]["p50_wees_per_day"].as_f64().is_some());

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/elimination/classifier/retrain?pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let retrain: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(retrain["trained"].as_bool(), Some(true));
    assert!(retrain["model"]["sample_count"].as_i64().unwrap() >= 8);
}

#[actix_web::test]
async fn notifications_are_global_with_per_reader_read_state() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "NotifyPet");
    api_enable_elimination_auto_categorize!(&app, pet_id);
    api_create_elimination!(
        &app,
        pet_id,
        "urination",
        40,
        "2026-06-01T08:00:00.000000000Z"
    );
    api_create_elimination!(
        &app,
        pet_id,
        "urination",
        42,
        "2026-06-01T09:00:00.000000000Z"
    );
    api_create_elimination!(
        &app,
        pet_id,
        "defecation",
        100,
        "2026-06-01T10:00:00.000000000Z"
    );
    api_create_elimination!(
        &app,
        pet_id,
        "defecation",
        105,
        "2026-06-01T11:00:00.000000000Z"
    );

    api_create_elimination!(
        &app,
        pet_id,
        "general",
        60,
        "2026-06-02T12:00:00.000000000Z"
    );

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let notifications: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(notifications.as_array().unwrap().len(), 1);

    let req = test::TestRequest::post()
        .uri("/api/v1/notifications/read-all")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["count"].as_i64(), Some(0));

    let req = test::TestRequest::post()
        .uri("/api/v1/notifications/dismiss-all")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["count"].as_i64(), Some(0));

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let notifications: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(notifications.as_array().unwrap().len(), 0);
}

#[actix_web::test]
async fn push_config_auto_generates_vapid_keys() {
    let (app, _state) = build_dev_app!();

    let req = test::TestRequest::get()
        .uri("/api/v1/push/config")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["enabled"].as_bool(), Some(true));
    assert!(body["public_key"].as_str().is_some_and(|k| !k.is_empty()));
}

#[actix_web::test]
async fn push_repairs_localhost_vapid_subject() {
    use petmon::domain::push::VapidConfig;
    use petmon::repo::settings;

    let pool = setup_pool().await;
    let broken = VapidConfig {
        public_key: "BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
            .to_string(),
        private_key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string(),
        subject: "mailto:admin@localhost".to_string(),
    };
    settings::upsert(&pool, "vapid", &broken)
        .await
        .expect("store broken vapid");

    // Hitting public config runs ensure_vapid, which must rewrite the subject.
    let cfg = petmon::services::push_service::public_config(&pool)
        .await
        .expect("public config");
    assert!(cfg.enabled);
    assert!(cfg.public_key.is_some());

    let repaired: VapidConfig = settings::get(&pool, "vapid").await.expect("load vapid");
    assert_ne!(repaired.subject, "mailto:admin@localhost");
    assert!(
        repaired.subject.starts_with("mailto:") || repaired.subject.starts_with("https://"),
        "subject should be a contact URI, got {}",
        repaired.subject
    );
    assert!(
        !repaired.subject.to_ascii_lowercase().contains("localhost"),
        "subject must not use localhost for Apple Web Push"
    );
}

#[actix_web::test]
async fn push_subscribe_and_test_endpoints_work() {
    let (app, _state) = build_dev_app!();

    let subscribe_body = serde_json::json!({
        "endpoint": "https://push.example.test/device/abc",
        "keys": {
            "p256dh": "test-p256dh-key",
            "auth": "test-auth-key"
        }
    });

    let req = test::TestRequest::post()
        .uri("/api/v1/push/subscribe")
        .set_json(&subscribe_body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = test::TestRequest::post()
        .uri("/api/v1/push/test")
        .set_json(serde_json::json!({
            "endpoint": "https://push.example.test/device/abc"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(body["sent"].is_number());
    assert!(body["failed"].is_number());
    // Fake endpoint keys cannot deliver — expect failure with an error message,
    // not a broadcast fan-out to other devices.
    assert_eq!(body["sent"], 0);
    assert_eq!(body["failed"], 1);
    assert!(body["error"].as_str().is_some_and(|e| !e.is_empty()));

    // Unknown endpoint is rejected (does not silently fan out).
    let req = test::TestRequest::post()
        .uri("/api/v1/push/test")
        .set_json(serde_json::json!({
            "endpoint": "https://push.example.test/device/missing"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::post()
        .uri("/api/v1/push/unsubscribe")
        .set_json(serde_json::json!({ "endpoint": "https://push.example.test/device/abc" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn push_stale_subscriptions_are_cleaned_up() {
    use chrono::{Duration, Utc};
    use petmon::services::push_service;

    let pool = setup_pool().await;
    let old = (Utc::now() - Duration::days(120)).to_rfc3339();

    sqlx::query(
        "INSERT INTO push_subscriptions (id, endpoint, p256dh, auth, reader_key, created_at, last_attempt_at) \
         VALUES ('sub-old', 'https://push.example.test/stale', 'k', 'a', 'dev', ?, ?)",
    )
    .bind(&old)
    .bind(&old)
    .execute(&pool)
    .await
    .unwrap();

    std::env::set_var("PUSH_SUBSCRIPTION_TTL_DAYS", "90");
    let removed = push_service::cleanup_stale_subscriptions(&pool)
        .await
        .unwrap();
    std::env::remove_var("PUSH_SUBSCRIPTION_TTL_DAYS");

    assert_eq!(removed, 1);

    let remaining: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM push_subscriptions WHERE endpoint = ?")
            .bind("https://push.example.test/stale")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining.0, 0);
}

// ── Route registration smoke tests ───────────────────────────────────────────
// These guard against routes silently falling through to the SPA/assets
// fallback. Each test hits a real endpoint and asserts it returns JSON (not
// HTML), which proves actix matched the route.

#[actix_web::test]
async fn user_settings_nutrition_calendar_roundtrip() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let get_req = test::TestRequest::get()
        .uri("/api/v1/me/settings/nutrition_calendar")
        .to_request();
    let get_resp = test::call_service(&app, get_req).await;
    assert_eq!(get_resp.status(), 200);
    let initial: serde_json::Value = test::read_body_json(get_resp).await;
    assert_eq!(initial["week_start"], "sunday");
    assert_eq!(initial["show_total_fluid"], true);

    let post_req = test::TestRequest::post()
        .uri("/api/v1/me/settings/nutrition_calendar")
        .set_json(serde_json::json!({
            "week_start": "monday",
            "show_water": false
        }))
        .to_request();
    let post_resp = test::call_service(&app, post_req).await;
    assert_eq!(post_resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(post_resp).await;
    assert_eq!(updated["week_start"], "monday");
    assert_eq!(updated["show_water"], false);
    assert_eq!(updated["show_liquids"], true);

    let get_req2 = test::TestRequest::get()
        .uri("/api/v1/me/settings/nutrition_calendar")
        .to_request();
    let get_resp2 = test::call_service(&app, get_req2).await;
    assert_eq!(get_resp2.status(), 200);
    let persisted: serde_json::Value = test::read_body_json(get_resp2).await;
    assert_eq!(persisted["week_start"], "monday");
    assert_eq!(persisted["show_water"], false);
}

#[tokio::test]
async fn demo_mode_seeds_empty_database_once() {
    let pool = setup_pool().await;
    assert!(petmon::demo_seed::is_empty_database(&pool).await.unwrap());

    petmon::services::startup::maybe_seed_demo(&pool, true).await;

    assert!(!petmon::demo_seed::is_empty_database(&pool).await.unwrap());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 4);
    assert!(
        petmon::repo::instance_admins::contains(&pool, petmon::demo_seed::DEMO_ADMIN_SUBJECTS,)
            .await
            .unwrap()
    );

    petmon::services::startup::maybe_seed_demo(&pool, true).await;
    let count_again: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pets")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count_again, 4);
}

#[tokio::test]
async fn demo_mode_off_leaves_empty_database() {
    let pool = setup_pool().await;
    petmon::services::startup::maybe_seed_demo(&pool, false).await;
    assert!(petmon::demo_seed::is_empty_database(&pool).await.unwrap());
}

#[actix_web::test]
async fn user_settings_developer_mode_roundtrip() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let get_req = test::TestRequest::get()
        .uri("/api/v1/me/settings/developer_mode")
        .to_request();
    let get_resp = test::call_service(&app, get_req).await;
    assert_eq!(get_resp.status(), 200);
    let initial: serde_json::Value = test::read_body_json(get_resp).await;
    assert_eq!(initial["enabled"], false);

    let post_req = test::TestRequest::post()
        .uri("/api/v1/me/settings/developer_mode")
        .set_json(serde_json::json!({ "enabled": true }))
        .to_request();
    let post_resp = test::call_service(&app, post_req).await;
    assert_eq!(post_resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(post_resp).await;
    assert_eq!(updated["enabled"], true);
}

#[actix_web::test]
async fn user_settings_display_roundtrip() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let get_req = test::TestRequest::get()
        .uri("/api/v1/me/settings/display")
        .to_request();
    let get_resp = test::call_service(&app, get_req).await;
    assert_eq!(get_resp.status(), 200);
    let initial: serde_json::Value = test::read_body_json(get_resp).await;
    assert_eq!(initial["time_format"], "h24");
    assert_eq!(initial["show_water_card"], true);

    let post_req = test::TestRequest::post()
        .uri("/api/v1/me/settings/display")
        .set_json(serde_json::json!({
            "date_format": "mmm_dd_yyyy",
            "show_water_card": false
        }))
        .to_request();
    let post_resp = test::call_service(&app, post_req).await;
    assert_eq!(post_resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(post_resp).await;
    assert_eq!(updated["date_format"], "mmm_dd_yyyy");
    assert_eq!(updated["show_water_card"], false);
    assert_eq!(updated["time_format"], "h24");
}

#[actix_web::test]
async fn user_settings_unknown_key_returns_404() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/me/settings/unknown_widget")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 404);
}

#[actix_web::test]
async fn user_settings_display_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/me/settings/display")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/me/settings/display must return 200"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "me/settings/display must return JSON, got: {ct}"
    );
}

#[actix_web::test]
async fn user_settings_are_shared_across_api_tokens_for_the_same_owner() {
    let pool = setup_pool().await;
    let owner = "google-oauth2|alice";
    let raw_a = "pm_api_settings_a_000000000000000000000000000000000000000000000";
    let raw_b = "pm_api_settings_b_000000000000000000000000000000000000000000000";
    seed_token_for_owner(&pool, raw_a, "all", owner).await;
    seed_token_for_owner(&pool, raw_b, "all", owner).await;
    let state = web::Data::new(AppState::new(pool.clone(), false, None, None));
    let app = build_app!(state);

    let post_resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/me/settings/display")
            .insert_header(("Authorization", format!("Bearer {raw_a}")))
            .set_json(serde_json::json!({ "time_format": "h12" }))
            .to_request(),
    )
    .await;
    assert_eq!(post_resp.status(), 200);

    let get_resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/me/settings/display")
            .insert_header(("Authorization", format!("Bearer {raw_b}")))
            .to_request(),
    )
    .await;
    assert_eq!(get_resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(get_resp).await;
    assert_eq!(body["time_format"].as_str(), Some("h12"));

    let keys: Vec<String> = sqlx::query_scalar("SELECT DISTINCT reader_key FROM user_settings")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(keys, vec![owner.to_string()]);
}

#[actix_web::test]
async fn push_subscribe_stores_owner_subject_as_reader_key() {
    let pool = setup_pool().await;
    let owner = "google-oauth2|alice";
    let raw = "pm_api_push_owner_0000000000000000000000000000000000000000000000";
    seed_token_for_owner(&pool, raw, "all", owner).await;
    let state = web::Data::new(AppState::new(pool.clone(), false, None, None));
    let app = build_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/push/subscribe")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "endpoint": "https://push.example.test/device/owned",
                "keys": { "p256dh": "k", "auth": "a" }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 204);

    let reader_key: String =
        sqlx::query_scalar("SELECT reader_key FROM push_subscriptions WHERE endpoint = ?")
            .bind("https://push.example.test/device/owned")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reader_key, owner);
}

#[tokio::test]
async fn migration_016_remaps_api_token_reader_keys_then_deletes_leftovers() {
    let pool = setup_pool().await;
    let owned_id = "tok-owned";
    let orphan_id = "tok-orphan";
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, owner_subject, created_at, last_used_at, active) \
         VALUES (?, 'h1', 'owned', 'all', 'google-oauth2|alice', datetime('now'), NULL, 1)",
    )
    .bind(owned_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, created_at, last_used_at, active) \
         VALUES (?, 'h2', 'orphan', 'all', datetime('now'), NULL, 1)",
    )
    .bind(orphan_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO user_settings (reader_key, key, value_json, updated_at) \
         VALUES (?, 'display', '{\"time_format\":\"h12\"}', '2026-01-02T00:00:00Z')",
    )
    .bind(format!("api_token:{owned_id}"))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_settings (reader_key, key, value_json, updated_at) \
         VALUES ('google-oauth2|alice', 'display', '{\"time_format\":\"h24\"}', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_settings (reader_key, key, value_json, updated_at) \
         VALUES (?, 'display', '{}', '2026-01-01T00:00:00Z')",
    )
    .bind(format!("api_token:{orphan_id}"))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO notifications (id, kind, title, link_path, created_at) \
         VALUES ('n1', 'info', 't', '/x', datetime('now'))",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notification_reads (notification_id, reader_key, read_at) \
         VALUES ('n1', ?, '2026-01-02T00:00:00Z')",
    )
    .bind(format!("api_token:{owned_id}"))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO push_subscriptions (id, endpoint, p256dh, auth, reader_key, created_at) \
         VALUES ('p1', 'https://push.example.test/owned', 'k', 'a', ?, datetime('now'))",
    )
    .bind(format!("api_token:{owned_id}"))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO push_subscriptions (id, endpoint, p256dh, auth, reader_key, created_at) \
         VALUES ('p2', 'https://push.example.test/orphan', 'k', 'a', ?, datetime('now'))",
    )
    .bind(format!("api_token:{orphan_id}"))
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!(
        "../migrations/016_reader_key_to_owner_subject.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    let display: String = sqlx::query_scalar(
        "SELECT value_json FROM user_settings WHERE reader_key = 'google-oauth2|alice' AND key = 'display'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        display.contains("h12"),
        "newer token-keyed row must win: {display}"
    );

    let leftover: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_settings WHERE reader_key LIKE 'api_token:%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leftover, 0);

    let read_key: String = sqlx::query_scalar(
        "SELECT reader_key FROM notification_reads WHERE notification_id = 'n1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(read_key, "google-oauth2|alice");

    let push_owned: String = sqlx::query_scalar(
        "SELECT reader_key FROM push_subscriptions WHERE endpoint = 'https://push.example.test/owned'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(push_owned, "google-oauth2|alice");

    let orphan_push: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM push_subscriptions WHERE endpoint = 'https://push.example.test/orphan'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(orphan_push, 0);
}

#[actix_web::test]
async fn settings_display_route_removed() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/settings/display")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        404,
        "GET /api/v1/settings/display must be removed (use /me/settings/display)"
    );
}

#[actix_web::test]
async fn settings_oidc_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/settings/oidc")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/settings/oidc must return 200"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "settings/oidc must return JSON, got: {ct}"
    );
}

#[actix_web::test]
async fn api_tokens_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/api-tokens")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "GET /api/v1/api-tokens must return 200");
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "api-tokens must return JSON, got: {ct}"
    );
}

/// Range summary must include per-type average duration fields for analytics charts.
#[actix_web::test]
async fn elimination_range_summary_includes_per_type_avg_duration() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "EliminationAnalyticsDuration");

    let local_date = "2026-06-01";
    for (event_type, duration_seconds) in [
        ("urination", 40),
        ("urination", 60),
        ("defecation", 90),
        ("general", 120),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/elimination/records")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "event_type": event_type,
                "duration_seconds": duration_seconds,
                "occurred_at": format!("{local_date}T09:00:00.000000000Z"),
                "local_date": local_date,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201, "create {event_type} failed");
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/elimination/analytics/range-summary?date_from={local_date}&date_to={local_date}&pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let summary = &body["daily_summaries"][0];
    assert_eq!(summary["local_date"].as_str(), Some(local_date));
    assert_eq!(
        summary["urination_avg_duration_seconds"].as_f64(),
        Some(50.0)
    );
    assert_eq!(
        summary["defecation_avg_duration_seconds"].as_f64(),
        Some(90.0)
    );
    assert_eq!(
        summary["general_avg_duration_seconds"].as_f64(),
        Some(120.0)
    );
}

/// no_output events are tracked separately in analytics like vomit (alarming, not a normal visit).
#[actix_web::test]
async fn elimination_no_output_tracked_in_analytics() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "EliminationNoOutput");

    let local_date = "2026-06-02";
    for (event_type, duration_seconds) in [("urination", 40), ("no_output", 90), ("no_output", 60)]
    {
        let req = test::TestRequest::post()
            .uri("/api/v1/elimination/records")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "event_type": event_type,
                "duration_seconds": duration_seconds,
                "occurred_at": format!("{local_date}T09:00:00.000000000Z"),
                "local_date": local_date,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201, "create {event_type} failed");
        let body: serde_json::Value = test::read_body_json(resp).await;
        assert_eq!(body["event_type"].as_str(), Some(event_type));
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/elimination/analytics/range-summary?date_from={local_date}&date_to={local_date}&pet_id={pet_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let summary = &body["daily_summaries"][0];
    assert_eq!(summary["urination_count"].as_i64(), Some(1));
    assert_eq!(summary["no_output_count"].as_i64(), Some(2));
    assert_eq!(summary["has_no_output"].as_bool(), Some(true));
    assert_eq!(summary["total_count"].as_i64(), Some(3));
    assert_eq!(body["type_totals"]["no_output"].as_i64(), Some(2));
}

#[actix_web::test]
async fn elimination_records_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/elimination/records")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/elimination/records must return 200"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "elimination/records must return JSON, got: {ct}"
    );
}

#[actix_web::test]
async fn weight_records_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/health/weight")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "GET /api/v1/health/weight must return 200"
    );
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "health/weight must return JSON, got: {ct}"
    );
}

#[actix_web::test]
async fn weight_list_defaults_to_last_ten_without_date_filter() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "WeightLimitTest");

    for hour in 0..12 {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("2026-06-15T{:02}:00:00.000000000Z", hour),
                "weight_kg": 4.0 + (hour as f64 * 0.01),
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/weight?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    let records = list.as_array().expect("expected array");
    assert_eq!(records.len(), 10);
    assert_eq!(
        records[0]["measured_at"].as_str(),
        Some("2026-06-15T11:00:00.000000000Z")
    );
    assert_eq!(
        records[9]["measured_at"].as_str(),
        Some("2026-06-15T02:00:00.000000000Z")
    );

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight?pet_id={pet_id}&date_from=2026-06-15&date_to=2026-06-15"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(list.as_array().unwrap().len(), 12);
}

// ── Weight summary ────────────────────────────────────────────────────────────

#[actix_web::test]
async fn weight_summary_daily_aggregates_multiple_records_per_day() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SummaryDailyTest");

    for (time, kg) in [("09:00:00", 4.2_f64), ("17:30:00", 4.3_f64)] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("2026-06-15T{time}.000000000Z"),
                "weight_kg": kg,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight/summary?pet_id={pet_id}&date_from=2026-06-15&date_to=2026-06-15&granularity=daily"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let buckets = body.as_array().expect("expected array");
    assert_eq!(
        buckets.len(),
        1,
        "daily granularity must produce one bucket per day"
    );
    let b = &buckets[0];
    assert_eq!(b["bucket"].as_str(), Some("2026-06-15"));
    assert_eq!(b["count"].as_i64(), Some(2));
    let avg = b["avg_kg"].as_f64().unwrap();
    assert!((avg - 4.25).abs() < 0.001, "avg should be 4.25, got {avg}");
    assert_eq!(b["min_kg"].as_f64(), Some(4.2));
    assert_eq!(b["max_kg"].as_f64(), Some(4.3));
}

#[actix_web::test]
async fn weight_summary_weekly_aggregates_across_week() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SummaryWeeklyTest");

    for (date, kg) in [
        ("2026-06-15", 4.2_f64),
        ("2026-06-18", 4.4_f64),
        ("2026-06-22", 4.6_f64),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("{date}T09:00:00.000000000Z"),
                "weight_kg": kg,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight/summary?pet_id={pet_id}&date_from=2026-06-15&date_to=2026-06-22&granularity=weekly"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let buckets = body.as_array().expect("expected array");
    assert_eq!(
        buckets.len(),
        2,
        "weekly granularity must produce one bucket per Monday-aligned week"
    );
    assert_eq!(buckets[0]["bucket"].as_str(), Some("2026-06-15"));
    assert_eq!(buckets[0]["count"].as_i64(), Some(2));
    let avg = buckets[0]["avg_kg"].as_f64().unwrap();
    assert!(
        (avg - 4.3).abs() < 0.001,
        "week avg should be 4.3, got {avg}"
    );
    assert_eq!(buckets[1]["bucket"].as_str(), Some("2026-06-22"));
    assert_eq!(buckets[1]["count"].as_i64(), Some(1));
}

#[actix_web::test]
async fn weight_summary_monthly_aggregates_across_month() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SummaryMonthlyTest");

    for (date, kg) in [
        ("2026-06-02", 4.2_f64),
        ("2026-06-28", 4.4_f64),
        ("2026-07-03", 4.5_f64),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("{date}T09:00:00.000000000Z"),
                "weight_kg": kg,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight/summary?pet_id={pet_id}&date_from=2026-06-01&date_to=2026-07-31&granularity=monthly"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let buckets = body.as_array().expect("expected array");
    assert_eq!(
        buckets.len(),
        2,
        "monthly granularity must produce one bucket per calendar month"
    );
    assert_eq!(buckets[0]["bucket"].as_str(), Some("2026-06-01"));
    assert_eq!(buckets[0]["count"].as_i64(), Some(2));
    let avg = buckets[0]["avg_kg"].as_f64().unwrap();
    assert!(
        (avg - 4.3).abs() < 0.001,
        "June avg should be 4.3, got {avg}"
    );
    assert_eq!(buckets[1]["bucket"].as_str(), Some("2026-07-01"));
    assert_eq!(buckets[1]["count"].as_i64(), Some(1));
    assert_eq!(buckets[1]["avg_kg"].as_f64(), Some(4.5));
}

#[actix_web::test]
async fn weight_summary_raw_returns_one_bucket_per_record() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SummaryRawTest");

    for (time, kg) in [
        ("09:00:00", 4.1_f64),
        ("12:00:00", 4.15_f64),
        ("18:00:00", 4.2_f64),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("2026-06-20T{time}.000000000Z"),
                "weight_kg": kg,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight/summary?pet_id={pet_id}&date_from=2026-06-20&date_to=2026-06-20&granularity=raw"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let buckets = body.as_array().expect("expected array");
    assert_eq!(
        buckets.len(),
        3,
        "raw granularity must return one bucket per record"
    );
    assert_eq!(buckets[0]["count"].as_i64(), Some(1));
    assert_eq!(buckets[0]["avg_kg"].as_f64(), Some(4.1));
}

#[actix_web::test]
async fn weight_create_normalizes_note_tags() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "WeightNoteTags");

    let cases = [
        (serde_json::Value::Null, "#manual"),
        (
            serde_json::json!("Morning weigh-in"),
            "#manual Morning weigh-in",
        ),
        (serde_json::json!("Petkit toileting"), "#Petkit toileting"),
        (serde_json::json!("#vet after meal"), "#vet after meal"),
    ];
    for (i, (note, expected)) in cases.iter().enumerate() {
        let mut body = serde_json::json!({
            "pet_id": pet_id,
            "measured_at": format!("2026-06-15T{:02}:00:00.000000000Z", i),
            "weight_kg": 4.2,
        });
        if !note.is_null() {
            body["note"] = note.clone();
        }
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(&body)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
        let created: serde_json::Value = test::read_body_json(resp).await;
        assert_eq!(created["note"].as_str(), Some(*expected), "note {note}");
    }
}

#[actix_web::test]
async fn weight_patch_updates_note() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "WeightPatchNote");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/weight")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "measured_at": "2026-06-15T09:00:00.000000000Z",
            "weight_kg": 4.2,
            "note": "Morning weigh-in"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["note"].as_str(), Some("#manual Morning weigh-in"));

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/health/weight/{id}"))
        .set_json(serde_json::json!({ "note": "Petkit toileting" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(updated["note"].as_str(), Some("#Petkit toileting"));
}

#[actix_web::test]
async fn weight_note_tag_migration_rewrites_existing_notes() {
    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MigrateNotes");

    let pet_uuid = uuid::Uuid::parse_str(&pet_id).unwrap();

    sqlx::query(
        "INSERT INTO weight_records (id, pet_id, measured_at, local_date, weight_kg, note, source_type, created_at)
         VALUES
           ('w-petkit', ?, '2026-06-01T09:00:00.000000000Z', '2026-06-01', 4.2, 'Petkit toileting', 'manual', '2026-06-01T09:00:00.000000000Z'),
           ('w-plain', ?, '2026-06-01T10:00:00.000000000Z', '2026-06-01', 4.1, 'Morning weigh-in', 'manual', '2026-06-01T10:00:00.000000000Z'),
           ('w-empty', ?, '2026-06-01T11:00:00.000000000Z', '2026-06-01', 4.0, NULL, 'manual', '2026-06-01T11:00:00.000000000Z')",
    )
    .bind(pet_uuid)
    .bind(pet_uuid)
    .bind(pet_uuid)
    .execute(&state.pool)
    .await
    .unwrap();

    sqlx::query(
        "UPDATE weight_records SET note = replace(note, 'Petkit', '#Petkit')
         WHERE note IS NOT NULL AND instr(note, 'Petkit') > 0 AND instr(note, '#Petkit') = 0",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE weight_records SET note = '#manual' WHERE note IS NULL OR trim(note) = ''")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE weight_records SET note = '#manual ' || note WHERE note NOT LIKE '%#%'")
        .execute(&state.pool)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight?pet_id={pet_id}&date_from=2026-06-01&date_to=2026-06-01"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    let notes: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["note"].as_str().unwrap())
        .collect();
    assert!(notes.contains(&"#Petkit toileting"));
    assert!(notes.contains(&"#manual Morning weigh-in"));
    assert!(notes.contains(&"#manual"));
}

#[actix_web::test]
async fn weight_summary_group_by_tag_splits_series() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SummaryByTag");

    for (time, kg, note) in [
        ("09:00:00", 4.2_f64, "#Petkit morning"),
        ("12:00:00", 4.4_f64, "#Petkit noon"),
        ("18:00:00", 4.3_f64, "hand scale"),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("2026-06-15T{time}.000000000Z"),
                "weight_kg": kg,
                "note": note,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight/summary?pet_id={pet_id}&date_from=2026-06-15&date_to=2026-06-15&granularity=daily&group_by=tag"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let buckets = body.as_array().expect("expected array");
    assert_eq!(buckets.len(), 2);
    let petkit = buckets
        .iter()
        .find(|b| b["tag"].as_str() == Some("Petkit"))
        .expect("Petkit series");
    let manual = buckets
        .iter()
        .find(|b| b["tag"].as_str() == Some("manual"))
        .expect("manual series");
    assert_eq!(petkit["count"].as_i64(), Some(2));
    let avg = petkit["avg_kg"].as_f64().unwrap();
    assert!(
        (avg - 4.3).abs() < 0.001,
        "petkit avg should be 4.3, got {avg}"
    );
    assert_eq!(manual["count"].as_i64(), Some(1));
    assert_eq!(manual["avg_kg"].as_f64(), Some(4.3));
}

#[actix_web::test]
async fn weight_tags_and_include_filter() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "WeightTagFilter");

    for (i, (kg, note)) in [
        (4.70_f64, "#Petkit a"),
        (4.71, "#Petkit b"),
        (4.72, "#Petkit c"),
        (4.10, "#manual hand"),
        (4.11, "#vet clinic"),
    ]
    .into_iter()
    .enumerate()
    {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/weight")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "measured_at": format!("2026-06-15T{:02}:00:00.000000000Z", i),
                "weight_kg": kg,
                "note": note,
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/weight/tags?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let tags: serde_json::Value = test::read_body_json(resp).await;
    let tags = tags.as_array().expect("tag list");
    assert_eq!(tags[0]["tag"].as_str(), Some("Petkit"));
    assert_eq!(tags[0]["count"].as_i64(), Some(3));
    let names: Vec<&str> = tags.iter().filter_map(|t| t["tag"].as_str()).collect();
    assert!(names.contains(&"manual"));
    assert!(names.contains(&"vet"));

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/weight?pet_id={pet_id}&tags=Petkit"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    let notes: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["note"].as_str().unwrap())
        .collect();
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().all(|n| n.contains("#Petkit")));
}

// ── Health state records ────────────────────────────────────────────────────

#[actix_web::test]
async fn health_state_records_crud() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "HealthStateTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/state")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "level": "ok",
            "occurred_at": "2026-06-15T10:00:00.000000000Z",
            "note": "Seemed fine after breakfast"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let record_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["level"].as_str(), Some("ok"));
    assert_eq!(
        created["note"].as_str(),
        Some("Seemed fine after breakfast")
    );
    assert_eq!(created["local_date"].as_str(), Some("2026-06-15"));

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/state?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    let records = list.as_array().expect("expected array");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["id"].as_str(), Some(record_id.as_str()));

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/health/state/{record_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/state?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let list: serde_json::Value = test::read_body_json(resp).await;
    assert!(list.as_array().unwrap().is_empty());
}

#[actix_web::test]
async fn health_state_list_defaults_to_last_ten_without_date_filter() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "HealthStateLimitTest");

    for hour in 0..12 {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/state")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "level": "ok",
                "occurred_at": format!("2026-06-15T{:02}:00:00.000000000Z", hour)
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/state?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    let records = list.as_array().expect("expected array");
    assert_eq!(records.len(), 10);
    assert_eq!(
        records[0]["occurred_at"].as_str(),
        Some("2026-06-15T11:00:00.000000000Z")
    );
    assert_eq!(
        records[9]["occurred_at"].as_str(),
        Some("2026-06-15T02:00:00.000000000Z")
    );

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/state?pet_id={pet_id}&date_from=2026-06-15&date_to=2026-06-15"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let list: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(list.as_array().unwrap().len(), 12);
}

#[actix_web::test]
async fn health_state_records_returns_json_not_spa() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    let req = test::TestRequest::get()
        .uri("/api/v1/health/state")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let ct = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        ct.contains("application/json"),
        "health/state must return JSON, got: {ct}"
    );
}

// ── API token scopes ──────────────────────────────────────────────────────────

#[actix_web::test]
async fn api_token_created_with_default_all_scope() {
    let (app, _state) = build_dev_app!();
    let req = test::TestRequest::post()
        .uri("/api/v1/api-tokens")
        .set_json(serde_json::json!({ "alias": "test-token" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body["scopes"].as_array().map(|a| a.len()),
        Some(1),
        "default scopes should be [all]"
    );
    assert_eq!(body["scopes"][0].as_str(), Some("all"));
}

#[actix_web::test]
async fn api_token_create_persists_owner_subject() {
    let (app, state) = build_dev_app!();
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/api-tokens")
            .set_json(serde_json::json!({ "alias": "owned" }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let id = body["id"].as_str().unwrap();
    let owner: Option<String> =
        sqlx::query_scalar("SELECT owner_subject FROM api_tokens WHERE id = ?")
            .bind(id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(owner.as_deref(), Some("dev"));
}

/// A session authenticated with an API token can create a new token; the new
/// token inherits the owner_subject from the existing token.
#[actix_web::test]
async fn api_token_can_create_another_token_inheriting_owner() {
    let pool = setup_pool().await;
    let raw = "pm_api_create_via_token_000000000000000000000000000000000000000000000";
    seed_token_for_owner(&pool, raw, "all", "oidc-user-sub").await;
    let state = web::Data::new(AppState::new(pool.clone(), false, None, None));
    let app = build_full_app!(state);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/api-tokens")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "alias": "second-device" }))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        201,
        "should allow token creation via API token"
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    let id = body["id"].as_str().unwrap();

    let owner: Option<String> =
        sqlx::query_scalar("SELECT owner_subject FROM api_tokens WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        owner.as_deref(),
        Some("oidc-user-sub"),
        "new token must inherit owner_subject from the authenticating token"
    );
}

#[actix_web::test]
async fn api_token_created_with_explicit_scopes() {
    let (app, _state) = build_dev_app!();
    let req = test::TestRequest::post()
        .uri("/api/v1/api-tokens")
        .set_json(serde_json::json!({
            "alias": "read-only",
            "scopes": ["api_read", "mcp"]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let scopes: Vec<&str> = body["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(scopes.contains(&"api_read"));
    assert!(scopes.contains(&"mcp"));
    assert!(!scopes.contains(&"api_write"));
}

#[actix_web::test]
async fn api_token_scopes_update_patch() {
    let (app, _state) = build_dev_app!();

    // Create a token
    let create_resp: serde_json::Value = test::read_body_json(
        test::call_service(
            &app,
            test::TestRequest::post()
                .uri("/api/v1/api-tokens")
                .set_json(serde_json::json!({ "alias": "patch-test" }))
                .to_request(),
        )
        .await,
    )
    .await;
    let token_id = create_resp["id"].as_str().unwrap();

    // Patch scopes
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/api-tokens/{token_id}/scopes"))
        .set_json(serde_json::json!({ "scopes": ["api_read"] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200, "PATCH scopes must return 200");
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body["scopes"].as_array().map(|a| a.len()),
        Some(1),
        "should have exactly one scope after patch"
    );
    assert_eq!(body["scopes"][0].as_str(), Some("api_read"));

    // Verify list reflects the change
    let list_resp: serde_json::Value = test::read_body_json(
        test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/api/v1/api-tokens")
                .to_request(),
        )
        .await,
    )
    .await;
    let token = list_resp
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"].as_str() == Some(token_id))
        .expect("token must appear in list");
    assert_eq!(token["scopes"][0].as_str(), Some("api_read"));
}

#[actix_web::test]
async fn api_token_scopes_patch_rejects_unknown_scope() {
    let (app, _state) = build_dev_app!();
    let create_resp: serde_json::Value = test::read_body_json(
        test::call_service(
            &app,
            test::TestRequest::post()
                .uri("/api/v1/api-tokens")
                .set_json(serde_json::json!({ "alias": "bad-scope-test" }))
                .to_request(),
        )
        .await,
    )
    .await;
    let token_id = create_resp["id"].as_str().unwrap();

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/api-tokens/{token_id}/scopes"))
        .set_json(serde_json::json!({ "scopes": ["admin"] }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400, "unknown scope must be rejected");
}

// ── Scope enforcement ─────────────────────────────────────────────────────────
// These tests run against a non-dev app so RequireAuth is active.
// Each test seeds a token with specific scopes and asserts HTTP 200 or 403.

fn sha256_hex(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Seeds a token with the given raw value, scopes, and owner subject.
async fn seed_token_for_owner(pool: &SqlitePool, raw: &str, scopes: &str, owner_subject: &str) {
    let hash = sha256_hex(raw);
    sqlx::query(
        "INSERT INTO api_tokens (id, token_hash, alias, scopes, owner_subject, created_at, last_used_at, active) \
         VALUES (?, ?, ?, ?, ?, datetime('now'), NULL, 1)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&hash)
    .bind(raw)
    .bind(scopes)
    .bind(owner_subject)
    .execute(pool)
    .await
    .unwrap();
}

/// Seeds a token owned by `test-owner`.
async fn seed_token(pool: &SqlitePool, raw: &str, scopes: &str) {
    seed_token_for_owner(pool, raw, scopes, "test-owner").await;
}

/// GET /pets with an api_read token → 200
#[actix_web::test]
async fn scope_api_read_permits_get_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_read_test_000000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "api_read").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        200,
        "api_read token must be able to GET /pets"
    );
}

/// POST /pets with an api_read token → 403
#[actix_web::test]
async fn scope_api_read_denies_post_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_read_only_000000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "api_read").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "name": "Test", "species": "cat" }))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        403,
        "api_read token must be denied POST /pets"
    );
}

/// POST /pets with an api_write token → 201
#[actix_web::test]
async fn scope_api_write_permits_post_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_write_test_00000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "api_write").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "name": "Test", "species": "cat" }))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        201,
        "api_write token must be able to POST /pets"
    );
}

/// GET /pets with an api_write token → 403 (write-only cannot read)
#[actix_web::test]
async fn scope_api_write_denies_get_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_write_only_0000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "api_write").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        403,
        "api_write token must be denied GET /pets"
    );
}

/// GET /pets with an all token → 200
#[actix_web::test]
async fn scope_all_permits_get_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_all_token_000000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "all").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        200,
        "all-scope token must be able to GET /pets"
    );
}

/// POST /pets with an all token → 201
#[actix_web::test]
async fn scope_all_permits_post_pets() {
    let pool = setup_pool().await;
    let raw = "pm_api_all_write_00000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "all").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/pets")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "name": "AllPet", "species": "cat" }))
            .to_request(),
    )
    .await;
    assert_eq!(
        resp.status(),
        201,
        "all-scope token must be able to POST /pets"
    );
}

/// POST /mcp with a mcp-scoped token → 200 (tool list)
#[actix_web::test]
async fn scope_mcp_permits_mcp_endpoint() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_token_000000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": null }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200, "mcp-scoped token must reach /mcp");
}

/// POST /mcp prompts/list → recommended caregiver prompts
#[actix_web::test]
async fn mcp_prompts_list_returns_recommended_prompts() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_prompts_000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "prompts/list", "params": null }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let prompts = body["result"]["prompts"].as_array().expect("prompts array");
    assert_eq!(prompts.len(), 9);
    let names: Vec<_> = prompts.iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(names.contains(&"daily-summary"));
    assert!(names.contains(&"health-check"));
    assert!(names.contains(&"vet-handoff"));
    assert!(names.contains(&"household-overview"));
    let arg_free: Vec<_> = prompts
        .iter()
        .filter(|p| {
            p.get("arguments")
                .and_then(|a| a.as_array())
                .is_some_and(|a| a.is_empty())
        })
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert!(arg_free.contains(&"household-overview"));
    assert!(arg_free.contains(&"household-nutrition"));
    assert!(arg_free.contains(&"household-toileting"));
}

/// initialize negotiates protocol version and returns server instructions.
#[actix_web::test]
async fn mcp_initialize_negotiates_protocol_and_instructions() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_init_00000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "pebble-index", "version": "1.0" }
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body["result"]["protocolVersion"].as_str(),
        Some("2025-06-18")
    );
    let instructions = body["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.contains("petmon"));
    assert!(instructions.contains("pets.list"));
}

#[actix_web::test]
async fn mcp_initialize_accepts_2025_11_25_protocol() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_init1125_000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": { "name": "pebble-index", "version": "1.0" }
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        body["result"]["protocolVersion"].as_str(),
        Some("2025-11-25")
    );
}

/// tools/call includes Pebble Index coreSchema structured content.
#[actix_web::test]
async fn mcp_tools_call_includes_core_schema() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_core_0000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "pets.list", "arguments": {} }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["result"]["_meta"]["coreSchema"], 1);
    let structured = &body["result"]["structuredContent"];
    assert!(structured["output"].is_string());
    assert_eq!(
        structured["semanticResult"]["type"].as_str(),
        Some("Response")
    );
    assert!(structured["semanticResult"]["text"].is_string());
}

#[actix_web::test]
async fn mcp_prompts_get_renders_household_template_without_args() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_house_000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "prompts/get",
                "params": { "name": "household-overview" }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let text = body["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("prompt text");
    assert!(text.contains("pets.list"));
}

#[actix_web::test]
async fn mcp_prompts_get_renders_template() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_prompts_get_0000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "prompts/get",
                "params": {
                    "name": "health-check",
                    "arguments": { "pet_name": "Mittens" }
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    let text = body["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("prompt text");
    assert!(text.contains("Mittens"));
    assert!(text.contains("pets.health-context"));
}

#[actix_web::test]
async fn mcp_prompts_get_unknown_prompt_not_found() {
    let pool = setup_pool().await;
    let raw = "pm_api_mcp_prompts_bad_00000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "mcp").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "prompts/get",
                "params": { "name": "does-not-exist", "arguments": {} }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Unknown prompt"));
}

/// POST /mcp with an api_read token → 403
#[actix_web::test]
async fn scope_api_read_denies_mcp_endpoint() {
    let pool = setup_pool().await;
    let raw = "pm_api_read_nomcp_00000000000000000000000000000000000000000000000000000";
    seed_token(&pool, raw, "api_read").await;
    let state = web::Data::new(AppState::new(pool, false, None, None));
    let app = build_full_app!(state);
    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/mcp")
            .insert_header(("Authorization", format!("Bearer {raw}")))
            .set_json(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": null }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 403, "api_read token must be denied /mcp");
}

#[actix_web::test]
async fn medication_system_formulations_and_intake_by_reference() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MedFormTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Prednisolone",
            "med_type": "pill",
            "color": "#6366f1",
            "emoji": "🦠"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap().to_string();
    assert_eq!(med["emoji"].as_str(), Some("🦠"));

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/health/meds/{med_id}"))
        .set_json(serde_json::json!({ "emoji": "" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let med: serde_json::Value = test::read_body_json(resp).await;
    assert!(med["emoji"].is_null());

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "oval_rounded",
            "dose_fraction": "half",
            "frequency": {
                "morning": 0,
                "midday": 0,
                "evening": 1,
                "every": 3,
                "unit": "days"
            },
            "date_from": "2026-03-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign1: serde_json::Value = test::read_body_json(resp).await;
    let assign1_id = assign1["id"].as_str().unwrap().to_string();
    let form1_id = assign1["formulation_id"].as_str().unwrap().to_string();
    assert_eq!(assign1["effective_dose_mg"].as_f64().unwrap(), 2.5);
    assert_eq!(assign1["formulation"]["pill_shape"], "oval_rounded");

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/health/meds/assignments/{assign1_id}/revise"
        ))
        .set_json(serde_json::json!({
            "formulation_id": form1_id,
            "dose_fraction": "quarter",
            "effective_from": "2026-03-10"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign2: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(assign2["dose_fraction"].as_str(), Some("quarter"));
    assert_eq!(assign2["formulation_id"].as_str(), Some(form1_id.as_str()));

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/health/meds/assignments/{}/revise",
            assign2["id"].as_str().unwrap()
        ))
        .set_json(serde_json::json!({
            "tablet_strength_mg": 1.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "effective_from": "2026-03-15"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign3: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(assign3["effective_dose_mg"].as_f64().unwrap(), 1.0);
    assert_ne!(assign3["formulation_id"].as_str().unwrap(), form1_id);

    let assign3_id = assign3["id"].as_str().unwrap();
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": med_id,
            "assignment_id": assign3_id,
            "taken": true,
            "local_date": "2026-03-15"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(intake["assignment_id"].as_str(), Some(assign3_id));
    assert!(intake["dose_label"].as_str().unwrap().contains("1mg"));
    assert!(intake.get("dosage").is_none());

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/meds/assignments/daily?pet_id={pet_id}&date=2026-03-16"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let not_due: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(not_due.as_array().unwrap().len(), 0);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/meds/assignments/daily?pet_id={pet_id}&date=2026-03-18"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let due: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(due.as_array().unwrap().len(), 1);

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": med_id,
            "assignment_id": assign3_id,
            "taken": true,
            "local_date": "2026-03-16"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/meds/assignments?medication_id={med_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let history: serde_json::Value = test::read_body_json(resp).await;
    let ended = history
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == assign1_id)
        .unwrap();
    assert_eq!(ended["date_to"].as_str(), Some("2026-03-09"));

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Laxatract",
            "med_type": "liquid",
            "color": "#22c55e"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let laxatract: serde_json::Value = test::read_body_json(resp).await;
    let laxatract_id = laxatract["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": laxatract_id,
            "date_from": "2026-03-01",
            "optional": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let optional_assignment: serde_json::Value = test::read_body_json(resp).await;
    let optional_assignment_id = optional_assignment["id"].as_str().unwrap();
    assert_eq!(optional_assignment["dose_label"], "As needed");
    assert!(optional_assignment["liquid_dose_ml"].is_null());

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": laxatract_id,
            "assignment_id": optional_assignment_id,
            "local_date": "2026-03-02"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": laxatract_id,
            "assignment_id": optional_assignment_id,
            "liquid_dose_ml_override": 0.6,
            "local_date": "2026-03-02"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let optional_intake: serde_json::Value = test::read_body_json(resp).await;
    assert!(optional_intake["dose_label"]
        .as_str()
        .unwrap()
        .starts_with("0.6ml"));
    let optional_intake_id = optional_intake["id"].as_str().unwrap();

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/health/meds/intake/{optional_intake_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn med_intake_explicit_occurred_at_is_preserved() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MedTimeTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Daily pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-08-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign: serde_json::Value = test::read_body_json(resp).await;
    let assign_id = assign["id"].as_str().unwrap();

    let occurred_at = "2026-08-10T07:45:00.000000000Z";
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": med_id,
            "assignment_id": assign_id,
            "taken": true,
            "occurred_at": occurred_at,
            "local_date": "2026-08-10"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(intake["occurred_at"].as_str(), Some(occurred_at));
    assert_eq!(intake["local_date"].as_str(), Some("2026-08-10"));
    assert_eq!(intake["taken"].as_bool(), Some(true));
}

#[actix_web::test]
async fn med_intake_omitted_dates_defaults_to_now() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MedNowTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Daily pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": today,
            "optional": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign: serde_json::Value = test::read_body_json(resp).await;
    let assign_id = assign["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": med_id,
            "assignment_id": assign_id,
            "taken": true,
            "dose_fraction_override": "whole"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;
    let occurred_at = intake["occurred_at"].as_str().expect("occurred_at missing");
    assert!(
        occurred_at.starts_with(&today),
        "occurred_at '{occurred_at}' should default to today"
    );
    assert_eq!(intake["local_date"].as_str(), Some(today.as_str()));
}

#[actix_web::test]
async fn med_assignment_end_and_delete() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MedEndTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Course pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-03-01",
            "optional": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign: serde_json::Value = test::read_body_json(resp).await;
    let assign_id = assign["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/health/meds/assignments/{assign_id}/end"))
        .set_json(serde_json::json!({ "ended_on": "2026-03-10" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let ended: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(ended["date_to"].as_str(), Some("2026-03-10"));

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-04-01",
            "optional": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let later: serde_json::Value = test::read_body_json(resp).await;
    let later_id = later["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/intake")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "medication_id": med_id,
            "assignment_id": later_id,
            "taken": true,
            "dose_fraction_override": "whole",
            "local_date": "2026-04-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/health/meds/assignments/{later_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::delete()
        .uri(&format!(
            "/api/v1/health/meds/assignments/{later_id}?cascade=true"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/health/meds/intake?medication_id={med_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let leftover: serde_json::Value = test::read_body_json(resp).await;
    assert!(leftover.as_array().unwrap().is_empty());

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/health/meds/assignments/{assign_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);
}

#[actix_web::test]
async fn medication_bundles_create_take_now_and_delete_with_medication() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MedBundleTest");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Prednisolone",
            "med_type": "pill",
            "color": "#6366f1",
            "emoji": "💊"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med_a: serde_json::Value = test::read_body_json(resp).await;
    let med_a_id = med_a["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_a_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": {
                "morning": 1,
                "midday": 0,
                "evening": 0,
                "every": 1,
                "unit": "days"
            },
            "date_from": "2026-01-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign_a: serde_json::Value = test::read_body_json(resp).await;
    let assign_a_id = assign_a["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Gabapentin",
            "med_type": "pill",
            "color": "#22c55e",
            "emoji": "🌙"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med_b: serde_json::Value = test::read_body_json(resp).await;
    let med_b_id = med_b["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_b_id,
            "tablet_strength_mg": 50.0,
            "pill_shape": "capsule",
            "dose_fraction": "whole",
            "frequency": {
                "morning": 1,
                "midday": 0,
                "evening": 0,
                "every": 1,
                "unit": "days"
            },
            "date_from": "2026-01-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign_b: serde_json::Value = test::read_body_json(resp).await;
    let assign_b_id = assign_b["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Rescue",
            "med_type": "pill",
            "color": "#f97316"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let optional_med: serde_json::Value = test::read_body_json(resp).await;
    let optional_med_id = optional_med["id"].as_str().unwrap().to_string();
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": optional_med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "optional": true,
            "date_from": "2026-01-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let optional_assign: serde_json::Value = test::read_body_json(resp).await;
    let optional_assign_id = optional_assign["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/bundles")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "assignment_ids": [assign_a_id, optional_assign_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/bundles")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "assignment_ids": [assign_a_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/bundles")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "assignment_ids": [assign_a_id, assign_b_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let bundle: serde_json::Value = test::read_body_json(resp).await;
    let bundle_id = bundle["id"].as_str().unwrap().to_string();
    assert_eq!(bundle["name"].as_str(), Some("Prednisolone + Gabapentin"));
    assert_eq!(bundle["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        bundle["items"][0]["medication_id"].as_str(),
        Some(med_a_id.as_str())
    );
    assert_eq!(
        bundle["items"][1]["medication_id"].as_str(),
        Some(med_b_id.as_str())
    );

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/meds/bundles?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let listed: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);

    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/health/meds/bundles/{bundle_id}"))
        .set_json(serde_json::json!({ "name": "Morning pair" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let renamed: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(renamed["name"].as_str(), Some("Morning pair"));

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/health/meds/bundles/{bundle_id}/intake"))
        .set_json(serde_json::json!({}))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intakes: serde_json::Value = test::read_body_json(resp).await;
    let intakes = intakes.as_array().unwrap();
    assert_eq!(intakes.len(), 2);
    assert_eq!(
        intakes[0]["medication_id"].as_str(),
        Some(med_a_id.as_str())
    );
    assert_eq!(
        intakes[1]["medication_id"].as_str(),
        Some(med_b_id.as_str())
    );
    assert_eq!(intakes[0]["taken"].as_bool(), Some(true));
    assert_eq!(intakes[1]["taken"].as_bool(), Some(true));

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Omeprazole",
            "med_type": "pill",
            "color": "#0ea5e9",
            "emoji": "🔵"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med_c: serde_json::Value = test::read_body_json(resp).await;
    let med_c_id = med_c["id"].as_str().unwrap().to_string();
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_c_id,
            "tablet_strength_mg": 10.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": {
                "morning": 1,
                "midday": 0,
                "evening": 0,
                "every": 1,
                "unit": "days"
            },
            "date_from": "2026-01-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assign_c: serde_json::Value = test::read_body_json(resp).await;
    let assign_c_id = assign_c["id"].as_str().unwrap().to_string();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/bundles")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "assignment_ids": [assign_a_id, assign_b_id, assign_c_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let triple: serde_json::Value = test::read_body_json(resp).await;
    let triple_id = triple["id"].as_str().unwrap().to_string();
    assert_eq!(
        triple["name"].as_str(),
        Some("Prednisolone + Gabapentin + Omeprazole")
    );
    assert_eq!(triple["items"].as_array().unwrap().len(), 3);

    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/health/meds/bundles/{triple_id}/intake"))
        .set_json(serde_json::json!({
            "occurred_at": "2026-08-20T08:15:00.000000000Z",
            "local_date": "2026-08-20"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let delayed: serde_json::Value = test::read_body_json(resp).await;
    let delayed = delayed.as_array().unwrap();
    assert_eq!(delayed.len(), 3);
    assert_eq!(
        delayed[0]["occurred_at"].as_str(),
        Some("2026-08-20T08:15:00.000000000Z")
    );
    assert_eq!(delayed[0]["local_date"].as_str(), Some("2026-08-20"));
    for intake in delayed {
        let req = test::TestRequest::delete()
            .uri(&format!(
                "/api/v1/health/meds/intake/{}",
                intake["id"].as_str().unwrap()
            ))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 204);
    }

    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/health/meds/{med_a_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 204);

    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/meds/bundles?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let after_delete: serde_json::Value = test::read_body_json(resp).await;
    assert!(after_delete.as_array().unwrap().is_empty());
}

#[actix_web::test]
async fn shortcuts_med_intake_menu_take_and_download() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "ShortcutMed");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Shortcut Pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-03-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Shortcut PRN",
            "med_type": "pill",
            "color": "#22c55e"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let prn_med: serde_json::Value = test::read_body_json(resp).await;
    let prn_med_id = prn_med["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": prn_med_id,
            "tablet_strength_mg": 2.5,
            "pill_shape": "round",
            "frequency": { "morning": 0, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-03-01",
            "optional": true
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date=2026-03-15"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(menu["status"].as_str(), Some("ok"));
    let choices = menu["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    let labels = menu["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 2);
    let lines = menu["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        labels[0].as_str().unwrap(),
        choices[0]["label"].as_str().unwrap()
    );

    let scheduled = choices
        .iter()
        .find(|c| c["kind"].as_str() == Some("scheduled"))
        .unwrap();
    let sched_med_id = scheduled["medication_id"].as_str().unwrap();
    let sched_assign_id = scheduled["assignment_id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={sched_med_id}&assignment_id={sched_assign_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(intake["medication_id"].as_str(), Some(med_id));
    assert_eq!(intake["source_type"].as_str(), Some("shortcut"));

    let optional = choices
        .iter()
        .find(|c| c["kind"].as_str() == Some("optional_pill"))
        .unwrap();
    let prn_med_id_val = optional["medication_id"].as_str().unwrap();
    let prn_assign_id = optional["assignment_id"].as_str().unwrap();
    assert!(optional["fractions"].as_array().unwrap().len() >= 4);

    // The dose pickers on device show and return the display forms, so those are
    // what the line carries and what the take endpoint has to parse.
    let fraction_labels: Vec<&str> = optional["fraction_labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        fraction_labels,
        ["1", "3/4", "1/2", "1/3", "1/4", "1/8", "1/16"]
    );
    let optional_line = lines
        .iter()
        .map(|line| line.as_str().unwrap())
        .find(|line| line.contains("|optional_pill|"))
        .expect("optional pill line");
    assert!(
        optional_line.ends_with("|1,3/4,1/2,1/3,1/4,1/8,1/16"),
        "line carries display fractions: {optional_line}"
    );

    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={prn_med_id_val}&assignment_id={prn_assign_id}&dose_fraction=1/2"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let prn_intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(prn_intake["medication_id"].as_str(), Some(prn_med_id));
    assert_eq!(prn_intake["dose_fraction_override"].as_str(), Some("half"));

    // Canonical spelling still works for existing API clients.
    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={prn_med_id_val}&assignment_id={prn_assign_id}&dose_fraction=three_quarter"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let prn_intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        prn_intake["dose_fraction_override"].as_str(),
        Some("three_quarter")
    );

    let req = test::TestRequest::get()
        .uri("/api/v1/shortcuts/meds/intake.shortcut")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body = test::read_body(resp).await;
    assert!(body.len() > 1_000);
}

/// Shortcuts and Automate cannot portably count a list, so an empty menu has to
/// be recognisable from a field value.
#[actix_web::test]
async fn shortcuts_med_intake_menu_reports_empty() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "NoMeds");

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date=2026-03-15"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(menu["status"].as_str(), Some("empty"));
    assert!(menu["labels"].as_array().unwrap().is_empty());
    assert!(menu["lines"].as_array().unwrap().is_empty());
}

/// The device flows match a picked label back to a line by string equality, so
/// two identical labels would log both doses on one tap.
#[actix_web::test]
async fn shortcuts_med_intake_menu_labels_are_unique() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "TwinMeds");

    for color in ["#6366f1", "#22c55e"] {
        let req = test::TestRequest::post()
            .uri("/api/v1/health/meds")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "name": "Twin Pill",
                "med_type": "pill",
                "color": color
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
        let med: serde_json::Value = test::read_body_json(resp).await;

        let req = test::TestRequest::post()
            .uri("/api/v1/health/meds/assignments")
            .set_json(serde_json::json!({
                "medication_id": med["id"].as_str().unwrap(),
                "tablet_strength_mg": 5.0,
                "pill_shape": "round",
                "dose_fraction": "whole",
                "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
                "date_from": "2026-03-01"
            }))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 201);
    }

    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date=2026-03-15"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    let labels: Vec<&str> = menu["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 2);
    assert_ne!(labels[0], labels[1], "labels must be distinguishable");
    assert!(labels[1].ends_with(" (2)"), "got {:?}", labels[1]);

    // Every line still starts with its own label, so lookup by label works.
    for (label, line) in labels.iter().zip(menu["lines"].as_array().unwrap()) {
        assert!(line.as_str().unwrap().starts_with(&format!("{label}|")));
    }
}

/// A med with morning + evening frequency stays in the menu after the morning
/// take and disappears only once both doses are recorded.
#[actix_web::test]
async fn shortcuts_med_intake_menu_multi_dose_per_day() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MultiDose");

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds")
            .set_json(serde_json::json!({
                "pet_id": pet_id, "name": "TwiceDaily", "med_type": "pill", "color": "#6366f1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds/assignments")
            .set_json(serde_json::json!({
                "medication_id": med_id,
                "tablet_strength_mg": 5.0,
                "pill_shape": "round",
                "dose_fraction": "whole",
                "frequency": { "morning": 1, "midday": 0, "evening": 1, "every": 1, "unit": "days" },
                "date_from": "2026-03-01"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let menu_url = format!("/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}");

    // Before any take: appears once.
    let menu: serde_json::Value = test::read_body_json(
        test::call_service(&app, test::TestRequest::get().uri(&menu_url).to_request()).await,
    )
    .await;
    assert_eq!(menu["choices"].as_array().unwrap().len(), 1);

    // First take (morning dose).
    let choice0 = &menu["choices"][0];
    let mid = choice0["medication_id"].as_str().unwrap();
    let aid = choice0["assignment_id"].as_str().unwrap();
    assert_eq!(
        test::call_service(
            &app,
            test::TestRequest::post()
                .uri(&format!(
                    "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={mid}&assignment_id={aid}"
                ))
                .to_request(),
        )
        .await
        .status(),
        201
    );

    // After first take: still appears (evening dose still due).
    let menu: serde_json::Value = test::read_body_json(
        test::call_service(&app, test::TestRequest::get().uri(&menu_url).to_request()).await,
    )
    .await;
    assert_eq!(
        menu["choices"].as_array().unwrap().len(),
        1,
        "should still appear after first of two daily doses"
    );

    // Second take (evening dose) — same assignment.
    let choice0 = &menu["choices"][0];
    let mid = choice0["medication_id"].as_str().unwrap();
    let aid = choice0["assignment_id"].as_str().unwrap();
    assert_eq!(
        test::call_service(
            &app,
            test::TestRequest::post()
                .uri(&format!(
                    "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={mid}&assignment_id={aid}"
                ))
                .to_request(),
        )
        .await
        .status(),
        201
    );

    // After both takes: disappears from the menu.
    let menu: serde_json::Value = test::read_body_json(
        test::call_service(&app, test::TestRequest::get().uri(&menu_url).to_request()).await,
    )
    .await;
    assert_eq!(
        menu["choices"].as_array().unwrap().len(),
        0,
        "should disappear once all daily doses are taken"
    );
    assert_eq!(menu["status"].as_str(), Some("empty"));
}

/// A taken scheduled dose disappears from the menu; an optional dose stays.
#[actix_web::test]
async fn shortcuts_med_intake_menu_hides_taken_scheduled() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "HideAfterTake");

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds")
            .set_json(serde_json::json!({
                "pet_id": pet_id, "name": "Daily Pill", "med_type": "pill", "color": "#6366f1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds/assignments")
            .set_json(serde_json::json!({
                "medication_id": med_id,
                "tablet_strength_mg": 5.0,
                "pill_shape": "round",
                "dose_fraction": "whole",
                "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
                "date_from": "2026-03-01"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds")
            .set_json(serde_json::json!({
                "pet_id": pet_id, "name": "PRN Pill", "med_type": "pill", "color": "#22c55e"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);
    let prn: serde_json::Value = test::read_body_json(resp).await;
    let prn_id = prn["id"].as_str().unwrap();

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri("/api/v1/health/meds/assignments")
            .set_json(serde_json::json!({
                "medication_id": prn_id,
                "tablet_strength_mg": 2.5,
                "pill_shape": "round",
                "frequency": { "morning": 0, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
                "date_from": "2026-03-01",
                "optional": true
            }))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();

    // Both appear before any take.
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri(&format!(
                "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}"
            ))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(menu["status"].as_str(), Some("ok"));
    assert_eq!(menu["choices"].as_array().unwrap().len(), 2);

    let scheduled_choice = menu["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"].as_str() == Some("scheduled"))
        .unwrap();
    let s_mid = scheduled_choice["medication_id"]
        .as_str()
        .unwrap()
        .to_string();
    let s_aid = scheduled_choice["assignment_id"]
        .as_str()
        .unwrap()
        .to_string();

    let resp = test::call_service(
        &app,
        test::TestRequest::post()
            .uri(&format!(
                "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={s_mid}&assignment_id={s_aid}"
            ))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 201);

    // After taking the scheduled dose it must not appear; the optional PRN stays.
    let resp = test::call_service(
        &app,
        test::TestRequest::get()
            .uri(&format!(
                "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}"
            ))
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    let choices = menu["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 1, "taken scheduled should disappear");
    assert_eq!(
        choices[0]["kind"].as_str(),
        Some("optional_pill"),
        "only the PRN should remain"
    );
    assert_eq!(menu["status"].as_str(), Some("ok"));
}

#[actix_web::test]
async fn shortcuts_med_intake_take_is_realtime_only() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "DeviceClock");

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Clock Pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-03-01"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    let menu: serde_json::Value = test::read_body_json(resp).await;
    let choice = &menu["choices"][0];
    let t_mid = choice["medication_id"].as_str().unwrap().to_string();
    let t_aid = choice["assignment_id"].as_str().unwrap().to_string();
    let take_base = format!(
        "/api/v1/shortcuts/meds/intake/take?pet_id={pet_id}&medication_id={t_mid}&assignment_id={t_aid}"
    );

    // The server stamps the time, so the dose lands on the server's today.
    let req = test::TestRequest::post().uri(&take_base).to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;

    let occurred_at = intake["occurred_at"].as_str().unwrap().to_string();
    let local_date = intake["local_date"].as_str().unwrap().to_string();
    assert!(occurred_at.starts_with(&local_date), "got {occurred_at}");

    // There is no way to pass a clock: a timestamp param is rejected, not
    // quietly dropped, so a drifted generator fails loudly instead of filing a
    // dose that looks backdated but landed on today.
    for rejected in [
        "occurred_at=2026-03-15T08:30:00.000000000Z",
        "local_date=2026-03-15",
        "occured_at=2026-03-15T08:30:00.000000000Z", // typo in a hand-written call
    ] {
        let req = test::TestRequest::post()
            .uri(&format!("{take_base}&{rejected}"))
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), 400, "{rejected} must be rejected");
    }

    // The params the flows do send stay accepted.
    let req = test::TestRequest::post()
        .uri(&format!("{take_base}&dose_fraction=1/2&source=automate"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let intake: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(intake["local_date"].as_str(), Some(local_date.as_str()));

    // Missing required params → 400.
    let req = test::TestRequest::post()
        .uri("/api/v1/shortcuts/meds/intake/take")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400);
}

#[actix_web::test]
async fn assignment_meal_wait_minutes_stored_and_returned() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "MealWaitPet");

    // Create a medication
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "MealWait Pill",
            "med_type": "pill",
            "color": "#6366f1"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let med: serde_json::Value = test::read_body_json(resp).await;
    let med_id = med["id"].as_str().unwrap();

    // Create an assignment with meal_wait_minutes
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/assignments")
        .set_json(serde_json::json!({
            "medication_id": med_id,
            "tablet_strength_mg": 5.0,
            "pill_shape": "round",
            "dose_fraction": "whole",
            "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
            "date_from": "2026-03-01",
            "meal_wait_minutes": 40
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let assignment: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(assignment["meal_wait_minutes"].as_i64(), Some(40));
    let assignment_id = assignment["id"].as_str().unwrap().to_string();

    // Fetching the assignment list should return meal_wait_minutes
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/health/meds/assignments?pet_id={pet_id}"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let assignments: serde_json::Value = test::read_body_json(resp).await;
    let first = &assignments[0];
    assert_eq!(first["meal_wait_minutes"].as_i64(), Some(40));

    // Assignment also appears in shortcut menu with meal_wait_minutes
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    let choices = menu["choices"].as_array().unwrap();
    let choice = choices
        .iter()
        .find(|c| c["assignment_id"].as_str() == Some(&assignment_id));
    assert!(choice.is_some(), "assignment should appear in menu");
    assert_eq!(
        choice.unwrap()["meal_wait_minutes"].as_i64(),
        Some(40),
        "meal_wait_minutes should be present in menu choice"
    );
}

#[actix_web::test]
async fn shortcuts_bundle_take_creates_records_and_returns_id() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "BundleTakePet");

    // Create two medications
    let create_med = |name: &'static str| {
        test::TestRequest::post()
            .uri("/api/v1/health/meds")
            .set_json(serde_json::json!({
                "pet_id": pet_id,
                "name": name,
                "med_type": "pill",
                "color": "#6366f1"
            }))
    };
    let resp = test::call_service(&app, create_med("BundleMed A").to_request()).await;
    assert_eq!(resp.status(), 201);
    let med_a: serde_json::Value = test::read_body_json(resp).await;
    let med_a_id = med_a["id"].as_str().unwrap();

    let resp = test::call_service(&app, create_med("BundleMed B").to_request()).await;
    assert_eq!(resp.status(), 201);
    let med_b: serde_json::Value = test::read_body_json(resp).await;
    let med_b_id = med_b["id"].as_str().unwrap();

    // Create assignments for both meds
    let create_assignment = |med_id: &str| {
        test::TestRequest::post()
            .uri("/api/v1/health/meds/assignments")
            .set_json(serde_json::json!({
                "medication_id": med_id,
                "tablet_strength_mg": 5.0,
                "pill_shape": "round",
                "dose_fraction": "whole",
                "frequency": { "morning": 1, "midday": 0, "evening": 0, "every": 1, "unit": "days" },
                "date_from": "2026-03-01"
            }))
    };
    let resp = test::call_service(&app, create_assignment(med_a_id).to_request()).await;
    assert_eq!(resp.status(), 201);
    let assign_a: serde_json::Value = test::read_body_json(resp).await;
    let assign_a_id = assign_a["id"].as_str().unwrap();

    let resp = test::call_service(&app, create_assignment(med_b_id).to_request()).await;
    assert_eq!(resp.status(), 201);
    let assign_b: serde_json::Value = test::read_body_json(resp).await;
    let assign_b_id = assign_b["id"].as_str().unwrap();

    // Create a bundle of both assignments
    let req = test::TestRequest::post()
        .uri("/api/v1/health/meds/bundles")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Morning Bundle",
            "assignment_ids": [assign_a_id, assign_b_id]
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let bundle: serde_json::Value = test::read_body_json(resp).await;
    let bundle_id = bundle["id"].as_str().unwrap().to_string();

    // Bundle should appear in shortcut menu as a single bundle choice
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let req = test::TestRequest::get()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/menu?pet_id={pet_id}&date={today}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let menu: serde_json::Value = test::read_body_json(resp).await;
    let choices = menu["choices"].as_array().unwrap();
    // The bundle should appear in the menu
    let bundle_choice = choices
        .iter()
        .find(|c| c["kind"].as_str() == Some("bundle"));
    assert!(bundle_choice.is_some(), "bundle should appear in menu");
    assert_eq!(
        bundle_choice.unwrap()["bundle_id"].as_str(),
        Some(bundle_id.as_str())
    );
    // Individual member meds should also appear so they can be taken separately
    assert!(
        choices
            .iter()
            .any(|c| c["kind"].as_str() == Some("scheduled")),
        "individual scheduled meds should also appear alongside the bundle"
    );

    // Take the bundle via the shortcut take-bundle endpoint
    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/take-bundle?pet_id={pet_id}&bundle_id={bundle_id}"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let result: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        result["id"].as_str(),
        Some(bundle_id.as_str()),
        "response id matches bundle_id"
    );
    let records = result["records"].as_array().unwrap();
    assert_eq!(records.len(), 2, "one record per bundle member");

    // Unknown params must be rejected (real-time only)
    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/v1/shortcuts/meds/intake/take-bundle?pet_id={pet_id}&bundle_id={bundle_id}&occurred_at=2026-03-15T08:30:00.000000000Z"
        ))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 400, "backdating param must be rejected");
}

#[actix_web::test]
async fn pet_settings_nudge_roundtrip() {
    let pool = setup_pool().await;
    let state = web::Data::new(AppState::new(pool, true, None, None));
    let app = build_app!(state);

    // Create a pet (its id will be a freshly generated UUID)
    let req = test::TestRequest::post()
        .uri("/api/v1/pets")
        .insert_header(("Authorization", "Bearer dev"))
        .set_json(serde_json::json!({ "name": "TestBird", "species": "parrot" }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let pet: serde_json::Value = test::read_body_json(resp).await;
    let pet_id = pet["id"].as_str().unwrap().to_string();

    // POST med_nudge settings — exercises the FK path
    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/pets/{pet_id}/settings/med_nudge"))
        .insert_header(("Authorization", "Bearer dev"))
        .set_json(serde_json::json!({
            "morning": { "enabled": true, "deadline_hour": 9 },
            "midday":  { "enabled": false, "deadline_hour": 0 },
            "evening": { "enabled": false, "deadline_hour": 0 }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(
        resp.status(),
        200,
        "body: {:?}",
        test::read_body(resp).await
    );

    // GET it back
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/pets/{pet_id}/settings/med_nudge"))
        .insert_header(("Authorization", "Bearer dev"))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["morning"]["enabled"], true);
}

#[actix_web::test]
async fn nutrition_schedule_notify_roundtrip_and_floors_times() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "NotifySnap");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "notify": true,
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:07", "min": 10, "max": 50 }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(created["notify"].as_bool(), Some(true));
    let rules: serde_json::Value =
        serde_json::from_str(created["rules_json"].as_str().unwrap()).unwrap();
    assert_eq!(rules["windows"][0]["from"], "08:00");
    assert!(rules["windows"][0].get("to").is_none());

    let schedule_id = created["id"].as_str().unwrap();
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/nutrition/schedules/{schedule_id}"))
        .set_json(serde_json::json!({ "notify": false }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let updated: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(updated["notify"].as_bool(), Some(false));
}

#[actix_web::test]
async fn nutrition_schedule_windows_sorted_by_time_on_save() {
    let (app, _state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "SortedWindows");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Meals",
            "rules": {
                "type": "food",
                "windows": [
                    { "from": "22:00", "min": 10, "max": 12 },
                    { "from": "01:00", "min": 8, "max": 10 }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let rules: serde_json::Value =
        serde_json::from_str(created["rules_json"].as_str().unwrap()).unwrap();
    let windows = rules["windows"].as_array().unwrap();
    assert_eq!(windows[0]["from"], "01:00");
    assert_eq!(windows[1]["from"], "22:00");
}

#[actix_web::test]
async fn feeding_nudge_notifies_when_behind_at_scheduled_time() {
    use chrono::TimeZone;
    use petmon::domain::notification::KIND_FEEDING_NUDGE;

    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "FeedNudge");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "notify": true,
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:00", "min": 10, "max": 50 },
                    { "from": "12:00", "min": 10, "max": 40 }
                ]
            }
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 201);

    let before = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 7, 50, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, before)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), 200);
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        notes.as_array().unwrap().is_empty(),
        "no notify before scheduled feeding time"
    );

    let at_feeding_time = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 8, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_feeding_time)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["kind"].as_str(), Some(KIND_FEEDING_NUDGE));
    assert_eq!(
        notes[0]["title"].as_str(),
        Some("Time to give some liquid to FeedNudge.")
    );
    assert_eq!(notes[0]["body"].as_str(), Some("Hydration · 08:00"));
    assert_eq!(notes[0]["link_path"].as_str(), Some("/nutrition"));

    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_feeding_time)
        .await
        .unwrap();
    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        notes.as_array().unwrap().len(),
        1,
        "duplicate feeding reminder must be suppressed"
    );

    let later_same_slot = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 8, 20, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, later_same_slot)
        .await
        .unwrap();
    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        notes.as_array().unwrap().len(),
        1,
        "still behind later in the day must not re-nudge until the next feeding time"
    );

    let midday_feeding = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 12, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, midday_feeding)
        .await
        .unwrap();
    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(
        notes.as_array().unwrap().len(),
        2,
        "second window gets its own reminder"
    );
}

/// Intake ahead of the cumulative schedule at a feeding time must not nudge.
#[actix_web::test]
async fn feeding_nudge_skips_when_ahead_of_chart_schedule_at_feeding_time() {
    use chrono::TimeZone;

    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "AheadAt1400");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "notify": true,
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "14:00", "min": 20, "max": 26 }
                ]
            }
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "liquids",
            "amount": 30,
            "unit": "ml",
            "occurred_at": "2026-07-18T13:50:00.000000000Z",
            "local_date": "2026-07-18"
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    let at_1400 = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 14, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_1400)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        notes.as_array().unwrap().is_empty(),
        "30 ml is ahead of the 26 ml schedule step at 14:00"
    );
}

#[actix_web::test]
async fn feeding_nudge_skips_when_intake_meets_due_or_notify_off() {
    use chrono::TimeZone;

    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "OnTrackNudge");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "notify": true,
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:00", "min": 10, "max": 50 }
                ]
            }
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/records")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "category": "liquids",
            "amount": 50,
            "unit": "ml",
            "occurred_at": "2026-07-18T07:30:00.000000000Z",
            "local_date": "2026-07-18"
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    let at_window = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 8, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_window)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        notes.as_array().unwrap().is_empty(),
        "on-track intake should not notify"
    );

    let pet_id = api_create_pet!(&app, "SilentNudge");
    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Meals",
            "notify": false,
            "rules": {
                "type": "food",
                "windows": [
                    { "from": "08:00", "min": 20, "max": 40 }
                ]
            }
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_window)
        .await
        .unwrap();
    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        notes.as_array().unwrap().is_empty(),
        "notify=false must not send a reminder"
    );
}

#[actix_web::test]
async fn feeding_nudge_food_schedule_uses_food_wording() {
    use chrono::TimeZone;
    use petmon::domain::notification::KIND_FEEDING_NUDGE;

    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "FoodNudge");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Meals",
            "notify": true,
            "rules": {
                "type": "food",
                "windows": [
                    { "from": "08:00", "min": 20, "max": 40 }
                ]
            }
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    let at_feeding_time = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 8, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_feeding_time)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["kind"].as_str(), Some(KIND_FEEDING_NUDGE));
    assert_eq!(
        notes[0]["title"].as_str(),
        Some("Time to give some food to FoodNudge.")
    );
}

/// Wet-food moisture counts toward a liquid schedule, matching the chart total.
/// Direct liquid of 120 ml is behind a 190 ml due, but 100 g wet food adds 77 ml.
#[actix_web::test]
async fn feeding_nudge_liquid_counts_wet_food_fluid() {
    use chrono::TimeZone;

    let (app, state) = build_dev_app!();
    let pet_id = api_create_pet!(&app, "FoodFluidNudge");

    let req = test::TestRequest::post()
        .uri("/api/v1/nutrition/schedules")
        .set_json(serde_json::json!({
            "pet_id": pet_id,
            "name": "Hydration",
            "notify": true,
            "rules": {
                "type": "liquid",
                "windows": [
                    { "from": "08:00", "min": 100, "max": 190 }
                ]
            }
        }))
        .to_request();
    assert_eq!(test::call_service(&app, req).await.status(), 201);

    for record in [
        serde_json::json!({
            "pet_id": pet_id,
            "category": "liquids",
            "amount": 120,
            "unit": "ml",
            "occurred_at": "2026-07-18T07:30:00.000000000Z",
            "local_date": "2026-07-18"
        }),
        serde_json::json!({
            "pet_id": pet_id,
            "category": "wet_food",
            "amount": 100,
            "unit": "g",
            "occurred_at": "2026-07-18T07:45:00.000000000Z",
            "local_date": "2026-07-18"
        }),
    ] {
        let req = test::TestRequest::post()
            .uri("/api/v1/nutrition/records")
            .set_json(record)
            .to_request();
        assert_eq!(test::call_service(&app, req).await.status(), 201);
    }

    let at_window = chrono_tz::UTC
        .with_ymd_and_hms(2026, 7, 18, 8, 0, 0)
        .unwrap();
    petmon::services::feeding_nudge_service::run_feeding_nudge_check(&state.pool, at_window)
        .await
        .unwrap();

    let req = test::TestRequest::get()
        .uri("/api/v1/notifications?unread_only=true")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let notes: serde_json::Value = test::read_body_json(resp).await;
    assert!(
        notes.as_array().unwrap().is_empty(),
        "100 g wet food (77 ml) plus 120 ml liquid is 197 ml total, ahead of 190"
    );
}
