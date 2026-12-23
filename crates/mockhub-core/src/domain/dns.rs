use serde::{Deserialize, Serialize};

/// TTL của record không khai TTL.
pub const DEFAULT_TTL: u32 = 60;

/// TTL lớn nhất hợp lệ (RFC 2181: 2^31 - 1).
pub const MAX_TTL: u32 = 2_147_483_647;

/// Fault `delay` chậm nhất được, tính bằng mili giây.
pub const MAX_DELAY_MS: u64 = 60_000;

/// Số record và số fault tối đa một instance giữ.
pub const MAX_RECORDS: usize = 10_000;
pub const MAX_FAULTS: usize = 1_000;

/// Fault áp cho mọi truy vấn khớp, khi không khai tỉ lệ.
pub const DEFAULT_RATE: u8 = 100;

fn default_rate() -> u8 {
    DEFAULT_RATE
}

/// Một DNS record mock đã lưu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DnsRecord {
    pub id: i64,
    /// Chữ thường, không có dấu chấm cuối. Có thể là wildcard (`*.app.test`).
    pub name: String,
    /// Loại record: `A`, `CNAME`, `MX`, ... (chưa ép enum; resolver tự diễn giải).
    pub kind: String,
    /// Cú pháp zone file; riêng TXT là chuỗi thô.
    pub value: String,
    pub ttl: u32,
}

/// Dữ liệu để tạo record mới (chưa có `id`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewDnsRecord {
    pub name: String,
    #[serde(alias = "type")]
    pub kind: String,
    pub value: String,
    #[serde(default)]
    pub ttl: Option<u32>,
}

/// Tình huống lỗi áp cho một tên.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaultAction {
    Servfail,
    Refused,
    Nxdomain,
    /// `FORMERR`: server báo không hiểu câu hỏi.
    Formerr,
    /// `NOTIMP`: server không hỗ trợ loại truy vấn này.
    Notimp,
    /// Không trả lời, client tự timeout.
    Timeout,
    /// Trả lời bình thường sau `delay_ms`.
    Delay,
    /// Qua UDP: gói có cờ TC và không có câu trả lời, để client hỏi lại bằng TCP (TCP, DoH trả đủ).
    Truncate,
    /// Gói trả lời hỏng cú pháp (đúng ID, phần câu hỏi bị cắt), để test bộ parse của client.
    Malformed,
}

impl FaultAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Servfail => "servfail",
            Self::Refused => "refused",
            Self::Nxdomain => "nxdomain",
            Self::Formerr => "formerr",
            Self::Notimp => "notimp",
            Self::Timeout => "timeout",
            Self::Delay => "delay",
            Self::Truncate => "truncate",
            Self::Malformed => "malformed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Servfail,
            Self::Refused,
            Self::Nxdomain,
            Self::Formerr,
            Self::Notimp,
            Self::Timeout,
            Self::Delay,
            Self::Truncate,
            Self::Malformed,
        ]
        .into_iter()
        .find(|a| a.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DnsFault {
    pub id: i64,
    /// Tên hoặc wildcard, cùng dạng với `DnsRecord::name`.
    pub name: String,
    /// `None` = mọi loại record.
    pub kind: Option<String>,
    pub action: FaultAction,
    #[serde(rename = "delayMs")]
    pub delay_ms: u64,
    /// Phần trăm truy vấn khớp bị áp lỗi (1 đến 100); dưới 100 là lỗi chập chờn.
    #[serde(default = "default_rate")]
    pub rate: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewDnsFault {
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
    pub action: FaultAction,
    #[serde(default, rename = "delayMs", alias = "delay_ms")]
    pub delay_ms: u64,
    #[serde(default = "default_rate")]
    pub rate: u8,
}

/// Một truy vấn DNS đã trả lời (hoặc đã bỏ qua).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DnsQuery {
    pub id: i64,
    /// RFC 3339, giờ UTC.
    pub time: String,
    #[serde(flatten)]
    pub entry: NewDnsQuery,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewDnsQuery {
    /// `udp`, `tcp`, `doh`, `doh-json`, `ui`.
    pub proto: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// `NOERROR`, `NXDOMAIN`, ...; `TIMEOUT` khi không trả lời, `MALFORMED` khi gửi gói hỏng, hậu tố ` TC`
    /// khi fault `truncate` bật cờ TC.
    pub rcode: String,
    /// Số record trong câu trả lời.
    pub answers: u32,
    /// `mock`, `upstream`, `fault`, `none`.
    pub source: String,
}
