use petmon::{domain::notification::CreateNotification, repo::notifications};

async fn pool() -> sqlx::SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    petmon::db::run_migrations(&pool).await.unwrap();
    pool
}

fn event(id: &str) -> CreateNotification {
    CreateNotification {
        kind: "med.nudge".into(),
        title: "Reminder".into(),
        body: None,
        link_path: "/health".into(),
        link_hash: None,
        pet_id: None,
        pet_name: None,
        source_kind: Some("med_nudge".into()),
        source_id: Some(id.into()),
    }
}

#[tokio::test]
async fn reminder_claims_survive_dismissal_and_concurrent_ticks() {
    let pool = pool().await;
    let (first, concurrent) = tokio::join!(
        notifications::create(&pool, event("pet:date:8")),
        notifications::create(&pool, event("pet:date:8"))
    );
    assert_eq!(
        usize::from(first.unwrap().is_some()) + usize::from(concurrent.unwrap().is_some()),
        1
    );
    notifications::delete_all(&pool).await.unwrap();
    assert!(notifications::create(&pool, event("pet:date:8"))
        .await
        .unwrap()
        .is_none());
    assert!(notifications::create(&pool, event("pet:date:12"))
        .await
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn failed_notification_insert_rolls_back_delivery_claim() {
    let pool = pool().await;
    let mut invalid = event("retry");
    invalid.pet_id = Some(uuid::Uuid::new_v4());
    assert!(notifications::create(&pool, invalid).await.is_err());
    assert!(notifications::create(&pool, event("retry"))
        .await
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn migration_claims_existing_events_before_they_can_be_dismissed() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations")
        .run_to(23, &pool)
        .await
        .unwrap();
    // Use the released schema: the current notification repository requires claims.
    sqlx::query("INSERT INTO notifications (id, kind, title, link_path, source_kind, source_id, created_at) VALUES ('existing', 'med.nudge', 'Reminder', '/health', 'med_nudge', 'existing', '2026-01-01T00:00:00Z')")
        .execute(&pool).await.unwrap();
    petmon::db::run_migrations(&pool).await.unwrap();
    notifications::delete_all(&pool).await.unwrap();
    assert!(notifications::create(&pool, event("existing"))
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn standalone_inbox_keeps_newest_ten_per_kind() {
    use petmon::auth::identity::Identity;
    use petmon::notification_runtime::{NotificationBackend, StandaloneNotifications};

    let pool = pool().await;
    let backend = StandaloneNotifications;
    let actor = Identity::dev();

    let mut other = event("other");
    other.kind = "nutrition.feeding_nudge".into();
    backend.create(&pool, other).await.unwrap().unwrap();

    let mut ids = Vec::new();
    for n in 0..10 {
        let created = backend.create(&pool, event(&format!("slot:{n}"))).await;
        ids.push(created.unwrap().unwrap().id);
    }
    // Read state must cascade with the row and not protect it.
    backend.mark_read(&pool, &actor, &ids[0]).await.unwrap();
    assert_eq!(
        backend.list(&pool, &actor, 200, false).await.unwrap().len(),
        11
    );

    for n in 10..12 {
        let created = backend.create(&pool, event(&format!("slot:{n}"))).await;
        ids.push(created.unwrap().unwrap().id);
    }

    let kept = backend.list(&pool, &actor, 200, false).await.unwrap();
    let kept_ids: Vec<_> = kept
        .iter()
        .filter(|(n, _)| n.kind == "med.nudge")
        .map(|(n, _)| n.id.clone())
        .collect();
    let newest: Vec<_> = ids[2..].iter().rev().cloned().collect();
    assert_eq!(kept_ids, newest);
    assert_eq!(kept.len(), 11, "the other kind has its own allowance");
    assert_eq!(backend.unread_count(&pool, &actor).await.unwrap(), 11);
    let reads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notification_reads")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(reads, 0);

    // A pruned reminder must not be delivered a second time.
    assert!(backend
        .create(&pool, event("slot:0"))
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn startup_prunes_an_inbox_that_already_overflowed() {
    let pool = pool().await;
    for n in 0..25 {
        notifications::create(&pool, event(&format!("old:{n}")))
            .await
            .unwrap();
    }
    petmon::services::startup::prune_notifications(&pool).await;
    let left = notifications::list_for_reader(&pool, "dev", 200, false)
        .await
        .unwrap();
    assert_eq!(left.len(), 10);
    assert_eq!(left[0].0.source_id.as_deref(), Some("old:24"));
}
