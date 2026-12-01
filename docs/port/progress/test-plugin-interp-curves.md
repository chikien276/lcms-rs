# test-plugin-interp-curves

Files: lcms-core/tests/plugin_interp_curves.rs (6 tests), lcms-diff/tests/testbed_plugin_interp_curves.rs
(9 differential tests, 3 with proptest, 2000-5000 cases), lcms-diff/c/shim_plugin_interp_curves.c.
Ported from testbed/testplugin.c: Fake1Dfloat, Fake3D16, my_Interpolators_Factory, CheckInterp1DPlugin,
CheckInterp3DPlugin, my_fns, my_fns2, Rec709Math, Rec709Plugin, CurvePluginSample(2), CheckParametricCurvePlugin.
No library code changed; no DIVERGENCEs; no STUBs.

Differential: interpolation outputs compared bit-exact (f32 bits / u16) for table sizes 2, 3, 11, 256, a dense grid and
random tables, with and without the plug-in; 3D CLUT with random tables; parametric types 1000/1010/1020/709 forward and
reversed, layered-context build success matching C, unknown types failing on both sides. sin/cos/atan/pow/floor in the
Rust plug-ins use lcms_core::math (same libm as the C ref routing in c/ref_libm.h). tan/asin/acos are not routed in C, so
both sides use the host libm for them.

Notes: the analysis' suggested Rec709 params {1/0.45, 1/1.099, 0.099/1.099, ...} give NaN with the (R-P2)/P1 form of
Rec709Math. Tests use {1/0.45, 1.099, -0.099, 4.5, 0.018}. A diff test file that uses no lcms_diff item needs
`use lcms_diff as _;` or the C library is not linked. The C error path bug (double delete of ctx) is not reproduced.
Extra Rust-only tests: fallback to built-in interpolators for unsupported shapes, parent-drop independence, Rec709 round trip.

## Review
Reviewed the Rust plug-ins against testbed/testplugin.c (Fake1Dfloat f32 product, Fake3D16, factory, my_fns, my_fns2,
Rec709Math, check routines). All faithful, no STUBs, no unsafe, no library changes. Reran scoped release tests:
6 core tests and 9 diff tests pass. No fixes needed.
