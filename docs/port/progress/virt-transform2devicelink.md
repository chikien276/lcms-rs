# virt-transform2devicelink

Files: lcms-rs/lcms-core/src/virt/devicelink.rs (STUB replaced), lcms-rs/lcms-diff/tests/virt_transform2devicelink.rs.

Ported (C names): FixColorSpaces, CreateNamedColorDevicelink, cmsAllowedLUT / AllowedLUTTypes, CheckOne, FindCombination, cmsTransform2DeviceLink.
Rust API: `transform_to_device_link(&mut Transform, version, flags)` and `_with_clock`; `fix_color_spaces`, `find_combination`, `check_one`, `ALLOWED_LUT_TYPES`.

Tests: 3 unit tests (table rows, near misses, FixColorSpaces matrix); 3 diff tests comparing saved profile bytes with C
(21 transform pairs x 5 versions x 7 flag sets, transform flag variants, named-color devicelinks). All pass, bit exact.
Diff tests use intents 1 and 3 only (perceptual forces BPC, STUB(bp-detect) not yet ported).

Notes: takes `&mut Transform` (named-colour path changes buffer formats, as in C). Named index passed as u16 (C reads low 16 bits of u32 on LE).
No DIVERGENCEs. No STUBs created; none other resolved.

## Review

Reviewed devicelink.rs line by line against src/cmsvirt.c (FixColorSpaces, CreateNamedColorDevicelink, AllowedLUTTypes table, CheckOne, FindCombination, cmsTransform2DeviceLink): all branches and table rows match; no STUBs remain; no unsafe; no_std ok (wasm32 build passes). Diff and unit tests re-run and pass. No changes needed. Note: perceptual intent (BPC) not diff-tested until bp-detect lands.
