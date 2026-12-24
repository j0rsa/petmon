use crate::auth::AppState;
use crate::error::AppResult;
use crate::services::ckd_service;
use actix_web::{get, web, HttpResponse};
use petmon_macros::require_scope;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct CkdStatusQuery {
    pub pet_id: Uuid,
    pub ts: Option<String>,
}

#[get("/ckd")]
#[require_scope("api_read")]
pub async fn ckd_status(
    state: web::Data<AppState>,
    query: web::Query<CkdStatusQuery>,
) -> AppResult<HttpResponse> {
    let context = state.request_context(&_scope_req)?;
    let status = ckd_service::get_status(&context, query.pet_id, query.ts.as_deref()).await?;
    Ok(HttpResponse::Ok().json(status))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(ckd_status);
}
