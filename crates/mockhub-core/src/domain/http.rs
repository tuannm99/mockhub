//! HTTP mock kiểu WireMock: một **stub** gồm điều kiện khớp request và response (hoặc chuỗi
//! response) trả về. Kiểu thuần: kiểm tra hợp lệ ở `mockhub-http`.
//!
//! Đọc vào nhận cả dạng viết tắt (xem `input`), lưu và trả ra luôn ở dạng đầy đủ.
use std::collections::BTreeMap;

mod input;

use serde::{Deserialize, Serialize};

fn one() -> Vec<StubResponse> {
    vec![StubResponse::default()]
}

fn yes() -> bool {
    true
}

fn ok_status() -> u16 {
    200
}

/// Stub chưa lưu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "input::StubInput")]
pub struct NewStub {
    /// Để nhận ra trong danh sách và nhật ký.
    pub name: String,
    /// Tắt thì stub không được thử khi khớp nhưng vẫn giữ để bật lại.
    pub enabled: bool,
    /// Số lớn hơn được thử trước; bằng nhau thì stub tạo sau thắng.
    pub priority: i32,
    pub request: RequestMatch,
    /// Response thứ `n` cho lần gọi thứ `n`; hết danh sách thì lặp lại cái cuối (để test retry).
    /// Đọc vào nhận `"response": {...}` thay cho danh sách một phần tử.
    pub responses: Vec<StubResponse>,
    /// Gọi ngược một URL sau khi đã trả response (mô phỏng scanner/payment báo kết quả).
    pub callback: Option<Callback>,
}

impl Default for NewStub {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: yes(),
            priority: 0,
            request: RequestMatch::default(),
            responses: one(),
            callback: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stub {
    pub id: i64,
    /// Số lần stub đã khớp (chọn response trong chuỗi).
    pub hits: u64,
    #[serde(flatten)]
    pub spec: NewStub,
}

/// Đọc vào nhận cả chuỗi `"POST /zones/{id}"` (method, đường dẫn hoặc cả hai).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestMatch {
    /// Trống = mọi method.
    #[serde(default)]
    pub method: Option<String>,
    /// Trống = mọi đường dẫn. Đọc vào nhận chuỗi (xem `PathMatch::shorthand`).
    #[serde(default, deserialize_with = "input::opt_path")]
    pub path: Option<PathMatch>,
    /// Mọi cặp này phải có trong query string (so sánh giá trị đúng từng ký tự).
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    /// Mọi header này phải có (tên không phân biệt hoa thường; giá trị đúng từng ký tự).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Đọc vào nhận chuỗi: body chứa chuỗi đó.
    #[serde(default, deserialize_with = "input::opt_body")]
    pub body: Option<BodyMatch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    Exact,
    Prefix,
    Regex,
    /// `/users/{id}`: mỗi `{name}` khớp một đoạn và dùng được trong response.
    Template,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathMatch {
    #[serde(rename = "type")]
    pub kind: PathKind,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BodyMatch {
    /// Body chứa chuỗi này.
    #[serde(default)]
    pub contains: Option<String>,
    /// Body bằng đúng chuỗi này.
    #[serde(default)]
    pub equals: Option<String>,
    /// Body là JSON và mọi điều kiện đều đúng. Đọc vào nhận cả một object: body phải có mọi giá trị
    /// lá của nó ở cùng chỗ (`{"user": {"id": 7}}` = điều kiện `user.id` bằng 7; mảng so theo chỉ số).
    #[serde(default, deserialize_with = "input::json_checks")]
    pub json: Vec<JsonCheck>,
}

/// `path` dạng `a.b.0.c` (số là chỉ số mảng); `equals` trống thì chỉ cần giá trị tồn tại.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JsonCheck {
    pub path: String,
    #[serde(default)]
    pub equals: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StubResponse {
    #[serde(default = "ok_status")]
    pub status: u16,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Hỗ trợ `{{request.path.id}}`, `{{request.query.q}}`, `{{request.header.x-id}}`,
    /// `{{request.method}}`, `{{request.body}}`, `{{request.json.a.b}}`.
    #[serde(default)]
    pub body: String,
    /// Body nhị phân (base64 chuẩn); dùng thay `body`, không dùng cả hai.
    #[serde(default)]
    pub body_base64: Option<String>,
    /// Body là giá trị JSON này (`Content-Type: application/json` nếu stub không đặt); mẫu `{{...}}`
    /// trong các chuỗi bên trong được thay mà JSON vẫn đúng. Dùng thay `body`/`bodyBase64`/`bodyFile`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json: Option<serde_json::Value>,
    /// Body đọc từ file, đường dẫn tương đối trong `http_mock.files_dir`; dùng thay `body`/`bodyBase64`.
    /// Đọc lúc trả, nên sửa file là đổi response mà không sửa stub.
    #[serde(default)]
    pub body_file: Option<String>,
    /// Gửi body từng đoạn, cách nhau một khoảng: response chậm dần (test timeout đọc body, streaming).
    #[serde(default)]
    pub drip: Option<Drip>,
    /// Chờ trước khi trả, mili giây.
    #[serde(default)]
    pub delay_ms: u64,
    /// `timeout`: giữ kết nối đến khi client bỏ cuộc; `reset`: gửi nửa body rồi cắt kết nối.
    #[serde(default)]
    pub fault: Option<HttpFault>,
}

impl Default for StubResponse {
    fn default() -> Self {
        Self {
            status: 200,
            headers: BTreeMap::new(),
            body: String::new(),
            body_base64: None,
            json: None,
            body_file: None,
            drip: None,
            delay_ms: 0,
            fault: None,
        }
    }
}

/// Body gửi `chunk_bytes` byte một lần, cách nhau `interval_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Drip {
    pub chunk_bytes: usize,
    pub interval_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HttpFault {
    Timeout,
    Reset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Callback {
    pub url: String,
    /// Mặc định POST.
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Cùng mẫu `{{...}}` như response.
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub delay_ms: u64,
}

/// Một request đã tới cổng mock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedRequest {
    pub id: i64,
    pub time: String,
    pub method: String,
    /// Đường dẫn kèm query string.
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    /// `None`: không stub nào khớp (đã trả 404).
    pub stub_id: Option<i64>,
    pub status: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewRecordedRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    pub stub_id: Option<i64>,
    pub status: u16,
}
