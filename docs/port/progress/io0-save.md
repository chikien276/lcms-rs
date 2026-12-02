# io0-save report
Files: lcms-core/src/profile/save.rs (SaveTags, SetLinks, cmsSaveProfileToIOhandler, cmsSaveProfileToMem, cmsCloseProfile core, cmsMD5computeID), profile/header.rs (added `write_header_dir`, `write_header` delegates), lcms-diff/tests/io0_save.rs, docs/port/DIVERGENCES.md.
Tests: 3 unit tests in save.rs, 7 diff tests (testbed unmodified copy, read-all-then-save, short buffer truncation, MD5 ID + header restore, built placeholder profile with raw/link/delete/version change, open-modify-save) all pass in release; byte-exact vs C (date normalised for placeholder profiles).
Notes: read-all test skips profiles with mAB/mBA tags (lutv4 handler not ported yet by another unit). Save is &self (see DIVERGENCES). STUB(io0-save) resolved: save_to_vec, save_to_io, compute_md5_id.
Open: none.

## Review
Reviewed save.rs line by line against SaveTags, SetLinks, cmsSaveProfileToIOhandler, cmsSaveProfileToMem, cmsMD5computeID: branches match (link skip, blind copy with offset!=0 check, raw size from pass-1 dir, DecideType, missing handler warn+continue, alignment, header restore on all MD5 paths). No STUB(io0-save) left. DIVERGENCE recorded. Diff tests (7) and unit tests pass in release; wasm32 no_std build OK. No changes needed.
