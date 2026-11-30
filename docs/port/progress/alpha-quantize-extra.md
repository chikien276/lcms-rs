# alpha-quantize-extra report

## Files
- `lcms-rs/lcms-core/src/alpha/quantize.rs` (new): `quick_saturate_byte`, `from_flt_to_8/16/16se`, `from_hlf_to_8/16/16se`, `from_dbl_to_8/16/16se`.
- `lcms-rs/lcms-core/src/alpha/layout.rs` (new): `true_bytes_size`, `compute_increments_for_chunky`, `compute_increments_for_planar`, `compute_component_increments`, unit tests.
- `lcms-rs/lcms-core/src/alpha/extra.rs` (new): `handle_extra_channels` (C `_cmsHandleExtraChannels`).
- `lcms-rs/lcms-core/src/alpha/mod.rs`: STUBs removed, module declarations and re-exports.
- `lcms-rs/lcms-diff/c/shim_alpha.c`: added `ref_quick_saturate_byte`, `ref_true_bytes_size`, `ref_compute_increments`, `ref_handle_extra`.
- `lcms-rs/lcms-diff/tests/alpha_extra.rs` (new), `port/DIVERGENCES.md` (appended).

## Functions ported
All 15 listed C functions. `_cmsQuickFloor*` and `_cmsQuickSaturateWord` already existed in `fixed.rs` and are reused. The nExtra==1 fast path and the general path are one loop in Rust (identical order and offsets).

## Tests
- Unit: 2 new in layout.rs; `cargo test -p lcms-core alpha` all pass.
- Differential (7, all pass): all 65536 half patterns to 8/16/16SE; float to int on edge list, k/255 and k/65535 neighbours, 1M random bit patterns, 300k dense sweep; double likewise plus near-integer values; `_cmsQuickSaturateByte` 2M values incl. NaN/inf; layout exhaustive over planar x doswap x swapfirst x bytes x channels 0..15 x extra 0..7 x plane sizes; `_cmsHandleExtraChannels` 60k random format/stride pairs (including unknown widths, extra mismatch, flag off, 16+ channels, padded strides) comparing the whole output buffer, plus named cases.
- The existing alpha_convert tests still pass.

## Fidelity / divergence
Bit exact, including NaN (same instruction sequence). See DIVERGENCES.md section alpha-quantize-extra (bounds checks, in_place flag, Result).

## STUBs
Resolved: nine `STUB(alpha-quantize-extra)` quantizers in alpha/mod.rs. None created. No ignored tests existed.

## Open issues
- The transform driver (xform) is not wired to call `handle_extra_channels` here; that belongs to the xform units.
- Builds: workspace, wasm32 no_std OK.

## Review
Reviewed line by line against src/cmsalpha.c: all 15 functions present with C doc lines, f64 promotion and 65535.0f literal handled, planar/chunky increments match (planar has no channelSize>1 guard, matched), early-exit order matches. No STUBs remain. DIVERGENCES recorded. Diff tests (7) and unit tests pass; wasm32 no_std build OK. No changes needed. Verdict: pass.
