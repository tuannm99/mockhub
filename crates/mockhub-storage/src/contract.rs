//! Bộ test chung: mọi backend phải qua cùng các kiểm tra này. SQLite chạy luôn (in-memory); Postgres
//! chạy khi có `MOCKHUB_TEST_POSTGRES_URL` (CI đặt sẵn), mỗi test một schema riêng rồi xoá.
use std::sync::Arc;

use mockhub_core::domain::{
    dns::{DEFAULT_TTL, FaultAction, NewDnsFault, NewDnsQuery, NewDnsRecord},
    http::{NewRecordedRequest, NewStub},
    mail::NewMail,
    sms::NewSms,
};

use crate::Storage;

fn record(name: &str, kind: &str, value: &str) -> NewDnsRecord {
    NewDnsRecord {
        name: name.into(),
        kind: kind.into(),
        value: value.into(),
        ttl: None,
    }
}

async fn dns_records(s: Arc<dyn Storage>) {
    assert!(s.list_dns_records().await.unwrap().is_empty());
    let a = s
        .create_dns_record(record("app.test", "A", "127.0.0.1"))
        .await
        .unwrap();
    assert_eq!(a.ttl, DEFAULT_TTL);
    let b = s
        .create_dns_record(NewDnsRecord {
            ttl: Some(u32::MAX >> 1),
            ..record("www.app.test", "CNAME", "app.test")
        })
        .await
        .unwrap();
    assert!(b.id > a.id);
    assert_eq!(b.ttl, u32::MAX >> 1);
    assert_eq!(
        s.list_dns_records().await.unwrap(),
        vec![a.clone(), b.clone()]
    );
    assert!(s.delete_dns_record(a.id).await.unwrap());
    assert!(
        !s.delete_dns_record(a.id).await.unwrap(),
        "a second delete is not an error"
    );
    assert_eq!(s.list_dns_records().await.unwrap(), vec![b]);
    assert_eq!(
        s.delete_dns_records_named("www.app.test", Some("A"))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        s.delete_dns_records_named("WWW.app.test", None)
            .await
            .unwrap(),
        0,
        "names compare as stored"
    );
    assert_eq!(
        s.delete_dns_records_named("www.app.test", None)
            .await
            .unwrap(),
        1
    );
    s.create_dns_record(record("x.test", "A", "1.1.1.1"))
        .await
        .unwrap();
    s.clear_dns_records().await.unwrap();
    assert!(s.list_dns_records().await.unwrap().is_empty());
}

async fn dns_faults(s: Arc<dyn Storage>) {
    let f = s
        .create_dns_fault(NewDnsFault {
            name: "slow.test".into(),
            kind: None,
            action: FaultAction::Delay,
            delay_ms: 1500,
            rate: 30,
        })
        .await
        .unwrap();
    assert_eq!(
        (f.kind.as_deref(), f.action, f.delay_ms, f.rate),
        (None, FaultAction::Delay, 1500, 30)
    );
    let g = s
        .create_dns_fault(NewDnsFault {
            name: "bad.test".into(),
            kind: Some("A".into()),
            action: FaultAction::Servfail,
            delay_ms: 0,
            rate: 100,
        })
        .await
        .unwrap();
    assert_eq!(s.list_dns_faults().await.unwrap(), vec![f.clone(), g]);
    assert!(s.delete_dns_fault(f.id).await.unwrap());
    assert!(!s.delete_dns_fault(f.id).await.unwrap());
    s.clear_dns_faults().await.unwrap();
    assert!(s.list_dns_faults().await.unwrap().is_empty());
}

async fn mails(s: Arc<dyn Storage>) {
    let mail = |n: u32| NewMail {
        from: "app@mock.test".into(),
        to: vec![format!("to{n}@mock.test")],
        cc: vec![format!("cc{n}@mock.test")],
        bcc: vec![format!("Hidden{n}@mock.test")],
        subject: format!("s{n}"),
        text: "hello".into(),
        html: Some("<p>hello</p>".into()),
        raw: vec![0xff, b'r', b'a', b'w', n as u8],
    };
    for n in 1..=3 {
        s.save_mail(mail(n), 2).await.unwrap();
    }
    let all = s.list_mails(None, 10).await.unwrap();
    assert_eq!(
        all.iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(),
        ["s3", "s2"],
        "keeps the newest"
    );
    assert_eq!(s.list_mails(None, 1).await.unwrap().len(), 1);
    let hidden = s.list_mails(Some("hidden2@MOCK.test"), 10).await.unwrap();
    assert_eq!(hidden.len(), 1);
    let m = &hidden[0];
    assert_eq!(m.to, ["to2@mock.test"]);
    assert_eq!(m.cc, ["cc2@mock.test"]);
    assert_eq!(m.bcc, ["Hidden2@mock.test"]);
    assert_eq!(m.html.as_deref(), Some("<p>hello</p>"));
    assert!(m.received_at.ends_with('Z'), "{}", m.received_at);
    assert_eq!(m.received_at.len(), "2026-12-25T10:00:00.000Z".len());
    assert_eq!(
        s.get_mail_raw(m.id).await.unwrap(),
        Some(vec![0xff, b'r', b'a', b'w', 2]),
        "raw bytes survive"
    );
    assert_eq!(s.get_mail(m.id).await.unwrap().unwrap().subject, "s2");
    assert!(s.get_mail(999_999).await.unwrap().is_none());
    assert!(s.get_mail_raw(999_999).await.unwrap().is_none());
    assert!(s.delete_mail(m.id).await.unwrap());
    assert!(!s.delete_mail(m.id).await.unwrap());
    s.clear_mails().await.unwrap();
    assert!(s.list_mails(None, 10).await.unwrap().is_empty());
}

async fn mailboxes(s: Arc<dyn Storage>) {
    assert_eq!(s.next_mail_id().await.unwrap(), 1);
    let mail = NewMail {
        to: vec!["Bob@mock.test".into()],
        bcc: vec!["eve@mock.test".into()],
        raw: b"12345".to_vec(),
        ..Default::default()
    };
    let id = s.save_mail(mail, 10).await.unwrap().id;
    assert_eq!(s.next_mail_id().await.unwrap(), id + 1);
    s.set_mailbox_flag("BOB@mock.test", id, "\\Seen", true)
        .await
        .unwrap();
    s.set_mailbox_flag("bob@mock.test", id, "\\seen", true)
        .await
        .unwrap();
    s.set_mailbox_flag("bob@mock.test", id, "\\Flagged", true)
        .await
        .unwrap();
    s.set_mailbox_flag("bob@mock.test", 999, "\\Seen", true)
        .await
        .unwrap();
    let bob = s.list_mailbox("bob@mock.test").await.unwrap();
    assert_eq!((bob[0].size, bob[0].flags.len()), (5, 2));
    assert_eq!(
        s.mailbox_flags("bob@mock.test", id).await.unwrap(),
        ["\\Flagged", "\\Seen"]
    );
    assert_eq!(
        s.mails_flagged("bob@mock.test", "\\SEEN").await.unwrap(),
        [id]
    );
    s.set_mailbox_flag("bob@mock.test", id, "\\SEEN", false)
        .await
        .unwrap();
    assert_eq!(
        s.mailbox_flags("bob@mock.test", id).await.unwrap(),
        ["\\Flagged"]
    );
    assert!(
        s.list_mailbox("eve@mock.test").await.unwrap()[0]
            .flags
            .is_empty()
    );
    assert!(s.list_mailbox("nobody@mock.test").await.unwrap().is_empty());
    s.hide_from_mailbox("bob@mock.test", &[id, 999])
        .await
        .unwrap();
    s.hide_from_mailbox("bob@mock.test", &[id]).await.unwrap();
    assert!(s.list_mailbox("bob@mock.test").await.unwrap().is_empty());
    assert_eq!(s.list_mailbox("*").await.unwrap().len(), 1);
    assert_eq!(s.list_mails(None, 10).await.unwrap().len(), 1);
    s.clear_mails().await.unwrap();
    assert_eq!(
        s.next_mail_id().await.unwrap(),
        id + 1,
        "ids are not reused"
    );
}

async fn query_log(s: Arc<dyn Storage>) {
    for n in 1..=4 {
        let entry = NewDnsQuery {
            proto: "udp".into(),
            name: format!("n{n}.test"),
            kind: "A".into(),
            rcode: "NOERROR".into(),
            answers: n,
            source: "mock".into(),
        };
        s.log_dns_query(entry, 2).await.unwrap();
    }
    let got = s.list_dns_queries(10).await.unwrap();
    let names: Vec<_> = got.iter().map(|q| q.entry.name.as_str()).collect();
    assert_eq!(names, ["n4.test", "n3.test"]);
    assert_eq!(got[0].entry.answers, 4);
    assert!(got[0].time.ends_with('Z'));
    s.clear_dns_queries().await.unwrap();
    assert!(s.list_dns_queries(10).await.unwrap().is_empty());
}

fn stub(name: &str, priority: i32) -> NewStub {
    NewStub {
        name: name.into(),
        priority,
        ..NewStub::default()
    }
}

async fn stubs(s: Arc<dyn Storage>) {
    let low = s.create_stub(stub("low", -1)).await.unwrap();
    let first = s.create_stub(stub("first", 0)).await.unwrap();
    let second = s.create_stub(stub("second", 0)).await.unwrap();
    let high = s.create_stub(stub("high", 5)).await.unwrap();
    let order: Vec<_> = s
        .list_stubs()
        .await
        .unwrap()
        .into_iter()
        .map(|x| x.spec.name)
        .collect();
    assert_eq!(order, ["high", "second", "first", "low"]);

    assert_eq!(s.hit_stub(first.id).await.unwrap(), Some(0));
    assert_eq!(s.hit_stub(first.id).await.unwrap(), Some(1));
    assert_eq!(s.hit_stub(999_999).await.unwrap(), None);
    let updated = s
        .update_stub(first.id, stub("first again", 9))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((updated.hits, updated.spec.priority), (0, 9));
    assert_eq!(
        s.list_stubs().await.unwrap()[0].id,
        first.id,
        "priority moved"
    );
    assert!(
        s.update_stub(999_999, stub("x", 0))
            .await
            .unwrap()
            .is_none()
    );
    s.hit_stub(second.id).await.unwrap();
    s.reset_stub_hits().await.unwrap();
    assert!(s.list_stubs().await.unwrap().iter().all(|x| x.hits == 0));
    assert!(s.delete_stub(low.id).await.unwrap());
    assert!(!s.delete_stub(low.id).await.unwrap());
    assert_eq!(s.list_stubs().await.unwrap().len(), 3);
    let _ = high;
    s.clear_stubs().await.unwrap();
    assert!(s.list_stubs().await.unwrap().is_empty());
}

async fn requests(s: Arc<dyn Storage>) {
    for n in 1..=3 {
        let saved = s
            .record_request(
                NewRecordedRequest {
                    method: "POST".into(),
                    url: format!("/r/{n}?q=1"),
                    headers: [("x-n".to_owned(), n.to_string())].into(),
                    body: "{\"a\":1}".into(),
                    stub_id: (n != 2).then_some(n),
                    status: if n == 2 { 404 } else { 200 },
                },
                2,
            )
            .await
            .unwrap();
        assert!(saved.time.ends_with('Z'));
    }
    let got = s.list_requests(10).await.unwrap();
    let urls: Vec<_> = got.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(urls, ["/r/3?q=1", "/r/2?q=1"]);
    assert_eq!(got[0].headers["x-n"], "3");
    assert_eq!((got[1].stub_id, got[1].status), (None, 404));
    assert_eq!(s.list_requests(1).await.unwrap().len(), 1);
    s.clear_requests().await.unwrap();
    assert!(s.list_requests(10).await.unwrap().is_empty());
}

async fn sms(s: Arc<dyn Storage>) {
    for n in 1..=3 {
        s.save_sms(
            NewSms {
                to: format!("+8490000000{n}"),
                from: "shop".into(),
                body: format!("code {n}"),
            },
            2,
        )
        .await
        .unwrap();
    }
    let got = s.list_sms(10).await.unwrap();
    let bodies: Vec<_> = got.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, ["code 3", "code 2"]);
    assert!(got[0].received_at.ends_with('Z'));
    assert!(s.delete_sms(got[0].id).await.unwrap());
    assert!(!s.delete_sms(got[0].id).await.unwrap());
    s.clear_sms().await.unwrap();
    assert!(s.list_sms(10).await.unwrap().is_empty());
}

/// Storage cho một test, và việc dọn sau test (schema Postgres).
struct Backend {
    storage: Arc<dyn Storage>,
    schema: Option<String>,
}

impl Backend {
    async fn finish(self) {
        drop(self.storage);
        let (Some(schema), Ok(url)) = (self.schema, std::env::var("MOCKHUB_TEST_POSTGRES_URL"))
        else {
            return;
        };
        let admin = sqlx::PgPool::connect(&url).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
    }
}

async fn sqlite() -> Option<Backend> {
    Some(Backend {
        storage: crate::connect("sqlite::memory:").await.unwrap(),
        schema: None,
    })
}

/// Một schema mới trong DB của `MOCKHUB_TEST_POSTGRES_URL`; `None` (bỏ qua) khi biến không đặt.
async fn postgres() -> Option<Backend> {
    use sqlx::postgres::PgConnectOptions;
    let url = std::env::var("MOCKHUB_TEST_POSTGRES_URL")
        .ok()
        .filter(|u| !u.is_empty())?;
    let schema = format!("mockhub_test_{}", uuid::Uuid::new_v4().simple());
    let admin = sqlx::PgPool::connect(&url)
        .await
        .expect("MOCKHUB_TEST_POSTGRES_URL is set but Postgres is unreachable");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let opts: PgConnectOptions = url.parse().unwrap();
    let opts = opts.options([("search_path", schema.as_str())]);
    let storage = crate::postgres::PostgresStorage::connect_with(opts)
        .await
        .unwrap();
    Some(Backend {
        storage: Arc::new(storage),
        schema: Some(schema),
    })
}

macro_rules! backend_tests {
    ($backend:ident: $($case:ident),* $(,)?) => {
        mod $backend {
            $(
                #[tokio::test]
                async fn $case() {
                    let Some(backend) = super::$backend().await else {
                        eprintln!("skipped: MOCKHUB_TEST_POSTGRES_URL not set");
                        return;
                    };
                    super::$case(backend.storage.clone()).await;
                    backend.finish().await;
                }
            )*
        }
    };
}

backend_tests!(sqlite: dns_records, dns_faults, mails, mailboxes, query_log, stubs, requests, sms);
backend_tests!(postgres: dns_records, dns_faults, mails, mailboxes, query_log, stubs, requests, sms);
