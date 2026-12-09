//! `BODYSTRUCTURE` (RFC 3501 §7.4.2) và các phần đánh số (`BODY[1.2]`, `BODY[2.MIME]`) từ cây MIME
//! của mail-parser, để client dựa vào chúng thấy đủ HTML và file đính kèm.
use mail_parser::{MessageParser, MessagePart};

/// Chuỗi trong dấu nháy kép của IMAP; ký tự điều khiển và ngoài ASCII bỏ đi (client chỉ cần nhận ra).
fn quoted(s: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    format!("\"{clean}\"")
}

fn nstring(s: Option<&str>) -> String {
    s.map_or_else(|| "NIL".to_owned(), quoted)
}

fn params(part: &MessagePart<'_>) -> String {
    let Some(ct) = part.content_type() else {
        return "NIL".to_owned();
    };
    let list: Vec<String> = ct
        .attributes()
        .flat_map(|(k, v)| [quoted(&k.to_ascii_uppercase()), quoted(v)])
        .collect();
    if list.is_empty() {
        "NIL".to_owned()
    } else {
        format!("({})", list.join(" "))
    }
}

fn disposition(part: &MessagePart<'_>) -> String {
    let Some(d) = part.content_disposition() else {
        return "NIL".to_owned();
    };
    let kind = quoted(&d.ctype().to_ascii_uppercase());
    match d.attribute("filename") {
        Some(name) => format!("({kind} (\"FILENAME\" {}))", quoted(name)),
        None => format!("({kind} NIL)"),
    }
}

fn encoding(part: &MessagePart<'_>) -> String {
    quoted(
        &part
            .content_transfer_encoding()
            .unwrap_or("7bit")
            .to_ascii_uppercase(),
    )
}

fn describe(part: &MessagePart<'_>, extended: bool) -> String {
    let (kind, sub) = part.content_type().map_or(("text", "plain"), |c| {
        (c.ctype(), c.subtype().unwrap_or("plain"))
    });
    if part.is_multipart() {
        let children: String = part.children().map(|c| describe(&c, extended)).collect();
        let tail = if extended {
            format!(" {} {} NIL NIL", params(part), disposition(part))
        } else {
            String::new()
        };
        return format!("({children} {}{tail})", quoted(&sub.to_ascii_uppercase()));
    }
    let body = part.raw_body();
    let mut out = format!(
        "({} {} {} {} {} {} {}",
        quoted(&kind.to_ascii_uppercase()),
        quoted(&sub.to_ascii_uppercase()),
        params(part),
        nstring(part.content_id()),
        nstring(part.content_description()),
        encoding(part),
        body.len()
    );
    if kind.eq_ignore_ascii_case("text") {
        out.push_str(&format!(
            " {}",
            body.iter().filter(|b| **b == b'\n').count()
        ));
    }
    if extended {
        out.push_str(&format!(" NIL {} NIL NIL", disposition(part)));
    }
    out.push(')');
    out
}

/// `BODYSTRUCTURE` (`extended`) hoặc `BODY` của thư.
pub fn bodystructure(raw: &[u8], extended: bool) -> Option<String> {
    let message = MessageParser::default().parse(raw)?;
    Some(describe(&message.root_part(), extended))
}

/// Phần `1`, `1.2`, `2.MIME`...: `Some(bytes)` khi section đúng cú pháp số; `None` để người gọi thử
/// các section khác (`HEADER`, `TEXT`...). Phần không tồn tại cho dữ liệu rỗng.
pub fn numbered(section: &str, raw: &[u8]) -> Option<Vec<u8>> {
    let upper = section.to_ascii_uppercase();
    let (path, mime) = match upper.strip_suffix(".MIME") {
        Some(p) => (p, true),
        None => (upper.as_str(), false),
    };
    let numbers: Option<Vec<usize>> = path.split('.').map(|n| n.parse::<usize>().ok()).collect();
    let numbers = numbers.filter(|n| !n.is_empty() && n.iter().all(|i| *i >= 1))?;
    let message = MessageParser::default().parse(raw)?;
    let mut part = message.root_part();
    // Thư không phải multipart thì phần `1` chính là toàn bộ body.
    let mut rest = &numbers[..];
    if !part.is_multipart() {
        if numbers[0] != 1 {
            return Some(Vec::new());
        }
        rest = &numbers[1..];
        if !rest.is_empty() {
            return Some(Vec::new());
        }
    }
    for n in rest {
        match part.children().nth(n - 1) {
            Some(child) => part = child,
            None => return Some(Vec::new()),
        }
    }
    Some(if mime {
        part.raw_headers().to_vec()
    } else {
        part.raw_body().to_vec()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &[u8] = b"To: a@b.test\r\nSubject: s\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
--b\r\nContent-Type: multipart/alternative; boundary=c\r\n\r\n\
--c\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nplain\r\n\
--c\r\nContent-Type: text/html\r\n\r\n<p>html</p>\r\n\
--c--\r\n\
--b\r\nContent-Type: text/csv; name=\"r.csv\"\r\nContent-Disposition: attachment; filename=\"r.csv\"\r\nContent-Transfer-Encoding: base64\r\n\r\nYSxiCjEsMgo=\r\n\
--b--\r\n";

    #[test]
    fn a_nested_message_describes_every_part() {
        let s = bodystructure(MIXED, true).unwrap();
        assert!(s.starts_with("(("), "{s}");
        assert!(
            s.contains("\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\")"),
            "{s}"
        );
        assert!(s.contains("\"TEXT\" \"HTML\""), "{s}");
        assert!(
            s.contains("\"ALTERNATIVE\"") && s.contains("\"MIXED\""),
            "{s}"
        );
        assert!(
            s.contains("(\"ATTACHMENT\" (\"FILENAME\" \"r.csv\"))"),
            "{s}"
        );
        assert!(s.contains("\"BASE64\""), "{s}");
        // Dạng không mở rộng không có phần disposition.
        assert!(!bodystructure(MIXED, false).unwrap().contains("ATTACHMENT"));
    }

    #[test]
    fn a_plain_message_is_one_text_part() {
        let s = bodystructure(b"Subject: x\r\n\r\nhello\r\n", false).unwrap();
        assert!(s.starts_with("(\"TEXT\" \"PLAIN\""), "{s}");
    }

    #[test]
    fn numbered_sections_walk_the_tree() {
        assert_eq!(numbered("1.1", MIXED).unwrap(), b"plain");
        assert_eq!(numbered("1.2", MIXED).unwrap(), b"<p>html</p>");
        assert_eq!(numbered("2", MIXED).unwrap(), b"YSxiCjEsMgo=");
        assert!(
            numbered("2.MIME", MIXED)
                .unwrap()
                .starts_with(b"Content-Type: text/csv")
        );
        assert!(numbered("3", MIXED).unwrap().is_empty());
        assert!(numbered("HEADER", MIXED).is_none());
        assert!(numbered("0", MIXED).is_none());
        let plain = b"Subject: x\r\n\r\nhello";
        assert_eq!(numbered("1", plain).unwrap(), b"hello");
        assert!(numbered("2", plain).unwrap().is_empty());
    }
}
