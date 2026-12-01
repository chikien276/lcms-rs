# test-plugin-context

Files: lcms-core/tests/plugin_context.rs (14 tests), lcms-std/tests/plugin_context_threads.rs (3),
lcms-diff/tests/testbed_plugin_context.rs (6 differential, incl. 256-case proptest and gray8 all-256 check).
Ported from testbed/testplugin.c: DupContext, CheckSimpleContext, CheckAlarmColorsContext,
CheckAdaptationStateContext, FreeProfileUserData/CheckProfileUserData, CheckAllocContext (drop smoke test),
CheckMutexPlugin (Send+Sync thread test). No library code changed; no DIVERGENCEs; no STUBs.
Dropped by design: C "caller keeps ownership when no free callback" case (Rust ownership moves).

## Review
Re-ran all three test targets in release: all pass (14 / 3 / 6). No unsafe in core/std tests; unsafe in the
diff test is FFI to the C reference only. Tests are meaningful (drop counting, dup independence, C-vs-Rust
sequences). No issues found; no fixes needed. This file was created by the reviewer since the coder did not write it.
