# wasm-api

Files: lcms-rs/lcms-wasm/src/{lib.rs,consts.rs,tests.rs}, lcms-rs/lcms-wasm/tests/js_smoke.mjs,
lcms-rs/lcms-diff/tests/wasm_api.rs, lcms-rs/lcms-diff/Cargo.toml (dev-dep lcms-wasm).

Ported (new glue, no C functions): classes Profile (fromBytes/srgb/lab4/lab2/xyz/okLab/gray/rgb/fromCube, toBytes, info,
colorSpace/pcs/deviceClass/version getters, isIntentSupported, isMatrixShaper, tags, hasTag, detectBlackPoint,
detectDestinationBlackPoint, detectTac, detectRgbGamma, postscriptCsa/Crd), Transform (create/multi/proofing,
apply/applyU8/U16/F32, applyInPlace/applyInPlaceU8, applyLines, toDeviceLink, format getters), It8, Cam02, deltaE*
(76/94/BFD/CMC/2000), xyzToLab/labToXyz, constants() frozen object (178 TYPE_*, INTENT_*, FLAGS_*, USED_AS_*, INFO_*),
JsDateClock, ConsoleSink (console.warn), error mapping (JS Error name "LcmsError" + numeric `code`).

Tests: 10 native unit tests (embedded testbed fixtures via include_bytes), 2 lcms-diff tests (bit-exact u16 and f32
sRGB->Lab/RGB, 8-bit and in-place vs C), node JS smoke test (run manually: wasm-bindgen --target nodejs, passes).
Native tests use a zero-date clock off wasm32 and avoid error paths (they build JS objects); the JS smoke test covers those.
wasm-bindgen-test is not in the offline registry, so wasm-bindgen-test-runner was not used.

Notes: no C-name aliases (DECISIONS Q4 overrides PLAN 2.3 "aliases for C typos"); bit-exactness follows from lcms-core.
Typed-array apply() copies in/out (generic dispatch); applyU8/U16/F32 are zero-copy views (u16/f32 still copy to bytes
inside, no unsafe). Profile is Rc-wrapped and Clone so Transform.multi accepts Profile[].
No STUBs created or resolved (no STUB(wasm-api) markers existed besides the lib.rs doc line, now replaced).
Open: PLAN 2.3 items not exposed: Lab/XYZ white-point helpers beyond xyzToLab/labToXyz, ink-limit / BCHSW virtual profiles.

## Review
Reviewed lib.rs/consts.rs/tests.rs/diff test. No STUBs, no unsafe, no DIVERGENCEs needed. Ran: lcms-wasm native tests (10 pass),
lcms-diff wasm_api (2 pass, bit-exact vs C), workspace build, wasm32 build of lcms-wasm and lcms-core no-default-features, and the
node JS smoke test against a fresh wasm-bindgen nodejs build ("js smoke ok"); generated .d.ts has camelCase names only. No fixes needed.
Residual: ink-limit/BCHSW virtual profiles not exposed (acceptable, small API surface).
