# test-tags-complex

Files: lcms-rs/lcms-core/tests/tags_complex.rs (14 tests), lcms-rs/lcms-diff/tests/testbed_tags_complex.rs (10 diff tests).
Ported (testcms2.c): CheckLUT, CheckMPE, CreateSegmentedCurve, CheckUcrBg, CheckCRDinfo, CheckProfileSequenceTag, CheckProfileSequenceIDTag, CheckOneStr, SetOneStr, CheckICCViewingConditions, CheckVCGT, CheckDictionary24, CheckDictionary16 (+ helpers Check16LUT, CheckFloatLUT, AddIdentityCLUTfloat).
Diff tests: per case, saved bytes (date normalised), raw tag bytes, and cooked values equal C. Pipelines evaluated bit-exact over all 65535 grey inputs (16-bit and float), VCGT estimate_gamma bit-exact, dictionaries/MLUs/sequences/viewing conditions compared field by field.
No STUBs, no DIVERGENCEs. All pass in release; wasm32 core build passes.
Notes:
- CheckDictionary16 (unused in C driver): C cmsReadTag returns NULL for it (empty non-NULL value entry), so the C check could never pass. Rust matches (read fails); the Rust test asserts that, and the diff test asserts C returns NULL.
- CheckDictionary24 Pass 2 in C only logs string mismatches but returns 1; the Rust port fails the check on mismatch (stricter, same intent).
- CMS_DONT_USE_INT64 branches dropped (attributes u64).
