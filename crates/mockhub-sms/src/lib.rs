//! SMS mock: nhận tin app gửi và giữ lại để đọc (UI, REST `/v1/sms/messages`). Hai cách gửi:
//! - JSON đơn giản: `POST /` (hoặc `/messages`) với `{"to", "body", "from"?}`.
//! - Tương thích Twilio: `POST /2010-04-01/Accounts/{sid}/Messages.json` (form `To`, `From`, `Body`),
//!   để SDK Twilio trỏ `base_url` vào đây mà không đổi code.
use std::sync::Arc;

use axum::{
    Form, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use mockhub_core::{
    config::SmsConfig,
    domain::sms::{MAX_BODY_CHARS, NewSms, Sms},
    errors::Result,
};
use mockhub_storage::Storage;
use serde::Deserialize;
use serde_json::json;

const DEFAULT_FROM: &str = "mockhub";

/// E.164: `+` rồi 7 đến 15 chữ số, không bắt đầu bằng 0.
pub fn valid_number(n: &str) -> bool {
    n.strip_prefix('+').is_some_and(|d| {
        (7..=15).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0')
    })
}

/// Người gửi: số E.164 hoặc tên chữ-số tối đa 11 ký tự (alphanumeric sender id).
fn valid_sender(f: &str) -> bool {
    valid_number(f) || ((1..=11).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Trả tin đã chuẩn hoá hoặc lý do từ chối.
pub fn validate(to: &str, from: Option<&str>, body: &str) -> std::result::Result<NewSms, String> {
    let to = to.trim();
    if !valid_number(to) {
        return Err(format!("to phải là số E.164 như +84901234567, nhận {to:?}"));
    }
    let from = from
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .unwrap_or(DEFAULT_FROM);
    if !valid_sender(from) {
        return Err(format!(
            "from phải là số E.164 hoặc tên 1-11 chữ và số, nhận {from:?}"
        ));
    }
    if body.trim().is_empty() {
        return Err("body không được để trống".into());
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(format!("body tối đa {MAX_BODY_CHARS} ký tự"));
    }
    Ok(NewSms {
        to: to.to_owned(),
        from: from.to_owned(),
        body: body.to_owned(),
    })
}

#[derive(Clone)]
struct App {
    storage: Arc<dyn Storage>,
    capacity: u32,
}

pub fn router(storage: Arc<dyn Storage>, capacity: u32) -> Router {
    Router::new()
        .route("/", post(send_json))
        .route("/messages", post(send_json))
        .route(
            "/2010-04-01/Accounts/{sid}/Messages.json",
            post(send_twilio),
        )
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .with_state(App { storage, capacity })
}

pub async fn run(host: &str, cfg: &SmsConfig, storage: Arc<dyn Storage>) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(format!("{host}:{}", cfg.port)).await?;
    tracing::info!("sms listening on http://{host}:{}", cfg.port);
    axum::serve(listener, router(storage, cfg.capacity)).await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonSend {
    to: String,
    body: String,
    #[serde(default)]
    from: Option<String>,
}

async fn store(app: &App, new: NewSms) -> std::result::Result<Sms, Box<Response>> {
    app.storage.save_sms(new, app.capacity).await.map_err(|e| {
        tracing::error!("sms storage: {e}");
        Box::new(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": {"code": "storage", "message": "storage error"}})),
            )
                .into_response(),
        )
    })
}

async fn send_json(
    State(app): State<App>,
    body: std::result::Result<Json<JsonSend>, JsonRejection>,
) -> Response {
    let send = match body {
        Ok(Json(send)) => send,
        Err(rejection) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": {"code": "invalid", "message": rejection.body_text()}})),
            )
                .into_response();
        }
    };
    let new = match validate(&send.to, send.from.as_deref(), &send.body) {
        Ok(n) => n,
        Err(message) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": {"code": "invalid", "message": message}})),
            )
                .into_response();
        }
    };
    match store(&app, new).await {
        Ok(sms) => (StatusCode::CREATED, Json(json!({"data": sms}))).into_response(),
        Err(response) => *response,
    }
}

#[derive(Deserialize)]
struct TwilioSend {
    #[serde(rename = "To", default)]
    to: String,
    #[serde(rename = "From", default)]
    from: Option<String>,
    #[serde(rename = "Body", default)]
    body: String,
}

/// Lỗi theo dạng Twilio (`code`, `message`, `status`) để SDK đọc được.
fn twilio_error(status: StatusCode, code: u32, message: String) -> Response {
    (
        status,
        Json(json!({"code": code, "message": message, "status": status.as_u16()})),
    )
        .into_response()
}

async fn send_twilio(
    State(app): State<App>,
    Path(sid): Path<String>,
    Form(send): Form<TwilioSend>,
) -> Response {
    // 21211: số nhận không hợp lệ; 21602: thiếu Body (mã của Twilio).
    if !valid_number(send.to.trim()) {
        return twilio_error(
            StatusCode::BAD_REQUEST,
            21211,
            format!("The 'To' number {} is not a valid phone number.", send.to),
        );
    }
    if send.body.trim().is_empty() {
        return twilio_error(
            StatusCode::BAD_REQUEST,
            21602,
            "Message body is required.".into(),
        );
    }
    let new = match validate(&send.to, send.from.as_deref(), &send.body) {
        Ok(n) => n,
        Err(message) => return twilio_error(StatusCode::BAD_REQUEST, 21603, message),
    };
    match store(&app, new).await {
        Ok(sms) => (
            StatusCode::CREATED,
            Json(json!({
                "sid": format!("SM{:032x}", sms.id),
                "account_sid": sid,
                "to": sms.to,
                "from": sms.from,
                "body": sms.body,
                "status": "queued",
                "date_created": sms.received_at,
            })),
        )
            .into_response(),
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests;
