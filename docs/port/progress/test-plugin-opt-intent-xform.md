# test-plugin-opt-intent-xform

Files: lcms-rs/lcms-core/tests/common/plugin_opt_intent_xform.rs (plug-ins), lcms-rs/lcms-core/tests/plugin_opt_intent_xform.rs (8 tests),
lcms-rs/lcms-diff/c/shim_plugin_opt_intent_xform.c, lcms-rs/lcms-diff/tests/testbed_plugin_opt_intent_xform.rs (5 diff tests),
`pub mod plugin_opt_intent_xform` in tests/common/mod.rs.

Ported (testbed/testplugin.c): FastEvaluateCurves, MyOptimize, CheckOptimizationPlugin, MyNewIntent, CheckIntentPlugin,
TrancendentalTransform, TransformFactory, CheckTransformPlugin. Plug-ins are implemented as Optimizer / IntentLinker /
TransformFactory + TransformKernel trait impls.

Tests: core checks plus negative cases (gamma 2.2 declined by MyOptimize, perceptual intent default path, RGB fall-through, RGB8 output
declined by the transform plug-in). Diff tests compare Rust vs C (verbatim plug-ins in the shim, ctx dup chain as in the C checks) for all
256 gray inputs over several gammas and intents, plus sRGB RGB8 fall-through. All bit-exact, all pass in release. Workspace and wasm32 no_std builds pass.

No DIVERGENCEs, no STUBs (none existed for this unit). Note: FastEvaluateCurves box_clone returns None to mirror C's NULL DupDataFn.

## Review

Reviewed against testbed/testplugin.c: all 8 functions ported faithfully (MyOptimize branches, ICCIntents remap, gray bypass, 0x42 kernel, Gray8 factory); shim is verbatim. Ran core tests (8) and diff tests (5) in release: all pass. No STUBs, no DIVERGENCEs, no unsafe. No changes needed.
