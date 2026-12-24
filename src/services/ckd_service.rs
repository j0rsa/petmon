use crate::domain::ckd::{CkdIntake, CkdStatus, CKD_MAX_INTERVAL_MINUTES, CKD_WARN_AFTER_MINUTES};
use crate::domain::nutrition_record::NutritionCategory;
use crate::embedding::{ResourceAction, ServiceContext};
use crate::error::AppResult;
use crate::record_time::{format_utc, parse_instant};
use crate::repo::{nutrition_records, pets};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Latest drink and meal as of `ts` (default now). Deliberately not limited to
/// the current day, so a late-evening intake still counts after midnight.
#[tracing::instrument(skip(context))]
pub async fn get_status(
    context: &ServiceContext,
    pet_id: Uuid,
    ts: Option<&str>,
) -> AppResult<CkdStatus> {
    context.check(Some(pet_id), ResourceAction::View).await?;
    pets::get_pet(context, pet_id).await?;

    let as_of = match ts {
        Some(value) => parse_instant(value)?,
        None => context.runtime.now(),
    };
    let liquid = latest(
        context,
        pet_id,
        [NutritionCategory::Liquids, NutritionCategory::Water],
        as_of,
    )
    .await?;
    let food = latest(
        context,
        pet_id,
        [NutritionCategory::WetFood, NutritionCategory::DryFood],
        as_of,
    )
    .await?;

    Ok(CkdStatus {
        pet_id,
        as_of: format_utc(as_of),
        warn_after_minutes: CKD_WARN_AFTER_MINUTES,
        max_interval_minutes: CKD_MAX_INTERVAL_MINUTES,
        liquid,
        food,
    })
}

async fn latest(
    context: &ServiceContext,
    pet_id: Uuid,
    categories: [NutritionCategory; 2],
    as_of: DateTime<Utc>,
) -> AppResult<CkdIntake> {
    let last = nutrition_records::latest_intake(context, pet_id, categories, as_of)
        .await?
        .map(|(at, category)| parse_instant(&at).map(|at| (at, category)))
        .transpose()?;
    Ok(CkdIntake::new(last, as_of))
}
