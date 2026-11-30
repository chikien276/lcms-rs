# types-type-registry

Files: lcms-rs/lcms-core/src/tagtypes/registry.rs, lcms-rs/lcms-diff/c/shim_types_registry.c, lcms-rs/lcms-diff/tests/types_registry.rs.
Ported: GetHandler (find_handler), _cmsGetTagTypeHandler, _cmsRegisterTagTypePlugin (non-NULL), SupportedTagTypes (signature table + AliasHandler; rows empty until handler units fill them), DupTagTypeList/_cmsAllocTagTypePluginChunk folded into Context.
Open: built-in rows empty until handler units append; NULL-form plugin clear has no equivalent; diff tests need `use lcms_diff as _;`.

## Review
- Verified the 36 signatures and their order against src/cmstypes.c lines 5939-5974: match.
- Lookup order (plugins newest first, then builtins) matches GetHandler.
- 6 lib tests pass, 2 diff tests pass, 1 ignored (pending handler rows). wasm32 no_std build OK.
- No numeric content, no unsafe, no DIVERGENCE. No fixes needed.
