//! Kiểm tra một stub trước khi lưu: stub sai bị từ chối ngay, không đợi tới lúc app gọi vào.
use mockhub_core::domain::http::{BodyMatch, Callback, NewStub, PathKind, PathMatch, StubResponse};

use crate::matcher::compile_path;

pub const MAX_STUBS: usize = 1000;
pub const MAX_RESPONSES: usize = 50;
pub const MAX_BODY_BYTES: usize = 1 << 20;
pub const MAX_DELAY_MS: u64 = 30_000;
pub const MAX_CALLBACK_DELAY_MS: u64 = 60_000;
/// File của `bodyFile` lớn nhất trả được.
pub const MAX_FILE_BYTES: u64 = 10 << 20;
/// Đoạn lớn nhất của `drip`.
pub const MAX_DRIP_CHUNK: usize = 64 << 10;
/// Tổng thời gian chờ của `drip` theo cỡ body đã biết (body, bodyBase64).
pub const MAX_DRIP_TOTAL_MS: u64 = 120_000;
const MAX_PAIRS: usize = 50;
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
/// Header mà framing của HTTP tự lo; cho đặt tay thì response hỏng.
const FRAMING: [&str; 4] = [
    "content-length",
    "transfer-encoding",
    "connection",
    "upgrade",
];

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("{0}")]
pub struct StubError(pub String);

fn bad<T>(msg: impl Into<String>) -> Result<T, StubError> {
    Err(StubError(msg.into()))
}

fn method(m: &str, field: &str) -> Result<String, StubError> {
    let upper = m.trim().to_ascii_uppercase();
    if METHODS.contains(&upper.as_str()) {
        Ok(upper)
    } else {
        bad(format!(
            "{field}: method {m:?} không hợp lệ (dùng {})",
            METHODS.join(", ")
        ))
    }
}

fn headers(
    map: &std::collections::BTreeMap<String, String>,
    field: &str,
    sending: bool,
) -> Result<std::collections::BTreeMap<String, String>, StubError> {
    if map.len() > MAX_PAIRS {
        return bad(format!("{field}: tối đa {MAX_PAIRS} header"));
    }
    let mut out = std::collections::BTreeMap::new();
    for (name, value) in map {
        let lower = name.trim().to_ascii_lowercase();
        if axum::http::HeaderName::from_bytes(lower.as_bytes()).is_err() {
            return bad(format!("{field}: tên header {name:?} không hợp lệ"));
        }
        // Với response/callback, giá trị còn có thể chứa mẫu `{{...}}`; kiểm sau khi render. Ở đây
        // chỉ chặn xuống dòng, thứ gây header injection.
        let breaks = value.contains(['\r', '\n']);
        let invalid = !value.contains("{{") && axum::http::HeaderValue::from_str(value).is_err();
        if sending && (breaks || invalid) {
            return bad(format!("{field}: giá trị header {name:?} không hợp lệ"));
        }
        if sending && FRAMING.contains(&lower.as_str()) {
            return bad(format!("{field}: header {lower} do server tự đặt"));
        }
        if out.insert(lower.clone(), value.clone()).is_some() {
            return bad(format!("{field}: header {lower} khai hai lần"));
        }
    }
    Ok(out)
}

fn path(p: &PathMatch) -> Result<(), StubError> {
    if p.value.is_empty() || p.value.len() > 2000 {
        return bad("request.path.value phải từ 1 đến 2000 ký tự");
    }
    if p.kind != PathKind::Regex && !p.value.starts_with('/') {
        return bad("request.path.value phải bắt đầu bằng /");
    }
    compile_path(p).map(|_| ()).map_err(StubError)
}

fn body_match(b: &BodyMatch) -> Result<(), StubError> {
    if b.contains.is_none() && b.equals.is_none() && b.json.is_empty() {
        return bad("request.body cần ít nhất một trong contains, equals, json");
    }
    if b.json.len() > MAX_PAIRS || b.json.iter().any(|c| c.path.trim().is_empty()) {
        return bad(format!(
            "request.body.json: 1 đến {MAX_PAIRS} điều kiện, path không được trống"
        ));
    }
    Ok(())
}

fn response(i: usize, r: &StubResponse) -> Result<StubResponse, StubError> {
    let at = format!("responses[{i}]");
    if !(200..=599).contains(&r.status) {
        return bad(format!(
            "{at}.status phải từ 200 đến 599, nhận {}",
            r.status
        ));
    }
    if r.body.len() > MAX_BODY_BYTES {
        return bad(format!("{at}.body quá {MAX_BODY_BYTES} byte"));
    }
    if let Some(encoded) = &r.body_base64 {
        use base64::Engine as _;
        if !r.body.is_empty() {
            return bad(format!("{at}: chỉ dùng một trong body và bodyBase64"));
        }
        match base64::engine::general_purpose::STANDARD.decode(encoded.trim()) {
            Ok(bytes) if bytes.len() <= MAX_BODY_BYTES => {}
            Ok(_) => {
                return bad(format!(
                    "{at}.bodyBase64 quá {MAX_BODY_BYTES} byte sau khi giải mã"
                ));
            }
            Err(e) => return bad(format!("{at}.bodyBase64 không phải base64: {e}")),
        }
    }
    let mut json_len = 0;
    if let Some(value) = &r.json {
        if !r.body.is_empty() || r.body_base64.is_some() || r.body_file.is_some() {
            return bad(format!(
                "{at}: chỉ dùng một trong body, json, bodyBase64 và bodyFile"
            ));
        }
        json_len = value.to_string().len();
        if json_len > MAX_BODY_BYTES {
            return bad(format!("{at}.json quá {MAX_BODY_BYTES} byte"));
        }
    }
    if let Some(file) = &r.body_file {
        if !r.body.is_empty() || r.body_base64.is_some() {
            return bad(format!(
                "{at}: chỉ dùng một trong body, bodyBase64 và bodyFile"
            ));
        }
        body_file(file).map_err(|why| StubError(format!("{at}.bodyFile: {why}")))?;
    }
    if r.delay_ms > MAX_DELAY_MS {
        return bad(format!("{at}.delayMs tối đa {MAX_DELAY_MS}"));
    }
    if let Some(drip) = &r.drip {
        if r.fault.is_some() {
            return bad(format!("{at}: drip không đi cùng fault"));
        }
        if !(1..=MAX_DRIP_CHUNK).contains(&drip.chunk_bytes) {
            return bad(format!(
                "{at}.drip.chunkBytes phải từ 1 đến {MAX_DRIP_CHUNK}"
            ));
        }
        if !(1..=MAX_DELAY_MS).contains(&drip.interval_ms) {
            return bad(format!("{at}.drip.intervalMs phải từ 1 đến {MAX_DELAY_MS}"));
        }
        let known = r
            .body
            .len()
            .max(json_len)
            .max(r.body_base64.as_ref().map_or(0, |b| b.len() * 3 / 4));
        let chunks = known.div_ceil(drip.chunk_bytes) as u64;
        if chunks.saturating_sub(1).saturating_mul(drip.interval_ms) > MAX_DRIP_TOTAL_MS {
            return bad(format!(
                "{at}.drip: gửi hết body mất quá {MAX_DRIP_TOTAL_MS} ms, tăng chunkBytes hoặc giảm intervalMs"
            ));
        }
    }
    Ok(StubResponse {
        headers: headers(&r.headers, &format!("{at}.headers"), true)?,
        ..r.clone()
    })
}

/// Đường dẫn của `bodyFile`: tương đối, không `..`, không ký tự lạ. File có hay không được kiểm lúc
/// trả (sửa file không cần sửa stub), và khi đó còn kiểm nó vẫn nằm trong thư mục (symlink).
pub fn body_file(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 255 {
        return Err("phải từ 1 đến 255 ký tự".into());
    }
    let relative = std::path::Path::new(path);
    let plain = relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if !plain || path.contains('\\') || path.contains('\0') {
        return Err(format!(
            "{path:?} phải là đường dẫn tương đối, không có .. hay /"
        ));
    }
    Ok(())
}

fn callback(c: &Callback) -> Result<Callback, StubError> {
    let url =
        reqwest::Url::parse(c.url.trim()).map_err(|e| StubError(format!("callback.url: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return bad("callback.url phải là http(s) có host");
    }
    if c.body.len() > MAX_BODY_BYTES {
        return bad(format!("callback.body quá {MAX_BODY_BYTES} byte"));
    }
    if c.delay_ms > MAX_CALLBACK_DELAY_MS {
        return bad(format!("callback.delayMs tối đa {MAX_CALLBACK_DELAY_MS}"));
    }
    Ok(Callback {
        url: url.to_string(),
        method: Some(method(
            c.method.as_deref().unwrap_or("POST"),
            "callback.method",
        )?),
        headers: headers(&c.headers, "callback.headers", true)?,
        ..c.clone()
    })
}

/// Trả stub đã chuẩn hoá (method viết hoa, tên header viết thường) hoặc lý do bị từ chối.
pub fn validate(new: NewStub) -> Result<NewStub, StubError> {
    if new.name.len() > 200 {
        return bad("name tối đa 200 ký tự");
    }
    if !(-1000..=1000).contains(&new.priority) {
        return bad("priority phải từ -1000 đến 1000");
    }
    let mut request = new.request.clone();
    request.method = request
        .method
        .as_deref()
        .map(|m| method(m, "request.method"))
        .transpose()?;
    if let Some(p) = &request.path {
        path(p)?;
    }
    if request.query.len() > MAX_PAIRS {
        return bad(format!("request.query: tối đa {MAX_PAIRS} cặp"));
    }
    request.headers = headers(&request.headers, "request.headers", false)?;
    if let Some(b) = &request.body {
        body_match(b)?;
    }
    if new.responses.is_empty() || new.responses.len() > MAX_RESPONSES {
        return bad(format!("responses: từ 1 đến {MAX_RESPONSES} phần tử"));
    }
    let responses = new
        .responses
        .iter()
        .enumerate()
        .map(|(i, r)| response(i, r))
        .collect::<Result<Vec<_>, _>>()?;
    let callback = new.callback.as_ref().map(callback).transpose()?;
    Ok(NewStub {
        request,
        responses,
        callback,
        ..new
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: serde_json::Value) -> Result<NewStub, StubError> {
        validate(serde_json::from_value(json).map_err(|e| StubError(e.to_string()))?)
    }

    #[test]
    fn a_minimal_stub_gets_a_200() {
        let s = parse(serde_json::json!({})).unwrap();
        assert_eq!(s.responses.len(), 1);
        assert_eq!(s.responses[0].status, 200);
    }

    #[test]
    fn methods_and_header_names_are_normalised() {
        let s = parse(serde_json::json!({
            "request": {"method": "post", "headers": {"X-Api-Key": "k"}},
            "responses": [{"headers": {"Content-Type": "text/plain"}}]
        }))
        .unwrap();
        assert_eq!(s.request.method.as_deref(), Some("POST"));
        assert!(s.request.headers.contains_key("x-api-key"));
        assert!(s.responses[0].headers.contains_key("content-type"));
    }

    #[test]
    fn bad_stubs_say_what_is_wrong() {
        let cases = [
            (
                serde_json::json!({"request": {"method": "FETCH"}}),
                "method",
            ),
            (
                serde_json::json!({"request": {"path": {"type": "exact", "value": "x"}}}),
                "bắt đầu bằng /",
            ),
            (
                serde_json::json!({"request": {"path": {"type": "regex", "value": "("}}}),
                "regex",
            ),
            (
                serde_json::json!({"request": {"path": {"type": "template", "value": "/a/{id}/{id}"}}}),
                "id",
            ),
            (serde_json::json!({"request": {"body": {}}}), "request.body"),
            (serde_json::json!({"responses": []}), "responses"),
            (serde_json::json!({"responses": [{"status": 99}]}), "status"),
            (
                serde_json::json!({"responses": [{"status": 600}]}),
                "status",
            ),
            (
                serde_json::json!({"responses": [{"delayMs": 30001}]}),
                "delayMs",
            ),
            (
                serde_json::json!({"responses": [{"headers": {"Content-Length": "1"}}]}),
                "tự đặt",
            ),
            (
                serde_json::json!({"responses": [{"headers": {"a b": "1"}}]}),
                "tên header",
            ),
            (
                serde_json::json!({"responses": [{"headers": {"x": "a\r\nb"}}]}),
                "giá trị header",
            ),
            (serde_json::json!({"priority": 5000}), "priority"),
            (
                serde_json::json!({"callback": {"url": "ftp://x.test"}}),
                "http",
            ),
            (
                serde_json::json!({"callback": {"url": "nope"}}),
                "callback.url",
            ),
            (
                serde_json::json!({"callback": {"url": "http://a.test", "method": "TRACE"}}),
                "method",
            ),
            (
                serde_json::json!({"callback": {"url": "http://a.test", "delayMs": 60001}}),
                "delayMs",
            ),
            (serde_json::json!({"unknown": 1}), "unknown"),
            (
                serde_json::json!({"responses": [{"bodyBase64": "!!!"}]}),
                "base64",
            ),
            (
                serde_json::json!({"responses": [{"body": "x", "bodyBase64": "eA=="}]}),
                "một trong",
            ),
        ];
        for (json, needle) in cases {
            let err = parse(json.clone()).expect_err(&json.to_string());
            assert!(err.0.contains(needle), "{json} -> {err}");
        }
    }

    #[test]
    fn a_body_file_and_a_drip_are_checked() {
        let one = |r: serde_json::Value| parse(serde_json::json!({"responses": [r]}));
        assert!(one(serde_json::json!({"bodyFile": "users/1.json"})).is_ok());
        for bad in ["", "../etc/passwd", "/etc/passwd", "a/../b", "a\\b"] {
            assert!(one(serde_json::json!({"bodyFile": bad})).is_err(), "{bad}");
        }
        assert!(one(serde_json::json!({"bodyFile": "a.json", "body": "x"})).is_err());
        assert!(one(serde_json::json!({"json": {"a": 1}})).is_ok());
        for other in [
            serde_json::json!({"json": 1, "body": "x"}),
            serde_json::json!({"json": 1, "bodyBase64": "eA=="}),
            serde_json::json!({"json": 1, "bodyFile": "a.json"}),
        ] {
            assert!(one(other.clone()).is_err(), "{other}");
        }
        let big = "x".repeat(MAX_BODY_BYTES);
        assert!(one(serde_json::json!({"json": [big]})).is_err());
        assert!(
            one(serde_json::json!({"body": "x", "drip": {"chunkBytes": 1, "intervalMs": 10}}))
                .is_ok()
        );
        assert!(one(serde_json::json!({"drip": {"chunkBytes": 0, "intervalMs": 10}})).is_err());
        assert!(one(serde_json::json!({"drip": {"chunkBytes": 1, "intervalMs": 0}})).is_err());
        assert!(
            one(serde_json::json!({"drip": {"chunkBytes": 1, "intervalMs": 10}, "fault": "reset"}))
                .is_err()
        );
        let long = "x".repeat(10_000);
        assert!(
            one(serde_json::json!({"body": long, "drip": {"chunkBytes": 1, "intervalMs": 30000}}))
                .is_err(),
            "would take hours"
        );
    }
}
