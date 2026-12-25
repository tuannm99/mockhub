# syntax=docker/dockerfile:1
FROM rust:1 AS chef
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json
# Phiên bản công cụ web theo Cargo.lock: file chỉ đổi khi phiên bản đổi, nên layer cài công cụ ở builder
# vẫn được cache khi sửa code.
RUN scripts/web-tools.sh versions > web-tools.env

FROM chef AS builder
# Toolchain build client wasm: target wasm32, dx và wasm-bindgen đúng phiên bản trong Cargo.lock (cài từ
# crates.io), esbuild từ npm registry, wasm-opt từ apt. NO_DOWNLOADS: dx dùng công cụ trong PATH, không tải
# gì từ GitHub.
RUN apt-get update && apt-get install -y --no-install-recommends binaryen && rm -rf /var/lib/apt/lists/*
COPY scripts/web-tools.sh scripts/web-tools.sh
COPY --from=planner /app/web-tools.env web-tools.env
RUN scripts/web-tools.sh install web-tools.env
ENV NO_DOWNLOADS=1
COPY --from=planner /app/recipe.json recipe.json
# Build dependency riêng để cache layer
RUN cargo chef cook --release --recipe-path recipe.json -p mockhub-server
COPY . .
RUN cargo build --release -p mockhub-server
# public/app.css đã commit sẵn (xem README) nên không cần Node ở đây
RUN cd crates/mockhub-web && dx build --release --platform web

FROM debian:trixie-slim AS runtime
RUN useradd --system --uid 10001 mockhub \
    && mkdir /data && chown mockhub /data
WORKDIR /app
COPY --from=builder /app/target/release/mockhub /usr/local/bin/mockhub
COPY --from=builder /app/target/dx/mockhub-web/release/web/public ./public
COPY config ./config
RUN apt-get update && apt-get install -y --no-install-recommends wget ca-certificates && rm -rf /var/lib/apt/lists/*
USER mockhub

# web | smtp | imap | pop3 | sms | api | http mock | dns(udp, tcp)
EXPOSE 8686 2525 1143 1110 8081 8053 8082 5353/udp 5353/tcp
# SQLite nằm ở /data (mount volume để giữ dữ liệu giữa các lần chạy)
VOLUME /data
ENV MOCKHUB__SERVER__HOST=0.0.0.0 \
    MOCKHUB__DATABASE__URL=sqlite:///data/mockhub.db \
    DIOXUS_PUBLIC_PATH=/app/public
ENTRYPOINT ["mockhub"]
CMD ["all"]
