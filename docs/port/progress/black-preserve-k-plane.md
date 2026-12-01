# black-preserve-k-plane

Files: lcms-rs/lcms-core/src/intents/kplane.rs (PreserveKPlaneParams -> struct, BlackPreservingSampler -> black_preserving_sample, BlackPreservingKPlaneIntents -> black_preserving_k_plane_intents + KPlaneLinker); wired in intents/link.rs (BuiltinLink::KPlane). DefaultIntents table already lives in registry.rs.
Tests: lcms-diff/tests/intents_kplane.rs (3 tests, pass in release): intents 13..15 vs C through _cmsLinkProfiles; stage structure + eval16 on grid, pure-K ray, random points; 0..3 trailing CMYK devicelinks; fallbacks.
FIDELITY: f32/f64 mix kept as in C; sampler return ignored as in C; debug ColorimetricLab/BlackPreservingLab/MaxError retained. Reverse-eval hint copied (C aliases Outf).
DIVERGENCE: none. STUBs resolved: STUB(black-preserve-k-plane) in link.rs and kplane.rs.
Open: TAC-limited and reverse-eval-failure branches not targeted explicitly (random points exercise whatever the synthetic profiles hit).

## Review
Line-by-line vs cmscnvrt.c (BlackPreservingSampler, BlackPreservingKPlaneIntents): branches, f32/f64 mixing, TAC ratio, hint aliasing, devicelink trimming all match. No STUBs left, no unsafe, no_std ok, no divergences. Workspace build, wasm32 build and 3 release diff tests pass. Verdict: pass (no changes).
