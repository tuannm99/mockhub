-- Stub của HTTP mock: `spec` là JSON của NewStub; `hits` chọn response trong chuỗi.
CREATE TABLE http_stubs (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    priority INTEGER NOT NULL DEFAULT 0,
    spec     TEXT NOT NULL,
    hits     INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE http_requests (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    time    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    method  TEXT NOT NULL,
    url     TEXT NOT NULL,
    headers TEXT NOT NULL,
    body    TEXT NOT NULL,
    stub_id INTEGER,
    status  INTEGER NOT NULL
);

CREATE TABLE sms_messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    received_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    to_number   TEXT NOT NULL,
    from_number TEXT NOT NULL,
    body        TEXT NOT NULL
);
