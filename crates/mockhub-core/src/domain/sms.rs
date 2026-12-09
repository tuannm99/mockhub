use serde::{Deserialize, Serialize};

/// Số ký tự lớn nhất của một tin (Twilio: 1600).
pub const MAX_BODY_CHARS: usize = 1600;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sms {
    pub id: i64,
    pub received_at: String,
    pub to: String,
    pub from: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSms {
    pub to: String,
    pub from: String,
    pub body: String,
}
