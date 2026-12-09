use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use tower::ServiceExt;

use super::*;

async fn setup() -> (Router, Arc<dyn Storage>) {
    let storage = mockhub_storage::connect("sqlite::memory:").await.unwrap();
    (router(storage.clone(), 2), storage)
}

async fn post(
    app: &Router,
    uri: &str,
    content_type: &str,
    body: &str,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", content_type)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 16).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[test]
fn numbers_and_senders_are_checked() {
    for good in ["+84901234567", "+14155550100", "+1234567"] {
        assert!(valid_number(good), "{good}");
    }
    for bad in [
        "",
        "84901234567",
        "+0123456789",
        "+12345",
        "+1234567890123456",
        "+84 901",
        "+84a01234567",
    ] {
        assert!(!valid_number(bad), "{bad}");
    }
    assert!(valid_sender("MyShop") && valid_sender("+14155550100"));
    assert!(!valid_sender("Way too long sender") && !valid_sender("a b"));
}

#[test]
fn a_message_is_validated() {
    let ok = validate(" +84901234567 ", None, "hello").unwrap();
    assert_eq!(
        (ok.to.as_str(), ok.from.as_str()),
        ("+84901234567", "mockhub")
    );
    assert!(validate("+84901234567", Some("Bad Sender!"), "x").is_err());
    assert!(validate("+84901234567", None, "  ").is_err());
    assert!(validate("+84901234567", None, &"x".repeat(MAX_BODY_CHARS + 1)).is_err());
    assert!(validate("+84901234567", None, &"x".repeat(MAX_BODY_CHARS)).is_ok());
    assert!(validate("0901234567", None, "x").is_err());
}

#[tokio::test]
async fn json_send_is_stored_and_the_oldest_beyond_capacity_goes() {
    let (app, storage) = setup().await;
    for n in 1..=3 {
        let body = format!(r#"{{"to":"+8490000000{n}","body":"code {n}"}}"#);
        let (status, got) = post(&app, "/", "application/json", &body).await;
        assert_eq!(status, StatusCode::CREATED, "{got}");
    }
    let list = storage.list_sms(10).await.unwrap();
    assert_eq!(
        list.iter().map(|s| s.body.as_str()).collect::<Vec<_>>(),
        ["code 3", "code 2"]
    );
    for bad in [
        r#"{"to":"nope","body":"x"}"#,
        r#"{"to":"+84900000001"}"#,
        r#"{"to":"+84900000001","body":"x","extra":1}"#,
        "not json",
    ] {
        let (status, got) = post(&app, "/", "application/json", bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} -> {got}");
        assert_eq!(got["error"]["code"], "invalid");
    }
}

#[tokio::test]
async fn the_twilio_form_endpoint_answers_in_twilio_shape() {
    let (app, storage) = setup().await;
    let uri = "/2010-04-01/Accounts/AC123/Messages.json";
    let form = "application/x-www-form-urlencoded";
    let (status, got) = post(
        &app,
        uri,
        form,
        "To=%2B84901234567&From=MyShop&Body=Your+code+is+42",
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{got}");
    assert_eq!(
        (got["status"].as_str(), got["account_sid"].as_str()),
        (Some("queued"), Some("AC123"))
    );
    assert_eq!(
        storage.list_sms(1).await.unwrap()[0].body,
        "Your code is 42"
    );

    let (status, got) = post(&app, uri, form, "To=bad&Body=x").await;
    assert_eq!(
        (status, got["code"].as_u64()),
        (StatusCode::BAD_REQUEST, Some(21211))
    );
    let (status, got) = post(&app, uri, form, "To=%2B84901234567").await;
    assert_eq!(
        (status, got["code"].as_u64()),
        (StatusCode::BAD_REQUEST, Some(21602))
    );
}
