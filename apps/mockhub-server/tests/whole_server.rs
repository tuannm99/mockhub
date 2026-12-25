//! Cả hub như người dùng chạy nó: binary `mockhub` thật, một file config, cổng trống do hệ điều hành
//! cấp. Đi qua SMTP, DNS (UDP), HTTP mock, SMS và REST, mỗi service một vòng.
use std::{
    net::{SocketAddr, TcpListener, UdpSocket},
    process::{Child, Command, Stdio},
    str::FromStr,
    time::{Duration, Instant},
};

use hickory_proto::{
    op::{Message, MessageType, OpCode, Query},
    rr::{Name, RecordType},
};
use serde_json::{Value, json};

/// Một cổng TCP và UDP còn trống (đóng ngay; server mở lại sau đó).
fn free_port() -> u16 {
    loop {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        if UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

struct Hub {
    child: Child,
    dir: std::path::PathBuf,
}

impl Drop for Hub {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Ports {
    smtp: u16,
    dns: u16,
    sms: u16,
    http: u16,
    api: u16,
}

fn start() -> (Hub, Ports) {
    let ports = Ports {
        smtp: free_port(),
        dns: free_port(),
        sms: free_port(),
        http: free_port(),
        api: free_port(),
    };
    let dir = std::env::temp_dir().join(format!("mockhub-whole-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Config mặc định của repo, cổng và DB ghi đè bằng env như người dùng vẫn làm.
    let config = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/default.toml");
    let child = Command::new(env!("CARGO_BIN_EXE_mockhub"))
        .args(["-c", config, "all"])
        .env("MOCKHUB__SERVER__HOST", "127.0.0.1")
        .env("MOCKHUB__SERVER__PORT", free_port().to_string())
        .env("MOCKHUB__DATABASE__URL", "sqlite::memory:")
        .env("MOCKHUB__MAIL__SMTP_PORT", ports.smtp.to_string())
        .env("MOCKHUB__MAIL__IMAP_PORT", "0")
        .env("MOCKHUB__MAIL__POP3_PORT", "0")
        .env("MOCKHUB__DNS__PORT", ports.dns.to_string())
        .env("MOCKHUB__SMS__PORT", ports.sms.to_string())
        .env("MOCKHUB__HTTP_MOCK__PORT", ports.http.to_string())
        .env(
            "MOCKHUB__HTTP_MOCK__STUBS_FILE",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../config/stubs.example.json"
            ),
        )
        .env("MOCKHUB__API__PORT", ports.api.to_string())
        .env_remove("MOCKHUB__AUTH__ADMIN_TOKEN")
        // Không có client web đã build: `all` bỏ qua web và chạy phần còn lại.
        .env("DIOXUS_PUBLIC_PATH", dir.join("no-client"))
        .current_dir(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("mockhub binary");
    (Hub { child, dir }, ports)
}

async fn wait_ready(api: u16) -> reqwest::Client {
    let client = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Ok(r) = client
            .get(format!("http://127.0.0.1:{api}/health"))
            .send()
            .await
            && r.status().is_success()
        {
            return client;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the hub did not start");
}

async fn smtp_send(port: u16, to: &str, subject: &str) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    for command in [
        "HELO app.test".to_owned(),
        "MAIL FROM:<app@app.test>".to_owned(),
        format!("RCPT TO:<{to}>"),
        "DATA".to_owned(),
        format!("From: app@app.test\r\nTo: {to}\r\nSubject: {subject}\r\n\r\nhello\r\n."),
        "QUIT".to_owned(),
    ] {
        stream
            .write_all(format!("{command}\r\n").as_bytes())
            .await
            .unwrap();
        line.clear();
        stream.read_line(&mut line).await.unwrap();
        assert!(!line.starts_with('5'), "{command:?}: {line}");
    }
}

fn dns_query(port: u16, name: &str) -> Message {
    let mut query = Message::new(42, MessageType::Query, OpCode::Query);
    query.add_query(Query::query(Name::from_str(name).unwrap(), RecordType::A));
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket
        .send_to(
            &query.to_vec().unwrap(),
            SocketAddr::from(([127, 0, 0, 1], port)),
        )
        .unwrap();
    let mut buf = [0u8; 1024];
    let (len, _) = socket.recv_from(&mut buf).unwrap();
    Message::from_vec(&buf[..len]).unwrap()
}

#[tokio::test]
async fn every_service_answers_through_the_real_binary() {
    let (_hub, ports) = start();
    let client = wait_ready(ports.api).await;
    let api = |path: &str| format!("http://127.0.0.1:{}{path}", ports.api);

    // Mail: SMTP vào, REST ra.
    smtp_send(ports.smtp, "bob@acme.io", "Welcome").await;
    let latest: Value = client
        .get(api("/v1/mail/messages/latest?to=bob@acme.io"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(latest["data"]["subject"], "Welcome", "{latest}");

    // DNS: record qua REST, câu hỏi qua UDP.
    let added = client
        .post(api("/v1/dns/records"))
        .json(&json!({"name": "app.whole.test", "kind": "A", "value": "127.0.0.42"}))
        .send()
        .await
        .unwrap();
    assert!(
        added.status().is_success(),
        "{}",
        added.text().await.unwrap()
    );
    let port = ports.dns;
    let answer = tokio::task::spawn_blocking(move || dns_query(port, "app.whole.test."))
        .await
        .unwrap();
    assert_eq!(answer.answers[0].data.to_string(), "127.0.0.42");

    // HTTP mock: stub nạp từ file lúc khởi động, rồi một stub viết tắt qua REST.
    let user: Value = client
        .get(format!("http://127.0.0.1:{}/users/42", ports.http))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(user["id"], "42", "from config/stubs.example.json");
    let created = client
        .post(api("/v1/stubs"))
        .json(&json!({"request": "GET /hello", "response": {"status": 202, "body": "hi"}}))
        .send()
        .await
        .unwrap();
    assert!(
        created.status().is_success(),
        "{}",
        created.text().await.unwrap()
    );
    let hello = client
        .get(format!("http://127.0.0.1:{}/hello", ports.http))
        .send()
        .await
        .unwrap();
    assert_eq!(hello.status().as_u16(), 202);
    assert_eq!(hello.text().await.unwrap(), "hi");

    // SMS: gửi vào cổng SMS, đọc qua REST.
    let sent = client
        .post(format!("http://127.0.0.1:{}/messages", ports.sms))
        .json(&json!({"to": "+84901234567", "body": "Your code is 123456"}))
        .send()
        .await
        .unwrap();
    assert!(sent.status().is_success());
    let sms: Value = client
        .get(api("/v1/sms/messages"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(sms.to_string().contains("Your code is 123456"), "{sms}");
}

/// `MOCKHUB_LOG_FORMAT=json`: mỗi dòng log là một đối tượng JSON có level và message.
#[test]
fn logs_can_be_json_lines() {
    let child = Command::new(env!("CARGO_BIN_EXE_mockhub"))
        .args([
            "-c",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/default.toml"),
            "dns",
        ])
        .env("MOCKHUB_LOG_FORMAT", "json")
        .env("MOCKHUB__SERVER__HOST", "127.0.0.1")
        .env("MOCKHUB__DATABASE__URL", "sqlite::memory:")
        .env("MOCKHUB__DNS__PORT", free_port().to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("mockhub binary");
    std::thread::sleep(Duration::from_millis(1500));
    let mut child = child;
    let _ = child.kill();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text
        .lines()
        .next()
        .unwrap_or_else(|| panic!("no log: {text}"));
    let line: Value = serde_json::from_str(first).unwrap_or_else(|e| panic!("{e}: {first}"));
    assert_eq!(line["level"], "INFO", "{line}");
    assert!(line["fields"]["message"].is_string(), "{line}");
}
