#!/bin/sh
# Công cụ build client wasm, không tải gì từ GitHub: dx và wasm-bindgen đúng phiên bản trong Cargo.lock
# (crates.io), esbuild đúng bản dx ghim (npm registry, chỉ là tarball, không cần Node).
#   scripts/web-tools.sh versions          in DIOXUS=... WASM_BINDGEN=... ESBUILD=...
#   scripts/web-tools.sh install [file]    cài target wasm32, dioxus-cli, wasm-bindgen-cli, esbuild (file: kết quả của versions)
# Rồi chạy dx với NO_DOWNLOADS=1 để dx dùng công cụ trong PATH. wasm-opt (gói binaryen) cài riêng:
# apt install binaryen / brew install binaryen; không có thì dx build --release báo lỗi.
set -eu

# Bản esbuild mà dioxus-cli ghim (ESBUILD_VERSION trong src/esbuild.rs của dioxus-cli); đổi khi nâng dioxus.
ESBUILD_PINNED=0.27.3

lock_version() {
    awk -v name="$1" '$0 == "name = \"" name "\"" { getline; gsub(/version = |"/, ""); print; exit }' \
        "$(dirname "$0")/../Cargo.lock"
}

case "${1:-}" in
versions)
    echo "DIOXUS=$(lock_version dioxus)"
    echo "WASM_BINDGEN=$(lock_version wasm-bindgen)"
    echo "ESBUILD=$ESBUILD_PINNED"
    ;;
install)
    if [ -n "${2:-}" ]; then
        # `.` của sh tìm theo PATH khi tên không có `/`.
        case "$2" in */*) env_file="$2" ;; *) env_file="./$2" ;; esac
        . "$env_file"
    else
        eval "$("$0" versions)"
    fi
    rustup target add wasm32-unknown-unknown
    cargo install dioxus-cli --version "=$DIOXUS" --locked
    cargo install wasm-bindgen-cli --version "=$WASM_BINDGEN" --locked
    case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) platform=linux-x64 ;;
    Linux-aarch64) platform=linux-arm64 ;;
    Darwin-x86_64) platform=darwin-x64 ;;
    Darwin-arm64) platform=darwin-arm64 ;;
    *) echo "esbuild: không biết nền tảng $(uname -s)-$(uname -m), cài tay vào PATH" >&2; exit 1 ;;
    esac
    bin="${CARGO_HOME:-$HOME/.cargo}/bin"
    curl -fsSL "https://registry.npmjs.org/@esbuild/$platform/-/$platform-$ESBUILD.tgz" |
        tar -xzO package/bin/esbuild >"$bin/esbuild"
    chmod +x "$bin/esbuild"
    "$bin/esbuild" --version
    ;;
*)
    echo "usage: $0 versions | install [file]" >&2
    exit 2
    ;;
esac
