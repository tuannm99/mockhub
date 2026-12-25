//! Mẫu `{{...}}` trong body response/callback. Không escape giá trị: mock này dựng response thử
//! nghiệm, không phải trang web.
use crate::matcher::{Captures, Req, json_at};

fn lookup(key: &str, req: &Req, captures: &Captures, json: Option<&serde_json::Value>) -> String {
    let key = key.trim();
    match key {
        "request.method" => return req.method.clone(),
        "request.path" => return req.path.clone(),
        "request.body" => return req.body.clone(),
        _ => {}
    }
    if let Some(name) = key.strip_prefix("request.path.") {
        return captures.get(name).cloned().unwrap_or_default();
    }
    if let Some(name) = key.strip_prefix("request.query.") {
        return req.query_value(name).unwrap_or_default().to_owned();
    }
    if let Some(name) = key.strip_prefix("request.header.") {
        return req
            .headers
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default();
    }
    if let Some(path) = key.strip_prefix("request.json.") {
        return match json.and_then(|j| json_at(j, path)) {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
    }
    String::new()
}

/// Khoá lạ cho chuỗi rỗng; `{{` không đóng được giữ nguyên.
pub fn render(template: &str, req: &Req, captures: &Captures) -> String {
    if !template.contains("{{") {
        return template.to_owned();
    }
    let json = req.json();
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        match rest[open + 2..].find("}}") {
            Some(len) => {
                out.push_str(&lookup(
                    &rest[open + 2..open + 2 + len],
                    req,
                    captures,
                    json.as_ref(),
                ));
                rest = &rest[open + 2 + len + 2..];
            }
            None => {
                out.push_str(&rest[open..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Thay mẫu trong mọi chuỗi bên trong `value` (khoá giữ nguyên). Giá trị chèn vào nằm trong chuỗi JSON
/// nên dấu `"` hay xuống dòng từ request không làm hỏng JSON.
pub fn render_json(value: &serde_json::Value, req: &Req, captures: &Captures) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::String(s) => Value::String(render(s, req, captures)),
        Value::Array(a) => Value::Array(a.iter().map(|v| render_json(v, req, captures)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), render_json(v, req, captures)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_from_the_request() {
        let req = Req {
            method: "POST".into(),
            path: "/users/9".into(),
            query: vec![("q".into(), "x y".into())],
            headers: [("x-id".to_owned(), "h1".to_owned())].into(),
            body: r#"{"a":{"b":[1,"two"]},"n":5}"#.into(),
        };
        let caps: Captures = [("id".to_owned(), "9".to_owned())].into();
        let out = render(
            "{{request.method}} {{ request.path.id }} {{request.query.q}} {{request.header.X-Id}} \
             {{request.json.a.b.1}} {{request.json.n}} [{{request.json.nope}}] {{unknown}}",
            &req,
            &caps,
        );
        assert_eq!(out, "POST 9 x y h1 two 5 [] ");
    }

    #[test]
    fn text_without_a_template_and_unclosed_braces_are_kept() {
        let req = Req::default();
        let caps = Captures::new();
        assert_eq!(render("plain {json}", &req, &caps), "plain {json}");
        assert_eq!(render("a {{ b", &req, &caps), "a {{ b");
    }
}
