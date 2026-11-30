# cgats-cube

Files: lcms-rs/lcms-core/src/cgats/cube.rs (replaces the STUB header), lcms-rs/lcms-diff/tests/cgats_cube.rs, port/DIVERGENCES.md (appended).

Ported: ReadNumbers (`It8::read_numbers`), ParseCube (`It8::parse_cube` -> `CubeParts`), cmsCreateDeviceLinkFromCubeFileTHR bytes form (`create_device_link_from_cube`, `create_device_link_from_cube_with_clock`).

Tests: 3 unit tests in cube.rs; 7 differential tests in lcms-diff/tests/cgats_cube.rs (sizes 2..65, 1D+3D, domains incl. max==min, titles, CRLF, range/video-range/size errors, truncated/extra data, lexer errors, 300-case proptest). Accept/reject, description, stage count and float pipeline output (bit-exact on a 343-point grid) are compared to `cmsCreateDeviceLinkFromCubeFile`. All pass (release).

DIVERGENCE: see port/DIVERGENCES.md "cgats-cube". FIDELITY: f64 normalisation narrowed to f32, BGR-reversed CLUT, domain index follows nums index, ParseCube TRUE on lexer SynError.

STUBs created: none. Resolved: STUB(cgats-cube) in cube.rs.

Open issues:
- Writing AToB0 fails in Rust with UnknownExtension 'mAB ' until the LutAtoB tag type (types-lut-atob-btoa) is registered, so `create_device_link_from_cube` returns Err for every valid cube today. The diff test compares the parsed pipeline directly and, once the writer exists, also compares the full profile (header fields and read-back pipeline). Profile bytes cannot be compared yet: Profile::save_to_vec is still STUB(io0-save).
- Unrelated build break seen in another unit: opt/mod.rs imports missing `crate::lut::OptEval`.

## Review
Reviewed cube.rs line by line against cmscgats.c (ReadNumbers, ParseCube, CreateDeviceLinkFromCubeFileTHR): all branches, index order (shaper i+k*n, CLUT reversed), f64->f32 narrowing, size bounds, Check/SynError flow match. No code changes needed. Added one DIVERGENCE note (C returns the partial profile on late write failure). Diff tests (7) and unit tests (3) pass in release; wasm32 no_std build OK; no STUB(cgats-cube) left.
