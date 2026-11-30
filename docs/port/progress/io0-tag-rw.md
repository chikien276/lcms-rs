# io0-tag-rw report
Files: lcms-rs/lcms-core/src/profile/tagrw.rs (impl), profile/mod.rs (io RefCell, TagSlot.read_handler), header.rs/accessors.rs/tagdir.rs (small adaptations), lcms-diff/tests/io0_tag_rw.rs, port/DIVERGENCES.md.
Ported: cmsReadTag, cmsWriteTag, cmsReadRawTag (cmsWriteRawTag/cmsLinkTag wired to dir_*).
Tests: 2 unit tests, 5 diff tests (incl. 5000-case proptest of random tag blobs: raw/cooked/serialized-raw parity with C). All pass in release; wasm32 build ok.
Divergences: see DIVERGENCES.md (io RefCell, failed read keeps payload, read_handler cell).
STUBs resolved: all 5 in tagrw.rs. Open: none known; cooked-value comparison covers XYZ/Signature only.

## Review
Reviewed tagrw.rs line by line against cmsReadTag/cmsWriteTag/cmsReadRawTag/cmsWriteRawTag/cmsLinkTag. All branches present (in-memory path, size<8, no-io, descriptor/avoid-check, base type, handler record before read, elem-count check; write delete/raw/link/decide_type/dup; raw read unread/raw/serialize). No STUB(io0-tag-rw) left. DIVERGENCES entries match the code. Build, 5 diff tests, wasm32 build pass. No changes needed. Note: cooked parity checked only for XYZ/Signature, others by raw serialization parity.
