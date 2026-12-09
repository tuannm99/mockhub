//! Dữ liệu đọc từ server rồi tự làm mới.
use std::{future::Future, rc::Rc};

use dioxus::prelude::*;

const EVERY_MS: u32 = 10_000;

pub struct Live<T: 'static> {
    pub data: Signal<Option<T>>,
    pub error: Signal<Option<String>>,
    /// Đã có kết quả (hoặc lỗi) đầu tiên; trước đó trang nên hiện chỗ chờ thay vì "trống".
    pub loaded: Signal<bool>,
    /// Đọc lại ngay (sau khi ghi, hoặc khi đổi bộ lọc).
    pub refresh: Callback<()>,
}

impl<T> Clone for Live<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Live<T> {}

/// Đọc ngay khi trang hiện ra, rồi gọi lại mỗi 10 giây, và ngay khi quay lại tab. Chạy hoàn toàn ở client (CSR): không suspend,
/// nên khung trang và thanh bên không bao giờ biến mất khi đổi trang.
///
/// Làm mới chỉ ghi vào signal khi dữ liệu đổi, để trang không vẽ lại vô ích.
pub fn use_live<T, F, Fut>(fetch: F) -> Live<T>
where
    T: Clone + PartialEq + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = Result<T>> + 'static,
{
    let fetch = use_hook(|| Rc::new(fetch));
    let mut data = use_signal(|| None::<T>);
    let mut error = use_signal(|| None::<String>);
    let mut loaded = use_signal(|| false);
    let refresh = use_callback(move |()| {
        let request = fetch();
        spawn(async move {
            match request.await {
                Ok(value) => {
                    if data.peek().as_ref() != Some(&value) {
                        data.set(Some(value));
                    }
                    if error.peek().is_some() {
                        error.set(None);
                    }
                }
                Err(e) => error.set(Some(e.to_string())),
            }
            if !*loaded.peek() {
                loaded.set(true);
            }
        });
    });
    use_effect(move || {
        refresh.call(());
        spawn(async move {
            // Chờ hết chu kỳ, hoặc tab hiện lại thì đọc ngay.
            let wait = format!(
                "await new Promise(r => {{ \
                    const done = () => {{ clearTimeout(t); document.removeEventListener('visibilitychange', on); r(); }}; \
                    const on = () => {{ if (!document.hidden) done(); }}; \
                    const t = setTimeout(done, {EVERY_MS}); \
                    document.addEventListener('visibilitychange', on); \
                }}); return !document.hidden;"
            );
            // Tab đang ẩn thì không hỏi server.
            while let Ok(visible) = document::eval(&wait).await {
                if visible.as_bool().unwrap_or(true) {
                    refresh.call(());
                }
            }
        });
    });
    Live {
        data,
        error,
        loaded,
        refresh,
    }
}

/// Chép vào clipboard (cần HTTPS hoặc localhost).
pub fn copy_to_clipboard(text: String) {
    let eval =
        document::eval("const t = await dioxus.recv(); await navigator.clipboard.writeText(t);");
    let _ = eval.send(text);
}

/// Hộp xác nhận của trình duyệt.
pub async fn confirm(question: &str) -> bool {
    let mut eval = document::eval("const q = await dioxus.recv(); dioxus.send(window.confirm(q));");
    if eval.send(question).is_err() {
        return false;
    }
    eval.recv::<bool>().await.unwrap_or(false)
}
