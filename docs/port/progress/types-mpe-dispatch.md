# types-mpe-dispatch

Files: lcms-core/src/tagtypes/mpe.rs (impl + 5 unit tests), tagtypes/registry.rs (row [22] now &MpeHandler), lcms-diff/c/shim_cmstypes.c (ref_mpe_rw, appended), lcms-diff/tests/types_mpe_dispatch.rs (5 tests incl. 20000-case proptest), lcms-diff/tests/types_registry.rs (removed MPE and DICT from PENDING_SIGS; DICT was registered by another unit).

Ported: SupportedMPEtypes (SUPPORTED_MPE_TYPES, with MpeIgnoredHandler/MpeMatrixHandler/MpeClutHandler wrappers; curve handler from mpe_curves), ReadMPEElem, Type_MPE_Read/Write/Dup, Type_MPE_Free (Drop), _cmsAllocMPETypePluginChunk (folded into Context), _cmsRegisterMultiProcessElementPlugin (register_mpe_type, get_mpe_handler).

Tests: byte-exact diff vs C for valid pipelines (round trip), every truncation, header fields, element signatures, random byte mutations. All pass in release.
DIVERGENCE: bACS/eACS write/dup return Err instead of NULL call.
Open: none.

## Review
Line-by-line against C (ReadMPEElem, Type_MPE_Read/Write/Dup/Free, SupportedMPEtypes order, plug-in lookup): all branches present (channel bounds, count > 50, channel recheck, u16 ElemCount cast, directory patch, alignment, unknown-type errors, skip for bACS/eACS). No STUB(types-mpe-dispatch) markers remain. DIVERGENCEs recorded. Workspace build, wasm32 no_std build, mpe unit tests (20) and diff tests (types_mpe_dispatch 5, types_registry 4) all pass in release. No changes needed.
