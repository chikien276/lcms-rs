# virt-rgb-srgb report
Files: lcms-rs/lcms-core/src/virt/rgb.rs (impl), lcms-rs/lcms-diff/tests/virt_rgb_srgb.rs.
Ported: cmsCreateRGBProfileTHR (create_rgb_profile / _with_clock / _with), Build_sRGBGamma (build_srgb_gamma), cmsCreate_sRGBProfileTHR (create_srgb_profile / _with_clock). Non-THR wrappers dropped.
Tests: 1 unit, 4 diff (sRGB byte-exact; sRGB gamma exhaustive 16-bit; 4 wp x 4 primaries (incl. singular) x 4 TRC modes incl. link-tag identity, byte-exact with date zeroed; reopen).
Notes: TRC identity link uses core::ptr::eq on the three &ToneCurve. SetTextTags is a private copy in rgb.rs (virt-common-simple owns the shared one; not available when written). Clock-less constructors use zero date (existing DIVERGENCE(io0-profile-struct)); no new divergences.
STUBs resolved: STUB(virt-rgb-srgb) in virt/rgb.rs. Open: none.

## Review
Reviewed rgb.rs line by line against cmsvirt.c: tag order (Red, Blue, Green colorants), TRC link-tag identity logic, V4.4 header, Build_sRGBGamma constants, sRGB text-tag override all match. No STUB markers remain. Only deviation: C ignores _cmsAdaptationMatrix failure (uses uninitialised CHAD); Rust returns an error (benign). Diff tests (4) pass in release, wasm32 build OK. No changes needed.
