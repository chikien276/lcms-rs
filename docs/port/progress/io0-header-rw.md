# io0-header-rw
Files: lcms-rs/lcms-core/src/profile/header.rs (new body), profile/mod.rs (open_mem/open_io moved to header.rs), lcms-rs/lcms-diff/c/shim_io0_version.c (appended wrappers: ref_compatible_types, ref_push_tag_slot, ref_write_header), lcms-rs/lcms-diff/tests/io0_header_rw.rs, port/DIVERGENCES.md.
Ported: _cmsReadHeader (read_header), _cmsWriteHeader (write_header), CompatibleTypes (compatible_types), cmsOpenProfileFromMem(THR) (Profile::open_mem), cmsOpenProfileFromIOhandler(2)THR (Profile::open_io).
Tests: 11 unit tests (header.rs), 8 diff tests (3 proptests x 20000 cases: structured, mutated, random bytes; edge cases; IO-handler variants; write_header byte-exact over random fields/slots; CompatibleTypes over all pairs of ~60 signatures). All pass in release. Workspace and wasm32 no_std builds OK.
Hidden test hooks (pub, doc(hidden)): compatible_tag_sigs, Profile::push_raw_tag_slot, raw_tag_link, write_header_to.
Notes: read errors from the handler propagate as Err (C returns FALSE). "size field incorrect" is a ctx warning, as in C. Last compatible earlier link wins, as in C. Write date bytes compared excluding the 12 date bytes in the diff (placeholder date D13).
DIVERGENCE: see DIVERGENCES.md (io0-header-rw): zero date on write-mode open_io, io taken during read.
STUBs: resolved STUB(io0-header-rw) in mod.rs. Created none; a temporary local descriptor lookup was replaced by tagtypes::tags::get_tag_descriptor once types-tag-registry landed.
Open: write_header is pub(crate) for io0-save; header plugin read failure maps to ErrorCode::Read, write failure to Write (C signals nothing).

## Review
Reviewed header.rs line by line against cmsio0.c (_cmsReadHeader, _cmsWriteHeader, CompatibleTypes, open_mem/open_io). All branches match (wrapping offset+size check, last-compatible-link wins, duplicate check, warning-only corruption, placeholder skipping on write). No STUBs remain. Diff tests (8) and unit tests (15) pass in release; wasm32 no_std builds. No changes needed. Verdict: pass.
