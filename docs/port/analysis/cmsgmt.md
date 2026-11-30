# Porting spec: cmsgmt (src/cmsgmt.c, 662 lines)

## 1. Overview and role

cmsgmt.c holds gamut-related and "profile analysis" helpers that sit ABOVE the transform
engine (cmsxform / cmscnvrt / cmsopt) and the profile/pipeline layers. It builds *derived
objects by running transforms*:

- `_cmsChain2Lab`: append a Lab V4 identity profile to a profile chain, build an extended transform (used by black-preserving intents in cmscnvrt.c via `_cmsBuildKToneCurve`, and by cmssamp.c for black point detection).
- `_cmsBuildKToneCurve`: K -> L* tone curve for CMYK->CMYK black-preserving intents.
- `_cmsCreateGamutCheckPipeline`: builds a 3->1 pipeline (Lab16 -> dE-coded gamut LUT) used by softproofing / gamut-check in cmsxform.c/cmscnvrt.c.
- `cmsDetectTAC`: total area coverage estimation for CMYK output profiles.
- `cmsDesaturateLab`: pure-math Lab gamut-box clamp (used by cmssamp.c black point code and public API).
- `cmsDetectRGBProfileGamma`: estimates RGB gamma (used by cmsopt.c to select linear-space optimizations).

Almost no logic of its own: it is orchestration over transforms plus a few pieces of floating-point math. Fidelity risk is concentrated in the sampler (GamutSampler) and `_cmsQuickFloor`, and in float32 truncations of intermediate values. Depends heavily on the transform layer being ported bit-exactly.

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsChain2Lab` | exported (internal, `_cms` prefix) | 32-86 (~55) | Copy param arrays into 256-slot stack arrays, append Lab4 profile (BPC=0, adapt=1.0, RelCol), create extended transform, close Lab profile | simple | Use `Vec`/slices instead of fixed 256 arrays but keep the `nProfiles > 254 -> None` check. Return `Option<Transform>`/`Result`. Lab profile dropped automatically (RAII) after transform is created; transform must own/Arc whatever it needs of the Lab profile (C transform does not keep profile handles; it copies pipeline). |
| `ComputeKToLstar` | static | 91-133 (~43) | Run CMYK_FLT -> Lab_DBL transform on K ramp (C=M=Y=0, K=0..100), sample 1-L/100 into f32 table, build tabulated float tone curve | complex (float32 truncation, depends on transform + tone curve) | f32 casts must be exact (see 4). Allocation failure path disappears (Vec). Transform freed on all paths. |
| `_cmsBuildKToneCurve` | exported (internal) | 139-191 (~53) | Validate CMYK in/out + output class; compute K->L* for chain[0..n-1] and for last profile; join the two curves with `cmsJoinToneCurve(in,out,nPoints)`; require monotonic | complex | Pointer arithmetic `Intents + (nProfiles-1)` -> slice `&intents[n-1..]`. Note `ComputeKToLstar(..., nProfiles-1, ...)` with possibly nProfiles-1 == 0 is not guarded (nProfiles>=1 assumed; nProfiles==1 -> chain of 0 profiles + Lab; check C behavior and replicate: cmsCreateExtendedTransform with 1 profile (Lab only) is valid). Guard `nProfiles == 0` in Rust (C reads hProfiles[-1] = UB) -> return None. |
| `GAMUTCHAIN` | struct (static typedef) | 198-204 | Cargo for sampler: 3 transform handles + threshold | simple | Rust struct holding `&Transform` x3 + f64 threshold (borrowed by closure). |
| `GamutSampler` | static | 213-278 (~65) | Per-CLUT-node: Lab round trip through hForward/hReverse twice, compute dE1/dE2, encode out-of-gamut distance in Out[0] | complex (float compare/rounding; cmsDoTransform with 16-bit and Lab-double formats; _cmsQuickFloor) | Becomes a closure `FnMut(&[u16], &mut [u16]) -> bool` passed to the CLUT sampler. Keep exact branch order incl. strict `<` / `>` (equal-to-threshold cases fall into the "else" branch). |
| `_cmsCreateGamutCheckPipeline` | exported (internal) | 287-414 (~128) | Build Lab-terminated chain up to `nGamutPCSposition`, create hInput (16bit->LabDBL), hForward (Lab->gamut), hReverse (gamut->Lab), alloc 3->1 pipeline with 16-bit CLUT of `nGridpoints`^`nChannels`, sample with GamutSampler | complex | Threshold selection by `cmsIsMatrixShaper(hGamut)` (1.0 vs 5). Grid = `_cmsReasonableGridpointsByColorspace(space, cmsFLAGS_HIGHRESPRECALC)`. Error path: C does not check `CLUT == NULL` before insert (insert of NULL fails -> pipeline freed); in Rust propagate `Option`. Note C quirk: Gamut pipeline is declared 3 in / 1 out but the CLUT stage is nChannels in / 1 out; pipeline channel check is presumably relaxed at insert for first stage - verify `cmsPipelineInsertStage` / BlessLUT behaviour in cmslut.c, since the Rust Pipeline API may enforce input-width consistency. Signal error via `Err(Error::Range)` for bad position. Note C param arrays are non-const (`hProfiles[]`); Rust takes slices. |
| `cmsTACestimator` | struct | 418-424 | Cargo: nOutputChans, hRoundTrip, MaxTAC (f32), MaxInput[cmsMAXCHANNELS] (f32) | simple | Plain struct; MaxInput written but never read (debug only) - keep or drop; dropping is safe. |
| `EstimateTAC` | static | 429-458 (~30) | Sampler: transform Lab16 -> device float(%), sum inks in **f32**, track maximum | complex (f32 accumulation order) | Accumulate in f32 sequentially from 0.0 starting at channel 0. Strict `>` comparison. |
| `cmsDetectTAC` | exported (public API) | 462-510 (~49) | Setup Lab16->device perceptual transform (NOOPTIMIZE|NOCACHE), sweep Lab grid 6x74x74 using `cmsSliceSpace16`, return max TAC (%) | complex | Returns f64 of f32 MaxTAC (widening). Early-outs return 0. `nOutputChans >= cmsMAXCHANNELS(16)` -> 0. Uses `cmsFormatterForColorspaceOfProfile(hProfile,4,TRUE)` (4 bytes = float; TRUE = is-float), dwFormatter==0 -> 0. Failure of slice -> MaxTAC=0. |
| `cmsDesaturateLab` | exported (public API) | 515-596 (~80) | Clamp Lab to L in [0,100] and to an a/b box by radial projection in hue zones | complex (float compare, atan2-based `cmsLab2LCh`, div by slope) | Pure f64 math. Port to `fn desaturate_lab(lab: &mut CieLab, amax, amin, bmax, bmin) -> bool`. See 4 for NaN/edge notes. Contains `cmsSignalError(0, ...)` with null context in the unreachable "Invalid angle" branch (h NaN or >360 or <0) -> return false (possibly `Err`). |
| `cmsDetectRGBProfileGamma` | exported (public API) | 605-661 (~57) | RGB 8-bit-gray ramp (256 entries as u16 via FROM_8_TO_16) -> XYZ double via NOOPTIMIZE transform; take Y as f32, build 256-point tabulated float curve, `cmsEstimateGamma(curve, threshold)` | complex (f32 truncation of Y, tone-curve interpolation inside estimateGamma which evaluates 4096 points in f32) | Returns -1.0 on any failure. Depends on cmsEstimateGamma (cmsgamma.c) being ported bit-exactly: `log(y)/log(x)` in f64, x passed as f32 into `cmsEvalToneCurveFloat`. |

Total: 11 items (3 helper structs, 5 static/internal functions incl. samplers, 3 public APIs).
Public CMSEXPORT functions in this file: `cmsDetectTAC`, `cmsDesaturateLab`, `cmsDetectRGBProfileGamma` (3).
Internal `_cms*` exports: `_cmsChain2Lab`, `_cmsBuildKToneCurve`, `_cmsCreateGamutCheckPipeline`.
Static: `ComputeKToLstar`, `GamutSampler`, `EstimateTAC`.
(function_count reported = 9 functions: 3 CMSEXPORT + 3 `_cms` + 3 static.)

## 3. Data structures -> Rust

- `GAMUTCHAIN { hInput, hForward, hReverse, Threshold }` + `void* Cargo`: replace the void* cargo with a Rust closure capturing `&Transform` references (or a private struct implementing a `Sampler16` trait: `fn sample(&mut self, input: &[u16], out: &mut [u16]) -> bool`). The sampler trait/closure type should be the one defined by the cmslut port unit for `cmsStageSampleCLut16bit` / `cmsSliceSpace16`. Transforms are owned locally (drop at function end replaces the explicit delete calls; careful to drop in the same observable order is irrelevant).
- `cmsTACestimator`: private struct with `n_output_chans: usize`, `round_trip: Transform`, `max_tac: f32`, (`max_input: [f32;16]` optional). Used via closure over a `&mut` local.
- `cmsHTRANSFORM`/`cmsHPROFILE` handles: `Transform` / `Profile` owned types; `hProfiles[]` -> `&[&Profile]`; the transform creation API must accept `&[&Profile]` (not consumed). NULL returns -> `Option`/`Result`.
- `cmsContext ContextID` threads: Rust port has no per-context allocator/plugins; drop the parameter or keep a unit `Context` placeholder for plugin-trait registry (parallel/optimization plugin traits). Decide globally; this file only forwards it.
- Fixed arrays `[256]` (profiles/BPC/adaptation/intents): use `SmallVec`/`Vec` or arrays of 256 on stack; wasm stack is fine (256*(8+1+8+4) small).
- Out parameter style: `cmsDesaturateLab(cmsCIELab*)` -> `&mut CieLab`.
- Error signalling: `cmsSignalError` -> return `Result<_, Error>` or `Option` (C returns NULL/0/-1; public API fidelity: `cmsDetectTAC` -> `f64` 0.0, `cmsDetectRGBProfileGamma` -> -1.0 are legitimate return values, keep them as f64 sentinel in the Rust API or wrap as `Option<f64>`; differential harness should map None to the C sentinel).
- `cmsToneCurve*` -> owned `ToneCurve`; `cmsFreeToneCurve` -> Drop.

## 4. Numeric fidelity notes

1. K ramp generation (f64 computation then f32 cast):
```c
cmyk[3] = (cmsFloat32Number) ((i * 100.0) / (nPoints-1));
```
`i` is u32 converted to f64 before multiplying; `nPoints-1` is u32 arithmetic then converted to f64. Rust: `((i as f64 * 100.0) / ((n_points - 1) as f64)) as f32` (as-cast rounds to nearest-even, same as C). nPoints == 1 -> division by zero (0/0 = NaN for i=0); C has the same behavior; callers pass 4096 / MAX_NODES etc. Do not "fix" silently; add guard returning None only if differential tests show no diff on legal inputs.
2. L* inversion in f32:
```c
SampledPoints[i]= (cmsFloat32Number) (1.0 - Lab.L / 100.0);
```
Compute in f64 then cast to f32. Lab is TYPE_Lab_DBL output so L is an f64 exactly as the transform produces it (the transform's float pipeline: CMYK_FLT in -> float eval path; the output formatter for Lab_DBL writes L,a,b doubles with no rounding, but note for Lab the double formatter applies `/ 100`-style scaling? `Unroll/Pack` of Lab_DBL writes values as-is (L 0..100)). Depends on the cmsxform float path being bit-exact: this is NOT in this file but is the dominant source of divergence.
3. `cmsJoinToneCurve(in, out, nPoints)` (cmsgamma.c) samples at 16-bit-limited precision? It evaluates `cmsEvalToneCurveFloat` over `nPoints` and uses reverse lookups; result table is f32 tabulated. Port must match cmsgamma; here only call order matters: `in` = chain-without-last, `out` = last profile; join = `in` followed by reverse of `out`... keep arguments in the same order.
4. GamutSampler out-of-gamut encoding:
```c
Out[0] = (cmsUInt16Number) _cmsQuickFloor((dE1 - t->Threshold) + .5);
...
Out[0] = (cmsUInt16Number) _cmsQuickFloor((ErrorRatio - t->Threshold) + .5);
```
`_cmsQuickFloor` (lcms2_internal.h) default uses the "2^36*1.5" magic number:
```c
const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;
temp.val = val + _lcms_double2fixmagic;
return temp.halves[0] >> 16;   // little endian
```
Behavior: returns floor(val) for |val| < 2^15ish; for val outside the int range or NaN/inf the result is garbage derived from the bit pattern. Rust: implement `quick_floor(v: f64) -> i32` bit-exactly using `f64::to_bits`: `let bits = (v + MAGIC).to_bits(); ((bits as u32) as i32) >> 16` (low 32 bits as i32, arithmetic shift right 16). This reproduces the exact wrap behavior for large dE ErrorRatio values (dE1 up to ~ 400, dE1/dE2 with tiny dE2 can be huge: e.g. dE2 = 1e-12 -> ErrorRatio 1e14 -> the magic trick overflows and yields a 16-bit window of garbage, then `(u16)` truncation). To remain bit-for-bit, DO NOT replace with `floor() as u16` (saturating in Rust). The `as u16` cast of an i32: use `as u16` on i32 (truncating) - matches C. Floor-by-magic rounds with the current rounding mode (round-to-nearest) of the addition, so for values where `val + magic` loses fractional bits, result may differ from true floor by at most the add rounding: val+0.5 has 16 fractional bits kept (2^36 * 1.5 has ulp 2^-16), so floor is exact up to 2^-16 granularity: replicate via the same bit trick, not via floor. Differential-test with values near integers (n - 1e-6, n + 0.5 -...).
   Branch structure (strict comparisons; keep exactly):
   - dE1 < T && dE2 < T -> 0
   - dE1 < T && dE2 > T -> 0
   - dE1 > T && dE2 < T -> floor(dE1 - T + .5)
   - otherwise (incl. dE == T equalities, and both > T): `ErrorRatio = (dE2 == 0.0) ? dE1 : dE1/dE2; Out = ErrorRatio > T ? floor(ErrorRatio - T + .5) : 0`.
5. `cmsDeltaE` is `pow(Sqr(dL)+Sqr(da)+Sqr(db), 0.5)` using `pow`, NOT `sqrt` (cmspcs.c). pow(x,0.5) is correctly rounded in glibc/musl but may differ from sqrt in the last ulp on other libms; Rust `f64::powf` on wasm32 maps to libm's pow (the `libm` crate under no_std). To match the C build, port `cmsDeltaE` as `powf(.., 0.5)` through the same libm as the C reference (wasm C build would use musl/emscripten pow). Differences vs `sqrt` are rare; use differential tests and, if C reference is glibc/macOS, expect `pow(x,.5)==sqrt(x)` in practice (pow is accurate < 1 ulp but not always correctly rounded). Decide per global policy for libm.
6. cmsDetectTAC precision: `Sum` is `cmsFloat32Number` accumulated in order i=0..n-1 starting at 0 (float adds, no fma, no reassociation). Rust: `let mut sum: f32 = 0.0; for i in 0..n { sum += rt[i]; }` - Rust never auto-fuses or reassociates, fine. MaxTAC is f32; the return widens to f64 exactly. `MaxInput[i] = In[i]` is u16 -> f32 (unused).
   Round trip is Lab16 -> device **float** with TYPE from `cmsFormatterForColorspaceOfProfile(hProfile, 4, TRUE)` (float formatter for the profile colorspace: e.g. TYPE_CMYK_FLT; for float device formats the values are in percent 0..100 for CMYK; verify in cmspack.c). Sample grid `GridPoints = {6, 74, 74}` over Lab16 (L, a, b). Node coordinate computation is in `cmsSliceSpace16`/`_cmsQuantizeVal` (cmssamp.c): `u16 = _cmsQuantizeVal(i, nSamples)` = `(cmsUInt16Number) _cmsQuickSaturateWord(i * 65535.0 / (MaxSamples - 1))`. NOTE: cmsSliceSpace16 iterates first dimension slowest (nested odometer); order matters only for tie-breaking of MaxTAC (strict `>`), which affects MaxInput only, not the returned value.
7. cmsDetectRGBProfileGamma:
```c
rgb[i][0] = rgb[i][1] = rgb[i][2] = FROM_8_TO_16(i);   // (i<<8)|i  == i*257
Y_normalized[i] = (cmsFloat32Number) XYZ[i].Y;
Y_curve = cmsBuildTabulatedToneCurveFloat(ContextID, 256, Y_normalized);
gamma = cmsEstimateGamma(Y_curve, threshold);
```
   XYZ is TYPE_XYZ_DBL output (double, in real XYZ units where D50 Y = 1.0 -- the XYZ double formatter does not apply the 1+32767/32768 encoding scaling; verify in cmspack.c: `UnrollXYZ/PackXYZDouble` write `XYZ` directly). Flags: `cmsFLAGS_NOOPTIMIZE` only (so the cache is ON; the 256-pixel transform passes through the 1-pixel cache of 16-bit formats, which is bit-neutral). `cmsEstimateGamma` (cmsgamma.c, 1465-1503): loop i=1..MAX_NODES_IN_CURVE-2 (4094 iterations, MAX_NODES_IN_CURVE=4097), `x = (f64)i/4096`, `y = (f64) cmsEvalToneCurveFloat(t, (f32)x)`, filter `y>0 && y<1 && x>0.07`, accumulate `log(y)/log(x)` in f64, `Std = sqrt((n*sum2 - sum*sum)/(n*(n-1)))`, return -1.0 if n<=1 or Std>Precision, else sum/n. Uses libm `log`; Rust no_std needs `libm::log` - must equal the reference `log` bit-for-bit for the diff test to pass exactly; otherwise tolerate 1-2 ulp (document in tests). Float tone-curve evaluation with 256 entries uses linear interpolation in f32 (`LinLerp1D` for float curve? In cmsgamma `cmsEvalToneCurveFloat` on a table-based curve with no segments... for a curve built by `cmsBuildTabulatedToneCurveFloat` it creates 1 segment of type 0 + sampled points; evaluation goes to `cmsEvalToneCurve16` via `_cmsQuickSaturateWord(In * 65535.0)`, i.e. 16-bit quantised path, when `nSegments==0`?). Port must reproduce cmsgamma exactly; flag this to the cmsgamma unit: `cmsEvalToneCurveFloat` for curves with `nSegments > 0` and type 0 might use the 16-bit table (`Table16`) after converting float -> 16 bits. This file only needs correct composition.
8. cmsDesaturateLab: all f64. Exact semantics to retain:
   - `L < 0` -> L=a=b=0, return FALSE (note: not applied when L is NaN since comparisons false).
   - `L > 100` -> L = 100.
   - a/b outside box: if `a == 0.0` (exactly) -> `b = b<0 ? bmin : bmax; return TRUE`.
   - else `cmsLab2LCh(&LCh, Lab)` (atan2 in cmspcs.c: `h = atan2deg(b, a)`, 0..360, implemented as `a=atan2(b,a)*(180/pi)`; ensure `atan2deg` ported exactly incl. the `if (a==0 && b==0) h=0` and `while (h>=360) h-=360` normalization), `slope = Lab->b / Lab->a` (computed from the **unmodified**, but L-clamped, Lab; L isn't used), then the 4 hue zones with `>=`/`<` boundaries: [0,45) or [315,360] -> a=amax, b=amax*slope; [45,135) -> b=bmax, a=bmax/slope; [135,225) -> a=amin, b=amin*slope; [225,315) -> b=bmin, a=bmin/slope. Order of assignment matters (b computed from slope, not from updated a) - each branch only reads `slope` and a limit, fine. Possible div by zero only if slope==0 (b==0, a!=0 -> h=0 or 180; zone 0 or 135..225 so no division by slope; bmax/slope is only in zones where b != 0 given a box violation... h in [45,135) with b=0 impossible) OK.
   - NaN input: all comparisons false -> falls to... `a < amin` false etc. -> no clamp -> returns TRUE; keep as is (Rust f64 comparisons behave the same).
   - Final else ("Invalid angle", `cmsSignalError(0,...)`): reachable only if h is NaN / out of [0,360]. Return false.
9. `cmsCreateTransform` for Lab V4 -> device with `cmsFLAGS_NOCACHE` and double Lab: hForward/hReverse/hInput are non-optimized? They use default optimization (no NOOPTIMIZE) so the *optimizer's* 16-bit CLUT resampling (prelinearization, `OptimizeByResampling`, etc.) is part of the result; differential equality here requires the cmsopt port to be bit-exact. Also `cmsFLAGS_HIGHRESPRECALC` is only used for the *grid size* computed locally, not passed to the transforms.
10. Grid size: `_cmsReasonableGridpointsByColorspace(ColorSpace, cmsFLAGS_HIGHRESPRECALC)` for ColorSpace of hGamut (cmsopt.c): 3 channels -> 49 (hi-res: `if (dwFlags & HIGHRES) { if nChannels > 4 return 7; if ==4 return 23; return 49 }`), 4 -> 23, >4 -> 7. Verify in cmsopt unit; this unit only calls it. Note `nChannels` comes from `cmsChannelsOfColorSpace` (returns -1 as signed for unknown: `cmsInt32Number nChannels`; passing -1 to `cmsStageAllocCLut16bit` fails -> NULL -> insert fails -> NULL gamut). Keep signed and check `<= 0`.
11. The `Proof` arrays are `cmsUInt16Number[cmsMAXCHANNELS]` buffers used as raw output of `cmsDoTransform` in the device format (`dwFormat = CHANNELS_SH(nChannels)|BYTES_SH(2)`: 16-bit, nChannels, no extra, no swap/flavor). Equivalent Rust: `[u16; 16]` slice sized to nChannels. LabIn1/LabOut1 are `cmsCIELab` (3 x f64 = 24 bytes) used as TYPE_Lab_DBL buffers -> in Rust pass `[f64;3]` or a `#[repr(C)] CieLab` through a typed transform API (no bytemuck-style transmute needed if the transform API is typed; but the C `cmsDoTransform` is format-driven over `void*`: the Rust transform API must provide typed entry points `do_transform_u16_to_lab_f64` etc. or a generic over `Pixel` trait).
12. `memmove(&LabIn2, &LabOut1, sizeof)` -> plain struct copy (Copy).
13. `FROM_8_TO_16(i)` -> `((i << 8) | i) as u16` for i in 0..255.

## 5. wasm32 / no_std concerns

- No file I/O, threads, or time. All memory via `Vec`/`alloc` (calloc of `SampledPoints` -> `vec![0f32; n]`).
- libm: uses `pow` (cmsDeltaE), `log`/`sqrt` (in cmsEstimateGamma, called from here), `atan2` (in Lab2LCh), `floor` (via QuickFloor magic, no libm needed). In `no_std` use the `libm` crate (or `core` intrinsics where available: `f64::sqrt`/`abs` are in core with std; in no_std `f64::sqrt` is NOT available until recent core stabilizations - use `libm`). wasm32 has native `f64.sqrt` instruction so sqrt is exact either way; `pow`, `log`, `atan2` come from software libm and may differ from the glibc/macOS-compiled C reference in the last ulp. To get bit-for-bit differential testing, compile the C reference for wasm32 as well against the same libm (musl) or tolerate <=1 ulp for these.
- `_cmsQuickFloor` magic-number trick relies on IEEE-754 double + round-to-nearest and a union type pun: use `f64::to_bits()`; fully portable on wasm32 (always little-endian; ignore the CMS_USE_BIG_ENDIAN branch).
- Stack arrays `[256]` ok, but ensure no large stack use in recursion; none here.
- Performance: GamutSampler runs for grid^3 nodes (49^3 = 117,649 nodes, each with 5 transforms of 1 pixel) = ~600k single-pixel transforms; `cmsDetectTAC` runs 6*74*74=32,856 single-pixel transforms. In wasm single thread this is slow-ish; keep transform per-pixel call overhead small (avoid allocation per call). Possible optional rayon parallelism in lcms-std for the CLUT sampling (the sampler closure is `Fn + Sync` if transforms are Sync; C is single-threaded here and output is order-independent, so parallelizing is safe numerically). In lcms-core keep sequential.
- No SIMD or platform ifdefs in this file. `CMSREGISTER` qualifier ignored.
- Global state: none in this file (no statics, no plugin chunk).

## 6. Proposed port units

Single file, ~660 C lines: split in two units to separate easy-from-hard and so the pure-math function can be done independently.

| unit | functions | complexity | est C LOC | depends on |
|---|---|---|---|---|
| `cmsgmt_math_detect` | `cmsDesaturateLab`, `cmsDetectRGBProfileGamma`, `cmsDetectTAC` + `EstimateTAC` + `cmsTACestimator` | complex (f32 accumulation, libm usage, composition of float transforms + gamma estimation) | ~230 | cmspcs (Lab2LCh, cmsDeltaE not needed here), cmsxform (create/do transform), cmssamp (`cmsSliceSpace16`), cmsgamma (`cmsBuildTabulatedToneCurveFloat`, `cmsEstimateGamma`), cmsvirt (Lab4/XYZ profiles), cmspack (`cmsFormatterForColorspaceOfProfile`) |
| `cmsgmt_chain_gamut` | `_cmsChain2Lab`, `ComputeKToLstar`, `_cmsBuildKToneCurve`, `GAMUTCHAIN`, `GamutSampler`, `_cmsCreateGamutCheckPipeline` | complex (QuickFloor bit trick, transform chains, CLUT sampling, error ratio branching) | ~430 | cmsvirt (`cmsCreateLab4ProfileTHR`), cmsxform (`cmsCreateExtendedTransform`, `cmsCreateTransformTHR`, `cmsDoTransform`), cmslut (`cmsPipelineAlloc`, `cmsStageAllocCLut16bit`, `cmsStageSampleCLut16bit`, `cmsPipelineInsertStage`), cmsgamma (`cmsBuildTabulatedToneCurveFloat`, `cmsJoinToneCurve`, `cmsIsToneCurveMonotonic`), cmspcs (`cmsDeltaE`), cmsopt (`_cmsReasonableGridpointsByColorspace`), internal (`_cmsQuickFloor`, `cmsIsMatrixShaper` from cmsio1.c) |

Both units are rated complex; if a finer split is desired, `_cmsChain2Lab` + `cmsDesaturateLab` could be isolated as trivially mechanical (simple) but they are small (~55 and ~80 lines) and cheaper to leave with their neighbours. Unit order: `cmsgmt_chain_gamut` has no dependency on `cmsgmt_math_detect`; they can be ported in parallel. `_cmsChain2Lab` is consumed by cmssamp.c (black point detection) and cmscnvrt.c.

Shared helper to create first (belongs to a core util module): `quick_floor(f64) -> i32` bit-exact port of `_cmsQuickFloor` (and `quick_floor_word`, `quick_saturate_word`).

## 7. Suggested differential tests

Build the C library as a test oracle (static lib, or wasm32 build via wasi-libc/musl for libm parity) and compare with the Rust port using the same profiles.

1. `cmsDesaturateLab`: property test with ~10^7 random Lab inputs (L in [-20,130], a,b in [-300,300]), plus box limits (amax,amin,bmax,bmin) random incl. asymmetric and degenerate (amax==amin, 0), plus special values: a == 0.0, b == 0.0, a = -0.0, NaN, +-inf, hue exactly 45/135/225/315/360. Compare return value and all three outputs bit-for-bit (`f64::to_bits`).
2. `cmsDetectRGBProfileGamma`: run over sRGB built-in, AdobeRGB, ProPhoto, gamma 1.0/1.8/2.2/2.4 built-in RGB profiles (`cmsCreateRGBProfile` with parametric curves), a LUT-based RGB profile, Gray profile (expect -1), Lab/XYZ (expect -1), CMYK (expect -1), profiles with class Link/Abstract (expect -1), non-invertible/no-forward profile (-1). Thresholds 0.01, 0.1, 1.0. Compare bit-for-bit (expect exact match if libm identical; otherwise <=2 ulp). Also compare the intermediate `Y_normalized[256]` array via a test hook.
3. `cmsDetectTAC`: CMYK output profiles (SWOP / FOGRA test profiles shipped in the repo testbed: `test5.icc` etc. if present, `testbed/*.icc`), RGB output profile, Gray output, display-class profile (expect 0), unsupported colorspace (e.g. Lab output class -> check). Compare f64 bit-for-bit. Also hook: assert max-input vector parity.
4. `_cmsCreateGamutCheckPipeline`: for several (profile chain, gamut profile) pairs (sRGB->SWOP gamut, sRGB -> sRGB matrix-shaper gamut with threshold 1.0, CMYK gamut, LUT-based gamut with threshold 5), nGamutPCSposition in {1,2,3}, BPC on/off, intents perceptual/relcol/saturation. Evaluate the resulting pipeline at a dense Lab16 grid and also dump the raw CLUT table (u16) and compare bit-for-bit. Error-case tests: position 0, 256, nChannels invalid. This test also checks `GamutSampler` since the CLUT contains its output.
5. `GamutSampler` unit test via a hook: feed random u16 inputs with a mock hForward/hReverse? Simpler: test `quick_floor` standalone: values `{-1e5..1e5}` random f64, values near integer boundaries (`k +- 2^-17`), huge values 1e9, 1e15, 1e300, NaN, inf, -0.0; compare Rust `quick_floor(v)` vs C `_cmsQuickFloor` (exposed via a small C shim) and `(u16)` truncations.
6. `_cmsBuildKToneCurve`: CMYK->CMYK profile pairs (SWOP -> FOGRA, same profile twice, with BPC on/off, nPoints 256/4096) intents (all four, incl. black-preserving ones via `cmsCreateTransform` CMYK->CMYK with INTENT_PRESERVE_K_ONLY_PERCEPTUAL etc.). Compare the output tone curve's float table (`cmsGetToneCurveEstimatedTable`) bit-for-bit. Negative tests: first/last not CMYK, last not output class, non-monotonic result.
7. `_cmsChain2Lab`: 1..3 profile chains, BPC arrays, adaptation states varied (0, 0.5, 1.0), nProfiles == 254/255 (limit check), formats e.g. TYPE_RGB_FLT / TYPE_Lab_DBL. Compare transformed outputs for a sampled grid in all combinations of input/output float and 16-bit formats.
8. End-to-end: CMYK->CMYK transforms with preserve-K intents and softproofing with gamut-check flag (`cmsFLAGS_GAMUTCHECK|cmsFLAGS_SOFTPROOFING`), over a random image of 100k pixels in 16 bits; the result buffers must match bit-for-bit (exercises the gamut pipeline, K tone curve, and TAC-dependent paths).
9. Robustness: ensure functions don't panic on `nProfiles == 0`, `nPoints == 0/1`, NULL/invalid profiles (return sentinels like C), and that all allocation-less error paths release transforms (leak check in tests via counters of live transforms).
