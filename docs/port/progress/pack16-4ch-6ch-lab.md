# pack16-4ch-6ch-lab

Files: lcms-rs/lcms-core/src/pack/pack16_fixed.rs, lcms-rs/lcms-diff/tests/pack16_4ch_6ch_lab.rs, lcms-rs/lcms-diff/c/shim_pack.c (16 REF_PACK), port/DIVERGENCES.md.
Ported 16 functions of src/cmspack.c (Pack6*, Pack4*, PackLabV2_8, PackALabV2_8, PackLabV2_16). One DIVERGENCE (bounds-checked stores).

## Review
- Compared every function line by line with C: channel order, REVERSE_FLAVOR applied after FROM_16_TO_8 in Pack4BytesReverse, native-endian word stores, ALab skip byte untouched, return offsets: all match.
- Helpers (from_16_to_8, fom_lab_v4_to_lab_v2, change_endian, reverse_flavor_*) match C macros. No unsafe, no_std OK, no STUB markers left for this unit.
- Divergence entry present in DIVERGENCES.md.
- Ran: 5 unit tests pass; 18 diff tests pass (207s); wasm32 no_std build OK.
- No changes needed.
