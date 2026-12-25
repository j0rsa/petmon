use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use uuid::Uuid;

use super::nutrition_record::NutritionCategory;

/// Elapsed time from which an intake is due soon.
pub const CKD_WARN_AFTER_MINUTES: i64 = 3 * 60;
/// Longest acceptable gap between drinks or meals; anything above is overdue.
pub const CKD_MAX_INTERVAL_MINUTES: i64 = 4 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CkdIntakeStatus {
    Ok,
    Soon,
    Overdue,
}

impl CkdIntakeStatus {
    pub fn from_elapsed(elapsed: Duration) -> Self {
        if elapsed > Duration::minutes(CKD_MAX_INTERVAL_MINUTES) {
            Self::Overdue
        } else if elapsed >= Duration::minutes(CKD_WARN_AFTER_MINUTES) {
            Self::Soon
        } else {
            Self::Ok
        }
    }
}

/// Latest intake of one kind. All optional fields are null when nothing was
/// ever recorded, which counts as overdue.
#[derive(Debug, Clone, Serialize)]
pub struct CkdIntake {
    pub last_at: Option<String>,
    pub category: Option<NutritionCategory>,
    pub elapsed_minutes: Option<i64>,
    pub status: CkdIntakeStatus,
}

impl CkdIntake {
    pub fn new(last: Option<(DateTime<Utc>, NutritionCategory)>, as_of: DateTime<Utc>) -> Self {
        match last {
            Some((at, category)) => {
                let elapsed = as_of - at;
                Self {
                    last_at: Some(crate::record_time::format_utc(at)),
                    category: Some(category),
                    elapsed_minutes: Some(elapsed.num_minutes()),
                    status: CkdIntakeStatus::from_elapsed(elapsed),
                }
            }
            None => Self {
                last_at: None,
                category: None,
                elapsed_minutes: None,
                status: CkdIntakeStatus::Overdue,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CkdStatus {
    pub pet_id: Uuid,
    pub as_of: String,
    pub warn_after_minutes: i64,
    pub max_interval_minutes: i64,
    pub liquid: CkdIntake,
    pub food: CkdIntake,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_boundaries() {
        let status = |seconds| CkdIntakeStatus::from_elapsed(Duration::seconds(seconds));
        assert_eq!(status(0), CkdIntakeStatus::Ok);
        assert_eq!(status(3 * 3600 - 1), CkdIntakeStatus::Ok);
        assert_eq!(status(3 * 3600), CkdIntakeStatus::Soon);
        assert_eq!(status(4 * 3600), CkdIntakeStatus::Soon);
        assert_eq!(status(4 * 3600 + 1), CkdIntakeStatus::Overdue);
    }
}
