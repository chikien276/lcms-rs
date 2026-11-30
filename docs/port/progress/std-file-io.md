# Unit report: std-file-io

Status: done, with one differential test ignored on a dependency (`types-lut-atob-btoa`, the mAB writer).

## Files touched

Created:
- `lcms-rs/lcms-core/src/file_glue.rs`: core side. `open_profile_io` (open with an injected clock), `is_write_mode`, `load_cgats_stream`, `cube_device_link_from_stream`. These need private core state (`Profile::io`, `created`, `is_write`, the `It8` file stack), so they live in core. Nothing here touches the disk.
- `lcms-rs/lcms-diff/tests/std_file_io.rs`: differential tests against the C reference.

Replaced (the STUB bodies):
- `lcms-rs/lcms-std/src/io.rs`: `FileIo: IoHandler`, the open, save and close functions, `file_length`.
- `lcms-rs/lcms-std/src/cgats.rs`: `FileByteStream`, `FsIncludeResolver`, `load_file`, `save_file`, `load_cube_file`.
- `lcms-rs/lcms-std/src/clock.rs`: `SystemClock`, `unix_now`, `datetime_from_unix`.

Edited (shared files, minimal):
- `lcms-rs/lcms-core/src/lib.rs`: one `pub mod file_glue;` line.
- `lcms-rs/lcms-diff/Cargo.toml`: `[dev-dependencies] lcms-std = { path = "../lcms-std" }`, so the tests can drive the Rust file layer.
- `port/DIVERGENCES.md`: appended the `## std-file-io` section.

## Functions ported (C names)

| C | Rust |
|---|---|
| `FileRead` / `FileSeek` / `FileTell` / `FileWrite` | `FileIo` `IoHandler::{read, seek, tell, write}` |
| `FileClose` | `close_io_handler` (drop; always true) |
| `cmsOpenIOhandlerFromFile` | `io::open_io_handler_from_file` |
| `cmsOpenIOhandlerFromStream` | `io::open_io_handler_from_stream` |
| `cmsOpenProfileFromFileTHR` | `io::open_profile_from_file` (+ `file_glue::open_profile_io`) |
| `cmsOpenProfileFromStreamTHR` | `io::open_profile_from_stream` |
| `cmsSaveProfileToFile` | `io::save_profile_to_file` |
| `cmsSaveProfileToStream` | `io::save_profile_to_stream` |
| write-mode hook in `cmsCloseProfile` | `io::close_profile` |
| `cmsfilelength` (both variants) | `io::file_length` (seek to end and back; position kept) |
| `cmsIT8LoadFromFile` / `IsMyFile` | `cgats::load_file` (+ `file_glue::load_cgats_stream`) |
| `cmsIT8SaveToFile` | `cgats::save_file` (writes `save_to_vec_partial`, so a failure keeps the earlier tables, as C does) |
| `cmsCreateDeviceLinkFromCubeFileTHR` | `cgats::load_cube_file` (+ `file_glue::cube_device_link_from_stream`) |
| `FsIncludeResolver` (the `$INCLUDE` `fopen`) | `cgats::FsIncludeResolver` + `FileByteStream` |
| `_cmsGetTime` (`time` + `gmtime`) | `clock::SystemClock`, `clock::datetime_from_unix` (civil-from-days, no libc) |

## Tests

- Core, `cargo test --release -p lcms-core file_glue`: 5 passed.
- lcms-std, `cargo test --release -p lcms-std`: 15 passed. These cover access-mode parsing, read-size and exact reads, write truncation and `used_space`, read-only writes, `file_length` position keeping, stream handles, the save/open roundtrip, the write-mode close hook, CGATS roundtrip, `$INCLUDE` from disk, and the cube file.
- lcms-diff, `cargo test --release -p lcms-diff --test std_file_io`: 9 passed, 1 ignored.
  - `file_length_matches_c`: `cmsfilelength` for sizes 0 to 70000, with position.
  - `open_read_and_resave_match_c`: C `cmsOpenProfileFromFile` and `cmsSaveProfileToFile` against Rust, byte-exact.
  - `open_failures_match_c`: bad access strings (`x`, `rw`, `""`, `e`, `rb`), missing files, garbage, missing directory, and the write-open-then-close case. Both sides agree on success.
  - `stream_open_and_save_match_c`: `cmsOpenProfileFromStream` and `cmsSaveProfileToStream`, byte-exact.
  - `write_mode_close_matches_c`: a profile opened with `w` and closed. The Created date comes from the fixed clock, so the bytes match.
  - `cgats_fixed_cases_match_c`, `cgats_random_tables_match_c` (48 proptest cases): IT8 load and save against `cmsIT8LoadFromFile` and `cmsIT8SaveToFile`, including `$INCLUDE`, a missing include, count mismatches and prose. The random tables compare both the outcome and the saved bytes.
  - `cube_outcomes_match_c`: `.cube` load outcome against `cmsCreateDeviceLinkFromCubeFile`, including a file with a NUL byte. The stream path matches C.
  - `datetime_from_unix_matches_gmtime` (20000 proptest cases, about ±1900 years): every `DateTime` field against libc `gmtime_r`.
  - `fixed_clock_is_the_c_fixed_time`: the Rust fixed clock equals the C fixed time.
- Ignored: `cube_bytes_match_c`. It is `#[ignore = "STUB(types-lut-atob-btoa): ..."]`. It compares the saved v4.4 device-link bytes, which needs the mAB writer. Today the Rust save fails with `Couldn't write type 'mAB '`, so the test fails if run with `--include-ignored`. Un-ignore it when `types-lut-atob-btoa` lands.
- `cargo build --workspace`: finishes. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finishes.
- No `STUB(std-file-io)` markers remain.

## FIDELITY and DIVERGENCE notes

- DIVERGENCE(std-file-io), long paths: C truncates file names to `cmsMAX_PATH - 1` (255 bytes). The truncated `PhysicalFile` is the target of the write-mode close hook. Rust keeps the full path. The comments are at `io.rs` (`open_io_handler_from_file`, `open_io_handler_from_stream`) and `cgats.rs` (`load_file`).
- DIVERGENCE(std-file-io), non-UTF-8 physical path: `IoHandler::physical_file` returns `&str`, so a write-mode profile on a non-UTF-8 path is not saved on close, and close returns false. C saves. Comment at `io.rs` (`close_profile`).
- FIDELITY: writes are unbuffered. C `FILE*` buffers them, so an `ENOSPC` shows up at `fclose` in C and at `write` in Rust. The outcome is the same: the save fails and the file is removed.
- FIDELITY: `"e"` (close-on-exec) is accepted and ignored. Rust opens with close-on-exec already.
- FIDELITY: `tell` returns 0 on a failed position query, as C does, but does not log. The core log hook (`Context::warn`) is crate-private.
- FIDELITY: `close_io_handler` is a drop. Its result is always true, as the C close functions report for the success path.
- FIDELITY: `cube_device_link_from_stream` reads the file as a stream, so a NUL byte is passed on as a character, as in C. This fixes the NUL divergence that `cgats-cube` records for the memory path. That memory path still stops at NUL (`DIVERGENCE(cgats-cube)`, unchanged).

## Deviations from the plan

- PLAN 2.2 names `It8::load_file` and `It8::save_file`. Rust cannot add inherent methods to a type from another crate, so they are free functions: `lcms_std::cgats::{load_file, save_file, load_cube_file}`.
- `SystemClock` is in `lcms_std::clock` as PLAN says. The profile open and save functions take an explicit `&dyn Clock` (D13). They do not read the wall clock on their own.

## Open issues

1. `cube_bytes_match_c` is ignored until the mAB writer (`types-lut-atob-btoa`) is in the tree.
2. Code duplication: `file_glue::cube_device_link_from_stream` repeats the profile construction of `cgats::cube::create_device_link_from_cube_with_clock`, because only the byte source differs. The `cgats-cube` owner could factor out a shared `build_device_link(ctx, parts, clock)`.
3. Non-UTF-8 physical paths can't be saved on close (see DIVERGENCE above). Fixing this needs a path accessor on `IoHandler`, which PLAN 3.3 does not have.
4. The `tell` error is not logged (see FIDELITY).

## Review

Reviewed io.rs against cmsio0.c (FileRead/Seek/Tell/Write/Close, open from file/stream, access-mode parsing, error texts, write-mode close). Faithful. DIVERGENCEs are recorded and tagged. No STUB(std-file-io) markers remain; the one ignored diff test is tagged STUB(types-lut-atob-btoa). Re-ran `cargo test --release -p lcms-diff --test std_file_io` (9 passed, 1 ignored) and the wasm32 no_std core build (ok). Only a whitespace fix in io.rs. Verdict: pass.
