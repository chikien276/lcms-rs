# cam02-api report

## Files touched
- `lcms-rs/lcms-core/src/cam02.rs`: added `D_CALCULATE`, `Surround` (+ `from_u32`, private `parameters`), `ViewingConditions`, `impl Cam02 { new, forward, reverse }`, module doc line updated. The kernel helpers and the existing `tests` module are unchanged. Two unit tests were added in `api_tests`.
- `lcms-rs/lcms-diff/tests/cam02_api.rs` (new): differential tests. Declares its own repr(C) mirrors of `cmsCIEXYZ`, `cmsJCh` and `cmsViewingConditions`, and calls the exported C `cmsCIECAM02Init/Done/Forward/Reverse` from `src/cmscam02.c`.
- No C files, registry tables or STUB markers were touched. No `STUB(cam02-api)` marker existed in the tree and no test was `#[ignore]`d for this unit.

## C functions ported
- `cmsCIECAM02Init` becomes `Cam02::new(&ViewingConditions) -> Cam02`. It is infallible because the allocation is gone. It keeps the surround switch, the order n, z, Nbb, FL, then D (only if `d == D_CALCULATE`), then Ncb = Nbb, then the four in-place white steps.
- `cmsCIECAM02Forward` becomes `Cam02::forward(&self, CieXyz) -> CieJCh`.
- `cmsCIECAM02Reverse` becomes `Cam02::reverse(&self, CieJCh) -> CieXyz`.
- `cmsCIECAM02Done` becomes `Drop`. `Cam02` owns no memory, so no `Drop` impl is needed and none was written.

## Tests
- Unit (`cargo test -p lcms-core cam02`, 7 pass): surround default branch (0 and 99 map to Average), F/c/Nc table, D_CALCULATE sentinel (-1 computes D, other values are verbatim), white gives J = 100 exactly, forward/reverse round trip within 1e-3, Send and Sync.
- Differential (`cargo test -p lcms-diff --test cam02_api`, 4 pass, 3.5 s):
  - `init_grid_forward_reverse`: 4 whites x 3 Yb x 5 La x raw surrounds {0,1,2,3,4,99} x 6 D values = 2160 models, each run on 175 XYZ points and 5 JCh points.
  - `reverse_jch_grid`: 7 J x 7 C x 17 h grid for 4 whites and 4 (La, surround) pairs.
  - `forward_special_points`: zero, negative zero, tiny, white, NaN, infinity, scaled white.
  - `random_models_and_points`: proptest, 20,000 cases over random whites, Yb, La, raw surround, D (including -1), XYZ and JCh.
  - Every comparison is bit-exact, with NaN equal to NaN. The Rust reverse is also checked on the C forward output.
- Kernel regression (`cargo test -p lcms-diff --test cam02_kernel`): 4 pass.
- `cargo build --workspace`: finished with no errors (existing warnings only).
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finished.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE was introduced and `port/DIVERGENCES.md` was not edited.
- The C `cmsViewingConditions.surround` is a raw `u32`. Rust takes a `Surround` enum, and C's `default:` (any value other than 2, 3, 4, including 0 and 99) maps to `Average`. `Cam02.surround` stores the enum's discriminant (1 to 4), not the raw C value. The field is not read by any computation and is not exposed through the C API, so output is identical. The differential test passes raw values through `Surround::from_u32` on the Rust side.
- `D_CALCULATE` keeps the exact `== -1.0` comparison, as the spec requires.
- The white chroma from `Forward` is about 1.2 for D65 at La = 63.66 (D < 1, so the adaptation is partial). This is what C produces and is checked bit-exact. It is not zero.
- The API uses the kernel's `Cam02` and `Cam02Color` types unchanged. `cam02-kernel` already requires `CieXyz`/`CieJCh` from `types`, and the API now imports them too.

## STUBs
- Created: none. Resolved: none.

## Open issues
- None for this unit.

## Review
- Compared Init/Forward/Reverse line by line with cmscam02.c: surround table, step order, D_CALCULATE exact compare, in-place white updates all match. Differential tests (4) re-run and pass bit-exact; wasm32 no_std build ok. No changes needed.
- Note: Cam02.surround stores enum discriminant (unread by any computation); acceptable.
