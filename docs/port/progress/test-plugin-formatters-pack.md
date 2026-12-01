# test-plugin-formatters-pack

Files: lcms-core/tests/common/plugin_formatters.rs (TYPE_RGB_565, my_unroll565, my_pack565, Factory565In/Out,
formatters_plugin_context), lcms-core/tests/plugin_formatters.rs (7 tests), lcms-diff/c/shim_plugin_formatters.c,
lcms-diff/tests/testbed_plugin_formatters.rs (5 differential tests), `pub mod plugin_formatters` in tests/common/mod.rs.

Ported (testbed/testplugin.c): my_Unroll565, my_Pack565, my_FormatterFactory, my_FormatterFactory2,
CheckFormattersPlugin, CheckMethodPackDoublesFromFloat (test2.icc via include_bytes fixture; the GRAY_8-only
full-transform plug-in is not installed since it never applies to Lab -> CMYK).

Diff tests: unroll over all 65536 pixels vs C, pack over 65536 mixed inputs vs C, CheckFormattersPlugin body
and exhaustive null-transform vs C. All bit-exact; all pass in release. wasm32 no_std build and workspace build pass.
Fix this run: shim used _cmsTRANSFORM (needs internal header); changed to struct _cmstransform_struct*.
The diff test needs a lcms_diff symbol reference so the C lib is linked (c_reference_linked test).
No DIVERGENCEs, no STUBs. Earlier attempt apparently failed from a network issue; leftover work completed here.

## Review
Line-by-line check of my_Unroll565, my_Pack565, both factories, CheckFormattersPlugin and CheckMethodPackDoublesFromFloat against testbed/testplugin.c: arithmetic order, casts and floor usage match; the omitted GRAY_8-only full-transform plug-in is irrelevant to Lab->CMYK. No STUBs, no unsafe in core tests (unsafe only in FFI diff calls), no DIVERGENCEs. Ran plugin_formatters (7 pass), testbed_plugin_formatters (5 pass, exhaustive vs C), wasm32 no_std build ok. No changes needed.
