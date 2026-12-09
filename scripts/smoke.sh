#!/usr/bin/env bash
# Thử nhanh một mockhub đang chạy qua cổng thật: DNS (REST + DoH), thư (SMTP -> REST), SMS, HTTP mock.
# Dùng: scripts/smoke.sh   (đổi địa chỉ bằng API, HTTP_MOCK, SMS, SMTP_HOST, SMTP_PORT)
# Chỉ cần curl và bash. Xoá sạch dữ liệu của instance (DELETE /v1/reset) trước khi chạy.
set -euo pipefail

API=${API:-http://localhost:8053}
HTTP_MOCK=${HTTP_MOCK:-http://localhost:8082}
SMS=${SMS:-http://localhost:8083}
SMTP_HOST=${SMTP_HOST:-localhost}
SMTP_PORT=${SMTP_PORT:-2525}
fail=0

check() { # nhãn, điều kiện (0 = đạt)
  if [ "$2" -eq 0 ]; then echo "ok    $1"; else echo "FAIL  $1"; fail=1; fi
}
has() { grep -q -- "$1" <<<"$2"; echo $?; }

curl -fsS -XDELETE "$API/v1/reset" >/dev/null
check "reset" 0

# DNS: thêm TXT qua REST, hỏi lại qua DoH JSON.
curl -fsS -XPOST "$API/v1/dns/records" -H 'content-type: application/json' \
  -d '{"name":"_waf-verify.shop.test","type":"TXT","value":"token-1","replace":true}' >/dev/null
out=$(curl -fsS "$API/resolve?name=_waf-verify.shop.test&type=TXT")
check "dns: TXT qua DoH" "$(has 'token-1' "$out")"
code=$(curl -sS -o /dev/null -w '%{http_code}' -XPOST "$API/v1/dns/records" -H 'content-type: application/json' \
  -d '{"name":"a.test","type":"A","value":"1.2.3.4","ttl":4294967295}')
check "dns: TTL quá lớn bị 400" "$([ "$code" = 400 ]; echo $?)"

# Mail: gửi bằng SMTP thô (bash /dev/tcp), đọc lại qua REST.
exec 3<>"/dev/tcp/$SMTP_HOST/$SMTP_PORT"
send() { printf '%s\r\n' "$1" >&3; read -r -t 5 _ <&3 || true; }
read -r -t 5 _ <&3 || true
send "HELO smoke.test"; send "MAIL FROM:<app@mock.test>"; send "RCPT TO:<bob@mock.test>"; send "DATA"
printf 'Subject: smoke\r\n\r\nxin chao\r\n.\r\n' >&3; read -r -t 5 _ <&3 || true
send "QUIT"; exec 3>&-
out=$(curl -fsS "$API/v1/mail/messages/latest?to=bob@mock.test")
check "mail: SMTP -> REST" "$(has 'xin chao' "$out")"

# SMS: JSON và Twilio.
curl -fsS -XPOST "$SMS/" -H 'content-type: application/json' -d '{"to":"+84901234567","body":"ma 123456"}' >/dev/null
curl -fsS -XPOST "$SMS/2010-04-01/Accounts/AC1/Messages.json" --data-urlencode 'To=+84901234568' --data-urlencode 'Body=twilio' >/dev/null
out=$(curl -fsS "$API/v1/sms/messages")
check "sms: JSON và Twilio" "$(( $(has 'ma 123456' "$out") + $(has 'twilio' "$out") ))"
code=$(curl -sS -o /dev/null -w '%{http_code}' -XPOST "$SMS/" -H 'content-type: application/json' -d '{"to":"nope","body":"x"}')
check "sms: số sai bị 400" "$([ "$code" = 400 ]; echo $?)"

# HTTP mock: stub có chuỗi response, kiểm tra nhật ký.
curl -fsS -XPOST "$API/v1/stubs" -H 'content-type: application/json' -d '{
  "request": {"path": {"type": "template", "value": "/orders/{id}"}},
  "responses": [{"status": 503}, {"status": 200, "body": "order {{request.path.id}}"}]}' >/dev/null
first=$(curl -sS -o /dev/null -w '%{http_code}' "$HTTP_MOCK/orders/7")
second=$(curl -fsS "$HTTP_MOCK/orders/7")
check "http: 503 rồi 200" "$([ "$first" = 503 ] && [ "$second" = "order 7" ]; echo $?)"
code=$(curl -sS -o /dev/null -w '%{http_code}' "$HTTP_MOCK/khong-co")
check "http: không khớp thì 404" "$([ "$code" = 404 ]; echo $?)"
out=$(curl -fsS "$API/v1/http/requests")
check "http: nhật ký có request" "$(has '/orders/7' "$out")"

exit $fail
