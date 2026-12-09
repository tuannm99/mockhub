use dioxus::prelude::*;

use super::port;
use crate::api;
use crate::components::{Badge, Button, Card, Loading, PageHeader, Table};
use crate::live::{confirm, use_live};

fn when(rfc3339: &str) -> String {
    rfc3339.get(..19).unwrap_or(rfc3339).replace('T', " ")
}

#[component]
pub fn SmsPage() -> Element {
    let list = use_live(api::list_sms);
    let overview = use_live(api::overview);
    let mut failed = use_signal(|| None::<String>);
    let ports = (overview.data)().unwrap_or_default().ports;
    let subtitle = format!(
        "Tin app của bạn gửi tới cổng SMS {}: JSON `POST /` {{\"to\", \"body\"}} hoặc Twilio `POST /2010-04-01/Accounts/<sid>/Messages.json`.",
        port(ports.sms)
    );
    let rows = (list.data)().unwrap_or_default();
    if !(list.loaded)() {
        return rsx! { Loading {} };
    }
    rsx! {
        PageHeader { title: "SMS", subtitle }
        if let Some(text) = failed().or_else(|| (list.error)()) {
            div { role: "alert", class: "alert alert-error", "Lỗi: {text}" }
        }
        Card {
            div { class: "flex justify-end",
                Button { ghost: true,
                    onclick: move |_| async move {
                        if !confirm("Xóa toàn bộ tin nhắn?").await {
                            return;
                        }
                        match api::clear_sms().await {
                            Ok(()) => list.refresh.call(()),
                            Err(e) => failed.set(Some(e.to_string())),
                        }
                    },
                    "Xóa hết"
                }
            }
            if rows.is_empty() {
                p { class: "opacity-60", "Chưa có tin nào." }
            } else {
                Table { head: vec!["Lúc (UTC)", "Tới", "Từ", "Nội dung", ""],
                    for m in rows {
                        tr { key: "{m.id}",
                            td { class: "whitespace-nowrap", {when(&m.received_at)} }
                            td { Badge { outline: true, "{m.to}" } }
                            td { "{m.from}" }
                            td { class: "break-words whitespace-pre-wrap", "{m.body}" }
                            td {
                                Button { ghost: true, small: true,
                                    onclick: move |_| async move {
                                        match api::delete_sms(m.id).await {
                                            Ok(()) => list.refresh.call(()),
                                            Err(e) => failed.set(Some(e.to_string())),
                                        }
                                    },
                                    "Xóa"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
