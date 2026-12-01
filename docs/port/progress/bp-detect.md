# bp-detect

Files: lcms-rs/lcms-core/src/samp/detect.rs (new), samp/mod.rs (`pub mod detect`), lcms-rs/lcms-diff/tests/bp_detect.rs (new). Un-ignored STUB(bp-detect) tests in testbed_profile_builders.rs, testbed_formatters_float_half.rs, icc_link.rs, gmt_detect.rs, bench_speed.rs; bp_helpers.rs no longer skips v4 perceptual/saturation combos.

Ported: cmsDetectBlackPoint, cmsDetectDestinationBlackPoint (as `(bool, CieXyz)` returning functions).
Tests: bp_detect.rs (2 diff tests: 12 profile kinds x 6 intents x 2 flags, bit-exact). Previously ignored tests now pass in release (bench_speed, icc_link, gmt_detect, testbed_*, xform_create, gmt_ktone, bp_helpers).
Divergence: CMS_USE_PROFILE_BLACK_POINT_TAG branch not ported (off by default). See DIVERGENCES.md.
STUBs: none remaining for bp-detect.
Note: an earlier attempt had left detect.rs referencing a nonexistent `black-point-tag` feature and missing lab helpers; fixed. lcms-diff build was briefly broken by shim_plugin_formatters.c (another unit); it built fine later.

## Review

Reviewed detect.rs line by line against cmssamp.c: both functions faithful (branch order, cmsmin/cmsmax operand order, NaN-negated check, monotonic loop 254..1, fit thresholds, n<3 gate). No unsafe, no_std OK, no STUB(bp-detect) in code (two stale comment mentions in tests only). bp_detect diff tests pass in release; wasm32 build OK. Transient lcms-std build error from another unit resolved on retry. No changes needed.
