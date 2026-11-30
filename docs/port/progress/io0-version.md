# io0-version
Files: lcms-rs/lcms-core/src/profile/version.rs, lcms-rs/lcms-diff/c/shim_io0_version.c (replaces src/cmsio0.c in the C build; any other unit needing static cmsio0.c helpers must add wrappers there), lcms-rs/lcms-diff/tests/io0_version.rs.
Ported: BaseToBase (base_to_base), cmsSetProfileVersion/cmsGetProfileVersion (Profile::set_version/version), _validatedVersion (validated_version([u8;4]) -> host u32), validDeviceClass, SupportedICCVersion, ReadHeaderPlugin, WriteHeaderPlugin (pub(crate), for io0-header-rw / io0-save).
Tests: 5 unit tests, 7 diff tests (exhaustive BaseToBase 0..200k, exhaustive _validatedVersion over 2 bytes x 3 reserved patterns, version sweep 0..99.99, proptest Get over any u32). All pass.
Notes: no FIDELITY/DIVERGENCE. (u32)floor() out-of-range casts saturate in Rust (UB in C). STUBs: none created/resolved (version.rs was an empty stub marker).
Open: shim TU single-owner issue for cmsio0.c statics. Workspace build was affected by other units' in-flux files during the run.

## Review
Reviewed version.rs line by line against cmsio0.c (BaseToBase, _validatedVersion, validDeviceClass, SupportedICCVersion, Read/WriteHeaderPlugin, cmsSet/GetProfileVersion): all branches and constants match, /// C: docs present, no STUBs left, no_std OK, no unsafe. Saturating (u32)floor cast noted as UB-in-C only (acceptable). Diff tests and unit tests pass in release; wasm32 build OK. No changes needed.
