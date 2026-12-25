//! Đọc nhiều stub một lần (REST nạp theo lô, file `http_mock.stubs_file`): kiểm hết trước khi lưu, sai
//! một thì không lưu gì và lỗi chỉ ra phần tử sai.
use mockhub_core::domain::http::NewStub;
use mockhub_storage::Storage;

use crate::validate::{MAX_STUBS, validate};

/// Một mảng stub (dạng viết tắt được), đã kiểm và chuẩn hoá.
pub fn parse_stubs(value: serde_json::Value) -> Result<Vec<NewStub>, String> {
    let serde_json::Value::Array(items) = value else {
        return Err("cần một mảng stub".into());
    };
    if items.len() > MAX_STUBS {
        return Err(format!("tối đa {MAX_STUBS} stub"));
    }
    items
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            serde_json::from_value::<NewStub>(v)
                .map_err(|e| e.to_string())
                .and_then(|new| validate(new).map_err(|e| e.to_string()))
                .map_err(|e| format!("[{i}]: {e}"))
        })
        .collect()
}

/// Nạp stub trong file khi chưa có stub nào; trả số stub đã nạp (0 nếu đã có stub).
pub async fn seed(storage: &dyn Storage, path: &str) -> Result<usize, String> {
    if !storage
        .list_stubs()
        .await
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Ok(0);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("đọc {path}: {e}"))?;
    let value = serde_json::from_str(&text).map_err(|e| format!("{path}: JSON sai: {e}"))?;
    let news = parse_stubs(value).map_err(|e| format!("{path}: {e}"))?;
    let count = news.len();
    for new in news {
        storage.create_stub(new).await.map_err(|e| e.to_string())?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stubs_file_loads_once_and_only_when_it_is_all_valid() {
        let storage = mockhub_storage::connect("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("mockhub-seed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.json");
        std::fs::write(&bad, r#"[{"request": "GET /a"}, {"responses": []}]"#).unwrap();
        let err = seed(storage.as_ref(), bad.to_str().unwrap())
            .await
            .unwrap_err();
        assert!(err.contains("[1]"), "{err}");
        assert!(storage.list_stubs().await.unwrap().is_empty());

        let good = dir.join("good.json");
        std::fs::write(&good, r#"[{"request": "GET /a"}, {"request": "/b"}]"#).unwrap();
        assert_eq!(seed(storage.as_ref(), good.to_str().unwrap()).await, Ok(2));
        assert_eq!(
            seed(storage.as_ref(), good.to_str().unwrap()).await,
            Ok(0),
            "already has stubs"
        );
        assert!(
            seed(storage.as_ref(), "/no/such/file").await.is_ok(),
            "skipped: stubs exist"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_an_array_is_a_batch() {
        assert!(parse_stubs(serde_json::json!({})).is_err());
        assert_eq!(parse_stubs(serde_json::json!([])).unwrap().len(), 0);
    }
}
