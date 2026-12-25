//! Storage của mockhub: **trait** (`repo`) + **backend** (`sqlite`, mặc định; `postgres`).
//!
//! Caller chỉ dùng `Arc<dyn Storage>` lấy từ [`connect`]; backend chọn theo scheme của `database.url`.
//!
//! # Thêm backend
//! 1. Thêm feature sqlx tương ứng vào `[workspace.dependencies] sqlx`.
//! 2. Tạo `src/<backend>/mod.rs`: struct bọc pool, `impl` mọi `XxxRepo`, chạy migration riêng trong
//!    `migrations/<backend>/`.
//! 3. Thêm một nhánh vào [`connect`] và một dòng `backend_tests!` trong `contract.rs` để bộ test chung
//!    chạy trên nó. Không code nào ngoài crate này phải đổi.
#[cfg(test)]
mod contract;
pub mod error;
pub mod postgres;
pub mod repo;
pub mod sqlite;

use std::sync::Arc;

pub use error::{Result, StorageError};
pub use repo::{
    DnsFaultRepo, DnsQueryRepo, DnsRecordRepo, HttpStubRepo, MailRepo, MailboxRepo, SmsRepo,
    Storage,
};

/// Mở storage theo scheme của `url` (và chạy migration).
pub async fn connect(url: &str) -> Result<Arc<dyn Storage>> {
    if url.starts_with("sqlite:") {
        let s = sqlite::SqliteStorage::connect(url).await?;
        tracing::info!("storage: sqlite ({url})");
        return Ok(Arc::new(s));
    }
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        let s = postgres::PostgresStorage::connect(url).await?;
        // Không in url: có thể chứa mật khẩu.
        tracing::info!("storage: postgres");
        return Ok(Arc::new(s));
    }
    Err(StorageError::UnsupportedUrl(url.to_owned()))
}
