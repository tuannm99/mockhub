use dioxus::prelude::*;

use crate::api::{self, Ports};
use crate::app::Route;
use crate::live::use_live;

/// `:2525`, hoặc `tắt` khi cổng là 0.
fn listening(port: u16) -> Option<String> {
    (port != 0).then(|| format!(":{port}"))
}

/// Một dòng cổng của dịch vụ: tên giao thức và cổng, hoặc mờ đi khi tắt.
#[component]
fn PortLine(protocol: &'static str, port: u16) -> Element {
    let is_on = port != 0;
    let label = listening(port).unwrap_or_else(|| "tắt".to_owned());
    rsx! {
        div { class: "flex items-center gap-2 font-mono text-xs",
            span {
                class: if is_on { "size-1.5 rounded-full bg-success" } else { "size-1.5 rounded-full bg-neutral-content/30" },
                aria_hidden: "true",
            }
            span { class: "w-10 opacity-60", "{protocol}" }
            span { class: if is_on { "" } else { "opacity-40" }, "{label}" }
        }
    }
}

#[component]
fn Service(to: Route, name: &'static str, count: String, children: Element) -> Element {
    rsx! {
        Link {
            to,
            class: "flex flex-col gap-1.5 rounded-box px-3 py-2.5 hover:bg-white/5",
            active_class: "bg-white/10",
            div { class: "flex items-baseline justify-between",
                span { class: "font-medium", "{name}" }
                span { class: "font-mono text-xs opacity-60", "{count}" }
            }
            {children}
        }
    }
}

#[component]
pub fn MainLayout() -> Element {
    let live = use_live(api::overview);
    let o = (live.data)().unwrap_or_default();
    let Ports {
        smtp,
        imap,
        pop3,
        dns,
        api: rest,
        sms,
        http,
    } = o.ports;
    rsx! {
        div { class: "flex min-h-screen flex-col lg:flex-row",
            nav { class: "bg-neutral text-neutral-content flex shrink-0 flex-col gap-1 p-3 lg:sticky lg:top-0 lg:h-screen lg:w-64 lg:overflow-y-auto",
                Link { to: Route::HomePage {}, class: "px-3 py-3 text-lg font-semibold tracking-tight", "MockHub" }
                Service { to: Route::MailPage {}, name: "Mail", count: format!("{} thư", o.mails),
                    PortLine { protocol: "smtp", port: smtp }
                    PortLine { protocol: "imap", port: imap }
                    PortLine { protocol: "pop3", port: pop3 }
                }
                Service { to: Route::DnsPage {}, name: "DNS", count: format!("{} record", o.dns_records),
                    PortLine { protocol: "dns", port: dns }
                    PortLine { protocol: "doh", port: rest }
                }
                Service { to: Route::SmsPage {}, name: "SMS", count: format!("{} tin", o.sms),
                    PortLine { protocol: "http", port: sms }
                }
                Service { to: Route::HttpPage {}, name: "HTTP mock", count: format!("{} stub", o.stubs),
                    PortLine { protocol: "http", port: http }
                }
            }
            main { class: "mx-auto flex w-full max-w-6xl flex-col gap-5 px-6 py-8", Outlet::<Route> {} }
        }
    }
}
