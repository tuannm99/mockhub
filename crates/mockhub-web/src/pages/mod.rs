mod dns;
mod http;
mod mail;
mod sms;

use dioxus::prelude::*;

pub use dns::DnsPage;
pub use http::HttpPage;
pub use mail::MailPage;
pub use sms::SmsPage;

use crate::api;
use crate::app::Route;
use crate::components::{Button, Card, Loading, PageHeader};
use crate::live::{copy_to_clipboard, use_live};

/// `:1025`, hoặc `tắt`.
fn port(number: u16) -> String {
    if number == 0 {
        "tắt".to_owned()
    } else {
        format!(":{number}")
    }
}

/// Một địa chỉ để cắm app vào: nhãn, ghi chú ngắn, giá trị và nút sao chép.
#[component]
fn Endpoint(label: &'static str, hint: &'static str, value: String) -> Element {
    rsx! {
        div { class: "border-base-300 flex flex-wrap items-center gap-x-4 gap-y-1 border-b py-2.5 last:border-0",
            div { class: "w-44 shrink-0",
                div { class: "text-sm font-medium", "{label}" }
                div { class: "text-xs opacity-60", "{hint}" }
            }
            code { class: "grow break-all font-mono text-sm", "{value}" }
            Button { ghost: true, small: true, onclick: {
                let value = value.clone();
                move |_| copy_to_clipboard(value.clone())
            }, "Sao chép" }
        }
    }
}

#[component]
pub fn HomePage() -> Element {
    let live = use_live(api::overview);
    let p = (live.data)().unwrap_or_default().ports;
    let host = |port: u16| format!("localhost:{port}");
    if !(live.loaded)() {
        return rsx! { Loading {} };
    }
    rsx! {
        PageHeader {
            title: "Cắm app vào MockHub",
            subtitle: "Thay mail server và DNS thật bằng các địa chỉ dưới đây khi dev hoặc test. Trong container, đổi localhost thành host.docker.internal.",
        }
        Card {
            if p.smtp != 0 {
                Endpoint { label: "Gửi thư", hint: "SMTP, không TLS, nhận mọi địa chỉ", value: host(p.smtp) }
            }
            if p.imap != 0 {
                Endpoint { label: "Đọc thư bằng IMAP", hint: "user là địa chỉ nhận, hoặc * để đọc mọi thư", value: host(p.imap) }
            }
            if p.pop3 != 0 {
                Endpoint { label: "Đọc thư bằng POP3", hint: "cùng hộp thư với IMAP", value: host(p.pop3) }
            }
            if p.dns != 0 {
                Endpoint { label: "DNS", hint: "UDP và TCP", value: host(p.dns) }
            }
            if p.sms != 0 {
                Endpoint { label: "Gửi SMS", hint: "JSON POST / hoặc Twilio /2010-04-01/Accounts/<sid>/Messages.json", value: format!("http://{}", host(p.sms)) }
            }
            if p.http != 0 {
                Endpoint { label: "HTTP mock", hint: "app gọi vào đây, stub quyết định response", value: format!("http://{}", host(p.http)) }
            }
            if p.api != 0 {
                Endpoint { label: "DNS-over-HTTPS", hint: "dạng JSON như dns.google", value: format!("http://{}/resolve", host(p.api)) }
                Endpoint { label: "REST cho script và test", hint: "thêm record, đọc thư, đặt lại", value: format!("http://{}/v1", host(p.api)) }
            }
        }
    }
}

#[component]
pub fn NotFound(segments: Vec<String>) -> Element {
    rsx! {
        PageHeader { title: "404", subtitle: format!("Không tìm thấy /{}", segments.join("/")) }
        Link { class: "link link-primary", to: Route::HomePage {}, "← Về trang chủ" }
    }
}
