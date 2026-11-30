# testcms2-a: testbed/testcms2.h + testbed/testcms2.c lines 1-3411

Scope: whole-function boundaries. Covers the harness (lines 1-360), test-profile builders (361-730), base/fixed-point checks (730-995), interpolation (996-2243), colorimetry (2245-2423), tone curves (2427-3153), and LUT building blocks through `Check4StageLUT` (3155-3411). `Check4Stage16LUT` onward (3413+) belongs to the next unit.

Related file: `testbed/testcms2.h` (92 lines). It contains the harness prototypes, `cmsmin`, and `CHDIR`. It also declares the plug-in test entry points, which are defined in `testplugin.c`.

## 1. Overview and role in the pipeline

`testcms2.c` is the C library's regression suite. It is one 10k-line executable. `main()` (line 9740+) calls `Check("title", Fn)` for about 300 tests.

- Tests return 1 for pass, 0 for fail, and call `Fail()` / `SubTest()` to record a reason.
- Tests are linked against the full public and internal API (`lcms2_internal.h`).
- This unit is the "core numerics" half of the suite: fixed point, 1D/3D/nD interpolation, Lab/XYZ/xyY/LCh, Lab encodings, black-body temperature, tone curves, and basic pipeline/stage construction.

For the Rust rewrite the file plays three roles:
1. It is the spec of expected numeric tolerances for lcms-core. Each test becomes a Rust `#[test]` in lcms-core or lcms-std.
2. It is a source of ready-made differential oracles. Most tests are deterministic, need no files, and use only memory buffers (see section 7).
3. The harness part (memory plugin, `DbgThread`, `Die`, error trap) is C-specific scaffolding that mostly disappears (see sections 2 and 3).

Data dependencies for lines 1-3411:
- None of the checks need pre-existing `testbed/*.icc` files.
- `CreateTestProfiles` writes 16 temporary ICC files into the cwd: `sRGBlcms2.icc`, `aRGBlcms2.icc`, `graylcms2.icc`, `gray3lcms2.icc`, `glablcms2.icc`, `linlcms2.icc`, `limitlcms2.icc`, `labv2lcms2.icc`, `labv4lcms2.icc`, `xyzlcms2.icc`, `nullcms2.icc`, `bchslcms2.icc`, `lcms2cmyk.icc`, `brightness.icc`. Later tests in the other halves of the file consume them. `RemoveTestProfiles` also removes `lcms2link.icc` and `lcms2link2.icc`.
- In Rust these should be in-memory `Vec<u8>` produced by the profile writer. lcms-std can add a file-backed variant.
- The pre-existing testbed profiles (`test1..5.icc`, `bad.icc`, `bad_mpe.icc`, `toosmall.icc`, `crayons.icc`, `ibm-t61.icc`) are used only in the other halves (`CheckBadProfiles`, etc.), not in 1-3411.
- Global state is the test's cwd (`--chdir`).

## 2. Function inventory

"S" means static. Everything in this file is internal to the testbed. The non-static helpers are exported only so that `testplugin.c` can link them.

### 2.1 Harness and memory scaffolding (lines 27-360)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `TestFn`, `dblfnptr` typedefs | S | 30,33 | test fn type / parametric fn type | simple | `fn() -> bool`; `fn(f32,&[f64])->f32` |
| `Die` | E | 48-57 | printf-format message, exit(1) | simple | `panic!` |
| `chknull` | S | 59-66 | die on NULL malloc | simple | drop (Rust aborts on OOM) |
| `_cmsMemoryBlock`, `DebugMalloc/Free/Realloc` | S | 77-176 | debug allocator plug-in: size header, per-context owner check, peak stats | simple | REMOVE. Memory plug-in is out of scope. Optional: use a counting `#[global_allocator]` in tests for leak assertions. |
| `DbgThread` | S | 101-107 | fake "context id" counter (1..0xff0) | simple | REMOVE. The Rust API has no `cmsContext` for the "THR" variants; drop the argument. |
| `DebugMemPrintTotals`, `MemStr`, `TestMemoryLeaks`, `DebugMemDontCheckThis` | S/E | 179-222 | memory stats printing | simple | drop, or fold into optional alloc-counter |
| `DebugMemHandler`, `PluginMemHandler`, `WatchDogContext` | S/E | 225-245 | plug-in vtable and context creation | simple | drop. `WatchDogContext` is used by plug-in tests, which are replaced by trait tests. |
| `FatalErrorQuit`, `ResetFatalError` | S/E | 249-262 | install log handler that calls `Die` | simple | Rust `Result` replaces it. Tests `.unwrap()` or `assert!`. |
| `Dot`, `Say` | E | 266-274 | progress output | simple | drop or `print!` |
| `Fail`, `SubTest` | E | 279-297 | record failure reason / sub-test name (global buffers, `vsprintf`) | simple | Use `Result<(), String>` / `assert!(.., "msg")`. For multi-threaded cargo test, replace the globals with per-test context. |
| `Check` | S | 300-332 | test runner, trapped-error counter | simple | `#[test]` functions |
| `DumpToneCurve` | E | 335-359 | dump curve table to IT8 file (reads `gamma->InterpParams->ContextID`, `Table16`) | simple | Debug helper. Port to lcms-std, optional. |

### 2.2 Profile builders (lines 361-730)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `Create_AboveRGB` | S | 368-384 | RGB profile: gamma 2.19921875, primaries (0.64,0.33),(0.21,0.71),(0.15,0.06), D65 via `cmsWhitePointFromTemp(6504)` | simple | oracle for `create_rgb_profile`, `white_point_from_temp`, gamma build |
| `Create_Gray22/30/GrayLab` | S | 388-427 | gray profiles with gamma 2.2 / 3.0 / 1.0 (the Lab one sets PCS=Lab) | simple | |
| `Create_CMYK_DeviceLink` | S | 431-449 | `cmsCreateLinearizationDeviceLinkTHR(CMYK, 4x gamma 3.0)` | simple | **Bug in the C code:** the curve is freed only on success, and there is a leak on the error path. Not important. |
| `FakeCMYKParams` | S | 454-460 | 3 transform handles passed as `void* Cargo` | simple | becomes a closure capturing 3 `Transform`s |
| `Clip` | S | 463-469 | clamp to [0,1] | simple | `v.clamp(0.0,1.0)`. Note NaN behaviour: C returns v for NaN; Rust `clamp` also returns NaN. OK. |
| `ForwardSampler` | S | 472-498 | CLUT sampler: Lab16 -> RGB double (via transform) -> CMY + K=min -> ink-limit transform -> CMYK16 | complex | Sampler signature `(In:&[u16], Out:&mut [u16]) -> bool` as a `FnMut`. Numerically depends on full transform stack (NOOPTIMIZE|NOCACHE). |
| `ReverseSampler` | S | 502-532 | CMYK16 -> RGB double (k==0, k==1 special cases) -> Lab16 via transform | complex | same |
| `CreateFakeCMYK` | S | 537-609 | builds a CMYK v4.3 output profile with 17-pt 16-bit CLUTs in both directions, then `cmsLinkTag` AToB1/2 -> AToB0 and BToA1/2 -> BToA0 | complex | Tag linking (`cmsLinkTag`) requires a tag-link table in the Rust profile model. Many transform round-trips; depends on cmsxform, cmsopt (NOOPTIMIZE), virtual profiles, 17-grid sampling. Includes `cmsSetProfileVersion(hICC, 4.3)`. **Bug in the C code:** leaks and early-return on failure, and `return 0` from a pointer-returning function. |
| `OneVirtual` | S | 615-628 | save profile to file, close, reopen | simple | For Rust: save to `Vec<u8>`, reopen from memory. lcms-std adds the file variant. |
| `CreateTestProfiles` | S | 635-707 | creates and saves 14 built-in profiles (sRGB, aRGB, gray, gray3, glab, lin-devlink, ink-limit(150), Lab2, Lab4, XYZ, NULL, BCHS(17,0,0,0,0,5000,6000), fake CMYK(300), BCHS brightness(17,0,1.2,0,3,5000,5000)) | simple | It is a smoke test of virtual-profile writers. Byte-diff each output against C for the differential tests. The date in the header is time-dependent (see section 4). |
| `RemoveTestProfiles` | S | 710-728 | `remove()` the files | simple | lcms-std only |

### 2.3 Base types, quick floor, fixed point (lines 730-995)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `CheckBaseTypes` | S | 734-757 | `sizeof` checks | simple | `const _: () = assert!(size_of::<..>()==..)` |
| `CheckEndianness` | S | 764-788 | `CMS_USE_BIG_ENDIAN` toggle vs actual | simple | drop (Rust uses explicit `to_be_bytes`/`from_be_bytes`). wasm32 is LE. |
| `CheckQuickFloor` | S | 792-806 | `_cmsQuickFloor` on 1.234, 32767.234, -1.234, -32767.1 | **complex** | See section 4: the magic-number trick, and the union type punning. |
| `CheckQuickFloorWord` | S | 810-825 | `_cmsQuickFloorWord(i+0.1234)==i` for i in 0..65534 | **complex** | same |
| `MaxErr`, `FIXED_PRECISION_15_16`, `FIXED_PRECISION_8_8`, `FLOAT_PRECISSION` | S | 829-840 | tolerance constants, global max error | simple | consts `1/65535`, `1/255`, `1e-5`. The global `MaxErr` becomes a local. |
| `IsGoodVal`, `IsGoodFixed15_16`, `IsGoodFixed8_8`, `IsGoodWord`, `IsGoodWordPrec` | E | 842-889 | tolerance comparators that call `Fail` | simple | test-support helpers (tolerance asserts). Note `abs(in-out)` on `cmsUInt16Number` promotes to int, so it is correct (no unsigned wrap). |
| `TestSingleFixed15_16`, `CheckFixedPoint15_16` | S | 894-918 | round-trip `_cmsDoubleTo15Fixed16` / `_cms15Fixed16toDouble` for 11 values | simple (test) / **complex** numerics under test | |
| `TestSingleFixed8_8`, `CheckFixedPoint8_8` | S | 921-941 | same for 8.8 | same | |
| `CheckD50Roundtrip` | S | 946-994 | D50 XYZ round-trip through s15Fixed16, euclidean error < 1e-5, for `cmsD50X/Y/Z` and for rounded 0.96420288/1/0.82490540 | simple | |

### 2.4 Interpolation (lines 996-2243)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `BuildTable` | S | 1005-1014 | table of n entries, `floor(65535*i/(n-1)+0.5)`, optionally reversed | simple | |
| `Check1D` | S | 1023-1059 | for every 16-bit input, `Lerp16` vs. identity with max_err | **complex** (tests 1D 16-bit lerp) | uses `_cmsComputeInterpParams(nSamples,1,1,Tab,CMS_LERP_FLAGS_16BITS)`. Note: the table `Tab` is filled **after** the params struct is created; the params only keep a pointer. In Rust the table must be owned or borrowed with a lifetime, so build it first. |
| `Check1DLERP{2,3,4,6,18}` and `...Down` | S | 1063-1118 | wrappers: (n, Down, tol) = (2,F,0),(3,F,1),(4,F,0),(6,F,0),(18,F,0),(2,T,0),(3,T,1),(6,T,0),(18,T,0) | simple | |
| `ExhaustiveCheck1DLERP`, `...Down` | S | 1121-1153 | j in 10..=4096 table sizes, tol 1 (only in `--exhaustive`) | simple | The only part with `printf("\r")`; drop the progress output. |
| `Check3DinterpolationFloatTetrahedral` / `FloatTrilinear` | S | 1160-1249 | 2x2x2 float CLUT; sweep i/65535 diagonal; tolerance 1/65535 on out vs {x, x/2, x/4} | **complex** | Float tetrahedral and trilinear. `FLOAT` flag with and without `CMS_LERP_FLAGS_TRILINEAR`. |
| `Check3DinterpolationTetrahedral16` / `Trilinear16` | S | 1252-1337 | 2x2x2 16-bit CLUT identity, exact match (`IsGoodWord`, tol 0) for every i in 0..0xffff | **complex** | 16-bit tetrahedral is the default; trilinear is selected by `CMS_LERP_FLAGS_TRILINEAR` only. Exact-match requirement on a 2-node grid makes this a strong bit-for-bit oracle. |
| `ExaustiveCheck3DinterpolationFloat{Tetrahedral,Trilinear}` | S | 1341-1441 | 255^3 grid, float | **complex** | exhaustive only (16.5M evaluations) |
| `ExhaustiveCheck3DinterpolationTetrahedral16/Trilinear16` | S | 1444-1536 | 255^3 grid, 16-bit (inputs r,g,b in 0..254, not scaled) | **complex** | exhaustive only |
| `CheckReverseInterpolation3x3` | S | 1540-1599 | `cmsPipelineEvalReverseFloat` on 3x3 identity CLUT: Target 0 -> exact 0; sweep in/100 with hint; max <= 1e-5 | **complex** | Newton-style inversion; Hint is both input and output (`memcpy`). Uses `Lut` with a single CLUT stage. |
| `CheckReverseInterpolation4x3` | S | 1603-1701 | 4->3 CLUT with K channel fixed to Target[3]. Checks forward feasibility, zero find (exact 0 for 4 outputs), and CMY sweep | **complex** | `Target` and `Result` have 4 elements even for 3-channel output. The reverse API reads `Target[3]` as K and writes `Result[3]`. The Rust API must model this (e.g., an explicit `fixed_inputs` argument). |
| `Fn8D1/2/3` | S | 1708-1731 | integer functions for sampler: sum/m, (a1+3a2+3a3+a4+..)/(m+4), (3a1+2a2+3a3+a4+..)/(m+5), computed in **int** (uint16 promoted) | simple | Use `u32`/`i32` arithmetic. `(cmsUInt16Number)` truncation of the quotient. The max of the sums is 8*65535*3 fits in i32. |
| `Sampler3D..8D` | S | 1737-1825 | wrap Fn8D*, filling unused args with 0 and `m` = number of inputs | simple | Rust: `fn(&[u16], &mut [u16]) -> bool` |
| `CheckOne3D..8D` | S | 1828-1968 | evaluate pipeline with `cmsPipelineEval16`, compare to sampler, tolerance 2 | simple | generalize to a single n-dim function |
| `Check3Dinterp`, `Check3DinterpGranular` | S | 1972-2026 | 9^3 CLUT / {7,8,9}-grid CLUT, 8 probe points each | **complex** | uses `cmsStageAllocCLut16bit`, `cmsStageAllocCLut16bitGranular`, `cmsStageSampleCLut16bit`. Granular = per-axis node counts. |
| `Check4Dinterp` | S | 2030-2055 | 9^4 | **complex** | 4D = tetrahedral in 3D x linear in the first dim (`Eval4Inputs`) |
| `Check4DinterpResampled` | S | 2060-2095 | takes a 4D CLUT pipeline through `_cmsOptimizePipeline` with `INTENT_RELATIVE_COLORIMETRIC`, `TYPE_CMYK_16 -> TYPE_RGB_16`, flags `FORCE_CLUT | GRIDPOINTS(9)`; then verifies the optimized pipeline with tol 2 | **complex** | Depends on cmsopt (resampling optimization: `OptimizeByResampling`), and on the optimized evaluator callbacks. Comment mentions the function-sanitizer. In Rust: a trait object for the stage evaluator removes that class of bug. |
| `Check4DinterpGranular`, `Check5/6/7/8DinterpGranular` | S | 2099-2243 | granular grids {9,8,7,6}, {3,2,2,2,2}, {4,3,3,2,2,2}, {4,3,3,2,2,2,2}, {4,3,3,2,2,2,2,2}; 8 probe points each | **complex** | `Eval5Inputs`..`Eval8Inputs` recursion in cmsintrp.c. Tests assert only tol 2; differential tests should be exact. |

### 2.5 Colorimetry (lines 2245-2423)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `CheckLab2LCh` | S | 2249-2276 | l 0..100 step 10, a,b in -128..128 step 8: Lab->LCh->Lab, deltaE max < 1e-12 | simple | 11 x 33 x 33 = 11979 points |
| `CheckLab2XYZ` | S | 2280-2308 | Lab -> XYZ -> Lab with `NULL` white point (defaults to D50), max < 1e-12 | **complex** | f()/f^-1 with cube-root branches, uses `cmsD50_XYZ()` as default |
| `CheckLab2xyY` | S | 2312-2343 | Lab -> XYZ -> xyY -> XYZ -> Lab | **complex** | note a division by zero path for (l=0): XYZ=0 gives xyY with x,y = D50 (the library special-cases zero sum). |
| `CheckLabV2encoding` | S | 2347-2372 | for j in 0..65534: `cmsLabEncoded2FloatV2` -> `cmsFloat2LabEncodedV2`, all three channels equal j | **complex** | must round-trip exactly; v2 uses 0xFF00 scaling (/652.8). Relies on rounding in `_cmsQuickSaturateWord`. |
| `CheckLabV4encoding` | S | 2375-2400 | same for V4 (0xFFFF scaling, L/655.35, a,b: x/257 - 128) | **complex** | same |
| `CheckTemp2CHRM` | S | 2406-2423 | for T in 4000..24999: `cmsWhitePointFromTemp` -> `cmsTempFromWhitePoint` (McCamy-free, via Robertson iterative isotemperature). Max |dT| < 100 | **complex** | |

### 2.6 Tone curves (lines 2427-3153)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `CheckGammaEstimation` | S | 2430-2437 | `cmsEstimateGamma(c, 0.001)` within 0.001 of g | **complex** | the estimation uses a least-squares on log; precision threshold 0.001 passes through `Sum` accumulation order. |
| `CheckGammaCreation16` | S | 2440-2462 | gamma 1.0 curve, every `cmsEvalToneCurve16` is identity (exact) | **complex** | Note: `cmsBuildGamma(1.0)` builds a *parametric type 1* curve with 4096-entry table; `Table16[i]=_cmsQuickSaturateWord`. |
| `CheckGammaCreationFlt` | S | 2465-2485 | `cmsEvalToneCurveFloat` identity within 1/65535 | **complex** | |
| `CheckGammaFloat` (+`Gamma18/22/30`) | S | 2490-2529 | parametric gamma g: eval vs `pow(in,g)` double. Reports max err (only printed, not asserted) | **complex** | Result printed `|Err|<%lf` x65535; the only assertion is `CheckGammaEstimation`. Strong differential candidate because the max-error value must be identical Rust vs C. |
| `CheckGammaFloatTable` (+`18/22/30Table`) | S | 2534-2583 | 1025-entry float tabulated curve built from `powf`; evaluated by `cmsEvalToneCurveFloat` | **complex** | float tabulated curve eval goes through `LerpFloat` 1D on `Table16`? No: `Table16` is built from floats and float eval uses `LerpFloat`. |
| `CheckGammaWordTable` (+`18/22/30TableWord`) | S | 2587-2635 | 1025-entry 16-bit tabulated curve, `floor(pow(in,g)*65535+0.5)` | **complex** | `in` is `(cmsFloat32Number)(i/1024.0)`, so `pow(float promoted to double, g)`; the float rounding of `in` matters and must be reproduced. |
| `CheckJointCurves` | S | 2641-2660 | `cmsJoinToneCurve(g3,g3,256)` is linear (`cmsIsToneCurveLinear`) | **complex** | forward gamma 3.0 joined with a *forward* gamma 3.0 as the reverse: `Join(X,Y)=Y^-1(X(x))`, so the result is the identity. |
| `GammaTableLinear` | S (`#if 0`) | 2665-2683 | dead code | simple | skip |
| `CheckJointCurvesDescending` | S | 2687-2711 | fakes a table-based descending curve by editing `Forward->Table16` and `Segments[0].Type = 0`, then reverses and joins | **complex** | **Direct poking of struct internals** (`Table16`, `Segments`). In Rust the test needs a constructor like `ToneCurve::from_table16_descending` or a `#[cfg(test)]` accessor. Setting `Segments[0].Type = 0` turns a parametric into a "table only" curve: `cmsReverseToneCurve` must go through the table-inversion path. |
| `CheckFToneCurvePoint` | S | 2715-2722 | `abs(Value - cmsEvalToneCurve16) < 2` | simple | |
| `CheckReverseDegenerated` | S | 2725-2764 | 16-pt table with flat 0 start and flat 0xffff end, reverse. Probe: g(0x5555)~0x5555, g(0x7777)~0x7777, g(0)~0x4444, g(0xFFFF)~0xFFFF (tol <2) | **complex** | `cmsReverseToneCurve` for table-based degenerate curves: `GetInterval` + linear interpolation inside the plateau. |
| `Build_sRGBGamma` | S | 2769-2780 | parametric type 4 with (2.4, 1/1.055, 0.055/1.055, 1/12.92, 0.04045) | simple | |
| `CombineGammaFloat` | S | 2786-2801 | 256-pt table `floor(g2(g1(i/255.f))*65535+0.5)` in float eval | **complex** | float32 chain; `f * 65535.0` is a *double* multiply of a float |
| `CombineGamma16` | S | 2805-2820 | 256-pt table, `g2(g1(_cmsQuantizeVal(i,256)))` via 16-bit eval | **complex** | uses `_cmsQuantizeVal` -> `_cmsQuickSaturateWord` |
| `CheckJointFloatCurves_sRGB`, `CheckJoint16Curves_sRGB` | S | 2823-2854 | sRGB curve + reverse combined linear (`cmsIsToneCurveLinear`) | **complex** | `cmsIsToneCurveLinear` uses a `0x0f` tolerance per entry, see `cmsgamma.c:1338`. |
| `CheckJointCurvesSShaped` | S | 2859-2875 | type-108 sigmoidal, p=3.2, joined with itself (4096 samples) | **complex** | Note, `Reverse` is computed but unused (only freed). The function is an involution, so the join is the identity. |
| `Gamma`, `CIE122`, `IEC61966_3`, `IEC61966_21`, `param_5`, `param_6`, `param_7`, `param_8`, `sigmoidal` | S | 2882-3013 | **reference implementations** of the parametric curve types 1-8 and 108 in float32 (pow in double, result cast to float) | **complex** (numerics) | These are independent oracles for `cmsParametricCurve` evaluation. They must be ported literally, including the `x >= -Params[2]/Params[1]` thresholds and the `e > 0` guards. |
| `CheckSingleParametric` | S | 3017-3054 | for 1001 x in 0..1: compare `fn(x)` vs `cmsEvalToneCurveFloat(tc)`, and `fn(inverse(tc)(y))` vs `fn(x)`; tol 1/65535 | **complex** | `x = (float)i/1000`. The inverse curve is built with type `-Type`. |
| `CheckParametricToneCurves` | S | 3058-3153 | runs types 1,2,3,4,5,6,7,8,108 with specific params | **complex** | Params listed in section 4. |

### 2.7 LUT building blocks (lines 3155-3411)

| name | S/E | lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `CheckLUTcreation` | S | 3158-3173 | `cmsPipelineAlloc(1,1)`, `cmsPipelineStageCount`, `cmsPipelineDup`; both 0 stages | simple | |
| `AddIdentityMatrix` | S | 3177-3185 | 3x3 identity matrix stage with zero offset | simple | `cmsStageAllocMatrix(3,3,Identity,NULL)`: the 4th row of the array is the 3 offsets, which `NULL` replaces |
| `AddIdentityCLUTfloat` | S | 3189-3207 | 2-grid float identity CLUT 3->3 | simple | |
| `AddIdentityCLUT16` | S | 3211-3230 | 2-grid 16-bit identity CLUT | simple | |
| `Add3GammaCurves` | S | 3236-3248 | 3 x `cmsBuildGamma(Curve)` stage; frees the curve right after (stage dups it) | simple | Rust: stage owns its curves (clone or `Arc`). |
| `CheckFloatLUT` | S | 3252-3280 | j in 0..65534: eval float pipeline on (j/65535f x3); `floor(out*65535+0.5) == j` | **complex** | requires the identity pipeline to be exact in float32 (matrix mult by 1/0, CLUT trilinear/tetrahedral on 2 nodes, gamma 1.0 float curve) |
| `Check16LUT` | S | 3284-3311 | 16-bit evaluate `cmsPipelineEval16`, must be exactly j | **complex** | `Eval16` converts to float, runs the stages and converts back with rounding (`_cmsQuickSaturateWord(x*65535)`). Pipeline with only 16-bit CLUT stages uses a 16-bit path. |
| `CheckStagesLUT` | S | 3316-3326 | input/output channels == 3 and the stage count matches | simple | |
| `CheckFullLUT` | S | 3330-3336 | stages check && Check16LUT && CheckFloatLUT; frees the lut | simple | |
| `Check1StageLUT` | S | 3340-3346 | matrix | simple | |
| `Check2StageLUT`, `Check2Stage16LUT` | S | 3351-3370 | matrix + CLUT float / 16 | simple | |
| `Check3StageLUT`, `Check3Stage16LUT` | S | 3375-3396 | matrix + CLUT + 3 gamma 1.0 curves | simple | |
| `Check4StageLUT` | S | 3401-3411 | matrix + CLUTfloat + gamma + matrix | simple | (`Check4Stage16LUT` at 3414 is the next agent's) |

### 2.8 testcms2.h

All declarations. It provides `CHDIR`, `cmsmin` (duplicated at line 45 of the .c, which is harmless), and the prototypes `IsGood*`, `PluginMemHandler`, `WatchDogContext`, `ResetFatalError`, `Die`, `Dot`, `Fail`, `SubTest`, `TestMemoryLeaks`, `Say` (used by `testplugin.c`), plus plug-in test declarations (`CheckSimpleContext` .. `CheckProfileUserData`) and `CheckProfileZOO`. It has no types. `lcms2_internal.h` is included, which is why the tests can touch `cmsToneCurve` / `cmsInterpParams` internals.

## 3. Data structures and Rust mapping

| C | Rust |
|---|---|
| global `ReasonToFailBuffer`/`SubTestBuffer`/`TotalTests`/`TotalFail`/`TrappedError`/`SimultaneousErrors`/`MaxErr` | Drop. `#[test]` gives pass/fail. Use a local `struct Tol { max_err: f64 }` or return `Result<f64, String>`. |
| `TestFn` function pointer | plain `fn() -> Result<(), String>`; a registry (`&[(&str, fn()->bool)]`) is only needed for a standalone binary runner mirroring `Check()`. |
| `dblfnptr` + `Params[]` | `fn(f32, &[f64]) -> f32`. Alternatively an `enum ParametricKind` + a closure. |
| `_cmsMemoryBlock` / `DebugMalloc` plug-in | Removed (allocator plug-ins are deleted). Optional: test-only counting `GlobalAlloc` (std feature) for leak checks. Not available/needed on wasm. |
| `DbgThread()` returning fake `cmsContext` | Removed. `cmsContext` semantic dissolves. |
| `cmsInterpParams*` with `Interpolation.Lerp16/LerpFloat` function pointers (union) | `InterpParams<'a>` or an owned struct holding the `Cow<[u16]>`/`Vec<f32>` table, plus enum `Interp { Lerp16(fn..), LerpFloat(fn..) }` or an enum-dispatched `fn eval16(&self, in:&[u16], out:&mut [u16])`. The tests assume params outlive the table pointer (`Check1D` creates params *before* filling the table!). In Rust the table must be fully built first. |
| `cmsPipeline*`, `cmsStage*` | `Pipeline { stages: Vec<Stage>, in_ch, out_ch }`; `Stage` as `enum StageData { Matrix, Curves(Vec<ToneCurve>), CLut16/CLutFloat, ...}` or `Box<dyn StageOps>`. `cmsPipelineInsertStage(AT_BEGIN/AT_END)` -> `insert_stage(Position, Stage)`. |
| `cmsToneCurve*` with public `Table16`, `Segments[0].Type`, `nEntries`, `InterpParams` | `ToneCurve` with private fields and test-only accessors (`pub(crate)` or `#[cfg(test)]`). `CheckJointCurvesDescending` needs mutable access to `table16` and `segment_type`. The more principled Rust route: an enum `CurveRepr { Parametric{kind,params}, Tabulated16(Vec<u16>), ... }`, with a `from_table16` constructor; changing `Segments[0].Type=0` then maps to building a `Tabulated16` curve directly. |
| `cmsCIELab`/`cmsCIEXYZ`/`cmsCIExyY`/`cmsCIELCh` | `#[repr(C)]`-free plain `struct`s with `f64` fields, `Copy` |
| `cmsHTRANSFORM` in `FakeCMYKParams`, the `void* Cargo` sampler | `FnMut(&[u16], &mut [u16]) -> bool` capturing `Transform`s by reference. No raw pointer. |
| `cmsHPROFILE` | `Profile` (owned). `cmsCloseProfile` -> `Drop`. `cmsLinkTag` -> an internal tag alias (`Tag::Link(sig)`). |
| `cmsUInt16Number Table[]` identity CLUT constants | `const` arrays; `CLut16 { n_grid: [u32; N], n_in, n_out, table: Vec<u16> }` |
| `cmsFloat32Number In[4]` with `Hint` in/out (reverse eval) | `fn eval_reverse_float(&self, target: &[f32], hint: Option<&[f32]>) -> Option<[f32;N]>`; the K-fixed 4->3 case uses a separate `fixed` parameter. Mind `Hint == NULL` meaning "start from the middle". |
| `cmsmin`, `CMSREGISTER` | `core::cmp::min`, drop |

## 4. Numeric fidelity notes (bit-for-bit)

Everything below is exercised by this unit's tests; the Rust implementation must produce the same values.

**4.1 Fixed point 15.16 and 8.8 (`cmsplugin.c`)**
```c
cmsS15Fixed16Number _cmsDoubleTo15Fixed16(cmsFloat64Number v)
{ return ((cmsS15Fixed16Number) floor((v)*65536.0 + 0.5)); }
cmsFloat64Number _cms15Fixed16toDouble(cmsS15Fixed16Number fix32) { return fix32 / 65536.0; }
cmsUInt16Number _cmsDoubleTo8Fixed8(cmsFloat64Number val)
{ cmsS15Fixed16Number GammaFixed32 = _cmsDoubleTo15Fixed16(val);
  return (cmsUInt16Number) ((GammaFixed32 >> 8) & 0xFFFF); }
cmsFloat64Number _cms8Fixed8toDouble(cmsUInt16Number fixed8) { return fixed8 / 256.0; }
```
- The Rust version: `(v * 65536.0 + 0.5).floor() as i32`. A cast of an out-of-range double to int is UB in C and saturating in Rust, so **it differs** for |v| > 32768. The test deliberately uses 32767.12.. only. Use `as i32` (saturating) and do not rely on C behaviour outside the +-32768 range.
- `>> 8` on a signed int is an arithmetic shift; in Rust `i32 >> 8` is also arithmetic. OK.
- In `TestSingleFixed8_8` the value is 255.123.., so `GammaFixed32 >> 8` = 0xFF1F, fits in u16 (exactly the case the mask covers).
- The cast to `cmsUInt16Number` of values > 0xFFFF are truncated (`& 0xFFFF`): use `as u16`.

**4.2 `_cmsQuickFloor`, `_cmsQuickFloorWord`, `_cmsQuickSaturateWord` (lcms2_internal.h:160-195)**
```c
const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5
union { cmsFloat64Number val; int halves[2]; } temp;
temp.val = val + _lcms_double2fixmagic;
return temp.halves[0] >> 16;      // little endian
...
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
{ return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{ d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d); }
```
- The trick relies on IEEE-754 round-to-nearest-even of `val + 1.5*2^36`: the low 32 bits of the double's bit pattern hold the integer part in the upper 16 bits of that half (the mantissa has a 16-bit fractional part at that exponent). It is a **floor with 16 fractional-bit resolution then truncation**: it rounds to the nearest multiple of 2^-16 first, and then floors, so values within 2^-17 below an integer round **up**. `floor(0.99999)`==0 but `floor(1 - 1e-6)` could give 1. The Rust port must NOT replace it with `f64::floor` if we want bit-for-bit results. Implement it exactly: `let t = (val + 103079215104.0).to_bits(); ((t as u32) as i32) >> 16`.
- The `(cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U` expression: the cast to u16 wraps negative values (-32767..0 -> 0x8001..0xFFFF), then adds 32767U in **unsigned int** arithmetic, and the result is truncated to u16 on return. Net effect is `(floor(d-32767) + 32767) mod 65536`. In Rust use `wrapping_add` on u16 or compute in u32 then `as u16`.
- `CheckQuickFloor` requires -1.234 -> -2 and -32767.1 -> -32768 (true floor semantics), so the 32-bit signed arithmetic shift is part of the contract.
- `halves[0] >> 16` is an arithmetic shift on `int`, so the sign is kept.
- wasm32 is little endian, no `CMS_USE_BIG_ENDIAN` branch is needed.
- `_cmsQuantizeVal(i, n) = _cmsQuickSaturateWord(i*65535.0/(n-1))` (cmslut.c:737) is used by `CombineGamma16`. Port exactly (note the division uses `MaxSamples - 1` as double).

**4.3 `BuildTable`**: `(cmsUInt16Number) floor(v + 0.5)` with `v = 65535.0*i/(n-1)`. This is true `floor` (libm), not the quick floor. The multiply is before the divide: `((double)65535.0 * i) / (n-1)`. Keep that order.

**4.4 16-bit 1D / 3D interpolation (cmsintrp.c)**
- Only the tests' tolerances are visible here: exact (tol 0) for 2, 4, 6, 18 points (65535 = 3*5*17*257 so nodes are exact), tol 1 for 3 points and all `Exhaustive` sizes (rounding).
- Rust must use the same fixed-point formula as C: `_cmsToFixedDomain`, `FIXED_TO_INT`, `FIXED_REST_TO_INT`, `LinearInterp(a,l,h) = (l + ROUND_FIXED_TO_INT((h-l)*a))` with the 16.16 domain (`Rest`, `Value16 * (n-1)` then `>>16`...). `Check1D(2,...)` through `Check3DinterpolationTetrahedral16` are exact tests of these formulas, so any off-by-one in `_cmsToFixedDomain(Input * Domain)` appears here.
- Float 3D tolerance is 1/65535 in f64 comparisons of f32 results: `IsGoodFixed15_16("Channel 2", Out[1], In[1]/2.F)`. The expected value is computed in **float** (`(cmsFloat32Number) In[1] / 2.F`) then compared in double. Keep f32 semantics.
- 3D float input generation: `(cmsFloat32Number)((cmsFloat32Number) i / 65535.0F)`. Float division in f32 (not f64 then cast). Rust: `i as f32 / 65535.0f32`.
- `Check3DinterpolationFloatTrilinear` and the 16-bit trilinear selection depends on `CMS_LERP_FLAGS_TRILINEAR`. 16-bit default is tetrahedral. Each flag combination picks a different evaluator.
- For nD (4..8) `Eval4Inputs` etc., the 16-bit routines recurse by interpolating two (n-1)-D results linearly on the first input. Tolerance 2 vs the sampler's exact integer function; Fn8D* are linear functions so interpolation should be close. The differential target is exactness against C, not tolerance 2.
- Sampler arithmetic is in `int`:
```c
return (cmsUInt16Number) ((a1 + 3* a2 + 3* a3 + a4 + a5 + a6 + a7 + a8 ) / (m + 4));
```
  `cmsUInt16Number` operands are promoted to int, `m` is `cmsUInt32Number`, so `(int)/(unsigned)` converts the sum to **unsigned** before dividing. All sums are non-negative so there is no difference, but Rust must pick `u32` for the division, not `i32` with a signed quotient (also OK since values are non-negative).

**4.5 `cmsStageSampleCLut16bit`**: iterates grid points, quantizes with `_cmsQuantizeVal(Colorant, nSamples[t])` (cmslut.c:788), and fills the table row-major with **the last input dimension varying fastest**. The granular variants use the `Dimensions` array per axis.

**4.6 Reverse interpolation (cmsPipelineEvalReverseFloat)**: the tests require an *exact* 0.0 result for a zero target (`Result[0] != 0 || ...` compared with `!=` in float), and a 1e-5 max error for the sweep. The C algorithm (Newton-Raphson with a Jacobian from `EvaluateFloat`, a 3x3 matrix solve `_cmsMAT3solve`, a fixed 30 iterations and the `INVERSION_FACTOR`), the starting point (`Hint` or the 0.5 centre) and the clamp of the result to 0..1 all need to match. Float32 accumulation of the Jacobian: keep f32 vs f64 identical to C. The 4->3 case does a `Fixed K` through `Target[3]`.

**4.7 Colorimetry**
- `cmsLabEncoded2FloatV2` / `cmsFloat2LabEncodedV2` must round-trip exactly for 0..65534, which depends on `_cmsQuickSaturateWord(x*65280 / 100)` style rounding (the V2 scale is 0xFF00/100 for L and 256/(65280) for a,b offset by 0x8000). Tests require exact word round-trip, so any rounding deviation is detected.
- `cmsDeltaE` is plain CIE76 `sqrt(dL^2+da^2+db^2)` in f64. Requirement `Max < 1E-12` means the Lab<->XYZ implementations must follow the C f/f^-1 branches (`Limit = 24/116`, `((24.0/116.0)*(24.0/116.0)*(24.0/116.0))`, `Y <= 0.008856` form ...). Use `f64::cbrt`? **No**: C uses `pow(t, 1.0/3.0)`. `cbrt` and `powf(1/3)` differ in the last ulp. For bit-for-bit use `libm::pow`. See section 5.
- `CheckTemp2CHRM` accuracy: the C function `cmsWhitePointFromTemp` uses polynomial fits at 4000-7000 K and 7000-25000 K with exact coefficient constants (kept in the cmswtpnt unit). `cmsTempFromWhitePoint` iterates through a Robertson table (`ISOTEMPERATURE` of 31 entries) and uses `mired` interpolation.

**4.8 Tone curves**
- `cmsBuildGamma(g)` -> `cmsBuildParametricToneCurve(1, &g)` builds a 4096-entry 16-bit table with `_cmsQuickSaturateWord(v*65535.0)` where the v comes from `DefaultEvalParametricFn` computed in double, plus a type-1 segment. Float evaluation `cmsEvalToneCurveFloat` evaluates the **parametric segment directly** when present (so `CheckGammaFloat` compares `pow(in,g)` with a segment evaluation `pow` in double cast to float: "MaxErr" is typically ~1e-8 or 0). The Rust port must evaluate segments with the same `libm::pow` and same cast sequence. Mismatching `powf` would change `|Err|`.
- `CheckGammaFloatTable` builds `Values[i] = powf(in,(float) g)`. This is **single precision `powf`**, which is platform libm dependent. A Rust `f32::powf` on wasm32 links to `libm`/compiler-builtins and may differ in the last ulp from glibc/macOS `powf`. Treat `powf` as a *test-data-generation* step: have the differential harness feed the same `Values` table to both sides, rather than regenerating it.
- `CheckGammaWordTable`: `(cmsUInt16Number) floor(pow(in, g) * 65535.0 + 0.5)` with `in` a float. `pow(in,g)` receives the float promoted to double.
- Parametric types, and the exact test parameters (the oracle functions live in this file):

| Type | Formula in test | Params |
|---|---|---|
| 1 | `Y = X^g` | 2.2 |
| 2 | CIE122: `(aX+b)^g`, X >= -b/a else 0 | 2.2, 1.5, -0.5 |
| 3 | IEC61966-3: `(aX+b)^g + c` for X >= -b/a (0 if e<=0), `c` otherwise | 2.2, 1.5, -0.5, 0.3 |
| 4 | IEC61966-2.1 (sRGB): `(aX+b)^g` X >= d, else `cX` | 2.4, 1/1.055, 0.055/1.055, 1/12.92, 0.04045 |
| 5 | `(aX+b)^g + e` X>=d, else `cX+f` | 2.2, 0.7, 0.2, 0.3, 0.1, 0.5, 0.2 |
| 6 | `(aX+b)^g + c` (no threshold) | 2.2, 0.7, 0.2, 0.3 |
| 7 | `a*log10(b*X^g + c) + d` | 2.2, 0.9, 0.9, 0.02, 0.1 |
| 8 | `a*b^(cX+d) + e` | 0.9, 0.9, 1.02, 0.1, 0.2 |
| 108 | sigmoidal `(1-(1-x)^(1/g))^(1/g)` | 1.9 (and 3.2 in `CheckJointCurvesSShaped`) |

  In the oracle code, the C `if (x >= -Params[2]/Params[1])` compares a `float x` against a `double`; keep it in double. The `(cmsFloat32Number)` final cast rounds to nearest f32.
- Tolerance per sample is `FIXED_PRECISION_15_16 = 1/65535` between two f32 values compared in double.
- `CheckSingleParametric` does `x = (cmsFloat32Number) i / 1000;` (float divide). `-Type` builds the inverse; the analytic inverse of each type is in cmsgamma.c; note type 7/8 inverse use `log10`/`pow`.
- `cmsJoinToneCurve(X, Y, nPoints)`: builds `Y^-1(X(t))` sampled at `nPoints` with `cmsEvalToneCurveFloat`, then 16-bit table via `_cmsQuickSaturateWord(Val*65535)`. `cmsIsToneCurveLinear` tolerates `diff > 0x0f` (cmsgamma.c:1338), so the join tests are loose, but they all go through `cmsReverseToneCurve`, which is numerically fragile: the reverse for a table curve uses `GetInterval` and a 16-bit-domain linear solve; `CheckReverseDegenerated` forces plateau handling (expected g(0) ~ 0x4444 = midpoint/first nonzero knot * (65535/15)... exactly the interpolated inverse of the flat 0 region start).
- `CheckJointCurvesDescending`: the descending test fakes the table: `Table16[i] = 0xffff - Table16[i]` for **i < 4096** and then `Segments[0].Type = 0`. This forces reverse via the 4096-entry table.
- `CheckFloatLUT`/`Check16LUT`: rounding `floor(Outf*65535.0 + 0.5)` where `Outf` is f32 and `65535.0` is double, so the product is performed in double. The float pipeline must produce `Outf` bit-identical to C for these 65535 inputs, or at least one that rounds to j. For the pipeline, `cmsPipelineEvalFloat` runs stages in float with a ping-pong buffer. `Eval16` goes through `From16ToFloat` (`/65535.0F`) then `FromFloatTo16` (`_cmsQuickSaturateWord(x*65535.0)`): double multiply of a float.

**4.9 Header time dependence**: `CreateTestProfiles` stores profiles, whose header creation date comes from `time()` (`cmsio0.c` `_cmsGetTime`), so byte-diffing saved profiles needs the date normalized (or an injected clock, which we need anyway since wasm32-unknown-unknown has no `std::time`). Profile ID (MD5) is only computed by `cmsMD5computeID` (flag), not here.

## 5. wasm32 / no_std concerns

- File I/O: `OneVirtual` (`cmsSaveProfileToFile`/`cmsOpenProfileFromFile`), `RemoveTestProfiles`, `DumpToneCurve` (IT8 file) and `CHDIR` are all lcms-std. In lcms-core tests use memory buffers (`save_to_mem` / `open_from_mem`).
- `printf`, `exit(1)`, `vsprintf`, `fflush`: harness only. No equivalent needed; `panic!` works in no_std tests under `cargo test` (tests are std anyway).
- libm: the numerics call `pow`, `powf`, `log10`, `floor`, `fabs`, `fabsf`, `sqrt`, `cbrt`-equivalents (`pow(x,1/3)`), `exp`/`log` inside `cmsEstimateGamma`/white-point routines. In `no_std`, `f64::powf`/`floor` are **not available in core**: use the `libm` crate. On wasm32, `std` forwards `pow` to the compiler-builtins `libm`. These are **not guaranteed identical to glibc/macOS libm in the last ulp**, so:
  - Differential tests against C must compile C with the *same* libm (e.g. link the C build against the Rust `libm` crate or use musl libm) or must allow 1-ulp tolerance where it is not exactly propagated through rounding.
  - For `CheckGammaFloatTable`/`CheckGammaWordTable`, generate the input tables once and share them.
- `floor`: `f64::floor` is not in `core` until recent Rust (`core::f64::math::floor` is unstable), so use `libm::floor` for no_std. Be careful that wasm32 has native `f64.floor`.
- `_cmsQuickFloor` type punning: use `f64::to_bits()` and `as u32 as i32` for a safe implementation. No union, no aliasing, no endianness branch.
- 64-bit exhaustive tests: `ExaustiveCheck3Dinterpolation*` iterate 255^3 = 16.6M evaluations, and `ExhaustiveCheck1DLERP` up to 4096 x 65536 = ~268M evaluations x2. These are slow in wasm. Keep `--exhaustive` natively only (`#[ignore]`).
- Threading: none in 1-3411. Atomic counters are not used.
- SIMD: none here. The interpolation tests are the correctness oracle for any future simd128 interpolators (bit-exactness of fast path vs scalar).
- `cmsUInt32Number` for sizes (e.g. `TotalMemory`) and `int` arithmetic: wasm32 `usize` is 32-bit, so use explicit `u32`/`i32` to match C.
- Stack: `Values[1025]` floats, `Tab[256]`... tiny. No concerns.
- Time: `cmsCreateProfilePlaceholder`/`cmsSaveProfile*` stamp the date (see 4.9). On `wasm32-unknown-unknown` `SystemTime::now()` panics; the stamp must come from an injected clock or JS `Date`.

## 6. Proposed port units

The testbed port is test code. Unit names are the units of work for the later coder stage. A mapping to the library modules they exercise is given in the last column.

| Unit | Functions | Complexity | Est. C LOC | Depends on | Exercises |
|---|---|---|---|---|---|
| T0 `testbed::harness` | `Die`, `Fail`, `SubTest`, `Check`, `IsGoodVal/Fixed15_16/Fixed8_8/Word/WordPrec`, tolerance constants, `CheckBaseTypes`, `CheckEndianness` (drop), `TestFn` registry | simple | 330 | none | n/a |
| T1 `testbed::fixedpoint` | `TestSingleFixed15_16`, `CheckFixedPoint15_16`, `TestSingleFixed8_8`, `CheckFixedPoint8_8`, `CheckD50Roundtrip`, `CheckQuickFloor`, `CheckQuickFloorWord` | simple (tests) but exercises complex primitives: the primitives themselves (`_cmsQuickFloor`) are **complex** | 190 | T0; lcms_core::plugin (fixed point), lcms_core::util (quick floor) | cmsplugin.c, lcms2_internal.h |
| T2 `testbed::interp1d` | `BuildTable`, `Check1D`, 9 `Check1DLERP*`, 2 exhaustive | simple/complex | 160 | T0; lcms_core::intrp | cmsintrp.c (1D) |
| T3 `testbed::interp3d_basic` | 4 `Check3Dinterpolation{Float,16}{Tetra,Tri}` + 4 exhaustive | complex | 330 | T0; intrp | cmsintrp.c (3D) |
| T4 `testbed::reverse_interp` | `CheckReverseInterpolation3x3`, `4x3` | complex | 165 | T0; lut (`Pipeline`, `Stage::clut16`), `eval_reverse_float` | cmslut.c, cmsintrp.c |
| T5 `testbed::interp_nd` | `Fn8D1-3`, `Sampler3D-8D`, `CheckOne3D-8D`, `Check3Dinterp`, `Check3DinterpGranular`, `Check4Dinterp`, `Check4DinterpGranular`, `Check5-8DinterpGranular` | complex | 540 | T0; lut (granular CLUT + sampler); intrp | cmslut.c, cmsintrp.c |
| T6 `testbed::interp_resample` | `Check4DinterpResampled` | complex | 40 | T0, T5; opt (`_cmsOptimizePipeline` resample path) | cmsopt.c |
| T7 `testbed::colorimetry` | `CheckLab2LCh`, `CheckLab2XYZ`, `CheckLab2xyY`, `CheckLabV2encoding`, `CheckLabV4encoding`, `CheckTemp2CHRM` | complex | 180 | T0; pcs, wtpnt | cmspcs.c, cmswtpnt.c |
| T8 `testbed::gamma_basic` | `CheckGammaEstimation`, `CheckGammaCreation16/Flt`, `CheckGammaFloat` (+3), `CheckGammaFloatTable` (+3), `CheckGammaWordTable` (+3) | complex | 200 | T0; gamma | cmsgamma.c |
| T9 `testbed::gamma_join` | `CheckJointCurves`, `CheckJointCurvesDescending`, `CheckFToneCurvePoint`, `CheckReverseDegenerated`, `Build_sRGBGamma`, `CombineGammaFloat`, `CombineGamma16`, `CheckJointFloatCurves_sRGB`, `CheckJoint16Curves_sRGB`, `CheckJointCurvesSShaped` | complex | 230 | T0; gamma (reverse/join), lut (`_cmsQuantizeVal`) | cmsgamma.c |
| T10 `testbed::parametric_oracles` | `Gamma`, `CIE122`, `IEC61966_3`, `IEC61966_21`, `param_5..8`, `sigmoidal`, `CheckSingleParametric`, `CheckParametricToneCurves` | complex (literal float semantic) | 280 | T0; gamma | cmsgamma.c |
| T11 `testbed::lut_blocks` | `CheckLUTcreation`, `AddIdentityMatrix`, `AddIdentityCLUTfloat`, `AddIdentityCLUT16`, `Add3GammaCurves`, `CheckFloatLUT`, `Check16LUT`, `CheckStagesLUT`, `CheckFullLUT`, `Check1StageLUT`..`Check4StageLUT` | simple | 260 | T0; lut | cmslut.c |
| T12 `testbed::profile_builders` | `Create_AboveRGB`, `Create_Gray22/30/GrayLab`, `Create_CMYK_DeviceLink`, `Clip`, `ForwardSampler`, `ReverseSampler`, `CreateFakeCMYK`, `OneVirtual`, `CreateTestProfiles` (`RemoveTestProfiles`, lcms-std) | complex (CreateFakeCMYK/samplers) | 360 | T0, T5-ish; virtual profiles, xform, io0 | cmsvirt.c, cmsxform.c, cmsio0.c |

The memory plug-in and context scaffolding (lines 68-262 except `Die`/`Fail`/`Dot`/`Say`) have no Rust counterpart. They are not ported.

## 7. Suggested differential tests (Rust vs C)

These are **oracles**: run the same input through the C build (via a small C shim/harness that dumps values, or by linking the C lib in the Rust test crate as `cc`-built static library through `bindgen` for tests only) and the Rust library, then compare with exact equality unless noted. Tests are classified as: A) pure-memory deterministic, no profiles; B) needs generated profiles; C) tolerance only (not bit-exact because of libm).

**A. Pure numerics (no data files)**
1. **Fixed point**: for 1M random f64 in [-32768, 32767.99], and the tests' constants, compare `_cmsDoubleTo15Fixed16`, `_cms15Fixed16toDouble`, `_cmsDoubleTo8Fixed8` (up to 255.99), `_cms8Fixed8toDouble`. Exact.
2. **QuickFloor family**: exhaustive over i in -32768..32767 at offsets {-1e-6, 0, 0.1234, 0.5, 0.999999, 1-2^-17, 1-2^-18}: `_cmsQuickFloor`, `_cmsQuickFloorWord`, `_cmsQuickSaturateWord`, `_cmsQuantizeVal(i, n)` for n in {2..65535 stride}. Exact. This pins the quick floor behaviour decision (magic number vs libm floor).
3. **1D 16-bit interpolation**: replay `Check1D` (n = 2..4096, ascending and descending) but record the full 65536-entry output table; compare to C exactly. Plus random tables with random sizes (n in 2..1025), 65536 inputs.
4. **1D float interpolation**: random f32 tables, random f32 inputs in [-0.1, 1.1] (checks clamping), exact bit equality (`f32::to_bits`).
5. **3D 16-bit/float, tetrahedral and trilinear**: the 4 tests' 2x2x2 tables on the full diagonal and the `r,g,b < 255` grid (exact), plus random tables of random grid sizes (2..33 per axis, granular) and random inputs. Compare all channels exactly.
6. **nD (4..8) interpolation**: replay `Check4D..8DinterpGranular` with the dimensions in the tests, over the 8 probe points plus 100k random points; record Out1[3] for C and Rust, exact. Also 1..15 input CLUTs for the generic fallbacks (`Eval` for n>8 inputs is not used here).
7. **Stage sampler**: `cmsStageSampleCLut16bit` with `Sampler3D..8D` produces an identical table (compare the CLUT table bytes), including the granular variants. This validates `_cmsQuantizeVal` and iteration order.
8. **Reverse interpolation**: replay `CheckReverseInterpolation3x3/4x3` and compare each `Result[]` bitwise for 101 targets (float equality), plus random 3x3 and 4x3 CLUTs with random targets and hints (include NULL hint). Because it is iterative, differences in float accumulation order will show up here, so it is a high-value test.
9. **Lab/XYZ/xyY/LCh and encodings**: for the 11x33x33 grid and 100k random Lab values, compare each intermediate (`cmsLab2LCh`, `cmsLCh2Lab`, `cmsLab2XYZ(NULL)`, `cmsXYZ2Lab(NULL)`, `cmsXYZ2xyY`, `cmsxyY2XYZ`, `cmsDeltaE`) bit-for-bit with f64 `to_bits`; this requires matching libm `pow` (or `cbrt`) (see section 5). If libm differs by an ulp, assert <= 4 ulp.
   - Lab encoded V2/V4: all 65536 inputs x 3 channels, plus random float Lab values to encode, exact.
10. **Black body**: T = 4000..24999 compare `cmsWhitePointFromTemp` x,y bits and `cmsTempFromWhitePoint` result.
11. **Tone curves**:
    - `cmsBuildGamma` for g in {1.0, 1.8, 2.2, 3.0, 2.19921875, random 0.1..5}: compare the full 4096-entry `Table16` and `cmsEvalToneCurve16` over all 65536 inputs (exact), `cmsEvalToneCurveFloat` on 65536 f32 inputs (bits), and `cmsEstimateGamma(c, 0.001)` (bits).
    - Tabulated float/16-bit curves: use the same input `Values` tables for both (fed via the C harness), compare evals and `cmsEstimateGamma`.
    - Parametric types 1..8 and 108 with exactly the parameters of `CheckParametricToneCurves` and random params: forward and inverse (`-Type`) on i/1000 and 65536 float inputs; compare bit-exact. This also checks the oracle functions (the ports of `Gamma`...`sigmoidal` should themselves be verified as equal to C: they are plain C math, so any mismatch is a libm issue).
    - Reverse/Join: `cmsReverseToneCurve` and `cmsJoinToneCurve` for (gamma3,gamma3,256), (descending fake, 256), (degenerated 16-pt table), (sRGB float/16 combos), (sigmoidal 3.2, 4096): compare `Table16` contents exactly, and `cmsIsToneCurveLinear`.
12. **Pipelines**: build the 1..5-stage identity pipelines of `CheckXStageLUT` and compare `cmsPipelineEval16`/`EvalFloat` for 65535 diagonal points plus random cubes; also `cmsPipelineDup` equality; also stage count and channels. Exact.
13. **Optimization**: replay `Check4DinterpResampled`: compare the resulting optimized CLUT table (after `_cmsOptimizePipeline` with FORCE_CLUT|GRIDPOINTS(9)) with the C table, and its outputs over random probes. Exact.

**B. Profile-level**
14. `CreateTestProfiles`: each of the 14 profiles serialized by Rust vs by C. Normalize the creation date (inject a fixed clock) and compare the byte streams exactly. Differences would pinpoint divergences in tag writers (XYZ, curve, desc `mluc`, CLUT `mft2`/`mAB`), the sRGB builder (inverse parametric), `cmsCreateBCHSWabstractProfile` (its sampler uses `CIECAM02`-free BCHS math), the ink-limiting device link and `cmsLinkTag` sharing (tag offsets deduplicated).
15. `CreateFakeCMYK(300, FALSE)` and `(.., TRUE)`: the CLUTs are produced by running transforms (Lab16 -> sRGB double -> ink limit). Compare the CLUT tables byte-by-byte and the 17^3x4 and 17^4x3 outputs; this is a deep end-to-end check on xform float/16 paths with NOOPTIMIZE|NOCACHE.
16. Round-trip: Rust-written profile loaded by C and vice versa (open with the other implementation, then compare `cmsReadTag` of all tags) to validate the I/O layer.

**C. Settings for test harness**
- Seeded PRNG (xorshift64) so the C shim and the Rust test use identical random inputs; or have the C shim emit a binary golden file (inputs + outputs, little endian) checked in under `testdata/golden/*.bin` so the Rust CI does not need a C compiler. Recommended: generate goldens once from the C build, and commit them (they are small: 65536 x u16 = 128 KB per curve).
- Exhaustive (`--exhaustive` equivalents) go behind `#[ignore]` / a cargo feature.

**Usable as ready-made unit tests without a C oracle** (self-checking, from the tolerances in this file): all `Check*` functions of sections 2.3-2.7 (everything except `CheckGammaFloat*`'s printed error and the profile-creation tests, which only smoke-test writers).
