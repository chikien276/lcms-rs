# Porting spec: cmsopt (src/cmsopt.c, ~2006 lines)

## 1. Overview and role in the pipeline

`cmsopt.c` is the pipeline optimizer. `cmsCreateExtendedTransform` (cmsxform.c) builds a `cmsPipeline` (a linked list of `cmsStage`) from profiles and then calls `_cmsOptimizePipeline(ContextID, &Lut, Intent, &InputFormat, &OutputFormat, &dwFlags)`. The optimizer rewrites the pipeline in place (frees the old, returns a new pipeline) and installs a fast 16-bit evaluator (`Eval16Fn` + `Data` + free/dup) on the pipeline through `_cmsPipelineSetOptimizationParameters`. It may also mutate the formats (`OPTIMIZED_SH(1)` added to output format) and flags (`cmsFLAGS_NOCACHE`, `cmsFLAGS_NOWHITEONWHITEFIXUP`). The downstream formatter and cache logic in cmsxform.c depend on those mutations.

Flow of `_cmsOptimizePipeline`:
1. `FORCE_CLUT` flag: `PreOptimize` then `OptimizeByResampling` only.
2. Empty pipeline: set `FastIdentity16`, return TRUE.
3. Any NamedColor stage: return FALSE (not optimizable).
4. `PreOptimize` (remove identities, cancel inverse Lab/XYZ conversions, fold adjacent 3x3 matrices). May empty the pipeline -> FastIdentity16.
5. `NOOPTIMIZE` flag: return FALSE.
6. User-registered optimizers (most recently registered first), then built-ins in fixed order: JoiningCurves, MatrixShaper, ComputingLinearization, Resampling. First one returning TRUE wins.
7. Else return `AnySuccess` (PreOptimize result).

Optimizers return FALSE and leave `*Lut` intact on failure (important invariant: Src must be restored, see OptimizeByResampling Error path).

External deps (other units): cmsStage/cmsPipeline API (cmslut.c), cmsToneCurve API (cmsgamma.c: `cmsEvalToneCurve16/Float`, `cmsBuildTabulatedToneCurve16`, `cmsReverseToneCurve(Ex)`, `cmsIsToneCurveLinear/Monotonic/Descending`), interpolation params (cmsintrp.c: `cmsInterpParams`, `Lerp16`, `opta`, `Domain`, `Table`), `_cmsMAT3per/_cmsMAT3identity/_cmsMAT3isIdentity` (cmsmtrx.c), `_cmsEndPointsBySpace`, `_cmsReasonableGridpointsByColorspace`, `_cmsICCcolorSpace` (cmspcs.c), formatter-bit macros `T_COLORSPACE/T_PLANAR/T_BYTES/T_CHANNELS/T_PREMUL/_cmsFormatterIs8bit/IsFloat` (cmspack.c/lcms2_internal.h), `_cmsQuickSaturateWord`, `_cmsToFixedDomain`, and context plugin chunk machinery (to be removed).

## 2. Function inventory

Line numbers approximate. "S" = static.

| name | S/E | C lines | purpose | cplx | porting notes |
|---|---|---|---|---|---|
| `_RemoveElement` | S | 8 | unlink head stage and free it | simple | Rust: `Vec<Stage>::remove(i)` if pipeline stores `Vec<Stage>`; otherwise Option<Box> list. Prefer Vec. |
| `_Remove1Op` | S | 16 | remove all stages whose `Implements==UnaryOp` | simple | `Vec::retain`; return whether anything removed. |
| `_Remove2Op` | S | 24 | remove adjacent pair (Op1,Op2) | simple | Scan with index; after removal do NOT advance (re-test same position). Quirk: returns early (`return AnyOpt`) when `pt1` is last element; equivalent to loop ending. |
| `CloseEnoughFloat` | S | 4 | `fabs(b-a) < 0.00001f` | simple | Threshold is the f32 literal 1e-5f promoted to f64 (=9.99999974737875e-06), NOT 1e-5 f64. Use `1e-5_f32 as f64`. |
| `isFloatMatrixIdentity` | S | 12 | compare 3x3 to identity with CloseEnoughFloat | simple | Same as `_cmsMAT3isIdentity` (which uses `CloseEnough` in cmsmtrx.c; verify its threshold in that unit). |
| `_MultiplyMatrix` | S | 55 | fold adjacent 3x3 matrix stages, no offsets | complex (state) | Pointer-to-pointer list surgery. Semantics: result = m2 * m1 (`_cmsMAT3per(&res, m2, m1)`). If either offset non-null or channels != 3 -> `return FALSE` for the WHOLE function (even if earlier folds happened; AnyOpt lost). If result is identity, stage removed entirely, else new matrix stage with NULL offset placed in position of pt1. After a fold, pt1 not advanced (re-test, allows folding 3 in a row). Early `return AnyOpt` when pt1 is last. |
| `PreOptimize` | S | 38 | fixed-point loop of the above removals | simple | Loop until no change. Order of ops matters for exact result stage list: Identity, XYZ2Lab+Lab2XYZ, Lab2XYZ+XYZ2Lab, LabV4toV2+LabV2toV4, LabV2toV4+LabV4toV2, Lab2FloatPCS+FloatPCS2Lab, XYZ2FloatPCS+FloatPCS2XYZ, MultiplyMatrix. |
| `Eval16nop1D` | S | 6 | copy Input[0] to Output[0] | simple | closure/enum variant `Identity`. |
| `PrelinEval16` | S | 22 | generic prelin curves -> CLUT -> postlin curves in 16 bit | complex | Calls per-channel Lerp16 for input curves (1D interpolation, `Input[i]` as 1-channel), CLUT Lerp16, then output curves. Must call the same interpolation implementations as cmsintrp port bit-exactly. Note buffer StageABC is `MAX_INPUT_DIMENSIONS` (15), StageDEF `cmsMAXCHANNELS` (16). |
| `PrelinOpt16free` / `Prelin16dup` | S | 10 / 12 | free / duplicate Prelin16Data | simple | Replace with `Drop`/`Clone`. Dup is shallow for interp params (not-owned pointers) -> in Rust use `Arc`/index/lifetime solution (see section 3). |
| `PrelinOpt16alloc` | S | 60 | build Prelin16Data from CLUT params + optional curves | simple | `In==NULL` -> nop evaluators. Out arrays sized nOutputs. |
| `XFormSampler16` | S | 25 | sampler: 16-bit in -> f32 pipeline eval -> 16-bit out | complex (numeric) | See fidelity section: `(f32)(In/65535.0)`, `_cmsQuickSaturateWord(OutFloat*65535.0)`. Evaluates the source `cmsPipelineEvalFloat`. |
| `AllCurvesAreLinear` | S | 16 | all output curves of a curve-set stage linear | simple | Uses `cmsIsToneCurveLinear` (cmsgamma, tolerance logic lives there). Iterates `OutputChannels`. |
| `PatchLUT` | S | 76 | set exactly-on-node CLUT entry to given value (1,3,4 inputs) | complex (float equality) | Exact-node test uses f64 equality `(px - floor(px)) != 0`. Index via `opta[]`; writes `Tab.T[index+i]`. Only for CLUT stage with 16-bit table (`Tab.T`). Failure returns FALSE (ignored by caller). cmsSignalError on bad channels -> return Err/ignore. |
| `WhitesAreEqual` | S | 12 | compare white points | simple | `abs(White1[i]-White2[i]) > 0xf000` computed in `int` (promotion of u16). Returns TRUE as soon as a big difference found (even before a prior mismatch matters - ordered per-index; first index decides if > 0xf000, else if != returns FALSE). Preserve order. |
| `FixWhiteMisalignment` | S | 70 | evaluate pipeline at white; if mismatch, patch CLUT node | complex | Uses `_cmsEndPointsBySpace`, `cmsPipelineEval16`, `cmsPipelineCheckAndRetreiveStages` (try 3,2,2,1 stage patterns in that order), `cmsEvalToneCurve16`, `cmsReverseToneCurve` (alloc, then free). Returns TRUE for "ok or patched", FALSE if no pattern or wrong channels. Note: in ComputingLinearization a FALSE return aborts the whole optimization (goto Error); in Resampling it is ignored. |
| `CLUTEval16` | S | 6 | adapter: calls `p->Interpolation.Lerp16` | simple | Eval variant `Clut`. |
| `OptimizeByResampling` | S | 165 | resample whole pipeline to CLUT (+kept pre/post curves) | complex | Heavy ownership juggling (unlink pre/post stages from Src, restore on error). See notes below. |
| `SlopeLimiting` | S | 32 | force endpoints of a tabulated curve by linear ramp at 2% ends | complex (float rounding) | Mixed int/double arithmetic; see fidelity section. Mutates `Table16` of a curve in place. |
| `PrelinOpt8alloc` | S | 50 | build 256-entry X0/Y0/Z0/rx/ry/rz tables for 8-bit tetrahedral | complex (fixed point) | See fidelity. |
| `Prelin8free` / `Prelin8dup` | S | 4 / 4 | free/dup Prelin8Data | simple | Clone. |
| `PrelinEval8` | S | 90 | 8-bit-input tetrahedral eval with precomputed tables | complex (fixed point) | Must be bit-exact; `CMS_NO_SANITIZE` indicates intentional signed overflow tolerance -> use `wrapping_*` ops. Output cast `(u16)`. |
| `IsDegenerated` | S | 16 | detect curves with too many 0x0000 / 0xffff entries | simple | Integer arithmetic; `nEntries/20` integer division; exception Zeros==1&&Poles==1. |
| `OptimizeByComputingLinearization` | S | 215 | RGB prelin: compute gray-ramp curves, invert, resample CLUT | complex | See below. |
| `CurvesFree` / `CurvesDup` / `CurvesAlloc` | S | 12/15/50 | Curves16Data (tables of 256 or 65536 u16 per curve) | simple | `Vec<Vec<u16>>`. Note `CurvesAlloc` table index source: for nElements==256 `cmsEvalToneCurve16(G[i], FROM_8_TO_16(j))`, else `(u16) j`. |
| `FastEvaluateCurves8` | S | 14 | `Out[i]=Curves[i][In[i]>>8]` | simple | |
| `FastEvaluateCurves16` | S | 10 | `Out[i]=Curves[i][In[i]]` | simple | |
| `FastIdentity16` | S | 10 | copy first `Lut->InputChannels` words | simple | Data is the pipeline itself (self pointer) -> in Rust store `nchannels: u32` instead. |
| `OptimizeByJoiningCurves` | S | 120 | pipeline with only curve stages -> single 4096-pt tabulated curve set | complex | See below. |
| `FreeMatShaper` / `DupMatShaper` | S | 4 / 4 | free/dup MatShaper8Data (~100KB struct) | simple | Use `Box<MatShaper8Data>` / `Arc`. Large arrays: `Box<[T; N]>` or `Vec`, avoid large stack frames in wasm (~100KB on stack is risky). |
| `MatShaperEval16` | S | 36 | 8-bit matrix-shaper fixed-point evaluator | complex (fixed point) | See fidelity. |
| `FillFirstShaper` | S | 16 | 256-entry table to 1.14 | complex (float rounding) | f32 intermediates. |
| `FillSecondShaper` | S | 30 | 16385-entry table to u16 (or byte*257) | complex (float rounding) | |
| `SetMatShaper` | S | 52 | allocate/fill MatShaper8Data, set eval, mark OPTIMIZED_SH | complex | Returns FALSE if premultiplied formats; **caller ignores the return value** (see quirks). |
| `OptimizeMatrixShaper` | S | 125 | detect curves-matrix[-matrix]-curves, build optimized pipeline | complex | See below. |
| `DupPluginOptimizationList`, `_cmsAllocOptimizationPluginChunk` | S / E(internal) | 35 / 15 | context chunk copy of plugin list | simple | Removed in port (context cloning -> `Vec::clone`). |
| `_cmsRegisterOptimizationPlugin` | E(internal) | 30 | register plugin optimizer (prepend) | simple | Becomes `OptimizationRegistry::register(Box<dyn Optimizer>)`; list order = most recent first. `Data==NULL` clears list. |
| `_cmsOptimizePipeline` | E (CMSEXPORT) | 70 | entry point | complex (control flow) | Order of checks is load-bearing. |

Total: 4 numeric optimizers + 4 evaluators with fixed-point/float detail, rest is list surgery.

### Per-optimizer behavior detail

**OptimizeByResampling** (lines 657-824)
- Reject float in/out formats. `ColorSpace = _cmsICCcolorSpace(T_COLORSPACE(InputFormat))` and same for output; 0 => FALSE.
- Empty pipeline -> nGridPoints=2; else `_cmsReasonableGridpointsByColorspace(ColorSpace, *dwFlags)`; if not FORCE_CLUT and input is Lab and `T_BYTES(InputFormat)==2` -> FALSE.
- Allocate Dest pipeline (same channel counts). If `CLUT_PRE_LINEARIZATION` flag and first stage is curve set that is not all-linear: `cmsStageDup` it into Dest (begin) and unlink from Src (kept in `KeepPreLin` for restore). Same for post with `CLUT_POST_LINEARIZATION` and last stage (inserted at END after CLUT).
- Allocate CLUT16 (`cmsStageAllocCLut16bit(nGrid, in, out, NULL)`), insert in Dest, sample with `XFormSampler16` over Src (with pre/post removed), flags 0.
- On error: re-insert KeepPreLin at BEGIN, KeepPostLin at END of Src, free Dest, return FALSE. Note the `Error:` label is inside an `if` block body (jumped into from earlier gotos) - restructure as a cleanup closure/function.
- On success: free KeepPreLin/KeepPostLin/Src. Set eval: if no pre and no post curves -> `CLUTEval16` with CLUT params; else `Prelin16Data` w/ `PrelinEval16`.
- `Intent == INTENT_ABSOLUTE_COLORIMETRIC` -> set `NOWHITEONWHITEFIXUP` in `*dwFlags`. If not set, call `FixWhiteMisalignment(Dest, ColorSpace, OutputColorSpace)` (result ignored). `*Lut = Dest`.
- Important: the Prelin16 data holds NOT-OWNED pointers to the interpolation params of the CLUT stage and curves inside Dest stages. In Rust: either (a) have the evaluator reference stages by index into the pipeline (but pipeline is moved), or (b) make `InterpParams` `Arc<InterpParams>` and clone Arcs into the evaluator (recommended; the CLUT table must also be `Arc`'d or evaluator holds own copy). Beware PatchLUT mutates the CLUT table *after* the Prelin16Data is created and relies on pointer sharing: `FixWhiteMisalignment` must be applied such that the evaluator sees the patched table. With Arc<InterpParams> + table inside, need interior mutability or do the patch before building the evaluator. **Recommended:** reorder so FixWhite is executed on Dest before building the evaluator, but note FixWhite evaluates `cmsPipelineEval16(WhitePointIn..., Dest)` which uses the optimized evaluator already installed (a quirk: first eval uses the unpatched CLUT via the optimized eval; same result as evaluating the stages for CLUT-only pipelines, but with prelin curves the Prelin16 path uses the curves' Lerp16 evaluators, which is equal to stage evaluation in 16-bit). For bit-exactness, evaluating through stages (cmsPipelineEval16 default path) vs through Prelin16 must give identical results; verify with tests. The safest port is to keep the exact order (install evaluator -> FixWhite -> patch visible through shared storage).

**OptimizeByComputingLinearization** (lines 1055-1272)
- Reject float; require RGB chunky in and out (`T_COLORSPACE==PT_RGB`, `!T_PLANAR`); non-8-bit input requires `CLUT_PRE_LINEARIZATION` flag.
- Grid points by `_cmsReasonableGridpointsByColorspace`.
- Last stage of the original pipeline: if none -> fail; if curve set and any curve `IsDegenerated` -> fail.
- Build `Trans[t]` = 4096-entry tabulated 16-bit curves (`PRELINEARIZATION_POINTS`). For i in 0..4095: `v = (f32)((f64)i / 4095)`; feed `In[t]=v` for all input channels, `cmsPipelineEvalFloat(In, Out, OriginalLut)`; `Trans[t].Table16[i] = _cmsQuickSaturateWord(Out[t]*65535.0)` (Out[t] f32 promoted to f64). NOTE: it uses `Out[t]` for t < InputChannels (3 for RGB). OK because RGB->RGB.
- `SlopeLimiting` each curve. Validity: monotonic and not degenerated for all channels (the `lIsLinear` result is unused). Failure -> Error.
- Reverse curves with `cmsReverseToneCurveEx(4096, Trans[t])`; dup original pipeline and insert tone-curve stage of reversed curves at beginning (`LutPlusCurves`). Create `OptimizedLUT` = [Trans curves stage][CLUT]. Sample CLUT via `XFormSampler16` over `LutPlusCurves`.
- Eval: 8-bit input -> `Prelin8Data` + `PrelinEval8`; else `Prelin16Data` (3 in, curves = Trans, 3 out, no out curves) + `PrelinEval16`.
- White fixup as above; here if `FixWhiteMisalignment` returns FALSE the whole optimization fails (goto Error) - differs from resampling. Error path: free Trans, TransReverse, LutPlusCurves, OptimizedLUT; Original left unmodified. (Note: after the success of frees `Trans[t]` set to NULL, but `OptimizedPrelinMpe` stage owns dup'd copies - `cmsStageAllocToneCurves` duplicates the curves.) Latent C bug to be aware of: if `PrelinOpt8alloc`/FixWhite fails after the Trans were freed, the Error path loops again over NULL entries (fine).
- Another latent quirk: `OptimizedPrelinMpe` and `OptimizedCLUTmpe` are not NULL-checked before use in some places (`cmsStageAllocToneCurves` result is checked via InsertStage failing; CLUT alloc NULL passed to InsertStage). In Rust return Err on alloc failure only if allocation can fail (it effectively cannot).

**OptimizeByJoiningCurves** (lines 1408-1529)
- Reject float formats. Every stage must be curve set (empty pipelines never get here). Evaluate pipeline in float at 4096 gray-ramp points with `InFloat[j] = (f32)((f64)i/4095)` for all `j<InputChannels`, store `_cmsQuickSaturateWord(OutFloat[j]*65535.0)` in 4096-entry 16-bit tabulated curve per channel.
- If `AllCurvesAreLinear(ObtainedCurves)`: pipeline becomes identity stage + `FastIdentity16`, flag `NOCACHE`. Else insert curves stage and build `Curves16Data` with 256 entries (8-bit input) or 65536 entries and set `FastEvaluateCurves8` / `FastEvaluateCurves16`; flag `NOCACHE`.
- Note the `Curves16Data` tables are sampled by `cmsEvalToneCurve16(G[i], x)` of the 4096-point tabulated curve (16-bit interpolation); bit-exact interpolation needed (cmsgamma/cmsintrp 1D Lerp16 `LinLerp1D`).
- `FastIdentity16` is also used by the entry point with the pipeline pointer as the data - port as `nChannels`.
- Also called from OptimizeMatrixShaper with the already-built `Dest` (the pipeline `&Dest` is replaced inside; **return value ignored**; if it fails Dest remains the un-optimized curve-matrix-curve copy minus the matrix; see quirks).

**OptimizeMatrixShaper** (lines 1695-1819)
- Requires 3 channel in/out and 8-bit input. Matches either `Curves,Matrix,Matrix,Curves` (4) or `Curves,Matrix,Curves` (3) via `cmsPipelineCheckAndRetreiveStages` (try 4 first). In the 4-stage case: all matrices 3x3 (else FALSE), first matrix `Offset == NULL` else FALSE, `res = Data2.Double * Data1.Double` (`_cmsMAT3per(&res, m2, m1)`), `Offset = Data2->Offset`. In the 3-stage case: `res = Data.Double` (memcpy), `Offset = Data->Offset`. `IdentityMat = _cmsMAT3isIdentity(res) && Offset == NULL`.
- Build Dest = [dup(Curve1)] [matrix stage `cmsStageAllocMatrix(3,3,res,Offset)` unless identity] [dup(Curve2)].
- If identity: call `OptimizeByJoiningCurves(&Dest, ...)` (result ignored). Else set `NOCACHE` and `SetMatShaper(...)` (result ignored; returns FALSE for premultiplied formats, in which case Dest is returned as plain Curve-Matrix-Curve pipeline using default float evaluation, not an error). Free Src; `*Lut = Dest`; return TRUE.
- Note the matrix Offset passed to `cmsStageAllocMatrix` is `cmsFloat64Number*` and to SetMatShaper is cast `(cmsVEC3*)` - 3 doubles.
- `FillSecondShaper(... Is8BitsOutput)` computed from `_cmsFormatterIs8bit(*OutputFormat)`; `*OutputFormat |= OPTIMIZED_SH(1)` if 8-bit output. This format mutation is a side channel the Rust API must expose (`&mut u32` format or return a struct `OptimizeResult { format_flags_set, flags_set }`).

## 3. Data structures and Rust mapping

| C | Rust mapping |
|---|---|
| `cmsPipeline** Lut` in/out param | `fn optimize(&self, lut: &mut Pipeline, intent: Intent, in_fmt: &mut Format, out_fmt: &mut Format, flags: &mut Flags) -> bool` (or `Result<Optimized, NotApplicable>`); ownership: optimizers take `lut` by `&mut` and replace via `core::mem::replace`/`take`. Failure must leave `*lut` untouched (including stages unlinked/relinked). |
| `_cmsOPToptimizeFn` function pointer + `_cmsOptimizationCollection` linked list | `trait Optimizer { fn optimize(&self, lut: &mut Pipeline, intent, &mut in_fmt, &mut out_fmt, &mut flags) -> bool; }`. Registry: `Vec<Arc<dyn Optimizer>>` iterated most-recent-first. Built-ins are four unit structs (or plain fns) tried after plugin ones. `no_std + alloc`: `alloc::sync::Arc`, `alloc::boxed::Box<dyn Optimizer + Send + Sync>`. |
| Pipeline `Eval16Fn`, `Data`, `FreePtr`, `DupPtr` (`_cmsPipelineSetOptimizationParameters`) | `enum OptEval { None, Identity{n}, Clut(Arc<InterpParams>), Prelin16(Prelin16), Prelin8(Prelin8), Curves8(Curves16), Curves16(Curves16), MatShaper(Box<MatShaper8>), Custom(Arc<dyn Eval16 + Send + Sync>) }` stored in `Pipeline`, with `fn eval16(&self, in:&[u16], out:&mut [u16])`. Free/dup become `Drop`/`Clone`. Prefer enum over trait object for built-ins (no vtable, easier to differential test), trait `Eval16` only for plugin extension. This is a cmslut-owned type: coordinate with cmslut unit. |
| `Prelin16Data` (arrays of fn pointers + not-owned interp params) | `struct Prelin16 { n_in:u32, n_out:u32, curves_in: [Option<Arc<InterpParams>>; 15] (or Vec), clut: Arc<InterpParams>, curves_out: Vec<Option<Arc<InterpParams>>> }`; `None` = identity (replaces `Eval16nop1D`). The Lerp16 function pointer is a property of `InterpParams` (`Interpolation.Lerp16` is a union `{Lerp16, LerpFloat}`) -> in Rust `InterpParams` should expose `fn eval16(&self,&[u16],&mut [u16])`. |
| `Prelin8Data { p: not-owned *InterpParams, rx/ry/rz[256]:u16, X0/Y0/Z0[256]:u32 }` | `struct Prelin8 { p: Arc<InterpParams>, rx:[u16;256], ry, rz, x0:[u32;256], y0, z0 }` |
| `MatShaper8Data` | `struct MatShaper8 { shaper1: [[i32;256];3], mat:[[i32;3];3], off:[i32;3], shaper2: [Box<[u16;16385]>;3] }` (use `Vec<u16>` of len 16385 each to avoid huge stack arrays; whole struct ~100KB; always heap-allocate: `Box<MatShaper8>`). |
| `Curves16Data { nCurves, nElements, u16** Curves }` | `struct Curves16 { n_elements:u32, curves: Vec<Vec<u16>> }`. |
| `cmsS1Fixed14Number` (i32) | `type S1Fixed14 = i32`. |
| `cmsStage**` double-pointer list walking | Pipeline stages as `Vec<Stage>` (preferred) so removal is `Vec::remove`/`retain`; or `Vec<Box<Stage>>`. If cmslut port picks a linked list, provide a cursor API. Document dependency. |
| `Stage->Data` void* with `Type` / `Implements` signatures | `enum StageData { Matrix(MatrixData), Curves(Vec<ToneCurve>), CLut(CLutData), Identity, ... }`; `Implements` (a semantic signature, e.g. `cmsSigLab2XYZElemType`) distinct from `Type`; keep both as fields. |
| `_cmsStageMatrixData { Double*, Offset* }` | `struct MatrixData { coeffs: Vec<f64>, offset: Option<Vec<f64>> }`; the 3x3 cast `(cmsMAT3*)m->Double` becomes `Mat3::from_slice(&coeffs[..9])` after checking `rows==3&&cols==3`. |
| `_cmsStageCLutData { union Tab {u16*, f32*}, Params, nEntries, HasFloatValues }` | `enum CLutTable { U16(Vec<u16>), F32(Vec<f32>) }`; PatchLUT/Prelin require U16. |
| `cmsContext` everywhere | Removed (no allocator/mutex plugins). Plugin chunk stored in a `Context`/`TransformOptions` struct passed to `optimize_pipeline`. |
| error handling: `cmsSignalError` in PatchLUT | `Result<bool, Error>` internal; error ignored by caller anyway (return value of PatchLUT unused). |
| `_cmsAssert`s | `debug_assert!`. Note `XFormSampler16` asserts channels `< 16`. |

Lifetimes: the `p` back-references (Prelin8.p, Prelin16.CLUTparams, etc.) all point into stages that live in the same `Dest` pipeline. Self-referential - use `Arc<InterpParams>` shared between the stage and the evaluator (cmslut/cmsintrp port must allow this, e.g. CLUT stage holds `Arc<InterpParams>` with the table inside `Arc<[u16]>` plus a way to patch it before sharing; or a `RefCell`-free approach: apply the white patch via `Arc::make_mut`/`get_mut` before cloning the Arc into the evaluator, which requires reordering described in section 2). Decision to be made jointly with the cmsintrp/cmslut units.

## 4. Numeric fidelity notes (must be bit-exact)

### 4.1 `_cmsQuickSaturateWord` (lcms2_internal.h:188)
```c
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{
    d += 0.5;
    if (d <= 0) return 0;
    if (d >= 65535.0) return 0xffff;
    return _cmsQuickFloorWord(d);   // (u16)_cmsQuickFloor(d - 32767.0) + 32767U
}
```
`_cmsQuickFloor` uses the 1.5*2^36 magic-number trick (`d + 68719476736.0*1.5` bits >> 16 on little-endian) which equals `floor(d)` for the supported range (|d|<32767 after offset). Rust: `d+=0.5; if d<=0.0 {0} else if d>=65535.0 {65535} else {d.floor() as u16}` is equivalent (including NaN: `d<=0` false, `d>=65535` false -> C gives garbage from the bit trick; Rust `as u16` gives 0. Differences only for NaN inputs; add a differential test and document). Used in XFormSampler16, SlopeLimiting, Joining, Linearization, FillSecondShaper. Whoever owns lcms2_internal helpers should provide this once.

### 4.2 `XFormSampler16`
```c
InFloat[i] = (cmsFloat32Number) (In[i] / 65535.0);          // u16 -> f64 divide -> round to f32
cmsPipelineEvalFloat(InFloat, OutFloat, Lut);
Out[i] = _cmsQuickSaturateWord(OutFloat[i] * 65535.0);      // f32 promoted to f64, times 65535.0 in f64
```
Rust: `(inp as f64 / 65535.0) as f32` (NOT `inp as f32 / 65535.0f32`), `out as f64 * 65535.0`. The float pipeline eval must itself be bit-exact (cmslut unit; including f32 matrix evaluation order, f32 interpolation).

### 4.3 Gray-ramp sampling in Linearization / JoiningCurves
```c
v = (cmsFloat32Number) ((cmsFloat64Number) i / (PRELINEARIZATION_POINTS - 1));   // 4095
Trans[t]->Table16[i] = _cmsQuickSaturateWord(Out[t] * 65535.0);
```
`(i as f64 / 4095.0) as f32`. Note `PRELINEARIZATION_POINTS - 1` is int 4095 converted to double.

### 4.4 `SlopeLimiting`
```c
int AtBegin = (int) floor((cmsFloat64Number) g->nEntries * 0.02 + 0.5);   // 4096 -> 82
int AtEnd   = (int) g->nEntries - AtBegin - 1;
Val   = g->Table16[AtBegin];                      // double from u16
Slope = (Val - BeginVal) / AtBegin;               // double / int -> double
beta  = Val - Slope * AtBegin;
for (i=0; i < AtBegin; i++) g->Table16[i] = _cmsQuickSaturateWord(i * Slope + beta);
Val   = g->Table16[AtEnd];
Slope = (EndVal - Val) / AtBegin;
beta  = Val - Slope * AtEnd;
for (i = AtEnd; i < (int) g->nEntries; i++) g->Table16[i] = _cmsQuickSaturateWord(i * Slope + beta);
```
`BeginVal/EndVal` are `int` (0 / 0xffff swapped if `cmsIsToneCurveDescending`). `(Val - BeginVal)`: double minus int. `i * Slope`: int->double multiply, then `+ beta` — no FMA! Rust never fuses automatically (good), but do not use `mul_add`. In C, compilers on some platforms (e.g. aarch64 gcc -O2 with -ffp-contract=fast) may fuse; the reference build should be compiled with `-ffp-contract=off` for differential tests. Note also the second loop reads `Table16[AtEnd]` after the first loop modified indices < AtBegin only (no interference).

### 4.5 `PrelinOpt8alloc` and `PrelinEval8` (fixed point)
Fixed-domain helpers (lcms2_internal.h:147-152):
```c
#define FIXED_TO_INT(x)         ((x)>>16)
#define FIXED_REST_TO_INT(x)    ((x)&0xFFFFU)
cmsINLINE cmsS15Fixed16Number _cmsToFixedDomain(int a) { return a + ((a + 0x7fff) / 0xffff); }
```
Alloc:
```c
Input[0] = cmsEvalToneCurve16(G[0], FROM_8_TO_16(i)); ...   // FROM_8_TO_16(rgb)= (u16)(((u16)rgb<<8)|rgb)
v1 = _cmsToFixedDomain((int) (Input[0] * p->Domain[0]));    // Domain is u32: Input[0] (u16->int) * u32 -> u32, then (int) cast
p8->X0[i] = (p->opta[2] * FIXED_TO_INT(v1));                // u32 * s32 -> u32 (wrapping mul)
p8->rx[i] = (cmsUInt16Number) FIXED_REST_TO_INT(v1);
```
(Y with opta[1]/Domain[1], Z with opta[0]/Domain[2]). Division `/ 0xffff` is C signed int division (trunc toward 0); operands non-negative so fine. In Rust use `i32` and keep the same operation order.

Eval:
```c
r = (u8)(Input[0] >> 8); ...
X0 = (s15f16) p8->X0[r]; ...  rx = p8->rx[r]; ...
X1 = X0 + (rx == 0 ? 0 : p->opta[2]); Y1 = Y0 + (ry == 0 ? 0 : p->opta[1]); Z1 = Z0 + (rz == 0 ? 0 : p->opta[0]);
for OutChan: c0 = DENS(X0,Y0,Z0);   // LutTable[(i)+(j)+(k)+OutChan]
  six tetrahedral branches in this exact order of tests:
    rx>=ry && ry>=rz ; rx>=rz && rz>=ry ; rz>=rx && rx>=ry ; ry>=rx && rx>=rz ; ry>=rz && rz>=rx ; rz>=ry && ry>=rx ; else c1=c2=c3=0
  Rest = c1 * rx + c2 * ry + c3 * rz + 0x8001;
  Output[OutChan] = (u16) (c0 + ((Rest + (Rest >> 16)) >> 16));
```
All of c0..c3, Rest are signed 32-bit (`cmsS15Fixed16Number`); `>>` is arithmetic shift on signed; `c1*rx` can overflow i32 theoretically with 16-bit table differences * 16-bit rx (max |c| 65535 * 65535 > 2^31): in C that is UB (hence CMS_NO_SANITIZE); in practice wraps. Rust must use `wrapping_mul/wrapping_add` and arithmetic `>>`. Final `as u16` truncation. The tie-order of the else-if chain affects which tetrahedron is used when values equal - keep order exactly. When rx==0, X1 = X0 (no step) which avoids reading beyond the table at upper edge - indexing in Rust must therefore also use that rule (else out-of-bounds). With wrapping/negative index concerns: indices are non-negative, use `usize` after computing in u32/i32.

### 4.6 `MatShaper` 1.14 fixed point
```c
#define DOUBLE_TO_1FIXED14(x) ((cmsS1Fixed14Number) floor((x) * 16384.0 + 0.5))
FillFirstShaper:  R = (f32)(i / 255.0); y = cmsEvalToneCurveFloat(Curve, R);   // f32
                  if (y < 131072.0) Table[i] = DOUBLE_TO_1FIXED14(y); else Table[i] = 0x7fffffff;
FillSecondShaper: R = (f32)(i / 16384.0); Val = cmsEvalToneCurveFloat(Curve, R);
                  if (Val < 0) Val = 0; if (Val > 1.0) Val = 1.0;      // f32 clamp
                  8-bit: w = _cmsQuickSaturateWord(Val * 65535.0); b = FROM_16_TO_8(w); Table[i] = FROM_8_TO_16(b);
                  else Table[i] = _cmsQuickSaturateWord(Val * 65535.0);
FROM_16_TO_8(rgb) (u8)((((u32)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)
```
Details: `y` is f32; `(x) * 16384.0` promotes to f64; `floor(..+0.5)` then cast to i32 (for `y >= 131072.0` guard avoids i32 overflow; NaN `y`: `y<131072` false -> 0x7fffffff; Rust `as i32` on huge/NaN saturates, so replicate the guard exactly). `i / 255.0` is f64 division then narrowed to f32. Negative y (< 0): floor(y*16384+0.5) negative OK.
Matrix: `p->Mat[i][j] = DOUBLE_TO_1FIXED14(Mat->v[i].n[j])`, offsets likewise (0 if NULL).
Eval:
```c
ri = In[0] & 0xFFU; ...
r = p->Shaper1R[ri]; ...
l1 = (p->Mat[0][0] * r + p->Mat[0][1] * g + p->Mat[0][2] * b + p->Off[0] + 0x2000) >> 14;
ri = (l1 < 0) ? 0 : ((l1 > 16384) ? 16384U : (cmsUInt32Number) l1);
Out[0] = p->Shaper2R[ri];
```
All i32 with wrapping semantics (Shaper1 may be 0x7fffffff and products overflow; C wraps in practice). Use `wrapping_mul/add` and arithmetic shift `>> 14`; evaluation order left-to-right sum. `cmsEvalToneCurveFloat` must be bit-exact with the cmsgamma port (parametric and tabulated float path, includes f32 interpolation `LinLerp1Dfloat` and `cmsEvalToneCurveFloat` in C converts: for table-based curves, `Out = (f32)(In*65535 ... )`; defer to cmsgamma unit).

### 4.7 Matrix multiplication
`_cmsMAT3per(&res, m2, m1)`: double arithmetic, defined in cmsmtrx.c with a specific loop order; port must follow exactly (`res.v[i].n[j] = sum_k a.v[i].n[k]*b.v[k].n[j]` with `ROWCOL`: `a->n[0]*b->n[0] + a->n[1]*b->n[1] + a->n[2]*b->n[2]`, left-to-right adds, no FMA). `CloseEnoughFloat` thresholds: `fabs(b - a) < 0.00001f` (f32 constant, = 9.99999974737875e-6). `_cmsMAT3isIdentity` uses `CloseEnough` from cmsmtrx.c (check that unit; used by OptimizeMatrixShaper).

### 4.8 PatchLUT / WhitesAreEqual
```c
px = ((cmsFloat64Number) At[0] * (p16->Domain[0])) / 65535.0;    // double * u32 -> double ; / 65535.0
x0 = (int) floor(px);
if ((px - x0) != 0) return FALSE;                                 // exact-node test via FP equality
index = (int)p16->opta[2]*x0 + (int)p16->opta[1]*y0 + (int)p16->opta[0]*z0;   // 3 inputs
// 4 inputs: opta[3]*x0+opta[2]*y0+opta[1]*z0+opta[0]*w0 ;  1 input: opta[0]*x0
for (i=0;i<nChannelsOut;i++) Grid->Tab.T[index+i] = Value[i];
```
`WhitesAreEqual`: `abs(White1[i] - White2[i]) > 0xf000` (ints). Whites: `_cmsEndPointsBySpace` returns static u16 white arrays per colorspace (cmspcs.c) e.g. RGB {0xffff,0xffff,0xffff}, Lab {0xFFFF,0x8080,0x8080}, CMYK {0,0,0,0}; port must return identical values.

### 4.9 Other
- `IsDegenerated`: integer counts, `nEntries/20` integer division; condition `Zeros == 1 && Poles == 1` first.
- `CurvesAlloc`: `FROM_8_TO_16(j)` for 256-entry tables; the 16-bit tables are 65536 entries indexed by raw value.
- `FastEvaluateCurves8`: index `In[i] >> 8`.
- `_cmsFormatterIs8bit(f)` is `T_BYTES(f)==1` (verify in cmspack/internal), `T_COLORSPACE`, `T_CHANNELS`, `T_PLANAR`, `T_PREMUL`, `OPTIMIZED_SH(1)` bit layout are `u32` bit fields of the formatter; port them as consts/inline fns in one shared module.
- `_cmsReasonableGridpointsByColorspace(cs, flags)`: if `(flags & 0x00FF0000)` return `(flags>>16)&0xFF`; HIGHRESPRECALC => 7 (>4ch) / 23 (4ch) / 49; LOWRES => 33 (>4... see cmspcs.c). Not in this unit but numerically load-bearing for CLUT shape.

## 5. wasm32 / no_std concerns

- File I/O/threads/time: none in this file. No libc beyond `floor`, `fabs`, `abs`, `memset`, `memcpy`.
- `no_std`: `f64::floor` / `f32` math is NOT in `core` on stable (`floor` needs `std` or `libm`). Use the `libm` crate (`libm::floor`, `libm::fabs`) or `core::f64::math` unstable. `libm::floor` is exact so bit-identical to C `floor`. `fabs` can use `f64::abs` (available in core since 1.85? `abs` is in core for floats only recently; use `libm::fabs` or manual bit ops to be safe).
- Memory: `MatShaper8Data` is ~100KB (3*256*4 + 3*16385*2 + ...); `Prelin8Data` ~9KB; `Curves16Data` 65536*2*nCurves = 128KB per curve in 16-bit mode (~384KB for 3). Allocate on the heap (`Vec`/`Box`) - never as stack arrays (wasm default stack 1MB, and `Box::new([0;N])` can still build on stack in debug). Memory growth on wasm linear memory: consider lazily building 16-bit Curves tables.
- Allocation failure paths (`_cmsMalloc` returning NULL -> FALSE) disappear: Rust aborts on OOM. Can drop `Option` returns.
- Pointer-to-pointer list surgery: not an issue in wasm, but redesign as Vec.
- `CMS_NO_SANITIZE` (signed-overflow tolerance): use `wrapping_*` ops; in wasm32 `i32` wraps natively.
- SIMD: none in this file. Hot loops (PrelinEval8, MatShaperEval16, FastEvaluateCurves) are scalar, per-pixel through 16-bit formatter callbacks; they could later be specialized (u8 -> u8 direct) but must stay bit-exact. The fast_float plugin (separate unit) re-implements some of these in float; not here.
- Threading: evaluators are `&self` immutable after construction -> `Send + Sync` friendly for rayon in lcms-std. Ensure `OptEval` is `Send + Sync` (use `Arc`, not `Rc`). Plugin `Optimizer` trait should require `Send + Sync`.
- Endianness: no bit tricks in this file other than `_cmsQuickFloor` (internal helper) - replace with real `floor`.
- Floating point determinism on wasm32: wasm f32/f64 ops are IEEE exact and deterministic (no x87 extended precision, no FMA unless explicitly used), matching an SSE2 C build compiled with `-ffp-contract=off`.

## 6. Proposed port units

Rust module: `lcms_core::opt` (maybe `opt/{mod,simple,prelin,resample,linearize,curves,matshaper,registry}.rs`).

| unit | functions | complexity | est C LOC | depends on |
|---|---|---|---|---|
| `opt_simple` (pre-optimization list ops) | `_RemoveElement`, `_Remove1Op`, `_Remove2Op`, `CloseEnoughFloat`, `isFloatMatrixIdentity`, `_MultiplyMatrix`, `PreOptimize` | simple (mechanical but fiddly list semantics; `_MultiplyMatrix` early-return quirk) -> rate **simple**, flagged in notes | 190 | Pipeline/Stage types (cmslut), `Mat3` (cmsmtrx) |
| `opt_evaluators_basic` (data structs + simple evaluators) | `Eval16nop1D`, `PrelinEval16`, `PrelinOpt16alloc`/free/dup, `CLUTEval16`, `Curves16Data` (`CurvesAlloc/Free/Dup`), `FastEvaluateCurves8/16`, `FastIdentity16`, `IsDegenerated`, `AllCurvesAreLinear`, `OptEval` enum | simple | 260 | cmsintrp `InterpParams`, cmsgamma `ToneCurve` |
| `opt_prelin8` (8-bit tetrahedral fixed point) | `PrelinOpt8alloc`, `Prelin8free/dup`, `PrelinEval8` | complex | 140 | cmsintrp (`InterpParams.opta/Domain/Table`), `_cmsToFixedDomain`, cmsgamma `eval_16` |
| `opt_resample_support` | `XFormSampler16`, `PatchLUT`, `WhitesAreEqual`, `FixWhiteMisalignment`, `SlopeLimiting` | complex (float equality, rounding, reverse curves, stage pattern retrieval) | 270 | cmslut (`PipelineEvalFloat/16`, `CheckAndRetrieveStages`, `StageSampleCLut16bit`), cmsgamma reverse, cmspcs endpoints, `opt_evaluators_basic` |
| `opt_resample` | `OptimizeByResampling` (incl. restore-on-error semantic) | complex | 170 | `opt_resample_support`, `opt_evaluators_basic` |
| `opt_linearize` | `OptimizeByComputingLinearization` | complex | 220 | `opt_prelin8`, `opt_resample_support`, `opt_evaluators_basic`, cmsgamma (`BuildTabulated16`, `ReverseEx`, monotonic) |
| `opt_join_curves` | `OptimizeByJoiningCurves` | complex (float ramp -> 16-bit tables; flag/format side-effects) | 125 | `opt_evaluators_basic` |
| `opt_matshaper` | `FreeMatShaper`, `DupMatShaper`, `MatShaperEval16`, `FillFirstShaper`, `FillSecondShaper`, `SetMatShaper`, `OptimizeMatrixShaper` | complex (1.14 fixed point, f32 table fill) | 300 | `opt_join_curves`, cmsgamma `eval_float`, cmsmtrx |
| `opt_registry` | `DupPluginOptimizationList`, `_cmsAllocOptimizationPluginChunk`, `_cmsRegisterOptimizationPlugin`, `Optimizer` trait, `_cmsOptimizePipeline`, default list | simple (control flow is short but order is load-bearing; keep in same unit as owner reviews) | 130 | all optimizers above, `PreOptimize` |

Suggested order: opt_simple -> opt_evaluators_basic -> opt_prelin8 -> opt_resample_support -> (opt_resample, opt_linearize, opt_join_curves, opt_matshaper in parallel) -> opt_registry.

Coupling note: `OptimizeMatrixShaper` calls `OptimizeByJoiningCurves`, so `opt_matshaper` depends on `opt_join_curves`. `OptimizeByResampling` and `OptimizeByComputingLinearization` both rely on `PrelinOpt16alloc` + `FixWhiteMisalignment` + `XFormSampler16`.

## 7. Suggested differential tests

Harness: link C lcms2 built with `-ffp-contract=off -O2`, drive both via a thin test shim (C: `cmsCreateTransform`, `cmsDoTransform`; Rust equivalent). Compare byte-exact outputs, plus optionally dump pipelines (stage types/params/CLUT contents) via `cmsPipelineGetPtrToFirstStage` for the C side.

1. **PreOptimize structural**: synthetic pipelines built from stage lists (Identity, XYZ2Lab/Lab2XYZ pairs in both orders, V2/V4 pairs, FloatPCS pairs, 2/3 adjacent matrices with/without offsets, identity-result matrices, odd nesting like `A B B' A'`, matrices with offsets mid-list that must abort `_MultiplyMatrix`). Compare resulting stage-type sequences, matrix coefficients (bit-exact f64) and return value.
2. **CloseEnoughFloat threshold**: matrices with off-diagonals of 9.9e-6, 1.0e-5, 1.00001e-5 and diagonal 1+/-1e-5.
3. **Full-range exhaustive PrelinEval8**: for sRGB->sRGB-ish RGB->RGB 8-bit transforms (matrix-less LUT profiles; e.g. built-in `cmsCreateLab4Profile`+RGB, and a CMYK/RGB LUT-based profile), run all 2^24 inputs (or a stride covering all 256 values per channel with random others) through `cmsDoTransform` with `INTENT_PERCEPTUAL` and `cmsFLAGS_*` default; compare bytes. Also compare the optimized 16-bit pipeline directly via `cmsPipelineEval16` on all `x*257` triples. Include grid sizes 17, 33, 49 and tables with extreme values (0/65535 steps) to exercise overflow wrap in `Rest`.
4. **PrelinOpt8alloc tables**: compare the 6 tables (X0,Y0,Z0,rx,ry,rz) via a test hook for several prelin curve types (linear, gamma 2.2, inverse gamma, sigmoid, tabulated non-monotone).
5. **MatShaper exhaustive**: sRGB<->AdobeRGB, sRGB->sRGB, ProPhoto, profiles with 3-stage and 4-stage (absolute colorimetric -> shaper-matrix-matrix-shaper) layouts, matrix with offsets, 8-bit in with 8-bit out and 16-bit out; exhaustive 256^3 inputs (16.7M, fast) compare outputs; also confirm `OutputFormat` gains `OPTIMIZED_SH(1)` only for 8-bit output, `dwFlags` gains NOCACHE, and PREMUL formats leave a plain pipeline (SetMatShaper returns FALSE ignored).
6. **FillFirst/SecondShaper table dumps**: compare all 256 and 16385 entries for gamma 1.0, 2.2, sRGB parametric type 4, tabulated 1024-point curves, curves producing y>131072 or negative, inverse curves (HDR-ish).
7. **JoiningCurves**: curves-only pipelines (device-link of gray/RGB with tabulated curves, linear->identity case, 8-bit vs 16-bit input) compare output for all 256 / sampled 65536 inputs per channel; verify the identity-fallback (`FastIdentity16`) and NOCACHE flag.
8. **ComputingLinearization**: RGB->RGB LUT profiles (e.g. test profiles in testbed) with 8-bit input and with 16-bit input + `cmsFLAGS_CLUT_PRE_LINEARIZATION`; degenerate cases (last-stage curve with many zeros, non-monotonic ramps); compare the intermediate `Trans` curves (dump via `cmsPipelineGetPtrToFirstStage` of the optimized LUT -> the Trans curves 4096 entries) and final transform output for 3D random sample (1M points) plus all-gray ramp; check SlopeLimiting on ascending & descending curves.
9. **Resampling**: forced `cmsFLAGS_FORCE_CLUT`, CMYK->Lab, Lab->CMYK, RGB->CMYK, 1-channel gray, empty pipeline (2 grid points), Lab16 input rejection, flags `HIGHRESPRECALC/LOWRESPRECALC/gridpoint specified in flags`, `CLUT_PRE_LINEARIZATION`/`POST_LINEARIZATION`; compare resulting CLUT tables (all u16 entries) via dumping the stage and output pixels.
10. **White fixup**: profile pairs with scum dots (white not mapping to white: construct CLUT with perturbed white node), 1/3/4 channel, with pre/post curves (reverse curve path), absolute colorimetric (no fixup), `NOWHITEONWHITEFIXUP`; compare CLUT contents at the white node and `WhitesAreEqual` with differences around 0xf000 boundary (0xf000 vs 0xf001).
11. **Float and premultiplied formats**: verify optimizers are skipped for TYPE_*_FLT/DBL (all four return FALSE; pipeline retained), planar RGB for linearization, `T_PREMUL`.
12. **Dispatch order** (`_cmsOptimizePipeline`): NamedColor pipeline -> FALSE; `NOOPTIMIZE`; pipeline emptied by PreOptimize -> identity eval; plugin optimizers registered (two plugins, ordering most-recent-first; plugin returns TRUE stops chain); `AnySuccess` return when only PreOptimize succeeded.
13. **Quick-saturate / rounding micro-tests**: `_cmsQuickSaturateWord` on boundary values (-0.5, -0.4999999, 0, 0.5, 65534.5, 65535.0-1ulp, 65535.5, NaN, inf), `FROM_16_TO_8` all 65536 inputs, `_cmsToFixedDomain` for all 0..(65535*65535) sampled around multiples of 0xffff.
14. **Random-pipeline fuzz**: generate random pipelines of {curves, matrix, CLUT, Lab/XYZ conversions} through `cmsPipelineAlloc` and compare `_cmsOptimizePipeline` results (stage list + evaluation over random inputs) between C and Rust.

## Open issues / quirks to preserve or decide

- Several return values are ignored in C (`SetMatShaper`, `OptimizeByJoiningCurves` call in `OptimizeMatrixShaper`, `FixWhiteMisalignment`/`PatchLUT` in resampling). Preserve exactly; do not "fix" or output will diverge.
- `_MultiplyMatrix` returns FALSE as soon as a matrix pair with offset/non-3x3 is met, discarding earlier AnyOpt (pipeline is still modified in place). `PreOptimize` therefore may report fewer changes than done; `_cmsOptimizePipeline` return value depends on this, but only when later optimizers fail.
- Pre/post linearization stage re-insertion on error in `OptimizeByResampling` must restore the exact original stage order.
- `OptimizeByComputingLinearization` indexes `Out[t]` by input channel index (RGB only so same count).
- Shared evaluator pointers into stage-owned interpolation params; PatchLUT mutates the CLUT table after the evaluator is installed (see section 3).
- `_cmsOptimizePipeline` is `CMSEXPORT`; with no C ABI it becomes a normal `pub fn` on a `TransformBuilder`/`Context`.
- The optimizer may mutate `InputFormat/OutputFormat/dwFlags`, so the signature must take `&mut`.
