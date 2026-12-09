use dioxus::prelude::*;

use super::port;
use crate::api::{self, RequestRow, StubRow};
use crate::components::{Badge, Button, Card, Loading, PageHeader, Table, Tone};
use crate::live::{confirm, use_live};

/// Ví dụ có sẵn trong ô nhập: khớp theo template, trả JSON dựng từ request, rồi gọi ngược một URL.
const SAMPLE: &str = r#"{
  "name": "tạo scan",
  "request": {
    "method": "POST",
    "path": { "type": "template", "value": "/zones/{id}/scans" }
  },
  "responses": [
    { "status": 503 },
    { "status": 202, "body": "{\"zone\":\"{{request.path.id}}\"}" }
  ],
  "callback": { "url": "http://host.docker.internal:3000/internal/ok", "delayMs": 500 }
}"#;

/// Là hằng chứ không viết thẳng trong `rsx!`: ở đó `{...}` là nội suy, còn `{{` bị đọc thành `{`.
const HINT: &str = "path: exact, prefix, regex hoặc template ({id}). Response thứ n cho lần gọi thứ n, hết thì lặp cái cuối. Body hỗ trợ {{request.path.id}}, {{request.query.q}}, {{request.header.x}}, {{request.json.a.b}}, {{request.body}}.";

fn status_tone(status: u16) -> Tone {
    match status {
        200..=299 => Tone::Success,
        400..=499 => Tone::Warning,
        _ => Tone::Error,
    }
}

fn when(rfc3339: &str) -> String {
    rfc3339.get(11..23).unwrap_or(rfc3339).to_owned()
}

#[component]
pub fn HttpPage() -> Element {
    let live = use_live(api::http_dashboard);
    let overview = use_live(api::overview);
    let mut failed = use_signal(|| None::<String>);
    let mut draft = use_signal(|| SAMPLE.to_owned());
    let mut opened = use_signal(|| None::<i64>);
    // Đang sửa stub nào (None = thêm mới).
    let mut editing = use_signal(|| None::<i64>);
    let ports = (overview.data)().unwrap_or_default().ports;
    let subtitle = format!(
        "App gọi vào cổng {} và nhận response của stub khớp đầu tiên; mọi request đều được ghi lại.",
        port(ports.http)
    );
    let data = (live.data)().unwrap_or_else(|| api::HttpDashboard {
        stubs: vec![],
        requests: vec![],
    });
    let done = use_callback(move |result: Result<()>| match result {
        Ok(()) => {
            failed.set(None);
            live.refresh.call(());
        }
        Err(e) => failed.set(Some(e.to_string())),
    });
    if !(live.loaded)() {
        return rsx! { Loading {} };
    }
    rsx! {
        PageHeader { title: "HTTP mock", subtitle }
        if let Some(text) = failed().or_else(|| (live.error)()) {
            div { role: "alert", class: "alert alert-error whitespace-pre-wrap", "Lỗi: {text}" }
        }
        Card { title: if editing().is_some() { "Sửa stub" } else { "Thêm stub" },
            form {
                class: "flex flex-col gap-2",
                onsubmit: move |e| async move {
                    e.prevent_default();
                    let result = match editing() {
                        Some(id) => api::update_stub(id, draft()).await,
                        None => api::add_stub(draft()).await,
                    };
                    if result.is_ok() {
                        editing.set(None);
                    }
                    done.call(result);
                },
                textarea {
                    class: "textarea textarea-bordered h-64 w-full font-mono text-sm",
                    aria_label: "Stub dạng JSON",
                    spellcheck: "false",
                    value: "{draft}",
                    oninput: move |e| draft.set(e.value()),
                }
                p { class: "text-xs opacity-60", "{HINT}" }
                div { class: "flex gap-2",
                    Button { r#type: "submit", if editing().is_some() { "Lưu thay đổi" } else { "Thêm stub" } }
                    if editing().is_some() {
                        Button { ghost: true, r#type: "button", onclick: move |_| { editing.set(None); draft.set(SAMPLE.to_owned()); }, "Hủy sửa" }
                    }
                    Button { ghost: true, r#type: "button", onclick: move |_| draft.set(SAMPLE.to_owned()), "Điền ví dụ" }
                }
            }
        }
        Card { title: "Stub",
            div { class: "flex justify-end gap-2",
                Button { ghost: true, onclick: move |_| async move { done.call(api::reset_stub_hits().await) }, "Chạy lại chuỗi response" }
                Button { ghost: true,
                    onclick: move |_| async move {
                        if confirm("Xóa mọi stub và nhật ký request?").await {
                            done.call(api::clear_http().await);
                        }
                    },
                    "Xóa hết"
                }
            }
            if data.stubs.is_empty() {
                p { class: "opacity-60", "Chưa có stub nào: mọi request sẽ nhận 404." }
            } else {
                Table { head: vec!["#", "Tên", "Điều kiện", "Ưu tiên", "Response", "Lần khớp", ""],
                    for s in data.stubs {
                        StubLine {
                            key: "{s.id}",
                            stub: s.clone(),
                            ondone: done,
                            onedit: move |_| {
                                draft.set(s.json.clone());
                                editing.set(Some(s.id));
                            },
                        }
                    }
                }
            }
        }
        Card { title: "Request đã nhận",
            div { class: "flex justify-end",
                Button { ghost: true, onclick: move |_| async move { done.call(api::clear_http_requests().await) }, "Xóa nhật ký" }
            }
            if data.requests.is_empty() {
                p { class: "opacity-60", "Chưa có request nào." }
            } else {
                Table { head: vec!["Lúc (UTC)", "Request", "Stub", "Trạng thái", ""],
                    for r in data.requests {
                        RequestLine { key: "{r.id}", request: r.clone(), open: opened() == Some(r.id), ontoggle: move |id: i64| opened.set(if opened() == Some(id) { None } else { Some(id) }) }
                    }
                }
            }
        }
    }
}

#[component]
fn StubLine(stub: StubRow, ondone: Callback<Result<()>>, onedit: EventHandler<()>) -> Element {
    let mut show = use_signal(|| false);
    rsx! {
        tr {
            td { "{stub.id}" }
            td {
                if stub.name.is_empty() { "(không tên)" } else { "{stub.name}" }
                if !stub.enabled { Badge { tone: Tone::Warning, "tắt" } }
            }
            td { class: "break-all font-mono text-xs", "{stub.when}" }
            td { "{stub.priority}" }
            td {
                "{stub.responses}"
                if stub.has_callback { Badge { outline: true, "callback" } }
            }
            td { "{stub.hits}" }
            td { class: "whitespace-nowrap",
                Button { ghost: true, small: true, onclick: move |_| show.set(!show()), if show() { "Ẩn" } else { "Xem" } }
                Button { ghost: true, small: true, onclick: move |_| onedit.call(()), "Sửa" }
                Button { ghost: true, small: true,
                    onclick: move |_| async move { ondone.call(api::set_stub_enabled(stub.id, !stub.enabled).await) },
                    if stub.enabled { "Tắt" } else { "Bật" }
                }
                Button { ghost: true, small: true,
                    onclick: move |_| async move { ondone.call(api::delete_stub(stub.id).await) },
                    "Xóa"
                }
            }
        }
        if show() {
            tr { td { colspan: "7", pre { class: "bg-base-200 rounded-box overflow-x-auto p-3 text-xs", "{stub.json}" } } }
        }
    }
}

#[component]
fn RequestLine(request: RequestRow, open: bool, ontoggle: Callback<i64>) -> Element {
    let id = request.id;
    rsx! {
        tr {
            td { class: "font-mono text-xs whitespace-nowrap", {when(&request.time)} }
            td { class: "break-all font-mono text-xs", "{request.method} {request.url}" }
            td { match request.stub_id { Some(s) => rsx! { "#{s}" }, None => rsx! { Badge { tone: Tone::Warning, "không khớp" } } } }
            td { Badge { tone: status_tone(request.status), "{request.status}" } }
            td { Button { ghost: true, small: true, onclick: move |_| ontoggle.call(id), if open { "Ẩn" } else { "Chi tiết" } } }
        }
        if open {
            tr {
                td { colspan: "5",
                    pre { class: "bg-base-200 rounded-box overflow-x-auto p-3 text-xs", "{request.headers}" }
                    if !request.body.is_empty() {
                        pre { class: "bg-base-200 rounded-box mt-2 overflow-x-auto p-3 text-xs whitespace-pre-wrap break-all", "{request.body}" }
                    }
                }
            }
        }
    }
}
