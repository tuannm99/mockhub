//! Một thư thật từ đầu đến cuối: gửi qua SMTP (HTML có style, file đính kèm, To/CC/BCC), rồi đọc lại
//! bằng IMAP và POP3 trên cùng kho thư, so với đúng những byte đã gửi.
use std::time::Duration;

use mockhub_mail::{imap, mailbox::Access, mime, pop3, smtp};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const MESSAGE: &str = "From: Portal <no-reply@waf.local>\r
To: bob@acme.io\r
Cc: carol@acme.io\r
Subject: Weekly report\r
MIME-Version: 1.0\r
Content-Type: multipart/mixed; boundary=\"outer\"\r
\r
--outer\r
Content-Type: multipart/alternative; boundary=\"inner\"\r
\r
--inner\r
Content-Type: text/plain; charset=utf-8\r
\r
Plain report\r
--inner\r
Content-Type: text/html; charset=utf-8\r
\r
<p style=\"color:#c00\">Styled report</p>\r
--inner--\r
--outer\r
Content-Type: text/csv; name=\"report.csv\"\r
Content-Disposition: attachment; filename=\"report.csv\"\r
Content-Transfer-Encoding: base64\r
\r
em9uZSxldmVudHMKc2hvcCw0Mgo=\r
--outer--\r
";

struct Line(BufReader<TcpStream>);

impl Line {
    async fn connect(addr: std::net::SocketAddr) -> Self {
        Self(BufReader::new(TcpStream::connect(addr).await.unwrap()))
    }

    async fn read(&mut self) -> String {
        let mut line = String::new();
        let read = tokio::time::timeout(Duration::from_secs(5), self.0.read_line(&mut line));
        assert!(read.await.expect("no answer").unwrap() > 0, "closed");
        line.trim_end_matches(['\r', '\n']).to_owned()
    }

    async fn send(&mut self, text: &str) {
        self.0
            .write_all(format!("{text}\r\n").as_bytes())
            .await
            .unwrap();
    }

    async fn until(&mut self, stop: impl Fn(&str) -> bool) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let line = self.read().await;
            let last = stop(&line);
            lines.push(line);
            if last {
                return lines;
            }
        }
    }
}

async fn listen() -> (TcpListener, std::net::SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

#[tokio::test]
async fn a_mail_sent_over_smtp_reads_back_the_same_over_imap_and_pop3() {
    let storage = mockhub_storage::connect("sqlite::memory:").await.unwrap();
    let (smtp_listener, smtp_addr) = listen().await;
    let (imap_listener, imap_addr) = listen().await;
    let (pop3_listener, pop3_addr) = listen().await;
    tokio::spawn(smtp::serve(smtp_listener, storage.clone(), 10));
    tokio::spawn(imap::serve(
        imap_listener,
        storage.clone(),
        Access::new(None),
    ));
    tokio::spawn(pop3::serve(
        pop3_listener,
        storage.clone(),
        Access::new(None),
    ));

    // 1. SMTP: bob ở To, carol ở Cc, dave chỉ ở phong bì (BCC).
    let mut smtp = Line::connect(smtp_addr).await;
    assert!(smtp.read().await.starts_with("220 "));
    smtp.send("EHLO app.test").await;
    smtp.until(|l| l.starts_with("250 ")).await;
    for (command, want) in [
        ("MAIL FROM:<no-reply@waf.local>", "250"),
        ("RCPT TO:<bob@acme.io>", "250"),
        ("RCPT TO:<carol@acme.io>", "250"),
        ("RCPT TO:<dave@acme.io>", "250"),
        ("DATA", "354"),
    ] {
        smtp.send(command).await;
        let answer = smtp.read().await;
        assert!(answer.starts_with(want), "{command}: {answer}");
    }
    smtp.0.write_all(MESSAGE.as_bytes()).await.unwrap();
    smtp.send(".").await;
    assert!(smtp.read().await.starts_with("250"));
    smtp.send("QUIT").await;

    // 2. Kho thư: người nhận theo đúng vai, HTML có style, file đính kèm tách ra được.
    let mails = storage.list_mails(None, 10).await.unwrap();
    assert_eq!(mails.len(), 1);
    let mail = &mails[0];
    assert_eq!(
        (mail.to.clone(), mail.cc.clone(), mail.bcc.clone()),
        (
            vec!["bob@acme.io".to_owned()],
            vec!["carol@acme.io".to_owned()],
            vec!["dave@acme.io".to_owned()]
        )
    );
    assert_eq!(mail.subject, "Weekly report");
    assert!(mail.text.contains("Plain report"), "{}", mail.text);
    assert!(
        mail.html
            .as_deref()
            .unwrap_or_default()
            .contains("style=\"color:#c00\""),
        "{:?}",
        mail.html
    );
    let attachments = mime::attachments(mail.raw.as_bytes());
    assert_eq!(attachments.len(), 1);
    assert_eq!(
        (
            attachments[0].filename.as_str(),
            attachments[0].content_type.as_str(),
            attachments[0].size
        ),
        ("report.csv", "text/csv", 20)
    );
    let raw = storage.get_mail_raw(mail.id).await.unwrap().unwrap();

    // 3. IMAP, đăng nhập bằng địa chỉ BCC: cấu trúc MIME thật và đúng từng byte.
    let mut imap = Line::connect(imap_addr).await;
    imap.read().await;
    imap.send("a1 LOGIN dave@acme.io pw").await;
    imap.until(|l| l.starts_with("a1 ")).await;
    imap.send("a2 SELECT INBOX").await;
    let select = imap.until(|l| l.starts_with("a2 ")).await.join("\n");
    assert!(select.contains("* 1 EXISTS"), "{select}");
    imap.send("a3 FETCH 1 BODYSTRUCTURE").await;
    let structure = imap.until(|l| l.starts_with("a3 ")).await.join("\n");
    for want in ["\"MIXED\"", "\"ALTERNATIVE\"", "\"HTML\"", "\"report.csv\""] {
        assert!(
            structure
                .to_ascii_uppercase()
                .contains(&want.to_ascii_uppercase()),
            "{want}: {structure}"
        );
    }
    imap.send("a4 FETCH 1 BODY[]").await;
    let lines = imap.until(|l| l.starts_with("a4 ")).await;
    assert_eq!(lines[0], format!("* 1 FETCH (BODY[] {{{}}}", raw.len()));
    let body = lines[1..lines.len() - 2].join("\r\n") + "\r\n";
    assert_eq!(body.as_bytes(), raw);

    // 4. POP3, hộp của carol (CC): cùng một thư, cùng những byte.
    let mut pop3 = Line::connect(pop3_addr).await;
    pop3.read().await;
    pop3.send("USER carol@acme.io").await;
    pop3.read().await;
    pop3.send("PASS pw").await;
    assert_eq!(pop3.read().await, "+OK 1 messages");
    pop3.send("RETR 1").await;
    let lines = pop3.until(|l| l == ".").await;
    assert!(lines[0].starts_with("+OK"), "{}", lines[0]);
    let unstuffed: Vec<&str> = lines[1..lines.len() - 1]
        .iter()
        .map(|l| l.strip_prefix('.').unwrap_or(l))
        .collect();
    assert_eq!((unstuffed.join("\r\n") + "\r\n").as_bytes(), raw);

    // Bob, ở To, cũng có nó; một người không nhận thì không.
    assert_eq!(storage.list_mailbox("bob@acme.io").await.unwrap().len(), 1);
    assert!(
        storage
            .list_mailbox("eve@acme.io")
            .await
            .unwrap()
            .is_empty()
    );
}
