# test-xform-helpers

Unit: `test-xform-helpers` (wave 14, module `lcms-core/tests`). Source: `testbed/testcms2.c` lines 5890-6080. Spec: `port/analysis/testcms2-b.md` section 2, row T8.

## Files
- `lcms-rs/lcms-core/tests/common/xform_helpers.rs` (new): the six sweeps, ported.
- `lcms-rs/lcms-core/tests/common/mod.rs`: one `pub mod xform_helpers;` line added (another unit has added `pub mod profiles;` next to it).
- `lcms-rs/lcms-core/tests/xform_helpers.rs` (new): 7 Rust unit tests.
- `lcms-rs/lcms-diff/c/shim_xform_helpers.c` (new): includes `testbed/testcms2.c` unmodified (main renamed) and exports `xh_*` wrappers, `xh_reason()` and `xh_max_err()`.
- `lcms-rs/lcms-diff/tests/testbed_xform_helpers.rs` (new): 4 differential tests. It pulls the Rust helpers in with `#[path = "../../lcms-core/tests/common/mod.rs"]` and links the C reference with `use lcms_diff as _;`.
- `port/progress/test-xform-helpers.md`: this report.

## Functions ported (C -> Rust)
- `Check8linearXFORM` -> `common::xform_helpers::check_8bit_linear(x, n_chan)`
- `Compare8bitXFORM` -> `compare_8bit(x1, x2, n_chan)`
- `Check16linearXFORM` -> `check_16bit_linear(x, n_chan)`
- `Compare16bitXFORM` -> `compare_16bit(x1, x2, n_chan)`
- `CheckFloatlinearXFORM` -> `check_float_linear(h, x, n_chan)` (takes the `Harness` because it updates `max_err`, as C updates `MaxErr`)
- `CompareFloatXFORM` -> `compare_float(h, x1, x2, n_chan)`

Each function carries a `/// C:` doc line. The ramps, tolerances (2, 0x200, 1/65535), titles and `Fail()` texts match C. The 16-bit check returns at the first value where the running maximum exceeds 0x200, as the C loop does.

## Tests added and results
- `cargo test --release -p lcms-core --test xform_helpers`: 7 passed. Identity sweeps pass for 8-bit, 16-bit and float sRGB. Two sRGB identities agree. sRGB to gray fails the 8-bit sweep and the float sweep (with the `Must be` message). Identity against gray fails the compare.
- `cargo test --release -p lcms-diff --test testbed_xform_helpers`: 4 passed, about 0.3 s.
  - `single_transform_sweeps_match_c`: 55 deterministic sweeps over 13 transforms (8/16/float, n = 1..4). Each compares the verdict, the failure text and, for float, `MaxErr` bit for bit.
  - `pair_sweeps_match_c`: 23 deterministic pair sweeps over 8 transform pairs. Same checks.
  - `identity_sweeps_pass_on_both_sides`: sRGB 8-bit and float identities pass on both sides.
  - `ramp_outputs_bit_exact_with_c`: the output of every transform over the full ramp matches C byte for byte (13 transforms x 65535 values).
- Regression: `cargo test --release -p lcms-core --test harness`: 18 passed.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: reported Finished with no errors.

## Determinism rule (why some sweep/format combinations are skipped)
The C sweeps read memory that is not always written:
- 8-bit sweep: all 16 input bytes are set. It reads `n` output bytes, so `n <= out_bytes`.
- 16-bit and float sweeps: only `n` input channels are set (`2n` or `4n` bytes), and the transform reads `in_px` bytes, so `in_px <= set bytes`. The sweep reads `k = 2n` or `4n` output bytes, so `k <= out_px`.

Outside these bounds C reads uninitialised stack memory. The Rust side zero-fills there, so the two cannot match. `deterministic()` in the diff test enforces the bounds, and the skipped cases are not run. Examples: a float sweep on an 8-bit output transform, and a 16-bit sweep on RGB input with `n = 1`. The Rust helpers themselves have no such restriction and are covered by the lcms-core tests.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE entries. The helpers replicate C's comparisons exactly. The differences from C are in test scaffolding only: zero-filled buffers where C has uninitialised ones (no observable effect, see above), and `Result` in place of `Fail()` plus a return code.
- Only the verdict, the failure text and `MaxErr` are compared. C does not expose the intermediate `n2` value, so the text comparison covers it indirectly.

## STUBs
- None created. None resolved. No `STUB(test-xform-helpers)` marker existed in the tree, and no test was ignored for this unit.
- Limitation: the Rust tests use `INTENT_RELATIVE_COLORIMETRIC` and `INTENT_ABSOLUTE_COLORIMETRIC`, not perceptual. A V4 sRGB profile with perceptual intent forces black point compensation in `intents/link.rs` (C `cmscnvrt.c` line 1152), which calls `cmsDetectBlackPoint` through `STUB(bp-detect)` and panics. Perceptual sweeps can be added once bp-detect lands.

## Open issues
- The test/helper coverage depends on the transform units (xform-create, xform-runners). The differential tests passed on the current tree, but a future change in those units that alters sRGB or gray outputs will show up here.
- The C reference is the whole of `testbed/testcms2.c` compiled into `lcms-diff`. Its non-static symbols are renamed (`lcms_xh_*`) in the shim, so it can coexist with `shim_profile_creation.c`, which includes the same file. If a future shim includes `testcms2.c` again, it needs the same renames.

## Review
Line-by-line check against testbed/testcms2.c 5890-6080: all six helpers match (ramps, tolerances, early return in the 16-bit check, float ramp cast, IsGoodFixed15_16 usage). No unsafe, no STUBs, no divergences. Tests rerun in release: 7 core and 4 diff tests pass; wasm32 build OK. No changes needed.
