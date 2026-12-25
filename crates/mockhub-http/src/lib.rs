//! HTTP mock kiểu WireMock. App gọi vào cổng này; stub (lưu trong storage, sửa qua REST hoặc UI)
//! quyết định response. Mọi request được ghi lại để test kiểm tra app đã gọi gì.
pub mod matcher;
mod seed;
mod server;
pub mod template;
pub mod validate;

pub use seed::{parse_stubs, seed};
pub use server::{router, run};
