# mockhub

Mock hub: mail (SMTP/IMAP/POP3), DNS, SMS và HTTP mock cho dev/test.

## Kiến trúc

Một binary `mockhub` (`apps/mockhub-server`) chạy nhiều service trong cùng process (mỗi service là một task tokio;
một service chết thì cả process dừng để container restart). Mỗi service là một crate riêng, dùng chung `core` và `storage`.

### Các crate

| Crate (`crates/`)  | Vai trò                                                                                                                | Trạng thái                                                              |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `mockhub-core`     | Config (`config/default.toml` + env), lỗi chung, **kiểu domain thuần** (`domain::dns`...), events. Không phụ thuộc DB/HTTP. | Dùng                                                                    |
| `mockhub-storage`  | **Trait** truy cập dữ liệu (`DnsRecordRepo`, `DnsFaultRepo`, `MailRepo`, gộp thành `Storage`) + backend SQLite (mặc định) và Postgres + migration. Xem mục "Storage". | Dùng (DNS, mail, stub, SMS) |
| `mockhub-web`      | Web UI **và** API của UI: Dioxus fullstack, **CSR** (client tự dựng trang; server chỉ phát `index.html`), server function trong `api.rs`. Xem mục "Web UI".           | Dùng                                                                    |
| `mockhub-mail`     | SMTP (nhận) + IMAP/POP3 (đọc); lưu người nhận To/CC/BCC và nguyên văn. Xem mục "Mail".                              | **Dùng được** |
| `mockhub-dns` | DNS mock UDP+TCP: record theo cú pháp zone file, CNAME, wildcard, NODATA/NXDOMAIN, tình huống lỗi, forward tùy chọn, log truy vấn. Dùng `hickory-proto`. | **Dùng được** |
| `mockhub-sms` | SMS mock: nhận tin qua HTTP (JSON hoặc tương thích Twilio), kiểm tra số E.164, giữ `sms.capacity` tin. | **Dùng được** |
| `mockhub-http` | HTTP mock kiểu WireMock: stub (khớp method/path/query/header/body), chuỗi response, template, độ trễ, `timeout`, callback, nhật ký request. Xem mục "HTTP mock". | **Dùng được** |
| `mockhub-api` | REST cho script/test (`/v1/...`), DoH (`/resolve`, `/dns-query`), middleware xác thực. Cổng riêng. UI **không** gọi nó. Xem mục "REST API". | Dùng (DNS, mail, stub, SMS) |

`apps/mockhub-server` là điểm lắp ráp: parse CLI (`all|web|mail|dns|sms|http|api`), nạp config, mở storage một lần, khởi chạy các service.

### Phụ thuộc giữa các crate

```
                    mockhub-server (apps/)         <- binary duy nhất, lắp ráp mọi thứ
        ┌────────────┬────────┴───┬────────────┐
   mockhub-web  mockhub-mail  mockhub-dns  mockhub-sms        (mockhub-api dùng mockhub-dns để trả `/resolve`)
        │            └────────────┴────────────┘
        │                         │
        └───────────────┬─────────┘
                  mockhub-storage   ← trait Storage + backend (sqlite)
                        │
                   mockhub-core     ← config, errors, domain
```

Quy tắc: mũi tên chỉ đi xuống. `core` không biết ai; service crate không biết SQLite/Postgres (chỉ thấy
`Arc<dyn Storage>`); `mockhub-web` chỉ kéo `storage`/`core` ở phía server (feature `server`), không vào wasm.

### Luồng một request (web)

```
Trình duyệt ──GET /dns──▶ mockhub web (axum) ──▶ index.html (khung rỗng + link /app.css + wasm), không render trang
Trình duyệt tải wasm ──▶ chạy App, dựng thanh bên và trang ngay; mỗi trang gọi server function để lấy dữ liệu
Bấm "Thêm"  ──POST /api/dns/records (JSON)──▶ server function add_dns_record() ──▶ Storage ──▶ SQLite
```

- **CSR thay SSR** (2026-12): trang là công cụ nội bộ sau đăng nhập, không cần SEO hay HTML có sẵn dữ liệu; SSR + hydrate
  làm trang chớp trắng và lệch DOM khi wasm cũ gặp server mới. Giờ thanh bên không bao giờ biến mất khi đổi trang,
  trang hiện chỗ chờ đến khi có dữ liệu đầu tiên rồi tự làm mới mỗi 10 giây (tạm dừng khi tab ẩn, đọc ngay khi tab hiện lại).
- Dữ liệu và thao tác ghi vẫn đi qua **server function** trong `mockhub-web/src/api.rs` (Dioxus tự đăng ký route `/api/...`,
  JSON, type request/response dùng chung hai phía) nên **không cần crate API riêng cho UI**.
- Mock service (SMTP/IMAP/DNS/SMS) nghe cổng riêng của chúng (xem bảng cổng ở mục "Cấu hình"), không đi qua web.
- `mockhub-api` chỉ đáng làm khi cần REST công khai ổn định cho bên ngoài; endpoint của UI có thể đổi theo UI nên
  không nên coi là contract.

### Thêm một tính năng dữ liệu mới (ví dụ: lưu mail nhận được)

1. Kiểu domain mới trong `mockhub-core::domain`.
2. Trait `XxxRepo` trong `mockhub-storage::repo` (thêm vào supertrait của `Storage`) + implement SQLite + migration.
3. Service (`mockhub-mail`...) nhận `Arc<dyn Storage>` và ghi/đọc qua trait.
4. Muốn hiện trên UI: thêm server function vào `mockhub-web/src/api.rs` + trang/component; style xem mục "Style".

## Build & chạy

Yêu cầu: Rust stable (>= 1.85, edition 2024); Docker nếu chạy bằng container.

Toàn bộ chạy trong **một binary** `mockhub` (package `mockhub-server`):

```sh
cargo build --release -p mockhub-server   # -> target/release/mockhub
cargo run -p mockhub-server               # = `mockhub all`: web + các service đang enabled
cargo run -p mockhub-server -- web        # chỉ web (cũng có: mail | dns | sms | api)
cargo run -p mockhub-server -- -c path/to/config.toml all

cargo test --workspace                    # gồm test chạy cả binary trên cổng trống (apps/mockhub-server/tests)
cargo clippy --workspace --all-targets
cargo fmt --all
MOCKHUB_LOG_FORMAT=json cargo run -p mockhub-server   # log một dòng JSON mỗi sự kiện (mặc định: dạng đọc)
```

### Web UI (Dioxus fullstack, CSR)

`crates/mockhub-web` là một crate Dioxus 0.7 dùng cho cả hai phía (feature `web` = client wasm,
`server` = server functions; `dx` tự chọn). `mockhub web` chỉ phát `index.html` cho mọi đường dẫn trang (không `/api`,
`/assets`, `/mail/.../attachments` hay file có đuôi); client wasm tự dựng trang. API gọi bằng _server function_ trong `src/api.rs` (`#[get]`/`#[post]`,
xuất ra `/api/...` JSON, type dùng chung hai phía). Mẫu hoàn chỉnh: trang DNS (`pages/mod.rs`) + `api.rs`.

#### Cần cài gì

| Việc                                      | Cần                                                                                                        |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Chạy server / build client / build Docker | Rust, `rustup target add wasm32-unknown-unknown`, `dx` (bên dưới). **Không cần Node.**                      |
| Sửa style (thêm/đổi class trong `rsx!`)   | Thêm Node + npm (chỉ để build CSS), rồi chạy `npm ci` một lần trong `crates/mockhub-web`.                  |

```sh
scripts/web-tools.sh install   # target wasm32, dx và wasm-bindgen đúng phiên bản trong Cargo.lock, từ crates.io
sudo apt install binaryen      # wasm-opt (macOS: brew install binaryen)
export NO_DOWNLOADS=1          # dx dùng công cụ trong PATH, không tự tải từ GitHub
```

Mạng private: mọi thứ cài từ crates.io (cargo), gói hệ điều hành và, chỉ khi sửa style, npm registry. Không có CDN
lúc chạy hay lúc build. Không đặt `NO_DOWNLOADS` thì `dx` tự tải `wasm-bindgen`/`wasm-opt` từ GitHub ở lần build đầu.
Image Docker làm đúng như trên. Nâng `dioxus` trong `Cargo.lock` thì chạy lại `scripts/web-tools.sh install` (và sửa
`ESBUILD_PINNED` trong script nếu `dx` mới ghim bản esbuild khác). `binaryen` của distro quá cũ so với wasm của Rust
mới thì `dx` báo lỗi `wasm-opt` và giữ file wasm chưa tối ưu: trang vẫn chạy, file lớn hơn (khoảng 2,8 MB).

#### Chạy

```sh
# 1) Build client (wasm + file tĩnh) -> target/dx/mockhub-web/release/web/public
cd crates/mockhub-web && dx build --release --platform web && cd ../..

# 2) Chạy server. Tự tìm thư mục public ở bước 1 (xem "Thứ tự tìm client" bên dưới)
cargo run -p mockhub-server -- web      # hoặc không có `web` để chạy cả mail/dns/sms

# Dev UI có hot reload (server dioxus độc lập :8080 mặc định của dx, không đọc config, không chạy mail/dns/sms)
dx serve -p mockhub-web                 # chạy từ gốc repo; nếu dx không tự nhận fullstack thì thêm --fullstack
```

- **`dx serve` vs `mockhub-server`**: `dx serve` chỉ chạy web (build lại cả client wasm lẫn server, hot reload).
  `mockhub-server` chạy thêm SMTP/IMAP/DNS/SMS nhưng **chỉ phục vụ client đã `dx build` sẵn**.
- **Sửa code `mockhub-web` rồi chạy `cargo run -p mockhub-server` mà quên `dx build` lại** thì trình duyệt chạy wasm cũ (và `index.html` cũ,
  vì server đọc nó lúc khởi động). Dev UI cứ dùng `dx serve`; muốn chạy server thật thì `dx build` lại client rồi khởi
  động lại server. Lưu ý server ưu tiên thư mục `release` hơn `debug`, bản cũ có thể che bản mới.
- `dx serve` không qua `mockhub-server` nên tự mở DB: mặc định `data/mockhub.db` ở **gốc repo** (không phụ thuộc cwd),
  override bằng `MOCKHUB__DATABASE__URL`.

Thứ tự tìm client (thư mục `public`): biến `DIOXUS_PUBLIC_PATH` → `<thư mục chứa exe>/public` (Docker) →
`target/dx/mockhub-web/{release,debug}/web/public` (chạy từ gốc repo). Không thấy thì `mockhub all` bỏ qua web
(mail/dns/sms vẫn chạy) và `mockhub web` báo lỗi kèm hướng dẫn.

Trang đã nối dữ liệu thật: Home (địa chỉ để cắm app), **Mail** (lọc, đã đọc/chưa đọc, HTML trong `iframe sandbox`,
văn bản, bản gốc, header, link, file đính kèm tải về được, xoá một thư hoặc xoá hết), **DNS** (record, lỗi giả lập có
tỉ lệ, tra thử, log truy vấn), **SMS** và **HTTP mock** (thêm stub bằng form theo ô hoặc JSON, nhật ký request). Tất cả tự làm mới
mỗi 10 giây (`src/live.rs`).
Dữ liệu đi qua server function trong `api.rs` và lưu qua `mockhub-storage` (xem mục "Storage").

#### Style (Tailwind v4 + DaisyUI v5)

- Viết class thẳng trong `rsx!`: `class: "flex gap-2 btn btn-primary"` (utility của Tailwind + component của
  [DaisyUI](https://daisyui.com/components)). Component bọc sẵn ở `src/components/mod.rs`.
- Tailwind sinh CSS từ `styles/input.css`, quét `src/**/*.rs`, **chỉ giữ class thật sự có trong code**.
  Kết quả là `crates/mockhub-web/public/app.css` — **file sinh ra nhưng được commit** để máy build không cần Node.
  `dx` copy cả thư mục `public/` vào gốc output nên trang gọi `/app.css`.
- **Mỗi khi thêm/đổi class trong code Rust, phải build lại và commit `app.css`** (quên thì class mới không có style):

```sh
cd crates/mockhub-web
npm ci                # lần đầu (Tailwind + DaisyUI, xem package.json / package-lock.json)
npm run css           # sinh lại public/app.css
npm run css:watch     # dev: tự sinh lại khi sửa code (terminal riêng, chạy cùng `dx serve`)
npm run css:check     # kiểm tra app.css đã khớp code chưa (thoát lỗi nếu cũ) — dùng trước khi commit/CI
```

- Đổi theme/màu: sửa `themes:` trong `styles/input.css` (xem danh sách theme của DaisyUI) rồi `npm run css`.
  Theme đang bật: `light` (mặc định) và `dark` (theo hệ điều hành).
- Không dùng macro `asset!()` cho CSS: server build bằng `cargo` không được `dx` xử lý hậu kỳ nên đường dẫn
  trong HTML sẽ sai. File trong `public/` có đường dẫn cố định (`/app.css`) nên không bị lỗi này.

### Storage (SQLite mặc định, Postgres tuỳ chọn)

Mặc định dùng **SQLite** (`database.url = "sqlite://data/mockhub.db"`, file + thư mục cha tự tạo, migration tự chạy lúc
khởi động; `data/` đã gitignore). Dạng URL: `sqlite://data/x.db` (tương đối), `sqlite:///data/x.db` (tuyệt đối),
`sqlite::memory:` (mất khi tắt, tiện cho test). Override bằng env `MOCKHUB__DATABASE__URL`.

**Postgres** (`postgres://user:pass@host:5432/db`): cho hub dùng chung có sẵn DB, hay nhiều instance trỏ chung một DB.
DB phải tạo trước; bảng tạo bằng migration lúc khởi động (`migrations/postgres/`, có khoá nên nhiều instance khởi động
cùng lúc vẫn ổn). Muốn dùng schema riêng: thêm `?options=-c%20search_path%3Dmockhub` vào url. Mật khẩu trong url không
được ghi ra log. Dữ liệu không tự chuyển giữa SQLite và Postgres.

Code ngoài `crates/mockhub-storage` **chỉ biết trait**, không biết backend:

```
mockhub-core::domain     kiểu domain thuần (DnsRecord, NewDnsRecord...)
mockhub-storage::repo    trait DnsRecordRepo, ... gộp thành `trait Storage`; caller dùng `Arc<dyn Storage>`
mockhub-storage::sqlite  backend mặc định (sqlx, migration ở migrations/sqlite/)
mockhub-storage::postgres  backend Postgres (migration ở migrations/postgres/)
mockhub-storage::connect(url)  chọn backend theo scheme (`sqlite:`, `postgres://`; scheme khác -> lỗi rõ ràng)
```

- Lỗi dùng `StorageError` (không lộ kiểu của sqlx) nên đổi backend không đụng caller.
- **Thêm dữ liệu mới**: kiểu domain trong `core` → trait `XxxRepo` trong `repo.rs` (thêm vào supertrait của `Storage`)
  → implement cho **cả hai** backend + migration mới ở cả `migrations/sqlite/` và `migrations/postgres/` → thêm
  kiểm tra vào bộ test chung `src/contract.rs`.
- Test: `cargo test -p mockhub-storage` chạy bộ test chung trên SQLite in-memory; đặt
  `MOCKHUB_TEST_POSTGRES_URL=postgres://...` để chạy cả trên Postgres (mỗi test một schema riêng, xoá sau khi xong).
  CI chạy cả hai.
- Docker: DB ở `/data/mockhub.db`, `docker compose` mount volume `mockhub-data` nên dữ liệu giữ qua các lần chạy.

### Cấu hình

`config/default.toml` (đổi đường dẫn bằng `-c` hoặc `MOCKHUB_CONFIG`). Mọi key override được bằng env
`MOCKHUB__<SECTION>__<KEY>`, ví dụ `MOCKHUB__SERVER__PORT=9000`, `MOCKHUB__DNS__ENABLED=false`.
Log: `RUST_LOG=debug`.

| Service     | Port mặc định |
| ----------- | ------------- |
| web         | 8686          |
| smtp        | 2525          |
| imap / pop3 | 1143 / 1110 (`0` = tắt) |
| sms api     | 8081          |
| http mock   | 8082          |
| dns         | 5353/udp+tcp  |
| REST + DoH  | 8053          |

Trên máy dev, cổng 5353 thường bị mDNS chiếm: đặt `MOCKHUB__DNS__PORT=15353`.

### REST API

Cổng `[api]`, không cần build client web. Nghe trên `server.host` (mặc định `0.0.0.0`) và **mặc định không xác thực**:
chạy chung thì đặt admin token (mục "Xác thực"); muốn giới hạn ở một máy thì đặt `MOCKHUB__SERVER__HOST=127.0.0.1`
(khi đó container khác không gọi vào được). Thành công trả `{"data": ...}`, lỗi trả `{"error": {"code", "message"}}`.

| Method + path | Việc |
|---|---|
| `GET /resolve?name=&type=` | DNS-over-HTTPS dạng JSON như dns.google (`type`: tên hoặc số, mặc định `A`) |
| `GET /dns-query?dns=`, `POST /dns-query` | DNS-over-HTTPS dạng wire (RFC 8484, `application/dns-message`) |
| `GET /v1/dns/queries?limit=`, `DELETE /v1/dns/queries` | log truy vấn (500 dòng gần nhất, mới nhất trước): `time, proto, name, type, rcode, answers, source` |
| `GET /v1/dns/records` | liệt kê record |
| `POST /v1/dns/records` | thêm `{name, type, value, ttl?, replace?}`; `replace` thay mọi record cùng tên + loại |
| `DELETE /v1/dns/records?name=&type=` / `/v1/dns/records/{id}` | xoá |
| `GET/POST /v1/dns/faults`, `DELETE /v1/dns/faults[/{id}]` | `{name, kind?, action, delayMs?, rate?}`; `action`: `servfail`, `refused`, `nxdomain`, `formerr`, `notimp`, `timeout`, `delay`, `truncate` (qua UDP: cờ TC, không câu trả lời, client hỏi lại bằng TCP), `malformed` (gói trả lời hỏng cú pháp, giữ ID); `delay` cần `delayMs` 1-60000, action khác không được có `delayMs`; `rate` 1-100 (% truy vấn bị áp lỗi, mặc định 100); một tên + loại chỉ có một fault |
| `GET /v1/mail/messages?to=&limit=` | thư, mới nhất trước; `to` khớp mọi người nhận (cả CC/BCC) |
| `GET /v1/mail/messages/latest?to=` / `/{id}` | một thư (`404` khi chưa có) |
| `DELETE /v1/mail/messages` | xoá thư |
| `GET /v1/mail/messages/{id}/attachments`, `/attachments/{index}` | liệt kê / tải file đính kèm (luôn `attachment`, `nosniff`, CSP `sandbox`) |
| `DELETE /v1/mail/messages/{id}` | xoá một thư |
| `GET/POST/PUT/DELETE /v1/stubs`, `GET/PUT/DELETE /v1/stubs/{id}`, `POST /v1/stubs/reset-hits` | stub của HTTP mock (mục dưới); `POST` nhận một stub hoặc mảng, `PUT` mảng thay toàn bộ |
| `GET/DELETE /v1/http/requests?limit=&stubId=&unmatched=&method=&path=` | nhật ký request tới cổng HTTP mock |
| `GET/DELETE /v1/sms/messages?limit=`, `DELETE /v1/sms/messages/{id}` | SMS đã nhận |
| `DELETE /v1/reset` | xoá record, fault, log truy vấn, thư, stub, nhật ký request và SMS |

```sh
curl -XPOST localhost:8053/v1/dns/records -H 'content-type: application/json' \
  -d '{"name":"_waf-verify.shop.test","type":"TXT","value":"token-123","replace":true}'
dig @127.0.0.1 -p 15353 _waf-verify.shop.test TXT
curl 'localhost:8053/v1/mail/messages/latest?to=bob@mock.test'
```

DNS: tên không phân biệt hoa thường; CNAME được đi theo và trả cả chuỗi (vòng lặp trả `SERVFAIL`); wildcard chỉ phủ
tên không tồn tại; tên có nhưng không có loại được hỏi trả rỗng (`NOERROR`); tên lạ trả `NXDOMAIN`, trừ khi đặt
`dns.upstream` (`MOCKHUB__DNS__UPSTREAM=1.1.1.1:53`): khi đó tên mock không sở hữu, kể cả đích của CNAME đi ra ngoài
mock, được hỏi resolver thật (không cache; resolver im lặng thì `SERVFAIL`). Instance có upstream và mở ra ngoài là
một **open resolver**: chỉ để trong mạng tin cậy. `proto` trong log: `udp`, `tcp`, `doh`, `doh-json`, `ui`; `source`:
`mock`, `upstream`, `fault`, `none`.
Câu trả lời không vừa gói UDP thì bật cờ TC để client hỏi lại qua TCP. `dns.seed_file` (vd
`config/seed.example.json`) nạp record khi DB chưa có record nào.

SMTP: không TLS, nhận mọi địa chỉ, `AUTH PLAIN/LOGIN` nhận mọi tài khoản, tối đa 10 MiB một thư, giữ
`mail.capacity` thư mới nhất (500). BCC được suy ra từ phong bì (`RCPT TO` không có ở header `To`/`Cc`).

### Mail: đọc qua IMAP / POP3

Không TLS (trong client chọn "không mã hoá"). Mỗi địa chỉ nhận là một hộp thư, không cần khai báo: đăng nhập bằng
chính địa chỉ đó, mật khẩu bất kỳ (có admin token thì mật khẩu phải là token). User `*` đọc mọi thư. Đã đọc, cờ và
xoá là trạng thái riêng của từng hộp (lưu trong DB): REST, web UI và hộp khác vẫn thấy thư.

- IMAP4rev1: `CAPABILITY, LOGIN, AUTHENTICATE PLAIN, NAMESPACE, LIST, LSUB, STATUS, SELECT, EXAMINE, FETCH, SEARCH,
  STORE, EXPUNGE, CLOSE, UNSELECT, IDLE` và dạng `UID`. Thư mới báo `EXISTS` ở `NOOP`/`IDLE`. Chỉ có `INBOX`; không
  `APPEND`/`COPY`; không nhận literal `{n}` từ client; `BODYSTRUCTURE` và `BODY[1.2]`, `BODY[2.MIME]` đi theo cây MIME thật (multipart lồng
  nhau, file đính kèm, base64), nên client tải từng phần thấy đủ HTML và file. `UIDVALIDITY` đổi mỗi lần
  khởi động lại, nên client sẽ đồng bộ lại.
- POP3: `USER, PASS, STAT, LIST, UIDL, RETR, TOP, DELE, RSET, NOOP, CAPA, QUIT` (xoá có hiệu lực khi `QUIT`).

### Xác thực (instance dùng chung)

Mặc định mở hoàn toàn. Đặt `auth.admin_token` (env `MOCKHUB__AUTH__ADMIN_TOKEN`; docker compose: `MOCKHUB_ADMIN_TOKEN`):

| Đường vào | Khi có token |
|---|---|
| REST `/v1/*` | `Authorization: Bearer <token>`, không thì `401` |
| Web UI (trang, server function, file tĩnh) | HTTP Basic: tên bất kỳ, mật khẩu = token; request ghi từ origin khác bị `403` |
| IMAP, POP3 | mật khẩu = token |
| DNS, `/resolve`, `/dns-query`, `/health` | vẫn mở, như một resolver |
| SMTP | vẫn mở (chỉ nhận thư); SMS còn là khung |

Không giao thức nào có TLS, nên token đi dạng văn bản: ra ngoài mạng tin cậy thì đặt sau proxy/VPN có TLS. Proxy trước
web UI phải giữ nguyên header `Host`, nếu không thao tác ghi bị coi là cross-site. Không giới hạn số lần thử: dùng
token ngẫu nhiên dài (vd `openssl rand -hex 32`). `dx serve` (dev) không có xác thực.

### Docker

Image build bằng `cargo` + `dx` (client wasm), **không cần Node** vì `public/app.css` đã commit. Image runtime
`debian:trixie-slim` (glibc phải khớp image build `rust:1`), client nằm ở `/app/public` và `DIOXUS_PUBLIC_PATH` đã đặt sẵn.

```sh
docker compose up --build          # mockhub (SQLite trong volume `mockhub-data`)
docker build -t mockhub . && docker run --rm -p 8686:8686 -p 2525:2525 -p 1143:1143 -p 1110:1110 -p 8081:8081 -p 8053:8053 -p 5353:5353/udp -p 5353:5353/tcp mockhub
```

Container chạy non-root nên dùng cổng cao; muốn cổng chuẩn (25/53/143) thì map ở phía host (`-p 25:2525`).
Nếu cổng host bị chiếm (vd 1143), đổi vế trái của `-p`.

### Kiểm tra dữ liệu vào

Mọi đường vào (REST, UI, file seed) dùng chung một bộ kiểm tra, và lỗi trả `400 invalid` kèm lý do:
DNS: TTL tối đa 2147483647, giá trị tối đa 4096 byte, tối đa 10.000 record và 1.000 fault, không nhận record trùng
hay loại truy vấn (`ANY`, `AXFR`...), label không bắt đầu/kết thúc bằng `-`. SMTP: địa chỉ phải đủ dạng
`local@domain` (local tối đa 64, cả địa chỉ 254; `<>` và `postmaster` được nhận), `SIZE` vượt 10 MiB bị `552`.
Config được kiểm lúc khởi động và báo mọi vấn đề một lượt (cổng trùng hoặc bằng 0 giữa các service đang bật,
`capacity` ngoài 1-100000, `dns.upstream` không phải `ip[:port]`).

### SMS

Cổng `[sms]` (8081). Hai cách gửi, cùng một kho tin (xem ở UI hoặc `GET /v1/sms/messages`):

- JSON: `POST /` với `{"to": "+84901234567", "body": "...", "from": "MyShop"}` (`from` tuỳ chọn, mặc định `mockhub`).
- Twilio: `POST /2010-04-01/Accounts/{sid}/Messages.json`, form `To`, `From`, `Body`; trả JSON kiểu Twilio
  (`sid`, `status: "queued"`), lỗi dạng `{code, message, status}` (21211 số sai, 21602 thiếu body). Trỏ `base_url`
  của SDK Twilio vào đây.

`to` phải là số E.164; `from` là số E.164 hoặc tên 1-11 chữ và số; `body` 1-1600 ký tự. Giữ `sms.capacity` tin mới nhất.

### HTTP mock

Cổng `[http_mock]` (8082). App gọi vào đây; stub quyết định response. Dùng để thay origin, nơi nhận webhook, scanner
giả hay `/.well-known/...` của một site. Thêm stub bằng form trên UI (method, đường dẫn, status, body, độ trễ), ô JSON
trên UI, `POST /v1/stubs` hoặc file `http_mock.stubs_file`. Stub ngắn nhất:

```sh
curl -XPOST localhost:8053/v1/stubs -H 'content-type: application/json' \
  -d '{"request": "GET /users/{id}", "response": {"json": {"id": "{{request.path.id}}"}}}'
curl localhost:8082/users/7        # {"id":"7"}
```

Stub đầy đủ hơn (mọi khoá đều tuỳ chọn):

```json
{
  "name": "tạo scan",
  "priority": 0,
  "request": {
    "method": "POST",
    "path": "/zones/{id}/scans",
    "query": { "dry": "false" },
    "headers": { "x-api-key": "k" },
    "body": { "json": { "options": { "deep": true } } }
  },
  "responses": [
    { "status": 503 },
    { "status": 202, "headers": { "x-mock": "1" }, "json": { "zone": "{{request.path.id}}" }, "delayMs": 100 }
  ],
  "callback": { "url": "http://management-service:3000/internal/x", "method": "POST", "delayMs": 500, "body": "{{request.body}}" }
}
```

- **Viết tắt** (đọc vào thì đổi thành dạng đầy đủ; REST và UI luôn trả dạng đầy đủ):

  | Viết | Nghĩa |
  |---|---|
  | `"request": "POST /a/{id}"` | method + path; chỉ `"GET"` hay chỉ `"/a"` cũng được |
  | `"path": "/a"`, `"/a/{id}"`, `"/static/*"` | `exact`, `template`, `prefix` (`/static/`) |
  | `"response": {...}` | `"responses": [{...}]` |
  | `"json": {...}` trong response | body JSON, `Content-Type: application/json` nếu chưa đặt |
  | `"body": "abc"` trong request | `{"contains": "abc"}` |
  | `"json": {"a": {"b": 1}}` trong `request.body` | body JSON có `a.b` = 1 (khớp một phần; mảng so theo chỉ số) |

- **Khớp**: mọi điều kiện đã khai phải đúng; không khai thì khớp tất cả. `path` dạng đầy đủ `{"type", "value"}` với
  `type`: `exact`, `prefix`, `regex` (khớp cả chuỗi, `(?P<tên>..)` dùng được trong template) hoặc `template` (`{id}`
  khớp một đoạn, không chứa `/`). `request.body`: `contains`, `equals`, `json` (object mẫu như trên, hoặc danh sách
  `[{"path": "a.b.0", "equals": 1}]`; không `equals` thì chỉ cần có). Stub có `priority` cao thử trước; bằng nhau thì
  stub tạo sau thắng.
- **Chuỗi response**: lần gọi thứ n nhận `responses[n]`, hết thì lặp cái cuối (test retry: 503, 503, 200).
  `POST /v1/stubs/reset-hits` hoặc nút "Chạy lại chuỗi response" đưa về đầu.
- **Template** trong `body`, các chuỗi của `json`, giá trị header và body callback: `{{request.method}}`,
  `{{request.path}}`, `{{request.path.id}}`, `{{request.query.q}}`, `{{request.header.x-id}}`, `{{request.json.a.b.0}}`,
  `{{request.body}}`. Khoá không có cho chuỗi rỗng. Trong `body` giá trị không được escape; trong `json` giá trị luôn
  nằm trong một chuỗi JSON nên JSON không hỏng (số vẫn ra dạng chuỗi: `"{{request.json.n}}"` -> `"5"`).
- **Lỗi**: `delayMs` (tối đa 30000) trễ trước khi trả; `"fault": "timeout"` giữ kết nối 30 giây; `"fault": "reset"` gửi nửa body (đúng `Content-Length` đã khai) rồi cắt kết nối, client thấy lỗi giữa chừng.
- **Callback**: sau khi trả response, mock gọi `url` (http/https) sau `delayMs` (tối đa 60000), timeout 10 giây, không
  theo redirect; lỗi chỉ được ghi log.
- **Không khớp**: `404 {"error": {"code": "no_stub", "message": "...stub gần nhất là #3 \"tạo scan\": method khác"}}`.
- **Nhật ký**: mọi request (kể cả không khớp) được ghi kèm stub khớp và status, giữ `http_mock.log_capacity` dòng,
  đọc ở UI hoặc `GET /v1/http/requests`, lọc bằng `stubId=`, `unmatched=true`, `method=`, `path=` (đúng đường dẫn,
  không tính query): test kiểm "app đã gọi đúng chưa" bằng một lệnh. Body request tối đa 1 MiB (`413` nếu quá).
- **Nạp nhiều stub**: `POST /v1/stubs` nhận cả mảng; `PUT /v1/stubs` (mảng) thay toàn bộ stub, tiện nạp một kịch bản
  trước mỗi test. Mảng được kiểm hết trước: sai một phần tử thì không lưu gì, lỗi ghi `[i]: lý do`.
  `http_mock.stubs_file` (env `MOCKHUB__HTTP_MOCK__STUBS_FILE`, vd `config/stubs.example.json`) nạp mảng đó lúc khởi
  động khi chưa có stub nào; file sai thì không khởi động.
- **Tắt, sửa, thay**: UI có nút Tắt/Bật, Sửa (mở ô JSON); REST `GET`/`PUT /v1/stubs/{id}` đọc/thay stub (thay thì bộ
  đếm về 0). Stub tắt (`"enabled": false`) không được thử. Form trên UI có nút "Sửa tiếp dạng JSON" để thêm chuỗi
  response, callback hay lỗi.
- **Body nhị phân**: `"bodyBase64"` thay cho `"body"`. `body`, `json`, `bodyBase64`, `bodyFile`: chỉ dùng một.
- **Body từ file**: `"bodyFile": "users/1.json"` đọc file trong `http_mock.files_dir` lúc trả (sửa file là đổi response,
  không sửa stub); đường dẫn tương đối, không `..`, symlink ra ngoài thư mục bị từ chối; tối đa 10 MiB; `Content-Type`
  đoán theo đuôi nếu stub không đặt. Không đặt `files_dir` thì `bodyFile` trả `500 body_file`.
- **Chậm dần**: `"drip": {"chunkBytes": 64, "intervalMs": 500}` gửi body từng đoạn (đoạn đầu ngay), `Content-Length`
  vẫn đúng: test timeout khi đọc body hay client đọc streaming. `chunkBytes` 1-65536, `intervalMs` 1-30000, tổng thời gian
  theo body đã biết tối đa 120 giây; không đi cùng `fault`.
- Giới hạn: tối đa 1000 stub, 50 response mỗi stub, body response 1 MiB; status 200-599; header `content-length`,
  `transfer-encoding`, `connection`, `upgrade` do server tự đặt nên không cho khai.

### CI

`.github/workflows/ci.yml`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`,
`cargo test --workspace`, `npm run css:check` (app.css khớp code) và `docker build`.

Thử một instance đang chạy qua cổng thật (DNS, SMTP, SMS, HTTP mock): `scripts/smoke.sh` (cần curl; đổi địa chỉ bằng
`API`, `HTTP_MOCK`, `SMS`, `SMTP_PORT`).
