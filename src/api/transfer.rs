//! Portable care-data transfer bundle download.
use actix_web::{get, web, HttpResponse};
use petmon_macros::require_scope;

use crate::{
    auth::AppState,
    error::{AppError, AppResult},
    services::transfer_service,
};

#[get("/transfer/oss")]
#[require_scope("api_read")]
pub async fn download_transfer(state: web::Data<AppState>) -> AppResult<HttpResponse> {
    let context = state.request_context(&_scope_req)?;
    let bundle = transfer_service::export(&context, state.application_version.clone()).await?;
    let body = serde_json::to_vec_pretty(&bundle)
        .map_err(|_| AppError::Internal("could not encode transfer bundle".into()))?;
    Ok(HttpResponse::Ok()
        .insert_header(("Cache-Control", "no-store"))
        .insert_header(("Content-Type", "application/json"))
        .insert_header((
            "Content-Disposition",
            "attachment; filename=petmon-transfer.json",
        ))
        .body(body))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(web::scope("/exports").service(download_transfer));
}
