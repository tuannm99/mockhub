use std::sync::Arc;

use axum::{
    Extension, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use mockhub_core::domain::mail::Mail;
use mockhub_storage::Storage;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{ApiError, ApiResult, Db, data};

#[derive(Clone, Copy)]
struct Capacity(u32);

pub(crate) fn routes(capacity: u32) -> Router<Arc<dyn Storage>> {
    Router::new()
        .route("/v1/mail/messages", get(list).delete(clear))
        .route("/v1/mail/messages/latest", get(latest))
        .route("/v1/mail/messages/{id}", get(one).delete(remove))
        .route("/v1/mail/messages/{id}/attachments", get(attachments))
        .route("/v1/mail/messages/{id}/attachments/{index}", get(download))
        .layer(Extension(Capacity(capacity)))
}

/// Tải file đính kèm cho web UI, cùng handler với REST: `/mail/{id}/attachments/{index}`.
pub fn attachment_router(storage: Arc<dyn Storage>) -> Router {
    Router::new()
        .route("/mail/{id}/attachments/{index}", get(download))
        .with_state(storage)
}

#[derive(Deserialize)]
struct Filter {
    /// Địa chỉ nhận (to, cc hoặc bcc), không phân biệt hoa thường.
    to: Option<String>,
    limit: Option<u32>,
}

fn recipient(filter: &Filter) -> Option<&str> {
    filter
        .to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Mới nhất trước.
async fn list(
    State(db): Db,
    Extension(Capacity(max)): Extension<Capacity>,
    Query(f): Query<Filter>,
) -> ApiResult {
    let limit = f.limit.unwrap_or(max);
    if !(1..=max).contains(&limit) {
        return Err(ApiError::invalid(format!(
            "limit phải từ 1 đến {max}, nhận {limit}"
        )));
    }
    Ok(data(db.list_mails(recipient(&f), limit).await?))
}

/// Thư kèm danh sách file đính kèm (tính từ nguyên văn).
fn with_attachments(mail: &Mail) -> Value {
    let mut value = json!(mail);
    value["attachments"] = json!(mockhub_mail::mime::attachments(mail.raw.as_bytes()));
    value
}

async fn latest(State(db): Db, Query(f): Query<Filter>) -> ApiResult {
    let mail = db.list_mails(recipient(&f), 1).await?.into_iter().next();
    let mail = mail.ok_or_else(|| ApiError::not_found("No message yet."))?;
    Ok(data(with_attachments(&mail)))
}

async fn find(db: &Db, id: i64) -> Result<Mail, ApiError> {
    db.get_mail(id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such message."))
}

async fn one(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    Ok(data(with_attachments(&find(&State(db), id).await?)))
}

async fn remove(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    if !db.delete_mail(id).await? {
        return Err(ApiError::not_found("No such message."));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn attachments(State(db): Db, Path(id): Path<i64>) -> ApiResult {
    let raw = db
        .get_mail_raw(id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such message."))?;
    Ok(data(mockhub_mail::mime::attachments(&raw)))
}

/// Nội dung một file đính kèm. Nội dung là của người gửi: luôn tải về (không hiển thị), không đoán
/// kiểu, và chạy trong sandbox nếu trình duyệt vẫn mở nó.
async fn download(State(db): Db, Path((id, index)): Path<(i64, usize)>) -> ApiResult {
    let raw = db
        .get_mail_raw(id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such message."))?;
    let (info, bytes) = mockhub_mail::mime::attachment(&raw, index)
        .ok_or_else(|| ApiError::not_found("No such attachment."))?;
    Ok((
        [
            (header::CONTENT_TYPE, info.content_type),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", info.filename),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::CONTENT_SECURITY_POLICY, "sandbox".to_owned()),
        ],
        bytes,
    )
        .into_response())
}

async fn clear(State(db): Db) -> ApiResult {
    db.clear_mails().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
