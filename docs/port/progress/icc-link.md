# icc-link report

Files: lcms-rs/lcms-core/src/intents/link.rs (new body), lcms-rs/lcms-diff/tests/icc_link.rs.

Ported: DefaultICCintents (`default_icc_intents`), _cmsDefaultICCintents (`cms_default_icc_intents`, `DefaultIccLinker`),
_cmsLinkProfiles (`link_profiles`: BPC rules on a private copy of the BPC array, SearchIntent dispatch, plug-in or built-in).

Tests: lcms-diff/tests/icc_link.rs: 1500-case proptest of random 1-4 profile chains (sRGB v2/v4, gray, Lab2/4, XYZ, two random-LUT CMYK
profiles, RGB devicelink; all four ICC intents, adaptation states, NONEGATIVES) compared with C `_cmsLinkProfiles` and
`_cmsDefaultICCintents` (NULL-ness, stage types/channels, eval16/evalf bit-exact); fixed chains; error paths. All pass.

Divergences: none. Slices replace C parallel arrays; length shorter than the profile count returns Err(Range) instead of UB.

STUBs: link_profiles dispatches BuiltinLink::KOnly / KPlane to todo!("STUB(black-preserve-k-only)" / "STUB(black-preserve-k-plane)")
until those units land. BPC with real detection is blocked by STUB(bp-detect) (pcs.rs ConversionProfile for Profile); test
`bpc_chains` is #[ignore = "STUB(bp-detect)"] and chain tests avoid V4 perceptual/saturation (forced BPC) and BPC=true.
Resolved: STUB(icc-link).

## Review
Line-by-line comparison against cmscnvrt.c (DefaultICCintents, _cmsDefaultICCintents, _cmsLinkProfiles): all branches present (device link/abstract/named n==1, input vs PCS direction, abstract i>0 ComputeConversion, NONEGATIVES clip, output channel check, BPC forcing, SearchIntent dispatch). No numeric code; no divergences needed. Tests run in release: 3 pass, 1 ignored (STUB(bp-detect)). Workspace and wasm32 builds OK. No changes made. Open: K-only/K-plane dispatch todo!() until those units land; BPC diff coverage pending bp-detect.
