# types-scalars-1

Files: lcms-rs/lcms-core/src/tagtypes/scalars.rs (replaces the STUB header; types-scalars-2 shares this file's module name but writes `scalars2.rs`), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended `types-scalars-1` section after the types-core section), lcms-rs/lcms-diff/tests/types_scalars_1.rs (new), port/DIVERGENCES.md (section types-scalars-1, appended).

Functions ported (C names, all in src/cmstypes.c):
- `Type_XYZ_Read`, `Type_XYZ_Write`, `Type_XYZ_Dup` (`Free` = Drop), `DecideXYZtype` -> `XyzHandler`, `decide_xyz`
- `Type_Chromaticity_Read`, `Type_Chromaticity_Write`, `Type_Chromaticity_Dup`, `SaveOneChromaticity` -> `ChromaticityHandler`, `save_one_chromaticity`
- `Type_ColorantOrderType_Read`, `_Write`, `_Dup` -> `ColorantOrderHandler`
- `Type_UInt8_*` -> `UInt8ArrayHandler`; `Type_UInt32_*` -> `UInt32ArrayHandler`; `Type_UInt64_*` -> `UInt64ArrayHandler`

Handler API: unit structs implementing `TagTypeHandler` (signature, read, write, dup). Values are `TagValue::Xyz`, `Chromaticity`, `ColorantOrder(Vec<u8>)` (always 16 bytes), `U8Array`, `U32Array`, `U64Array`. The registry unit (types-type-registry) should reference the handler structs by name.

Fidelity (replicated from C):
- Array readers: `n = SizeOfTag / itemsize`. A zero count fails (C `_cmsCalloc(0)` returns NULL), and so does a block over 512 MiB (`check_alloc_size`, the `MAX_MEMORY_FOR_ALLOC` cap). Both are tested against C.
- Array readers grow the Vec only as data arrives, so a bogus SizeOfTag cannot allocate ahead of the data.
- Chromaticity: lcms1 recovery when nChans == 0 and SizeOfTag == 32. Y is forced to 1.0. Write emits 28 bytes and ignores Y.
- Colorant order write quirk: the count is the number of non-0xFF entries, but the first `count` slots are written, not the non-0xFF ones.
- Dup on arrays copies `n_items` items. Dup of XYZ, chromaticity and colorant order ignores n, as in C.
- Read failures leave the stream position where C leaves it (XYZ reads 12 bytes at once, chromaticity reads per field, arrays read per item). The diff tests compare the position on failure.

DIVERGENCE(types-scalars-1) (documented in port/DIVERGENCES.md):
1. Colorant order values with fewer than 16 entries: write and dup return `Err(Range)`. C reads past the array.
2. Array writes and dups with `n_items` larger than the vector: `Err(Range)`. C reads past the array.

Not a divergence, API note: a `TagValue` of the wrong variant returns `Err(Internal)`. C would be type confusion.

Tests:
- Unit (lcms-core, `tagtypes::scalars::tests`): 9 tests, all pass in release. They cover XYZ round trip, the 11-byte short read, chromaticity layout and the lcms1 32-byte recovery, colorant order padding, count > 16, short reads, the write quirk, calloc-style zero and cap rejects, trailing bytes, dup bounds and signatures.
- Differential (lcms-diff, `tests/types_scalars_1.rs`): 27 tests, all pass in release in about 0.14 s of test time (39 s with the build). Covers:
  - XYZ read (proptest 1e4, edge lengths), write (1e4, including truncated outputs), dup
  - Chromaticity read exhaustive over all 65536 nChans values at sizes 31, 32, 33, plus the lcms1 layout, and random reads (1e4); write (1e4); dup (1e4)
  - Colorant order read exhaustive over counts 0 to 20 and two large values, plus random (1e4); write (1e4, with frequent 0xFF holes); dup (1e4)
  - u8, u32 and u64 arrays: read over every length 1 to 40 and SizeOfTag 0 to 40, the 512 MiB cap and 32-bit extremes; write and dup (1e4 each); trailing-bytes checks
  - Each compares success, item count, stream position, and values or bytes bit for bit.

Verification:
- `cargo build --workspace`: pass (exit 0).
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: pass.
- `cargo test --release -p lcms-core --lib tagtypes::scalars::tests`: 9 passed.
- `cargo test --release -p lcms-diff --test types_scalars_1`: 27 passed.
- `cargo clippy -p lcms-core --all-targets`: no warnings in scalars.rs.
- No `#[ignore = "STUB(types-scalars-1)"]` tests existed, so none were un-ignored. No STUB(types-scalars-1) markers existed in the tree.

Unrelated failures seen during the run (not this unit): `lcms-core` lib tests `tagtypes::scalars2::tests::u16f16_read_and_write_hand_values` and `date_time_and_measurement_round_trip` fail. Those tests belong to types-scalars-2 and were being written concurrently. The whole-lib `cargo test` therefore reports 2 failures outside this unit.

Open issues:
- scalars.rs was re-read from disk after my first write during the run. The content on disk is my version. The other unit writes scalars2.rs, so no shared-file conflict was observed.
- The `TagValue` enum keeps `ColorantOrder(Vec<u8>)` as in mod.rs. The PLAN text says `[u8; 16]`, and the enum shell was not changed, per types-core's note.
- `HandlerCx::icc_version` is `u32` in mod.rs, while cmstypes-a.md says f64. The scalars handlers do not use it.

## Review

Reviewed line by line against src/cmstypes.c (XYZ, Chromaticity, ColorantOrder, UInt8/32/64). Logic, branch order and failure behavior match C. Both DIVERGENCE entries are marked in code and in DIVERGENCES.md. No STUBs. Tests re-run in release: 27 diff tests and 9 unit tests pass. No changes needed. Verdict: pass.
