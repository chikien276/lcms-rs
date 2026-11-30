# io-handlers report

## Files touched
- `lcms-rs/lcms-core/src/io/mod.rs`: replaced the `todo!("STUB(io-handlers)")` bodies of `MemIo` and `NullIo`, added the constructors and helpers listed below, and added unit tests. The `IoHandler` trait gained one provided method (`read_items`). `Clock`, `FixedClock` and `pub mod codec;` are unchanged.
- `lcms-rs/lcms-diff/tests/io_handlers.rs` (new): differential tests against the C handlers.
- `port/progress/io-handlers.md` (this file).
- Not touched: the C sources, `io/codec.rs`, other units' files. No `DIVERGENCES.md` entry was needed (see notes).

## C functions ported
| C | Rust | Notes |
|---|---|---|
| `NULLRead` | `NullIo::read`, `NullIo::read_items` | `read_items` keeps the u32 wrapping `size*count` and returns `count` for any size and count, zero included. `read` advances by `buf.len()` and leaves `buf` untouched. |
| `NULLSeek` / `NULLTell` | `NullIo::seek` / `tell` | Any offset is accepted. |
| `NULLWrite` | `NullIo::write` | Errors when `size > 0xFFFFFFFF - pos`. Advances `pos` and raises `used_space`. |
| `NULLClose` | `Drop` on `NullIo`, `close_io_handler` | |
| `cmsOpenIOhandlerFromNULL` | `NullIo::new()` | |
| `MemoryRead` | `MemIo::read`, default `IoHandler::read_items` | A zero-length read succeeds silently. `len > Size` and `pos > Size - len` are errors, and a failed read keeps `pos`. The product check is `checked_mul` (same accept and reject decisions as C's `len/count != size`). |
| `MemorySeek` / `MemoryTell` | `MemIo::seek` / `tell` | `offset == Size` is allowed. |
| `MemoryWrite` | `MemIo::write` | Truncating write. Returns Ok even when truncated, as in C. `used` is the high-water mark. Works in both modes, as in C (the `'r'` copy is written too). |
| `MemoryClose` | `Drop`, `close_io_handler` | |
| `cmsOpenIOhandlerFromMem` `'r'` | `MemIo::open_read(&[u8])` | Copies the block (`try_dup`). An empty block or one over `MAX_MEMORY_FOR_ALLOC` fails, as C's `_cmsMalloc` does. `reported_size = Size`, `used_space` starts at 0. |
| `cmsOpenIOhandlerFromMem` `'w'` | `MemIo::open_write(size)` | Zeroed buffer of `size` bytes (no 512 MiB cap, since C does not cap caller buffers). `reported_size = 0`. Take the block back with `into_data()`. |
| `cmsCloseIOhandler` | `close_io_handler(io) -> bool` | Always `true`, as in C. |

Added helpers that PLAN 3.3 does not list: `MemIo::{open_read, open_write, data, into_data}`, `NullIo::new`, `close_io_handler`, `IoHandler::read_items`.

## Tests and results
- Unit (`cargo test -p lcms-core --lib io::`): 9 pass. Covers read/seek/tell bounds, truncating write in both modes, read-mode writes changing only the copy, empty-block rejection, `read_items` overflow and zero cases, the NULL u32 write limit at `0xFFFFFFF0`, the NULL read wrap (`0x10000 * 0x10001` gives pos `0x10000`), and close returning true.
- Differential (`cargo test -p lcms-diff --test io_handlers`): 7 pass in about 8 s. The C side is driven through the public `cmsIOHANDLER` vtable (mirror of `struct _cms_io_handler`), so no shim is needed.
  - `null_handler_matches_c`: 20,000 random op sequences (Write, Seek, Read, Tell) with boundary values near `0` and `u32::MAX`. Return values, Tell, UsedSpace and ReportedSize are compared after every step.
  - `mem_read_mode_matches_c`: 20,000 cases over a 1 to 64 byte block. Covers zero counts, wrapping products, reads past the end, and writes to the copy. The read bytes and the final whole block are compared.
  - `mem_write_mode_matches_c`: 20,000 cases, capacity 0 to 64. Covers truncation, seeks past the end, UsedSpace and the final bytes.
  - `empty_read_block_fails_in_both`, `empty_write_block_opens_in_both`, `null_write_limit_matches_c`, `close_reports_true_like_c`.
- Mutation check: making `MemIo::write` error on truncation instead of clamping makes `mem_write_mode_matches_c` fail, so the differential test catches that regression.
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `cargo test -p lcms-core`: all pass (185 unit tests in the crate, 3 ignored elsewhere).
- `cargo clippy -p lcms-core -p lcms-diff --all-targets`: no warnings in my files.
- `rustfmt --check` passes on both files.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE entries. None of the C behaviour here is undefined. The C null-pointer checks (`Buffer == NULL`, `Ptr == NULL`) are impossible to express with `&[u8]`, so they need no Rust code.
- The C `'w'` mode takes a caller buffer that may be smaller than `size`. That is C undefined behaviour, and the Rust side allocates the block itself, so it cannot occur.
- Error codes and logging: C reports failures through `cmsSignalError`, which logs. C seek and NULL-write failures return FALSE with no signal. The Rust `IoHandler` has no `Context`, so it returns `Err` (codes `Seek`, `Write` or `Read`) and does not log. Callers that need the log line should call `error::signal_error(ctx, code, msg)`.
- `MemIo::read` with an empty buffer returns `Ok(())` silently, matching C's silent `return 0`. A caller that treats `0` as failure must check `size * count == 0` itself, as C callers do.
- `MemIo::open_read` returns `Err(Read)` for an over-cap or empty block. The message is the C one.

## STUBs
- Created: none.
- Resolved: the `todo!("STUB(io-handlers)")` bodies in `io/mod.rs`. `grep STUB(io-handlers)` finds nothing. No test had `#[ignore = "STUB(io-handlers)"]`, so none were un-ignored.

## Interface notes for the orchestrator (PLAN 3.3 amendment)
- Added `IoHandler::read_items(&mut self, size: u32, count: u32, buf: &mut [u8]) -> Result<u32>`. It is a provided method, so existing implementers and `dyn IoHandler` users are unaffected. The `io-codec` unit should use it for `_cmsRead*` with a size/count pair, so the overflow check is in one place.
- New constructors (PLAN named only the types): `MemIo::open_read`, `MemIo::open_write`, `NullIo::new`, and the free function `close_io_handler`.

## Open issues
- The lcms-std file handler (`FileIo`, unit `std-file-io`) must implement `read_items` too if it wants C's semantics for the file case, which the default provides (checked product, then `read`).
- Helpers that need the close-time save for write-mode profiles (`PhysicalFile`) belong to the std layer, as the spec says.

## Review
Reviewed io/mod.rs line by line against cmsio0.c (NULL and memory handlers). Branches, overflow checks, truncating write, UsedSpace, ReportedSize, seek bound, position-unchanged-on-failed-read all match. No STUB(io-handlers) left. Lib and diff tests (7) pass; wasm32 no_std build OK. No changes needed. Note: write-mode buffer is owned/zeroed (API difference, not behavioral).
