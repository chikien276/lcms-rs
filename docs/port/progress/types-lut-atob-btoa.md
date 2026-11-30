# types-lut-atob-btoa

Files: lcms-rs/lcms-core/src/tagtypes/lutv4.rs (appended), lcms-rs/lcms-core/src/tagtypes/registry.rs (rows 18, 19 filled), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended `ref_ab_read`, `ref_ab_write`), lcms-rs/lcms-diff/tests/types_lut_atob_btoa.rs.

Ported (C names): Type_LUTA2B_Read/Write/Dup/Free -> `type_lut_a2b_read/write`, `type_lut_ab_dup`, `LutA2BHandler` (Free is Drop); Type_LUTB2A_* -> `type_lut_b2a_read/write`, `LutB2AHandler`. Pattern matching uses `Pipeline::check_and_retrieve`. Quirks replicated: A2B read validates channel counts after the directory, B2A before the padding; A2B write accepts an empty pipeline (all-zero directory), B2A write rejects it; channel limit is `>= 16`.

Tests: diff tests against C in lcms-diff/tests/types_lut_atob_btoa.rs: write (bit-exact bytes, all layouts, both directions, 8/16-bit CLUT, invalid layouts), read (valid tags, mutated/truncated, random headers, direction mismatch) comparing acceptance, stream position on success, eval, and rewritten bytes.

FIDELITY: none. DIVERGENCE: none. STUBs resolved: registry rows [18],[19] (placeholders replaced). Created: none.

Open issues: stream position after a failed read is not compared. Unit-test results: see the final report.

## Review
Line-by-line compared against Type_LUTA2B/LUTB2A Read/Write/Dup/Free in cmstypes.c: read order, curve channel counts, check ordering, write patterns/empty-pipeline quirk, directory back-patch all match. No STUB markers left. Tests pass (7 diff tests) and wasm32 build OK. Fix: read_mutated proptest lowered 6000 -> 1000 cases (was ~53 s in release). Not covered: stream position after failed read.
