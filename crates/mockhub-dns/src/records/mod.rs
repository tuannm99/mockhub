//! Chuẩn hoá và kiểm tra record/fault lúc ghi, và đổi record đã lưu sang `RData` của DNS.
use std::str::FromStr;

use hickory_proto::rr::{Name, RData, RecordType, rdata::TXT};
use mockhub_core::domain::dns::{
    DnsFault, DnsRecord, FaultAction, MAX_DELAY_MS, MAX_FAULTS, MAX_RECORDS, MAX_TTL, NewDnsFault,
    NewDnsRecord,
};

/// Giá trị dài nhất một record nhận (byte).
pub const MAX_VALUE_BYTES: usize = 4096;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum RecordError {
    #[error("tên không hợp lệ: {0:?}")]
    Name(String),
    #[error("loại record không hỗ trợ: {0:?}")]
    Kind(String),
    #[error("giá trị {kind} không hợp lệ: {value:?}")]
    Value { kind: String, value: String },
    #[error("{0} đã có CNAME hoặc record khác: CNAME không được nằm chung tên")]
    CnameConflict(String),
    #[error("TTL {0} vượt quá {MAX_TTL} (RFC 2181)")]
    Ttl(u32),
    #[error("giá trị dài {0} byte, tối đa {MAX_VALUE_BYTES}")]
    ValueTooLong(usize),
    #[error("record {name} {kind} {value:?} đã có")]
    Duplicate {
        name: String,
        kind: String,
        value: String,
    },
    #[error("đã đủ {0} record, xoá bớt trước khi thêm")]
    TooManyRecords(usize),
    #[error("đã đủ {0} fault, xoá bớt trước khi thêm")]
    TooManyFaults(usize),
    #[error("loại {0} là loại truy vấn, không lưu thành record được")]
    NotStorable(String),
    #[error("fault delay cần delayMs từ 1 đến {MAX_DELAY_MS}, nhận {0}")]
    Delay(u64),
    #[error("delayMs chỉ dùng với action delay (nhận {0} cho action {1})")]
    DelayWithoutDelayAction(u64, &'static str),
    #[error("rate là phần trăm từ 1 đến 100, nhận {0}")]
    Rate(u8),
    #[error("đã có fault {action} cho {name} {kind}")]
    DuplicateFault {
        name: String,
        kind: String,
        action: &'static str,
    },
}

/// Chữ thường, bỏ dấu chấm cuối. `_` và wildcard `*` ở nhãn đầu được chấp nhận.
pub fn normalize_name(name: &str) -> Result<String, RecordError> {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let bad = || RecordError::Name(name.clone());
    if name.is_empty() || name.len() > 253 {
        return Err(bad());
    }
    for (i, label) in name.split('.').enumerate() {
        let wildcard = label == "*" && i == 0;
        let plain = !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !wildcard && !plain {
            return Err(bad());
        }
    }
    Ok(name)
}

pub fn parse_kind(kind: &str) -> Result<RecordType, RecordError> {
    let upper = kind.trim().to_ascii_uppercase();
    RecordType::from_str(&upper).map_err(|_| RecordError::Kind(kind.to_owned()))
}

/// Loại một record lưu được: không phải loại truy vấn (`ANY`, `AXFR`...) hay giả (`OPT`...).
pub fn parse_storable_kind(kind: &str) -> Result<RecordType, RecordError> {
    let parsed = parse_kind(kind)?;
    if matches!(
        parsed,
        RecordType::ANY
            | RecordType::AXFR
            | RecordType::IXFR
            | RecordType::OPT
            | RecordType::ZERO
            | RecordType::Unknown(_)
    ) {
        return Err(RecordError::NotStorable(parsed.to_string()));
    }
    Ok(parsed)
}

/// `RData` của một giá trị viết theo cú pháp zone file. TXT là chuỗi thô, tự tách đoạn 255 byte.
pub fn rdata(kind: RecordType, value: &str) -> Result<RData, RecordError> {
    let bad = || RecordError::Value {
        kind: kind.to_string(),
        value: value.to_owned(),
    };
    if kind == RecordType::TXT {
        let chunks: Vec<&[u8]> = if value.is_empty() {
            vec![b""]
        } else {
            value.as_bytes().chunks(255).collect()
        };
        return TXT::try_new(chunks.into_iter())
            .map(RData::TXT)
            .map_err(|_| bad());
    }
    let mut value = value.trim().to_owned();
    // Tên đích luôn là tên đầy đủ (không có zone origin để nối vào).
    if matches!(
        kind,
        RecordType::CNAME | RecordType::NS | RecordType::PTR | RecordType::MX | RecordType::SRV
    ) && !value.ends_with('.')
    {
        value.push('.');
    }
    RData::try_from_str(kind, &value).map_err(|_| bad())
}

pub fn wire_name(name: &str) -> Result<Name, RecordError> {
    let mut parsed = Name::from_ascii(name).map_err(|_| RecordError::Name(name.to_owned()))?;
    parsed.set_fqdn(true);
    Ok(parsed)
}

/// Chuẩn hoá record sắp thêm và từ chối thứ một zone thật sẽ từ chối. `replacing`: các record cùng
/// tên + loại sẽ bị thay, nên không tính là xung đột hay trùng.
pub fn prepare(
    new: NewDnsRecord,
    existing: &[DnsRecord],
    replacing: bool,
) -> Result<NewDnsRecord, RecordError> {
    let name = normalize_name(&new.name)?;
    let kind = parse_storable_kind(&new.kind)?;
    if new.value.len() > MAX_VALUE_BYTES {
        return Err(RecordError::ValueTooLong(new.value.len()));
    }
    if let Some(ttl) = new.ttl.filter(|t| *t > MAX_TTL) {
        return Err(RecordError::Ttl(ttl));
    }
    rdata(kind, &new.value)?;
    wire_name(&name)?;
    let kind = kind.to_string();
    let kept = |r: &&DnsRecord| !(replacing && r.name == name && r.kind == kind);
    if existing.iter().filter(kept).count() >= MAX_RECORDS {
        return Err(RecordError::TooManyRecords(MAX_RECORDS));
    }
    let conflict = existing
        .iter()
        .filter(|r| r.name == name && !(replacing && r.kind == kind))
        .any(|r| r.kind == "CNAME" || kind == "CNAME");
    if conflict {
        return Err(RecordError::CnameConflict(name));
    }
    let value = new.value.trim();
    let same = |r: &&DnsRecord| {
        r.name == name && r.kind == kind && r.value.trim().eq_ignore_ascii_case(value)
    };
    if existing.iter().filter(kept).any(|r| same(&r)) {
        return Err(RecordError::Duplicate {
            name,
            kind,
            value: new.value,
        });
    }
    Ok(NewDnsRecord { name, kind, ..new })
}

/// Chuẩn hoá fault sắp thêm. Hai fault cùng tên và loại sẽ che nhau (chỉ cái đầu có tác dụng), nên
/// từ chối cái thứ hai.
pub fn prepare_fault(new: NewDnsFault, existing: &[DnsFault]) -> Result<NewDnsFault, RecordError> {
    let name = normalize_name(&new.name)?;
    let kind = match new.kind.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(k) => Some(parse_kind(k)?.to_string()),
    };
    match new.action {
        FaultAction::Delay if !(1..=MAX_DELAY_MS).contains(&new.delay_ms) => {
            return Err(RecordError::Delay(new.delay_ms));
        }
        FaultAction::Delay => {}
        other if new.delay_ms != 0 => {
            return Err(RecordError::DelayWithoutDelayAction(
                new.delay_ms,
                other.as_str(),
            ));
        }
        _ => {}
    }
    if !(1..=100).contains(&new.rate) {
        return Err(RecordError::Rate(new.rate));
    }
    if existing.len() >= MAX_FAULTS {
        return Err(RecordError::TooManyFaults(MAX_FAULTS));
    }
    if let Some(same) = existing.iter().find(|f| f.name == name && f.kind == kind) {
        return Err(RecordError::DuplicateFault {
            name,
            kind: kind.unwrap_or_else(|| "mọi loại".to_owned()),
            action: same.action.as_str(),
        });
    }
    Ok(NewDnsFault { name, kind, ..new })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockhub_core::domain::dns::FaultAction;

    fn new(name: &str, kind: &str, value: &str) -> NewDnsRecord {
        NewDnsRecord {
            name: name.into(),
            kind: kind.into(),
            value: value.into(),
            ttl: None,
        }
    }

    #[test]
    fn names_are_normalised_and_checked() {
        assert_eq!(
            normalize_name(" _WAF-Verify.Shop.test. ").unwrap(),
            "_waf-verify.shop.test"
        );
        assert_eq!(
            normalize_name("*.edge.waf.local").unwrap(),
            "*.edge.waf.local"
        );
        for bad in ["", ".", "a..b", "a.*.b", "a b.test", &"x".repeat(64)] {
            assert!(normalize_name(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn values_are_checked_per_kind() {
        for (kind, value) in [
            ("a", "127.0.0.1"),
            ("AAAA", "::1"),
            ("CNAME", "z1.edge.waf.local"),
            ("TXT", "v=spf1 -all"),
            ("MX", "10 mail.mock.test"),
            ("CAA", "0 issue \"ca.mock.test\""),
        ] {
            prepare(new("app.test", kind, value), &[], false)
                .unwrap_or_else(|e| panic!("{kind}: {e}"));
        }
        assert!(matches!(
            prepare(new("app.test", "A", "nope"), &[], false),
            Err(RecordError::Value { .. })
        ));
        assert!(matches!(
            prepare(new("app.test", "BOGUS", "x"), &[], false),
            Err(RecordError::Kind(_))
        ));
    }

    #[test]
    fn a_long_txt_is_split_into_strings_of_255_bytes() {
        let RData::TXT(txt) = rdata(RecordType::TXT, &"a".repeat(600)).unwrap() else {
            panic!()
        };
        assert_eq!(
            txt.txt_data.iter().map(|c| c.len()).collect::<Vec<_>>(),
            [255, 255, 90]
        );
    }

    #[test]
    fn a_cname_does_not_share_its_name() {
        let have = vec![DnsRecord {
            id: 1,
            name: "www.app.test".into(),
            kind: "A".into(),
            value: "127.0.0.1".into(),
            ttl: 60,
        }];
        assert!(prepare(new("www.app.test", "CNAME", "x.test"), &have, false).is_err());
        assert!(prepare(new("www.app.test", "TXT", "x"), &have, false).is_ok());
        let cname = vec![DnsRecord {
            kind: "CNAME".into(),
            value: "x.test".into(),
            ..have[0].clone()
        }];
        assert!(prepare(new("www.app.test", "CNAME", "y.test"), &cname, false).is_err());
        assert!(prepare(new("www.app.test", "CNAME", "y.test"), &cname, true).is_ok());
    }

    #[test]
    fn a_fault_keeps_no_kind_when_none_is_given() {
        let f = NewDnsFault {
            name: "*.Flaky.test".into(),
            kind: Some("".into()),
            action: FaultAction::Timeout,
            delay_ms: 0,
            rate: 100,
        };
        let f = prepare_fault(f, &[]).unwrap();
        assert_eq!((f.name.as_str(), f.kind), ("*.flaky.test", None));
    }

    fn fault(action: FaultAction, delay_ms: u64, rate: u8) -> NewDnsFault {
        NewDnsFault {
            name: "a.test".into(),
            kind: None,
            action,
            delay_ms,
            rate,
        }
    }

    #[test]
    fn a_fault_is_checked_for_delay_and_rate() {
        assert!(prepare_fault(fault(FaultAction::Delay, 250, 100), &[]).is_ok());
        for delay in [0, MAX_DELAY_MS + 1] {
            assert_eq!(
                prepare_fault(fault(FaultAction::Delay, delay, 100), &[]),
                Err(RecordError::Delay(delay))
            );
        }
        assert_eq!(
            prepare_fault(fault(FaultAction::Servfail, 5, 100), &[]),
            Err(RecordError::DelayWithoutDelayAction(5, "servfail"))
        );
        for rate in [0, 101] {
            assert_eq!(
                prepare_fault(fault(FaultAction::Servfail, 0, rate), &[]),
                Err(RecordError::Rate(rate))
            );
        }
        assert!(prepare_fault(fault(FaultAction::Servfail, 0, 30), &[]).is_ok());
    }

    #[test]
    fn two_faults_for_one_name_and_kind_are_refused() {
        let have = [DnsFault {
            id: 1,
            name: "a.test".into(),
            kind: None,
            action: FaultAction::Servfail,
            delay_ms: 0,
            rate: 100,
        }];
        assert!(matches!(
            prepare_fault(fault(FaultAction::Timeout, 0, 100), &have),
            Err(RecordError::DuplicateFault { .. })
        ));
        let other_kind = NewDnsFault {
            kind: Some("TXT".into()),
            ..fault(FaultAction::Timeout, 0, 100)
        };
        assert!(prepare_fault(other_kind, &have).is_ok());
    }

    #[test]
    fn ttl_value_and_kind_limits() {
        let with_ttl = |ttl| NewDnsRecord {
            ttl: Some(ttl),
            ..new("a.test", "A", "127.0.0.1")
        };
        assert!(prepare(with_ttl(MAX_TTL), &[], false).is_ok());
        assert_eq!(
            prepare(with_ttl(MAX_TTL + 1), &[], false),
            Err(RecordError::Ttl(MAX_TTL + 1))
        );
        assert!(matches!(
            prepare(new("a.test", "TXT", &"x".repeat(5000)), &[], false),
            Err(RecordError::ValueTooLong(5000))
        ));
        for kind in ["ANY", "AXFR", "IXFR", "OPT"] {
            assert!(
                matches!(
                    prepare(new("a.test", kind, "x"), &[], false),
                    Err(RecordError::NotStorable(_) | RecordError::Kind(_))
                ),
                "{kind} must not be stored"
            );
        }
    }

    #[test]
    fn the_same_record_twice_is_refused_unless_it_replaces() {
        let have = vec![DnsRecord {
            id: 1,
            name: "a.test".into(),
            kind: "TXT".into(),
            value: "Token".into(),
            ttl: 60,
        }];
        assert!(matches!(
            prepare(new("A.test", "txt", " token "), &have, false),
            Err(RecordError::Duplicate { .. })
        ));
        assert!(prepare(new("a.test", "TXT", "token"), &have, true).is_ok());
        assert!(prepare(new("a.test", "TXT", "other"), &have, false).is_ok());
    }

    #[test]
    fn a_label_may_not_start_or_end_with_a_hyphen() {
        for bad in ["-a.test", "a-.test", "a.-b.test"] {
            assert!(normalize_name(bad).is_err(), "{bad}");
        }
        assert!(normalize_name("xn--a-b.test").is_ok());
    }

    #[test]
    fn the_record_count_is_capped() {
        let many: Vec<DnsRecord> = (0..MAX_RECORDS)
            .map(|i| DnsRecord {
                id: i as i64,
                name: format!("h{i}.test"),
                kind: "A".into(),
                value: "127.0.0.1".into(),
                ttl: 60,
            })
            .collect();
        assert_eq!(
            prepare(new("new.test", "A", "127.0.0.1"), &many, false),
            Err(RecordError::TooManyRecords(MAX_RECORDS))
        );
    }
}
