//! Entry point cho `dx serve` / `dx build`:
//! - platform web   -> client wasm, CSR: tự dựng trang trong `index.html`, không hydrate
//! - feature server -> server độc lập (dev). Production chạy qua `mockhub-server`.
#[cfg(feature = "server")]
fn main() {
    dioxus::server::serve(|| async {
        mockhub_web::server::init_from_env().await?;
        Ok(dioxus::server::router(mockhub_web::app::App))
    });
}

#[cfg(not(feature = "server"))]
fn main() {
    // Không `dioxus::launch`; workspace cũng không bật feature `fullstack` (nó ép hydrate), nên không có dữ liệu hydrate nào để đọc.
    dioxus::web::launch::launch_cfg(mockhub_web::app::App, dioxus::web::Config::new());
}
