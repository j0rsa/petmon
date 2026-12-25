//! Portable care-data transfer bundle.
//!
//! The bundle is a versioned JSON document rather than a SQLite copy. It holds
//! only care data for the pets the actor can see, and leaves behind identity,
//! credentials, administration, push state and historical Telegram delivery
//! references. Pet Telegram destinations travel with the pet; they contain no
//! bot credential.
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

use crate::{
    embedding::{PetVisibility, ServiceContext},
    error::{AppError, AppResult},
    repo::transfer,
};

pub const FORMAT: &str = "petmon-transfer";
pub const VERSION: u32 = 1;

#[derive(Serialize)]
pub struct Bundle {
    pub format: &'static str,
    pub version: u32,
    pub manifest: Manifest,
    /// Collections keyed by table name, in a stable order.
    pub data: BTreeMap<&'static str, Vec<Value>>,
}

#[derive(Serialize)]
pub struct Manifest {
    pub source_version: String,
    pub source_schema_version: i64,
    pub checksums: BTreeMap<&'static str, String>,
}

/// Care data for every pet visible to the actor.
#[tracing::instrument(skip(context))]
pub async fn export(context: &ServiceContext, source_version: String) -> AppResult<Bundle> {
    let visibility = context.visibility(None).await?;

    // Day notes without a pet are an instance-wide resource. They only belong
    // to an actor who sees the whole instance; for anyone else they are not
    // part of their data and the pet filter already leaves them out. A full
    // export refuses rather than silently dropping them, because an importer
    // cannot attach them to any pet.
    if visibility == PetVisibility::All && transfer::count_global_day_notes(context).await? != 0 {
        return Err(AppError::BadRequest(
            "move or remove instance-wide day notes before exporting to Pro".into(),
        ));
    }

    let mut data = BTreeMap::new();
    for table in transfer::TABLES {
        data.insert(
            table.name,
            transfer::rows(context, table, &visibility).await?,
        );
    }
    Ok(Bundle {
        format: FORMAT,
        version: VERSION,
        manifest: Manifest {
            source_version,
            source_schema_version: transfer::schema_version(context).await?,
            checksums: checksums(&data)?,
        },
        data,
    })
}

fn checksums(
    data: &BTreeMap<&'static str, Vec<Value>>,
) -> AppResult<BTreeMap<&'static str, String>> {
    data.iter()
        .map(|(name, rows)| {
            let bytes = serde_json::to_vec(rows)
                .map_err(|_| AppError::Internal("could not checksum transfer bundle".into()))?;
            Ok((*name, format!("{:x}", Sha256::digest(bytes))))
        })
        .collect()
}
