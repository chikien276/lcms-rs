# Porting spec: cmsxform (src/cmsxform.c, 1513 lines)

## 1. Overview and role

`cmsxform.c` is the top of the color-conversion pipeline. It (a) builds a `_cmsTRANSFORM` from profiles + pixel formats + flags (linking via `_cmsLinkProfiles`, optimizing via `_cmsOptimizePipeline`, picking formatters via `_cmsGetFormatter`), and (b) runs it over pixel buffers (`cmsDoTransform*`). It also holds:

- per-context state: observer adaptation state (f64, default 1.0), alarm codes (`[u16; 16]`, default `{0x7F00,0x7F00,0x7F00,0...}`), transform-plugin list;
- the transform plugin factory registry and the legacy (<2.8) adaptor;
- parallelization hook (`ParalellizeIfSuitable`), which wraps `xform` as `Worker` under a scheduler;
- accessors used by plugins (fast_float, threaded) and by the public API.

Hot-loop pipeline per pixel: `FromInput` (unpack bytes -> u16[16]) -> `Lut.Eval16Fn` (-> u16[16]) -> `ToOutput` (pack). Float path: `FromInputFloat` -> `cmsPipelineEvalFloat` -> `ToOutputFloat`. The 1-pixel cache and gamut check are layered in the selected xform routine.

Depends on (other units): cmspack (formatters, `_cmsHandleExtraChannels`, `_cmsFormatterIsFloat`, `_cmsLCMScolorSpace`), cmslut (pipeline, Eval16Fn, EvalFloat), cmscnvrt (`_cmsLinkProfiles`), cmsopt (`_cmsOptimizePipeline`), cmsgmt (`_cmsCreateGamutCheckPipeline`), cmsio0/1 (profile tags, `_cmsCompileProfileSequence`), cmsnamed (colorant lists, `cmsSEQ`), cmsgamma (`cmsDetectRGBProfileGamma`), cmserr/cmsplugin (context chunks, signal error).

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsAllocAdaptationStateChunk` | exported (internal) | 15 | init/dup ctx chunk | simple | Becomes field of `Context` struct (`adaptation_state: f64`), `Clone`. |
| `cmsSetAdaptationStateTHR` / `cmsSetAdaptationState` | exported | 20 | set (if d>=0) and return previous | simple | Returns prev always; `d<0` = query only. NaN fails `d>=0.0` so is ignored. |
| `cmsSetAlarmCodesTHR/Get..THR/Set/Get` | exported | 30 | ctx alarm codes accessors | simple | `[u16; MAX_CHANNELS]`. Global (NULL ctx) versions map to default context; in Rust, drop or use a default ctx. |
| `_cmsAllocAlarmCodesChunk` | exported (int.) | 15 | init/dup chunk | simple | Context field + Clone. |
| `cmsDeleteTransform` | exported | 25 | free all members | simple | Replace with `Drop`; nothing to write. |
| `PixelSize` | static | 10 | bytes/pixel; 0 => double => 8 | simple | `T_BYTES==0 -> 8`. |
| `cmsDoTransform` | exported | 15 | contiguous buffer apply | simple | Stride: `BytesPerPlaneIn = Size*PixelSize(InputFormat)` (planar plane size), line strides 0, LineCount=1. |
| `cmsDoTransformStride` | exported | 15 | legacy planar stride | simple | `BytesPerPlane{In,Out}=Stride`. |
| `cmsDoTransformLineStride` | exported | 20 | full 2D strides | simple | Primary Rust entry; takes `&[u8]`/`&mut [u8]` + `Stride` struct. Must add bounds validation (C trusts caller). |
| `FloatXFORM` | static | 65 | float path incl. gamut check | simple | Gamut: `OutOfGamut > 0.0` -> `fOut[c]=alarm[c]/65535.0f` for all 16 ch. Scalar f32 division. |
| `NullFloatXFORM` | static | 35 | formatters only, float | simple | Unpack then pack. |
| `NullXFORM` | static | 35 | formatters only, 16-bit | simple | |
| `PrecalculatedXFORM` | static | 40 | no cache, no gamut | simple | Loop; `Lut.Eval16Fn`. |
| `TransformOnePixelWithGamutCheck` | static | 20 | gamut-check one pixel | complex | Alarm codes copied only for `Lut.OutputChannels` entries; remaining wOut entries are stale (see 4). Also used at create time for cache seed. |
| `PrecalculatedXFORMGamutCheck` | static | 35 | | simple | |
| `CachedXFORM` | static | 50 | 1-pixel cache, 16-bit | complex | Cache semantic subtleties (memcmp of whole 16 u16, stale lanes). See 4. |
| `CachedXFORMGamutCheck` | static | 50 | cache + gamut | complex | Same. |
| `DupPluginTransformList`, `_cmsAllocTransformPluginChunk`, `_cmsRegisterTransformPlugin` | static/exported | 90 | plugin registry (linked list, head insertion) | simple | `Vec<Box<dyn TransformFactory>>`; iteration order = reverse registration (newest first, first success wins - NOTE comment says "last plugin takes control" which matches head insertion). Data==NULL clears list. Factory missing => false. |
| `_cmsTransform2toTransformAdaptor` | static | 25 | legacy xform wrapper | simple | Drop (no C ABI; ExpectedVersion<2080 meaningless). Omit `OldXform`. |
| `_cmsSetTransformUserData`, `_cmsGetTransformUserData` | exported | 15 | plugin user data | simple | Replace with trait-object state owned by the xform (`Box<dyn Any>`) or the xform closure itself. |
| `_cmsGetTransformFormatters16/Float`, `_cmsGetTransformFlags`, `_cmsGetTransformWorker`, `_cmsGetTransformMaxWorkers`, `_cmsGetTransformWorkerFlags` | exported | 40 | accessors | simple | Plain getters. |
| `ParalellizeIfSuitable` | static | 15 | swap in scheduler | simple | Rust: optional `Scheduler` trait in lcms-std (rayon). In lcms-core, only a hook. Note it is applied in both plugin-return path and normal path. |
| `UnrollNothing`, `PackNothing` | static | 25 | no-op formatters | simple | Format==0 both ways; enum variant `Formatter16::Nothing`. |
| `AllocEmptyTransform` | static | 160 | allocate, run plugin factories, optimize pipeline, select formatters and xform kind, adjust flags | complex | Order of operations and flag mutation (`CAN_CHANGE_FORMATTER`) must be exact. See 3/4. Takes `&mut` format/flags (in/out params). |
| `GetXFormColorSpaces` | static | 50 | derive entry/exit color space across chain | complex (logic-subtle) | State machine with `lIsInput`; port exactly. Named-color special case. |
| `IsProperColorSpace` | static | 15 | validate format vs space | simple | `dwFormat==0` bypass; `PT_ANY` channel-count check; Lab/LabV2 equivalence. |
| `NormalizeXYZ`, `SetWhitePoint` | static | 30 | x100 white point fix | simple | Loop `while X>2 && Y>2 && Z>2 { /=10.0 }` in f64. |
| `cmsCreateExtendedTransform` | exported | 170 | master constructor | complex | Many validations/error codes, ordering of steps. |
| `cmsCreateMultiprofileTransform(THR)` | exported | 50 | build BPC/intents arrays | simple | Calls `cmsSetAdaptationStateTHR(ctx,-1)` (query). |
| `cmsCreateTransform(THR)` | exported | 30 | 1 or 2 profile wrapper | simple | `Output==NULL` => nProfiles=1. |
| `cmsCreateProofingTransform(THR)` | exported | 50 | 4-profile chain | simple | Intents `[n, n, RELATIVE_COLORIMETRIC, proof]`, BPC `[do,do,0,0]`, gamut pos=1. Falls back to plain transform unless SOFTPROOFING or GAMUTCHECK. Note fallback ignores ProofingIntent. |
| `cmsGetTransformContextID/InputFormat/OutputFormat/Pipeline/GamutCheckPipeline/InputColorants/OutputColorants` | exported | 60 | getters | simple | Option-returning. |
| `cmsChangeBuffersFormat` | exported | 30 | swap formats | simple | Requires `CAN_CHANGE_FORMATTER` flag; errors otherwise. Doesn't touch float formatters or xform choice. |

Globals: `_cmsAdaptationStateChunk`, `_cmsAlarmCodesChunk`, `_cmsTransformPluginChunk` (defaults for context 0).

## 3. Data structures -> Rust

### `_cmsTRANSFORM`
```
struct Transform {
  input_format: u32, output_format: u32,     // newtype PixelFormat(u32) w/ T_* accessors (from cmspack)
  xform: XformKind,                          // enum instead of fn ptr
  from_input: Option<Formatter16>, to_output: Option<Formatter16>,
  from_input_float: Option<FormatterF32>, to_output_float: Option<FormatterF32>,
  cache: Cache16 { cache_in: [u16;16], cache_out: [u16;16] },   // seed only
  lut: Option<Pipeline>,                     // owned; Option because NULLTRANSFORM
  gamut_check: Option<Pipeline>,
  input_colorant: Option<NamedColorList>, output_colorant: Option<NamedColorList>,
  entry_cs, exit_cs: ColorSpaceSignature, entry_wp, exit_wp: CieXyz,
  sequence: Option<ProfileSequence>,
  original_flags: u32, adaptation_state: f64 (unused in C; keep or drop), rendering_intent: u32,
  ctx: ContextHandle (Arc<Context> or &Context),
  user_data: Option<Box<dyn Any + Send + Sync>>,   // Drop replaces FreeUserData
  worker / max_workers / worker_flags
}
enum XformKind { Float, NullFloat, Null, Precalculated, PrecalculatedGamut, Cached, CachedGamut, Custom(Box<dyn TransformFn>) }
```
- `xform` as enum + `match` outside the per-line loop (monomorphize inner loops via generic helper taking a pixel-eval closure) preserves speed; `Custom` is the plugin trait object. `trait TransformFn: Send + Sync { fn run(&self, t:&Transform, input:&[u8], output:&mut [u8], pixels_per_line:u32, line_count:u32, stride:&Stride); }`.
- `trait TransformFactory { fn create(&self, lut:&mut Option<Pipeline>, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32) -> Option<(Box<dyn TransformFn>, Option<Box<dyn Any>>)> }`. Replaces `_cmsTransform2Factory` with out-params.
- Pipeline owned by the transform (factory may replace it: `&mut Lut`, mirrors `&p->Lut`). On error paths the pipeline is dropped (C frees it in AllocEmptyTransform on alloc failure; `cmsDeleteTransform` otherwise).
- `void*` input/output -> `&[u8]` / `&mut [u8]`. Input and output overlap is permitted in C (in-place transforms appear to work when pixel sizes equal). Rust cannot have `&` and `&mut` alias; provide a separate in-place API (`transform_in_place(&mut [u8])`) implemented with index-based reads then writes, only valid when formats have same pixel size; decide in unit planning. Differential tests should avoid aliasing otherwise.
- `Formatter16`: `fn(&Transform, &mut [u16;16], &[u8], stride:u32) -> usize` (return consumed bytes / new offset instead of pointer). Pointer-chasing `accum = p->FromInput(...)` becomes `off_in += n`. Output side same. This cursor change is the main unsafe -> safe conversion; formatters (cmspack unit) must return consumed byte counts (or take `&mut usize`).
- Context chunks (`AdaptationStateContext`, `AlarmCodesContext`, `TransformPlugin`) -> fields of a single `Context` struct; `Clone` replaces `_cmsAlloc*Chunk` dup logic. Interior mutability (`Mutex`/atomics under std; `RefCell`/`Cell` in no_std single-threaded; or `&mut Context` builder) needed because `cmsSetAdaptationStateTHR` mutates shared state. Recommend `Arc<Context>` with `spin`-free `core::cell::Cell` for wasm32 plus `Mutex` in lcms-std cfg; a decision for architect. For wasm32 (single thread) `Cell`/`RefCell` fine but `Transform` should still be `Send+Sync` for rayon: store alarm codes by value-copy into Transform at create time? NO - C reads them at run time (see 4). Use `RwLock`-like abstraction trait in core.
- `cmsHPROFILE hProfiles[]` -> `&[&Profile]`; `BPC[]`, `Intents[]`, `AdaptationStates[]` -> slices of equal length (validate; C reads `Intents[nProfiles-1]` before checking arrays).
- Errors: `cmsSignalError(...)+return NULL` -> `Result<Transform, Error>` with error codes `Range`, `Null`, `ColorspaceCheck`, `NotSuitable`, `UnknownExtension` (keep same classification, message text optional).

## 4. Numeric / behavioral fidelity notes

This file contains almost no arithmetic; fidelity risk is in control flow, flags, cache and stale-lane semantics.

1. **Alarm code float conversion** (FloatXFORM):
   ```c
   fOut[c] = ContextAlarmCodes->AlarmCodes[c] / 65535.0F;
   ```
   u16 -> f32 exact, divide in f32 (`as f32 / 65535.0f32`). No f64 intermediate. All 16 channels written. Gamut test is `OutOfGamut > 0.0` (f32 vs f64 literal; compare as f64 promoted value, equal to `> 0.0f32`). Note `cmsPipelineEvalFloat(fIn, &OutOfGamut, GamutCheck)` writes only first output element.
2. **16-bit gamut check**:
   ```c
   p->GamutCheck->Eval16Fn(wIn, &wOutOfGamut, p->GamutCheck->Data);
   if (wOutOfGamut >= 1) { for (i=0;i<p->Lut->OutputChannels;i++) wOut[i] = Alarm[i]; }
   else p->Lut->Eval16Fn(wIn, wOut, p->Lut->Data);
   ```
   Only `Lut->OutputChannels` lanes are written when out of gamut. Other lanes of `wOut` keep previous pixel contents (wOut is declared outside the loop, zero-initialised once). This matters because the cache stores/compares full 16-lane arrays and the packers ignore extra lanes, so output bytes are unaffected, but port should mimic (keep `wOut: [u16;16]` persistent across pixels) so cache memcmp behavior is identical. Alarm codes read at run-time per out-of-gamut pixel (not snapshotted at creation); a snapshot would be behaviorally different only if codes are changed concurrently, but keep lookup semantics or snapshot-at-create and document.
   `Lut->OutputChannels` is the optimized Lut after `_cmsOptimizePipeline`.
3. **Cache** (CachedXFORM*): 
   - Local copy of `p->Cache` (the seed: CacheIn all zero, CacheOut = eval(0) computed at create time, with gamut check variant if present). Cache is per-call local, NOT persisted between calls -> deterministic and thread-safe.
   - Compare is `memcmp(wIn, Cache.CacheIn, sizeof(CacheIn))` on full 32 bytes (16 u16) -> `wIn == cache_in` array equality. Unpackers only fill the used channels; remaining `wIn` lanes remain zero from memset (and never written) so equality holds. Port must keep `wIn` as persistent `[u16;16]` zeroed once and let unpackers write only nChan lanes. If an unpacker wrote extra lanes (e.g. extra channels) cache hits could differ - match formatters exactly.
   - On hit, `wOut` copied from cache; semantically cache is a pure optimization, EXCEPT when the pipeline eval isn't a pure function of input (it is) -- result equals uncached result, so cached vs. uncached outputs must be identical bit-for-bit. Differential test this.
   - Seed: `Eval16Fn(CacheIn=0)` at creation, only `if !(flags & NOCACHE)` where flags are the final `dwFlags` after AllocEmptyTransform ... caution: in `cmsCreateExtendedTransform` the local `dwFlags` (not modified by AllocEmptyTransform's pointer? It IS modified through `&dwFlags`, e.g. `CAN_CHANGE_FORMATTER` added; and plugins may change it, including NOCACHE) is used. If a plugin factory took over, `xform->Lut` may differ; the seed eval uses plugin-provided Lut. Port: use same post-alloc flags variable.
   - Cache is skipped (flags NOCACHE added) for float formats (before the alloc).
4. **Flag mutation order in `cmsCreateExtendedTransform`** (must be reproduced exactly; they influence optimization and xform choice):
   1. `NULLTRANSFORM` -> `AllocEmptyTransform(NULL lut, INTENT_PERCEPTUAL)` returned immediately (no entry/exit colorspace, no cache seed, no white points).
   2. `GAMUTCHECK` cleared if no gamut profile; then range check `nGamutPCSposition` in `1..=nProfiles-1`. (Note: check uses unsigned `nProfiles - 1`; nProfiles>=1 guaranteed.)
   3. float format either side -> `|= NOCACHE`.
   4. Colorspace derive + validate.
   5. If entry space is RGB, `T_BYTES(InputFormat)==2`, and `!NOOPTIMIZE`: `gamma = cmsDetectRGBProfileGamma(hProfiles[0], 0.1)`; if `gamma > 0 && gamma < 1.6` -> `|= NOOPTIMIZE`. (Gamma detection is f64 numeric code in cmsgamma; call-through.)
   6. `_cmsLinkProfiles` -> channel count check against `cmsChannelsOfColorSpace(Entry/Exit)` vs pipeline in/out channels.
   7. AllocEmptyTransform (may mutate formats/flags).
   8. Gamut pipeline (only if gamut profile and flag still set), colorants, sequence, cache seed.
5. **AllocEmptyTransform flag logic** (exact):
   - Plugin loop only if `Lut != NULL && !(flags & NOOPTIMIZE)`; first factory returning true wins; list head = most recently registered. On success: formatters fetched with no error check, `FromInput/ToOutput` 16-bit and float, flags/formats as set by plugin, `ParalellizeIfSuitable`, return immediately (no COPY_ALPHA check, no `CAN_CHANGE_FORMATTER`; `UserData` kept from plugin).
   - Else `_cmsOptimizePipeline` (may change formats/flags e.g. mark for `CAN_CHANGE_FORMATTER`, handled in cmsopt) then:
     - float if `_cmsFormatterIsFloat(in) || _cmsFormatterIsFloat(out)`: need both float formatters else `UnknownExtension` error; xform = NullFloat if `NULLTRANSFORM` else Float. Note float path does not set `CAN_CHANGE_FORMATTER`.
     - else if `in==0 && out==0`: Unroll/PackNothing and `|= CAN_CHANGE_FORMATTER`; else fetch 16-bit formatters (error if missing); `T_BYTES(in)` is 0 (double) or >=2 -> `|= CAN_CHANGE_FORMATTER` (i.e. only 8-bit input forbids). Selection matrix: NULLTRANSFORM -> Null; NOCACHE x GAMUTCHECK -> Precalculated / PrecalculatedGamut; else Cached / CachedGamut.
   - `COPY_ALPHA`: `T_EXTRA(in) != T_EXTRA(out)` -> `NotSuitable` error.
   - Final: store formats, flags (post-mutation), ctx, `UserData=NULL`, parallelize.
   - Quirk: in the non-plugin path with `NULLTRANSFORM` the 16-bit float distinction, `Lut` NULL -> `_cmsOptimizePipeline` skipped.
6. **Strides** (`cmsDoTransform`): `BytesPerPlaneIn = Size * PixelSize(InputFormat)` as u32 (wraps in C on overflow; Rust should use checked/wrapping consciously: use `wrapping_mul` to match or error out; prefer checked and error). `strideIn += BytesPerLineIn` uses `size_t` accumulation; the per-line strides are u32 but accumulated in usize. Note `cmsDoTransform` sets line strides to 0 with LineCount=1, so only first line used.
7. **`_cmsHandleExtraChannels`** (in cmspack, called at the start of every xform variant before the loop): copies extra (alpha) channels when `COPY_ALPHA`. Must be called first, with the same Stride; ordering relative to main loop matters in in-place use.
8. **GetXFormColorSpaces**: reproduce literal logic:
   ```c
   int lIsInput = (PostColorSpace != cmsSigXYZData) && (PostColorSpace != cmsSigLabData);
   if (cls == cmsSigNamedColorClass) { In = cmsSig1colorData; Out = (nProfiles>1)? PCS : ColorSpace; }
   else if (lIsInput || cls == cmsSigLinkClass) { In = ColorSpace; Out = PCS; }
   else { In = PCS; Out = ColorSpace; }
   ```
   `*Input` initial value = space of profile 0 but overwritten at i==0.
9. **NormalizeXYZ**: `while (X>2. && Y>2. && Z>2.) { X/=10.; Y/=10.; Z/=10.; }` f64 division (not multiply by 0.1). D50 constants `cmsD50X/Y/Z` when tag missing. Port must use `/ 10.0`.
10. **IsProperColorSpace**: note ordering: PT_ANY check occurs before equality; `dwFormat==0` returns TRUE first. Uses `_cmsLCMScolorSpace` and `cmsChannelsOf` (not `cmsChannelsOfColorSpace`; check difference in cmspcs port).
11. **Adaptation state**: `cmsSetAdaptationStateTHR(ctx,-1)` is used as a getter; note multiprofile creation reads the *context* value, so `AdaptationStates[i]` all equal; default 1.0. Proofing: same value for all 4.
12. **Intent**: `xform->RenderingIntent = Intents[nProfiles-1]` and `LastIntent` passed to optimizer - identical.
13. **Proofing**: `INTENT_RELATIVE_COLORIMETRIC` constant on the proof->proof leg; BPC array `{DoBPC, DoBPC, 0, 0}`.
14. `cmsCreateMultiprofileTransform` (non-THR) does the range check before dereferencing `hProfiles[0]`; Rust: slice non-empty check.

## 5. wasm32 / no_std concerns

- No file I/O, threads, SIMD, or time in this file. Only `memcpy/memset/memcmp` (-> array copy/eq), `sizeof`.
- Global mutable statics (`_cmsAdaptationStateChunk` etc.) must disappear: put in `Context`. Mutation (`SetAdaptationState`, `SetAlarmCodes`) needs interior mutability; for no_std + alloc use `core::cell::Cell`/`RefCell` with a `Sync` shim only when not threaded, or `spin`-less design (e.g. `&mut Context` for setters, `Arc<Context>` snapshot cloned into Transform). Recommend: Transform snapshots (copies) alarm codes and adaptation state at creation; deviation from C (which reads alarm codes at run time) is observable only if codes are changed between creation and doing the transform; flag as an acceptable, documented deviation OR keep an `Arc<ContextData>` with `RwLock` in lcms-std. Decision needed.
- Parallelization (`ParalellizeIfSuitable`, Worker/MaxWorkers) belongs in lcms-std (rayon); lcms-core only exposes the `Transform::run_lines(range)` worker entry so a scheduler can split by lines (each line independent; note Cached variants build local cache per call, so splitting is safe). wasm32 threads usually unavailable: scheduler must be optional and the default serial.
- `u32` stride fields vs `usize` offsets: wasm32 `usize` is 32-bit; the C uses `size_t` for accumulated strides, which on 32-bit wraps similarly. Use checked arithmetic and validate `(line_count-1)*bytes_per_line + line_bytes <= buf.len()` up front, returning an Error instead of UB.
- Stack arrays `[u16;16]`, `[f32;16]`, `BPC[256]` fine. `Cache` copy is 64 bytes.
- Error message formatting (`cmsSignalError` with `%d`) -> use `core::fmt`; no std needed.
- `cmsDetectRGBProfileGamma` is f64 math (uses `pow`/curves) -> `libm` in no_std; verify bit parity of `pow` between glibc (C reference) and libm (see cmsgamma spec).

## 6. Proposed port units

1. **xform_ctx_state** (simple, ~180 C LOC): adaptation state get/set, alarm codes get/set/alloc/dup, transform plugin registry (`_cmsRegisterTransformPlugin`, Dup/Alloc chunk), `_cmsSet/GetTransformUserData`, plugin traits (`TransformFactory`, `TransformFn`), `Stride`, `Cache16`, `Transform` struct and getters (`_cmsGetTransform*`, `cmsGetTransform*`, colorants/pipeline getters, `PixelSize`). Depends: Context (cmsplugin unit), Pipeline, NamedColorList types.
2. **xform_runners** (complex, ~420 C LOC): `FloatXFORM`, `NullFloatXFORM`, `NullXFORM`, `PrecalculatedXFORM`, `TransformOnePixelWithGamutCheck`, `PrecalculatedXFORMGamutCheck`, `CachedXFORM`, `CachedXFORMGamutCheck`, `cmsDoTransform`, `cmsDoTransformStride`, `cmsDoTransformLineStride`, `UnrollNothing/PackNothing`, `ParalellizeIfSuitable`, legacy adaptor (drop). Depends: unit 1, cmspack formatters (cursor-returning), cmslut eval, `_cmsHandleExtraChannels`. Complex because of cache/stale-lane/stride/aliasing semantics and safe-slice cursor redesign.
3. **xform_create** (complex, ~480 C LOC): `AllocEmptyTransform`, `GetXFormColorSpaces`, `IsProperColorSpace`, `NormalizeXYZ`, `SetWhitePoint`, `cmsCreateExtendedTransform`, `cmsCreateMultiprofileTransform(THR)`, `cmsCreateTransform(THR)`, `cmsCreateProofingTransform(THR)`, `cmsChangeBuffersFormat`. Depends: units 1-2, cmscnvrt, cmsopt, cmsgmt, cmsio0/1, cmspack, cmsgamma, cmsnamed. Complex due to exact flag mutation order, error taxonomy, and plugin/optimizer interactions.

Dependency: unit 1 -> unit 2 -> unit 3. (Unit 1 types are needed by both.)

## 7. Suggested differential tests

Build a C harness (existing testbed pattern) and Rust runner producing byte-identical outputs on same inputs; compare hash/bytes.

1. **Format matrix**: sRGB<->Lab, sRGB<->CMYK(test profile), Gray, with in/out formats TYPE_RGB_8, RGB_16, RGB_FLT, RGB_DBL, RGBA_8 + COPY_ALPHA, planar, swap/endian, BGR; sizes 0,1,2,17, 1e5 pixels; random + exhaustive-edge (all 0, all 0xFFFF, ramps). Compare bytes.
2. **Cache equivalence**: same transform with and without `cmsFLAGS_NOCACHE` on runs with repeated pixels, alternating pixels, first pixel zero (cache seed hit), pixel == previous; outputs identical in C and Rust and equal across NOCACHE.
3. **Gamut check**: proofing transform with `GAMUTCHECK` 16-bit and float, default and custom alarm codes (`cmsSetAlarmCodes`); verify lane-limited alarm writes (Lut output channels 1,3,4) with cached/uncached.
4. **Float gamut alarm**: confirm `alarm/65535.0f` bits with random alarm codes.
5. **Stride/line**: `cmsDoTransformLineStride` with padding, LineCount>1, planar formats with plane strides; verify padding bytes are untouched (poison buffer). `cmsDoTransformStride` legacy planar.
6. **Flags/formats bookkeeping**: after create, compare `cmsGetTransformInputFormat/OutputFormat`, original flags (esp. `CAN_CHANGE_FORMATTER` for 8-bit vs 16-bit vs double, format 0/0), `cmsChangeBuffersFormat` success/failure matrix, and error codes for: nProfiles 0/256, bad gamut position, wrong colorspace, channel mismatch, mismatched alpha with COPY_ALPHA, unsupported format.
7. **Color space derivation**: chains of (input, display, abstract, devicelink, named color) profiles incl. Lab/XYZ PCS positions; compare `Entry/ExitColorSpace` (via accessors) and resulting transform output.
8. **Linear-RGB 16-bit optimization disable**: gamma-1.0 RGB profile with 16-bit input produces same output as C (confirms NOOPTIMIZE path); gamma 1.8, 2.2 control cases at threshold 1.6.
9. **White point/NormalizeXYZ**: profiles with media white x100 (W2K-style) -> check via pipeline output with absolute colorimetric intent & `EntryWhitePoint` if exposed.
10. **Proofing**: soft-proof with BPC on/off and intents grid; fallback path (no SOFTPROOFING/GAMUTCHECK) equals plain transform.
11. **Adaptation state**: set 0.0, 0.5, 1.0, -1 (query) and absolute colorimetric outputs; return values of setter.
12. **NULLTRANSFORM**: formatter-only conversions across format pairs (8->16, 16->float, byte swap, etc.).
13. **Plugin path**: Rust trait-based factory registered, ordering (newest first), failure returns, flags mutation; compare to C with a test plugin returning a known xform.
14. **Multi-profile**: 3, 4 and 255-profile chains; `cmsCreateMultiprofileTransform` with identical profiles repeated.
15. **Fuzz**: random flags subset x formats x intents; require both implementations agree on success/failure and bytes.
