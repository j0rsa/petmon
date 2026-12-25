use actix_web::{test, web, App};
use futures::future::BoxFuture;
use petmon::{
    api,
    auth::{
        identity::{Identity, IdentityKind},
        AppState,
    },
    embedding::{IdentityAdapter, PetVisibility, ResourceAction, ResourcePolicy},
    error::{AppError, AppResult},
    middleware,
    repo::transfer::{Column, EXCLUDED_TABLES, TABLES},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

const TS: &str = "2024-01-01T12:00:00.000000000Z";

async fn pool() -> SqlitePool {
    // One connection, so a PRAGMA applies to every later statement.
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    petmon::db::run_migrations(&pool).await.unwrap();
    pool
}

async fn exec(pool: &SqlitePool, sql: &str, pet: Uuid, prefix: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.replace("{p}", prefix)))
        .bind(pet)
        .execute(pool)
        .await
        .unwrap();
}

/// One row in every exported table, ids prefixed so each pet's rows are distinguishable.
async fn seed(pool: &SqlitePool, pet: Uuid, prefix: &str) {
    exec(pool, &format!("INSERT INTO pets (id, name, species, status, telegram_nutrition_chat_id, telegram_nutrition_thread_id, telegram_meds_chat_id, created_at, updated_at) VALUES (?, '{{p}}-pet', 'cat', 'active', '-100-secret', '42', '-100-other', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO nutrition_records (id, pet_id, occurred_at, local_date, category, amount, unit, source_type, created_at, updated_at, telegram_message_id, telegram_chat_id, telegram_thread_id, telegram_bot_id) VALUES ('{{p}}-nr', ?, '{TS}', '2024-01-01', 'liquids', 40, 'ml', 'manual', '{TS}', '{TS}', 7, '-100-secret', '42', 'bot')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO elimination_records (id, pet_id, occurred_at, local_date, event_type, created_at, updated_at) VALUES ('{{p}}-er', ?, '{TS}', '2024-01-01', 'urination', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO health_records (id, pet_id, occurred_at, local_date, record_type, created_at, updated_at) VALUES ('{{p}}-hr', ?, '{TS}', '2024-01-01', 'vomit', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO day_notes (id, pet_id, local_date, note, created_at, updated_at) VALUES ('{{p}}-dn', ?, '2024-01-01', 'note', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO nutrition_schedules (id, pet_id, name, created_at, updated_at) VALUES ('{{p}}-ns', ?, 'Water', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO weight_records (id, pet_id, measured_at, local_date, weight_kg, created_at) VALUES ('{{p}}-wr', ?, '{TS}', '2024-01-01', 4.2, '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO medications (id, pet_id, name, med_type, created_at, updated_at) VALUES ('{{p}}-med', ?, 'Med', 'pill', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO med_formulations (id, medication_id, created_at) SELECT '{{p}}-form', '{{p}}-med', '{TS}' WHERE ? IS NOT NULL"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO med_assignments (id, medication_id, pet_id, formulation_id, date_from, created_at, updated_at) VALUES ('{{p}}-asg', '{{p}}-med', ?, '{{p}}-form', '2024-01-01', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO med_intake_records (id, pet_id, medication_id, assignment_id, occurred_at, local_date, created_at, telegram_message_id, telegram_chat_id, telegram_thread_id, telegram_bot_id) VALUES ('{{p}}-int', ?, '{{p}}-med', '{{p}}-asg', '{TS}', '2024-01-01', '{TS}', 8, '-100-other', NULL, 'bot')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO med_bundles (id, pet_id, name, created_at, updated_at) VALUES ('{{p}}-bun', ?, 'Morning', '{TS}', '{TS}')"), pet, prefix).await;
    exec(pool, "INSERT INTO med_bundle_items (bundle_id, medication_id, position) SELECT '{p}-bun', '{p}-med', 0 WHERE ? IS NOT NULL", pet, prefix).await;
    exec(pool, &format!("INSERT INTO pet_settings (pet_id, key, value_json, updated_at) VALUES (?, 'med_nudge', '{{}}', '{TS}')"), pet, prefix).await;
    exec(pool, &format!("INSERT INTO pet_settings (pet_id, key, value_json, updated_at) VALUES (?, 'ckd_monitoring', '{{\"enabled\":true}}', '{TS}')"), pet, prefix).await;
}

struct Restricted(Vec<Uuid>);
impl ResourcePolicy for Restricted {
    fn authorize<'a>(
        &'a self,
        _: &'a SqlitePool,
        _: &'a Identity,
        pet: Option<Uuid>,
        _: ResourceAction,
    ) -> BoxFuture<'a, AppResult<()>> {
        Box::pin(async move {
            if pet.is_some_and(|id| self.0.contains(&id)) {
                Ok(())
            } else {
                Err(AppError::Forbidden("test policy denied".into()))
            }
        })
    }
    fn visibility<'a>(
        &'a self,
        _: &'a SqlitePool,
        _: &'a Identity,
    ) -> BoxFuture<'a, AppResult<PetVisibility>> {
        Box::pin(async { Ok(PetVisibility::Ids(self.0.clone())) })
    }
}

struct Session;
impl IdentityAdapter for Session {
    fn authenticate<'a>(
        &'a self,
        _: &'a SqlitePool,
        _: &'a str,
    ) -> BoxFuture<'a, AppResult<Identity>> {
        Box::pin(async {
            Ok(Identity {
                subject: "ordinary-user".into(),
                kind: IdentityKind::Oidc,
                ..Identity::dev()
            })
        })
    }
}

/// Standalone dev-mode state: the shared-pet policy sees every pet.
fn standalone(pool: &SqlitePool) -> AppState {
    AppState::new(pool.clone(), true, None, None)
}

/// An embedder whose policy only shows `visible`.
fn restricted(pool: &SqlitePool, visible: Vec<Uuid>) -> AppState {
    let mut state = AppState::new(pool.clone(), false, None, None);
    state.resource_policy = Arc::new(Restricted(visible));
    state.identity_adapter = Some(Arc::new(Session));
    state
}

async fn download(state: AppState) -> (u16, Option<String>, Value) {
    let app = test::init_service(
        App::new().app_data(web::Data::new(state)).service(
            web::scope("/api/v1")
                .wrap(middleware::auth::RequireAuth)
                .configure(api::configure_full),
        ),
    )
    .await;
    let response = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/exports/transfer/oss")
            .insert_header(("Authorization", "Bearer session"))
            .to_request(),
    )
    .await;
    let status = response.status().as_u16();
    let cache = response
        .headers()
        .get("cache-control")
        .map(|value| value.to_str().unwrap().to_string());
    (status, cache, test::read_body_json(response).await)
}

fn collection<'a>(bundle: &'a Value, name: &str) -> &'a Vec<Value> {
    bundle["data"][name].as_array().unwrap()
}

#[actix_web::test]
async fn cloud_transfer_is_a_checked_care_bundle_without_credentials_or_message_references() {
    let pool = pool().await;
    let pet = Uuid::new_v4();
    seed(&pool, pet, "a").await;

    let (status, cache, bundle) = download(standalone(&pool)).await;
    assert_eq!(status, 200, "{bundle}");
    assert_eq!(cache.as_deref(), Some("no-store"));
    assert_eq!(bundle["format"], "petmon-transfer");
    assert_eq!(bundle["version"], 1);

    let exported = &collection(&bundle, "pets")[0];
    assert_eq!(exported["id"], pet.to_string());
    assert_eq!(exported["telegram_nutrition_chat_id"], "-100-secret");
    assert_eq!(exported["telegram_nutrition_thread_id"], "42");
    assert_eq!(exported["telegram_meds_chat_id"], "-100-other");

    // Every table has its row, linked to the canonical pet id.
    for table in TABLES {
        let rows = collection(&bundle, table.name);
        assert!(!rows.is_empty(), "{} is empty", table.name);
        if table.columns.iter().any(|c| c.name() == "pet_id") {
            assert!(
                rows.iter().all(|row| row["pet_id"] == pet.to_string()),
                "{} has an unnormalised pet_id: {rows:?}",
                table.name
            );
        }
    }
    for table in ["nutrition_records", "med_intake_records"] {
        let row = collection(&bundle, table)[0].as_object().unwrap();
        for column in [
            "telegram_message_id",
            "telegram_chat_id",
            "telegram_thread_id",
            "telegram_bot_id",
        ] {
            assert!(!row.contains_key(column), "{table}.{column} was exported");
        }
    }
}

#[actix_web::test]
async fn transfer_keeps_every_pet_setting_key() {
    let pool = pool().await;
    seed(&pool, Uuid::new_v4(), "a").await;
    let (_, _, bundle) = download(standalone(&pool)).await;
    let keys: BTreeSet<_> = collection(&bundle, "pet_settings")
        .iter()
        .map(|row| row["key"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        keys,
        BTreeSet::from(["ckd_monitoring".into(), "med_nudge".into()])
    );
}

#[actix_web::test]
async fn transfer_checksums_and_schema_version_describe_the_data() {
    let pool = pool().await;
    seed(&pool, Uuid::new_v4(), "a").await;
    let (_, _, bundle) = download(standalone(&pool)).await;

    let checksums = bundle["manifest"]["checksums"].as_object().unwrap();
    assert_eq!(checksums.len(), TABLES.len());
    for table in TABLES {
        let bytes = serde_json::to_vec(collection(&bundle, table.name)).unwrap();
        assert_eq!(
            checksums[table.name],
            format!("{:x}", Sha256::digest(bytes)),
            "{} checksum",
            table.name
        );
    }

    let migrations = std::fs::read_dir("migrations")
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "sql")
        })
        .count() as i64;
    assert_eq!(bundle["manifest"]["source_schema_version"], migrations);
}

#[actix_web::test]
async fn transfer_only_contains_pets_the_policy_shows() {
    let pool = pool().await;
    let (visible, hidden) = (Uuid::new_v4(), Uuid::new_v4());
    seed(&pool, visible, "v").await;
    seed(&pool, hidden, "h").await;

    let (status, _, bundle) = download(restricted(&pool, vec![visible])).await;
    assert_eq!(status, 200, "{bundle}");
    for table in TABLES {
        let rows = collection(&bundle, table.name);
        let text = serde_json::to_string(rows).unwrap();
        assert!(!rows.is_empty(), "{} lost the visible pet", table.name);
        assert!(
            !text.contains("\"h-"),
            "{} leaked the hidden pet: {text}",
            table.name
        );
        assert!(
            !text.contains(&hidden.to_string()),
            "{} leaked the hidden pet id",
            table.name
        );
    }

    // An empty grant is no access, never the whole instance.
    let (status, _, bundle) = download(restricted(&pool, vec![])).await;
    assert_eq!(status, 200, "{bundle}");
    for table in TABLES {
        assert!(
            collection(&bundle, table.name).is_empty(),
            "{} not empty",
            table.name
        );
    }
}

#[actix_web::test]
async fn instance_wide_day_notes_block_only_a_whole_instance_export() {
    let pool = pool().await;
    let pet = Uuid::new_v4();
    seed(&pool, pet, "a").await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO day_notes (id, pet_id, local_date, note, created_at, updated_at) VALUES ('global', NULL, '2024-01-01', 'everyone', '{TS}', '{TS}')"
    )))
    .execute(&pool)
    .await
    .unwrap();

    let (status, _, body) = download(standalone(&pool)).await;
    assert_eq!(status, 400, "{body}");

    // Someone who sees only their pets is not blocked by, and does not get, the global note.
    let (status, _, bundle) = download(restricted(&pool, vec![pet])).await;
    assert_eq!(status, 200, "{bundle}");
    let notes = collection(&bundle, "day_notes");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["id"], "a-dn");
}

#[actix_web::test]
async fn transfer_normalises_pet_ids_stored_as_text() {
    let pool = pool().await;
    let pet = Uuid::new_v4();
    seed(&pool, pet, "a").await;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO weight_records (id, pet_id, measured_at, local_date, weight_kg, created_at) VALUES ('legacy', '{}', '{TS}', '2024-01-01', 4.0, '{TS}')",
        pet.to_string().to_uppercase()
    )))
    .execute(&pool)
    .await
    .unwrap();

    let (_, _, bundle) = download(restricted(&pool, vec![pet])).await;
    let rows = collection(&bundle, "weight_records");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter().all(|row| row["pet_id"] == pet.to_string()),
        "{rows:?}"
    );
}

/// A new column or care table must be exported or excluded on purpose.
#[actix_web::test]
async fn transfer_covers_the_whole_schema() {
    let pool = pool().await;

    let tables: BTreeSet<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    let described: BTreeSet<String> = TABLES
        .iter()
        .map(|table| table.name)
        .chain(EXCLUDED_TABLES.iter().copied())
        .map(String::from)
        .collect();
    assert_eq!(
        tables, described,
        "add new tables to repo::transfer::TABLES or EXCLUDED_TABLES"
    );

    for table in TABLES {
        let actual: BTreeSet<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{}')",
            table.name
        )))
        .fetch_all(&pool)
        .await
        .unwrap()
        .into_iter()
        .collect();
        let mut expected: BTreeSet<String> = table
            .columns
            .iter()
            .map(|column| column.name().to_string())
            .collect();
        for excluded in table.excluded {
            assert!(
                expected.insert(excluded.to_string()),
                "{}.{excluded} is both exported and excluded",
                table.name
            );
        }
        assert_eq!(
            actual, expected,
            "{}: export the new column or list it in `excluded`",
            table.name
        );
        assert!(
            table
                .columns
                .iter()
                .filter(|column| column.name() == "pet_id"
                    || (table.name == "pets" && column.name() == "id"))
                .all(|column| matches!(column, Column::PetId(_))),
            "{}: pet ids must use Column::PetId",
            table.name
        );
    }
}
