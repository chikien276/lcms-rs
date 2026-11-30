# Wave 1 integration gate

| Unit | Status |
|---|---|
| core-sig-consts | pass |
| core-numeric | pass |
| core-cfmt | pass |
| core-half | pass |
| core-md5 | pass |
| diff-harness | pass (fixed: ulp_diff i128) |
| mlu-codec | pass |

- build --workspace: OK
- test --workspace: lcms-core 52 passed/0 failed/1 ignored; lcms-diff 3 + smoke 5 passed
- clippy --workspace (and --all-targets): clean after fixes
- wasm32 no_std: target-missing (not installed)

## Fixes made
- lcms-diff/src/ffi.rs: allow clippy::not_unsafe_ptr_arg_deref on save_profile_to_vec
- lcms-core/src/cfmt.rs: allow clippy::approx_constant in tests

## Open stubs
core-context, core-mtrx, cam02-*, cmssm-gbd, wtpnt, gamma-*, io-codec, io1-*, pcs-*, ps2-*, pack-*/unroll-*, types-*, std-file-io, threaded-scheduler, utils-*, wasm-api.

## Blocking issues
None. Pending: mlu-codec divergence notes for DIVERGENCES.md; differential tests once units land.
