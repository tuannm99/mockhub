//! Kiểu domain thuần (không phụ thuộc DB/HTTP). Storage trả/nhận các kiểu này;
//! tầng API/UI tự map sang DTO của mình.
pub mod dns;
pub mod http;
pub mod mail;
pub mod sms;
