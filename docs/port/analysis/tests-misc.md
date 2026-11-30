# Analysis: tests-misc (testbed/alpha_test.c, testbed/zoo_icc.c, fuzzers/fuzzers.c)

## 1. Overview and role in the pipeline

None of these files is library code; they are test/fuzz harnesses. They do not ship in lcms-core, but they define the *verification surface* for the port.

- `testbed/alpha_test.c` (305 lines): standalone `main()` that (a) exhaustively validates the fixed-point helpers `_cmsToFixedDomain` / `_cmsFromFixedDomain` (cmslib internal, `lcms2_internal.h:151-152`) against double-precision `round()` references, and (b) compares float (double) vs. fixed-point premultiplied-alpha conversions (8 and 16 bit, to/from premul) and prints max error. It is the prototype of the optimized premul code that now lives in `cmsalpha.c` (see cmsalpha.md). It is an exploration tool, prints only; no asserts, exit code always 0.
- `testbed/zoo_icc.c` (309 lines): "ZOO" regression, a Windows-only (`#ifdef CMS_IS_WINDOWS_`; uses `_findfirst`, `c:\colormaps\`) walker over a directory of real-world ICC profiles. For each: open, print infos, read all tags, read all LUTs, black point detect, TAC, save to file, reopen, read all tags; also a RAW-tag save round trip and device-class/colorspace statistics. On non-Windows the file compiles to nothing. Depends on `testcms2.h` (TestMemoryLeaks, ResetFatalError, memory-plugin checker).
- `fuzzers/fuzzers.c` (198 lines): libFuzzer entry `LLVMFuzzerTestOneInput(data,size)`: opens profile from memory and drives the whole read side: all tags decoded, all raw tags, profile info strings, all input/output/devicelink LUTs x 4 intents, destination black point x 4 intents, TAC, PostScript CSA and CRD generation. `fuzzers/fuzzers.exp` is an MSVC export list of libFuzzer symbols (no logic; discard). `fuzzers/corpus/alltags.icc` (218352 bytes) is the seed corpus: a profile containing every tag type; reuse as the cargo-fuzz seed.

Role in the pipeline: none at runtime. In the Rust port they map to (1) a cargo-fuzz crate (`fuzz/`), (2) a differential/regression test crate against the C build, (3) a `tests/alpha_fixed.rs` exhaustive test. No porting of the Windows-only ZOO logic is needed beyond turning it into a portable (std) integration test that iterates a directory.

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `to_premul8_float` | exported (non-static, test-only) | 11 | `round(rgb8 * (a8/255.0))`; a8==0 returns rgb8 unchanged | simple | Reference oracle. f64 arithmetic; `f64::round` (half away from zero) == C `round`. In core use `libm`/manual `(x+0.5).floor()` for no_std since `f64::round` is in std only (core has it only on recent toolchains behind std; use `libm::round`). |
| `from_premul8_float` | exported | 11 | `round(min(rgb8*255/a8,255))`; a8==0 passthrough | simple | Same. Note factor is computed `255.0/a8` first, then multiplied (two roundings) - must preserve order. |
| `to_premul16_float` | exported | 9 | 16-bit analogue, /65535.0 | simple | same |
| `from_premul16_float` | exported | 10 | 16-bit analogue, 65535.0/a16, clamp 65535 | simple | same |
| `to_premul16` | exported | 9 | fixed-point: `(rgb*F + 0x8000) >> 16`, F=`_cmsToFixedDomain(a16)` | simple (but numerically exact-match critical) | u32 arithmetic; max product 65535*65536 = 0xFFFF0000 < 2^32, no overflow. Use u32 (not u64/i32) exactly. |
| `from_premul16` | exported | 10 | `(rgb<<16)/F` clamp 0xffff | simple | `rgb16<<16` max 0xFFFF0000 fits u32. Integer truncating division. F nonzero since a16!=0 (F>=1). |
| `to_premul8` | exported | 9 | as to_premul16 with `FROM_8_TO_16(a8)` | simple | a8 expanded to a16 via `(a<<8)|a` |
| `from_premul8` | exported | 9 | as from_premul16, clamp 0xff | simple | |
| `dif16to` | static | 26 | loop a=0..65535 step 255 (WARNING: includes a=0 and ends at a=65280, never 65535), g=0..65535; prints max abs diff between float and fixed | simple | Becomes a test that records/asserts max error. 257*65536 = ~16.8M iterations; fine native, too slow for wasm test - run natively only. |
| `dif16from` | static | 33 | same for from-premul; tracks (a,g) of max | simple | same; trailing calls to the two functions have no effect |
| `dif8to` | static | 25 | exhaustive 256x256 | simple | |
| `dif8from` | static | 33 | exhaustive 256x256 | simple | |
| `toFixedDomain` | static | 12 | for g in 0..=65535 check `_cmsToFixedDomain(g) == (u32)round(g/65535.0*65536.0)`; print mismatches | simple | Port as an exhaustive `#[test]` that asserts zero mismatches (prints nothing in C if library is correct). |
| `fromFixedDomain` | static | 12 | g in 0..=65536 check `_cmsFromFixedDomain(g) == (u32)round(g/65536.0*65535.0)` | simple | same |
| `main` (alpha_test) | exported | 14 | runs all of the above | simple | -> test functions |
| `ReadAllTags` (fuzzer) | static | 9 | loop tag index, `cmsReadTag`; early-return on first NULL | simple | `for sig in profile.tags() { if profile.read_tag(sig).is_err() {break} }`. Note: stops at first failure; keep that behaviour so the set of exercised paths matches C. |
| `ReadAllRAWTags` | static | 11 | `cmsReadRawTag(h,sig,NULL,0)` size query for all tags; does not stop on failure | simple | Rust: `read_raw_tag_len(sig)` / `raw_tag_size`; ignore errors. |
| `FetchInfo` | static | 14 | query len with `"en","US"`, allocate, fetch; skip if len==0 | simple | `get_profile_info(info, "en","US") -> Result<String>`; wchar_t buffer becomes String/UTF-16 Vec; no manual allocation. |
| `FetchAllInfos` | static | 6 | Description, Manufacturer, Model, Copyright | simple | |
| `ReadAllLUTS` | static | 50 | `_cmsReadInputLUT`, `_cmsReadOutputLUT`, `_cmsReadDevicelinkLUT` x 4 intents each (free result), `cmsDetectDestinationBlackPoint` x 4 intents (flags 0), `cmsDetectTAC` | simple (harness), exercises complex code | Needs those three internal-ish functions exposed `pub` (or `pub(crate)` + `#[doc(hidden)]` test API) from lcms-core. Intents are 0,1,2,3 (PERCEPTUAL, RELATIVE, SATURATION, ABSOLUTE). |
| `GenerateCSA` | static | 9 | two-call size/fill `cmsGetPostScriptCSA(0,h,intent 0,flags 0)` | simple | Rust: `postscript_csa(&profile, intent, flags) -> Result<String/Vec<u8>>`. Fuzzer must run it without a size-query split. |
| `GenerateCRD` | static | 10 | same with CRD, flags 0 | simple | |
| `LLVMFuzzerTestOneInput` | exported | 14 | orchestrates; returns 0 | simple | -> `fuzz_target!(|data: &[u8]| ...)` |
| `ReadAllTags` (zoo) | static | 9 | duplicate of fuzzer one | simple | share with fuzz harness in a `lcms-testutil` helper crate |
| `ReadAllRAWTags` (zoo) | static | 10 | dup | simple | |
| `PrintInfo` / `PrintAllInfos` | static | 14+8 | wprintf info strings | simple | `println!` (std only) |
| `ReadAllLUTS` (zoo) | static | 40 | dup of fuzz version | simple | |
| `CheckSingleSpecimen` | static | 25 | open file, print, read all, save to `ZOOwrite`, reopen, read all; returns 0/1 | simple | needs lcms-std file I/O; `Profile::open_file`, `save_to_file`. Path building via `PathBuf`; drop the 256-byte sprintf buffer (overflow hazard). |
| `CheckRAWSpecimen` | static | 20 | same with raw tags into `ZOORawWrite` | simple | |
| `count_stats` | static | 30 | tally device class and colorspace; black point x3 | simple | `match` on `DeviceClass` / `ColorSpaceSignature` enums; unknown -> `other` (colorspace) or ignored (class). Globals become a local `Stats` struct. |
| `CheckProfileZOO` | exported | 25 | enumerate `c:\colormaps\*.*` via `_findfirst`; per file: single, raw, stats, `TestMemoryLeaks`; `cmsSetLogErrorHandler(NULL)`, `ResetFatalError` | simple | `std::fs::read_dir`; no memory leak checking needed (Rust ownership), no fatal-error reset (Result). Env var `LCMS_ZOO_DIR` replaces hard-coded path. |
| module statics `ZOOfolder`, `ZOOwrite`, `ZOORawWrite`, `input,disp,...,other` | static data | - | path config / counters | simple | env var / struct |

Totals: fuzzers.c 11 functions (1 exported), alpha_test.c 15 functions (9 non-static), zoo_icc.c 13 functions (1 exported). Total ~39 functions, CMSEXPORT public API: 0 (the three `_cmsRead*LUT` declarations in fuzzers.c are *imports* of library-internal CMSAPI functions).

## 3. Data structures and Rust mapping

There are no structs/unions in these files. Types used:
- `cmsHPROFILE` (opaque void*): -> `Profile` owned value (`lcms_core::Profile`), borrowed `&Profile` / `&mut Profile` in helpers (cmsReadTag caches and so needs `&mut`). Close = `Drop`.
- `cmsPipeline*` returned by `_cmsReadXLUT` (NULL = none): -> `Option<Pipeline>`; `cmsPipelineFree` = Drop. A *parse failure* in C also returns NULL; in Rust the API may return `Result<Option<Pipeline>>`; the harness should treat Err and None identically (ignore).
- `cmsTagSignature`, `cmsInfoType`, `cmsCIEXYZ`: -> `TagSignature` (u32 newtype, since unknown sigs are possible in fuzzed files; do NOT use a closed enum), `InfoType` enum, `CieXyz` struct.
- `wchar_t*` buffers: -> `String`. Note that lcms uses 16-bit wchar on file side; `cmsGetProfileInfo` returns platform wchar_t; the Rust API should return `String`/`Vec<u16>`.
- Globals in zoo_icc.c: -> `struct Stats {input,disp,output,link,abst,color,named,rgb,cmyk,gray,other}`.
- Premul functions: pure `fn(u8,u8)->u8`, `fn(u16,u16)->u16`. Place in lcms-core as `#[doc(hidden)] pub mod alpha_ref` only if they are not already in the cmsalpha port; otherwise keep the float oracles in tests/ only (they are reference implementations, not library code). The fixed versions should be the same code as the production premul path from cmsalpha.c (see cmsalpha.md) - differentially test that, not duplicate.
- Fuzz harness function pointers: none. Allocation via `_cmsMalloc(0,n)`/`_cmsFree`: -> `Vec<u8>`/`String`.

## 4. Numeric fidelity notes

These are the only numerically relevant parts; they pin down the shared inline helpers that the whole port (cmsalpha, cmspack, cmsxform) uses.

```c
// lcms2_internal.h:151-152
cmsINLINE cmsS15Fixed16Number _cmsToFixedDomain(int a)   { return a + ((a + 0x7fff) / 0xffff); }
cmsINLINE int _cmsFromFixedDomain(cmsS15Fixed16Number a) { return a - ((a + 0x7fff) >> 16); }
```
- `ToFixedDomain`: signed `int` arithmetic, **truncating division** (toward zero; only matters for negative input - not used here, but the Rust version must use `/` on i32 not `div_euclid`). Maps 0..65535 -> 0..65536 exactly equals `round(a/65535*65536)` (verified by `toFixedDomain()` test for all 65536 inputs; C prints nothing when OK). `a + 0x7fff` cannot overflow for 16-bit input; for i32::MAX input C would be UB - Rust should use `wrapping_add` or document the domain; in debug builds a plain `+` would panic. Recommendation: implement with `wrapping_*` in release-parity and add a test that the domain 0..=65535 is exact.
- `FromFixedDomain`: arithmetic right shift on **signed** int (`>>` on i32 in Rust is also arithmetic, matches). Domain 0..=65536 verified against `round(g/65536*65535)`.

```c
// 16-bit premul, fixed
alpha_factor = _cmsToFixedDomain(a16);               // u32 in 0..65536
rgb = ((uint32_t) rgb16 * alpha_factor + 0x8000) >> 16;           // to
rgb = (((uint32_t) rgb16) << 16) / alpha_factor;  if (rgb > 0xffff) rgb = 0xffff;   // from, truncating division, NO rounding
// 8-bit
alpha_factor = _cmsToFixedDomain(FROM_8_TO_16(a8));
rgb = ((uint32_t)rgb8 * alpha_factor + 0x8000) >> 16;
rgb = (((uint32_t)rgb8) << 16) / alpha_factor; if (rgb > 0xff) rgb = 0xff;
```
- All unsigned 32-bit; `to` max = 65535*65536 + 32768 = 0xFFFF8000 < 2^32 (no wrap). `from`: `rgb16<<16` <= 0xFFFF0000 OK. Use `u32` and plain ops; with overflow checks on in debug these cannot trigger.
- a==0 returns the input unchanged (not 0) in *all* variants - must reproduce.
- `FROM_8_TO_16(rgb) = (u16)(((u16)rgb << 8) | rgb)` (== rgb*257). Careful: macro evaluates `rgb` twice; Rust `(a as u16) << 8 | a as u16`.
- `FROM_16_TO_8(rgb) = (u8)(((u32)rgb * 65281 + 8388608) >> 24) & 0xFF` (not used here but companion).
- Float reference: `(double)a / 255.0` then multiply (to), or `255.0 / (double)a` then multiply (from) - different operation order gives different last-bit results; keep exact order. C `round()` = half away from zero; Rust `f64::round` same. Cast `(uint8_t)round(x)` for x already in [0,255]; Rust `as u8` saturates (equal here since in-range). Clamp `rgb > 255.0` precedes round, keep.
- The float vs fixed comparison is *expected to differ* by up to 1 LSB in some cases (the tool exists to measure this). The Rust port must match the **fixed** versions bit-exactly against the C fixed versions and the **float** versions bit-exactly against C float ones; do not "fix" differences between them. Record current C max-error output as a golden: run the C `alpha_test` and store its stdout; Rust test must print identical numbers (the loop `a += 255` starting at 0 inclusive, `g` full range).
- Loop domain trap: `for (a=0; a<65536; a+=255)` -> a in {0,255,...,65280}; replicate with `(0..65536).step_by(255)`.
- Fuzz/zoo paths: all numerics inside (`cmsDetectTAC`, black point, LUT reading, PS CRD sampling) come from other units; floats there (e.g. CRD sampling of `cmsDoTransform`, black point `cmsFloat64Number` arithmetic) must match C bit-for-bit via those units' own differential tests. The harness itself does no arithmetic on them.

## 5. wasm32 / no_std concerns

- alpha_test, fuzzers: no I/O besides printf. In core crate, no `std::f64::round`: use `libm::round` or avoid (the production path is integer-only; floats only exist in the test oracles, which can live in std test code).
- Exhaustive alpha loops (~16.8M x2 iterations of 16-bit pairs) are fine natively; for wasm test runs (wasm-bindgen-test) subsample or skip.
- `zoo_icc.c`: Windows-only `_findfirst`, hard-coded `c:\colormaps`, `wchar_t`/`wprintf`, `sprintf` into 256-byte buffers (path overflow). Belongs in lcms-std only (file I/O + directory walk); not wasm-compatible. `cmsOpenProfileFromFile(...,"r")`/`cmsSaveProfileToFile` map to lcms-std file wrappers over `from_mem`/`save_to_mem`. Core only needs `open_from_mem(&[u8])` and `save_to_mem()`; in the wasm crate expose those as `Uint8Array` in/out.
- libFuzzer: `fuzzers.exp` is MSVC-only; cargo-fuzz (libFuzzer via `libfuzzer-sys`) runs native only, not wasm32. Fuzz the `lcms-core` crate natively (x86_64/aarch64) with ASan; optionally build wasm with `wasm32-wasip1` + wasmtime running a replay of the corpus for wasm-specific behaviour (usize is 32 bits: offsets/size overflow in profile parsing, `size as u32` truncation `(cmsUInt32Number)size`). Allocation limits: fuzz inputs can declare huge tag/CLUT sizes; core must return Err instead of aborting on OOM (use `Vec::try_reserve`) - on wasm32 an allocation failure traps.
- Panics: in the fuzzer, any panic (index OOB, arithmetic overflow in debug) is a finding; set `overflow-checks = true` in the fuzz profile to catch the C silent-wraparound behaviours, then decide per-site whether wraparound is intended (use `wrapping_*`) or a bug. Also set recursion/time limits (`-timeout`, `-rss_limit_mb`), since C lcms has depth limits for nested MPE/pipelines that must be ported (infinite recursion = stack overflow on wasm).
- `cmsSetLogErrorHandler(NULL)` in the zoo: errors are now `Result`s; no global handler. If an optional log trait is kept, default = no-op.

## 6. Proposed port units

Unit A: `tests-misc::alpha_fixed` (simple, ~150 C LOC)
 - functions: `to/from_premul{8,16}[_float]` (8), `toFixedDomain`, `fromFixedDomain`, `dif8to/from`, `dif16to/from`, `main`
 - Rust: `lcms-core/tests/alpha_fixed.rs` (+ float oracles in test module). Depends on cmsalpha port (the production fixed premul + `to_fixed_domain`/`from_fixed_domain` helpers in the internal module). Rated simple (mechanical), but exactness matters, so verify with exhaustive tests.

Unit B: `tests-misc::profile_walk` (simple, ~190 C LOC) shared harness lib `lcms-testutil` (or `lcms-core/src/testing.rs` behind `feature = "testing"`)
 - functions: `read_all_tags`, `read_all_raw_tags`, `fetch_info(s)`, `read_all_luts`, `generate_csa`, `generate_crd`, `drive_profile(&[u8])`
 - Depends on public Rust API for: profile open-from-mem, tag signature iteration, read_tag, read_raw_tag size, get_profile_info, `read_input_lut/output_lut/devicelink_lut`, `detect_destination_black_point`, `detect_tac`, `postscript_csa/crd`. These come from units cmsio0, cmsio1, cmsgmt, cmsps2, cmstypes.

Unit C: `tests-misc::fuzz_targets` (simple, ~100 C LOC): see section 7b. Depends on Unit B.

Unit D: `tests-misc::zoo` (simple, ~250 C LOC): lcms-std integration test `tests/zoo.rs`: `check_single_specimen`, `check_raw_specimen`, `count_stats`, `check_profile_zoo`; depends on Unit B + lcms-std file I/O + profile save.

All four are simple; none needs the Sonnet coder. Unit B/C/D can be done late (they only compile once the library APIs exist); Unit A can be done as soon as the fixed-domain helpers exist.

## 7. Suggested tests

### 7a. Differential tests (Rust vs C build)
1. **Fixed-domain helpers**: for all i32 in -70000..=140000 (not just the documented domain) compare Rust vs C `_cmsToFixedDomain` / `_cmsFromFixedDomain` through a C shim (FFI test harness in a dev-only crate linking the C lib). Also keep the two exhaustive self-checks vs `round()` as in C (assert zero mismatches).
2. **Premul 8/16 exhaustive**: 8-bit all 256x256 for the 4 fixed + 4 float functions; 16-bit full 65536x65536 is 4.3e9 pairs - do all 8 bit-pattern-structured `a` (a%255==0, plus a in {0,1,2,255,256,32767,32768,65534,65535}) x all g, and random 1e8 pairs. Compare to C functions linked from alpha_test.c (compile with `-DNO_MAIN` or rename main).
3. **Golden stdout**: run C `alpha_test`, capture the "Error max=..." lines; Rust test must reproduce the exact numbers (max err, pre, pre1, a, g).
4. **Profile walk, tag-level**: for `fuzzers/corpus/alltags.icc` and every profile in the ZOO dir/`testbed/*.icc`: dump (via a C shim and the Rust API) per-tag: signature, raw size, result of read (ok/fail), and a canonical serialization of the decoded value; compare equal. Also compare the outcome (Ok/Err) of each of the 12 LUT reads, black points (bitwise f64 compare of the three XYZ for 4 intents), TAC (bitwise), and PS CSA/CRD output byte-for-byte.
5. **Save round trip** (zoo): open -> `save_to_mem` in both implementations, compare bytes identical (profile header ID/MD5 included), then reopen and read all tags.
6. **Mutation differential**: apply random byte mutations (and truncations) to alltags.icc and compare Ok/Err agreement of open + each read; the Rust version is allowed to be stricter only when documented (list exceptions), never more lenient where C returns NULL, and must never crash.

### 7b. Proposed cargo-fuzz targets (`fuzz/fuzz_targets/`)
1. `profile_all` - port of `LLVMFuzzerTestOneInput`: `Profile::open_mem(data)` then `drive_profile` (all tags, raw tags, infos, 12 LUT reads, 4 black points, TAC, CSA, CRD). Seed corpus: `fuzzers/corpus/alltags.icc` + the testbed `.icc` files. Add a dictionary of ICC tag/type signatures (`acsp`, `mluc`, `mAB `, `mBA `, `mft1`, `mft2`, `curv`, `para`, `XYZ `, `desc`, `sf32`, `ncl2`, `dict`, `cicp`, `MS00`...).
2. `profile_roundtrip` - open, read all tags, `save_to_mem`, reopen the saved bytes, and assert the second open succeeds and tags decode (invariant: anything saved must be re-readable); finding = panic or failed reopen.
3. `transform_build` - structure-aware (arbitrary::Arbitrary): fuzz input = (profile bytes A, B, intent, 32-bit format words, flags); build `Transform` with 1-4 profiles, run on a small fuzzed pixel buffer; catches optimization-pipeline (cmsopt) / format-pack bugs, and ensures no panics with weird formats (cmsFormatter bit fields). Cap buffer sizes.
4. `pipeline_eval` - build a Pipeline from fuzzed stages (CLUT with arbitrary grid points and table, curves incl. parametric types 1-9 and segmented, matrix, MPE stages); evaluate 16-bit and float; also `optimize`; invariants: no panic, no NaN-induced UB; differential with C under feature `diff-c`.
5. `tag_types` - per-tag-type read of an arbitrary payload given a chosen type signature (bypasses profile header/tag directory gating so coverage goes deep into cmstypes handlers); round-trip write when read succeeds.
6. `cgats_parse` - `Cgats::from_mem(data)` + read all sets/fields/properties (CGATS, IT8 - cmscgats), `cmsIT8LoadFromMem`; this is a recognised attack surface not covered by the existing C fuzzer.
7. `postscript` - after open, for each intent/flag combination (flags: bpc, no-black, lab-as-dev-link, etc.) generate CSA/CRD; the C fuzzer only uses intent 0 and flags 0, so broaden.
8. `named_color_and_mlu` (optional) - mluc/MLU string parsing, named color lists.
9. `gamma_inverse` (optional, numeric) - fuzz parametric params and table curves; `reverse`, `eval`, `smooth`; assert monotonic-inverse invariants and no panics.

Fuzz configuration: `-max_len=1048576`, `-rss_limit_mb=2048`, `-timeout=10`; run with ASan and `overflow-checks`, plus a periodic corpus replay under wasm32-wasip1/wasmtime. CI: 60s smoke run per target per PR; OSS-Fuzz style long runs nightly. Minimized crashes become regression tests in `tests/regress/` (file + expected Ok/Err).

## 8. Notes / open items
- `fuzzers.c` calls `cmsGetPostScriptCSA/CRD` with `cmsContext 0` and `_cmsMalloc(0, ..)`: context-less global defaults; in Rust there is no global context (see cmserr/cmsplugin analyses), so these become plain calls.
- C wchar_t size differs per platform (2 bytes Windows, 4 Unix); `cmsGetProfileInfo` result length semantics (bytes incl. terminator) are irrelevant in Rust (String).
- Missing from C coverage: no fuzzing of transforms, CGATS, `cmsReadRawTag` data bytes, writing path; proposed above.
- `ReadAllTags` in the fuzzer stops at the first NULL read: keep as is for parity, and add a second variant that continues, in the Rust-side harness, to improve coverage.
