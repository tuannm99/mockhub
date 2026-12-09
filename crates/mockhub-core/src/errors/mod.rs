#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("config: {0}")]
    Config(#[from] config::ConfigError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Cấu hình đọc được nhưng vô nghĩa (cổng trùng, giá trị ngoài khoảng...).
    #[error("config không hợp lệ:\n  - {}", .0.join("\n  - "))]
    Invalid(Vec<String>),
}

pub type Result<T> = std::result::Result<T, Error>;
