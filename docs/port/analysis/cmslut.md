# Port analysis: cmslut (src/cmslut.c, 1852 lines)

## 1. Overview and role

cmslut.c implements the ICC multi-process-element (MPE) model: `cmsStage` (one processing element) and `cmsPipeline` (a singly linked chain of stages with 16-bit and float evaluators). It is the core container for every LUT-based profile tag (A2B/B2A, mft1/mft2/mAB/mBA, devicelink) and for the intermediate pipelines that cmsxform/cmsopt/cmscnvrt build and optimize. It also contains:

- Stage constructors: identity, tone curves, matrix, CLUT (16-bit and float, granular), Lab<->XYZ, Lab V2<->V4, float-PCS normalizers, clip-negatives, Lab prelin.
- CLUT sampling sweeps (`cmsStageSampleCLut16bit/Float`, `cmsSliceSpace16/Float`) used by optimizers and tag readers.
- Pipeline alloc/dup/free, insert/unlink/cat, evaluation (default evaluators `_LUTeval16`, `_LUTevalFloat`), and an optimization hook (`_cmsPipelineSetOptimizationParameters`) that lets cmsopt replace Eval16Fn.
- Newton-Raphson reverse evaluation (`cmsPipelineEvalReverseFloat`) used by gamut/black-point code.

All evaluation is internally float32 with 16<->float conversions at the pipeline boundary. Stage `Data` is a `void*` with stage-type-specific payloads (`_cmsStageToneCurvesData`, `_cmsStageMatrixData`, `_cmsStageCLutData`), and stages carry function pointers (Eval/Dup/Free).

Dependencies (outside this file): cmsgamma.c (`cmsToneCurve`, `cmsEvalToneCurveFloat`, `cmsBuildGamma`, `cmsBuildParametricToneCurve`, `cmsBuildTabulatedToneCurve16`, `cmsDupToneCurve`, `cmsFreeToneCurve`, `cmsFreeToneCurveTriple`), cmsintrp.c (`_cmsComputeInterpParamsEx`, `_cmsFreeInterpParams`, `Interpolation.Lerp16/LerpFloat`), cmspcs.c (`cmsLab2XYZ`, `cmsXYZ2Lab` with NULL white point = D50), cmsmtrx.c (`_cmsMAT3solve`, `cmsVEC3`, `cmsMAT3`), cmserr.c (alloc, `cmsSignalError`), lcms2_internal.h (`_cmsQuickSaturateWord`, `_cmsQuickFloor`, constants).

Constants: `MAX_STAGE_CHANNELS=128`, `MAX_INPUT_DIMENSIONS=15` (lcms2.h), `cmsMAXCHANNELS=16`, `MAX_ENCODEABLE_XYZ = 1.0 + 32767.0/32768.0`, `JACOBIAN_EPSILON=0.001f`, `INVERSION_MAX_ITERATIONS=30`.

## 2. Function inventory

Complexity: S = simple, C = complex.

| name | linkage | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| `_cmsStageAllocPlaceholder` | exported (internal API) | 28 | alloc zeroed stage, set Type=Implements, channels, fn ptrs, Data | S | becomes `Stage::new(kind, in, out, StageKind)`; no fn pointers |
| `EvaluateIdentity` | static | 6 | memmove In->Out (InputChannels floats) | S | `copy_from_slice` |
| `cmsStageAllocIdentity` | exported | 10 | identity stage | S | |
| `FromFloatTo16` | static | 8 | `_cmsQuickSaturateWord(In[i]*65535.0)` | C | in f32 promoted to f64 multiply; see 4.1 |
| `From16ToFloat` | static | 8 | `(f32)In[i] / 65535.0F` | C | f32 division; see 4.2 |
| `cmsPipelineCheckAndRetreiveStages` | exported (variadic) | 40 | match stage-type sequence, fill out pointers | S | replace variadic with `fn check_stages(&self, types:&[StageSig]) -> Option<Vec<&Stage>>` (or index list); note C mismatched path never writes pointers |
| `_cmsStageGetPtrToCurveSet` | exported | 5 | return curve array pointer | S | `&[ToneCurve]` accessor |
| `EvaluateCurves` | static | 18 | per channel `cmsEvalToneCurveFloat` | S | silently returns (Out untouched) if Data/TheCurves NULL: unreachable in Rust |
| `CurveSetElemTypeFree` | static | 18 | free curves | S | Drop |
| `CurveSetDup` | static | 36 | deep-copy curves | S | `Clone` |
| `cmsStageAllocToneCurves` | exported | 44 | curve-set stage; Curves==NULL gives identity gamma(1.0) curves; dups input curves | S | `Option<&[ToneCurve]>`; `cmsBuildGamma(1.0)` yields type-1 parametric gamma; depends on cmsgamma port |
| `_cmsStageAllocIdentityCurves` | exported | 8 | as above, Implements=Identity | S | |
| `EvaluateMatrix` | static | 24 | f64 accumulate matrix*In + offset | C | order of ops matters; see 4.3 |
| `MatrixElemDup` / `MatrixElemTypeFree` | static | 18 / 14 | dup / free | S | Clone / Drop. Note Dup does not check allocation failures |
| `cmsStageAllocMatrix` | exported | 46 | Rows x Cols f64 matrix (+optional offset); in=Cols, out=Rows; overflow checks | S | overflow checks reproduce as `checked_mul` returning None; also reject n>=u32::MAX/Cols etc. (quirky: `n >= UINT_MAX/Cols` rejects) |
| `EvaluateCLUTfloat` | static | 6 | calls `Params->Interpolation.LerpFloat` | S | dispatch to interp trait/enum |
| `EvaluateCLUTfloatIn16` | static | 12 | float -> u16 -> Lerp16 -> float | C | see 4.1/4.2 |
| `CubeSize` | static | 22 | product of dims with overflow guards | S | quirks: `dim<=1` -> 0; `rv > UINT_MAX/15` -> 0; iterates from last dim |
| `CLUTElemDup` | static | 40 | deep copy table, recompute interp params | S | `Clone` + recompute params; note C passes `NewElem->Tab.T` pointer to params; in Rust params must not self-reference table (see 3) |
| `CLutElemTypeFree` | static | 15 | free | S | Drop |
| `cmsStageAllocCLut16bitGranular` | exported | 60 | alloc u16 CLUT, copy table, build interp params (CMS_LERP_FLAGS_16BITS) | S | `inputChan > 15` -> error; n==0 -> NULL; Table==NULL -> zero-filled |
| `cmsStageAllocCLut16bit` | exported | 15 | uniform grid wrapper | S | |
| `cmsStageAllocCLutFloat` | exported | 15 | uniform grid wrapper | S | |
| `cmsStageAllocCLutFloatGranular` | exported | 55 | float CLUT (CMS_LERP_FLAGS_FLOAT) | S | |
| `IdentitySampler` | static | 10 | copy In->Out | S | closure |
| `_cmsStageAllocIdentityCLut` | exported | 20 | 2-grid identity 16-bit CLUT via sampling | S | |
| `_cmsQuantizeVal` | exported | 7 | `x = i*65535./(MaxSamples-1)`; saturate word | C | f64 math + quick-floor trick; see 4.1 |
| `cmsStageSampleCLut16bit` | exported | 64 | sweep all grid nodes, callback, write back unless SAMPLER_INSPECT | C | int index loops, mixed-radix decode with last dim fastest; see 4.4. Sampler callback becomes `FnMut(&[u16], &mut [u16]) -> bool` |
| `cmsStageSampleCLutFloat` | exported | 60 | float version; In = `(f32)(quantize/65535.0)` | C | see 4.4 |
| `cmsSliceSpace16` | exported | 30 | sweep without table, Out=NULL passed to sampler | C | sampler gets `Option<&mut [u16]>` or separate API; nInputs >= 16 -> FALSE |
| `cmsSliceSpaceFloat` | exported | 30 | same, float | C | |
| `EvaluateLab2XYZ` | static | 25 | Lab (0..1 V4 encoded) -> XYZ normalized by 1/MAX_ENCODEABLE_XYZ | C | uses `cmsLab2XYZ(NULL,..)`; see 4.5 |
| `_cmsStageAllocLab2XYZ` | exported | 3 | | S | |
| `_cmsStageAllocLabV2ToV4curves` | internal | 35 | 3x 258-entry tabulated curves, `(i*0xffff+0x80)>>8` | C | exact integer formula; see 4.6. Note C writes into `Table16` directly after Build (curve is then duped by AllocToneCurves) |
| `_cmsStageAllocLabV2ToV4` / `V4ToV2` | exported | 12 / 14 | diagonal matrix 65535/65280 and inverse | S | constants as f64 expressions, see 4.6 |
| `_cmsStageNormalizeFromLabFloat` / `ToLabFloat` / `FromXyzFloat` / `ToXyzFloat` | internal | 20 each | matrix+offset normalizers; set `Implements` | S | constants in 4.6 |
| `Clipper` | static | 9 | `n<0 ? 0 : n` | S | NaN passes through (`NaN<0` false) so output NaN; preserve with `if n < 0.0 {0.0} else {n}` (NOT `f32::max`) |
| `_cmsStageClipNegatives` | internal | 4 | | S | |
| `EvaluateXYZ2Lab` | static | 22 | XYZ norm -> Lab -> 0..1 | C | see 4.5 |
| `_cmsStageAllocXYZ2Lab` | exported | 4 | | S | |
| `_cmsStageAllocLabPrelin` | internal | 10 | curves: gamma 1.0, parametric type 108 (param 2.4) x2 | S | type 108 = S-shaped sigmoid in cmsgamma; LEAKS curves in C (never freed): Rust Drop fixes silently; no NULL checks |
| `cmsStageFree` | exported | 6 | call FreePtr, free | S | Drop |
| `cmsStageInputChannels/OutputChannels/Type/Data/GetStageContextID/Next` | exported | 5 each | getters | S | Context ID removed; `Data` becomes enum accessor; `Next` is traversal helper (iterator) |
| `cmsStageDup` | exported | 34 | clone stage incl. Implements; Data via DupElemPtr | S | `Clone` |
| `BlessLUT` | static | 33 | recompute in/out channels from first/last stage, verify chain | S | semantic quirk: returns FALSE on mismatch but already stored channel counts; on empty list keeps existing counts (placeholder pipelines) |
| `_LUTeval16` | static | 20 | 16->float, ping-pong stages, float->16 | C | key numeric path; see 4.1/4.2/4.7 |
| `_LUTevalFloat` | static | 20 | float ping-pong | S | |
| `cmsPipelineAlloc` | exported | 28 | channels >= 16 -> NULL; installs default evaluators; Data=self | S | `Data = NewLUT` self-reference becomes an enum `EvalImpl::Default` |
| `cmsGetPipelineContextID`, `cmsPipelineInput/OutputChannels` | exported | 5 | getters | S | |
| `cmsPipelineFree` | exported | 18 | free stages, FreeDataFn | S | Drop |
| `cmsPipelineEval16` / `EvalFloat` | exported | 5 each | dispatch | S | NB EvalFloat passes `lut` as D (not `lut->Data`) so optimized pipelines still use default float path |
| `cmsPipelineDup` | exported | 50 | deep copy, copy evaluator + DupDataFn | S | optimization data is cloned via DupDataFn; trait object `Box<dyn OptimizedEval>: DynClone` |
| `cmsPipelineInsertStage` | exported | 34 | insert at begin/end, then Bless | S | returns Bless result (FALSE if chain inconsistent although the stage is already inserted: C semantics, caller usually frees pipeline). In Rust define result as `bool`-like and keep stage inserted |
| `cmsPipelineUnlinkStage` | exported | 55 | detach first/last; frees if mpe==NULL | S | `Option<Stage>` return; bless result ignored |
| `cmsPipelineCat` | exported | 22 | append dup of each l2 stage | S | on failing insert returns FALSE leaving partial state (an inserted stage whose bless failed remains). Mismatched chain returns FALSE at first failing stage |
| `cmsPipelineSetSaveAs8bitsFlag` | exported | 7 | set flag, return prior | S | |
| `cmsPipelineGetPtrToFirstStage/LastStage/StageCount` | exported | 8 each | traversal | S | `stages: Vec<Stage>` makes these trivial |
| `_cmsPipelineSetOptimizationParameters` | exported (internal API) | 12 | swap Eval16 + private data + dup/free | C | trait object design; ordering/ownership of previous `Data` not freed (C leaks/overwrites) |
| `IncDelta` | static | 8 | f32 increment with reflection at boundary | C | mixed f32/f64 compare; see 4.8 |
| `EuclideanDistance` | static | 12 | f32 sum of squares, `sqrtf` | C | f32 accumulation; see 4.8 |
| `cmsPipelineEvalReverseFloat` | exported | 97 | Newton iteration for 3->3 / 4->3 | C | see 4.8; depends on `_cmsMAT3solve` |

Totals: about 66 functions (approximately 40 exported incl. internal-exported, remaining static). Public CMSEXPORT count (functions marked CMSEXPORT, from grep): 41.

## 3. Data structures and Rust mapping

C definitions live in lcms2_internal.h (not in this unit but needed here):

- `cmsStage { ContextID, Type, Implements, InputChannels, OutputChannels, EvalPtr, DupElemPtr, FreePtr, Data(void*), Next }`
- `cmsPipeline { Elements(linked list), InputChannels, OutputChannels, Data, Eval16Fn, EvalFloatFn, FreeDataFn, DupDataFn, ContextID, SaveAs8Bits }`
- `_cmsStageToneCurvesData { nCurves, TheCurves }`, `_cmsStageMatrixData { Double*, Offset* }`, `_cmsStageCLutData { union Tab {u16*, f32*}, Params*, nEntries, HasFloatValues }`

Proposed Rust (module `lcms_core::lut`):

```text
pub struct Stage { kind: StageSig /*Type*/, implements: StageSig, in_ch: u32, out_ch: u32, data: StageData }
pub enum StageData {
    Identity,
    CurveSet(Vec<ToneCurve>),               // nCurves == len == in_ch == out_ch
    Matrix { coeffs: Vec<f64> /*rows*cols row-major*/, offset: Option<Vec<f64>> },
    CLut(CLutData),
    Lab2Xyz, Xyz2Lab, ClipNegatives,
    Custom(Box<dyn StageImpl>),           // plugin stages (replaces Eval/Dup/Free fn ptrs from plugins and from cmsplugin.h/MPE plugin)
}
pub enum CLutTable { U16(Vec<u16>), F32(Vec<f32>) }   // replaces union + HasFloatValues
pub struct CLutData { table: CLutTable, params: InterpParams /*no table pointer*/ }
pub struct Pipeline { stages: Vec<Stage>, in_ch: u32, out_ch: u32, eval: EvalImpl, save_as_8bits: bool }
pub enum EvalImpl { Default, Optimized(Box<dyn OptimizedEval>) }
pub trait StageImpl: Send + Sync { fn eval(&self, i:&[f32], o:&mut [f32]); fn dup(&self)->Box<dyn StageImpl>; }
pub trait OptimizedEval: Send+Sync { fn eval16(&self,&[u16],&mut [u16]); fn dup_box(&self)->Box<dyn OptimizedEval>; }
```

Key decisions:

1. Linked list -> `Vec<Stage>`. `Next`, `GetPtrToFirst/Last`, `StageCount` collapse into slice ops. Callers that hold `cmsStage*` into a pipeline (e.g. cmsopt, cmsio1) must switch to indices or `&Stage`/`&mut Stage` borrows. Unlink returns `Option<Stage>`.
2. `void* Data` -> `StageData` enum. `cmsStageData()` returns `&StageData`. Type-specific accessors (`_cmsStageGetPtrToCurveSet`) -> match.
3. `Type` vs `Implements`: keep both fields. `Implements` records the logical element (e.g. `cmsSigLabV2toV4`, `cmsSigIdentityElemType`) and is used by cmsopt/cmstypes to decide how to serialize/optimize. `cmsStageDup` preserves it.
4. CLUT table / InterpParams: in C `Params->Table` is a raw pointer to `Tab.T`. In Rust avoid self-reference: the interp port should take `&[u16]` / `&[f32]` table as an argument to `eval` (or hold an `Arc<[T]>`). Decision for cmsintrp unit; this unit must call `params.eval16(&table, in, out)`. The Lerp function pointers selected by `dwFlags` become an enum dispatch inside cmsintrp.
5. Context ID is gone (no plugin per-context memory). Drop `ContextID` fields and getters or return a unit/handle.
6. Constructors return `Result<Stage, Error>` (C returns NULL; `cmsSignalError` for >15 inputs becomes `Error::Range`).
7. Samplers: `cmsSAMPLER16(In,Out,Cargo)` -> `FnMut(&[u16], &mut [u16]) -> bool` (Cargo captured). For Slice* variants Out is NULL in C; use a distinct closure type `FnMut(&[u16]) -> bool`.
8. `cmsPipelineCheckAndRetreiveStages` variadic: `fn check_and_retrieve(&self, sigs: &[StageSig]) -> Option<Vec<&Stage>>`; semantic same (count equal, all types match).
9. Pipeline `Data` self-pointer: `EvalImpl::Default` means "evaluate stages"; `Optimized(Box<dyn>)` replaces `_cmsPipelineSetOptimizationParameters`. Note `EvalFloatFn` is never replaced by optimizers in lcms (and `cmsPipelineEvalFloat` passes `lut`, not `lut->Data`), but cmsopt may replace `Eval16Fn` only; the fast_float plugin handles float separately. Keep a single `eval_float` default.
10. Evaluation scratch: `[[f32;128];2]` stack buffers; keep fixed-size arrays (no allocation per eval) which also suits wasm. Validate in/out channels <=128 at stage construction (C only asserts).
11. Thread safety: pipelines are read-only during eval; make `Pipeline: Send+Sync` so lcms-std rayon can share it.

## 4. Numeric fidelity notes

### 4.1 `_cmsQuickSaturateWord` and `_cmsQuickFloor` (from lcms2_internal.h; used here)

```c
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{
    d += 0.5;
    if (d <= 0) return 0;
    if (d >= 65535.0) return 0xffff;
    return _cmsQuickFloorWord(d);
}
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
{   return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
cmsINLINE int _cmsQuickFloor(cmsFloat64Number val)
{
    const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5
    union { cmsFloat64Number val; int halves[2]; } temp;
    temp.val = val + _lcms_double2fixmagic;
    return temp.halves[0] >> 16;   // little-endian
}
```

This is NOT a true floor: adding 1.5*2^36 rounds val to the nearest multiple of 2^-16 (ties-to-even, under round-to-nearest-even FP mode), then the low 32-bit word of the double is arithmetically shifted right 16, yielding floor of the rounded value. Result: for fractional parts within 2^-17 of the next integer, it returns the next integer. The Rust port MUST reproduce this with `f64::to_bits()` (`(bits as u32 as i32) >> 16`), not `floor()`. Compiled with `CMS_DONT_USE_FAST_FLOOR` the C lib uses true floor; the differential build must NOT define it (and note the default build is fast-floor). Wasm f64 add is IEEE round-to-nearest-even so this is deterministic. Also `(cmsUInt16Number) _cmsQuickFloor(d-32767.0)` truncates int to u16 (range is -32767..32768 so cast of negatives wraps; plus 32767U in unsigned int then implicit return conversion to u16) -- reproduce as `(q as u16 as u32 + 32767) as u16`. Check: `(cmsUInt16Number)` cast happens first, then `+ 32767U` promotes to unsigned int, return converts to u16 (wrapping). For d in [0.5, 65535) q ranges -32767..32767-ish, so e.g. q=-32767 -> u16 33769 +32767 = 66536 -> wrap 1000?? No: -32767 as u16 = 32769; +32767 = 65536 -> wraps to 0. Correct. Use wrapping arithmetic.

Callers here: `FromFloatTo16` (`In[i] * 65535.0` where In[i] is f32 promoted to f64, and `65535.0` is f64, so product is in f64), `_cmsQuantizeVal`. NaN input: `d<=0` false, `d>=65535` false -> falls to quick floor with NaN: undefined-ish (bits of NaN + magic); in practice produces a deterministic value on x86/wasm. Port should do the same bit trick; diff tests should include NaN/inf to document the behavior (or exclude).

### 4.2 `From16ToFloat`

```c
Out[i] = (cmsFloat32Number) In[i] / 65535.0F;
```
f32 division (u16 -> f32 exact, 65535.0f exact). Port: `(x as f32) / 65535.0f32`. Do NOT multiply by reciprocal. On wasm `f32.div` is correctly rounded, matching.

### 4.3 `EvaluateMatrix`

```c
Tmp = 0;                                    // f64
for (j...) Tmp += In[j] * Data->Double[i*InputChannels + j];   // In[j] f32 promoted to f64, f64 mul then add
if (Data->Offset != NULL) Tmp += Data->Offset[i];
Out[i] = (cmsFloat32Number) Tmp;
```
Accumulate in f64 left-to-right starting from 0.0 (note `0 + a` first). Matrix is row-major with Cols = InputChannels. Do not use `mul_add`/FMA: wasm has no fused ops by default but Rust must not contract; Rust does not auto-fuse, so plain `*` and `+` suffice. Final narrowing `as f32` is round-to-nearest-even, same as C.

### 4.4 CLUT sampling loops

`cmsStageSampleCLut16bit`: 
```c
for (i = 0; i < (int) nTotalPoints; i++) {
    rest = i;
    for (t = (int)nInputs - 1; t >= 0; --t) {
        cmsUInt32Number Colorant = rest % nSamples[t];
        rest /= nSamples[t];
        In[t] = _cmsQuantizeVal(Colorant, nSamples[t]);
    }
    ... Out preloaded from table when Tab.T != NULL ...
    if (!Sampler(In, Out, Cargo)) return FALSE;
    if (!(dwFlags & SAMPLER_INSPECT)) write back Out[0..nOutputs] at table[index..]
    index += nOutputs;
}
```
Last input dimension varies fastest (matches table layout). `int rest` mixed with `cmsUInt32Number nSamples[t]`: `rest % nSamples[t]` is computed in unsigned; with i < 2^31 it is equivalent to u32 arithmetic. `nTotalPoints` cast to int: for totals above INT_MAX the loop does not execute (negative) -> returns TRUE; CubeSize caps rv <= UINT_MAX/15 ~= 286M, so <INT_MAX anyway; no issue. `Out[]` is not zeroed for the float variant before first sampler call when `Tab.TFloat == NULL` (uninitialised read in C, in practice never NULL). Port: zero-init. Float variant: `In[t] = (cmsFloat32Number)(_cmsQuantizeVal(Colorant, nSamples[t]) / 65535.0);` -> u16 -> f64 divide by 65535.0 (f64) -> narrow to f32 (differs from `From16ToFloat` which divides in f32!). Preserve: `(q as f64 / 65535.0) as f32`.

Checks: `nInputs<=0`, `nOutputs<=0`, `nInputs>MAX_INPUT_DIMENSIONS(15)`, `nOutputs>=MAX_STAGE_CHANNELS(128)` -> FALSE. `cmsSliceSpace*`: `nInputs >= cmsMAXCHANNELS (16)` -> FALSE (note: allows 15 only; differs from 15 limit above by being >=16).

### 4.5 Lab/XYZ evaluation

```c
Lab.L = In[0] * 100.0;  Lab.a = In[1] * 255.0 - 128.0;  Lab.b = In[2] * 255.0 - 128.0;   // f32->f64
cmsLab2XYZ(NULL, &XYZ, &Lab);       // NULL whitepoint => D50 (cmsD50_XYZ())
Out[k] = (cmsFloat32Number)((cmsFloat64Number) XYZ.k / XYZadj);   // XYZadj = 1.0 + 32767.0/32768.0 = 1.999969482421875
```
and reverse:
```c
XYZ.X = In[0]*XYZadj; ... cmsXYZ2Lab(NULL,&Lab,&XYZ);
Out[0]=(f32)(Lab.L/100.0); Out[1]=(f32)((Lab.a+128.0)/255.0); Out[2]=(f32)((Lab.b+128.0)/255.0);
```
Bit-exactness depends on cmspcs port (cube/`f()` functions, `pow` usage). `pow`/`cbrt` in Rust no_std needs `libm`; results of libm `pow` may differ in the last ulp from glibc/macOS libm. Differential tests must tolerate or the pcs port must replicate the exact formula (see cmspcs analysis). `MAX_ENCODEABLE_XYZ` must be computed exactly as the C expression in f64 (exact value, no rounding issue).

### 4.6 Constants

- V2->V4 curves: `LabTable[j]->Table16[i] = (cmsUInt16Number)((i * 0xffff + 0x80) >> 8);` for i=0..256 (int arithmetic: max 256*65535+128 = 16777088, fits i32), `Table16[257] = 0xffff`. 258 entries. Tabulated curve built with `cmsBuildTabulatedToneCurve16(ctx,258,NULL)` (zero table). Port must expose a way to construct a 16-bit table curve then set entries (or construct from the computed Vec).
- V2ToV4 matrix diagonal: `65535.0/65280.0`; V4ToV2: `65280.0/65535.0`. f64 division, constant-folded identically.
- NormalizeFromLab: matrix diag {1.0/100.0, 1.0/255.0, 1.0/255.0}, offset {0, 128.0/255.0, 128.0/255.0}.
- NormalizeToLab: diag {100.0, 255.0, 255.0}, offset {0, -128.0, -128.0}.
- NormalizeFromXyz: `n = 32768.0/65535.0` diag; NormalizeToXyz: `n = 65535.0/32768.0`.
- LabPrelin: `cmsBuildGamma(ctx, 1.0)`, and parametric type 108 with `Params[0]=2.4` for a and b. Type 108 is the 1/gamma sigmoidal in cmsgamma.c (`DefaultCurves`): check that analysis.

### 4.7 Pipeline evaluation (`_LUTeval16`, `_LUTevalFloat`)

```c
From16ToFloat(In, &Storage[Phase][0], lut->InputChannels);
for (mpe...) { NextPhase = Phase ^ 1; mpe->EvalPtr(&Storage[Phase][0], &Storage[NextPhase][0], mpe); Phase = NextPhase; }
FromFloatTo16(&Storage[Phase][0], Out, lut->OutputChannels);
```
- Ping-pong buffers of 128 floats; stage Eval reads `In` and writes `Out`, never in place (EvaluateIdentity uses memmove; same buffers are never aliased, so safe slices: use `let (a,b) = storage.split_at_mut(1)` or two arrays).
- The 16-bit path goes through float32 with the exact conversions above, so intermediate values are f32 at every stage boundary (NOT kept in f64).
- A stage that writes fewer than its declared out channels leaves stale data in buffer (e.g., curve stage with Data==NULL). Not reproducible-relevant.
- If pipeline has zero stages, output = FromFloatTo16(From16ToFloat(In)), a round-trip that should be the identity for all 65536 values: test this.

### 4.8 Reverse evaluation

```c
#define JACOBIAN_EPSILON 0.001f
static void IncDelta(cmsFloat32Number *Val)
{   if (*Val < (1.0 - JACOBIAN_EPSILON)) *Val += JACOBIAN_EPSILON; else *Val -= JACOBIAN_EPSILON; }
```
Here `1.0 - JACOBIAN_EPSILON` is computed in f64 (1.0 is double, 0.001f promoted: value is 0.0010000000474974513 so threshold is 0.9989999999525025...), `*Val` promoted to f64 for compare. The add `*Val += 0.001f` is f32 + f32 in f32 (well, `*Val += JACOBIAN_EPSILON` is f32 arithmetic, assuming FLT_EVAL_METHOD 0; on x86-64 SSE it is). Port: `if (*v as f64) < (1.0f64 - 0.001f32 as f64) { *v += 0.001f32 } else { *v -= 0.001f32 }`.

`EuclideanDistance`: f32 accumulation `sum += dif*dif` (f32 ops, no FMA contraction; note GCC on some targets with -ffp-contract=fast could fuse on ARM64/FMA targets: the reference C build should use `-ffp-contract=off` for bit-exact comparison) and `sqrtf`. Rust `f32::sqrt` in no_std requires `core::intrinsics`/libm; on wasm32 `f32.sqrt` is a native instruction, correctly rounded, equal to sqrtf. For no_std non-wasm use `libm::sqrtf` (correctly rounded as well).

Main loop key points:
- `error` is `cmsFloat64Number` initialised from f32 distance; `LastError = 1E20`; `if (error >= LastError) break;` (so on first non-converging step returns with Result from previous iteration; if the very first iteration has error >= 1e20 Result is never written: Result left untouched/uninitialised).
- `Result[j] = x[j]` for `j < lut->InputChannels` (up to 4).
- `if (error <= 0) break;`
- Jacobian: `Jacobian.v[r].n[j] = ((fxd[r] - fx[r]) / JACOBIAN_EPSILON);` f32 sub, f32 divide by 0.001f (f32), stored into a cmsFloat64Number matrix (widen). 
- `tmp2.n[k] = fx[k] - Target[k]` f32 sub widened to f64.
- `_cmsMAT3solve(&tmp, &Jacobian, &tmp2)` f64 matrix inverse (+ determinant singular threshold in cmsmtrx.c) then eval; `FALSE` -> function returns FALSE immediately (without writing the Result update from this iteration).
- Update: `x[j] -= (cmsFloat32Number) tmp.n[j]` (f32 sub, narrowed delta).
- Clip: `if (x[j] < 0) x[j] = 0; else if (x[j] > 1.0) x[j] = 1.0;`
- x[3] fixed to Target[3] for 4-input LUTs (IncDelta only applied for j<3).
- Hint==NULL start at 0.3f.
- Iteration count 30. Return TRUE even if never converged.
- Calls `cmsPipelineEvalFloat` (default float evaluator).
- Input `Target` is declared non-const (and Result may alias?) -- no aliasing issues.

### 4.9 Integer overflow checks (must be reproduced as behavior)

- `cmsStageAllocMatrix`: `n = Rows*Cols` is u32 multiplication that may wrap; the follow-up checks `n >= UINT_MAX/Cols`, `n >= UINT_MAX/Rows`, `n < Rows || n < Cols` reject. Replicate with checked ops but keep acceptance identical for all legit sizes (differences only on pathological inputs; document).
- `CubeSize`: `rv` u64; each step `if (rv > UINT_MAX/dim) return 0;` then final `rv > UINT_MAX/15 -> 0`. Dims <=1 reject (so 1-point grids are errors). Evaluate dims from last to first (order affects nothing numerically, but returns 0 on first failing dim: no observable difference).
- `nEntries = outputChan * CubeSize()` u32 multiply may wrap: use checked_mul returning error (C relies on the 15 factor bound; with outputChan up to 128 hmm outputChan is not bounded in C here, wrap possible: Rust must fail rather than wrap).

## 5. wasm32 / no_std concerns

- File I/O: none. Memory: only `alloc` (Vec/Box). Fits `lcms-core` no_std + alloc.
- libm: `sqrtf` (use `f32::sqrt`: in no_std this is NOT available in core until recently; use `libm::sqrtf` or core intrinsic via `num-traits`/`libm` crate; on wasm32 compiles to `f32.sqrt`). Lab<->XYZ path needs `pow`/cube root from cmspcs (libm). `floor` is not needed because the fast-floor uses bit ops (`f64::to_bits` is in core).
- Variadic function (`cmsPipelineCheckAndRetreiveStages`) and `va_list` have no Rust equivalent: use slices.
- `CMSREGISTER` and `memmove` annotations: drop.
- Endianness: `_cmsQuickFloor` uses `halves[0]` on little-endian (wasm32 is little-endian; also x86/ARM LE). Use `bits as u32 as i32 >> 16` (low word). If the reference C is compiled big-endian (`CMS_USE_BIG_ENDIAN`) it differs; irrelevant for wasm.
- `cmsSignalError` (via error handler plugin) becomes `Result::Err`; no logging callback in core.
- Static const tables (the matrix arrays) fine as `const [f64; 9]`.
- Stack usage: `[[f32;128];2]` = 1 KiB per eval16 call, fine for wasm (default 1 MiB stack). `In16/Out16[128]` for the CLUT float-in-16 evaluator 512 bytes.
- SIMD: nothing in this unit; hot loop `_LUTeval16` per-pixel overhead is what fast_float/optimizations replace. A wasm simd128 variant is NOT needed here.
- Threads: pipelines read-only during eval; `Send+Sync` required for rayon in lcms-std. Optimized-eval trait objects must be `Send + Sync`.
- Float semantic hazards on wasm: Rust never fuses mul+add, and wasm has no FMA in baseline; f32 and f64 ops are IEEE so Rust results equal C results when C compiled with SSE2 and `-ffp-contract=off`. Do not use `f32::mul_add`, `f32::max/min` (NaN semantics differ from `?:`), nor `clamp`.

## 6. Proposed port units

Unit order shows dependencies. Estimated C lines are the span in cmslut.c.

1. **lut_core_types_and_conv** (simple, ~150 C lines)
   - Functions: `_cmsStageAllocPlaceholder`, `EvaluateIdentity`, `cmsStageAllocIdentity`, `cmsStageInputChannels/OutputChannels/Type/Data/Next/GetStageContextID`, `cmsStageFree`, `cmsStageDup`, `cmsPipelineCheckAndRetreiveStages` (slice version), `_cmsStageGetPtrToCurveSet`, `Clipper`, `_cmsStageClipNegatives`.
   - Defines `Stage`, `StageData`, `StageSig` hooks, `StageImpl` trait. Depends on: (none within unit), cmsgamma types.
2. **lut_numeric_helpers** (complex, ~60 C lines)
   - `FromFloatTo16`, `From16ToFloat`, `_cmsQuickSaturateWord`/`_cmsQuickFloor`/`_cmsQuickFloorWord` (the helpers from lcms2_internal.h), `_cmsQuantizeVal`, `CubeSize`.
   - Needed by everything else; small but bit-exact critical; include its own unit tests. Depends on: none.
3. **lut_stage_curves_matrix** (simple except eval, mark complex-light, ~200 C lines)
   - `EvaluateCurves`, `CurveSetDup`, `CurveSetElemTypeFree`, `cmsStageAllocToneCurves`, `_cmsStageAllocIdentityCurves`, `EvaluateMatrix`, `MatrixElemDup`, `MatrixElemTypeFree`, `cmsStageAllocMatrix`. Depends on unit 1, cmsgamma port. Rating: simple, with `EvaluateMatrix` f64 accumulation rule from 4.3 spelled out (the instructions to the coder should quote 4.3).
4. **lut_stage_clut** (complex, ~330 C lines)
   - `EvaluateCLUTfloat`, `EvaluateCLUTfloatIn16`, `CLUTElemDup`, `CLutElemTypeFree`, all four `cmsStageAllocCLut*` constructors, `IdentitySampler`, `_cmsStageAllocIdentityCLut`, `cmsStageSampleCLut16bit`, `cmsStageSampleCLutFloat`, `cmsSliceSpace16`, `cmsSliceSpaceFloat`. Depends on units 1, 2, cmsintrp (`InterpParams`, 16/float lerp). Complex because of table/params ownership redesign (no raw pointer) and exact sampling loops (4.4).
5. **lut_stage_pcs** (complex, ~190 C lines)
   - `EvaluateLab2XYZ`, `_cmsStageAllocLab2XYZ`, `_cmsStageAllocLabV2ToV4curves`, `_cmsStageAllocLabV2ToV4`, `_cmsStageAllocLabV4ToV2`, `_cmsStageNormalizeFromLabFloat`, `...FromXyzFloat`, `...ToLabFloat`, `...ToXyzFloat`, `EvaluateXYZ2Lab`, `_cmsStageAllocXYZ2Lab`, `_cmsStageAllocLabPrelin`. Depends on units 1, 3, cmspcs port, cmsgamma (tabulated16 + parametric 108). Rated complex because of exact integer formula and libm-dependent Lab conversions; the constants list in 4.6 is the contract.
6. **lut_pipeline** (simple for structure but contains the hot eval; rate complex, ~330 C lines)
   - `BlessLUT`, `_LUTeval16`, `_LUTevalFloat`, `cmsPipelineAlloc`, getters, `cmsPipelineFree`, `cmsPipelineEval16/EvalFloat`, `cmsPipelineDup`, `cmsPipelineInsertStage`, `cmsPipelineUnlinkStage`, `cmsPipelineCat`, `cmsPipelineSetSaveAs8bitsFlag`, first/last/stage count, `_cmsPipelineSetOptimizationParameters`. Depends on units 1-5. Complex because of the optimization-hook trait object design and the C semantics quirks (Bless failing after mutation; EvalFloat ignoring custom Data).
7. **lut_reverse_eval** (complex, ~140 C lines)
   - `IncDelta`, `EuclideanDistance`, `cmsPipelineEvalReverseFloat`. Depends on unit 6 and `_cmsMAT3solve` (cmsmtrx port). Complex: mixed f32/f64 arithmetic as specified in 4.8.

Possible merging: units 1+3 can be given to a single simple coder; unit 2 to a complex coder first, since all others import it.

## 7. Suggested differential tests

Build the C library with `-ffp-contract=off -O2` (default fast-floor on) and expose a small C harness (cdylib or fixture generator) producing golden vectors.

1. `_cmsQuickSaturateWord` / `FromFloatTo16`: exhaustively for all 2^16 `u16 -> f32 (From16ToFloat) -> u16` round trip, plus a dense random f32 sweep in [-0.1, 1.1] (1e7 samples), plus edge values: -0.0, 0.0, 1.0, 0.5/65535, values `k/65535 +- 1ulp`, values within 2^-17 of integers+0.5 boundaries (to catch real-floor vs magic-floor mismatch), NaN, +-inf (document).
2. `_cmsQuantizeVal` for MaxSamples in 2..=256 and a few large (4096, 65536), all i in range.
3. `CubeSize` against C for random dims arrays incl. 0, 1, huge values, overflow boundary (dims giving product around UINT_MAX/15).
4. Stage-level: for each stage constructor (identity, identity curves, curve-set with gamma/table/parametric curves, matrix with/without offset, identity CLUT, CLUT16 random tables 2..17 grid in 1..4 inputs, CLUT float, Lab2XYZ, XYZ2Lab, V2->V4 curves + matrix, V4->V2, four normalizers, clip negatives, LabPrelin): evaluate with float inputs on a grid + random (1e6) and compare output bits (`f32::to_bits`) with C `cmsStageData` evaluation (via a one-stage pipeline `cmsPipelineEvalFloat`). Lab/XYZ stages compare with a ulp tolerance (<=1 ulp) unless the pcs port is proven bit-identical.
5. `cmsPipelineEval16`: random multi-stage pipelines (curves -> matrix -> CLUT -> curves, Lab V2->V4 chain, empty pipeline) over random u16 inputs (including all-grid knots and +-1 neighbors) compare all u16 outputs exactly. Include 1, 3, 4 and 5..8 channel variants and channel-mismatch rejections.
6. Pipeline structure ops: `cmsPipelineAlloc` with channels 0/15/16, `InsertStage` begin/end with mismatching channels (verify return value + resulting in/out channels equal C), `UnlinkStage` begin/end/empty, `Cat` of two pipelines with matching/mismatching channels and empty cases, `Dup` independence (mutate original CLUT sample afterwards), `StageCount`, `CheckAndRetreiveStages` matching/mismatching sequences.
7. Sampling: `cmsStageSampleCLut16bit/Float` with a sampler that records the visit sequence (In vectors) and returns a deterministic function of In (hash) into Out; compare visit order, In bits, final table contents, with and without `SAMPLER_INSPECT`, sampler returning FALSE midway (return value and table partial state), grids with different per-axis sizes (e.g. 2x3x5x9). `cmsSliceSpace16/Float` likewise, including nInputs 15/16 boundaries.
8. `cmsStageAllocCLut*` error behavior: inputChan 16 -> error, dims of 1 or 0 -> error, overflow dims (e.g. 15 inputs x 17 grid) -> error; Table==NULL gives zero table.
9. `cmsPipelineEvalReverseFloat`: build 3->3 and 4->3 pipelines (e.g. CLUT-based Lab-like transform, matrix-shaper, gamma curves), pick random Targets inside and outside the achievable range, with and without Hint; compare Result bits and return value, plus singular Jacobian case (constant LUT -> FALSE) and non-convergent early break. Use the same MAT3 solver port.
10. `cmsStageDup` / `cmsPipelineDup` equivalence: evaluate dup and original on random inputs, bit-equal.
11. Property tests (no C needed): Eval16 of empty pipeline is identity for all u16; matrix identity stage preserves floats; V2ToV4 followed by V4ToV2 round trips within tolerance; `Implements` field preserved on Dup.
