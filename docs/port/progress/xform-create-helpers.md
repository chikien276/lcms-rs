# xform-create-helpers

Files: lcms-core/src/xform/create_helpers.rs (new), xform/mod.rs (mod line), xform/create.rs (`change_buffers_format` body now calls the helper; the other STUB(xform-create) bodies untouched), lcms-diff/c/shim_xform.c (appended wrappers), lcms-diff/tests/xform_create_helpers.rs, docs/port/DIVERGENCES.md.

Ported (C names): AllocEmptyTransform (`alloc_empty_transform`), GetXFormColorSpaces (`get_xform_color_spaces`), IsProperColorSpace (`is_proper_color_space`), NormalizeXYZ (`normalize_xyz`), SetWhitePoint (`set_white_point`), cmsChangeBuffersFormat (`change_buffers_format`, reached as `Transform::change_buffers_format`). Test hook `Transform::builtin_kernel_index`.

API for xform-create: `alloc_empty_transform(ctx, Option<Pipeline>, intent, &mut in, &mut out, &mut flags) -> Result<Transform>` (entry/exit data, white points, sequence, intent, adaptation left at zero defaults for xform-create to fill; plug-in factories, optimizer, formatters, kernel choice, flag mutation, alpha check, worker all done).

Tests: unit-level diff tests (xform_create_helpers.rs): IsProperColorSpace exhaustive over 18 spaces x 32 PT x 17 channel counts x extra; Normalize/SetWhitePoint 20k proptest cases + D50 default; GetXFormColorSpaces 20k random chains (0..5 profiles); AllocEmptyTransform matrix over 25 formats x 25 x 15 flag sets without a lut and with 3->3 / 3->1 CLUT lut, ChangeBuffersFormat matrix, 5k random cases comparing kernel, formats, flags, original flags, formatter presence, pipeline stage count.
Fidelity: bit-exact. Divergences: see DIVERGENCES.md (single formatter slot in plug-in branch; no UserData).
Open: random-lut test skips shapes whose pipeline channels disagree with the format (C optimizer asserts, user error). No STUB(xform-create-helpers) markers existed. cargo build of the workspace currently fails in opt/matshaper.rs (Mat3/Vec3 private import, other unit).

## Review
Line-by-line comparison against src/cmsxform.c: all six functions match C branch for branch (plug-in loop, optimizer call, float/16-bit formatter and kernel selection, CAN_CHANGE_FORMATTER, alpha check, GetXFormColorSpaces, IsProperColorSpace, Normalize/SetWhitePoint, ChangeBuffersFormat). No STUB markers remain. Divergences (single formatter slot in plug-in branch, no UserData) are recorded.
Fix: the normalize/set_white_point proptest generated f64::INFINITY, on which the C NormalizeXYZ loop never terminates (the test hung). Replaced with f64::MAX. All 7 diff tests pass in release (~22 s); workspace and wasm32 builds OK.
