# test-plugin-header

Files: lcms-core/tests/plugin_header.rs (2 tests), lcms-diff/c/shim_plugin_header.c,
lcms-diff/tests/testbed_plugin_header.rs (1 differential test).
Ported from testbed/testplugin.c: ReadHeaderPluginSample, WriteHeaderPluginSample, CheckHeaderPlugin.
Differential test: the C plug-in and CheckHeaderPlugin body run via shim (ph_run); every accept/reject outcome,
write counts (1/3/5), read count (1), byte size and serialized bytes (date and profile ID masked) match Rust.
The incomplete-plug-in cases (NULL read/write) are compile-time guarantees with the HeaderHandler trait.
No library code changed; no DIVERGENCEs; no STUBs. Core test was already present from a prior run; verified passing.
Open issue: lcms-std transicc.rs (other unit) had transient type errors during the run; unrelated.

## Review

Checked the three C functions and the CheckHeaderPlugin sequence line by line against testbed/testplugin.c. The Rust test and the C shim are faithful: write counts 1/3/5, read count 1, displaced-cursor behaviour, the ICC 5.1 rejection and the 4.4/4.5 default limits. Both test binaries pass in release. No STUBs, no DIVERGENCEs, no unsafe beyond the FFI call. The incomplete-plug-in cases are compile-time guarantees. No changes needed.
