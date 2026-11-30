# types-cicp-mhc2

## Files
- `lcms-rs/lcms-core/src/tagtypes/video.rs`: STUB replaced. Handlers, free functions, and unit tests (7).
- `lcms-rs/lcms-diff/c/shim_cmstypes.c`: appended section `types-cicp-mhc2` (8 `ref_cm_*` wrappers). Shim TU is unchanged otherwise.
- `lcms-rs/lcms-diff/tests/types_cicp_mhc2.rs`: new, 12 differential tests.
- `port/DIVERGENCES.md`: appended section `types-cicp-mhc2`.
- This report.

No changes to `types.rs` or `tagtypes/mod.rs`. The existing `Mhc2` and `VideoSignalType` structs are used as they are, including the `curve_entries` field.

## C functions ported
| C | Rust |
|---|---|
| `Type_VideoSignal_Read` | `type_video_signal_read(io, size_of_tag)` |
| `Type_VideoSignal_Write` | `type_video_signal_write(io, &v)` |
| `Type_VideoSignal_Dup` | `type_video_signal_dup(&v)` (copy) |
| `Type_VideoSignal_Free` | `Drop` |
| `SetIdentity` | `set_identity(&mut [[f64;4];3])` (pub) |
| `CloseEnough` | `close_enough(a, b)` (pub) |
| `IsIdentity` | `is_identity(&[[f64;4];3])` (pub) |
| `Type_MHC2_Free` | `Drop` |
| `Type_MHC2_Dup` | `type_mhc2_dup(&Mhc2)` (Clone, fails for 0 entries) |
| `WriteDoubles` | private `write_doubles` |
| `Type_MHC2_Write` | `type_mhc2_write(io, &Mhc2)` |
| `ReadDoublesAt` | private `read_doubles_at` |
| `Type_MHC2_Read` | `type_mhc2_read(io)` |

Handler structs for the registry units: `VideoSignalHandler` (signature `TagTypeSig::CICP`) and `Mhc2Handler` (signature `TagTypeSig::MHC2`). They implement `TagTypeHandler`. They are not registered here; the registry units own that.

`set_identity`, `close_enough` and `is_identity` are `pub` rather than private, so the lcms-diff crate can test them. The spec asked for private.

## Tests
- Unit tests in `video.rs` (7): IsIdentity tolerance boundary, cicp round trip bytes and wrong-size rejection, MHC2 zero and oversized entries rejected, identity matrix not stored (offset 0) with exact byte layout and final position (`tables_pos + 16`), short curve rejected, dup rejects zero entries, `read_doubles_at` restores position. All pass in release.
- Differential tests (12, all pass in release, binary about 26 s):
  - cicp read (50k proptest, incl. wrong `SizeOfTag` and short streams: result, position and fields), write (50k, incl. truncated buffers: result, position and full buffer bytes), dup, and fixed cases.
  - IsIdentity (50k, matrices near identity with deltas at and around 1/65535, NaN and inf) and CloseEnough (50k).
  - MHC2 read (20k structured blobs with valid or hostile offsets, truncation, and CurveEntries 0, 4096, 4097, any u32; plus 20k random byte blobs): ok flag, position on success, and all values bit-exact.
  - MHC2 write (20k, entries 0..40 and 4096, arbitrary curves, identity / near-identity / arbitrary matrices, output buffers of 65536 bytes or 1..700): ok flag, final position, and the whole output buffer compared with C.
  - MHC2 dup (20k) and fixed cases.

## FIDELITY / DIVERGENCE
- FIDELITY: `Type_MHC2_Read` rejects `CurveEntries == 0`. C allocates the curves with `_cmsCalloc(0, 8)`, and `_cmsCallocDefaultFn` returns NULL for a zero total, so the C read fails too. Confirmed by the diff test.
- FIDELITY: `Type_MHC2_Dup` fails for zero entries. C's `_cmsDupMem(size 0)` returns NULL. Confirmed by the diff test.
- FIDELITY: the final stream position after `Type_MHC2_Write` is `tables_pos + 16`, as in C. The position is not restored to the end of the data. The diff test compares the position, and the byte buffers, with C.
- FIDELITY: the io position on a failed MHC2 read is not compared. Only success is compared.
- FIDELITY: the test feeds the handlers after an 8-byte seek (Rust) or `Seek(8)` (C), which is how the tag reader calls them.
- DIVERGENCE(types-cicp-mhc2): `type_mhc2_write` returns `Err(Range)` when any curve is shorter than `curve_entries`. C reads past the end of the array (UB). Recorded in `port/DIVERGENCES.md`.
- `Type_VideoSignal_Read` with `SizeOfTag != 4` fails before reading in both C and Rust. The position is compared.

## STUBs
- Resolved `STUB(types-cicp-mhc2)` in `lcms-core/src/tagtypes/video.rs`. No `#[ignore = "STUB(types-cicp-mhc2)"]` tests existed, so none were un-ignored. `grep` finds no STUB markers for this unit.
- None created.

## Verification
- `cargo build --workspace`: passes.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: passes.
- `cargo test --release -p lcms-core --lib tagtypes::video`: 7 passed.
- `cargo test --release -p lcms-diff --test types_cicp_mhc2`: 12 passed.
- rustfmt is clean on both files.
- One transient failure during the session: `lcms-core/src/tagtypes/tags.rs` (owned by another unit) had a syntax error at line 529. It was fixed by its owner, and the workspace then built. My change did not cause it.

## Open issues
- The registry units must register `VideoSignalHandler` and `Mhc2Handler` (`tagtypes::video`).
- The tag writer (cmsio0 owner) must account for MHC2 leaving the stream at `tables_pos + 16`, as C does. The diff test checks this only inside the type handler, not in a full tag save.
- `AGENTS.md` does not exist in this repository. The user's global instruction asks for it to be read first. `port/PLAN.md` records the same finding.

## Review
- Reviewed video.rs line by line against src/cmstypes.c (cicp read/write/dup, SetIdentity, CloseEnough, IsIdentity, MHC2 dup/read/write, WriteDoubles, ReadDoublesAt). All branches, offsets (base = tell-8, +8 skip), non-restored position after write, and the 4096 limit match. No STUBs left. no_std clean (alloc only), no unsafe.
- Reran: lcms-diff types_cicp_mhc2 (12 passed), lcms-core video unit tests (7 passed), wasm32 build ok.
- No fixes needed. Minor: set_identity/close_enough/is_identity are pub for shim testing (acceptable).
