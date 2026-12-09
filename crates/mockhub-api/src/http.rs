//! `/v1/stubs` (stub của HTTP mock), `/v1/http/requests` (nhật ký) và `/v1/sms/messages`.
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get},
};
use mockhub_core::domain::http::NewStub;
use mockhub_http::validate::{MAX_STUBS, validate};
use mockhub_storage::Storage;
use serde::Deserialize;

use crate::{ApiError, ApiResult, Db, data};

/// Số dòng tối đa một lần đọc nhật ký hay danh sách tin.
const MAX_LIMIT: u32 = 1000;

pub(crate) fn routes() -> Router<Arc<dyn Storage>> {
    Router::new()
        .route("/v1/stubs", get(list).post(add).delete(clear))
        .route("/v1/stubs/reset-hits", axum::routing::post(reset_hits))
        .route("/v1/stubs/{id}", delete(remove).put(replace))
        .route("/v1/http/requests", get(requests).delete(clear_requests))
        .route("/v1/sms/messages", get(sms).delete(clear_sms))
        .route("/v1/sms/messages/{id}", delete(remove_sms))
}

async fn list(State(db): Db) -> ApiResult {
    Ok(data(db.list_stubs().await?))
}

async fn add(State(db): Db, parsed: Result<Json<NewStub>, JsonRejection>) -> ApiResult {
    let new = parsed
        .map(|Json(v)| v)
        .map_err(|e| ApiError::invalid(e.body_text()))?;
    let new = validate(new).map_err(ApiError::invalid)?;
    if db.list_stubs().await?.len() >= MAX_STUBS {
        return Err(ApiError::invalid(format!(
            "đã đủ {MAX_STUBS} stub, xoá bớt trước khi thêm"
        )));
    }
    let stub = db.create_stub(new).await?;
    Ok((StatusCode::CREATED, data(stub)).into_response())
}

async fn replace(
    State(db): Db,
    Path(id): Path<i64>,
    parsed: Result<Json<NewStub>, JsonRejection>,
) -> ApiResult {
    let new = parsed
        .map(|Json(v)| v)
        .map_err(|e| ApiError::invalid(e.body_text()))?;
    let new = validate(new).map_err(ApiError::invalid)?;
    let stub = db
        .update_stub(id, new)
        .await?
        .ok_or_else(|| ApiError::not_found("No such stub."))?;
    Ok(data(stub))
}

async fn remove(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    if !db.delete_stub(id).await? {
        return Err(ApiError::not_found("No such stub."));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn clear(State(db): Db) -> ApiResult {
    db.clear_stubs().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Chạy lại một kịch bản: các chuỗi response về response đầu, stub giữ nguyên.
async fn reset_hits(State(db): Db) -> ApiResult {
    db.reset_stub_hits().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
struct Limit {
    limit: Option<u32>,
}

fn limit(l: &Limit) -> Result<u32, ApiError> {
    match l.limit {
        None => Ok(100),
        Some(n) if (1..=MAX_LIMIT).contains(&n) => Ok(n),
        Some(n) => Err(ApiError::invalid(format!(
            "limit phải từ 1 đến {MAX_LIMIT}, nhận {n}"
        ))),
    }
}

async fn requests(State(db): Db, Query(l): Query<Limit>) -> ApiResult {
    Ok(data(db.list_requests(limit(&l)?).await?))
}

async fn clear_requests(State(db): Db) -> ApiResult {
    db.clear_requests().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn sms(State(db): Db, Query(l): Query<Limit>) -> ApiResult {
    Ok(data(db.list_sms(limit(&l)?).await?))
}

async fn remove_sms(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    if !db.delete_sms(id).await? {
        return Err(ApiError::not_found("No such message."));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn clear_sms(State(db): Db) -> ApiResult {
    db.clear_sms().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
