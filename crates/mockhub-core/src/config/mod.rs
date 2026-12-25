use serde::Deserialize;

use crate::errors::Result;

/// Biến môi trường trỏ tới file cấu hình (mặc định `config/default.toml`).
pub const CONFIG_PATH_ENV: &str = "MOCKHUB_CONFIG";
pub const DEFAULT_CONFIG_PATH: &str = "config/default.toml";

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub mail: MailConfig,
    pub dns: DnsConfig,
    pub sms: SmsConfig,
    pub api: ApiConfig,
    #[serde(default)]
    pub http_mock: HttpMockConfig,
    #[serde(default)]
    pub auth: AuthConfig,
}

#[derive(Clone, Default, Deserialize)]
pub struct AuthConfig {
    /// Đặt thì REST `/v1`, web UI, IMAP và POP3 đòi token này. Rỗng = không xác thực.
    #[serde(default)]
    pub admin_token: Option<String>,
}

impl AuthConfig {
    pub fn token(&self) -> Option<&str> {
        self.admin_token.as_deref().filter(|t| !t.is_empty())
    }
}

/// Không để token lọt vào log khi in cả `Config`.
impl std::fmt::Debug for AuthConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.token().map_or("unset", |_| "set");
        write!(f, "AuthConfig {{ admin_token: {state} }}")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

/// `sqlite://data/mockhub.db`, `sqlite::memory:` hoặc `postgres://user:pass@host/db`.
#[derive(Clone, Deserialize)]
pub struct DatabaseConfig {
    pub url: String,
}

/// Không để mật khẩu trong url Postgres lọt vào log khi in cả `Config`.
impl std::fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatabaseConfig")
            .field("url", &redact_password(&self.url))
            .finish()
    }
}

/// `scheme://user:pass@host` -> `scheme://user:***@host`; url không có mật khẩu giữ nguyên.
fn redact_password(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let Some((userinfo, host)) = rest.rsplit_once('@') else {
        return url.to_owned();
    };
    match userinfo.split_once(':') {
        Some((user, _)) => format!("{scheme}://{user}:***@{host}"),
        None => url.to_owned(),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MailConfig {
    pub enabled: bool,
    pub smtp_port: u16,
    /// `0` = tắt IMAP.
    pub imap_port: u16,
    /// `0` = tắt POP3.
    #[serde(default = "default_pop3_port")]
    pub pop3_port: u16,
    /// Số thư giữ lại; quá số này thì bỏ thư cũ nhất.
    #[serde(default = "default_mail_capacity")]
    pub capacity: u32,
}

fn default_pop3_port() -> u16 {
    1110
}

fn default_mail_capacity() -> u32 {
    500
}

#[derive(Debug, Clone, Deserialize)]
pub struct DnsConfig {
    pub enabled: bool,
    pub port: u16,
    /// File JSON record/fault nạp khi DB chưa có record nào. `None` hoặc rỗng = không nạp.
    #[serde(default)]
    pub seed_file: Option<String>,
    /// Resolver thật (`ip` hoặc `ip:port`) cho tên mock không sở hữu. `None`/rỗng = `NXDOMAIN`.
    #[serde(default)]
    pub upstream: Option<String>,
}

/// REST cho script/test và DNS-over-HTTPS (JSON). Cổng riêng, không cần client web đã build.
#[derive(Debug, Clone, Deserialize)]
pub struct ApiConfig {
    pub enabled: bool,
    pub port: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SmsConfig {
    pub enabled: bool,
    pub port: u16,
    /// Số tin giữ lại; quá số này thì bỏ tin cũ nhất.
    #[serde(default = "default_sms_capacity")]
    pub capacity: u32,
}

fn default_sms_capacity() -> u32 {
    500
}

/// HTTP mock kiểu WireMock: app gọi vào cổng này và nhận response đã khai báo (stub).
#[derive(Debug, Clone, Deserialize)]
pub struct HttpMockConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_http_mock_port")]
    pub port: u16,
    /// Số request giữ trong nhật ký.
    #[serde(default = "default_http_log_capacity")]
    pub log_capacity: u32,
    /// Thư mục chứa file mà stub trả bằng `bodyFile`. Trống = tắt `bodyFile`.
    #[serde(default)]
    pub files_dir: Option<String>,
    /// File JSON (mảng stub, cùng dạng `POST /v1/stubs`) nạp lúc khởi động khi chưa có stub nào.
    #[serde(default)]
    pub stubs_file: Option<String>,
}

impl Default for HttpMockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: default_http_mock_port(),
            log_capacity: default_http_log_capacity(),
            files_dir: None,
            stubs_file: None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_http_mock_port() -> u16 {
    8082
}

fn default_http_log_capacity() -> u32 {
    500
}

/// Số lớn nhất của các `capacity` (để một cấu hình gõ nhầm không nuốt hết đĩa).
pub const MAX_CAPACITY: u32 = 100_000;

impl Config {
    /// Đọc file TOML, rồi override bằng env `MOCKHUB__<SECTION>__<KEY>`
    /// (vd `MOCKHUB__SERVER__PORT=9000`, `MOCKHUB__DNS__ENABLED=false`).
    pub fn load(path: Option<&str>) -> Result<Self> {
        let path = path
            .map(str::to_owned)
            .or_else(|| std::env::var(CONFIG_PATH_ENV).ok())
            .unwrap_or_else(|| DEFAULT_CONFIG_PATH.to_owned());

        let cfg: Self = config::Config::builder()
            .add_source(config::File::with_name(&path))
            .add_source(config::Environment::with_prefix("MOCKHUB").separator("__"))
            .build()?
            .try_deserialize()?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Mọi vấn đề một lượt, để sửa một lần thay vì chạy-lỗi-sửa nhiều lần.
    pub fn validate(&self) -> Result<()> {
        let mut problems = Vec::new();
        // (tên, cổng) của mọi thứ sẽ bind. IMAP/POP3 bằng 0 là tắt; các cổng khác bằng 0 là sai.
        let mut ports: Vec<(&str, u16)> = vec![("server.port (web)", self.server.port)];
        if self.mail.enabled {
            ports.push(("mail.smtp_port", self.mail.smtp_port));
            for (name, port) in [
                ("mail.imap_port", self.mail.imap_port),
                ("mail.pop3_port", self.mail.pop3_port),
            ] {
                if port != 0 {
                    ports.push((name, port));
                }
            }
        }
        for (name, enabled, port) in [
            ("dns.port", self.dns.enabled, self.dns.port),
            ("sms.port", self.sms.enabled, self.sms.port),
            ("api.port", self.api.enabled, self.api.port),
            (
                "http_mock.port",
                self.http_mock.enabled,
                self.http_mock.port,
            ),
        ] {
            if enabled {
                ports.push((name, port));
            }
        }
        for (i, (name, port)) in ports.iter().enumerate() {
            if *port == 0 {
                problems.push(format!("{name} không được là 0"));
            }
            if let Some((other, _)) = ports[..i].iter().find(|(_, p)| p == port && *port != 0) {
                problems.push(format!("{name} và {other} cùng dùng cổng {port}"));
            }
        }
        for (name, capacity) in [
            ("mail.capacity", self.mail.capacity),
            ("sms.capacity", self.sms.capacity),
            ("http_mock.log_capacity", self.http_mock.log_capacity),
        ] {
            if !(1..=MAX_CAPACITY).contains(&capacity) {
                problems.push(format!(
                    "{name} phải từ 1 đến {MAX_CAPACITY}, nhận {capacity}"
                ));
            }
        }
        if self.server.host.trim().is_empty() {
            problems.push("server.host không được để trống".into());
        }
        if self.database.url.trim().is_empty() {
            problems.push("database.url không được để trống".into());
        }
        if let Some(upstream) = self
            .dns
            .upstream
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
        {
            let ok = upstream.parse::<std::net::SocketAddr>().is_ok()
                || upstream.parse::<std::net::IpAddr>().is_ok();
            if !ok {
                problems.push(format!(
                    "dns.upstream phải là `ip` hoặc `ip:port`, nhận {upstream:?}"
                ));
            }
        }
        if self
            .auth
            .admin_token
            .as_deref()
            .is_some_and(|t| !t.is_empty() && t.trim() != t)
        {
            problems
                .push("auth.admin_token không được bắt đầu hay kết thúc bằng khoảng trắng".into());
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(crate::errors::Error::Invalid(problems))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_database_password_is_not_printed() {
        let db = |url: &str| format!("{:?}", DatabaseConfig { url: url.into() });
        let printed = db("postgres://mock:s3cret@db:5432/mockhub");
        assert!(!printed.contains("s3cret"), "{printed}");
        assert!(
            printed.contains("postgres://mock:***@db:5432/mockhub"),
            "{printed}"
        );
        assert!(db("sqlite://data/mockhub.db").contains("sqlite://data/mockhub.db"));
        assert!(db("postgres://mock@db/m").contains("postgres://mock@db/m"));
    }

    use super::*;

    fn base() -> Config {
        Config {
            server: ServerConfig {
                host: "0.0.0.0".into(),
                port: 8686,
            },
            database: DatabaseConfig {
                url: "sqlite::memory:".into(),
            },
            mail: MailConfig {
                enabled: true,
                smtp_port: 2525,
                imap_port: 1143,
                pop3_port: 1110,
                capacity: 500,
            },
            dns: DnsConfig {
                enabled: true,
                port: 5353,
                seed_file: None,
                upstream: None,
            },
            sms: SmsConfig {
                enabled: true,
                port: 8081,
                capacity: 500,
            },
            api: ApiConfig {
                enabled: true,
                port: 8053,
            },
            http_mock: HttpMockConfig::default(),
            auth: AuthConfig::default(),
        }
    }

    fn problems(cfg: &Config) -> Vec<String> {
        match cfg.validate() {
            Err(crate::errors::Error::Invalid(p)) => p,
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn the_default_shape_is_valid() {
        base().validate().unwrap();
    }

    #[test]
    fn two_services_on_one_port_are_named() {
        let mut cfg = base();
        cfg.sms.port = 8053;
        let p = problems(&cfg);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("sms.port") && p[0].contains("api.port"),
            "{p:?}"
        );
    }

    #[test]
    fn a_disabled_service_frees_its_port_and_imap_zero_means_off() {
        let mut cfg = base();
        cfg.sms.port = 8053;
        cfg.sms.enabled = false;
        cfg.mail.imap_port = 0;
        cfg.mail.pop3_port = 0;
        cfg.validate().unwrap();
    }

    #[test]
    fn zero_ports_and_bad_capacities_are_reported_together() {
        let mut cfg = base();
        cfg.mail.smtp_port = 0;
        cfg.mail.capacity = 0;
        cfg.http_mock.log_capacity = MAX_CAPACITY + 1;
        cfg.dns.upstream = Some("not an address".into());
        cfg.auth.admin_token = Some(" secret".into());
        assert_eq!(problems(&cfg).len(), 5, "{:?}", problems(&cfg));
    }

    #[test]
    fn upstream_takes_an_ip_with_or_without_a_port() {
        let mut cfg = base();
        for ok in ["1.1.1.1", "1.1.1.1:53", "[::1]:53", "::1"] {
            cfg.dns.upstream = Some(ok.into());
            cfg.validate().unwrap_or_else(|e| panic!("{ok}: {e}"));
        }
        cfg.dns.upstream = Some("dns.google".into());
        assert_eq!(problems(&cfg).len(), 1);
    }
}
