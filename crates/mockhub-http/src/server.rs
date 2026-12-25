use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use mockhub_core::{
    config::HttpMockConfig,
    domain::http::{Callback, Drip, HttpFault, NewRecordedRequest, Stub},
    errors::Result,
};
use mockhub_storage::Storage;
use serde_json::json;

use crate::{
    matcher::{Captures, Miss, Req, explain},
    template::render,
    validate::{MAX_BODY_BYTES, MAX_FILE_BYTES},
};

/// Fault `timeout`: giữ kết nối đủ lâu để client tự bỏ cuộc trước.
const HOLD: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct App {
    storage: Arc<dyn Storage>,
    log_capacity: u32,
    client: reqwest::Client,
    /// Thư mục của `bodyFile`, đã đổi sang đường dẫn tuyệt đối; `None` = tắt.
    files: Option<Arc<PathBuf>>,
}

pub fn router(storage: Arc<dyn Storage>, cfg: &HttpMockConfig) -> Router {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default();
    let files = cfg
        .files_dir
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .and_then(|d| match std::fs::canonicalize(d) {
            Ok(dir) => Some(Arc::new(dir)),
            Err(e) => {
                tracing::warn!("http mock files_dir {d}: {e}; bodyFile is off");
                None
            }
        });
    Router::new().fallback(handle).with_state(App {
        storage,
        log_capacity: cfg.log_capacity,
        client,
        files,
    })
}

pub async fn run(host: &str, cfg: &HttpMockConfig, storage: Arc<dyn Storage>) -> Result<()> {
    if let Some(path) = cfg.stubs_file.as_deref().filter(|p| !p.trim().is_empty()) {
        let loaded = crate::seed(storage.as_ref(), path)
            .await
            .map_err(std::io::Error::other)?;
        tracing::info!("http mock stubs {path}: {loaded} stub");
    }
    let listener = tokio::net::TcpListener::bind(format!("{host}:{}", cfg.port)).await?;
    tracing::info!("http mock listening on http://{host}:{}", cfg.port);
    axum::serve(listener, router(storage, cfg)).await?;
    Ok(())
}

/// Đọc file của `bodyFile` trong `dir`, từ chối thứ đi ra ngoài thư mục (kể cả qua symlink).
async fn read_body_file(dir: Option<&PathBuf>, name: &str) -> std::result::Result<Vec<u8>, String> {
    let dir = dir.ok_or("http_mock.files_dir is not set: bodyFile is off")?;
    crate::validate::body_file(name)?;
    let path = tokio::fs::canonicalize(dir.join(name))
        .await
        .map_err(|e| format!("{name}: {e}"))?;
    if !path.starts_with(dir.as_path()) {
        return Err(format!("{name} is outside files_dir"));
    }
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| format!("{name}: {e}"))?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{name}: not a file, or over {MAX_FILE_BYTES} bytes"
        ));
    }
    tokio::fs::read(&path)
        .await
        .map_err(|e| format!("{name}: {e}"))
}

/// Content-Type đoán theo đuôi file, khi stub không đặt.
fn type_of_file(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("json") => "application/json",
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("xml") => "application/xml",
        Some("csv") => "text/csv",
        Some("txt") => "text/plain; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn error(status: StatusCode, code: &str, message: String) -> Response {
    (
        status,
        axum::Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

async fn handle(State(app): State<App>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                format!("body vượt {MAX_BODY_BYTES} byte"),
            );
        }
    };
    let query = parts
        .uri
        .query()
        .map(|q| form_urlencoded::parse(q.as_bytes()).into_owned().collect())
        .unwrap_or_default();
    let headers: BTreeMap<String, String> = parts
        .headers
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_owned(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let req = Req {
        method: parts.method.as_str().to_owned(),
        path: parts.uri.path().to_owned(),
        query,
        headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    };
    let url = parts
        .uri
        .path_and_query()
        .map_or_else(|| req.path.clone(), |p| p.as_str().to_owned());

    let stubs = match app.storage.list_stubs().await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("http mock storage: {e}");
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage",
                "storage error".into(),
            );
        }
    };
    let found = stubs
        .iter()
        .filter(|s| s.spec.enabled)
        .find_map(|s| explain(&s.spec, &req).ok().map(|c| (s, c)));

    let (response, stub_id, status) = match found {
        Some((stub, captures)) => {
            let n = app
                .storage
                .hit_stub(stub.id)
                .await
                .ok()
                .flatten()
                .unwrap_or(0) as usize;
            let spec = &stub.spec.responses[n.min(stub.spec.responses.len() - 1)];
            if let Some(cb) = &stub.spec.callback {
                spawn_callback(&app.client, cb.clone(), req.clone(), captures.clone());
            }
            (
                build(spec, &req, &captures, app.files.clone()),
                Some(stub.id),
                spec.status,
            )
        }
        None => (no_match(&stubs, &req), None, StatusCode::NOT_FOUND.as_u16()),
    };
    let recorded = NewRecordedRequest {
        method: req.method.clone(),
        url,
        headers: req.headers.clone(),
        body: req.body.clone(),
        stub_id,
        status,
    };
    if let Err(e) = app.storage.record_request(recorded, app.log_capacity).await {
        tracing::warn!("http mock log: {e}");
    }
    response.await
}

/// Response của stub. Là future vì có thể phải chờ (delay, timeout) sau khi đã ghi request.
fn build(
    spec: &mockhub_core::domain::http::StubResponse,
    req: &Req,
    captures: &Captures,
    files: Option<Arc<PathBuf>>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Response> + Send>> {
    use base64::Engine as _;
    let raw: Option<Vec<u8>> = spec.body_base64.as_deref().and_then(|b| {
        base64::engine::general_purpose::STANDARD
            .decode(b.trim())
            .ok()
    });
    let json = spec
        .json
        .as_ref()
        .map(|v| crate::template::render_json(v, req, captures).to_string());
    let is_json = json.is_some();
    let body = json.unwrap_or_else(|| render(&spec.body, req, captures));
    let headers: Vec<(String, String)> = spec
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), render(v, req, captures)))
        .collect();
    let (status, delay, fault, drip) = (spec.status, spec.delay_ms, spec.fault, spec.drip);
    let file = spec.body_file.clone();
    Box::pin(async move {
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        let mut raw = raw;
        if let Some(name) = &file {
            match read_body_file(files.as_deref(), name).await {
                Ok(bytes) => raw = Some(bytes),
                Err(why) => return error(StatusCode::INTERNAL_SERVER_ERROR, "body_file", why),
            }
        }
        if fault == Some(HttpFault::Timeout) {
            tokio::time::sleep(HOLD).await;
            return error(
                StatusCode::GATEWAY_TIMEOUT,
                "timeout",
                "stub fault: timeout".into(),
            );
        }
        if fault == Some(HttpFault::Reset) {
            // Nửa body rồi lỗi: hyper cắt kết nối, client thấy "connection reset" hoặc body hụt.
            let all = raw.clone().unwrap_or_else(|| body.clone().into_bytes());
            let half = all[..all.len() / 2].to_vec();
            let mut response = Response::new(Body::new(CutBody(Some(half))));
            *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from(all.len()));
            return response;
        }
        let bytes = raw.unwrap_or_else(|| body.clone().into_bytes());
        let mut response = Response::new(match drip {
            Some(drip) => Body::new(DripBody::new(bytes, drip)),
            None => Body::from(bytes),
        });
        *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        let mut has_type = false;
        for (name, value) in headers {
            // Giá trị sau khi render có thể không còn hợp lệ (xuống dòng từ body JSON): bỏ header đó.
            if let (Ok(n), Ok(v)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(&value),
            ) {
                has_type |= n == header::CONTENT_TYPE;
                response.headers_mut().append(n, v);
            }
        }
        if !has_type {
            let json = is_json || matches!(body.trim_start().chars().next(), Some('{' | '['));
            let kind = match &file {
                Some(name) => type_of_file(name),
                None if json => "application/json",
                None => "text/plain; charset=utf-8",
            };
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        }
        response
    })
}

/// Body gửi từng đoạn, đoạn đầu ngay, các đoạn sau cách nhau `interval` (fault "chậm dần").
struct DripBody {
    chunks: VecDeque<axum::body::Bytes>,
    interval: Duration,
    wait: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

impl DripBody {
    fn new(bytes: Vec<u8>, drip: Drip) -> Self {
        let all = axum::body::Bytes::from(bytes);
        let size = drip.chunk_bytes.max(1);
        let chunks = (0..all.len())
            .step_by(size)
            .map(|i| all.slice(i..(i + size).min(all.len())))
            .collect();
        Self {
            chunks,
            interval: Duration::from_millis(drip.interval_ms),
            wait: None,
        }
    }
}

impl http_body::Body for DripBody {
    type Data = axum::body::Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        if let Some(wait) = self.wait.as_mut() {
            std::task::ready!(wait.as_mut().poll(cx));
        }
        let Some(chunk) = self.chunks.pop_front() else {
            return std::task::Poll::Ready(None);
        };
        let interval = self.interval;
        self.wait = (!self.chunks.is_empty()).then(|| Box::pin(tokio::time::sleep(interval)));
        std::task::Poll::Ready(Some(Ok(http_body::Frame::data(chunk))))
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.chunks.iter().map(|c| c.len() as u64).sum())
    }
}

/// Body gửi nửa đầu rồi báo lỗi IO, để hyper bỏ kết nối thay vì kết thúc êm.
struct CutBody(Option<Vec<u8>>);

impl http_body::Body for CutBody {
    type Data = axum::body::Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        std::task::Poll::Ready(Some(match self.0.take() {
            Some(bytes) if !bytes.is_empty() => {
                Ok(http_body::Frame::data(axum::body::Bytes::from(bytes)))
            }
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "stub fault: reset",
            )),
        }))
    }
}

/// 404 nói rõ stub gần nhất trượt ở đâu, để người viết stub khỏi đoán.
fn no_match(
    stubs: &[Stub],
    req: &Req,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Response> + Send>> {
    let closest: Option<(&Stub, Miss)> = stubs
        .iter()
        .filter_map(|s| explain(&s.spec, req).err().map(|m| (s, m)))
        .max_by_key(|(_, m)| *m);
    let message = match closest {
        Some((stub, miss)) => format!(
            "no stub matches {} {}; closest is #{} {:?}: {}",
            req.method,
            req.path,
            stub.id,
            stub.spec.name,
            miss.describe()
        ),
        None => format!(
            "no stub matches {} {}; no stubs are defined",
            req.method, req.path
        ),
    };
    let response = error(StatusCode::NOT_FOUND, "no_stub", message);
    Box::pin(async move { response })
}

fn spawn_callback(client: &reqwest::Client, cb: Callback, req: Req, captures: Captures) {
    let client = client.clone();
    tokio::spawn(async move {
        if cb.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(cb.delay_ms)).await;
        }
        let method = cb
            .method
            .as_deref()
            .and_then(|m| reqwest::Method::from_bytes(m.as_bytes()).ok())
            .unwrap_or(reqwest::Method::POST);
        let mut call = client
            .request(method, &cb.url)
            .body(render(&cb.body, &req, &captures));
        for (k, v) in &cb.headers {
            call = call.header(k, render(v, &req, &captures));
        }
        match call.send().await {
            Ok(r) => tracing::info!("http mock callback {} -> {}", cb.url, r.status()),
            Err(e) => tracing::warn!("http mock callback {} failed: {e}", cb.url),
        }
    });
}

#[cfg(test)]
mod tests;
