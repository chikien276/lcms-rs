# test-plugin-tags-mpe

Files: lcms-core/tests/plugin_tags_mpe.rs (7 tests), lcms-core/tests/common/plugin_tags_mpe.rs (shared Rust plug-ins),
lcms-core/tests/common/mod.rs (mod line), lcms-diff/c/shim_plugin_tags_mpe.c, lcms-diff/tests/testbed_plugin_tags_mpe.rs (7 diff tests, 2 proptests of 2000 cases).

Ported from testbed/testplugin.c: Type_int_Read/Write/Dup/Free (IntHandler, Free = Drop), tag plug-in descriptors,
CheckTagTypePlugin, EvaluateNegate, StageAllocNegate (Negate StageImpl + custom_stage), Type_negate_Read/Write (NegateHandler),
CheckMPEPlugin. No library code changed; no DIVERGENCEs; no STUBs.

Diff tests: serialized profile bytes (C vs Rust, header date masked), cross reads with and without the plug-in, bit-exact negate eval.
Note: Rust `write_tag` only caches, so writing an MPE tag without the plug-in fails at save time (same as C).
Note: diff test files must reference lcms_diff (c_reference_linked) or the C shim is not linked.
Open: lcms-std/src/cli/transicc.rs had type errors from a concurrent unit at one point (not mine); it cleared later.

## Review
Verdict: pass. Compared against testbed/testplugin.c (Type_int_*, EvaluateNegate, Type_negate_*); faithful, f32 negate bit-exact. No unsafe, no STUBs, no divergences. 7 Rust tests and 7 diff tests (byte-identical profiles, cross reads, proptests) pass with --release. No changes made.
