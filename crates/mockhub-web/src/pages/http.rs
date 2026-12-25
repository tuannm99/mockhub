use dioxus::prelude::*;

use super::port;
use crate::api::{self, RequestRow, SimpleStub, StubRow};
use crate::components::{Badge, Button, Card, Loading, PageHeader, Select, Table, TextInput, Tone};
use crate::live::{confirm, use_live};

/// Ví dụ có sẵn trong ô JSON: lỗi một lần rồi trả JSON dựng từ request, sau đó gọi ngược một URL.
const SAMPLE: &str = r#"{
  "name": "tạo scan",
  "request": "POST /zones/{id}/scans",
  "responses": [
    { "status": 503 },
    { "status": 202, "json": { "zone": "{{request.path.id}}" } }
  ],
  "callback": { "url": "http://host.docker.internal:3000/internal/ok", "delayMs": 500 }
}"#;

/// Là hằng chứ không viết thẳng trong `rsx!`: ở đó `{...}` là nội suy, còn `{{` bị đọc thành `{`.
const HINT: &str = "\"request\": \"POST /users/{id}\" ({id} khớp một đoạn, * ở cuối khớp tiền tố; regex: {\"type\": \"regex\", \"value\": ...}). \"response\" cho một response, \"responses\" cho chuỗi (lần gọi thứ n nhận cái thứ n, hết thì lặp cái cuối). \"json\" thay \"body\" khi trả JSON. Mẫu: {{request.path.id}}, {{request.query.q}}, {{request.header.x}}, {{request.json.a.b}}, {{request.body}}.";

const BODY_HINT: &str = "Body: JSON object/mảng thì trả JSON, chữ thường thì trả văn bản. Dùng được {{request.path.id}}, {{request.query.q}}, {{request.json.a.b}}...";

const PATH_PLACEHOLDER: &str = "/users/{id} (trống = mọi đường dẫn)";
const BODY_PLACEHOLDER: &str = r#"{"id": "{{request.path.id}}"}"#;

const METHODS: [&str; 8] = [
    "mọi method",
    "GET",
    "POST",
    "PUT",
    "PATCH",
    "DELETE",
    "HEAD",
    "OPTIONS",
];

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
    // Form theo ô hay ô JSON; sửa stub luôn dùng JSON.
    let mut raw = use_signal(|| false);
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
            if editing().is_none() {
                div { role: "tablist", class: "tabs tabs-box w-fit",
                    button { role: "tab", r#type: "button", class: if raw() { "tab" } else { "tab tab-active" }, onclick: move |_| raw.set(false), "Form" }
                    button { role: "tab", r#type: "button", class: if raw() { "tab tab-active" } else { "tab" }, onclick: move |_| raw.set(true), "JSON" }
                }
            }
            if !raw() && editing().is_none() {
                SimpleForm {
                    ondone: done,
                    onjson: move |json: String| {
                        draft.set(json);
                        raw.set(true);
                    },
                }
            } else {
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
                                raw.set(true);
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

/// Stub một response, đủ cho phần lớn trường hợp. Chuỗi response, callback, lỗi: "Sửa tiếp dạng JSON".
#[component]
fn SimpleForm(ondone: Callback<Result<()>>, onjson: EventHandler<String>) -> Element {
    let mut form = use_signal(|| SimpleStub {
        method: "GET".to_owned(),
        status: "200".to_owned(),
        ..SimpleStub::default()
    });
    let mut failed = use_signal(|| None::<String>);
    // Giá trị gửi đi: "mọi method" là để trống.
    let sent = move || {
        let mut f = form();
        if f.method == METHODS[0] {
            f.method.clear();
        }
        f
    };
    rsx! {
        form {
            class: "flex flex-col gap-2",
            onsubmit: move |e| async move {
                e.prevent_default();
                let result = api::add_simple_stub(sent()).await;
                if result.is_ok() {
                    form.with_mut(|f| {
                        f.name.clear();
                        f.path.clear();
                        f.body.clear();
                    });
                }
                ondone.call(result);
            },
            div { class: "flex flex-wrap items-center gap-2",
                Select {
                    label: "method",
                    value: if form().method.is_empty() { METHODS[0].to_owned() } else { form().method },
                    options: METHODS.to_vec(),
                    onchange: move |v: String| form.with_mut(|f| f.method = v),
                }
                TextInput { placeholder: PATH_PLACEHOLDER, value: form().path, oninput: move |v| form.with_mut(|f| f.path = v) }
                TextInput { placeholder: "status (200)", value: form().status, oninput: move |v| form.with_mut(|f| f.status = v) }
                TextInput { placeholder: "trễ ms (0)", value: form().delay_ms, oninput: move |v| form.with_mut(|f| f.delay_ms = v) }
                TextInput { placeholder: "tên (tuỳ chọn)", value: form().name, oninput: move |v| form.with_mut(|f| f.name = v) }
            }
            textarea {
                class: "textarea textarea-bordered h-32 w-full font-mono text-sm",
                aria_label: "Body của response",
                placeholder: BODY_PLACEHOLDER,
                spellcheck: "false",
                value: "{form().body}",
                oninput: move |e| form.with_mut(|f| f.body = e.value()),
            }
            p { class: "text-xs opacity-60", "{BODY_HINT}" }
            if let Some(text) = failed() {
                div { role: "alert", class: "alert alert-error", "Lỗi: {text}" }
            }
            div { class: "flex gap-2",
                Button { r#type: "submit", "Thêm stub" }
                Button { ghost: true, r#type: "button",
                    onclick: move |_| async move {
                        match api::simple_stub_json(sent()).await {
                            Ok(json) => {
                                failed.set(None);
                                onjson.call(json);
                            }
                            Err(e) => failed.set(Some(e.to_string())),
                        }
                    },
                    "Sửa tiếp dạng JSON"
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
