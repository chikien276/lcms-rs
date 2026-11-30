# pcs-xyz-lab
Files: lcms-rs/lcms-core/src/pcs/lab.rs; lcms-rs/lcms-diff/tests/pcs_lab.rs.
Ported (C names): cmsXYZ2xyY, cmsxyY2XYZ, f, f_1, cmsXYZ2Lab, cmsLab2XYZ, L2/ab2 float/Fix V2/V4, Clamp_* V2/V4,
cmsLabEncoded2Float(V2), cmsFloat2LabEncoded(V2), XYZ2Fix, cmsFloat2XYZEncoded, XYZ2float, cmsXYZEncoded2Float.
Rust API: xyz_to_xyy, xyy_to_xyz, xyz_to_lab(Option<&white>,..), lab_to_xyz, lab_encoded_to_float(_v2), float_to_lab_encoded(_v2), float_to_xyz_encoded, xyz_encoded_to_float.
Tests: 2 unit, 8 differential (exhaustive u16 decode/round-trip, sweeps around rounding points, proptest 1e5 incl. NaN/inf). All bit-exact (NaN compared as is_nan).
Divergences: none. Stubs: STUB(pcs-xyz-lab) in lab.rs resolved; none created.
Notes: C externs take CieXyz/CieLab by pointer; types lack #[repr(C)] (rustc improper_ctypes warning, layout is 3 x f64 in practice). Consider adding #[repr(C)] to the plain! macro in types.rs (owned by core-structs).

## Review
Verdict: pass. Line-by-line comparison against src/cmspcs.c: all 26 functions match (association order, constants, clamp order, NaN passthrough, pow via math::pow, quick_saturate_word). No STUB markers remain; no divergences. Diff tests (8) and unit tests (2) re-run and pass; wasm32 no_std build OK. Open: #[repr(C)] on CieXyz/CieLab/CieXyY (core-structs) still suggested to silence improper_ctypes warnings.
