//! Bộ component mỏng bọc class của DaisyUI (Tailwind + plugin DaisyUI, build từ `styles/input.css`).
//! Muốn thêm: tra class tại daisyui.com/components rồi bọc lại ở đây cho gọn.
use dioxus::prelude::*;

#[component]
pub fn PageHeader(title: String, subtitle: String) -> Element {
    rsx! {
        div { class: "flex flex-col gap-1",
            h1 { class: "text-2xl font-semibold tracking-tight", "{title}" }
            p { class: "max-w-prose text-sm opacity-70", "{subtitle}" }
        }
    }
}

/// Chỗ chờ cho lần đọc dữ liệu đầu tiên của một trang.
#[component]
pub fn Loading() -> Element {
    rsx! {
        div { class: "flex justify-center py-16", role: "status", aria_label: "Đang tải",
            span { class: "loading loading-dots loading-lg opacity-40" }
        }
    }
}

/// Một vùng nội dung: viền mảnh, không bóng đổ, tiêu đề (nếu có) nằm trong dải riêng.
#[component]
pub fn Card(title: Option<String>, children: Element) -> Element {
    rsx! {
        section { class: "bg-base-100 border-base-300 rounded-box border",
            if let Some(t) = title {
                h2 { class: "border-base-300 border-b px-4 py-2.5 text-sm font-semibold", "{t}" }
            }
            div { class: "flex flex-col gap-3 p-4", {children} }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Primary,
    Success,
    Warning,
    Error,
}

impl Tone {
    fn badge(self) -> &'static str {
        match self {
            Tone::Neutral => "badge-ghost",
            Tone::Primary => "badge-primary",
            Tone::Success => "badge-success",
            Tone::Warning => "badge-warning",
            Tone::Error => "badge-error",
        }
    }
}

#[component]
pub fn Badge(
    #[props(default)] tone: Tone,
    #[props(default)] outline: bool,
    children: Element,
) -> Element {
    let outline = if outline { "badge-outline" } else { "" };
    rsx! { span { class: "badge {tone.badge()} {outline}", {children} } }
}

#[component]
pub fn Button(
    #[props(default)] ghost: bool,
    #[props(default)] small: bool,
    #[props(default = "button")] r#type: &'static str,
    onclick: Option<EventHandler<MouseEvent>>,
    children: Element,
) -> Element {
    let variant = if ghost { "btn-ghost" } else { "btn-primary" };
    let size = if small { "btn-sm" } else { "" };
    rsx! {
        button {
            class: "btn {variant} {size}",
            r#type,
            onclick: move |e| if let Some(h) = onclick { h.call(e) },
            {children}
        }
    }
}

#[component]
pub fn TextInput(placeholder: String, value: String, oninput: EventHandler<String>) -> Element {
    rsx! {
        input {
            class: "input input-bordered",
            placeholder,
            value,
            oninput: move |e| oninput.call(e.value()),
        }
    }
}

#[component]
pub fn Table(head: Vec<&'static str>, children: Element) -> Element {
    rsx! {
        div { class: "overflow-x-auto",
            table { class: "table table-sm",
                thead { tr { for h in head { th { "{h}" } } } }
                tbody { {children} }
            }
        }
    }
}

/// Danh sách chọn; `label` cho trình đọc màn hình (không có nhãn hiện).
#[component]
pub fn Select(
    label: &'static str,
    value: String,
    options: Vec<&'static str>,
    onchange: EventHandler<String>,
) -> Element {
    rsx! {
        select {
            class: "select select-bordered w-auto",
            aria_label: label,
            onchange: move |e| onchange.call(e.value()),
            for option in options {
                option { value: option, selected: value == option, "{option}" }
            }
        }
    }
}
