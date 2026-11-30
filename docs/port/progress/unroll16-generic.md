# unroll16-generic report
Files: lcms-rs/lcms-core/src/pack/unroll16_generic.rs (impl + 4 unit tests), lcms-rs/lcms-diff/tests/unroll16_generic.rs (new), lcms-rs/lcms-diff/c/shim_pack.c (appended `ref_unroll16_generic`), port/DIVERGENCES.md (appended).
Ported: UnrollChunkyBytes, UnrollPlanarBytes, UnrollAnyWords, UnrollAnyWordsPremul, UnrollPlanarWords, UnrollPlanarWordsPremul (`unroll_*` snake_case, `Unroll16` signature, `pos` = byte offset).
Tests: 6 proptest differential tests (1e5 cases each, random format words nChan 1..15, Extra 0..7, all swap/flavor/endian/premul flags, random buffers and strides) all pass bit-exact; 4 unit tests pass.
Fidelity: quirks kept (reverse before unpremul in byte unrollers, after in word ones; alpha_factor 0 leaves v; SwapFirst rotation only in chunky bytes / AnyWords, not premul; planar words only DoSwap skips extras; planar premul alpha index nChan*Stride/2).
DIVERGENCE: word premul with Extra==0 uses alpha 0xFFFF instead of an OOB read (see DIVERGENCES.md).
STUBs: resolved STUB(unroll16-generic); none created. Note: lcms-diff test files must reference `lcms_diff` (`use lcms_diff as _;`) to link the C lib.
Open issues: none from this unit; other units' files transiently broke the build during work.

## Review
Line-by-line against cmspack.c: all 6 functions match (quirk ordering, rotation, alpha index, advance). Fixed one fidelity bug: the Extra==0 alpha shortcut also fired when ExtraFirst (C reads word 0, in bounds); the divergence is now limited to Extra==0 && !ExtraFirst, and the diff tests now cover Extra==0 && ExtraFirst. DIVERGENCES.md updated. Tests re-run and pass.
