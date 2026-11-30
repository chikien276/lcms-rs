# types-ps-misc

## Files touched
- `lcms-rs/lcms-core/src/tagtypes/misc.rs`: replaced the STUB header with the implementation and unit tests.
- `lcms-rs/lcms-diff/c/shim_cmstypes.c`: appended a `types-ps-misc` section (`psm_*` wrappers around the four C handlers, plus build-from-raw-data writers). No existing section was changed.
- `lcms-rs/lcms-diff/tests/types_ps_misc.rs`: new differential test file.
- `lcms-rs/lcms-diff/tests/types_ps_misc.proptest-regressions`: created by a failing run (empty UcrBg description). Kept, because it replays that case.
- `port/DIVERGENCES.md`: appended a `types-ps-misc` section (2 entries).
- `port/progress/types-ps-misc.md`: this report.

## C functions ported
| C | Rust |
|---|---|
| `Type_UcrBg_Read` | `misc::read_ucr_bg` (+ private `read_curve16`) |
| `Type_UcrBg_Write` | `misc::write_ucr_bg` |
| `Type_UcrBg_Dup` / `_Free` | `misc::dup_ucr_bg` / `Drop` |
| `ReadCountAndString` | `misc::read_count_and_string` |
| `WriteCountAndString` | `misc::write_count_and_string` |
| `Type_CrdInfo_Read` / `_Write` | `misc::read_crd_info` / `misc::write_crd_info` |
| `Type_CrdInfo_Dup` / `_Free` | `misc::dup_crd_info` / `Drop` |
| `Type_Screening_Read` / `_Write` | `misc::read_screening` / `misc::write_screening` |
| `Type_Screening_Dup` / `_Free` | `Clone` / `Drop` (via `ScreeningHandler`) |
| `Type_ViewingConditions_Read` / `_Write` | `misc::read_viewing_conditions` / `misc::write_viewing_conditions` |
| `Type_ViewingConditions_Dup` / `_Free` | `Copy` / `Drop` (via `ViewingConditionsHandler`) |

Handler structs `UcrBgHandler`, `CrdInfoHandler`, `ScreeningHandler` and `ViewingConditionsHandler` implement `TagTypeHandler` for the four signatures. Their registration belongs to the type-registry units, which were not touched.

## Tests
- Core unit tests (`cargo test --release -p lcms-core --lib tagtypes::misc`): 10 pass. They cover UcrBg round trip and size rules (zero curve, 32000/32001 text, 32760/32761 curves), the empty-description write failure, CrdInfo round trip, size accounting, missing-section fallback, Screening clamp and the 16-channel write limit, ViewingConditions round trip, and handler type checks.
- Differential tests (`cargo test --release -p lcms-diff --test types_ps_misc`): 14 pass.
  - Read and re-serialize against the C handlers, for all four kinds: fixed boundary cases plus proptest (3000 cases each) with curve counts, text lengths and NULs, tag-size deltas, arbitrary size values including negative-as-i32, and truncated streams. These compare the success or failure status, `n_items`, the position after the read and the re-written bytes.
  - Dup: C `Type_*_Dup` followed by the C writer, against the Rust dup followed by the writer, for all four kinds.
  - Writers on C-built objects: UcrBg (1 to 300 entries, with and without description), CrdInfo (every section mask 0..31), Screening (0..16 channels), ViewingConditions (random XYZ in ±30000).
  - The maximum UcrBg (two 32760-entry curves and a 32000-byte text) is compared bit for bit.
- wasm32 no_std build: `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` passes.
- `cargo build --workspace` passes. clippy on lcms-core and lcms-diff reports nothing for my files. rustfmt applied to my two files.

## FIDELITY / DIVERGENCE notes
- **Replicated: UcrBg write fails for an empty description.** In C, `TextSize` is 0, `_cmsMalloc(0)` returns NULL, and `MemoryWrite` rejects a NULL pointer. The differential test found this. Rust returns `Err(Write)`.
- **Replicated: empty strings are stored as one NUL wide char.** `cmsMLUsetASCII("")` stores a single 0 wchar, so an empty CrdInfo section or UcrBg description is written as `\0\0`. The Rust MLU code gives the same result.
- **Replicated: CrdInfo missing sections use the `cmsMLUgetASCII` best-match fallback.** A section missing from an MLU that has other "PS" entries returns the first "PS" entry. A write fails only when the MLU has no entries.
- **Replicated: Screening read clamps `nChannels` to 15 silently.** `Type_Screening_Read` ignores `SizeOfTag`, as C does.
- **Dup of UcrBg with an empty MLU description.** C stores a NULL description. Rust stores `Mlu::alloc(0)`, which fails the write the same way (FIDELITY, not a divergence).
- **DIVERGENCE(types-ps-misc) 1: Screening write with more than 16 channels** returns `Err(Range)`. C reads past the 16-slot array (UB). Recorded in `port/DIVERGENCES.md`.
- **DIVERGENCE(types-ps-misc) 2: CrdInfo string stream check before allocation.** Same result as C, which fails at the short read after allocating `Count + 1` bytes. Recorded in `port/DIVERGENCES.md`.
- Size arithmetic: the UcrBg size bookkeeping stays in `i32`, as in C. The `size_t` products of C cannot wrap, because curve counts are checked against 32760 before any product is formed. The CrdInfo `Count + 4` comparison uses u64.

## STUBs
- Resolved: `STUB(types-ps-misc)` in `lcms-core/src/tagtypes/misc.rs` (the header was replaced). No `#[ignore = "STUB(types-ps-misc)"]` tests existed. None were created, and none remain in the tree.

## Open issues
- The workspace briefly failed to build because of another unit's edit to `lcms-core/src/tagtypes/tags.rs` (an unbalanced `]` at line 529). It was not my file, so I waited and did not touch it. It builds again.
- The handlers are not yet registered in `SUPPORTED_TAG_TYPES`. That belongs to `types-type-registry`.

## Review
Reviewed misc.rs line by line against Type_UcrBg_*, ReadCountAndString/WriteCountAndString, Type_CrdInfo_*, Type_Screening_*, Type_ViewingConditions_* in src/cmstypes.c. All branches, size checks and error orders match; both DIVERGENCEs are recorded and marked. No STUB markers remain, no unsafe, no_std clean. Re-ran: 14 diff tests and 10 unit tests pass, wasm32 no_std build passes. One earlier diff run was SIGKILLed once (likely transient memory pressure from concurrent units; C CrdInfo can allocate up to 4 GB for a huge Count); two reruns passed. No code changes needed.
