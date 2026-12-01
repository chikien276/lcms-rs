# virt-sampled-clut report

Files: lcms-rs/lcms-core/src/virt/sampled.rs (STUB replaced), lcms-rs/lcms-diff/c/shim_virt.c (added ref_InkLimitingSampler, ref_bchswSampler), lcms-rs/lcms-diff/tests/virt_sampled_clut.rs (new).

Ported: InkLimitingSampler -> ink_limiting_sampler; cmsCreateInkLimitingDeviceLink(THR) -> create_ink_limiting_device_link(_with_clock); bchswSampler -> bchsw_sampler; BCHSWADJUSTS -> BchswAdjusts; cmsCreateBCHSWabstractProfile(THR) -> create_bchsw_abstract_profile(_with_clock).

Tests: 3 unit, 7 diff (samplers vs C grid + 20k proptest; profile bytes identical, creation date zeroed; error paths). All pass in release.

Notes: ink limit out of 1..400 is clamped and construction continues (C also signals an error; not emitted). WhitePointFromTemp failure returns Err (C uses an uninitialized value). No DIVERGENCES.md entry beyond that behaviour spec'd in units.json. No STUBs created. Build, wasm32 no_std build OK.

## Review

Reviewed sampled.rs line by line against cmsvirt.c (InkLimitingSampler, cmsCreateInkLimitingDeviceLinkTHR, bchswSampler, BCHSWADJUSTS, cmsCreateBCHSWabstractProfileTHR). Arithmetic, branch order, clamping, tag order and header setup match. Added missing `// DIVERGENCE(virt-sampled-clut)` source tag (entry already in DIVERGENCES.md). Diff tests (7) and unit tests (3) pass in release; wasm32 no_std build OK; no STUBs remain.
