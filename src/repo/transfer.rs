//! Persistence primitives for the portable care-data transfer bundle.
//!
//! Every exported table is described once in [`TABLES`]: the columns that are
//! exported, the columns that are deliberately left out, and how the rows are
//! scoped to visible pets. The SQL is generated from that description and a
//! test compares it with the live schema, so a new column or care table cannot
//! silently fall out of the bundle.
use serde_json::Value;
use sqlx::{Row, SqlitePool};

use crate::{
    embedding::PetVisibility,
    error::{AppError, AppResult},
};

/// How a column's value is written into the bundle.
#[derive(Clone, Copy, Debug)]
pub enum Column {
    /// Copied as stored.
    Plain(&'static str),
    /// A pet UUID, normalised to the canonical hyphenated form whether SQLite
    /// holds it as a 16-byte BLOB or as text.
    PetId(&'static str),
}

impl Column {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain(name) | Self::PetId(name) => name,
        }
    }

    fn expression(self) -> String {
        match self {
            Self::Plain(name) => name.to_string(),
            Self::PetId(name) => format!(
                "(SELECT CASE WHEN h IS NULL THEN NULL ELSE \
                 substr(h,1,8)||'-'||substr(h,9,4)||'-'||substr(h,13,4)||'-'||substr(h,17,4)||'-'||substr(h,21) END \
                 FROM (SELECT CASE WHEN {name} IS NULL THEN NULL \
                 WHEN typeof({name}) = 'blob' THEN lower(hex({name})) \
                 ELSE replace(lower({name}), '-', '') END AS h))"
            ),
        }
    }
}

/// Which rows of a table belong to the visible pets.
#[derive(Clone, Copy, Debug)]
pub enum Scope {
    /// The table has its own pet column.
    Pet(&'static str),
    /// Rows hang off a parent table that has a `pet_id` column.
    Parent {
        column: &'static str,
        table: &'static str,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Table {
    pub name: &'static str,
    pub columns: &'static [Column],
    /// Columns intentionally excluded from the bundle.
    pub excluded: &'static [&'static str],
    pub scope: Scope,
    pub order_by: &'static str,
}

use Column::{PetId as P, Plain as C};

/// Telegram delivery references point at messages sent by this instance's bot.
/// Another instance cannot edit or delete them, so they never travel.
const TELEGRAM_DELIVERY: &[&str] = &[
    "telegram_message_id",
    "telegram_chat_id",
    "telegram_thread_id",
    "telegram_bot_id",
];

pub const TABLES: &[Table] = &[
    Table {
        name: "pets",
        columns: &[
            P("id"),
            C("name"),
            C("species"),
            C("status"),
            C("breed"),
            C("birth_date"),
            C("blood_type"),
            C("color"),
            C("weight_kg"),
            C("feeding_notes"),
            C("telegram_nutrition_chat_id"),
            C("telegram_nutrition_thread_id"),
            C("telegram_meds_chat_id"),
            C("telegram_meds_thread_id"),
            C("elimination_auto_categorize_by_duration"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("id"),
        order_by: "id",
    },
    Table {
        name: "nutrition_records",
        columns: &[
            C("id"),
            P("pet_id"),
            C("occurred_at"),
            C("local_date"),
            C("category"),
            C("amount"),
            C("unit"),
            C("note"),
            C("source_type"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: TELEGRAM_DELIVERY,
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "elimination_records",
        columns: &[
            C("id"),
            P("pet_id"),
            C("occurred_at"),
            C("local_date"),
            C("event_type"),
            C("subtype"),
            C("duration_seconds"),
            C("note"),
            C("source_type"),
            C("is_auto_categorized"),
            C("auto_categorize_confidence"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "health_records",
        columns: &[
            C("id"),
            P("pet_id"),
            C("occurred_at"),
            C("local_date"),
            C("record_type"),
            C("note"),
            C("payload_json"),
            C("source_type"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "day_notes",
        columns: &[
            C("id"),
            P("pet_id"),
            C("local_date"),
            C("note"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "nutrition_schedules",
        columns: &[
            C("id"),
            P("pet_id"),
            C("name"),
            C("active"),
            C("notify"),
            C("rules_json"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "weight_records",
        columns: &[
            C("id"),
            P("pet_id"),
            C("measured_at"),
            C("local_date"),
            C("weight_kg"),
            C("note"),
            C("source_type"),
            C("created_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "medications",
        columns: &[
            C("id"),
            P("pet_id"),
            C("name"),
            C("med_type"),
            C("color"),
            C("emoji"),
            C("description"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "med_formulations",
        columns: &[
            C("id"),
            C("medication_id"),
            C("tablet_strength_mg"),
            C("pill_shape"),
            C("liquid_concentration_mg_per_ml"),
            C("created_at"),
        ],
        excluded: &[],
        scope: Scope::Parent {
            column: "medication_id",
            table: "medications",
        },
        order_by: "id",
    },
    Table {
        name: "med_assignments",
        columns: &[
            C("id"),
            C("medication_id"),
            P("pet_id"),
            C("formulation_id"),
            C("dose_fraction"),
            C("liquid_dose_ml"),
            C("frequency_json"),
            C("date_from"),
            C("date_to"),
            C("optional"),
            C("meal_wait_minutes"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "med_intake_records",
        columns: &[
            C("id"),
            P("pet_id"),
            C("medication_id"),
            C("assignment_id"),
            C("dose_fraction_override"),
            C("liquid_dose_ml_override"),
            C("occurred_at"),
            C("local_date"),
            C("taken"),
            C("note"),
            C("source_type"),
            C("created_at"),
        ],
        excluded: TELEGRAM_DELIVERY,
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "med_bundles",
        columns: &[
            C("id"),
            P("pet_id"),
            C("name"),
            C("created_at"),
            C("updated_at"),
        ],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "id",
    },
    Table {
        name: "med_bundle_items",
        columns: &[C("bundle_id"), C("medication_id"), C("position")],
        excluded: &[],
        scope: Scope::Parent {
            column: "bundle_id",
            table: "med_bundles",
        },
        order_by: "bundle_id, medication_id",
    },
    // Every key: pet settings are pet configuration, and an importer that does
    // not know a key can skip it, whereas a key dropped here is lost.
    Table {
        name: "pet_settings",
        columns: &[P("pet_id"), C("key"), C("value_json"), C("updated_at")],
        excluded: &[],
        scope: Scope::Pet("pet_id"),
        order_by: "pet_id, key",
    },
];

/// Tables that are not care data, or are derived from it, and stay behind.
pub const EXCLUDED_TABLES: &[&str] = &[
    // Instance configuration and credentials.
    "app_settings",
    "api_tokens",
    "instance_admins",
    "instance_admin_bootstrap",
    // Per-user state and browser endpoints.
    "user_settings",
    "push_subscriptions",
    "notifications",
    "notification_reads",
    "notification_delivery_claims",
    // Retrained from the exported elimination records.
    "elimination_classifiers",
];

impl Table {
    fn select(&self, visibility: &PetVisibility) -> String {
        let fields = self
            .columns
            .iter()
            .map(|column| format!("'{}', {}", column.name(), column.expression()))
            .collect::<Vec<_>>()
            .join(", ");
        let filter = match self.scope {
            Scope::Pet(column) => visibility.predicate(column),
            Scope::Parent { column, table } => format!(
                "{column} IN (SELECT id FROM {table} WHERE {})",
                visibility.predicate("pet_id")
            ),
        };
        format!(
            "SELECT json_object({fields}) FROM {} WHERE {filter} ORDER BY {}",
            self.name, self.order_by
        )
    }
}

/// Rows of `table` that belong to the visible pets.
pub async fn rows(
    pool: &SqlitePool,
    table: &Table,
    visibility: &PetVisibility,
) -> AppResult<Vec<Value>> {
    let query = table.select(visibility);
    let rows = sqlx::query(sqlx::AssertSqlSafe(query))
        .fetch_all(pool)
        .await?;
    rows.into_iter()
        .map(|row| {
            let json: String = row.try_get(0)?;
            serde_json::from_str(&json)
                .map_err(|_| AppError::Internal("database returned invalid transfer JSON".into()))
        })
        .collect()
}

/// Day notes that belong to no pet.
pub async fn count_global_day_notes(pool: &SqlitePool) -> AppResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM day_notes WHERE pet_id IS NULL")
            .fetch_one(pool)
            .await?,
    )
}

/// Highest applied migration, i.e. the schema the rows were read from.
pub async fn schema_version(pool: &SqlitePool) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
    )
    .fetch_one(pool)
    .await?)
}
