# lcms-rs

[![lcms-core on crates.io](https://img.shields.io/crates/v/lcms-core.svg)](https://crates.io/crates/lcms-core)
[![docs.rs](https://docs.rs/lcms-core/badge.svg)](https://docs.rs/lcms-core)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A Rust port of [Little-CMS 2](https://github.com/mm2/Little-CMS), the ICC color management engine, built to run on
WebAssembly. The core library is `no_std` and is tested bit for bit against the C library.

## Crates

| Crate | What it is |
|---|---|
| [`lcms-core`](https://crates.io/crates/lcms-core) ([docs](https://docs.rs/lcms-core)) | The library: profiles, tag types, tone curves, pipelines, interpolation, transforms, rendering intents, black point compensation, CGATS, PostScript CSA/CRD. `#![no_std]` + `alloc`, no `unsafe` (except the optional `system-libm` FFI). |
| [`lcms-std`](https://crates.io/crates/lcms-std) ([docs](https://docs.rs/lcms-std)) | File I/O, a system clock, an optional rayon scheduler (feature `threads`), and the `transicc`, `linkicc` and `psicc` command-line tools. The sample tools are examples. |
| [`lcms-wasm`](https://crates.io/crates/lcms-wasm) ([docs](https://docs.rs/lcms-wasm)) | A wasm-bindgen JavaScript API: `Profile`, `Transform`, `Cam02`, `It8`, `deltaE*`, `constants()`. |
| `lcms-diff` | Test-only. Builds the C library from the vendored `littlecms/` sources and compares Rust against it. Never published. |
| `fuzz` | cargo-fuzz targets. |

The GPL-3.0 `fast_float` and `threaded` plugins of Little-CMS are not ported. Everything here derives from the
MIT-licensed core.

## Installing

The published crates are on [crates.io](https://crates.io/crates/lcms-core):

```sh
cargo add lcms-core                     # the library
cargo install lcms-std                  # installs transicc, linkicc, psicc
```

## Building

```sh
cargo build --workspace
cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features
```

The minimum supported Rust version is 1.81.

The command-line tools take the same options as the C ones and give the same output:

```sh
cargo install --path lcms-std          # installs transicc, linkicc, psicc
echo "255 0 0" | transicc -i'*sRGB' -o'*Lab' -n
```

Their logic is in `lcms_std::cli`, so they can also be called as library functions. psicc stamps a CRD's
`% Created:` line in UTC where C uses local time.

## Testing

```sh
cargo test --workspace --release
```

`lcms-diff` compiles the C library (needs a C compiler and `nm`) and checks the port against it in two ways:

- against a C build whose math calls are routed to the same Rust `libm` used on wasm, and
- against an unmodified C build, with `lcms-core`'s `system-libm` feature calling the platform math library.

wasm tests run under node with `wasm-bindgen-test-runner` (wasm-bindgen-cli 0.2.130):

```sh
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
    cargo test -p lcms-wasm --target wasm32-unknown-unknown --release
```

`ci/linux-checks.sh` runs everything CI runs.

## Differences from the C library

Results match the C library bit for bit, except where C has undefined behaviour (out-of-range float-to-int casts,
reads of uninitialised or out-of-bounds memory). There the port picks a well-defined result.
[`docs/port/DIVERGENCES.md`](docs/port/DIVERGENCES.md) lists every case.

## How this port was made

`docs/port/` holds the porting plan, the per-file analysis of the C sources, and a report for each ported unit.

## License

MIT. See [LICENSE](LICENSE).
