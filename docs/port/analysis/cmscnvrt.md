# Port analysis: cmscnvrt (src/cmscnvrt.c, 1247 lines)

## 1. Overview and role in the pipeline

cmscnvrt.c is the **profile linker**. `_cmsLinkProfiles()` takes N profiles + per-profile intent / BPC / adaptation state and builds ONE `cmsPipeline` that maps the first profile's device space to the last profile's output space. It is called from `cmsCreateExtendedTransformTHR` (cmsxform.c) and by cmsgmt.c/cmssamp.c helpers. After it, the optimizer (cmsopt.c) runs on the result.

Contents:
- Intent registry: built-in static table of 10 intents plus a per-context linked list of plugin intents (`cmsPluginRenderingIntent`). First profile's intent picks the handler.
- `DefaultICCintents`: ICC intents (perceptual, rel. col., saturation, abs. col.). Walks the profiles, reads the right LUT for each (input/output/devicelink), inserts PCS conversion stages (XYZ<->Lab, BPC / absolute-colorimetric matrix+offset) between them, concatenates all into one pipeline, optional negative clip.
- Black-point compensation (diagonal scale+offset in XYZ), absolute intent with incomplete-adaptation (CHAD2Temp / Temp2CHAD).
- Two non-ICC black-preserving handlers (K-only, K-plane) for CMYK->CMYK, which sample a 16-bit CLUT using callbacks. K-plane uses nested transforms, float pipeline eval, reverse interpolation (cmsPipelineEvalReverseFloat), TAC limiting, deltaE.
- `cmsGetSupportedIntents[THR]`, `_cmsRegisterRenderingIntentPlugin`, context-chunk alloc/dup.

External dependencies (not in this file): cmsio1.c (`_cmsReadInputLUT/_cmsReadOutputLUT/_cmsReadDevicelinkLUT`), cmsgmt.c (`cmsDetectBlackPoint`, `cmsDetectDestinationBlackPoint`, `cmsDetectTAC`, `_cmsBuildKToneCurve`), cmsmtrx.c (MAT3/VEC3 ops), cmswtpnt.c (`cmsWhitePointFromTemp`, `cmsTempFromWhitePoint`, `_cmsAdaptationMatrix`, `cmsD50_XYZ`), cmslut.c (pipeline/stage alloc, `cmsStageSampleCLut16bit`, `cmsPipelineEvalReverseFloat`, `_cmsStageAllocLab2XYZ/XYZ2Lab`, `_cmsStageClipNegatives`), cmsxform.c (`cmsCreateTransformTHR`, `cmsDoTransform`), cmspcs.c (`cmsDeltaE`, `_cmsQuickSaturateWord` in lcms2_internal.h), cmsopt.c (`_cmsReasonableGridpointsByColorspace`), cmsgamma.c (`cmsEvalToneCurve16/Float`), cmsvirt.c (`cmsCreateLab4ProfileTHR`).

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| DefaultIntents[] (static table) | static data | 82-94 | 10 built-in intents, linked via Next | simple | Rust: `const` array of `{intent: u32, desc: &'static str, kind: IntentHandlerKind}`; no linking needed. |
| `_cmsIntentsPluginChunk` | exported global | 98 | default head of plugin list | simple | Becomes a field of `Context` (`Vec<IntentEntry>`). |
| DupPluginIntentsList | static | 101-132 | deep-copy plugin list order-preserving into new ctx | simple | `Vec::clone()` (Arc<dyn IntentHandler> clones). Note: C copies in order; Vec preserves order. |
| `_cmsAllocIntentsPluginChunk` | exported (internal) | 134-146 | alloc/dup chunk | simple | Folded into Context::new / Context::clone. |
| SearchIntent | static | 150-163 | lookup: plugin list first, then defaults | simple | Plugin list is searched head-first and registration **prepends**, so latest registration wins. With Vec: iterate in reverse (or `insert(0,..)`). Then defaults. |
| ComputeBlackPointCompensation | static | 168-200 | diag scale + offset from black points | complex | f64 ops order matters (see sec. 4). |
| CHAD2Temp | static | 204-233 | CHAD -> blackbody temp | complex | Quirky error return (`return FALSE` = 0.0 on inverse failure, -1.0 on temp failure). Depends on `cmsTempFromWhitePoint` (cmswtpnt). |
| Temp2CHAD | static | 236-245 | temp -> CHAD to D50 | simple | 3 calls into cmswtpnt; keep order. |
| ComputeAbsoluteIntent | static | 249-325 | combined abs. col. scaling matrix, 3 adaptation modes | complex | Contains dead/overwritten assignment (see sec. 4); must replicate output exactly. |
| IsEmptyLayer | static | 329-348 | is m/off near identity (sum abs diff < 0.002) | complex (numeric threshold) / small | Uses pointer cast of MAT3 to double[9]; in Rust use `[[f64;3];3]` flatten in row-major. Accumulation order matters (9 matrix then 3 offset). |
| ComputeConversion | static | 353-416 | compute (m, off) for a link i-1 -> i; abs intent or BPC; divide off by MAX_ENCODEABLE_XYZ | complex | See sec. 4. Reads profile tags; calls black point detection with flags=0. |
| AddConversion | static | 421-487 | insert matrix and/or XYZ<->Lab stages by PCS pair | complex (branchy, but mechanical) | Rust enum match on (in,out). `default:` arm covers non-PCS: require equal. Only Lab/XYZ combos handled; InPCS Lab & Out neither -> error. |
| ColorSpaceIsCompatible | static | 492-506 | compat: equal, CMYK<->MCH4, XYZ<->Lab | simple | Pure fn on signature enum. |
| DefaultICCintents | static | 511-654 | main ICC chain builder | complex | State machine over `CurrentColorSpace`; error cleanup via goto -> `?`/Result and drop. |
| `_cmsDefaultICCintents` | exported | 658-667 | public wrapper | simple | Expose same fn publicly (needed for plugin-based wrapping). |
| TranslateNonICCIntents | static | 672-690 | map K-only/K-plane intents to ICC ones | simple | match. |
| GrayOnlyParams | struct | 694-698 | sampler cargo | simple | Closure capturing refs. |
| BlackPreservingGrayOnlySampler | static | 703-719 | CLUT sampler: pure-K keeps K via tone curve, else eval cmyk2cmyk 16-bit | complex | Calls `Eval16Fn(In,Out,Data)` of the sub-pipeline - needs 16-bit pipeline eval (cmsPipelineEval16). |
| is_cmyk_devicelink | static | 724-728 | class==Link && space==CMYK | simple | |
| BlackPreservingKOnlyIntents | static | 732-856 | K-only preserving linker | complex | Trim trailing CMYK devicelinks, nested DefaultICCintents, K tone curve (4096), CLUT sample, append trailing devicelinks. |
| PreserveKPlaneParams | struct | 860-873 | sampler cargo incl. 2 transforms, reverse LUT | complex | Owns `Transform`s and `Pipeline`s; MaxError is mutated by sampler (debug only). |
| BlackPreservingSampler | static | 878-959 | K-plane sampler: float math, nested transforms, reverse interp, TAC | complex | Core numerical logic (sec. 4). Float32/f64 mix. |
| BlackPreservingKPlaneIntents | static | 965-1114 | K-plane linker | complex | Creates Lab4 profile and two transforms (needs lcms-core transform + virtual profile). Note `cmsStageSampleCLut16bit` return value is IGNORED here (unlike K-only). Result NULL-ness on error paths. |
| `_cmsLinkProfiles` | exported (internal) | 1123-1171 | validate, apply BPC rules, dispatch | simple/complex-lite | BPC mutates caller's `BPC[]` in place. Max 255 profiles. |
| cmsGetSupportedIntentsTHR | exported | 1178-1211 | enumerate intents (defaults then plugins) | simple | Returns total count even beyond nMax. In Rust: return `Vec<(u32, &str)>`; keep count semantics for wasm if needed. Order: defaults first, then plugin list head-first (most recently registered first). |
| cmsGetSupportedIntents | exported | 1213-1216 | NULL-context wrapper | simple | |
| `_cmsRegisterRenderingIntentPlugin` | exported (internal) | 1219-1246 | register / reset plugin intents | simple | Data==NULL resets list. Description truncated to 255 bytes. Prepends. |

## 3. Data structures and Rust mapping

- `cmsIntentsList { Intent, Description[256], Link fn ptr, Next }`
  -> `struct IntentEntry { intent: u32, description: String /*<=255 bytes*/, handler: IntentHandler }` held in `Vec<IntentEntry>` in the context's `IntentsPlugin` state. Linked list replaced by Vec; preserve "prepend" semantics (iterate newest-first).
- `cmsIntentFn` function pointer -> `trait IntentLink { fn link(&self, ctx: &Context, intents: &[u32], profiles: &[&Profile], bpc: &mut [bool], adaptation: &[f64], flags: u32) -> Result<Pipeline, Error>; }` with `Arc<dyn IntentLink + Send + Sync>` (Send+Sync only if lcms-std rayon needs it). Built-ins: enum `BuiltinIntent { Icc, KOnly, KPlane }` implementing the same trait, so the static table needs no allocation.
- C's parallel arrays `Intents[]`, `hProfiles[]`, `BPC[]`, `AdaptationStates[]` -> pass slices (assert equal length == nProfiles). BPC is mutated by `_cmsLinkProfiles`, so take `&mut [bool]` (or copy locally and pass the adjusted copy; the C side effect on the caller's array is observable only by the caller; xform code does not rely on it after the link).
- `cmsHPROFILE` -> `&Profile` (or `&mut Profile` if tag reads lazily cache; `_cmsReadInputLUT` etc. may need interior mutability / `&mut`). Decide in cmsio unit; suggest `RefCell`/lazy-tag cache inside Profile with `&Profile` API, since many profiles are walked and some may alias (same profile can appear twice in a chain).
- `cmsMAT3`/`cmsVEC3`: `struct Mat3 { v: [Vec3;3] }`, `struct Vec3 { n: [f64;3] }`. C casts `(cmsFloat64Number*)m` to treat as flat double[9] / double[3] — in Rust use explicit `flat()` returning `[f64;9]` (row-major), no transmute needed.
- `GrayOnlyParams` / `PreserveKPlaneParams` void* cargo -> closures passed to `stage_sample_clut_16bit(&mut CLUT, |inp: &[u16], out: &mut [u16]| -> bool)`. K-plane closure needs `&mut bp.max_error` (FnMut) and exclusive access to the nested transforms (`do_transform(&self,..)` ideally; if Transform needs scratch, use FnMut).
- `cmsHTRANSFORM` members -> `Transform` owned values (Drop frees). `cmsPipeline*` -> owned `Pipeline`; `cmsToneCurve*` -> owned `ToneCurve`.
- `goto Error/Cleanup` -> early `?` returns; Drop handles frees. Keep distinct semantics: K-plane returns `Result = NULL` on failure of nested pieces, but if sampler ignored return it still returns Result.
- `cmsSignalError` -> `Err(Error::{ColorspaceCheck, Range, UnknownExtension})`. Note many failure paths in C return NULL silently (no signal); map to a generic `Error::LinkFailed` but keep the three signalled ones distinct.
- Intent consts `INTENT_*` (0..3, and 10..12 K-only, 13..15 K-plane in lcms2.h: INTENT_PRESERVE_K_ONLY_PERCEPTUAL 10, ..., K_PLANE 13..15): keep as `u32` (plugins may register arbitrary values; not a closed enum).
- `ICCIntents[256]` stack array -> `SmallVec`/`Vec<u32>` (limit 255 checked before use).

## 4. Numeric fidelity notes (bit-exact)

All of the math is IEEE f64 (and a few f32 steps). Rust must avoid FMA contraction (Rust does not fuse by default; do NOT use `mul_add`), and keep exact operation order. wasm32 has no x87 so f64 is strict.

### 4.1 Black point compensation
```c
tx = BlackPointIn->X - cmsD50_XYZ()->X; ...
ax = (BlackPointOut->X - cmsD50_XYZ()->X) / tx;
bx = - cmsD50_XYZ()-> X * (BlackPointOut->X - BlackPointIn->X) / tx;
```
Evaluation order of `bx`: `((-D50.X) * (Out.X - In.X)) / tx` (unary minus binds first, then left-to-right `*`, `/`). Keep exactly. Matrix diag(ax,ay,az), offset (bx,by,bz). No guard for tx == 0 (gives inf/NaN; Rust f64 does the same, no panic).

BPC trigger uses **exact** float `!=` comparison on X,Y,Z of the two black points.

### 4.2 Offset normalization
```c
for (k=0; k < 3; k++) off->n[k] /= MAX_ENCODEABLE_XYZ;   // 1.0 + 32767.0/32768.0
```
`MAX_ENCODEABLE_XYZ` = `(1.0 + 32767.0/32768.0)` (see lcms2_internal.h). Division (not multiply by reciprocal). Done for abs-intent and non-BPC identity too (0/c = 0).

### 4.3 IsEmptyLayer threshold
```c
diff += fabs(m[i] - Ident[i]) (i=0..8, row-major) ; diff += fabs(off[i]) (i=0..2); return diff < 0.002;
```
Sequential accumulation in f64 starting from 0. `m==NULL && off==NULL` -> TRUE (never occurs from callers in this file since they pass non-null pointers). Because the offset is already divided by MAX_ENCODEABLE_XYZ when tested, the threshold applies to the scaled offset.

### 4.4 Absolute intent (ComputeAbsoluteIntent)
- `AdaptationState == 1.0` exact compare -> diag(WPin/WPout).
- `AdaptationState == 0.0`:
```c
m1 = *CHADOut;  _cmsMAT3per(&m2, &m1, &Scale);
_cmsMAT3per(m, &m2, ChromaticAdaptationMatrixOut);   // result is OVERWRITTEN below (dead store)
m3 = *CHADIn;  if (!_cmsMAT3inverse(&m3, &m4)) return FALSE;
_cmsMAT3per(m, &m2, &m4);                            // final: m = (CHADout * Scale) * inv(CHADin)
```
Port must produce `m = (CHAD_out * Scale) * inverse(CHAD_in)`; the first per into `m` is dead (can be dropped, but the *inverse failure* path of CHADin is the only thing that returns FALSE). Matrix multiply argument order `_cmsMAT3per(r, a, b)` = r = a*b; reproduce the exact summation order in cmsmtrx.c (`ROWCOL(i,j) = a[i][0]*b[0][j] + a[i][1]*b[1][j] + a[i][2]*b[2][j]`, left-to-right).
- Partial adaptation:
```c
m1 = *CHADIn; inverse -> m2;  m3 = m2 * Scale;
TempSrc = CHAD2Temp(CHADIn); TempDest = CHAD2Temp(CHADOut);
if (TempSrc < 0.0 || TempDest < 0.0) return FALSE;
if (_cmsMAT3isIdentity(&Scale) && fabs(TempSrc - TempDest) < 0.01) { identity; return TRUE; }
Temp = (1.0 - AdaptationState) * TempDest + AdaptationState * TempSrc;
Temp2CHAD(&MixedCHAD, Temp);  m = m3 * MixedCHAD;
```
`_cmsMAT3isIdentity` uses a tolerance (`CloseEnough`, 1/65535) in cmsmtrx.c - the Rust port of that helper must match (not in this unit). Note `_cmsMAT3inverse` failure inside CHAD2Temp returns `FALSE`==0 (not negative!) so temperature 0 is treated as valid and flows on; port must preserve (`return 0.0`).
- `CHAD2Temp`: `s = D50; d = inv(Chad) * s` (`_cmsMAT3eval`: matrix * vector); `cmsXYZ2xyY`; `cmsTempFromWhitePoint` (iterative, in cmswtpnt: Robertson isotemperature). Bit-exactness of this depends on that unit.
- `AdaptationState` for abs intent comes in as f64 from the caller; the exact `== 1.0` / `== 0.0` compares are on the raw value.

### 4.5 BPC rules in _cmsLinkProfiles
```c
if (Intent == ABS_COL) BPC[i] = FALSE;
if (Intent == PERCEPTUAL || Intent == SATURATION) if (cmsGetEncodedICCversion(h) >= 0x4000000) BPC[i] = TRUE;
```
Only literal intents 0 and 2 (and abs=3) are tested here; K-only/K-plane intents (10..15) are NOT affected (BPC passed as is), though TranslateNonICCIntents later maps them to ICC intents without re-applying these rules. Preserve.

### 4.6 K-only sampler (16-bit)
```c
if (In[0]==0 && In[1]==0 && In[2]==0) { Out[0]=Out[1]=Out[2]=0; Out[3]=cmsEvalToneCurve16(KTone, In[3]); return TRUE; }
cmyk2cmyk->Eval16Fn(In, Out, cmyk2cmyk->Data);
```
`cmsEvalToneCurve16` interpolates the 4096-entry 16-bit table (tone curve unit). The Eval16Fn of the pipeline is the *unoptimized* 16-bit evaluation (`_LUTeval16`: 16->float stage-by-stage with `From16ToFloat` = `/65535.0f` and `FromFloatTo16` = `_cmsQuickSaturateWord(x*65535.0)`). Since the sub-pipeline is built by DefaultICCintents and never optimized, Rust must call the same `Pipeline::eval_16` generic path.

### 4.7 K-plane sampler (float32 / f64 mix)
```c
Inf[i] = (cmsFloat32Number)(In[i] / 65535.0);            // f64 divide, then narrow to f32
LabK[3] = cmsEvalToneCurveFloat(KTone, Inf[3]);          // f32
// pure K:
Out[3] = _cmsQuickSaturateWord(LabK[3] * 65535.0);       // f32 * f64 constant -> f64 multiply (LabK[3] promoted to double)
cmsPipelineEvalFloat(Inf, Outf, cmyk2cmyk);
Out[i] = _cmsQuickSaturateWord(Outf[i] * 65535.0);       // f32->f64 promote
if (fabsf(Outf[3] - LabK[3]) < (3.0 / 65535.0)) return TRUE;   // fabsf on f32 difference, compare against f64 constant (promoted)
cmsDoTransform(hProofOutput, Out, &ColorimetricLab, 1);  // 16-bit CMYK -> Lab DBL
cmsDoTransform(cmyk2Lab, Outf, LabK, 1);                 // float CMYK -> float Lab(0..1 range, 3 chans written into LabK[0..2]; LabK[3] preserved)
if (!cmsPipelineEvalReverseFloat(LabK, Outf, Outf, LabK2cmyk)) return TRUE;  // in-place Hint==Result aliasing!
Outf[3] = LabK[3];
SumCMY  = (cmsFloat64Number)Outf[0] + Outf[1] + Outf[2];   // f64 accumulate of promoted f32
SumCMYK = SumCMY + Outf[3];
if (SumCMYK > MaxTAC) { Ratio = 1 - ((SumCMYK - MaxTAC)/SumCMY); if (Ratio<0) Ratio=0; } else Ratio = 1.0;
Out[0] = _cmsQuickSaturateWord(Outf[0] * Ratio * 65535.0);  // ((f32->f64 * Ratio) * 65535.0) left to right
Out[3] = _cmsQuickSaturateWord(Outf[3] * 65535.0);
Error = cmsDeltaE(&ColorimetricLab, &BlackPreservingLab);  // CIE76-ish? (cmsDeltaE = CIE76 sqrt of squares), in cmspcs.c
```
Critical points:
 - K-only check on K=pure-black uses LabK[3] computed BEFORE the check, even though result unused otherwise (no side effects; may skip).
 - Aliased `Outf` as both Hint and Result in `cmsPipelineEvalReverseFloat` — in Rust, copy hint to a temp array first; the C function reads Target/Hint fully before writing result? Verify in cmslut.c (it copies `Hint` into x[] at start; so a copy is semantically identical).
 - `cmsDoTransform(cmyk2Lab, Outf, LabK, 1)` writes only 3 floats into LabK; LabK[3] still holds the tone curve K. Must retain that.
 - `Error`/`MaxError` is debug only, but cmsDoTransform for the measurement should still be performed only if cheap; since it does not affect output (bp->MaxError is never read), the port MAY drop the final `BlackPreservingLab` transform and MaxError (flag as optional). The *first* `cmsDoTransform(hProofOutput...)` ColorimetricLab is also only used for Error -> also droppable. Recommend dropping both and the hProofOutput transform, but keeping hProofOutput creation failure behavior (`goto Cleanup` -> Result NULL if the transform cannot be created) in mind: creation could fail for profiles lacking tags, but the same profile already succeeded with `_cmsReadInputLUT`; minor divergence — decide and document. For strict parity, keep it.
 - `_cmsQuickSaturateWord(d)`: `d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d);` where `_cmsQuickFloorWord(d) = _cmsQuickFloor(d - 32767.0) + 32767`; `_cmsQuickFloor(val)` = `(int)floor(val + 58068188...)`... with `#ifdef CMS_DONT_USE_FAST_FLOOR` else uses the double-magic-number `_lcms_double_magic` trick (`6755399441055744.0` bit-manipulation, little-endian). The Rust port must implement `quick_saturate_word` as a pure function with identical result: `floor(d + 0.5)` after the `d<=0`/`>=65535` guards (the magic-number trick equals floor for the range). NaN: `d <= 0` false, `d >= 65535` false -> falls into floor trick with NaN -> implementation-defined garbage in C. Rust: define NaN -> 0 and add a differential test (expect divergence in NaN only).
 - `3.0 / 65535.0` constant folded as f64 and compared against the f32 `fabsf` promoted to f64 (do not compare in f32).
 - TAC: `cmsDetectTAC(hLastProfile) / 100.0` as f64; `MaxTAC <= 0` => failure (returns NULL via Cleanup, Result still NULL).

### 4.8 Grid points
`nGridPoints = _cmsReasonableGridpointsByColorspace(cmsSigCmykData, dwFlags)` - determines CLUT size: default CMYK 17 (23 w/ HIGHRES, 6 w/ LOWRES, or `dwFlags>>16` override). Result drives the CLUT contents, so must match cmsopt.c.

### 4.9 Other
- CLUT sampling is 16-bit with `cmsStageSampleCLut16bit` iterating in the C order (first input channel slowest). Callback is invoked per grid node. Result CLUT entries are exactly the sampler's `Out[]` 16-bit values (no clipping flags -> flags=0).
- Stage insertion order and the `cmsAT_BEGIN/cmsAT_END` semantics must be preserved because later optimization and bit-exactness rely on pipeline stage structure.
- `_cmsStageClipNegatives(ctx, cmsChannelsOfColorSpace(ColorSpaceOut))` only for Gray/RGB/CMYK output.
- Final sanity check: `cmsChannelsOfColorSpace(ColorSpaceOut) != cmsPipelineOutputChannels(Result)` -> failure. Result pipeline starts with 0/0 channel "undefined" and takes channels from the first concatenated stage; port of `Pipeline` must support "undefined (0)" in/out channel counts on empty pipelines and `cmsPipelineCat`-style rules.

## 5. wasm32 / no_std concerns

- All code is memory-only; no file I/O, threads, time, or libc beyond math. `fabs`, `fabsf`, `floor` -> `libm` crate or `f64::abs` (abs is in core; `floor` is NOT in core for no_std -> use `libm::floor`). `sqrt` via `libm`/`f64::sqrt` (core::f64::sqrt not available in no_std on older toolchains; use `libm::sqrt`; these appear in deps like cmsDeltaE and temperature code).
- `fabsf` on f32: `f32::abs` is in core.
- Need `alloc` for `Vec`, `String`, `Arc`, `Box<dyn Trait>`.
- `strncpy` of plugin description -> truncate `String` to 255 bytes at a UTF-8-safe boundary (C copies bytes; descriptions are ASCII in practice; restrict API to `&str`).
- `_cmsQuickFloor` magic-number trick depends on endianness in C (`#ifdef CMS_USE_BIG_ENDIAN`); wasm32 is little-endian; the Rust version should simply use floor semantic, no bit tricks.
- Recursion/stack: ICCIntents[256] and sampler closures are small; `cmsStageSampleCLut16bit` calls closure 17^4 = 83521 times by default -> ensure no heap alloc in the closure hot path (preallocate arrays on stack). On wasm the K-plane sampler calls two nested `Transform`s per node (expensive, up to ~170k transforms of 1 pixel): `do_transform` with n=1 must avoid per-call allocation.
- Threading: the K-plane sampler is sequential with mutable MaxError; if lcms-std later parallelizes CLUT sampling (rayon), the closure must be `Fn + Sync` -> either drop MaxError (debug-only) or use an atomic/`Cell`. Recommend dropping MaxError in core.
- Plugin handler objects: `Arc<dyn IntentLink>`; in `no_std` with `alloc` `Arc` is available (needs `alloc::sync::Arc`, wasm32-unknown-unknown without atomics falls back fine).
- Error reporting: replaces `cmsSignalError`; no global error handler.
- No `unsafe` required; the C pointer casts (`(cmsFloat64Number*)m`) are replaced by safe flatten.

## 6. Proposed port units

### Unit A: `intents_registry` (simple)
Functions: DefaultIntents table, `IntentEntry`/`IntentLink` trait, SearchIntent, `_cmsRegisterRenderingIntentPlugin`, DupPluginIntentsList / `_cmsAllocIntentsPluginChunk` (Context clone), `cmsGetSupportedIntentsTHR`, `cmsGetSupportedIntents`, `TranslateNonICCIntents`, `ColorSpaceIsCompatible`, `is_cmyk_devicelink`.
~150 C LOC. Depends on: Context type (cmscontext unit), profile getters (class/colorspace) for `is_cmyk_devicelink`.
Complexity: simple.

### Unit B: `pcs_conversion` (complex)
Functions: ComputeBlackPointCompensation, CHAD2Temp, Temp2CHAD, ComputeAbsoluteIntent, IsEmptyLayer, ComputeConversion, AddConversion.
~280 C LOC. Depends on: mat3/vec3 ops (cmsmtrx), cmswtpnt (WhitePointFromTemp, TempFromWhitePoint, AdaptationMatrix, D50), black point detection (cmsgmt), `_cmsReadMediaWhitePoint/_cmsReadCHAD` (cmsio1/cmsio0), pipeline/stage alloc (matrix stage, XYZ2Lab / Lab2XYZ), MAX_ENCODEABLE_XYZ.
Complexity: complex (float order, threshold semantics, quirks listed in sec. 4.4).

### Unit C: `icc_link` (complex)
Functions: DefaultICCintents, `_cmsDefaultICCintents`, `_cmsLinkProfiles`.
~200 C LOC. Depends on: Unit A, Unit B, `_cmsReadInputLUT/_cmsReadOutputLUT/_cmsReadDevicelinkLUT` (cmsio1), `cmsPipelineCat`, `_cmsStageClipNegatives`, `cmsChannelsOfColorSpace`.
Complexity: complex (state machine across profiles, subtle input/output direction logic, abstract-profile conversion rule `ClassSig == Abstract && i > 0`, NamedColor with nProfiles==1, BPC overriding rules).

### Unit D: `black_preserve_k_only` (complex)
Functions: GrayOnlyParams, BlackPreservingGrayOnlySampler, BlackPreservingKOnlyIntents.
~190 C LOC. Depends on: Unit C (`DefaultICCintents`), `_cmsBuildKToneCurve` (cmsgmt), CLUT stage + `cmsStageSampleCLut16bit`, pipeline 16-bit eval, tone curve eval16, `_cmsReasonableGridpointsByColorspace`.

### Unit E: `black_preserve_k_plane` (complex)
Functions: PreserveKPlaneParams, BlackPreservingSampler, BlackPreservingKPlaneIntents.
~260 C LOC. Depends on: Unit C, Unit D (shared trimming logic; recommend extracting a helper `trim_trailing_cmyk_devicelinks` shared by D and E - the logic is duplicated identically), `cmsPipelineEvalReverseFloat`, `cmsPipelineEvalFloat`, `cmsCreateLab4ProfileTHR`, `cmsCreateTransformTHR` (needs cmsxform with NOCACHE|NOOPTIMIZE flag semantic and float/16-bit formats `TYPE_Lab_DBL`, `FLOAT_SH`), `cmsDeltaE`, `cmsDetectTAC`, tone curve float eval, `_cmsQuickSaturateWord`.
Note: depends on the transform engine, creating a circular dependency cmsxform -> cmscnvrt -> cmsxform. In Rust, keep it in the same crate (lcms-core) and avoid trait-level cycles by having both inside one crate module graph.

Merge suggestion: A (simple) is Haiku-worthy; B, C, D, E complex. D and E could be one coding unit given shared trim logic if desired (~450 LOC).

## 7. Suggested differential tests (against C build)

Harness: link C lcms2 build via FFI in a test crate; compare pipelines by evaluating, and when feasible, by structural dump (stage type, channels, matrix/offset values bit-exact via `f64::to_bits`).

1. **Intent registry**: `cmsGetSupportedIntents` count/codes/descriptions for default (10 entries in order), after registering 0/1/2 plugin intents (check prepend order of plugin entries); description truncation at 255 bytes; reset via `Data == NULL`; handler override (register plugin intent 0 -> it should be chosen over built-in); unsupported intent id (e.g., 99) -> error code `cmsERROR_UNKNOWN_EXTENSION`; nProfiles 0 and 256 -> `cmsERROR_RANGE`.
2. **BPC forcing rules**: matrix of {V2, V4 profile} x {intents 0..3, 10..15} x BPC in {0,1}: compare resulting pipeline output over a lattice. Also assert the mutated `BPC[]` content.
3. **ComputeBlackPointCompensation / offset normalization**: unit test via exposed internal function with random black points (including equal-to-D50 degenerate giving inf/NaN, tiny differences) comparing `to_bits` of m and off; check offset divided by MAX_ENCODEABLE_XYZ.
4. **Absolute intent**: for pairs (sRGB, AdobeRGB, V4 sRGB w/ CHAD, a profile with unusual CHAD, a profile with missing CHAD/no media white point) and AdaptationState in {0.0, 0.25, 0.5, 0.999, 1.0}: compare resulting stage matrix bit-exact. Include case with identical profiles (abs intent -> `IsEmptyLayer` true -> no matrix inserted), case where `_cmsMAT3inverse` fails (singular CHAD), temperature failure case, and the `Scale identity && |dT|<0.01` shortcut.
5. **IsEmptyLayer threshold**: matrices/offsets producing diff 0.00199999, 0.002, 0.0020001 (the offset is pre-divided by 1.99997): ensure stage inserted or not matches C.
6. **AddConversion PCS matrix**: all 9 combinations of InPCS/OutPCS in {XYZ, Lab, other (RGB, CMYK)}; check error cases (Lab->RGB, XYZ->CMYK, RGB->Gray) return failure and stage list structure matches.
7. **DefaultICCintents chains**: RGB->RGB (matrix-shaper & LUT based, v2/v4), RGB->Lab abstract->RGB, Gray profiles, CMYK->RGB, multi-profile chains with devicelink in the middle/at the end/at the start, NamedColor single profile, colorspace mismatch (expect NULL + `cmsERROR_COLORSPACE_CHECK`), MCH4 substitution, XYZ/Lab interchange. Flag `cmsFLAGS_NONEGATIVES` for Gray/RGB/CMYK outputs vs. Lab output (no clip). Compare final 16-bit and float eval on a grid (e.g. 17^3 + random 10k points) bit-exact.
8. **K-only intents (10..12)**: CMYK->CMYK (SWOP -> another CMYK), with trailing CMYK devicelink(s) (0, 1, 2, 3 trailing links, covering `lastProfilePos < 2` break), non-CMYK input (falls back to Default), non-output-class last. Compare the 17^4 CLUT bytes (via `cmsStageData`) exactly; check pure-K rays (C=M=Y=0, K sweep) equal tone curve eval16.
9. **K-plane intents (13..15)**: same matrix as 8; compare CLUT bytes exactly. Dedicated checks on: pure-K shortcut, K already OK (|dK| < 3/65535 boundary), reverse-eval failure fallback to colorimetric result, TAC limiting (profile with TAC < 400), Ratio clamp at 0, saturated values. Include flags HIGHRES/LOWRES and `dwFlags>>16` custom grid points.
10. **_cmsQuickSaturateWord**: exhaustive over a dense sweep (including values at .5 ties, -0.0, 65534.5..65535.5, +/-inf, NaN) vs C.
11. **cmsDetectTAC / BuildKToneCurve integration**: out of unit but exercised through 8 and 9.
12. **Robustness**: fuzz random profile combos (malformed CHAD/media white point tags, zero white point -> division by zero producing inf/NaN) and assert Rust and C agree on success/failure and, if success, bits.
