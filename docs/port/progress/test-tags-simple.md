# test-tags-simple

Files: lcms-rs/lcms-core/tests/tags_simple.rs (20 tests), lcms-rs/lcms-diff/tests/testbed_tags_simple.rs (4 tests, saved bytes and raw/cooked compare against C).
No STUBs, no DIVERGENCEs. Note: read_tag on unregistered sig with 7-byte payload returns Err where C returns NULL (cooked compare skipped).

## Review
Reviewed all 19 functions against testbed/testcms2.c; values, branches and tag lists match. Ran both test files with --release (20 + 4 pass), wasm32 build passes. No changes needed.
