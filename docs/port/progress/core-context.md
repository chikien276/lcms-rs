# core-context
Files: lcms-rs/lcms-core/src/context.rs, lcms-core/src/lib.rs (re-export ContextBuilder), lcms-diff/src/ffi.rs (context decls), lcms-diff/tests/context.rs.
Ported: cmsCreateContext (ContextBuilder::build), cmsDupContext (Context::dup deep copy; Clone stays Arc/COW), cmsDeleteContext (Drop), cmsGetContextUserData, cmsUnregisterPluginsTHR (unregister_plugins), cmsPluginTHR (register/register_all), _cmsRegisterParallelizationPlugin, _cmsRegisterHeaderPlugin, and the other register* glue (prepend/replace slots), alarm/adaptation atomics.
Notes: curve plugin function list capped to MAX_TYPES_IN_LCMS_PLUGIN (CappedCurves); intent description truncated to 255 bytes. Magic/version/NULL-callback failures cannot occur (type system), register returns Ok always. Added pub(crate) plugin accessors (interp_plugin, curve_plugins, ...) for owning modules.
Tests: 5 unit tests, 2 diff tests (alarm codes, adaptation state, dup, user data, unregister vs C), all pass. wasm32 no_std build ok.
STUBs resolved: register, register_all, unregister_plugins. None created. No DIVERGENCES.

## Review
Reviewed context.rs line by line against cmsplugin.c/cmserr.c semantics: defaults (alarm 0x7F00x3, adaptation 1.0), newest-first prepend, single-slot replace, unregister leaves alarm/adaptation/user data/log, dup deep-copies atomics. No STUB(core-context) markers remain. Build, unit tests (5), diff tests (2) and wasm32 no_std build all pass. No fixes needed.
