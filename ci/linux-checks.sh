#!/usr/bin/env bash
# Linux checks for the Rust port, shared by .github/workflows/rust-port.yml and local Docker runs:
#
#   docker run --rm --platform linux/amd64 -v "$PWD:/src" -w /src rust:1.91 bash ci/linux-checks.sh
#
# Needs: cargo (rustup), a C compiler and `nm` (the stock C reference build renames symbols with it), node >= 18.
set -euo pipefail

if [ ! -f littlecms/src/cmsxform.c ]; then
    echo "littlecms/ submodule is not checked out: run git submodule update --init" >&2
    exit 1
fi

WASM_BINDGEN_VERSION=0.2.130   # must match wasm-bindgen in Cargo.lock

step() { printf '\n==> %s\n' "$*"; }

step "toolchain"
rustup target add wasm32-unknown-unknown
rustc --version
cc --version | head -1
node --version

step "workspace tests (native, system-libm: bit-exact vs stock C)"
cargo test --workspace --release

step "wasm golden vectors vs C (pure-Rust libm, the math used on wasm32)"
cargo test --release -p lcms-diff --no-default-features --test wasm_golden

step "lcms-std with rayon scheduler"
cargo test --release -p lcms-std --features threads

step "lcms-core no_std build for wasm32"
cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features

step "wasm-bindgen tests under node"
if ! command -v wasm-bindgen-test-runner >/dev/null || ! wasm-bindgen --version | grep -q "$WASM_BINDGEN_VERSION"; then
    cargo install wasm-bindgen-cli --version "$WASM_BINDGEN_VERSION" --locked
fi
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
    cargo test -p lcms-wasm --target wasm32-unknown-unknown --release

step "JS smoke test of the generated bindings"
cargo build -p lcms-wasm --target wasm32-unknown-unknown --release
target_dir=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
pkg=$(mktemp -d)
wasm-bindgen --target nodejs --out-dir "$pkg" "$target_dir/wasm32-unknown-unknown/release/lcms_wasm.wasm"
node lcms-wasm/tests/js_smoke.mjs "$pkg/lcms_wasm.js"

step "all Linux checks passed"
