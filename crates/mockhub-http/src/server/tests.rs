use axum::{body::to_bytes, http::Request};
use mockhub_core::domain::http::NewStub;
use tower::ServiceExt;

use super::*;

async fn setup() -> (Router, Arc<dyn Storage>) {
    let storage = mockhub_storage::connect("sqlite::memory:").await.unwrap();
    (router(storage.clone(), 3), storage)
}

async fn add(storage: &Arc<dyn Storage>, json: serde_json::Value) -> i64 {
    let spec: NewStub = serde_json::from_value(json).unwrap();
    storage
        .create_stub(crate::validate::validate(spec).unwrap())
        .await
        .unwrap()
        .id
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: &str,
) -> (StatusCode, String, axum::http::HeaderMap) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        String::from_utf8_lossy(&bytes).into_owned(),
        headers,
    )
}

#[tokio::test]
async fn a_stub_answers_with_its_status_headers_and_body() {
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({
            "request": {"method": "GET", "path": {"type": "exact", "value": "/ping"}},
            "responses": [{"status": 201, "headers": {"X-Mock": "yes"}, "body": "{\"ok\":true}"}]
        }),
    )
    .await;
    let (status, body, headers) = call(&app, "GET", "/ping", "").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, "{\"ok\":true}");
    assert_eq!(headers["x-mock"], "yes");
    assert_eq!(
        headers["content-type"], "application/json",
        "guessed from the body"
    );
}

#[tokio::test]
async fn responses_are_templated_from_the_request() {
    let (app, storage) = setup().await;
    add(&storage, serde_json::json!({
        "request": {"path": {"type": "template", "value": "/zones/{id}"}},
        "responses": [{"body": "zone {{request.path.id}} q={{request.query.q}} by {{request.json.who}}",
                       "headers": {"X-Echo": "{{request.path.id}}"}}]
    })).await;
    let (_, body, headers) = call(&app, "POST", "/zones/z9?q=a%20b", r#"{"who":"amy"}"#).await;
    assert_eq!(body, "zone z9 q=a b by amy");
    assert_eq!(headers["x-echo"], "z9");
}

#[tokio::test]
async fn a_sequence_walks_then_repeats_its_last_response() {
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({
            "request": {"path": {"type": "exact", "value": "/flaky"}},
            "responses": [{"status": 503}, {"status": 503}, {"status": 200, "body": "up"}]
        }),
    )
    .await;
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(call(&app, "GET", "/flaky", "").await.0.as_u16());
    }
    assert_eq!(seen, [503, 503, 200, 200, 200]);
    storage.reset_stub_hits().await.unwrap();
    assert_eq!(
        call(&app, "GET", "/flaky", "").await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn priority_then_newer_wins_and_unmatched_gets_a_pointed_404() {
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({"name": "catch-all", "responses": [{"body": "any"}]}),
    )
    .await;
    add(
        &storage,
        serde_json::json!({
            "name": "orders", "priority": 5,
            "request": {"method": "POST", "path": {"type": "exact", "value": "/orders"}},
            "responses": [{"body": "orders"}]
        }),
    )
    .await;
    assert_eq!(call(&app, "POST", "/orders", "").await.1, "orders");
    assert_eq!(
        call(&app, "GET", "/orders", "").await.1,
        "any",
        "lower priority still catches the rest"
    );

    storage.clear_stubs().await.unwrap();
    add(&storage, serde_json::json!({
        "name": "orders", "request": {"method": "POST", "path": {"type": "exact", "value": "/orders"}}
    })).await;
    let (status, body, _) = call(&app, "GET", "/orders", "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains("no_stub") && body.contains("orders") && body.contains("method khác"),
        "{body}"
    );
    storage.clear_stubs().await.unwrap();
    assert!(
        call(&app, "GET", "/x", "")
            .await
            .1
            .contains("no stubs are defined")
    );
}

#[tokio::test]
async fn every_request_is_logged_with_its_stub_and_the_log_is_capped() {
    let (app, storage) = setup().await;
    let id = add(
        &storage,
        serde_json::json!({"request": {"path": {"type": "exact", "value": "/a"}}}),
    )
    .await;
    call(&app, "POST", "/a?x=1", "payload").await;
    call(&app, "GET", "/missing", "").await;
    let log = storage.list_requests(10).await.unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(
        (log[0].url.as_str(), log[0].stub_id, log[0].status),
        ("/missing", None, 404)
    );
    assert_eq!(
        (log[1].url.as_str(), log[1].stub_id, log[1].body.as_str()),
        ("/a?x=1", Some(id), "payload")
    );
    for _ in 0..5 {
        call(&app, "GET", "/a", "").await;
    }
    assert_eq!(
        storage.list_requests(10).await.unwrap().len(),
        3,
        "capacity 3"
    );
}

#[tokio::test]
async fn a_delay_waits_before_answering() {
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({"responses": [{"delayMs": 150}]}),
    )
    .await;
    let started = std::time::Instant::now();
    call(&app, "GET", "/", "").await;
    assert!(started.elapsed() >= Duration::from_millis(150));
}

#[tokio::test]
async fn an_oversize_body_is_refused() {
    let (app, _) = setup().await;
    let big = "x".repeat(MAX_BODY_BYTES + 1);
    assert_eq!(
        call(&app, "POST", "/", &big).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn a_callback_is_sent_after_the_response_with_a_rendered_body() {
    use std::sync::Mutex;
    let got: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let sink = {
        let got = got.clone();
        Router::new().fallback(move |req: Request<Body>| {
            let got = got.clone();
            async move {
                let path = req.uri().path().to_owned();
                let body = to_bytes(req.into_body(), 1 << 16).await.unwrap();
                got.lock()
                    .unwrap()
                    .push((path, String::from_utf8_lossy(&body).into_owned()));
                StatusCode::OK
            }
        })
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, sink).await.unwrap() });

    let (app, storage) = setup().await;
    add(&storage, serde_json::json!({
        "request": {"path": {"type": "template", "value": "/scan/{id}"}},
        "responses": [{"status": 202}],
        "callback": {"url": format!("http://{addr}/done"), "delayMs": 20, "body": "scan {{request.path.id}} finished"}
    })).await;
    assert_eq!(
        call(&app, "POST", "/scan/s1", "").await.0,
        StatusCode::ACCEPTED
    );
    for _ in 0..50 {
        if !got.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert_eq!(
        got.lock().unwrap().as_slice(),
        [("/done".to_owned(), "scan s1 finished".to_owned())]
    );
}

#[tokio::test]
async fn disabled_stubs_are_skipped_and_binary_bodies_are_served() {
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({"name": "off", "enabled": false, "responses": [{"body": "no"}]}),
    )
    .await;
    add(&storage, serde_json::json!({
        "priority": -1,
        "request": {"path": {"type": "exact", "value": "/bin"}},
        "responses": [{"bodyBase64": "AAH/", "headers": {"content-type": "application/octet-stream"}}]
    })).await;
    assert_eq!(
        call(&app, "GET", "/x", "").await.0,
        StatusCode::NOT_FOUND,
        "the disabled catch-all stays off"
    );
    let request = Request::builder().uri("/bin").body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let bytes = to_bytes(response.into_body(), 1 << 10).await.unwrap();
    assert_eq!(&bytes[..], [0u8, 1, 255]);
}

#[tokio::test]
async fn updating_a_stub_replaces_it_and_restarts_its_sequence() {
    let (app, storage) = setup().await;
    let id = add(
        &storage,
        serde_json::json!({"responses": [{"status": 500}, {"status": 200}]}),
    )
    .await;
    call(&app, "GET", "/", "").await;
    let spec: NewStub =
        serde_json::from_value(serde_json::json!({"responses": [{"status": 201}]})).unwrap();
    let updated = storage
        .update_stub(id, spec.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((updated.id, updated.hits), (id, 0));
    assert_eq!(call(&app, "GET", "/", "").await.0, StatusCode::CREATED);
    assert!(storage.update_stub(id + 99, spec).await.unwrap().is_none());
}

#[tokio::test]
async fn a_reset_fault_cuts_the_body_short() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (app, storage) = setup().await;
    add(
        &storage,
        serde_json::json!({"responses": [{"body": "0123456789", "fault": "reset"}]}),
    )
    .await;
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let got = reqwest::get(format!("http://{addr}/")).await;
    let outcome = match got {
        Ok(response) => response.bytes().await.map(|b| b.len()),
        Err(e) => Err(e),
    };
    assert!(
        outcome.is_err(),
        "a cut body must surface as an error, got {outcome:?}"
    );
}
