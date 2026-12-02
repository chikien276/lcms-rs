# virt-common-simple report

Files touched (all under the repository root unless noted):
- lcms-core/src/virt/common.rs (new): set_text_tags, set_seq_desc_tag, is_pcs; 4 unit tests.
- lcms-core/src/virt/simple.rs (new): gray, linearization devicelink, Lab v2, Lab v4, XYZ, NULL creators, each with a clock-less and a `_with_clock` variant; 12 unit tests.
- lcms-core/src/virt/mod.rs: STUB(virt-common-simple) module-root marker replaced with a doc line; added `pub mod common;` and `pub mod simple;` (other pub mod lines untouched).
- lcms-diff/c/shim_virt.c (new): replaces src/cmsvirt.c in the build; exports ref_SetTextTags, ref_SetSeqDescTag, ref_IsPCS. Only one shim may include cmsvirt.c, so later virt units add wrappers here.
- lcms-diff/tests/virt_common_simple.rs (new): 14 differential tests.
- docs/port/DIVERGENCES.md: appended a `virt-common-simple` section (one entry).

Functions ported (C names):
- SetTextTags -> common::set_text_tags
- SetSeqDescTag -> common::set_seq_desc_tag
- IsPCS -> common::is_pcs
- cmsCreateGrayProfile(THR) -> simple::create_gray_profile(_with_clock)
- cmsCreateLinearizationDeviceLink(THR) -> simple::create_linearization_device_link(_with_clock)
- cmsCreateLab2Profile(THR) -> simple::create_lab2_profile(_with_clock)
- cmsCreateLab4Profile(THR) -> simple::create_lab4_profile(_with_clock)
- cmsCreateXYZProfile(THR) -> simple::create_xyz_profile(_with_clock)
- cmsCreateNULLProfile(THR) -> simple::create_null_profile(_with_clock)
Non-THR wrappers dropped (no ContextID). Lab2/Lab4/XYZ build on virt::rgb::create_rgb_profile_with, as in C.

Tests:
- Unit (lcms-core, `cargo test --release -p lcms-core --lib virt::`): 18 pass (9 from this unit, the rest from virt-rgb-srgb and virt-oklab).
- Diff (`cargo test --release -p lcms-diff --test virt_common_simple`): 14 pass. Covers:
  - IsPCS exhaustive over u16 plus u32 extremes.
  - SetTextTags and SetSeqDescTag byte-exact, proptest over printable ASCII (256 cases each, versions 2.1/3.4/4.0/4.4).
  - Gray (wp x TRC grid), Lab2/Lab4 (wp grid and random wp proptest), XYZ, NULL, linearization (1..15 channels, unknown color space, longer curve array): byte-exact with the creation date zeroed.
  - Clock variants: byte-exact, unnormalized, against C with the fixed time.
  - Zero-table NULL-profile curve: exhaustive 16-bit eval.
- No #[ignore] STUB(virt-common-simple) tests existed to un-ignore.
- Checks: `cargo build --workspace` OK; `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` OK.

FIDELITY/DIVERGENCE notes:
- DIVERGENCE(virt-common-simple): linearization with a curve array shorter than nChannels. C reads out of bounds; Rust returns Err(Range). Longer arrays: first nChannels used, as in C.
- QUIRK replicated (not a divergence), and a correction to the analysis spec (docs/port/analysis/cmsvirt.md section 2 says SetSeqDescTag writes Manufacturer "Little CMS" and Model=arg). In C, cmsAllocProfileSequenceDescription leaves Manufacturer/Model/Description NULL, and cmsMLUsetASCII(NULL, ...) returns FALSE without writing. So C writes empty manufacturer and model MLUs, and the model argument is ignored. Rust matches the bytes (diff-tested).
- Clock-less constructors use the zero date (existing DIVERGENCE(io0-profile-struct)); nothing new.
- No FIDELITY tolerances: all comparisons are byte-exact.

STUBs created: none.
STUBs resolved: STUB(virt-common-simple) module-root marker in virt/mod.rs.

Open issues / notes for the orchestrator:
1. virt/rgb.rs (virt-rgb-srgb, already landed) has its own private copy of set_text_tags. It can switch to `virt::common::set_text_tags` (same bytes). Not changed here because that file is owned by another unit.
2. The virt-transform2devicelink, virt-oklab and virt-sampled-clut units must add their C wrappers to lcms-diff/c/shim_virt.c, not a second shim that includes cmsvirt.c (that would duplicate symbols).
3. `virt::common::is_pcs` is the shared IsPCS for FixColorSpaces (virt-transform2devicelink).

## Review
- Compared common.rs and simple.rs line by line with src/cmsvirt.c: all 9 functions present, tag/header order matches C, /// C: doc lines present, no STUB(virt-common-simple) markers remain.
- SetSeqDescTag quirk (NULL MLUs) and the short-curve-array DIVERGENCE are recorded and correct.
- Ran: cargo build --workspace OK; diff tests virt_common_simple 14/14 pass (release); lcms-core virt:: unit tests 18 pass; wasm32 no_std build OK.
- No code changes needed.
