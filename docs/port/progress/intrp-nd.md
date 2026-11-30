# intrp-nd
Files: lcms-rs/lcms-core/src/intrp/nd.rs, lcms-rs/lcms-diff/tests/intrp_nd.rs, port/DIVERGENCES.md (appended).
Ported: Eval4Inputs, Eval4InputsFloat, Eval5..15Inputs (16-bit), Eval5..15InputsFloat. Generic recursion over (table, domain, opta) slices; pub fns eval_N_inputs[_float], plus lerp16_for/lerp_f32_for selectors (for the params factory).
Tests: lcms-diff intrp_nd (diff_16, diff_float): n=4..15, several grid shapes, 1/3/4 outputs, random/edge/tie inputs, bit-exact vs C; pass in debug (overflow checks) and release.
Divergences: see DIVERGENCES.md. STUBs: none created; the STUB(intrp-nd) header in nd.rs resolved. Open: intrp-params-factory should wire lerp16_for/lerp_f32_for.

## Review
Reviewed nd.rs line by line against cmsintrp.c (Eval4Inputs, Eval4InputsFloat, EVAL_FNS 5..15 and float): branch order, wrapping arithmetic, u16 truncation of Tmp, 0xFFFF upper-node rule, opta/domain shifting all match. DIVERGENCEs recorded. diff_16 and diff_float pass (debug); wasm32 no_std build OK. No changes needed. Open: params factory wiring (other unit).
