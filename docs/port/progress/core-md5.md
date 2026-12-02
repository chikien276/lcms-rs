# Unit report: core-md5 (src/cmsmd5.c -> lcms_core::md5)

## Files touched
- `lcms-core/src/md5.rs` (replaced the `//! STUB(core-md5)` file; no other files edited)
- `docs/port/progress/core-md5.md` (this report)
- Nothing under `src/`, `include/`, or `plugins/` was read or modified. `plugins/` was not touched.

## Functions ported (C names, all with `/// C:` doc lines)
- `F1`, `F2`, `F3`, `F4` (macros) -> `f1`, `f2`, `f3`, `f4` (inline fns)
- `STEP` (macro) -> `step` (returns new w; caller rotates roles)
- `cmsMD5_Transform` -> `md5_transform` (private; RFC 1321 64-step loop with K[64] and S[64] tables copied from the C constants; word index schedule 0/(5i+1)/(3i+5)/(7i) mod 16)
- `cmsMD5alloc` -> `Md5::new` (also `Default`)
- `cmsMD5add` -> `Md5::update`
- `cmsMD5finish` -> `Md5::finalize(self) -> [u8; 16]` (consumes self, replacing `_cmsFree`)
- Extra helper (not in C): `md5::digest(&[u8]) -> [u8; 16]` one-shot convenience.
- `byteReverse`: not ported. It is a no-op on little-endian and only does work under `CMS_USE_BIG_ENDIAN`. The port uses `from_le_bytes`/`to_le_bytes`, which always emit the standard digest byte order.
- `cmsMD5computeID`: NOT in this unit's function list. units.json folds `md5_profile_id` into the profile I/O unit (io1/io0 area). That unit calls `Md5` directly.

## Tests added (all pass: `cargo test -p lcms-core md5` -> 5 passed)
- `rfc1321_vectors`: RFC 1321 A.5 suite (7 vectors).
- `chunking_is_irrelevant`: 300-byte input split at 0,1,3,55,56,57,63,64,65,127,128,129,299,300, plus byte-at-a-time.
- `c_golden_patterned_inputs`: 14 lengths (0..300) with `data[i] = i*7+3`. Golden values captured from the C library.
- `c_golden_padding_boundaries`: `'a' * n` for n in 55, 56, 63, 64, 119, 120. Golden values captured from C.
- `empty_update_is_noop`.

## How the golden values were produced
- lcms-diff has no `build.rs` yet (diff-harness not built), so differential tests are not wired. Per the task, C-captured golden values are used instead.
- The C reference was built out of tree in the scratchpad (`.../scratchpad/md5ref/`): all `src/*.c` compiled with `cc -O2 -std=c99 -ffp-contract=off -DCMS_NO_REGISTER_KEYWORD -I include -I src`, plus a shim `main` that calls the real `cmsMD5alloc`/`cmsMD5add`/`cmsMD5finish`. No C source was edited.
- Every golden value was cross-checked against Python `hashlib.md5` (run with `-I`). All agree.

## Checks
- `cargo test -p lcms-core md5`: 5 passed, 0 failed.
- `rustfmt --check` applied to md5.rs (formatted in place).
- `cargo clippy -p lcms-core --all-targets`: no warnings in md5.rs.
- `cargo build -p lcms-core --no-default-features`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: NOT run. The target is not installed (E0463 on libm), and rustup is not available here, so per the task instructions I skipped it.
- `grep -n "STUB\|todo!" md5.rs`: none.

## FIDELITY / DIVERGENCE notes
- No FIDELITY tolerances. MD5 is pure integer arithmetic, so it is exact by construction.
- No DIVERGENCE markers. Behavior matches C for every input the C API can accept.
- Length counter: C keeps `bits[2]` as two u32 words and takes `len` as `cmsUInt32Number`. The port uses one `u64` bit count (`len_bits`) with wrapping add. For any single `update` call of length < 2^32 this equals the C value exactly, which is the only case the C API can express. Calls on slices over 4 GiB work in Rust and are not reachable from C.
- The transform is a 64-iteration loop, not 64 unrolled `STEP` calls. The round functions, constants, shifts, and word schedule are the same, and the (a,b,c,d) role rotation mirrors the C argument rotation. Integer ops are order-independent, so this is exact.
- The C `cmsMD5finish` frees the context. The Rust `finalize(self)` consumes it, so no free is needed.
- Serialization for the profile ID is not implemented here (see above). The spec's note that `cmsMD5computeID` restores the whole header struct applies to the profile unit, not this one.

## STUBs created
None. The `STUB(core-md5)` marker in md5.rs is removed.

## Open issues
- wasm32 no_std check not run (target not installed), as noted above.
- Differential tests against lcms-diff are not written. When diff-harness lands, add `lcms-diff/tests/md5.rs` driving `Md5` and the C `cmsMD5*` functions with proptest, comparing bit for bit.
- `cmsMD5computeID` belongs to the profile I/O unit (folded there per units.json). It needs `Md5::update` and `finalize` from this module.

## Review
- Verdict: pass (no code changes).
- Checked K[64], word-index schedule and round-function mapping against all 64 STEP lines in src/cmsmd5.c by script: all match. Rotation amounts and role rotation verified by hand.
- update/finalize match C branch by branch (partial-block fill, pad_len < 8 split, length in LE after padding). u64 bit count equals C bits[0]/bits[1] carry logic.
- no_std: only core/alloc (alloc only in tests); no unsafe; no STUBs remain. `/// C:` doc lines present.
- `cargo test -p lcms-core md5`: 5 passed. wasm32 build not run (target not installed).
- Minor: byteReverse intentionally not ported (LE-independent via from_le_bytes). Differential tests still pending diff-harness.

## Differential follow-up
lcms-diff/tests added (see docs/port/progress/diff-followup-wave12.md); all bit-exact vs C, no mismatches, no Rust changes.
