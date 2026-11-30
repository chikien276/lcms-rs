# Porting spec: cmsgamma (src/cmsgamma.c, 1514 lines)

## 1. Overview and role

`cmsgamma.c` implements `cmsToneCurve`, the 1-D curve object used throughout lcms2: ICC `curv`/`para` tags, per-channel
linearization stages in pipelines (`cmsStageAllocToneCurves`), matrix-shaper profiles, gamma estimation, and curve
joining/reversal used by the profile builders and the optimizers.

A tone curve has two parallel representations:

1. **Float description**: `nSegments` segments, each covering `x0 < x <= x1`. A segment is either parametric
   (`Type != 0`, up to 10 f64 `Params`, evaluated by a function) or sampled (`Type == 0`, `nGridPoints` f32 samples
   linearly interpolated). Evaluated in f64/f32 by `cmsEvalToneCurveFloat`.
2. **16-bit table** `Table16[nEntries]` (+ `InterpParams`): a 16-bit approximation of the whole curve (4096 entries; 2 if
   gamma ~ 1.0). Used by `cmsEvalToneCurve16` (1-D linear interpolation in `cmsintrp.c`) and by 8/16-bit transform
   optimizers. A curve with `nSegments == 0` is a pure 16-bit table curve (e.g. from `curv` tags).

Parametric types: 1..8 (ICC-ish), 108 (S-shaped), 109 (sigmoid); negative = analytic inverse. Plugins may add types
(plugin chain is searched first, then the built-in `DefaultCurves`).

Also contains: table reversal (`cmsReverseToneCurveEx`), join, Eilers smoothing (`smooth2`, `cmsSmoothToneCurve`),
linearity/monotonic/descending predicates, gamma estimation (least squares), and the plugin registry for parametric
curves (`_cmsRegisterParametricCurvesPlugin`, per-context chunk dup/alloc).

Depends on `cmsintrp.c` (`_cmsComputeInterpParams`, `_cmsFreeInterpParams`, `Lerp16`, `LerpFloat`), `cmslut.c`
(`_cmsQuantizeVal`), `lcms2_internal.h` (`_cmsQuickSaturateWord`, `_cmsQuickFloor*`, `MATRIX_DET_TOLERANCE`),
`cmserr.c`, `cmsplugin.c` (context chunks).

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsParametricCurvesCollection` / `DefaultCurves` | static data | 45-67 | registry entry: types, param counts, evaluator | simple | Table: ids `{1,2,3,4,5,6,7,8,108,109}`, param counts `{1,3,4,5,7,4,5,5,1,1}` |
| `DupPluginCurvesList` | static | 70-103 | clone plugin list into new ctx | simple | Replace by `Clone` of `Vec`/`Arc` list; keep ORDER. Note bug: on alloc failure returns without setting chunk |
| `_cmsAllocCurvesPluginChunk` | exported (internal) | 106-120 | init/dup context chunk | simple | Becomes `CurvesPluginChunk::default()` / `clone()` |
| `_cmsCurvesPluginChunk` | global | 124 | default chunk | simple | drop; part of Context |
| `_cmsRegisterParametricCurvesPlugin` | exported (internal) | 127-160 | register new collection; `Data==NULL` clears | simple | Prepend to list (new plugins searched first). Clamp nFunctions to 20. Becomes `register_parametric_curves(Box<dyn ParametricCurveEvaluator>, &[(i32 type, u32 nparams)])` |
| `IsInSet` | static | 165-173 | find `abs(Type)` in collection | simple | |
| `GetParametricCurveByType` | static | 178-207 | lookup plugin chain then defaults | simple | Returns `(&Collection, idx)`; defaults last |
| `AllocateToneCurveStruct` | static | 213-313 | central ctor: validates, allocs, copies segments/table, builds interp params, resolves evaluators | complex | See section 3. Error limits: nEntries > 32760 -> error; (0,0) -> error. Segment copy semantics subtle (SampledPoints deep-copied only for Type 0) |
| `sigmoid_base`, `inverted_sigmoid_base`, `sigmoid_factory`, `inverse_sigmoid_factory` | static inline | 317-339 | sigmoid math (type 109) | complex | f64 exp/log; exact expression order matters |
| `DefaultEvalParametricFn` | static | 344-720 | evaluates parametric types +-1..8, +-108, +-109 | complex | Libm-dependent pow/log/log10/exp; branch structure must be reproduced verbatim (section 4) |
| `EvalSegmentedFn` | static | 725-765 | evaluate float curve at R | complex | f32/f64 mixing; reverse segment scan; inf clamp |
| `cmsGetToneCurveEstimatedTableEntries` | exported | 768 | getter nEntries | simple | |
| `cmsGetToneCurveEstimatedTable` | exported | 774 | getter Table16 | simple | `&[u16]` |
| `cmsBuildTabulatedToneCurve16` | exported | 783 | 16-bit-only curve | simple | `Values` may be None -> zero table |
| `EntriesByGamma` | static | 789 | 2 vs 4096 entries | simple | `|g-1|<0.001` |
| `cmsBuildSegmentedToneCurve` | exported | 797 | build from segments + fill Table16 | complex | Table fill uses `_cmsQuickSaturateWord(Val*65535.0)` |
| `cmsBuildTabulatedToneCurveFloat` | exported | 832 | float table -> 3-segment curve | complex | Seg layout, f32 constants, params left uninitialised for unused slots |
| `cmsBuildParametricToneCurve` | exported | 880 | single-segment parametric curve | simple | Copies only `ParameterCount[pos]` params; rest zero |
| `cmsBuildGamma` | exported | 909 | type-1 curve | simple | |
| `cmsFreeToneCurve` / `cmsFreeToneCurveTriple` | exported | 916/954 | free | simple | `Drop`; Triple -> `[Option<ToneCurve>;3]` take |
| `cmsDupToneCurve` | exported | 968 | clone | simple | `#[derive(Clone)]` semantic equivalent, but must reproduce: Table16 copied as-is, segments re-resolved |
| `cmsJoinToneCurve` | exported | 980 | `Y^-1(X(t))` | complex | f32 loops; f32 division `(f32)i/(f32)(n-1)` |
| `GetInterval` | static | 1023 | find table interval containing y (non-monotonic safe) | complex | Scan direction depends on overall asc/desc; int compare of f64 `In` against ints |
| `cmsReverseToneCurveEx` | exported | 1070 | analytic or sampled reversal | complex | Stale `a,b` carry-over; see section 4 |
| `cmsReverseToneCurve` | exported | 1137 | reverse with 4096 samples | simple | |
| `smooth2` | static | 1154 | Eilers 2nd-difference smoother, **f32 arithmetic**, 1-based arrays | complex | Float32 op ordering must be exact |
| `cmsSmoothToneCurve` | exported | 1213 | smoothing + sanity checks | complex | Note error-status semantics with negative lambda (`notCheck`) |
| `cmsIsToneCurveLinear` | exported | 1329 | 12-bit linear test (tol 0x0f) | simple | uses `_cmsQuantizeVal` |
| `cmsIsToneCurveMonotonic` | exported | 1347 | monotonic with ripple 2 | simple | `Table16[i]-last` is int arithmetic |
| `cmsIsToneCurveDescending` | exported | 1393 | `T[0] > T[n-1]` | simple | panics/UB if nEntries==0 (cannot happen) |
| `cmsIsToneCurveMultisegment` | exported | 1402 | nSegments>1 | simple | |
| `cmsGetToneCurveParametricType` | exported | 1409 | type if 1 segment else 0 | simple | |
| `cmsEvalToneCurveFloat` | exported | 1418 | eval f32 | complex | 16-bit-only path vs segmented path |
| `cmsEvalToneCurve16` | exported | 1437 | eval via Lerp16 | simple | delegates to interp unit |
| `cmsEstimateGamma` | exported | 1465 | least-squares gamma | complex | f64 accumulation order, f32 cast of x |
| `cmsGetToneCurveSegment` | exported | 1507 | segment accessor | simple | `Option<&CurveSegment>` |

Total ~38 functions (incl. 4 inline sigmoid helpers and data/registry glue); 29 are `CMSEXPORT`-style public/internal API.

## 3. Data structures -> Rust

### cmsCurveSegment (public, lcms2.h)
```c
typedef struct { cmsFloat32Number x0, x1; cmsInt32Number Type; cmsFloat64Number Params[10];
                 cmsUInt32Number nGridPoints; cmsFloat32Number* SampledPoints; } cmsCurveSegment;
```
Rust: keep `x0,x1: f32`, but model the kind as an enum:
```rust
pub enum SegmentKind { Parametric { type_id: i32, params: [f64;10] }, Sampled { points: Vec<f32> } }
pub struct CurveSegment { pub x0: f32, pub x1: f32, pub kind: SegmentKind }
```
`nGridPoints` == `points.len()`. Note C semantics: Type 0 with `SampledPoints == NULL` is permitted by the struct copy
(table pointer NULL; interp with NULL table would crash on eval). Rust: make `points` mandatory non-empty (error otherwise).
Public `Type` getter (`cmsGetToneCurveParametricType`) returns 0 for sampled.

### cmsToneCurve
```c
InterpParams; nSegments; Segments*; SegInterp**; Evals*; nEntries; Table16*;
```
Rust:
```rust
pub struct ToneCurve {
    segments: Vec<CurveSegment>,          // empty => 16-bit-only curve
    seg_interp: Vec<Option<InterpParamsF32>>, // per segment, Some only for Sampled (1-D, n=grid points); or compute on the fly
    evals: Vec<Option<Arc<dyn ParametricEvaluator>>>, // per segment; resolved at construction
    table16: Vec<u16>,                    // nEntries = len
    interp16: InterpParams16,             // 1-in/1-out, borrowing/owning the table (prefer index-based Lerp16 fn taking &[u16])
}
```
Ownership: curve exclusively owns everything; no ContextID pointer stored beyond a handle/`Arc<Context>` clone (needed because
dup/reverse/analytic-lookup consult the context's plugin list; `cmsFreeToneCurve` fetches ContextID via `InterpParams->ContextID`).
Recommend `ToneCurve` holds `Arc<CurvesRegistry>` (snapshot of plugin chain at construction) or a `&Context` param on constructors.
C quirk to NOT carry over: `EvalSegmentedFn` mutates `SegInterp[i]->Table` on every call (`g->SegInterp[i]->Table = SampledPoints; // TODO clean`). In Rust,
the sampled-segment interpolation should be a pure function `lerp_float_1d(points:&[f32], r1:f32)->f32` (no mutation, `&self` eval, Sync-safe).
Likewise `Table16` aliasing by `InterpParams->Table`: do Lerp16 as function over `&self.table16` (nEntries>=1; Domain[0]=nEntries-1).

### Parametric evaluators (function pointer -> trait)
```c
typedef cmsFloat64Number (*cmsParametricCurveEvaluator)(cmsInt32Number Type, const cmsFloat64Number Params[10], cmsFloat64Number R);
```
```rust
pub trait ParametricCurveEvaluator: Send + Sync { fn eval(&self, type_id: i32, params: &[f64;10], r: f64) -> f64; }
pub struct ParametricCurvesCollection { types: Vec<i32>, param_counts: Vec<u32>, evaluator: Arc<dyn ParametricCurveEvaluator> } // <=20 entries
struct DefaultEvaluator; // built-in; implemented as free fn `default_eval_parametric(type_id, params, r)`
```
Linked list `Next` -> `Vec<Arc<Collection>>` ordered newest-first; defaults checked last. Per-segment `Evals[i]` is the resolved evaluator
(note: if a type is not found, `Evals[i]` stays NULL (calloc) and a later eval would crash. Rust: return Err at construction? C does NOT fail
construction; to stay compatible but safe, store `None` and make eval return MINUS_INF/0, or reject at build. Recommend: reject (`Err(UnknownExtension)`) for build from public API since only
reachable with bad Type; document divergence). `cmsDupToneCurve` can re-resolve so a plugin removed in between yields None.

### Plugin chunk / context
`_cmsCurvesPluginChunkType { ParametricCurves* }` -> field in lcms-core `Context`: `curves_plugins: Vec<Arc<ParametricCurvesCollection>>`.
Memory pool dup disappears. `_cmsRegisterParametricCurvesPlugin(Data==NULL)` => `clear_parametric_curves()`.

### Errors
`cmsSignalError` -> `Result<_, CmsError>`; kinds used: `Range` (too many entries, no segments/table, smoothing failures),
`UnknownExtension` (invalid parametric type). Functions returning NULL become `Option`/`Result`. `cmsSmoothToneCurve` returns bool;
keep `Result<(), CmsError>` but preserve the success/fail semantic (including `notCheck` returning success after a "failed" check).

## 4. Numeric fidelity notes

General: all code is IEEE double except where noted f32. Use `f64::powf`, `ln`, `log10`, `exp`, `sqrt`. **Bit-exactness depends on libm**: Rust's
`f64::powf` calls the platform libm (`pow`) in std, and on wasm32 / no_std it comes from compiler-builtins/`libm` crate, which may differ from glibc/macOS libm by 1 ulp. For
differential testing against the C build use the same libm where possible (`libm` crate is a port of musl; C reference run with musl or tolerance of 1 ulp on parametric
values, then 0 diff after `_cmsQuickSaturateWord` rounding in 99.99% cases). Decide a single policy up-front: use `libm` crate on all targets for determinism between native and wasm, and run diff tests against a C build
that is linked to musl (or accept <=1 LSB on Table16). Never replace `pow(x,2.0)` etc. with multiplications.

### 4.1 `_cmsQuickSaturateWord` / `_cmsQuickFloor` (used for ALL table16 generation)
```c
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d) {
    d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d); }
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d) { return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
cmsINLINE int _cmsQuickFloor(cmsFloat64Number val) {
    const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5
    union { cmsFloat64Number val; int halves[2]; } temp;
    temp.val = val + _lcms_double2fixmagic;
    return temp.halves[0] >> 16;   // little endian; arithmetic shift of the low 32 bits
}
```
This is **not** `floor()`: the magic-number add rounds to the nearest multiple of 2^-16 first (round-half-even), so values within 2^-17 below an integer are rounded UP to that integer. The Rust port
MUST replicate it exactly: `let bits = (val + MAGIC).to_bits(); ((bits as u32) as i32) >> 16`, then `(x as u16).wrapping_add(32767)` -- note the C cast `(cmsUInt16Number)int` truncates to 16 bits then `+ 32767U` promotes to
unsigned int and the result is truncated again on return to u16 (so use wrapping u16 arithmetic). Another unit (cmspcs/internal helpers) will own this; cmsgamma depends on it. NaN input: `d+0.5` NaN, comparisons false, falls to
QuickFloor of NaN -> deterministic bit-pattern from the add (NaN bits low 32 -> 0 for canonical qNaN 0x7ff8... low word=0 => `0>>16=0` => result 32767). Reproduce naturally by using the same bit trick (do not add NaN guards) so NaN cases match C on x86/arm64 (note: sign/payload of NaN can differ across targets; avoid asserting on NaN cases).

`_cmsQuantizeVal(i, n)` (cmslut.c): `x = (f64)i*65535./(f64)(n-1); return _cmsQuickSaturateWord(x);` (used by `cmsIsToneCurveLinear`).

### 4.2 Evaluation order & domain tests (`EvalSegmentedFn`)
```c
for (i = (int) g->nSegments - 1; i >= 0; --i) {
    if ((R > g->Segments[i].x0) && (R <= g->Segments[i].x1)) {     // f32 x0/x1 promoted to f64
        if (g->Segments[i].Type == 0) {
            cmsFloat32Number R1 = (cmsFloat32Number)(R - g->Segments[i].x0) / (g->Segments[i].x1 - g->Segments[i].x0);
            g->SegInterp[i]->Table = g->Segments[i].SampledPoints;
            g->SegInterp[i]->Interpolation.LerpFloat(&R1, &Out32, g->SegInterp[i]);
            Out = (cmsFloat64Number) Out32;
        } else Out = g->Evals[i](g->Segments[i].Type, g->Segments[i].Params, R);
        if (isinf(Out)) return PLUS_INF; else { if (isinf(-Out)) return MINUS_INF; }
        return Out;
    }
}
return MINUS_INF;
```
- Segments scanned from LAST to FIRST; first match wins (boundaries x1 belong to the lower segment because domain is `(x0, x1]`, so `R == x0` of segment i falls into segment i-1 -- and R below the first segment's x0, or NaN, gives MINUS_INF).
- `R - x0` is f64 (x0 promoted), CAST to f32, then divided by `(x1 - x0)` which is computed in **f32** (both f32); f32/f32 division in f32. Reproduce: `let r1 = ((r - x0 as f64) as f32) / (x1 - x0);`. (Assumes C compiled with FLT_EVAL_METHOD 0 / SSE; x87 builds would differ -- ignore.)
- `Out` inf mapping: +-inf -> +-1E22F (f32 constants: `MINUS_INF = -1E22F`, `PLUS_INF = 1E22F`, which as f64 is exactly `1e22f32 as f64`, NOT `1e22` f64). NaN passes through unchanged.
- Sampled segments: `Out32` from `Eval1InputFloat` (cmsintrp.c, f32): `val2 = fclamp(v) * Domain[0]; cell0=floor; cell1=ceil; rest = val2-cell0; y0=Table[cell0]; y1=Table[cell1]; Output = y0 + (y1-y0)*rest` all in f32 -- owned by the interpolation unit; this unit must call the identical routine (nGridPoints=Domain+1; `Domain[0] = nGridPoints-1`). Edge `nGridPoints==1` gives Domain 0.
- `cmsEvalToneCurveFloat`: `(cmsFloat32Number) EvalSegmentedFn(Curve, v)` where v is f32 promoted to f64. For 16-bit-only curves (nSegments==0):
```c
In = (cmsUInt16Number) _cmsQuickSaturateWord(v * 65535.0);   // v*65535.0 is f64
Out = cmsEvalToneCurve16(Curve, In);
return (cmsFloat32Number) (Out / 65535.0);                    // f64 division then cast to f32
```

### 4.3 Table16 construction (`cmsBuildSegmentedToneCurve`)
```c
R   = (cmsFloat64Number) i / (nGridPoints-1);          // nGridPoints is u32; i u32 -> f64 division
Val = EvalSegmentedFn(g, R);
g->Table16[i] = _cmsQuickSaturateWord(Val * 65535.0);
```
`nGridPoints = 4096` default; if `nSegments==1 && Segments[0].Type==1` then `EntriesByGamma(Params[0])` => `fabs(Gamma-1.0) < 0.001 ? 2 : 4096`.
Note R=0 is in the FIRST segment domain only if x0<0 (parametric segments use x0=-1E22F so OK; for `cmsBuildSegmentedToneCurve` with user segment x0=0 first, R=0 gives MINUS_INF -> saturates 0).

### 4.4 Parametric functions (`DefaultEvalParametricFn`)
Port **verbatim**, preserving every branch and tolerance (`MATRIX_DET_TOLERANCE = 0.0001`). Key subtleties:
- `abs(Type) == FunctionTypes[i]` in `IsInSet` uses C `abs` on int; `i32::wrapping_abs` / use `unsigned_abs` (INT_MIN UB in C; irrelevant).
- Type 1: `R<0` -> `if fabs(Params[0]-1.0) < TOL { Val=R } else { Val=0 }`, else `pow(R, Params[0])`. Type -1: negative R same; else `fabs(P0)<TOL ? PLUS_INF : pow(R, 1/P0)` (PLUS_INF here is the f32 constant promoted).
- Type 2/-2/3/-3/4/-4/5/-5/6/-6/7/-7/8/-8/108/-108/109/-109 as in lines 384-712. Pay attention to: type 3 `disc<0 -> disc=0`; type -4 `e = P1*P4+P2; disc = (e<0)?0:pow(e,P0)`;
  type 6: `if (Params[0] == 1.0) Val = e + Params[3]` exact float compare (no clamp), else `e<0 ? P3 : pow(e,P0)+P3`; type 7: `e = P2*pow(R,P0)+P3; e<=0 ? P4 : P1*log10(e)+P4`; type 8: `P0*pow(P1, P2*R+P3)+P4`;
  type -7: `pow((pow(10.0,(R-P4)/P1)-P3)/P2, 1.0/P0)`; type -8: `(log(disc/P0)/log(P1) - P3)/P2` (two separate `log` calls, NOT `log_b`); type 108: `pow(1.0 - pow(1 - R, 1/P0), 1/P0)`; -108: `1 - pow(1 - pow(R,P0), P0)`.
  `1/Params[0]` and `1.0/Params[0]` are both f64 reciprocal: identical.
- `default:` returns 0 (note: returns before the post-switch `return Val`).
- NaN behaviours: `pow` of negative base with fractional exponent gives NaN; those propagate through `EvalSegmentedFn` (not inf) and `_cmsQuickSaturateWord(NaN)` (see 4.1). Do not "fix".
- Sigmoid:
```c
double sigmoid_base(double k, double t)         { return (1.0 / (1.0 + exp(-k * t))) - 0.5; }
double inverted_sigmoid_base(double k, double t){ return -log((1.0 / (t + 0.5)) - 1.0) / k; }
double sigmoid_factory(double k, double t)      { double correction = 0.5 / sigmoid_base(k, 1);  return correction * sigmoid_base(k, 2.0 * t - 1.0) + 0.5; }
double inverse_sigmoid_factory(double k, double t){ double correction = 0.5 / sigmoid_base(k, 1);
                                                   return (inverted_sigmoid_base(k, (t - 0.5) / correction) + 1.0) / 2.0; }
```
  Beware contraction: Rust never auto-fuses mul-add, but the C build might (-ffp-contract on arm64/clang default `on` for GCC `fast`). Build the C reference with `-ffp-contract=off` for differential tests. Do not use `mul_add` in Rust.

### 4.5 `cmsBuildTabulatedToneCurveFloat`
Segments: `[-1E22F, 0] Type 6 {1,0,0,values[0],0}`, `[0, 1.0] Type 0 grid=nEntries (points = values)`, `[1.0, +1E22F] Type 6 {1,0,0,values[n-1],0}`.
Because P0==1.0 type 6 returns `e + P3 = (0*R+0)+P3` -- with `R` huge/finite gives `P3` exactly (0*R = +-0; +-0+0+P3 = P3; for P3 = -0.0 sign nuance irrelevant). `values[i]` f32 -> f64 promotion for Params.
The table16 is then computed through 4.3 with 4096 entries (`nSegments=3`, not 1 so no EntriesByGamma). Returns NULL if `nEntries==0 || values==NULL`. The input `values` is deep-copied by AllocateToneCurveStruct (`_cmsDupMem`).
Note R=1.0 -> falls in segment[1] (x1 inclusive) with R1 = (f32)1.0/(1.0) = 1.0; R=0.0 -> segment 0 (const values[0]); both consistent with the table ends.

### 4.6 `cmsReverseToneCurveEx` (tabulated path)
```c
Ascending = !cmsIsToneCurveDescending(InCurve);
for (i=0; i < (int) nResultSamples; i++) {
    y = (cmsFloat64Number) i * 65535.0 / (nResultSamples - 1);       // (f64 i)*65535.0 first, then / (f64)(u32 n-1)
    j = GetInterval(y, InCurve->Table16, InCurve->InterpParams);
    if (j >= 0) {
        x1 = InCurve->Table16[j];  x2 = InCurve->Table16[j+1];
        y1 = (cmsFloat64Number) (j * 65535.0) / (InCurve->nEntries - 1);
        y2 = (cmsFloat64Number) ((j+1) * 65535.0 ) / (InCurve->nEntries - 1);
        if (x1 == x2) { out->Table16[i] = _cmsQuickSaturateWord(Ascending ? y2 : y1); continue; }
        else { a = (y2 - y1) / (x2 - x1);  b = y2 - a * x2; }
    }
    out->Table16[i] = _cmsQuickSaturateWord(a* y + b);
}
```
- **Stale state**: `a`, `b` are declared outside the loop (init 0) and are REUSED when `GetInterval` returns -1 (y outside the table's range) -- and also when `x1 == x2` path `continue`s without updating. Port must keep `a`/`b` as loop-carried mutable variables.
- `(j * 65535.0)`: `j` is int promoted to f64 (j*65535.0 is f64 mul). `nEntries-1` u32 -> f64.
- `nResultSamples == 1` divides by zero: `i*65535.0/0` => NaN for i=0 (0*65535/0). Keep f64 semantics (no integer division panic): compute `(n-1) as f64`. nResultSamples==0 -> allocation error (0,0) -> NULL.
- Analytic path first: `nSegments==1 && Segments[0].Type > 0 && GetParametricCurveByType(Type)!=NULL` => `cmsBuildParametricToneCurve(-Type, Segments[0].Params)`; `nResultSamples` is ignored in this case. The new curve copies only `ParameterCount[pos]` params (pos found with `abs(type)`), and uses the inverse evaluator (negative type) through the same collection (plugins must handle negative types or evaluator returns whatever it returns).
- `GetInterval`: `if (p->Domain[0] < 1) return -1;` `if (LutTable[0] < LutTable[Domain[0]])` ascending scan from i=Domain[0]-1 DOWN to 0; else scan i=0 UP. `y0,y1` are `int` from u16; `In` is f64 compared with int -> f64 comparison. Inclusive both ends. Must reproduce direction (selects which of multiple matching intervals is chosen for flat/non-monotonic tables).

### 4.7 `cmsJoinToneCurve`
```c
t = (cmsFloat32Number) i / (cmsFloat32Number)(nResultingPoints-1);   // f32 division (u32->f32 conversions)
x = cmsEvalToneCurveFloat(X,  t);
Res[i] = cmsEvalToneCurveFloat(Yreversed, x);
```
`Yreversed = cmsReverseToneCurveEx(nResultingPoints, Y)`; result `cmsBuildTabulatedToneCurveFloat(nResultingPoints, Res)`. `(f32)(u32 n-1)` conversion rounds to f32 for n-1 > 2^24 (irrelevant but use `as f32`). Context used is the ContextID param (not X's).

### 4.8 `smooth2` / `cmsSmoothToneCurve` (f32!)
All of `w,y,z,c,d,e`, and `lambda` are `cmsFloat32Number`; integer constants (`2`, `5`, `4`, `6`) promote to f32; so every expression is f32 arithmetic with the exact association/ordering shown, e.g.
```c
d[1] = w[1] + lambda;  c[1] = -2 * lambda / d[1];  e[1] = lambda /d[1];  z[1] = w[1] * y[1];
d[2] = w[2] + 5 * lambda - d[1] * c[1] *  c[1];    c[2] = (-4 * lambda - d[1] * c[1] * e[1]) / d[2];
...
d[i]= w[i] + 6 * lambda - c[i1] * c[i1] * d[i1] - e[i2] * e[i2] * d[i2];
```
`c,d,e` are 4097-element zeroed arrays (1-based indexing, so valid m<=4096; `nItems < MAX_NODES_IN_CURVE(4097)` enforced by caller; the arrays are indexed up to m). Port with 1-based `Vec<f32>` of len `m+2` (or 4097) -- keep one-based indices to avoid off-by-one. Early out: `m < 4 || lambda < MATRIX_DET_TOLERANCE` -> FALSE (compare f32 vs f64 0.0001 -> promote f32 to f64; `lambda` is f32 here).
`cmsSmoothToneCurve`: `lambda` f64 -> cast `(cmsFloat32Number)lambda` AFTER sign handling. `w[i+1]=1.0`, `y[i+1]=(f32)Table16[i]`. Post checks (iterate `i=nItems..2`): `z[i]==0.` zero count; `z[i] >= 65535.` pole count; `z[i] < z[i-1]` -> non-monotonic -> `SuccessStatus = notCheck; break`. Then `Zeros > nItems/3` and `Poles > nItems/3` (integer division). Only if `SuccessStatus` is still TRUE, write `Table16[i] = _cmsQuickSaturateWord(z[i+1])` (f32 -> f64 promotion).
Important quirk: with negative lambda (`notCheck=TRUE`) a failed sanity check sets `SuccessStatus = TRUE` and **skips** the write? -- No: `SuccessStatus = notCheck` is TRUE, so the write at the end DOES happen even though the check "failed" (smoothed data is applied). Reproduce exactly. If curve is linear (`cmsIsToneCurveLinear`) nothing happens and TRUE is returned. When `Tab == NULL || InterpParams == NULL` -> FALSE without error. Also the smoothing mutates `Table16` in place (the InterpParams point to the same table -- in Rust the Lerp16 reads `self.table16`, so mutation is automatically visible; SegInterp/Segments float description is NOT updated, so after smoothing the two representations diverge, same as C).

### 4.9 `cmsEstimateGamma`
```c
for (i=1; i < (MAX_NODES_IN_CURVE-1); i++) {             // i = 1..4095
    x = (cmsFloat64Number) i / (MAX_NODES_IN_CURVE-1);   // /4096 (int const promoted)
    y = (cmsFloat64Number) cmsEvalToneCurveFloat(t, (cmsFloat32Number) x);   // x rounded to f32 BEFORE eval
    if (y > 0. && y < 1. && x > 0.07) { gamma = log(y) / log(x); sum += gamma; sum2 += gamma*gamma; n++; }
}
if (n <= 1) return -1.0;
Std = sqrt((n * sum2 - sum * sum) / (n*(n-1)));
if (Std > Precision) return -1.0;
return (sum / n);
```
Sequential accumulation order (no pairwise/SIMD summation). `x` is the f64 used for log(x) (not the f32-rounded one).

### 4.10 Predicates
- `cmsIsToneCurveLinear`: `diff = abs((int)Table16[i] - (int)_cmsQuantizeVal(i, nEntries)); if (diff > 0x0f) return FALSE;` (note passes `i` as f64 in `_cmsQuantizeVal(cmsFloat64Number i, ...)`).
- `cmsIsToneCurveMonotonic`: `n<2 -> TRUE`; descending: forward scan with `Table16[i] - last > 2` (int arithmetic) else `last = Table16[i]`; ascending: scan from `n-2` down to 0 using `last = Table16[n-1]`. Replicate asymmetry (ripple tolerance 2 and `last` update only on success).
- `cmsIsToneCurveDescending`: strict `Table16[0] > Table16[n-1]`.

### 4.11 `AllocateToneCurveStruct`
- Limits: `nEntries > 32760` -> error; `nEntries==0 && nSegments==0` -> error.
- `Table16` zero-init, copied from `Values` if provided (len must be >= nEntries; Rust: take `Option<&[u16]>` and check length).
- `InterpParams = _cmsComputeInterpParams(nEntries, 1,1, Table16, CMS_LERP_FLAGS_16BITS)`; if `nEntries==0` (pure-segment... can't be via public API except `cmsDupToneCurve` of an inverse-only curve) this likely fails -> NULL.
- For each segment: if `Type==0` compute float interp params (nGridPoints,1,1,NULL,FLOAT); copy struct; `SampledPoints` deep-copied only when `Type==0 && SampledPoints!=NULL` else forced NULL; evaluator resolved by `GetParametricCurveByType(ContextID, Segments[i].Type)` (for Type 0 this returns NULL; `Evals[i]` stays NULL). Note: for Type 0, `abs(0)` isn't in any collection (unless a plugin registers type 0 -- ignore).
- `cmsDupToneCurve` passes `In->Segments` and `In->Table16`; because Segments are copied incl. nGridPoints/SampledPoints, Dup of a pure 16-bit curve has `nSegments=0, Segments=NULL`.

## 5. wasm32 / no_std concerns

- `no_std + alloc`: need `Vec`, `Arc`/`Rc` (alloc). Use `libm` crate (or `core::f64` intrinsics via `libm`) for `pow, exp, log, log10, sqrt, fabs`; `f64::powf/ln/log10/exp` are not in `core` -> must go through `libm` on no_std. In `std` builds Rust calls system libm (differs from libm crate!). **Decision needed**: route everything through a single `math` module (`fn pow(f64,f64)`, `ln`, `log10`, `exp`) with a cargo feature selecting `libm` vs `std`; the wasm build must use `libm` (wasm32-unknown-unknown has no system libm; std's powf on wasm32 uses compiler-builtins/libm anyway).
- Bit-exactness vs the C library (glibc/macOS libm) is only approximate for transcendental functions; acceptable error budget: <=1 LSB of u16 on `Table16`, exact on integer logic/predicates. Prefer testing against a C build with musl or comparing to f64 within 1 ulp then to u16 outputs.
- No file I/O, threads, SIMD, time. Global mutable state: `DefaultCurves` is immutable static (use `const`/`static`), `_cmsCurvesPluginChunk` mutable global -> move into `Context` (no `static mut`). The `static _cmsCurvesPluginChunkType CurvesPluginChunk` local is just an empty template.
- `EvalSegmentedFn` writes through a `const` curve (`SegInterp[i]->Table = ...`): thread-unsafe in C; the Rust version is pure and `Sync`.
- Large temporary allocations: `smooth2` allocates 3 x 4097 f32; `cmsSmoothToneCurve` 3 x (n+1) f32 -- fine for wasm; allocation failure paths -> use `try_reserve` only if desired, otherwise ignore (Rust aborts/panics on OOM; C returned error). Document divergence.
- Integer widths: `size_t` not used; `int` is 32-bit -- same on wasm32. `cmsUInt32Number nEntries-1` underflow when nEntries==0 (C wraps); use `wrapping_sub`/guard.
- Endianness of the `_cmsQuickFloor` union: wasm is little-endian; the port should hard-code the LE variant (`halves[0]`) via bit extraction on `u64` (`as u32`) which is endian-independent.
- Float32 consistency: wasm f32 ops are IEEE; Rust won't use extended precision. Must not enable `fast-math`-like transforms.

## 6. Proposed port units

All in module `lcms_core::gamma` (`gamma/mod.rs` with submodules).

### Unit G1: `gamma::parametric` (COMPLEX, ~330 C lines)
Functions: `DefaultEvalParametricFn`, `sigmoid_base`, `inverted_sigmoid_base`, `sigmoid_factory`, `inverse_sigmoid_factory`, `IsInSet`,
`GetParametricCurveByType`, `DefaultCurves` table, `ParametricCurveEvaluator` trait, `ParametricCurvesCollection`, `_cmsRegisterParametricCurvesPlugin`,
`DupPluginCurvesList`/`_cmsAllocCurvesPluginChunk` (reduce to `Clone`), `MINUS_INF/PLUS_INF` consts, math shim (`pow/log/log10/exp`).
Depends on: Context (plugin chunk field), error type.
Reason complex: many branches with tolerance logic, libm selection, signed inf constants as f32.

### Unit G2: `gamma::curve` (COMPLEX, ~300 C lines)
Functions: `AllocateToneCurveStruct` (-> `ToneCurve::new_internal`), `EntriesByGamma`, `EvalSegmentedFn`, `cmsBuildTabulatedToneCurve16`, `cmsBuildSegmentedToneCurve`,
`cmsBuildTabulatedToneCurveFloat`, `cmsBuildParametricToneCurve`, `cmsBuildGamma`, `cmsFreeToneCurve*` (Drop), `cmsDupToneCurve` (Clone), `cmsEvalToneCurveFloat`, `cmsEvalToneCurve16`,
getters (`cmsGetToneCurveEstimatedTable[Entries]`, `cmsGetToneCurveSegment`, `cmsGetToneCurveParametricType`, `cmsIsToneCurveMultisegment`), `CurveSegment`/`SegmentKind`/`ToneCurve` types.
Depends on: G1, interpolation unit (cmsintrp: `Lerp16` 1-D, `LerpFloat` 1-D, interp params), `_cmsQuickSaturateWord` helper (internal-math unit).
Reason complex: central struct invariants, f32/f64 mixing in segment eval, table build, ownership design for interpolation tables.

### Unit G3: `gamma::analysis` (SIMPLE, ~120 C lines)
Functions: `cmsIsToneCurveLinear`, `cmsIsToneCurveMonotonic`, `cmsIsToneCurveDescending`, `cmsEstimateGamma`.
Depends on: G2, `_cmsQuantizeVal` (cmslut), libm shim.
Reason simple: straight-line loops, but `cmsEstimateGamma` needs careful accumulation order. (Could be SIMPLE with spec above; Haiku-level OK.)

### Unit G4: `gamma::reverse_join` (COMPLEX, ~160 C lines)
Functions: `GetInterval`, `cmsReverseToneCurveEx`, `cmsReverseToneCurve`, `cmsJoinToneCurve`.
Depends on: G2, G3 (`is_descending`), G1 (lookup).
Reason complex: stale-state loop variables, scan direction rules, f32 joint loop.

### Unit G5: `gamma::smooth` (COMPLEX, ~160 C lines)
Functions: `smooth2`, `cmsSmoothToneCurve`.
Depends on: G2, G3 (`is_linear`), `_cmsQuickSaturateWord`.
Reason complex: strict f32 arithmetic ordering, 1-based indexing, quirky status handling.

Dependency order: G1 -> G2 -> {G3, G4, G5} (G4, G5 need G3 for predicates).

## 7. Suggested differential tests

Build a C harness (cmsgamma + deps, `-ffp-contract=off`, optionally musl) that dumps raw bytes/hex to JSON; compare with Rust.

1. **Parametric evaluator grid**: for every type in {+-1..+-8, +-108, +-109} (and unknown types, expect 0), sweep ~500 param sets (gamma in {0, 1e-5, 0.45, 1, 2.2, 3}, a..g edge values including 0, negatives, `MATRIX_DET_TOLERANCE` boundaries, exact 1.0 for type 6) x R in {-1e22, -1, -1e-9, 0, 1e-9, tiny/boundary values, 0.0031308, 0.5, 1, 1.0000001, 1e22, NaN, +-inf}. Compare f64 bits (exact where same libm; <=1 ulp otherwise).
2. **cmsBuildParametricToneCurve / cmsBuildGamma**: for a sweep of gammas (including values straddling `|g-1|<0.001`, 0, negative, 1.0005) compare `nEntries`, full `Table16`, and `cmsEvalToneCurveFloat` over 10k f32 inputs (bit-compare) and `cmsEvalToneCurve16` over all 65536 inputs.
3. **cmsBuildSegmentedToneCurve** multi-segment: sRGB-like 2-segment, curves with gaps, overlapping, sampled+param mixes; boundaries R at exact x0, x1; compare Table16 and float evals including R outside domain (MINUS_INF -> check f32 -1e22).
4. **cmsBuildTabulatedToneCurveFloat**: random f32 tables with n in {1, 2, 3, 5, 256, 4096, 4097, 32760, 32761}, including values >1, <0, descending, NaN/inf entries; compare Table16 and eval at 20k f32 points incl. 0, 1, exact grid nodes.
5. **cmsBuildTabulatedToneCurve16 + Eval16**: random u16 tables (n in 2..4097, descending, flat, non-monotonic) -> eval all 65536 inputs; also `cmsEvalToneCurveFloat` on 16-bit-only curves (checks `/65535.0` + f32 cast path).
6. **cmsReverseToneCurveEx**: (a) analytic reversal for all invertible types with `cmsBuildParametricToneCurve(+t)` then compare reversed `Type`, `Params[0..10]` and tables; (b) tabulated reversals for ascending, descending, flat segments, plateau at ends, non-monotonic, n_samples in {1,2,3,256,4096}, compare Table16 (checks stale a/b behavior, GetInterval direction, NaN case for n=1).
7. **cmsJoinToneCurve**: pairs (X,Y) of gamma/sRGB/tabulated curves, n in {2,256,1025,4096}; compare Table16 and float table via eval.
8. **cmsSmoothToneCurve**: lambda in {0, 1e-5 (below tolerance), 0.5, 1, 10, 1000, -1, -10}, curves: gamma 2.2 tables (4096, 256, 4 entries, 3 entries, 4097 -> "too many"), noisy tables, non-monotonic, mostly-zero, mostly-saturated; compare return value and resulting Table16 bit-for-bit.
9. **Predicates**: `IsLinear/Monotonic/Descending` over random and crafted tables (ripple of exactly 2 and 3; diff exactly 0x0f/0x10 from linear; 1-entry and 2-entry tables).
10. **cmsEstimateGamma**: gamma curves g in {0.3..5}, sRGB, tabulated noisy, and precisions {0.001, 0.01, 0.1}; compare f64 bits (expect exact with same libm) and the -1.0 sentinel cases (n<=1, e.g. identity-with-linear-segment, constant curves).
11. **Plugin registry**: register custom collection (type 1000, 2 params) with a deterministic evaluator; verify lookup order (plugin shadowing built-in type 1), nFunctions clamp >20, clear via NULL, dup-context order preservation, and negative-type reversal through the plugin.
12. **Helper-function unit test** (own tests for `_cmsQuickSaturateWord`/`_cmsQuickFloor`): exhaustive-ish for d in [-1, 65536] step 2^-18 plus values within 2^-17 of integers (verifies the round-up-near-integer behaviour of the magic-number trick) and NaN/inf.
13. **Error paths**: nEntries 32761 -> NULL, (0 entries, 0 segs), unknown parametric type -> NULL, `cmsBuildTabulatedToneCurveFloat(0, ...)`, `GetSegment(-1/n)` -> None.
14. **Dup**: `cmsDupToneCurve` of each curve kind, then compare table, segments, and evals to original and C result.
