//! Khớp một request với một stub.
use std::collections::BTreeMap;

use mockhub_core::domain::http::{BodyMatch, NewStub, PathKind, PathMatch};
use regex::{Regex, RegexBuilder};

/// Một request đã tách sẵn.
#[derive(Debug, Clone, Default)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    /// Tên viết thường.
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Req {
    pub fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.body).ok()
    }
}

/// Giá trị bắt được từ đường dẫn (`{id}` hoặc nhóm tên của regex; nhóm không tên là `1`, `2`...).
pub type Captures = BTreeMap<String, String>;

/// Vì sao một stub không khớp, theo thứ tự kiểm; thứ tự càng sau thì stub càng "gần".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Miss {
    Method,
    Path,
    Query,
    Headers,
    Body,
}

impl Miss {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Method => "method khác",
            Self::Path => "đường dẫn không khớp",
            Self::Query => "thiếu hoặc sai query",
            Self::Headers => "thiếu hoặc sai header",
            Self::Body => "body không khớp",
        }
    }
}

const REGEX_LIMIT: usize = 200_000;

pub(crate) enum Compiled {
    Exact(String),
    Prefix(String),
    Regex(Regex),
}

/// Template `/users/{id}` thành regex; tên không hợp lệ hay trùng là lỗi.
fn template_regex(t: &str) -> Result<String, String> {
    let mut out = String::from("^");
    let mut seen = Vec::new();
    let mut rest = t;
    while let Some(open) = rest.find('{') {
        out.push_str(&regex::escape(&rest[..open]));
        let close = rest[open..].find('}').ok_or("template: thiếu dấu } đóng")? + open;
        let name = &rest[open + 1..close];
        let ident = name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ident {
            return Err(format!("template: tên {name:?} không hợp lệ (chữ, số, _)"));
        }
        if seen.contains(&name) {
            return Err(format!("template: tên {name} xuất hiện hai lần"));
        }
        seen.push(name);
        out.push_str(&format!("(?P<{name}>[^/]+)"));
        rest = &rest[close + 1..];
    }
    out.push_str(&regex::escape(rest));
    out.push('$');
    Ok(out)
}

pub(crate) fn compile_path(p: &PathMatch) -> Result<Compiled, String> {
    let build = |pattern: &str| {
        RegexBuilder::new(pattern)
            .size_limit(REGEX_LIMIT)
            .build()
            .map_err(|e| format!("request.path regex: {e}"))
    };
    Ok(match p.kind {
        PathKind::Exact => Compiled::Exact(p.value.clone()),
        PathKind::Prefix => Compiled::Prefix(p.value.clone()),
        PathKind::Regex => Compiled::Regex(build(&format!("^(?:{})$", p.value))?),
        PathKind::Template => Compiled::Regex(build(&template_regex(&p.value)?)?),
    })
}

fn path_captures(p: &PathMatch, path: &str) -> Option<Captures> {
    match compile_path(p).ok()? {
        Compiled::Exact(v) => (v == path).then(Captures::new),
        Compiled::Prefix(v) => path.starts_with(&v).then(Captures::new),
        Compiled::Regex(re) => {
            let caps = re.captures(path)?;
            let mut out = Captures::new();
            for (i, name) in re.capture_names().enumerate().skip(1) {
                if let Some(m) = caps.get(i) {
                    out.insert(
                        name.map_or_else(|| i.to_string(), str::to_owned),
                        m.as_str().to_owned(),
                    );
                }
            }
            Some(out)
        }
    }
}

/// `a.b.0.c` trên một giá trị JSON.
pub fn json_at<'a>(value: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    path.split('.').try_fold(value, |v, key| match v {
        serde_json::Value::Array(a) => a.get(key.parse::<usize>().ok()?),
        serde_json::Value::Object(o) => o.get(key),
        _ => None,
    })
}

fn body_ok(m: &BodyMatch, body: &str, json: Option<&serde_json::Value>) -> bool {
    m.contains.as_deref().is_none_or(|c| body.contains(c))
        && m.equals.as_deref().is_none_or(|e| body == e)
        && m.json.iter().all(|check| {
            json.and_then(|j| json_at(j, &check.path))
                .is_some_and(|got| check.equals.as_ref().is_none_or(|want| got == want))
        })
}

/// `Ok` kèm giá trị bắt được từ đường dẫn, hoặc kiểm tra đầu tiên bị trượt.
pub fn explain(stub: &NewStub, req: &Req) -> Result<Captures, Miss> {
    let m = &stub.request;
    if m.method
        .as_deref()
        .is_some_and(|want| !want.eq_ignore_ascii_case(&req.method))
    {
        return Err(Miss::Method);
    }
    let captures = match &m.path {
        Some(p) => path_captures(p, &req.path).ok_or(Miss::Path)?,
        None => Captures::new(),
    };
    if !m
        .query
        .iter()
        .all(|(k, v)| req.query.iter().any(|(rk, rv)| rk == k && rv == v))
    {
        return Err(Miss::Query);
    }
    if !m
        .headers
        .iter()
        .all(|(k, v)| req.headers.get(&k.to_ascii_lowercase()) == Some(v))
    {
        return Err(Miss::Headers);
    }
    if let Some(b) = &m.body
        && !body_ok(b, &req.body, req.json().as_ref())
    {
        return Err(Miss::Body);
    }
    Ok(captures)
}

#[cfg(test)]
mod tests {
    use mockhub_core::domain::http::RequestMatch;

    use super::*;

    fn stub(request: serde_json::Value) -> NewStub {
        NewStub {
            name: String::new(),
            enabled: true,
            priority: 0,
            request: serde_json::from_value::<RequestMatch>(request).unwrap(),
            responses: vec![],
            callback: None,
        }
    }

    fn req(method: &str, path: &str) -> Req {
        Req {
            method: method.into(),
            path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn paths_match_by_kind() {
        let exact = stub(serde_json::json!({"path": {"type": "exact", "value": "/a"}}));
        assert!(explain(&exact, &req("GET", "/a")).is_ok());
        assert_eq!(explain(&exact, &req("GET", "/a/b")), Err(Miss::Path));
        let prefix = stub(serde_json::json!({"path": {"type": "prefix", "value": "/a"}}));
        assert!(explain(&prefix, &req("GET", "/a/b")).is_ok());
        let regex = stub(
            serde_json::json!({"path": {"type": "regex", "value": "/v[0-9]+/(?P<what>\\w+)"}}),
        );
        assert_eq!(
            explain(&regex, &req("GET", "/v2/zones")).unwrap()["what"],
            "zones"
        );
        assert_eq!(
            explain(&regex, &req("GET", "/v2/zones/x")),
            Err(Miss::Path),
            "anchored at both ends"
        );
        let template = stub(
            serde_json::json!({"path": {"type": "template", "value": "/users/{id}/files.json"}}),
        );
        assert_eq!(
            explain(&template, &req("GET", "/users/42/files.json")).unwrap()["id"],
            "42"
        );
        assert_eq!(
            explain(&template, &req("GET", "/users/42/filesxjson")),
            Err(Miss::Path),
            "the dot is literal"
        );
        assert_eq!(
            explain(&template, &req("GET", "/users//files.json")),
            Err(Miss::Path)
        );
    }

    #[test]
    fn method_query_and_headers_must_all_hold() {
        let s = stub(
            serde_json::json!({"method": "POST", "query": {"a": "1"}, "headers": {"X-Key": "k"}}),
        );
        let mut r = req("POST", "/");
        assert_eq!(explain(&s, &r), Err(Miss::Query));
        r.query = vec![("a".into(), "1".into()), ("b".into(), "2".into())];
        assert_eq!(explain(&s, &r), Err(Miss::Headers));
        r.headers.insert("x-key".into(), "k".into());
        assert!(explain(&s, &r).is_ok());
        assert_eq!(explain(&s, &req("GET", "/")), Err(Miss::Method));
    }

    #[test]
    fn bodies_match_by_text_or_json() {
        let s = stub(serde_json::json!({"body": {"contains": "hello", "json": [
            {"path": "user.tags.1", "equals": "b"}, {"path": "user.id"}]}}));
        let mut r = req("POST", "/");
        r.body = r#"{"msg":"hello","user":{"id":7,"tags":["a","b"]}}"#.into();
        assert!(explain(&s, &r).is_ok());
        r.body = r#"{"msg":"hello","user":{"tags":["a","c"]}}"#.into();
        assert_eq!(explain(&s, &r), Err(Miss::Body));
        r.body = "hello but not json".into();
        assert_eq!(explain(&s, &r), Err(Miss::Body));
        let eq = stub(serde_json::json!({"body": {"equals": "x"}}));
        r.body = "x".into();
        assert!(explain(&eq, &r).is_ok());
    }

    #[test]
    fn a_stub_with_no_conditions_matches_everything() {
        assert!(explain(&stub(serde_json::json!({})), &req("DELETE", "/any")).is_ok());
    }

    #[test]
    fn an_oversize_regex_is_refused_at_compile() {
        let p = PathMatch {
            kind: PathKind::Regex,
            value: "(a{1000}){1000}".into(),
        };
        assert!(compile_path(&p).is_err());
    }
}
