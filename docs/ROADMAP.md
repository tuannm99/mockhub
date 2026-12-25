# Roadmap

Trạng thái: ✅ xong · 🟡 khung/đang dở · ⬜ chưa làm. Cách làm từng bước: [docs/how-to-implement.md](docs/how-to-implement.md).
Kiến trúc tổng quan: mục "Kiến trúc" trong [README.md](README.md).

## Hiện trạng (đã xong)

- ✅ Workspace nhiều crate, một binary `mockhub` (`all|web|mail|dns|sms`), config TOML + env override.
- ✅ Web UI Dioxus fullstack, CSR (đổi từ SSR + hydrate 2026-12), server function làm API cho UI.
- ✅ Style Tailwind v4 + DaisyUI v5, `public/app.css` commit sẵn (build không cần Node).
- ✅ Storage: trait `Storage` + backend SQLite + migration nhúng (record, fault DNS, mail).
- ✅ DNS: UDP + TCP, record, CNAME, wildcard, lỗi giả lập, seed (2026-11-27).
- ✅ SMTP nhận và lưu thư, phân biệt To/CC/BCC theo phong bì (2026-11-27).
- ✅ REST `/v1` cho DNS và mail, DoH JSON `/resolve` (2026-11-27).
- ✅ Trang DNS chạy đủ vòng: form → server function → storage → bảng.
- ✅ Docker (multi-stage, runtime `trixie-slim`, SQLite ở `/data` volume), `docker compose`.
- ✅ IMAP + POP3 đọc cùng kho thư, cờ/xoá riêng từng hộp (2026-11-27).
- ✅ DoH RFC 8484, log truy vấn DNS (REST + UI), forward tùy chọn lên resolver thật (2026-11-27).
- ✅ Admin token cho REST, web UI, IMAP, POP3 (2026-11-27).
- ✅ Trang Mail và DNS (record, lỗi giả lập, tra thử, log), số liệu Mail/DNS ở Home (2026-11-27).
- ✅ SMS: nhận qua HTTP (JSON hoặc dạng Twilio), trang SMS, REST (Phase 3).
- ✅ HTTP mock kiểu WireMock (Phase 4), body từ file và trả chậm dần (2026-12-23).
- ✅ DNS: fault `truncate` (TC qua UDP) và `malformed` (gói hỏng), test PTR/SOA (2026-12-23).
- ✅ Test đầu-cuối mail (SMTP → IMAP + POP3) và test chạy cả binary trên cổng trống; log JSON (2026-12-23).

## Phạm vi đã chốt

| Service | Phải làm được                                                                                                     | Cố ý **không** làm              |
| ------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| DNS     | Mock **mọi case DNS**: mọi loại record phổ biến + các tình huống lỗi/chậm/cắt gói (xem Phase 1)                    | Recursive resolver đầy đủ       |
| Mail    | Xem mail **có style** (HTML), thấy người gửi / To / CC / **BCC**, **file đính kèm**; đọc qua **IMAP và POP3**      | Gửi mail ra ngoài, spam filter  |
| SMS     | Xem **số điện thoại + nội dung** tin đã nhận                                                                       | Trạng thái giao, webhook, retry |
| HTTP    | **HTTP mock**: khai báo stub (request khớp → response mong muốn), có độ trễ/lỗi, xem lại request đã nhận (kiểu WireMock) | Proxy/record-replay (làm sau)   |

Thứ tự làm: DNS → Mail → SMS → HTTP mock (đúng thứ tự ưu tiên bạn đưa ra), rồi Phase 5.

## Phase 1 — DNS đủ để mock mọi case

> 2026-12-23: xong. Tỉ lệ lỗi chập chờn (`rate`), TCP, TC khi quá cỡ hoặc theo fault `truncate`, gói hỏng (`malformed`),
> test cho PTR (v4, v6) và SOA.

Mục tiêu: `dig @127.0.0.1 -p 5353 <tên> <loại>` cho ra đúng tình huống đã cấu hình trên UI/DB.

**Loại record** (mở rộng `kind`, thêm `ttl`, `priority` cho MX/SRV):
- ✅ `A`, `AAAA`, `CNAME`, `MX`, `TXT`, `NS`, `PTR`, `SRV`, `CAA`, `SOA`.
- ✅ Nhiều record cùng tên + loại, TTL tuỳ chỉnh, chuỗi CNAME (vòng lặp CNAME trả `SERVFAIL` như resolver thật).
- ✅ Wildcard (`*.app.test`), tên có ký tự hoa/thường, reverse (`in-addr.arpa`) cho PTR.

**Tình huống lỗi/bất thường** (bảng luật `dns_rules`: khớp tên [exact/wildcard] + loại → hành vi):
- ✅ `NXDOMAIN`, `NODATA` (tên có nhưng không có loại đó), `SERVFAIL`, `REFUSED`.
- ✅ Không trả lời (timeout), trả lời **chậm** (`delay_ms`), trả lời chập chờn (`rate` %), `FORMERR`, `NOTIMP`.
- ✅ Cắt gói (**TC bit**) khi quá cỡ UDP, hoặc luôn luôn với fault `truncate`; nghe cả **TCP lẫn UDP**.
- ✅ Gói lỗi cú pháp: fault `malformed` (đúng ID, phần câu hỏi bị cắt).
- ✅ Tên không có trong DB: mặc định `NXDOMAIN` (quyết định forward hay không: xem câu hỏi mở).

**Kỹ thuật**
- ✅ `mockhub-dns` nhận `Arc<dyn Storage>`, tra record và fault mỗi query; dùng `hickory-proto` (không cần `hickory-server`).
- ✅ Validate `kind`/`value` khi tạo (parse thử thành `RData`), báo lỗi rõ cho UI và REST.
- ✅ UI: bảng record có TTL, trang fault, log query gần đây, "tra thử".
- ✅ Test: tạo record/fault qua `Storage`, gửi query UDP/TCP thật, kiểm tra response, TC, gói hỏng.

## Phase 2 — Mail (SMTP nhận; IMAP + POP3 đọc; UI xem đủ)

> 2026-12-23: xong. File đính kèm liệt kê và tải trên UI, `BODYSTRUCTURE` mô tả cây MIME thật, xoá từng thư, test
> đầu-cuối.

Mục tiêu: app gửi SMTP tới `:2525`; đọc được bằng client IMAP (`:1143`) **hoặc** POP3 (`:1110`, mới); UI hiển thị đúng như một hộp thư.

**Lưu trữ** (migration mới):
- ✅ `mails`: người gửi phong bì, tiêu đề, `raw` (nguyên văn), `text`, `html`, thời điểm nhận, đã đọc.
- ✅ `mail_recipients`: `mail_id`, `kind` (`to`/`cc`/`bcc`), `address`. **BCC không có trong header** — suy ra từ envelope
  (`RCPT TO` trừ các địa chỉ đã thấy ở `To`/`Cc`), nên SMTP phải ghi lại envelope, không chỉ parse header.
- ✅ File đính kèm: không có bảng riêng, đọc ra từ `raw` khi liệt kê hoặc tải (`mime::attachments`).

**Giao thức**
- ✅ SMTP: `EHLO/HELO, MAIL FROM, RCPT TO, DATA, RSET, NOOP, QUIT`; parse bằng `mail-parser`; giới hạn kích thước.
- ✅ IMAP tối thiểu cho client thật: `CAPABILITY, LOGIN, LIST, SELECT, FETCH, STORE, SEARCH(đơn giản), EXPUNGE, LOGOUT`.
- ✅ **POP3 (mới)**: `USER, PASS, STAT, LIST, UIDL, RETR, TOP, DELE, NOOP, RSET, QUIT` (xoá có hiệu lực khi `QUIT`).
  Thêm `pop3_port` vào `MailConfig` + `config/default.toml` + bảng cổng README (đề xuất `1110`, cùng kiểu với IMAP `1143`).
- ✅ IMAP và POP3 cùng đọc **một kho** (`MailRepo`), không có bản sao riêng.

**UI**
- ✅ Danh sách: người gửi, tiêu đề, thời gian, chưa đọc, biểu tượng đính kèm. Có cả huy hiệu số file đính kèm.
- ✅ Chi tiết: người gửi, To / CC / **BCC** (ghi chú rõ nguồn từ envelope), tiêu đề, **nội dung HTML có style**, bản text, header gốc, danh sách file đính kèm kèm nút tải.
- ✅ **An toàn khi hiển thị HTML**: render trong `<iframe sandbox srcdoc=...>` (không script, không submit form), không nhúng HTML mail vào DOM của UI; tuỳ chọn chặn ảnh từ xa.
- ✅ Tải file đính kèm cần **route axum riêng** (trả byte + `Content-Disposition`), vì server function chỉ trả JSON; merge vào router của `mockhub web`.
- ✅ Xoá mail, đánh dấu đã đọc, tự làm mới danh sách.
- ✅ Test: gửi mail (có HTML + file đính kèm + CC/BCC) qua SMTP thật, đọc lại bằng cả IMAP lẫn POP3, so từng byte
  (`crates/mockhub-mail/tests/end_to_end.rs`).

## Phase 3 — SMS (thu gọn)

Mục tiêu: nhận SMS qua API, xem được **số điện thoại + nội dung**. Không trạng thái giao, không webhook.

- ✅ `core::domain::sms`: `SmsMessage { id, to_number, body, received_at }`; repo + migration (`sms_messages`).
- ✅ HTTP API ở `:8081`: một endpoint nhận tin (`POST`, JSON gồm số + nội dung); chọn dạng body bắt chước provider đang dùng (xem câu hỏi mở).
- ✅ Trang SMS: danh sách số + nội dung + thời gian, xoá một/tất cả, tự làm mới.
- ✅ Dọn crate: bỏ module `delivery`, `webhook` trống trong `mockhub-sms` (ngoài phạm vi), bỏ phần "trạng thái" khỏi UI mẫu.
- ✅ Test: gọi API → kiểm tra tin xuất hiện trong storage.

## Phase 4 — HTTP mock (crate mới `mockhub-http`)

Mục tiêu: app của bạn gọi `http://localhost:8082/...` và nhận response bạn đã khai báo; xem lại request đã gọi để assert.

**Mô hình** (kiểu WireMock):
- ✅ **Stub** = điều kiện khớp + response. Khớp theo: method, đường dẫn (exact / prefix / regex / có tham số `{id}`), query, header, body (exact / chứa / JSON path / một phần object JSON).
- ✅ **Viết tắt**: `"request": "POST /a/{id}"`, `"path": "/a"`, `"response": {...}`, `"json": {...}` (body JSON, mẫu không làm hỏng JSON).
- ✅ Response: status, header, body (text, JSON, base64 hoặc **file** `bodyFile`), **độ trễ** (`delay_ms`), lỗi (`timeout`,
  `reset` cắt giữa body), **chậm dần** (`drip`: từng đoạn cách nhau một khoảng).
- ✅ Ưu tiên khi nhiều stub cùng khớp (`priority`, mới hơn thắng); không stub nào khớp → `404` kèm gợi ý stub gần nhất.
- ✅ Template đơn giản trong response (lấy `{{request.path.id}}`, `{{request.body.x}}`), và **kịch bản** nhiều bước (lần gọi 1 trả A, lần 2 trả B) để test retry.
- ✅ **Nhật ký request**: lưu mọi request đã nhận (kèm stub nào khớp / không khớp) để xem và assert.

**Cách cấu hình**
- ✅ Mock server nghe **cổng riêng** (đề xuất `:8082`) để không đụng đường dẫn với UI; thêm `[http_mock]` vào config + bảng cổng.
- ✅ UI: **form theo ô** (method, đường dẫn, status, body, độ trễ; "Sửa tiếp dạng JSON"), ô JSON, xem, sửa, bật/tắt,
  xoá, nhật ký request.
- ✅ **REST admin cho code test** (`/v1/stubs`, `/v1/http/requests`, `DELETE /v1/reset`) — test cần tạo stub bằng code mà không bấm UI.
  Nạp theo lô (`POST` mảng, `PUT` thay toàn bộ), `GET /v1/stubs/{id}`, lọc nhật ký (`stubId`, `unmatched`, `method`, `path`),
  `http_mock.stubs_file` nạp kịch bản lúc khởi động.
  Đây là lúc `mockhub-api` có lý do tồn tại (xem Phase 5 / câu hỏi mở).
- ✅ Test: tạo stub qua `Storage`, gọi mock server bằng `reqwest`, kiểm tra response, độ trễ và nhật ký.

## Phase 5 — Chất lượng & vận hành

- ✅ **`mockhub-api`**: dùng cho REST admin của mail, DNS, HTTP mock và SMS.
- ✅ CI (`.github/workflows/ci.yml`: build, `cargo test`, `clippy -D warnings`, `fmt --check`, `npm run css:check`, build Docker).
- ✅ Test tích hợp: chạy binary `mockhub` thật trên cổng trống, đi qua SMTP, DNS, HTTP mock, SMS và REST
  (`apps/mockhub-server/tests/whole_server.rs`).
- ✅ Postgres backend tuỳ chọn (`postgres://`), SQLite vẫn mặc định. Bộ test chung `mockhub-storage/src/contract.rs`
  chạy trên cả hai (Postgres khi có `MOCKHUB_TEST_POSTGRES_URL`, CI có service Postgres). Câu hỏi mở 6.
- ✅ Quan sát: `MOCKHUB_LOG_FORMAT=json` cho log một dòng JSON mỗi sự kiện; `/health` ở cổng API và SMS. Metrics: chưa (tuỳ chọn).
- ✅ Xác thực UI/API nếu hub chạy ngoài máy dev (admin token; chưa có TLS).
- ✅ Dọn nợ kỹ thuật (bên dưới).

## Nợ kỹ thuật

- ✅ `Routable` derive sinh mã rustc coi là không tới được: `allow(unreachable_code)` giờ chỉ phủ `route.rs` (chỉ có enum
  route), không phủ component nào. Lỗi ở macro của Dioxus 0.7 (nhánh `CatchAll`); bỏ `allow` khi macro sửa.
- ✅ `dx` tải `wasm-bindgen`/`wasm-opt` từ GitHub: `scripts/web-tools.sh install` cài `dx` và `wasm-bindgen` đúng phiên
  bản trong `Cargo.lock` từ crates.io, `esbuild` (tarball npm registry, không cần Node), `wasm-opt` lấy từ gói
  `binaryen`, `NO_DOWNLOADS=1` cấm `dx` tự tải. Dockerfile làm đúng như vậy (trước đó còn cài `dx` bản `^0.7` bất kỳ,
  có thể lệch `dioxus`). `binaryen` của distro cũ quá thì wasm không được tối ưu (vẫn chạy, lớn hơn).
- Còn lại: Docker build chậm (compile server + wasm); cache dựa vào `cargo-chef`, đổi `Cargo.toml` là build lại nhiều.

## Câu hỏi mở (đã chốt, 2026-12)

1. **DNS**: tên mock không có trả `NXDOMAIN`; đặt `dns.upstream` thì hỏi resolver thật. Không DNSSEC.
2. **Mail**: mỗi địa chỉ nhận là một hộp (user `*` đọc mọi thư); SMTP/IMAP/POP3 nhận mọi user/pass, có admin token
   thì mật khẩu IMAP/POP3 là token; tối đa 10 MiB một thư, giữ `mail.capacity` thư.
3. **SMS**: JSON riêng (`POST /`) và tương thích Twilio (`/2010-04-01/Accounts/{sid}/Messages.json`): SDK Twilio chỉ
   cần đổi `base_url`.
4. **HTTP mock**: cổng riêng `:8082`. Không proxy/record-replay. Khớp body: chứa, bằng, JSON path và một phần object
   JSON; regex chỉ cho đường dẫn.
5. **`mockhub-api`**: giữ, là REST admin của mọi service (DNS, mail, HTTP mock, SMS) và DoH.
6. **Postgres**: có, là backend tuỳ chọn cho hub dùng chung nhiều instance hay cần DB có sẵn; SQLite vẫn mặc định
   cho máy dev và một instance.
