# Analysis: cmssamp (src/cmssamp.c)

## 1. Overview and role in the pipeline

Despite its header comment ("resampling and LUT optimization, black point detection and black preservation"), the 602-line file contains ONLY black point detection (the resampling/BPC-preservation code lives elsewhere: cmscnvrt.c, cmsgmt.c, cmsopt.c). It provides:

- `cmsDetectBlackPoint` (exported): black point (XYZ, PCS-relative) of a profile for an intent, used as "input" black.
- `cmsDetectDestinationBlackPoint` (exported): Adobe-paper algorithm for destination (output) black point, with a 256-step Lab L* round-trip ramp, monotonic fix, straightness test and least-squares quadratic fit.
- Helpers: round-trip Lab->Profile->Lab transform builder, darker-colorant black point, perceptual-black round trip, ink-space predicate, quadratic-fit root.

Callers (outside this unit): cmscnvrt.c (`ComputeConversion` / BPC via `cmsDetectBlackPoint` / `cmsDetectDestinationBlackPoint`), cmsgmt.c, public API users. The code is a thin orchestration layer over the transform engine: its numeric output depends on the full pipeline (profile reading, Lab<->XYZ, extended transform creation, Lab double formatter, interpolation). Fidelity of this unit depends largely on those dependencies; the unit's own arithmetic is plain f64.

Gating: `CMS_USE_PROFILE_BLACK_POINT_TAG` block (media black point tag) is `#ifdef`'d out by default. Port it behind a cargo feature (`black-point-tag`), default off. Requires `cmsReadTag(MediaBlackPoint)`, `_cmsReadMediaWhitePoint`, `cmsAdaptToIlluminant`, `cmsXYZ2Lab`.

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `CreateRoundtripXForm` | static | ~28 | Builds 4-profile extended transform Lab4 -> profile(intent) -> profile(rel. col.) -> Lab4, Lab double in/out, flags NOCACHE\|NOOPTIMIZE, adaptation states all 1.0, BPC all FALSE. Closes hLab afterward. | simple | Needs `create_extended_transform` API from lcms-core with a slice of profiles/intents/bpc/adaptation. Profile handle is used twice (index 1 and 2), so profiles must be shareable (`&Profile` or `Arc`/`Rc`), not moved. Returns `Option<Transform>`/`Result`. Intents[0..4] = {RelCol, nIntent, RelCol, RelCol}. |
| `BlackPointAsDarkerColorant` | static | ~75 | Transforms the darkest colorant (from `_cmsEndPointsBySpace`) via profile to Lab2 (double), neutralises, clamps L, converts to XYZ. | complex | Sequence of early-outs each returning FALSE with BP=0 (see notes). L clamp order is subtle. Uses Lab V2 profile deliberately to avoid recursion. `dwFlags` unused. Transform in = 16-bit n-channel (`cmsFormatterForColorspaceOfProfile(hInput,2,FALSE)`), out = TYPE_Lab_DBL. |
| `BlackPointUsingPerceptualBlack` | static | ~35 | Round trip Lab(0,0,0) through profile with perceptual intent then rel-col, clamp L<=50, a=b=0, to XYZ. | simple | Returns TRUE with BP=0 when perceptual not supported as input (note: TRUE, unlike others); FALSE only if the xform fails. |
| `isInkColorspace` | static | ~40 | Predicate: CMYK, CMY, MCH1..F, 1color..15color. | simple | `matches!` on a `ColorSpaceSignature` enum. Note: NOT Gray/RGB. |
| `cmsDetectBlackPoint` | exported | ~85 | Public entry: class/intent gating, v4 perceptual/saturation fixed black, optional BP tag, output-class ink profile -> perceptual black, else darker colorant. | simple | Branching only; delegates numeric work. Contains the cfg-gated tag block. Output-param -> return `Result<CieXyz, _>`/`Option` (see sec. 3 on FALSE-with-zero semantics). |
| `RootOfLeastSquaresFitQuadraticCurve` | static | ~55 | Normal-equation LSQ fit y = a x^2 + b x + c via 3x3 solve; returns root/vertex-ish value clamped to [0,50]. | complex | Float-order-of-operations critical; uses `_cmsMAT3solve` (cmsmtrx.c, det tolerance). Dead code (second `fabs(a)<1e-10` check). |
| `cmsDetectDestinationBlackPoint` | exported | ~190 | Adobe BPC destination black point algorithm. | complex | Stack arrays of 256 f64; many exit paths; fixed-iteration loops with subtle index ranges; relies on round-trip transform numerics. |

Total functions: 7 (2 exported). Macros: `cmsmin`, `cmsmax` (plain ternaries, NaN-sensitive, see sec. 4).

## 3. Data structures and Rust mapping

No structs are defined in this file. Types used:

- `cmsHPROFILE` -> `&Profile` (borrowed; transform creation needs the same profile twice; Lab profiles are created locally and dropped = `cmsCloseProfile`).
- `cmsHTRANSFORM` -> owned `Transform` value; `cmsDeleteTransform` becomes `Drop` (RAII; delete the explicit calls). Remember every early-return path in C frees correctly, in Rust automatic.
- `cmsContext ContextID` (via `cmsGetProfileContextID` / `*THR` calls) -> dropped; no context in Rust (plugins removed). Use non-THR variants.
- `cmsCIEXYZ* BlackPoint` out-param -> return value. Preserve the C convention that on failure BlackPoint is written as (0,0,0): use `fn detect_black_point(...) -> (bool, CieXyz)` or, cleaner, `Result<CieXyz, BlackPointError>` where callers in cmscnvrt.c that ignore the return and use the zeroed BP are given `.unwrap_or(CieXyz::ZERO)`. IMPORTANT: callers must still see BP=0 on failure. Recommend a small struct/tuple `BlackPoint { xyz: CieXyz, ok: bool }` to avoid semantic loss; `BlackPointUsingPerceptualBlack` returns ok=TRUE with zero BP.
- `cmsCIELab`, `cmsCIEXYZ` -> `#[derive(Copy,Clone)] struct CieLab{l,a,b: f64}`/`CieXyz{x,y,z: f64}`.
- `cmsMAT3` / `cmsVEC3` -> `[[f64;3];3]` / `[f64;3]` newtypes from lcms-core matrix module (`mat3_solve`).
- `cmsBool BPC[4]`, `cmsFloat64Number States[4]`, `cmsUInt32Number Intents[4]`, `hProfiles[4]` -> `[bool;4]`, `[f64;4]`, `[u32;4]` (or `Intent` enum), `[&Profile;4]`.
- Intent constants -> `enum Intent { Perceptual=0, RelativeColorimetric=1, Saturation=2, AbsoluteColorimetric=3 }`; note `cmsDetect*` rejects absolute intent (and any unknown value) with FALSE/zero BP. Accept raw u32 at the wasm boundary or `Intent` enum with explicit "unsupported" rejection path.
- `cmsColorSpaceSignature`/`cmsProfileClassSignature` -> Rust enums with `#[non_exhaustive]` and an `Unknown(u32)` variant so that `isInkColorspace` and class gating keep default arms.
- `cmsUInt16Number* Black` from `_cmsEndPointsBySpace` -> `&'static [u16]` (static tables in lcms-core).
- `T_CHANNELS(dwFormat)` -> format descriptor type with `channels()`; `TYPE_Lab_DBL` -> format constant.
- Stack arrays `inRamp/outRamp/yRamp/x/y[256]` -> `[f64;256]` (no heap needed). `n` count of selected points stays `usize` (note C `int`).

## 4. Numeric fidelity notes (bit-for-bit)

All arithmetic is IEEE f64; avoid `mul_add`/FMA fusion (Rust does not auto-fuse; wasm32 has no FMA anyway, but keep expression order identical). Do not use `f64::powi` for `xn*xn*xn*xn`.

1. **Ramp construction**
```c
Lab.L = (cmsFloat64Number) (l * 100.0) / 255.0;
Lab.a = cmsmin(50, cmsmax(-50, InitialLab.a));
Lab.b = cmsmin(50, cmsmax(-50, InitialLab.b));
```
Compute `(l as f64 * 100.0) / 255.0` (NOT `l as f64 * (100.0/255.0)`). Clamp via explicit ternaries, not `f64::clamp` (clamp panics on NaN bounds and differs on NaN input: C `cmsmin(50, cmsmax(-50, NaN))`: `cmsmax(-50,NaN)` = `(-50 > NaN) ? -50 : NaN` = NaN; `cmsmin(50,NaN)` = `(50<NaN)?50:NaN` = NaN. Implement helper `fn cmsmax(a,b)->f64 { if a > b {a} else {b} }`, `cmsmin(a,b) { if a < b {a} else {b} }` with exact operand order to reproduce NaN/-0.0 behaviour; do NOT use `f64::min/max` (which return the non-NaN operand).)

2. **Monotonic fix** (note index ranges: starts at 254, loop ends before 0; indices 0 and 255 never modified)
```c
for (l = 254; l > 0; --l) {
    outRamp[l] = cmsmin(outRamp[l], outRamp[l+1]);
}
```
Rust: `for l in (1..=254).rev()`. Sequential in-place (each uses already-updated outRamp[l+1]).

3. **Check**: `if (! (outRamp[0] < outRamp[255]))` -- negated comparison; true for NaN. Write as `!(a < b)`, not `a >= b`.

4. **Straight midrange test**
```c
if (! ((inRamp[l] <= MinL + 0.2 * (MaxL - MinL) ) ||
       (fabs(inRamp[l] - outRamp[l]) < 4.0 )))
    NearlyStraightMidrange = FALSE;
```
Keep the exact expression `MinL + 0.2 * (MaxL - MinL)`. Only evaluated when Intent == RELATIVE_COLORIMETRIC. If straight: `cmsLab2XYZ(NULL, BlackPoint, &InitialLab)` with default D50 white point (NULL) and return TRUE.

5. **Normalisation / selection**
```c
yRamp[l] = (outRamp[l] - MinL) / (MaxL - MinL);
...
if (ff >= lo && ff < hi) { x[n]=inRamp[l]; y[n]=yRamp[l]; n++; }
```
lo/hi: RelCol 0.1/0.5; otherwise 0.03/0.25. MaxL-MinL > 0 is guaranteed by the earlier check (barring NaN). `n < 3` -> failure (BP=0, FALSE), but the fit function itself returns 0 for `n < 4`, so n==3 yields L=0 and returns TRUE with black = XYZ(0) -- replicate (quirk).

6. **Least-squares fit** (accumulation order and expression association matter):
```c
sum_x  += xn;
sum_x2 += xn*xn;
sum_x3 += xn*xn*xn;       // ((xn*xn)*xn)
sum_x4 += xn*xn*xn*xn;    // (((xn*xn)*xn)*xn)
sum_y += yn;
sum_yx += yn*xn;
sum_yx2 += yn*xn*xn;      // ((yn*xn)*xn)
...
_cmsVEC3init(&m.v[0], n,      sum_x,  sum_x2);   // n converted int -> double
_cmsVEC3init(&m.v[1], sum_x,  sum_x2, sum_x3);
_cmsVEC3init(&m.v[2], sum_x2, sum_x3, sum_x4);
_cmsVEC3init(&v, sum_y, sum_yx, sum_yx2);
if (!_cmsMAT3solve(&res, &m, &v)) return 0;
a = res.n[2]; b = res.n[1]; c = res.n[0];
if (fabs(a) < 1.0E-10) {
    if (fabs(b) < 1.0E-10) return 0;
    return cmsmax(0, cmsmin(50, -c/b ));
} else {
    d = b*b - 4.0 * a * c;
    if (d <= 0) return 0;
    else { rt = (-b + sqrt(d)) / (2.0 * a); return cmsmax(0, cmsmin(50, rt)); }
}
```
Notes: `-c/b` is `(-c)/b`. `4.0 * a * c` is `(4.0*a)*c`. `d <= 0` false for NaN (falls to sqrt(NaN)). `sqrt` -> `f64::sqrt` (correctly rounded in both; in no_std use `libm::sqrt` or `core::intrinsics`; `f64::sqrt` is std-only until recent Rust: on wasm32 it lowers to `f64.sqrt` which is exact; with `no_std` use `libm::sqrt`, also correctly rounded). The inner `fabs(a) < 1e-10` re-check is dead code; may be dropped. The root returned is `(-b + sqrt(d))/(2a)` only (not the other root) -- keep as is. Note the order `cmsmax(0, cmsmin(50, x))`: if x is NaN, cmsmin(50,NaN)=NaN, cmsmax(0,NaN)=(0>NaN)?0:NaN = NaN.
   Matrix solve (`_cmsMAT3solve` in cmsmtrx.c) does inverse by cofactors with `MATRIX_DET_TOLERANCE 0.0001` then multiplies; that is a dependency whose bit-exact port is a prerequisite (another unit's responsibility, but test it jointly). Note the tolerance is absolute: sums for x in [0,100] are huge so det is huge; failure occurs rarely.

7. **Post-fit**: `if (Lab.L < 0.0) Lab.L = 0;` (never triggers given the clamp but keep); `Lab.a = InitialLab.a; Lab.b = InitialLab.b;` then `cmsLab2XYZ(NULL, BlackPoint, &Lab)`. Note a/b here are the *unclamped* InitialLab values (not the +-50 clamped ones used in the ramp). For the perceptual/saturation path InitialLab = (0,0,0).

8. **BlackPointAsDarkerColorant clamp order** (replicate exactly):
```c
Lab.a = Lab.b = 0;
if (Lab.L > 95) Lab.L = 0;       // synthetic negative profiles
else if (Lab.L < 0) Lab.L = 0;
else if (Lab.L > 50) Lab.L = 50;
```
NaN L passes through unchanged. Then `cmsLab2XYZ(NULL,&BlackXYZ,&Lab)`.

9. **BlackPointUsingPerceptualBlack**: `if (LabOut.L > 50) LabOut.L = 50; LabOut.a = LabOut.b = 0;` (no lower clamp; negative L preserved). Input is Lab (0,0,0) as TYPE_Lab_DBL into a Lab4 profile; round-trip through the "Lab4 -> profile(perceptual) -> profile(relcol) -> Lab4" chain with NOOPTIMIZE (so the unoptimized pipeline with 16-bit-or-float interpolation per profile stage is evaluated: must match C pipeline stage-by-stage, including Lab V4 encoding conversion at the edges and any 16-bit quantization inside the stages. That is the heaviest fidelity dependency).

10. **v4 constants**: `cmsPERCEPTUAL_BLACK_X/Y/Z` = 0.00336, 0.0034731, 0.00287 (see lcms2.h); copy literally (f64 literals parse identically).

11. **BP tag path (feature gated)**: `cmsAdaptToIlluminant(&Untrusted, &MediaWhite, cmsD50_XYZ(), &BlackXYZ)`; `cmsXYZ2Lab(NULL,...)`, clamp `L > 50 -> 50`.

12. **Flags/transform formats**: roundtrip uses `TYPE_Lab_DBL` in/out with `cmsFLAGS_NOCACHE|cmsFLAGS_NOOPTIMIZE`; darker-colorant uses 16-bit n-channel (format from `cmsFormatterForColorspaceOfProfile(.,2,FALSE)`) -> TYPE_Lab_DBL with the same flags and the Lab *V2* profile as destination. Be sure the format/flag combination chooses the same (unoptimized) pipeline in Rust, since fast paths (float/16-bit optimization) would produce different rounding.

13. **Doubles to integer indexing**: none. `l*100.0` int->double is exact.

## 5. wasm32 / no_std concerns

- No file I/O, threads, time, or globals in this unit. Pure compute: suitable for lcms-core (`no_std + alloc`).
- `fabs`, `sqrt`: use `libm` crate (`libm::fabs/sqrt`) or `f64::abs` (core) for abs; `sqrt` needs `libm` in no_std on older toolchains (or `core::f64::math` if available). Results are IEEE-exact for sqrt, so no fidelity risk.
- Stack: `inRamp,outRamp,yRamp,x,y` = 5 x 2 KiB = 10 KiB on stack, fine for wasm (default 1 MiB stack). Keep as arrays, or reuse buffers.
- Transform creation inside cost: 256 single-pixel `do_transform` calls through an unoptimized 4-profile pipeline; consider an optional batch API (`do_transform` with 256 pixels) that returns identical results (cache disabled, so per-pixel equals batched). It is legal to batch ramp: transform is stateless w/o cache; verify equivalence in tests.
- wasm-bindgen: expose `detect_black_point(profile, intent, flags) -> Float64Array[3] | undefined` at the lcms-wasm layer; the core returns a Rust struct.
- No `#ifdef` platform code in this file other than `CMS_USE_PROFILE_BLACK_POINT_TAG`.
- Out-param + `cmsBool` semantics must be mapped carefully; don't panic across the wasm boundary on failure paths.

## 6. Proposed port units

Single small file; two units (the second depends on the first and on external units), or one unit if the coder prefers. Proposed:

1. **`bp_helpers`** (module `lcms_core::samp`, helpers) -- `is_ink_colorspace`, `create_roundtrip_xform`, `black_point_as_darker_colorant`, `black_point_using_perceptual_black`, `root_of_least_squares_fit_quadratic_curve`, plus `cmsmin/cmsmax` helpers. Complexity: complex (fit + clamp order + transform plumbing). ~260 C LOC. Depends on: profile API (`get_color_space`, `is_intent_supported`, `get_profile_context`), `endpoints_by_space`, `format_for_colorspace_of_profile`, `create_lab2/lab4_profile`, `create_transform`, `create_extended_transform`, `do_transform`, `lab2xyz`, `mat3_solve`/`vec3_init`.
2. **`bp_detect`** -- `detect_black_point`, `detect_destination_black_point` (ramp, monotonic, straightness, curve fitting). Complexity: complex (long numeric control flow with many exit paths). ~340 C LOC. Depends on unit 1 plus `get_device_class`, `get_encoded_icc_version`, `is_matrix_shaper`, `is_clut`, `xyz2lab`, `lab2xyz`, optional BP tag deps.

Both rate "complex" (Sonnet). Could split `is_ink_colorspace` as trivial (Haiku) but it is ~40 lines; leave inside unit 1.

## 7. Suggested differential tests

Build the C library as a test oracle (static lib + small harness dumping hex bit patterns of f64 results), then compare against Rust with exact `to_bits()` equality.

1. **Black point sweep across profiles**: for each profile in testbed (sRGB built-in, Lab2/Lab4, XYZ, Gray built-in, `*lcms` test profiles: `test1.icc`..`test5.icc`, `bad.icc`, CMYK/SWOP-like profiles, matrix-shaper v2 and v4, LUT v2 and v4 output profiles, linearization/gamma gray, device link/abstract/named color for rejection paths) x intents {0,1,2,3, plus invalid 4/99} x both functions: compare ok flag and XYZ bits. Includes check that failure produces exactly (0,0,0).
2. **v4 shortcut**: V4 profile + Perceptual/Saturation: expect fixed constants; matrix-shaper v4 expects darker-colorant result.
3. **Quadratic fit unit test**: random and edge ramps (synthetic x,y arrays, n in {0,3,4,5,50,256}; a ~ 1e-11 boundary; d <= 0; singular matrix; NaN/Inf inputs); compare bits. Expose the function as `pub(crate)` test hook; in C, harness copies the static function (or compiles with `-Dstatic=` to export).
4. **Ramp pipeline**: expose intermediate `inRamp/outRamp` (instrument C copy) to verify the round trip transform numerics before monotonic fix; verify monotonic fix equality (indices 0 and 255 untouched).
5. **Straight midrange boundary**: synthetic transform with output ramp where |in-out| is exactly 4.0 or at 0.2 threshold to check `<`/`<=`; use property tests with perturbed profiles.
6. **Ink-limited CMYK output profile**: ensure the `INTENT_RELATIVE_COLORIMETRIC && OutputClass && ink space` branch (perceptual black round trip) matches; also non-output-class CMYK (input/display) falls to darker colorant.
7. **n == 3 quirk** and `n < 3` failure: construct profile (or inject) producing few shadow points.
8. **Bit pattern sanity for clamps**: NaN-producing synthetic profiles (e.g. broken curves) to confirm `cmsmin/cmsmax` operand order.
9. **End-to-end**: BPC transforms (`cmsFLAGS_BLACKPOINTCOMPENSATION`) between assorted profile pairs: output pixels bit-identical (exercises these functions via cmscnvrt).
10. Feature-gated BP tag path: build C with `-DCMS_USE_PROFILE_BLACK_POINT_TAG` and test the Rust feature equivalently with profiles carrying `bkpt` tags (valid, absurd chroma, L>50).
