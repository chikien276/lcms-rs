# virt-oklab
Files: lcms-rs/lcms-core/src/virt/oklab.rs, lcms-rs/lcms-diff/tests/virt_oklab.rs
Ported: cmsCreate_OkLabProfile (create_oklab_profile, create_oklab_profile_with_clock).
Tests: 2 unit tests, 2 diff tests (header; AToB0/BToA0 pipelines eval16 + float, 20000 points each, bit-exact). All pass.
Not testable yet: Transform::new is STUB(xform-create), so tests compare the pipelines directly.
FIDELITY/DIVERGENCE: none. C error-path leaks replaced by RAII.
STUBs: none created/resolved. Open issues: none.

## Review
Reviewer checked oklab.rs line by line against cmsCreate_OkLabProfile: constants verbatim, stage order for BToA0/AToB0 identical, header setup identical, no STUBs left, no_std-clean, no unsafe. Diff tests (header + bit-exact pipelines) and unit tests re-run and pass; wasm32 no-default-features build OK. No changes needed. Verdict: pass.
