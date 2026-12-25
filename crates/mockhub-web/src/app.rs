use dioxus::prelude::*;

pub use crate::route::Route;

#[component]
pub fn App() -> Element {
    rsx! {
        document::Title { "MockHub" }
        document::Link { rel: "stylesheet", href: "/app.css" }
        div { class: "min-h-screen bg-base-200 text-base-content", Router::<Route> {} }
    }
}
