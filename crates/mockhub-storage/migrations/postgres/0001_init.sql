-- Cùng schema với migrations/sqlite (0001-0005 gộp lại). Thời gian lưu dạng chữ RFC 3339 UTC có mili giây,
-- giống SQLite, để hai backend trả cùng chuỗi.

CREATE TABLE dns_records (
    id         BIGSERIAL PRIMARY KEY,
    name       TEXT NOT NULL,
    kind       TEXT NOT NULL,
    value      TEXT NOT NULL,
    ttl        BIGINT NOT NULL DEFAULT 60,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX dns_records_name_idx ON dns_records (name);

CREATE TABLE dns_faults (
    id       BIGSERIAL PRIMARY KEY,
    name     TEXT NOT NULL,
    kind     TEXT,
    action   TEXT NOT NULL,
    delay_ms BIGINT NOT NULL DEFAULT 0,
    rate     BIGINT NOT NULL DEFAULT 100
);

CREATE TABLE mails (
    id            BIGSERIAL PRIMARY KEY,
    envelope_from TEXT NOT NULL,
    subject       TEXT NOT NULL,
    text_body     TEXT NOT NULL,
    html_body     TEXT,
    raw           BYTEA NOT NULL,
    received_at   TEXT NOT NULL
        DEFAULT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
);

CREATE TABLE mail_recipients (
    id      BIGSERIAL PRIMARY KEY,
    mail_id BIGINT NOT NULL REFERENCES mails (id) ON DELETE CASCADE,
    kind    TEXT NOT NULL,
    address TEXT NOT NULL
);
CREATE INDEX mail_recipients_mail_idx ON mail_recipients (mail_id);
CREATE INDEX mail_recipients_address_idx ON mail_recipients (lower(address));

CREATE TABLE dns_queries (
    id      BIGSERIAL PRIMARY KEY,
    time    TEXT NOT NULL
        DEFAULT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
    proto   TEXT NOT NULL,
    name    TEXT NOT NULL,
    kind    TEXT NOT NULL,
    rcode   TEXT NOT NULL,
    answers BIGINT NOT NULL,
    source  TEXT NOT NULL
);

-- `mailbox` là địa chỉ viết thường; `*` đọc mọi thư. Cờ không phân biệt hoa thường (index trên lower(flag)).
CREATE TABLE mailbox_flags (
    mailbox TEXT NOT NULL,
    mail_id BIGINT NOT NULL REFERENCES mails (id) ON DELETE CASCADE,
    flag    TEXT NOT NULL
);
CREATE UNIQUE INDEX mailbox_flags_key ON mailbox_flags (mailbox, mail_id, lower(flag));
CREATE INDEX mailbox_flags_mail_idx ON mailbox_flags (mail_id);

CREATE TABLE mailbox_hidden (
    mailbox TEXT NOT NULL,
    mail_id BIGINT NOT NULL REFERENCES mails (id) ON DELETE CASCADE,
    PRIMARY KEY (mailbox, mail_id)
);
CREATE INDEX mailbox_hidden_mail_idx ON mailbox_hidden (mail_id);

CREATE TABLE http_stubs (
    id       BIGSERIAL PRIMARY KEY,
    priority BIGINT NOT NULL DEFAULT 0,
    spec     TEXT NOT NULL,
    hits     BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE http_requests (
    id      BIGSERIAL PRIMARY KEY,
    time    TEXT NOT NULL
        DEFAULT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
    method  TEXT NOT NULL,
    url     TEXT NOT NULL,
    headers TEXT NOT NULL,
    body    TEXT NOT NULL,
    stub_id BIGINT,
    status  BIGINT NOT NULL
);

CREATE TABLE sms_messages (
    id          BIGSERIAL PRIMARY KEY,
    received_at TEXT NOT NULL
        DEFAULT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
    to_number   TEXT NOT NULL,
    from_number TEXT NOT NULL,
    body        TEXT NOT NULL
);
