#!/bin/sh
# Công cụ build client wasm, đúng phiên bản trong Cargo.lock, cài từ crates.io (không tải từ GitHub).
#   scripts/web-tools.sh versions          in DIOXUS=... WASM_BINDGEN=... theo Cargo.lock
#   scripts/web-tools.sh install [file]    cài target wasm32, dioxus-cli, wasm-bindgen-cli (file: kết quả của versions)
# Rồi chạy dx với NO_DOWNLOADS=1 để dx dùng công cụ trong PATH. wasm-opt (gói binaryen) cài riêng:
# apt install binaryen / brew install binaryen; không có thì dx build --release báo lỗi.
set -eu

lock_version() {
    awk -v name="$1" '$0 == "name = \"" name "\"" { getline; gsub(/version = |"/, ""); print; exit }' \
        "$(dirname "$0")/../Cargo.lock"
}

case "${1:-}" in
versions)
    echo "DIOXUS=$(lock_version dioxus)"
    echo "WASM_BINDGEN=$(lock_version wasm-bindgen)"
    ;;
install)
    if [ -n "${2:-}" ]; then
        . "$2"
    else
        eval "$("$0" versions)"
    fi
    rustup target add wasm32-unknown-unknown
    cargo install dioxus-cli --version "=$DIOXUS" --locked
    cargo install wasm-bindgen-cli --version "=$WASM_BINDGEN" --locked
    ;;
*)
    echo "usage: $0 versions | install [file]" >&2
    exit 2
    ;;
esac
