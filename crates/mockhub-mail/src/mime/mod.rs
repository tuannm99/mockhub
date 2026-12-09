//! Đổi một thư vừa nhận (phong bì + nguyên văn) thành `NewMail`.
use mail_parser::MessageParser;
use mockhub_core::domain::mail::{AttachmentInfo, NewMail};

/// Chia người nhận trong phong bì thành to / cc / bcc theo header. BCC không có trong header, nên là
/// những địa chỉ `RCPT TO` không thấy ở `To` lẫn `Cc`.
pub fn classify(
    recipients: &[String],
    header_to: &[String],
    header_cc: &[String],
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut to, mut cc, mut bcc) = (Vec::new(), Vec::new(), Vec::new());
    let listed =
        |list: &[String], address: &str| list.iter().any(|a| a.eq_ignore_ascii_case(address));
    let mut seen: Vec<String> = Vec::new();
    for address in recipients {
        if listed(&seen, address) {
            continue;
        }
        seen.push(address.clone());
        let bucket = if listed(header_to, address) {
            &mut to
        } else if listed(header_cc, address) {
            &mut cc
        } else {
            &mut bcc
        };
        bucket.push(address.clone());
    }
    (to, cc, bcc)
}

/// Không bao giờ làm mất thư: không parse được thì vẫn giữ nguyên văn, mọi người nhận tính là `to`.
pub fn to_new_mail(from: String, recipients: &[String], raw: Vec<u8>) -> NewMail {
    let Some(message) = MessageParser::default().parse(&raw) else {
        let text = String::from_utf8_lossy(&raw).into_owned();
        return NewMail {
            from,
            to: recipients.to_vec(),
            text,
            raw,
            ..Default::default()
        };
    };
    let addresses = |list: Option<mail_parser::AddressList<'_>>| -> Vec<String> {
        list.map(|l| {
            l.mailboxes()
                .filter_map(|m| m.address().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
    };
    let (to, cc, bcc) = classify(
        recipients,
        &addresses(message.to()),
        &addresses(message.cc()),
    );
    let subject = message.subject().unwrap_or_default().to_owned();
    let text = message
        .body_text(0)
        .map(|t| t.into_owned())
        .unwrap_or_default();
    // `body_html` dựng HTML từ phần text khi thư không có HTML; chỉ giữ HTML thật.
    let html = message
        .html_body()
        .next()
        .filter(|part| part.is_content_type("text", "html"))
        .and_then(|_| message.body_html(0))
        .map(|h| h.into_owned());
    NewMail {
        from,
        to,
        cc,
        bcc,
        subject,
        text,
        html,
        raw,
    }
}

/// Tên file an toàn để đưa vào `Content-Disposition` và hiển thị: không đường dẫn, dấu nháy hay ký tự
/// điều khiển; rỗng thì dùng `fallback`.
pub fn safe_filename(name: &str, fallback: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | ';' | '<' | '>' | '|' | ':' | '*' | '?'))
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        fallback.to_owned()
    } else {
        cleaned.chars().take(200).collect()
    }
}

fn describe(index: usize, part: &mail_parser::MessagePart<'_>) -> AttachmentInfo {
    let content_type = part
        .content_type()
        .map(|c| format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream")))
        .unwrap_or_else(|| "application/octet-stream".to_owned());
    AttachmentInfo {
        index,
        filename: safe_filename(
            part.attachment_name().unwrap_or_default(),
            &format!("attachment-{index}"),
        ),
        content_type,
        size: part.decoded_len(),
    }
}

/// File đính kèm của một thư (nguyên văn), theo thứ tự trong thư.
pub fn attachments(raw: &[u8]) -> Vec<AttachmentInfo> {
    let Some(message) = MessageParser::default().parse(raw) else {
        return Vec::new();
    };
    message
        .attachments()
        .enumerate()
        .map(|(i, part)| describe(i, &part))
        .collect()
}

/// Một file đính kèm và nội dung đã giải mã; `None` khi không có file thứ `index`.
pub fn attachment(raw: &[u8], index: usize) -> Option<(AttachmentInfo, Vec<u8>)> {
    let message = MessageParser::default().parse(raw)?;
    let part = message.attachments().nth(index)?;
    Some((describe(index, &part), part.decoded().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn bcc_is_what_the_headers_do_not_name() {
        let (to, cc, bcc) = classify(
            &owned(&["A@mock.test", "b@mock.test", "c@mock.test", "a@mock.test"]),
            &owned(&["a@mock.test"]),
            &owned(&["B@mock.test"]),
        );
        assert_eq!(
            (to, cc, bcc),
            (
                owned(&["A@mock.test"]),
                owned(&["b@mock.test"]),
                owned(&["c@mock.test"])
            )
        );
    }

    #[test]
    fn encoded_headers_and_bodies_are_decoded() {
        let raw = b"From: App <app@mock.test>\r\nTo: Bob <bob@mock.test>\r\n\
Subject: =?utf-8?B?TOG7nWkgbeG7nWk=?=\r\nContent-Type: text/plain; charset=utf-8\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\r\nhttp://portal.test/accept-invite?token=3Dabc=\r\ndef\r\n"
            .to_vec();
        let mail = to_new_mail("app@mock.test".into(), &owned(&["bob@mock.test"]), raw);
        assert_eq!(mail.subject, "Lời mời");
        assert_eq!(
            mail.text.trim(),
            "http://portal.test/accept-invite?token=abcdef"
        );
        assert_eq!(mail.to, owned(&["bob@mock.test"]));
        assert_eq!(mail.html, None, "a text mail has no HTML of its own");
    }

    #[test]
    fn a_multipart_mail_keeps_both_bodies() {
        let raw = b"To: bob@mock.test\r\nSubject: hi\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
--b\r\nContent-Type: text/plain\r\n\r\nplain\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>rich</p>\r\n--b--\r\n"
            .to_vec();
        let mail = to_new_mail("app@mock.test".into(), &owned(&["bob@mock.test"]), raw);
        assert_eq!(mail.text.trim(), "plain");
        assert_eq!(mail.html.as_deref().map(str::trim), Some("<p>rich</p>"));
    }

    const WITH_FILES: &[u8] = b"To: bob@mock.test\r\nSubject: files\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
--b\r\nContent-Type: text/plain\r\n\r\nsee attached\r\n\
--b\r\nContent-Type: text/csv; name=\"report.csv\"\r\nContent-Disposition: attachment; filename=\"../../etc/report.csv\"\r\nContent-Transfer-Encoding: base64\r\n\r\nYSxiCjEsMgo=\r\n\
--b\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment\r\n\r\nrawbytes\r\n\
--b--\r\n";

    #[test]
    fn attachments_are_listed_and_decoded() {
        let list = attachments(WITH_FILES);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(
            list[0].filename, "report.csv",
            "a path is cut to its last part"
        );
        assert_eq!(list[0].content_type, "text/csv");
        assert_eq!(list[0].size, 8);
        assert_eq!(list[1].filename, "attachment-1");
        let (info, bytes) = attachment(WITH_FILES, 0).unwrap();
        assert_eq!((info.index, bytes), (0, b"a,b\n1,2\n".to_vec()));
        assert!(attachment(WITH_FILES, 2).is_none());
        assert!(attachments(b"Subject: none\r\n\r\nhi").is_empty());
        assert!(attachments(b"").is_empty());
    }

    #[test]
    fn a_file_name_cannot_carry_a_path_or_a_header_break() {
        assert_eq!(safe_filename("a/b\\c.txt", "x"), "c.txt");
        assert_eq!(safe_filename("na\"me\r\n.txt", "x"), "name.txt");
        assert_eq!(safe_filename("..", "fallback"), "fallback");
        assert_eq!(safe_filename("", "fallback"), "fallback");
        assert_eq!(safe_filename(&"a".repeat(500), "x").len(), 200);
    }

    #[test]
    fn something_that_is_not_a_mail_is_still_kept() {
        let mail = to_new_mail("a@mock.test".into(), &owned(&["b@mock.test"]), Vec::new());
        assert_eq!(mail.to, owned(&["b@mock.test"]));
    }
}
