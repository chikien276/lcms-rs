# ps2-crd-api

Files: lcms-rs/lcms-core/src/ps2/mod.rs (replaces the stub root), lcms-rs/lcms-diff/c/shim_ps2.c (appended ref_GetPostScript{CRD,CSA,Resource}, profile kinds 13/14 = Lab->RGB/CMYK B2A), lcms-rs/lcms-diff/tests/ps2_crd_api.rs.

Ported (C names): WriteOutputLUT (write_output_lut), WriteNamedColorCRD (write_named_color_crd), GenerateCRD (generate_crd), cmsGetPostScriptColorResource (get_postscript_color_resource, takes an IoHandler), cmsGetPostScriptCRD (get_postscript_crd), cmsGetPostScriptCSA (get_postscript_csa). Buffer API: `Option<&mut [u8]>`; None = NULL handler (size only), Some = memory handler with truncation. Return value 0 on failure as in C.

Tests: 7 differential tests (sRGB, random-gamma matrix shapers, gray gamma/tabulated, Lab/XYZ/device link/abstract, RGB/CMYK A2B (CRD fails in both), RGB/CMYK B2A with real CRD output, named colours with escapes, error profiles). Each compares CRD and CSA return values and bytes at caps 1/7/100/full-1/full/full+1/4MB, size query, and the IoHandler API (mem and NULL), over 4 intents x flags {0, BPC, NOWHITEONWHITEFIXUP, HIGH/LOWRESPRECALC, NODEFAULTRESOURCEDEF}. All pass in release (about 50 s total).

Fidelity/divergence: none in output. The `% Created:` time comes from an injected `Clock` (UTC), per D13; tests fix both sides to the same instant with TZ=UTC. On failure C leaves partial text in the caller buffer; Rust copies the sink contents to the buffer as well.
STUBs: resolved STUB(ps2-crd-api) in ps2/mod.rs; none created.
Open: lcms-std could supply a SystemClock-based convenience wrapper (local time as C ctime); not done.

## Review
Line-by-line check against cmsps2.c (WriteOutputLUT, WriteNamedColorCRD, GenerateCRD, cmsGetPostScript*): all branches present, no STUBs left, C: doc lines present, no unsafe, no_std ok.
Fixed: run_with_buffer copied the whole internal block over the caller's buffer, zeroing the tail beyond the written bytes (C leaves it untouched). Now copies only the written prefix; the diff test pre-fills buffers with 0xA5 to check this.
Tests re-run in release: 8/8 pass (~76 s); workspace and wasm32 no_std builds ok.
