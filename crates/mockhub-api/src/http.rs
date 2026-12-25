//! `/v1/stubs` (stub của HTTP mock), `/v1/http/requests` (nhật ký) và `/v1/sms/messages`.
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get},
};
use mockhub_core::domain::http::{NewStub, RecordedRequest, Stub};
use mockhub_http::parse_stubs;
use mockhub_http::validate::{MAX_STUBS, validate};
use mockhub_storage::Storage;
use serde::Deserialize;

use crate::{ApiError, ApiResult, Db, data};

/// Số dòng tối đa một lần đọc nhật ký hay danh sách tin.
const MAX_LIMIT: u32 = 1000;

pub(crate) fn routes() -> Router<Arc<dyn Storage>> {
    Router::new()
        .route(
            "/v1/stubs",
            get(list).post(add).put(replace_all).delete(clear),
        )
        .route("/v1/stubs/reset-hits", axum::routing::post(reset_hits))
        .route("/v1/stubs/{id}", get(one).delete(remove).put(replace))
        .route("/v1/http/requests", get(requests).delete(clear_requests))
        .route("/v1/sms/messages", get(sms).delete(clear_sms))
        .route("/v1/sms/messages/{id}", delete(remove_sms))
}

async fn list(State(db): Db) -> ApiResult {
    Ok(data(db.list_stubs().await?))
}

async fn one(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    let stub = db
        .list_stubs()
        .await?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ApiError::not_found("No such stub."))?;
    Ok(data(stub))
}

/// Một stub hay một mảng stub. Mảng được kiểm hết trước khi lưu cái nào: sai một thì không lưu gì,
/// lỗi chỉ ra phần tử sai (`[2]: ...`).
enum Batch {
    One(Box<NewStub>),
    Many(Vec<NewStub>),
}

fn batch(parsed: Result<Json<serde_json::Value>, JsonRejection>) -> Result<Batch, ApiError> {
    let value = parsed
        .map(|Json(v)| v)
        .map_err(|e| ApiError::invalid(e.body_text()))?;
    if value.is_array() {
        return parse_stubs(value)
            .map(Batch::Many)
            .map_err(ApiError::invalid);
    }
    let new: NewStub = serde_json::from_value(value).map_err(ApiError::invalid)?;
    validate(new)
        .map(|s| Batch::One(Box::new(s)))
        .map_err(ApiError::invalid)
}

async fn create_all(db: &Arc<dyn Storage>, news: Vec<NewStub>) -> Result<Vec<Stub>, ApiError> {
    let mut made = Vec::with_capacity(news.len());
    for new in news {
        made.push(db.create_stub(new).await?);
    }
    Ok(made)
}

async fn add(State(db): Db, parsed: Result<Json<serde_json::Value>, JsonRejection>) -> ApiResult {
    let batch = batch(parsed)?;
    let adding = match &batch {
        Batch::One(_) => 1,
        Batch::Many(v) => v.len(),
    };
    if db.list_stubs().await?.len() + adding > MAX_STUBS {
        return Err(ApiError::invalid(format!(
            "quá {MAX_STUBS} stub, xoá bớt trước khi thêm"
        )));
    }
    Ok(match batch {
        Batch::One(new) => (StatusCode::CREATED, data(db.create_stub(*new).await?)).into_response(),
        Batch::Many(news) => {
            (StatusCode::CREATED, data(create_all(&db, news).await?)).into_response()
        }
    })
}

/// Thay mọi stub bằng mảng gửi lên (nạp một kịch bản). Mảng sai thì stub cũ giữ nguyên.
async fn replace_all(
    State(db): Db,
    parsed: Result<Json<serde_json::Value>, JsonRejection>,
) -> ApiResult {
    let news = match batch(parsed)? {
        Batch::Many(news) => news,
        Batch::One(_) => {
            return Err(ApiError::invalid(
                "PUT /v1/stubs nhận một mảng stub (thay toàn bộ); thêm một stub dùng POST",
            ));
        }
    };
    db.clear_stubs().await?;
    Ok(data(create_all(&db, news).await?))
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

/// Bộ lọc nhật ký, để test kiểm "app đã gọi đúng chưa" mà không tự lọc.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestFilter {
    limit: Option<u32>,
    /// Chỉ request đã khớp stub này.
    stub_id: Option<i64>,
    /// Chỉ request không khớp stub nào (đã nhận 404).
    #[serde(default)]
    unmatched: bool,
    method: Option<String>,
    /// Đường dẫn đúng bằng (không tính query string).
    path: Option<String>,
}

impl RequestFilter {
    fn any(&self) -> bool {
        self.stub_id.is_some() || self.unmatched || self.method.is_some() || self.path.is_some()
    }

    fn keeps(&self, r: &RecordedRequest) -> bool {
        let path = r.url.split('?').next().unwrap_or_default();
        self.stub_id.is_none_or(|id| r.stub_id == Some(id))
            && (!self.unmatched || r.stub_id.is_none())
            && self
                .method
                .as_deref()
                .is_none_or(|m| m.eq_ignore_ascii_case(&r.method))
            && self.path.as_deref().is_none_or(|p| p == path)
    }
}

/// Nhật ký giữ tối đa `http_mock.log_capacity` dòng, không quá `MAX_CAPACITY`: có lọc thì đọc cả
/// nhật ký rồi lọc.
const WHOLE_LOG: u32 = mockhub_core::config::MAX_CAPACITY;

async fn requests(State(db): Db, Query(f): Query<RequestFilter>) -> ApiResult {
    let n = limit(&Limit { limit: f.limit })?;
    if !f.any() {
        return Ok(data(db.list_requests(n).await?));
    }
    let kept: Vec<RecordedRequest> = db
        .list_requests(WHOLE_LOG)
        .await?
        .into_iter()
        .filter(|r| f.keeps(r))
        .take(n as usize)
        .collect();
    Ok(data(kept))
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
