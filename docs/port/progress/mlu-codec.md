# mlu-codec
Files: lcms-rs/lcms-core/src/named/codec.rs (replaced STUB header).
Ported: strTo16 -> str_to_16 / str_to_16_slice, strFrom16 -> str_from_16, decodeUTF8 -> decode_utf8 (returns Vec<WChar>; size = len),
encodeUTF8 -> encode_utf8 (Option<&mut [u8]> out, exact size/clipping semantics, compacted writes), mywcslen -> wcslen. `WChar = i32`.
Tests: 6 unit tests (quirks: stray continuation, surrogates, >0x10FFFF drop, clipping, lone surrogates, negative wchar). All pass.
Differential tests: not written (lcms-diff harness not available; statics are not exported from C anyway, so they must be driven via cmsMLUsetUTF8/getUTF8 once mlu-store/mlu-get exist). No C-captured goldens; expectations hand-derived from C source.
DIVERGENCE(D10): encode_utf8 writes bounded by out.len(); wcslen returns slice len if no NUL. Not added to DIVERGENCES.md (benign bounds guards).
STUBs: none. Open: decode_utf8 can return empty for non-empty input; mlu-store must treat as zero-length entry.

## Review
Line-by-line check against cmsnamed.c strTo16/strFrom16/decodeUTF8/encodeUTF8/mywcslen: all branches, casts, shifts, surrogate handling, clipping conditions (including 1-byte branch lacking max_chars>0 check) match. No code changes needed. Tests re-run and pass. wasm32 build skipped by coder (target missing). Minor: no_std ok (alloc only). Divergence notes remain undocumented in DIVERGENCES.md (benign).

## Differential follow-up
lcms-diff/tests added (see port/progress/diff-followup-wave12.md); all bit-exact vs C, no mismatches, no Rust changes.
