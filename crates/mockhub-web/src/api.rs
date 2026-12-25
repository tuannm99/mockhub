//! Server functions: CODE CHẠY TRÊN SERVER, client gọi như hàm async thường (HTTP/JSON bên dưới).
//! Type request/response dùng chung cho cả hai phía, nên không bao giờ lệch schema. DTO tách khỏi
//! domain để client (wasm) không phụ thuộc `mockhub-core`.
//!
//! Mẫu để nhân bản: thêm `#[get]`/`#[post]` mới ở đây; đọc thì gọi qua `live::use_live` (render
//! được khi SSR, rồi tự làm mới), ghi thì gọi trực tiếp trong event handler.
//! Khi có admin token, mọi route ở đây nằm sau HTTP Basic của `mockhub web`.
use dioxus::prelude::*;
use dioxus_fullstack::{get, post};
use serde::{Deserialize, Serialize};

/// Cổng đang cấu hình; `0` = tắt hoặc không biết (`dx serve`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ports {
    pub smtp: u16,
    pub imap: u16,
    pub pop3: u16,
    pub dns: u16,
    pub api: u16,
    pub sms: u16,
    pub http: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub ports: Ports,
    pub mails: usize,
    pub dns_records: usize,
    pub dns_faults: usize,
    pub sms: usize,
    pub stubs: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DnsRecord {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub value: String,
    pub ttl: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DnsFault {
    pub id: i64,
    pub name: String,
    /// Rỗng = mọi loại.
    pub kind: String,
    pub action: String,
    pub delay_ms: u64,
    /// Phần trăm truy vấn khớp bị áp lỗi.
    pub rate: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DnsQuery {
    pub id: i64,
    pub time: String,
    pub proto: String,
    pub name: String,
    pub kind: String,
    pub rcode: String,
    pub answers: u32,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DnsDashboard {
    pub records: Vec<DnsRecord>,
    pub faults: Vec<DnsFault>,
    /// Mới nhất trước, tối đa 50.
    pub queries: Vec<DnsQuery>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MailRow {
    pub id: i64,
    pub received_at: String,
    pub from: String,
    /// Mọi người nhận (to, cc, bcc).
    pub recipients: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub read: bool,
    /// Số file đính kèm.
    pub attachments: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MailDetail {
    pub id: i64,
    pub received_at: String,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
    pub raw: String,
    pub headers: String,
    /// Link `http(s)` trong thư, không lặp.
    pub links: Vec<String>,
    pub attachments: Vec<AttachmentRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttachmentRow {
    pub index: usize,
    pub filename: String,
    pub content_type: String,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StubRow {
    pub id: i64,
    pub name: String,
    pub priority: i32,
    /// `POST /orders/{id}`: điều kiện khớp, viết gọn.
    pub when: String,
    pub responses: usize,
    pub enabled: bool,
    pub hits: u64,
    pub has_callback: bool,
    /// Toàn bộ stub dạng JSON, để xem và sao chép.
    pub json: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequestRow {
    pub id: i64,
    pub time: String,
    pub method: String,
    pub url: String,
    pub headers: String,
    pub body: String,
    pub stub_id: Option<i64>,
    pub status: u16,
}

/// Stub một response từ form theo ô. Số để dạng chữ để server báo lỗi rõ khi nhập sai.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimpleStub {
    pub name: String,
    /// Trống = mọi method.
    pub method: String,
    /// Trống = mọi đường dẫn; `{id}` khớp một đoạn, `*` ở cuối khớp tiền tố.
    pub path: String,
    pub status: String,
    /// JSON object/mảng thì trả là JSON (mẫu `{{...}}` trong chuỗi vẫn chạy), còn lại là văn bản.
    pub body: String,
    pub delay_ms: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HttpDashboard {
    pub stubs: Vec<StubRow>,
    /// Mới nhất trước, tối đa 100.
    pub requests: Vec<RequestRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmsRow {
    pub id: i64,
    pub received_at: String,
    pub to: String,
    pub from: String,
    pub body: String,
}

#[get("/api/overview")]
pub async fn overview() -> Result<Overview> {
    let storage = crate::server::storage()?;
    Ok(Overview {
        ports: crate::server::ports()?,
        mails: storage.list_mailbox("*").await?.len(),
        dns_records: storage.list_dns_records().await?.len(),
        dns_faults: storage.list_dns_faults().await?.len(),
        sms: storage.list_sms(u32::MAX).await?.len(),
        stubs: storage.list_stubs().await?.len(),
    })
}

#[get("/api/dns")]
pub async fn dns_dashboard() -> Result<DnsDashboard> {
    let storage = crate::server::storage()?;
    Ok(DnsDashboard {
        records: storage
            .list_dns_records()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
        faults: storage
            .list_dns_faults()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
        queries: storage
            .list_dns_queries(50)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    })
}

#[post("/api/dns/records")]
pub async fn add_dns_record(
    name: String,
    kind: String,
    value: String,
    ttl: Option<u32>,
    replace: bool,
) -> Result<()> {
    let new = mockhub_core::domain::dns::NewDnsRecord {
        name,
        kind,
        value,
        ttl,
    };
    let storage = crate::server::storage()?;
    // Cùng bộ kiểm tra với REST: record sai bị từ chối ngay, không đợi tới lúc có câu hỏi DNS.
    let new = mockhub_dns::records::prepare(new, &storage.list_dns_records().await?, replace)?;
    if replace {
        storage
            .delete_dns_records_named(&new.name, Some(&new.kind))
            .await?;
    }
    storage.create_dns_record(new).await?;
    Ok(())
}

#[post("/api/dns/records/delete")]
pub async fn delete_dns_record(id: i64) -> Result<()> {
    crate::server::storage()?.delete_dns_record(id).await?;
    Ok(())
}

#[post("/api/dns/faults")]
pub async fn add_dns_fault(
    name: String,
    kind: String,
    action: String,
    delay_ms: u64,
    rate: u8,
) -> Result<()> {
    use mockhub_core::domain::dns::{FaultAction, NewDnsFault};
    let action = FaultAction::parse(&action)
        .ok_or_else(|| std::io::Error::other("loại lỗi không hợp lệ"))?;
    let new = NewDnsFault {
        name,
        kind: Some(kind),
        action,
        delay_ms,
        rate,
    };
    let storage = crate::server::storage()?;
    let new = mockhub_dns::records::prepare_fault(new, &storage.list_dns_faults().await?)?;
    storage.create_dns_fault(new).await?;
    Ok(())
}

#[post("/api/dns/faults/delete")]
pub async fn delete_dns_fault(id: i64) -> Result<()> {
    crate::server::storage()?.delete_dns_fault(id).await?;
    Ok(())
}

#[post("/api/dns/queries/clear")]
pub async fn clear_dns_queries() -> Result<()> {
    crate::server::storage()?.clear_dns_queries().await?;
    Ok(())
}

/// "Tra thử": đi đúng đường của một câu hỏi DNS thật (fault, record, upstream, log).
#[post("/api/dns/lookup")]
pub async fn dns_lookup(name: String, kind: String) -> Result<String> {
    let qtype = mockhub_dns::records::parse_kind(&kind)?;
    let outcome = crate::server::engine()?.lookup("ui", &name, qtype).await;
    let truncated = matches!(outcome, mockhub_dns::Outcome::Truncated(_));
    let answer = match outcome {
        mockhub_dns::Outcome::Reply(answer) | mockhub_dns::Outcome::Truncated(answer) => answer,
        mockhub_dns::Outcome::Garbled => {
            return Ok("MALFORMED: gói trả lời hỏng cú pháp, client sẽ báo lỗi parse".to_owned());
        }
        mockhub_dns::Outcome::Drop => {
            return Ok("TIMEOUT: không trả lời, client sẽ tự timeout".to_owned());
        }
    };
    let mut lines = vec![format!(
        "{}{} (nguồn: {})",
        mockhub_dns::rcode_name(answer.code),
        if truncated {
            " TC: qua UDP client phải hỏi lại bằng TCP"
        } else {
            ""
        },
        answer.source.as_str()
    )];
    lines.extend(
        answer
            .records
            .iter()
            .map(|r| format!("{} {} {} {}", r.name, r.ttl, r.record_type(), r.data)),
    );
    Ok(lines.join("\n"))
}

/// Hộp thư của riêng web UI trong `MailboxRepo`: giữ trạng thái đã đọc. IMAP/POP3 không đăng nhập
/// được bằng tên rỗng.
#[cfg(feature = "server")]
const UI_MAILBOX: &str = "";

/// Mới nhất trước. `filter` tìm trong người gửi, người nhận, tiêu đề và nội dung.
#[post("/api/mail/list")]
pub async fn list_mails(filter: String) -> Result<Vec<MailRow>> {
    let storage = crate::server::storage()?;
    let read: std::collections::HashSet<i64> = storage
        .mails_flagged(UI_MAILBOX, "\\Seen")
        .await?
        .into_iter()
        .collect();
    let needle = filter.trim().to_lowercase();
    let mails = storage.list_mails(None, u32::MAX).await?;
    Ok(mails
        .into_iter()
        .filter_map(|m| {
            let recipients = [&m.to[..], &m.cc, &m.bcc].concat();
            let matches = needle.is_empty()
                || [&m.from, &recipients.join(" "), &m.subject, &m.text]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&needle));
            matches.then(|| MailRow {
                id: m.id,
                received_at: m.received_at,
                from: m.from,
                recipients,
                subject: m.subject,
                snippet: m
                    .text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(90)
                    .collect(),
                read: read.contains(&m.id),
                attachments: mockhub_mail::mime::attachments(m.raw.as_bytes()).len(),
            })
        })
        .collect())
}

/// Đọc một thư và đánh dấu đã đọc trên UI. `None`: thư đã bị xoá.
#[post("/api/mail/open")]
pub async fn open_mail(id: i64) -> Result<Option<MailDetail>> {
    let storage = crate::server::storage()?;
    let Some(m) = storage.get_mail(id).await? else {
        return Ok(None);
    };
    storage
        .set_mailbox_flag(UI_MAILBOX, id, "\\Seen", true)
        .await?;
    let headers = m
        .raw
        .split("\r\n\r\n")
        .next()
        .unwrap_or_default()
        .to_owned();
    let linked = if m.text.trim().is_empty() {
        m.html.as_deref().unwrap_or_default()
    } else {
        &m.text
    };
    let attachments = mockhub_mail::mime::attachments(m.raw.as_bytes())
        .into_iter()
        .map(|a| AttachmentRow {
            index: a.index,
            filename: a.filename,
            content_type: a.content_type,
            size: a.size,
        })
        .collect();
    Ok(Some(MailDetail {
        attachments,
        links: crate::links::find(linked),
        headers,
        id: m.id,
        received_at: m.received_at,
        from: m.from,
        to: m.to,
        cc: m.cc,
        bcc: m.bcc,
        subject: m.subject,
        text: m.text,
        html: m.html,
        raw: m.raw,
    }))
}

/// `false`: thư đã không còn (xoá ở nơi khác).
#[post("/api/mail/delete")]
pub async fn delete_mail(id: i64) -> Result<bool> {
    Ok(crate::server::storage()?.delete_mail(id).await?)
}

#[get("/api/http")]
pub async fn http_dashboard() -> Result<HttpDashboard> {
    let storage = crate::server::storage()?;
    let stubs = storage
        .list_stubs()
        .await?
        .into_iter()
        .map(|s| {
            let m = &s.spec.request;
            let path = m
                .path
                .as_ref()
                .map_or_else(|| "*".to_owned(), |p| p.value.clone());
            StubRow {
                id: s.id,
                name: s.spec.name.clone(),
                priority: s.spec.priority,
                when: format!("{} {path}", m.method.as_deref().unwrap_or("*")),
                responses: s.spec.responses.len(),
                enabled: s.spec.enabled,
                hits: s.hits,
                has_callback: s.spec.callback.is_some(),
                json: serde_json::to_string_pretty(&s.spec).unwrap_or_default(),
            }
        })
        .collect();
    let requests = storage
        .list_requests(100)
        .await?
        .into_iter()
        .map(|r| RequestRow {
            id: r.id,
            time: r.time,
            method: r.method,
            url: r.url,
            headers: r
                .headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("\n"),
            body: r.body,
            stub_id: r.stub_id,
            status: r.status,
        })
        .collect();
    Ok(HttpDashboard { stubs, requests })
}

#[cfg(feature = "server")]
fn bad(message: impl Into<String>) -> std::io::Error {
    std::io::Error::other(message.into())
}

/// Đọc, kiểm và lưu một stub; cùng bộ kiểm tra với REST.
#[cfg(feature = "server")]
async fn save_stub(value: serde_json::Value) -> Result<()> {
    let spec: mockhub_core::domain::http::NewStub =
        serde_json::from_value(value).map_err(|e| bad(format!("JSON sai: {e}")))?;
    let spec = mockhub_http::validate::validate(spec)?;
    let storage = crate::server::storage()?;
    if storage.list_stubs().await?.len() >= mockhub_http::validate::MAX_STUBS {
        return Err(bad("đã đủ số stub tối đa, xoá bớt trước khi thêm").into());
    }
    storage.create_stub(spec).await?;
    Ok(())
}

/// Dạng viết tắt của stub mà form điền ra; giống hệt thứ người dùng tự gõ được trong ô JSON.
#[cfg(feature = "server")]
fn simple_value(f: &SimpleStub) -> Result<serde_json::Value> {
    use serde_json::{Value, json};
    let status: u16 = match f.status.trim() {
        "" => 200,
        s => s
            .parse()
            .map_err(|_| bad(format!("status {s:?} không phải số")))?,
    };
    let delay: u64 = match f.delay_ms.trim() {
        "" => 0,
        s => s
            .parse()
            .map_err(|_| bad(format!("độ trễ {s:?} không phải số mili giây")))?,
    };
    let mut request = serde_json::Map::new();
    if !f.method.trim().is_empty() {
        request.insert("method".into(), json!(f.method.trim()));
    }
    if !f.path.trim().is_empty() {
        request.insert("path".into(), json!(f.path.trim()));
    }
    let mut response = serde_json::Map::new();
    response.insert("status".into(), json!(status));
    let body = f.body.trim();
    match serde_json::from_str::<Value>(body) {
        Ok(v @ (Value::Object(_) | Value::Array(_))) => {
            response.insert("json".into(), v);
        }
        _ if !body.is_empty() => {
            response.insert("body".into(), json!(f.body));
        }
        _ => {}
    }
    if delay > 0 {
        response.insert("delayMs".into(), json!(delay));
    }
    let mut stub = serde_json::Map::new();
    if !f.name.trim().is_empty() {
        stub.insert("name".into(), json!(f.name.trim()));
    }
    stub.insert("request".into(), Value::Object(request));
    stub.insert("response".into(), Value::Object(response));
    Ok(Value::Object(stub))
}

/// `json`: một stub (dạng đầy đủ hoặc viết tắt). Cùng bộ kiểm tra với REST.
#[post("/api/http/stubs")]
pub async fn add_stub(json: String) -> Result<()> {
    let value = serde_json::from_str(&json).map_err(|e| bad(format!("JSON sai: {e}")))?;
    save_stub(value).await
}

/// Thêm stub từ form theo ô.
#[post("/api/http/stubs/simple")]
pub async fn add_simple_stub(form: SimpleStub) -> Result<()> {
    save_stub(simple_value(&form)?).await
}

/// JSON của stub mà form sẽ tạo, để sửa tiếp trong ô JSON (thêm chuỗi response, callback...).
#[post("/api/http/stubs/simple/json")]
pub async fn simple_stub_json(form: SimpleStub) -> Result<String> {
    Ok(serde_json::to_string_pretty(&simple_value(&form)?).unwrap_or_default())
}

/// Thay stub `id` bằng `json` (đưa bộ đếm về 0). Cùng bộ kiểm tra với thêm mới.
#[post("/api/http/stubs/update")]
pub async fn update_stub(id: i64, json: String) -> Result<()> {
    let spec: mockhub_core::domain::http::NewStub =
        serde_json::from_str(&json).map_err(|e| bad(format!("JSON sai: {e}")))?;
    let spec = mockhub_http::validate::validate(spec)?;
    if crate::server::storage()?
        .update_stub(id, spec)
        .await?
        .is_none()
    {
        return Err(std::io::Error::other("stub không còn nữa").into());
    }
    Ok(())
}

/// Bật hoặc tắt một stub, giữ nguyên vị trí trong chuỗi response.
#[post("/api/http/stubs/enable")]
pub async fn set_stub_enabled(id: i64, enabled: bool) -> Result<()> {
    let storage = crate::server::storage()?;
    let Some(stub) = storage.list_stubs().await?.into_iter().find(|s| s.id == id) else {
        return Err(std::io::Error::other("stub không còn nữa").into());
    };
    let hits = stub.hits;
    let mut spec = stub.spec;
    spec.enabled = enabled;
    storage.update_stub(id, spec).await?;
    // `update_stub` đưa bộ đếm về 0; bật/tắt không nên làm mất vị trí trong chuỗi response.
    for _ in 0..hits {
        storage.hit_stub(id).await?;
    }
    Ok(())
}

#[post("/api/http/stubs/delete")]
pub async fn delete_stub(id: i64) -> Result<()> {
    crate::server::storage()?.delete_stub(id).await?;
    Ok(())
}

#[post("/api/http/stubs/reset-hits")]
pub async fn reset_stub_hits() -> Result<()> {
    crate::server::storage()?.reset_stub_hits().await?;
    Ok(())
}

#[post("/api/http/clear")]
pub async fn clear_http() -> Result<()> {
    let storage = crate::server::storage()?;
    storage.clear_stubs().await?;
    storage.clear_requests().await?;
    Ok(())
}

#[post("/api/http/requests/clear")]
pub async fn clear_http_requests() -> Result<()> {
    crate::server::storage()?.clear_requests().await?;
    Ok(())
}

#[get("/api/sms")]
pub async fn list_sms() -> Result<Vec<SmsRow>> {
    Ok(crate::server::storage()?
        .list_sms(200)
        .await?
        .into_iter()
        .map(|m| SmsRow {
            id: m.id,
            received_at: m.received_at,
            to: m.to,
            from: m.from,
            body: m.body,
        })
        .collect())
}

#[post("/api/sms/delete")]
pub async fn delete_sms(id: i64) -> Result<()> {
    crate::server::storage()?.delete_sms(id).await?;
    Ok(())
}

#[post("/api/sms/clear")]
pub async fn clear_sms() -> Result<()> {
    crate::server::storage()?.clear_sms().await?;
    Ok(())
}

#[post("/api/mail/clear")]
pub async fn clear_mails() -> Result<()> {
    crate::server::storage()?.clear_mails().await?;
    Ok(())
}

#[cfg(feature = "server")]
impl From<mockhub_core::domain::dns::DnsRecord> for DnsRecord {
    fn from(r: mockhub_core::domain::dns::DnsRecord) -> Self {
        Self {
            id: r.id,
            name: r.name,
            kind: r.kind,
            value: r.value,
            ttl: r.ttl,
        }
    }
}

#[cfg(feature = "server")]
impl From<mockhub_core::domain::dns::DnsFault> for DnsFault {
    fn from(f: mockhub_core::domain::dns::DnsFault) -> Self {
        Self {
            id: f.id,
            name: f.name,
            kind: f.kind.unwrap_or_default(),
            action: f.action.as_str().to_owned(),
            delay_ms: f.delay_ms,
            rate: f.rate,
        }
    }
}

#[cfg(feature = "server")]
impl From<mockhub_core::domain::dns::DnsQuery> for DnsQuery {
    fn from(q: mockhub_core::domain::dns::DnsQuery) -> Self {
        let e = q.entry;
        Self {
            id: q.id,
            time: q.time,
            proto: e.proto,
            name: e.name,
            kind: e.kind,
            rcode: e.rcode,
            answers: e.answers,
            source: e.source,
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;

    fn stub(f: SimpleStub) -> mockhub_core::domain::http::NewStub {
        let spec = serde_json::from_value(simple_value(&f).unwrap()).unwrap();
        mockhub_http::validate::validate(spec).unwrap()
    }

    #[test]
    fn the_form_makes_the_same_stub_as_the_json() {
        let s = stub(SimpleStub {
            name: " users ".into(),
            method: "get".into(),
            path: "/users/{id}".into(),
            status: "201".into(),
            body: r#"{"id": "{{request.path.id}}"}"#.into(),
            delay_ms: "50".into(),
        });
        assert_eq!(s.name, "users");
        assert_eq!(s.request.method.as_deref(), Some("GET"));
        let r = &s.responses[0];
        assert_eq!((r.status, r.delay_ms), (201, 50));
        assert_eq!(
            r.json,
            Some(serde_json::json!({"id": "{{request.path.id}}"}))
        );
        assert!(r.body.is_empty());

        let text = stub(SimpleStub {
            body: "pong".into(),
            ..SimpleStub::default()
        });
        assert_eq!(text.request.method, None, "empty means any method");
        assert_eq!(text.request.path, None);
        assert_eq!(text.responses[0].status, 200);
        assert_eq!(text.responses[0].body, "pong");
        assert_eq!(text.responses[0].json, None);

        for bad in [
            SimpleStub {
                status: "abc".into(),
                ..SimpleStub::default()
            },
            SimpleStub {
                delay_ms: "-1".into(),
                ..SimpleStub::default()
            },
        ] {
            assert!(simple_value(&bad).is_err());
        }
    }
}
