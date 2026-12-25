//! Dạng viết tắt khi đọc stub vào. Mọi dạng ở đây đổi ngay thành dạng đầy đủ, nên phần còn lại
//! (kiểm tra, khớp, lưu, UI) chỉ thấy một dạng.
//!
//! | Viết tắt | Bằng |
//! |---|---|
//! | `"request": "POST /zones/{id}"` | `method` + `path` |
//! | `"path": "/a"`, `"/a/{id}"`, `"/static/*"` | `exact`, `template`, `prefix` (`/static/`) |
//! | `"response": {...}` | `"responses": [{...}]` |
//! | `"body": "abc"` (trong `request`) | `{"contains": "abc"}` |
//! | `"json": {"user": {"id": 7}}` (trong `request.body`) | `[{"path": "user.id", "equals": 7}]` |
use std::fmt;

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, de::value::MapAccessDeserializer};

use super::{
    BodyMatch, Callback, JsonCheck, NewStub, PathKind, PathMatch, RequestMatch, StubResponse,
};

/// Dạng đọc vào của `NewStub`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StubInput {
    #[serde(default)]
    name: String,
    #[serde(default = "super::yes")]
    enabled: bool,
    #[serde(default)]
    priority: i32,
    #[serde(default, deserialize_with = "request")]
    request: RequestMatch,
    #[serde(default)]
    response: Option<StubResponse>,
    #[serde(default)]
    responses: Option<Vec<StubResponse>>,
    #[serde(default)]
    callback: Option<Callback>,
}

impl TryFrom<StubInput> for NewStub {
    type Error = String;

    fn try_from(i: StubInput) -> Result<Self, String> {
        let responses = match (i.response, i.responses) {
            (Some(_), Some(_)) => {
                return Err("dùng response (một) hoặc responses (chuỗi), không dùng cả hai".into());
            }
            (Some(one), None) => vec![one],
            (None, Some(many)) => many,
            (None, None) => super::one(),
        };
        Ok(NewStub {
            name: i.name,
            enabled: i.enabled,
            priority: i.priority,
            request: i.request,
            responses,
            callback: i.callback,
        })
    }
}

impl PathMatch {
    /// `{` có trong đường dẫn: `template`; kết thúc bằng `*`: `prefix` (bỏ `*`); còn lại: `exact`.
    /// Regex phải viết dạng đầy đủ.
    pub fn shorthand(value: &str) -> Self {
        let value = value.trim();
        if value.contains('{') {
            return Self {
                kind: PathKind::Template,
                value: value.to_owned(),
            };
        }
        match value.strip_suffix('*') {
            Some(prefix) => Self {
                kind: PathKind::Prefix,
                value: prefix.to_owned(),
            },
            None => Self {
                kind: PathKind::Exact,
                value: value.to_owned(),
            },
        }
    }
}

impl RequestMatch {
    /// `"GET"`, `"/a"` hoặc `"GET /a"`.
    pub fn shorthand(line: &str) -> Result<Self, String> {
        let mut words = line.split_whitespace();
        let (first, second) = (words.next(), words.next());
        if words.next().is_some() {
            return Err(format!(
                "request {line:?}: viết \"METHOD /đường-dẫn\", đường dẫn không có khoảng trắng"
            ));
        }
        let (method, path) = match (first, second) {
            (None, _) => (None, None),
            (Some(p), None) if p.starts_with('/') => (None, Some(p)),
            (Some(m), None) => (Some(m), None),
            (Some(m), Some(p)) => (Some(m), Some(p)),
        };
        if path.is_some_and(|p| !p.starts_with('/')) {
            return Err(format!("request {line:?}: đường dẫn phải bắt đầu bằng /"));
        }
        Ok(Self {
            method: method.map(str::to_owned),
            path: path.map(PathMatch::shorthand),
            ..Self::default()
        })
    }
}

/// Chuỗi đổi bằng `from_str`, object đọc như kiểu đầy đủ.
struct StringOr<T>(T);

trait FromShorthand: Sized {
    const EXPECTING: &'static str;
    fn from_shorthand(s: &str) -> Result<Self, String>;
}

impl FromShorthand for PathMatch {
    const EXPECTING: &'static str = "đường dẫn (chuỗi) hoặc {\"type\", \"value\"}";
    fn from_shorthand(s: &str) -> Result<Self, String> {
        Ok(PathMatch::shorthand(s))
    }
}

impl FromShorthand for RequestMatch {
    const EXPECTING: &'static str = "\"METHOD /đường-dẫn\" hoặc object request";
    fn from_shorthand(s: &str) -> Result<Self, String> {
        RequestMatch::shorthand(s)
    }
}

impl FromShorthand for BodyMatch {
    const EXPECTING: &'static str = "chuỗi (body chứa chuỗi đó) hoặc {contains, equals, json}";
    fn from_shorthand(s: &str) -> Result<Self, String> {
        Ok(BodyMatch {
            contains: Some(s.to_owned()),
            equals: None,
            json: Vec::new(),
        })
    }
}

impl<'de, T: FromShorthand + Deserialize<'de>> Deserialize<'de> for StringOr<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: FromShorthand + Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = StringOr<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(T::EXPECTING)
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
                T::from_shorthand(s).map(StringOr).map_err(E::custom)
            }
            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(StringOr)
            }
        }
        d.deserialize_any(V(std::marker::PhantomData))
    }
}

fn request<'de, D: Deserializer<'de>>(d: D) -> Result<RequestMatch, D::Error> {
    StringOr::<RequestMatch>::deserialize(d).map(|s| s.0)
}

pub(super) fn opt_path<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PathMatch>, D::Error> {
    Option::<StringOr<PathMatch>>::deserialize(d).map(|o| o.map(|s| s.0))
}

pub(super) fn opt_body<'de, D: Deserializer<'de>>(d: D) -> Result<Option<BodyMatch>, D::Error> {
    Option::<StringOr<BodyMatch>>::deserialize(d).map(|o| o.map(|s| s.0))
}

/// Danh sách điều kiện, hoặc một object mẫu đổi thành điều kiện trên từng giá trị lá.
pub(super) fn json_checks<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<JsonCheck>, D::Error> {
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Vec<JsonCheck>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("danh sách {path, equals} hoặc một object mẫu")
        }
        fn visit_seq<S: SeqAccess<'de>>(self, seq: S) -> Result<Self::Value, S::Error> {
            Vec::<JsonCheck>::deserialize(de::value::SeqAccessDeserializer::new(seq))
        }
        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
            let pattern = serde_json::Value::deserialize(MapAccessDeserializer::new(map))?;
            let mut out = Vec::new();
            leaves(&pattern, String::new(), &mut out).map_err(de::Error::custom)?;
            Ok(out)
        }
    }
    d.deserialize_any(V)
}

fn leaves(v: &serde_json::Value, at: String, out: &mut Vec<JsonCheck>) -> Result<(), String> {
    let join = |key: &str| {
        if at.is_empty() {
            key.to_owned()
        } else {
            format!("{at}.{key}")
        }
    };
    match v {
        serde_json::Value::Object(o) if !o.is_empty() => {
            for (key, child) in o {
                if key.is_empty() || key.contains('.') {
                    return Err(format!(
                        "request.body.json: khoá {key:?} trống hoặc có dấu chấm, dùng dạng danh sách"
                    ));
                }
                leaves(child, join(key), out)?;
            }
        }
        serde_json::Value::Array(a) if !a.is_empty() => {
            for (i, child) in a.iter().enumerate() {
                leaves(child, join(&i.to_string()), out)?;
            }
        }
        leaf if at.is_empty() => {
            return Err(format!(
                "request.body.json: mẫu {leaf} phải là object có ít nhất một khoá"
            ));
        }
        leaf => out.push(JsonCheck {
            path: at,
            equals: Some(leaf.clone()),
        }),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(v: serde_json::Value) -> Result<NewStub, String> {
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    #[test]
    fn a_request_line_sets_method_and_path() {
        let s = read(json!({"request": "POST /zones/{id}/scans"})).unwrap();
        assert_eq!(s.request.method.as_deref(), Some("POST"));
        let path = s.request.path.unwrap();
        assert_eq!(path.kind, PathKind::Template);
        assert_eq!(path.value, "/zones/{id}/scans");

        let only_path = read(json!({"request": "/health"})).unwrap();
        assert_eq!(only_path.request.method, None);
        assert_eq!(only_path.request.path.unwrap().kind, PathKind::Exact);

        let only_method = read(json!({"request": "DELETE"})).unwrap();
        assert_eq!(only_method.request.method.as_deref(), Some("DELETE"));
        assert_eq!(only_method.request.path, None);

        assert!(read(json!({"request": "GET a"})).is_err());
        assert!(read(json!({"request": "GET /a b"})).is_err());
    }

    #[test]
    fn a_path_string_picks_its_kind() {
        let path = |v: &str| PathMatch::shorthand(v);
        assert_eq!(path("/a").kind, PathKind::Exact);
        assert_eq!(path("/a/{id}").kind, PathKind::Template);
        let prefix = path("/static/*");
        assert_eq!(
            (prefix.kind, prefix.value.as_str()),
            (PathKind::Prefix, "/static/")
        );
        let s = read(json!({"request": {"method": "GET", "path": "/users/{id}"}})).unwrap();
        assert_eq!(s.request.path.unwrap().kind, PathKind::Template);
        let full = read(json!({"request": {"path": {"type": "regex", "value": "^/a.*"}}})).unwrap();
        assert_eq!(full.request.path.unwrap().kind, PathKind::Regex);
    }

    #[test]
    fn one_response_needs_no_list() {
        let s = read(json!({"response": {"status": 201}})).unwrap();
        assert_eq!(s.responses.len(), 1);
        assert_eq!(s.responses[0].status, 201);
        let none = read(json!({})).unwrap();
        assert_eq!(none.responses, vec![StubResponse::default()]);
        let both = read(json!({"response": {}, "responses": [{}]})).unwrap_err();
        assert!(both.contains("không dùng cả hai"), "{both}");
    }

    #[test]
    fn a_body_pattern_becomes_checks() {
        let s = read(
            json!({"request": {"body": {"json": {"user": {"id": 7, "tags": ["a"]}, "ok": true}}}}),
        )
        .unwrap();
        let mut checks: Vec<_> = s
            .request
            .body
            .unwrap()
            .json
            .into_iter()
            .map(|c| (c.path, c.equals.unwrap()))
            .collect();
        checks.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            checks,
            vec![
                ("ok".to_owned(), json!(true)),
                ("user.id".to_owned(), json!(7)),
                ("user.tags.0".to_owned(), json!("a")),
            ]
        );
        let text = read(json!({"request": {"body": "scan"}})).unwrap();
        assert_eq!(text.request.body.unwrap().contains.as_deref(), Some("scan"));
        let list = read(json!({"request": {"body": {"json": [{"path": "a"}]}}})).unwrap();
        assert_eq!(list.request.body.unwrap().json[0].equals, None);
        assert!(read(json!({"request": {"body": {"json": {"a.b": 1}}}})).is_err());
        assert!(read(json!({"request": {"body": {"json": {}}}})).is_err());
    }

    #[test]
    fn the_saved_form_reads_back_the_same() {
        let s = read(json!({
            "request": "PUT /a/*",
            "response": {"json": {"id": "{{request.path}}"}},
        }))
        .unwrap();
        let again: NewStub = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(again, s);
    }

    #[test]
    fn unknown_keys_are_still_refused() {
        let err = read(json!({"respones": []})).unwrap_err();
        assert!(err.contains("respones"), "{err}");
    }
}
