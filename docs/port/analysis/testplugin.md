# Analysis: testbed/testplugin.c (unit `testplugin`)

## 1. Overview and role

`testbed/testplugin.c` (~1955 lines) is the plugin-API and context regression suite of the LittleCMS testbed. It is not library code. Each `CheckXxx()` function is driven from `testcms2.c` (around lines 10013-10029) through `Check("name", fn)`. It builds `cmsContext` objects (usually through the testbed helper `WatchDogContext`, a context with a checking debug allocator). It installs a plugin with `cmsPluginTHR`, duplicates contexts with `cmsDupContext` (wrapped by the local `DupContext`), exercises the plugin through the public API, and compares results with `IsGoodVal` / `IsGoodWord`.

Plugin categories covered:
- context creation, duplication and user data
- alarm codes and adaptation state (per-context state)
- interpolation (1D float and 3D 16-bit)
- parametric curves
- formatters (RGB565)
- tag type + tag (custom serialization)
- MPE stage + tag type
- optimization
- rendering intent
- full-transform
- mutex
- header (new ICC 5.0 hook)
- profile user data

In the Rust port this file becomes the plugin-API integration test suite: `lcms-core/tests/plugin_*.rs`, with the file/`test2.icc` pieces in `lcms-std`. The suite also serves as the specification of what the trait-based plugin API must support (contract tests), not only of numeric output.

### Tests that become irrelevant or change meaning

| Test | Fate | Reason |
|---|---|---|
| `CheckAllocContext` | DROP | Tests that contexts created with the default or the debug malloc plugin are freed by the allocator that created them. The memory plugin is removed. The Rust allocator is global, and `Drop` handles freeing. There is no `PluginMemHandler`, `DebugMemDontCheckThis` or `cmsPluginTHR(c1, PluginMemHandler())`. Keep only a trivial "create, dup, drop, no leak" smoke test, which is part of `CheckSimpleContext`. |
| `CheckMutexPlugin` | DROP (as a plugin test) | `cmsPluginMutex` (create/destroy/lock/unlock callbacks) is removed. `MyMtxDestroy` asserting `nlocks != 0` is meaningless. Replace with a Rust concurrency test in `lcms-std`: `Send`/`Sync` bounds, a transform shared across rayon threads, and a context cloned across threads. It checks only the "gray 8 identity linearization round-trips In==Out" body, with no custom mutex. |
| `CheckSimpleContext`, `CheckAlarmColorsContext`, `CheckAdaptationStateContext` | KEEP, simplified | The contexts are built from `WatchDogContext`, a debug-allocator wrapper (drop that part). The semantics under test are real and must be kept: user-data propagation and override on `dup`, plus alarm codes and adaptation state inherited by dup'd contexts and isolated from the global default context. |
| `CheckProfileUserData` | KEEP but redesigned | Uses `_cmsMalloc/_cmsFree` with a free callback and counts frees. In Rust, user data becomes `Option<Box<dyn Any + Send + Sync>>` (or a generic `T`), and `Drop` replaces the free callback. The "no free callback means caller owns" case disappears (Rust ownership: set takes ownership, `take()` returns it). Keep the semantic checks: initial None, replace drops the old value exactly once, clear drops it, per-profile isolation, drop on profile close. Test with a `Drop`-counting type. |
| Error-handler usage (`cmsSetLogErrorHandler(NULL)`, `ResetFatalError()`) | REMOVED | Used in TagType, MPE and Header tests to silence expected errors. With `Result`, the "expected failure" paths become `assert!(matches!(.., Err(Error::..)))`. `Fail()` and `ResetFatalError()` testbed plumbing is not needed. |
| `CheckMethodPackDoublesFromFloat` | KEEP | Needs the file `test2.icc` (`cmsOpenProfileFromFileTHR`). It must go in `lcms-std` or be rewritten to `include_bytes!`/memory (preferred for wasm). |
| All other `CheckXxxPlugin` | KEEP | They test the behavior of the function-pointer plugin system, which becomes traits. The structure of the test (install, dup context, layered plugins, delete parent contexts before use) stays. |

C-specific behaviors to be tested differently:
- "Delete `ctx` and `cpy` while `cpy2` is still alive" (TagType, MPE). In Rust, plugin registrations in a dup'd context must be `Arc`-shared (or cloned), so dropping the parent keeps the child valid.
- Bugs in the C tests, listed so the Rust port does not copy them:
  - `CheckInterp1DPlugin` error path does `cmsDeleteContext(ctx)` twice for `cpy`.
  - `CheckTagTypePlugin` and `CheckMPEPlugin` have `return 0` in the middle (leaks).
  - `CheckParametricCurvePlugin` never checks for NULL curves.
  - `CheckParametricCurvePlugin` builds `Rec709Plugin` into `cpy2` but never uses it.
  - `CheckMethodPackDoublesFromFloat` calls `Fail` but still `return 1`.
  - `CheckHeaderPlugin` sets ICC version 0x05000000 and then immediately overrides it. The "accepted" comment is not asserted.
  - `CheckProfileUserData` and `CheckHeaderPlugin` have the call to `cmsSetLogErrorHandlerTHR`.

## 2. Function inventory

Line numbers are approximate. All `CheckXxx` are exported (non-static) to `testcms2.c`; helper callbacks are static unless noted.

| Name | static/exported | C lines | Purpose | Complexity | Porting notes |
|---|---|---|---|---|---|
| `DupContext` | static | 10 | `cmsDupContext` + `DebugMemDontCheckThis` | simple | Drop the debug part. Becomes `ctx.clone()` / `Context::dup(user_data)`. |
| `CheckAllocContext` | exported | 35 | Create/dup/delete with default and debug allocators | simple | Drop (see section 1). |
| `CheckSimpleContext` | exported | 60 | 3-level dup chain, user data inheritance and override | simple | Keep. `user_data: Option<Arc<dyn Any+Send+Sync>>`. dup(None) inherits; dup(Some(x)) overrides. |
| `CheckAlarmColorsContext` | exported | 30 | Alarm codes set on c1 visible through dup chain | simple | `[u16;16]`. 16 codes, `{0x0000, 0x1111, ..., 0xffff}`. |
| `CheckAdaptationStateContext` | exported | 35 | Adaptation state set on c1 is visible in dup chain and does not alter the global default (`cmsSetAdaptationStateTHR(NULL,-1)` reads the old value and keeps it unchanged) | simple | Keep; assert the default context value is unchanged (`f64`). `-1` means "query only"; in Rust use a getter and setter returning the old value. |
| `Fake1Dfloat` | static | 15 | Fake 1D float interpolator (nearest lower node) | simple | Closure/`impl Interpolator` for the `f32` path. |
| `Fake3D16` | static | 7 | Fake 3D interpolator: reverse and negate input | simple | `[u16;3]` in/out. |
| `my_Interpolators_Factory` | exported (no static) | 25 | Factory choosing interpolator by (nIn, nOut, flags) | simple | `trait InterpolationPlugin { fn factory(&self, n_in:u32, n_out:u32, flags:InterpFlags) -> Option<InterpFn> }`. Returns `None` when unsupported (replaces zeroed struct). |
| `InterpPluginSample` | static data | 5 | plugin registration with magic, version 2060, sig | simple | The `{magic, expected_version, type, next}` header disappears: plugins are chained as `Vec<Arc<dyn Plugin>>`. |
| `CheckInterp1DPlugin` | exported | 65 | 1D float tabulated curve via plugin vs. without | complex | Nearest-lower-node semantic must be reproduced exactly via the core's float curve eval path. Tolerance 0.01 with plugin, 0.001 without. |
| `CheckInterp3DPlugin` | exported | 90 | CLUT16 (2 grid points, 3->3) through plugin vs. default | complex | Tests tetrahedral/trilinear identity path against plugin; exercises `cmsPipelineEval16` and the CLUT stage factory choosing the plugin. |
| `my_fns`, `my_fns2` | static | 25, 20 | sin/cos and tan parametric functions with inverse (negative type) | simple | `fn eval(&self, ty:i32, params:&[f64], r:f64)->f64`; default arm `-1.0`. |
| `Rec709Math` | static | 22 | Rec709 piecewise function (type 709, 5 params) | simple | Contains `pow`. Port as-is (see section 4). |
| `Rec709Plugin`, `CurvePluginSample(2)` | data | 25 | parametric plugin descriptors | simple | `ParametricCurvePlugin{ types:&[i32], param_counts:&[u32], eval }`. |
| `CheckParametricCurvePlugin` | exported | 110 | Three layered plugin contexts (sin/cos; +tan; +709) and eval of curves and their reverses | complex | Reverse of parametric curve uses negative type. Layering order (each dup adds). Needs `cmsReverseToneCurve` for plugin types. |
| `TYPE_RGB_565` macro | macro | 1 | `COLORSPACE_SH(PT_RGB)|CHANNELS_SH(3)|BYTES_SH(0)|(1<<23)` | simple | Format `u32` bit packing: use `Format::from_raw`. |
| `my_Unroll565`, `my_Pack565` | exported | 25, 20 | 5-6-5 unpack and pack (`floor(x*65535/31+0.5)`) | complex | Float rounding. Quote in section 4. |
| `my_FormatterFactory(2)` | exported | 15 each | Factory returns Fmt16 for input or output direction | simple | `trait FormatterPlugin { fn factory(&self, ty:u32, dir:Direction, flags)->Option<Formatter> }`, with `Formatter::{Fmt16(fn), FmtFloat(fn)}` as an enum. |
| `CheckFormattersPlugin` | exported | 40 | NULL (nulltransform) RGB565 -> RGB565 round-trip with 2 layered plugins | complex | `cmsFLAGS_NULLTRANSFORM`. Reads unaligned `u16` from byte pointer: use `u16::from_ne_bytes`. |
| `Type_int_Read/Write/Dup/Free` | static (`Free` non-static) | 35 | Custom tag type 'tttH' for a single `u32` | simple | `trait TagTypeHandler { fn read(..)->Result<Box<dyn Any>>; fn write(..); fn dup(..) }`. `Free` is dropped. `Read` has a leak if the read fails (C bug, not applicable). |
| `HiddenTagPluginSample(2)`, `TagTypePluginSample` | static data | 20 | Chained plugin descriptors: tag 'tttH' -> type 'tttH'; tag 'tttI' -> UInt32Array type; plus type | simple | Chain via `next` pointer becomes a list of registrations. Tag descriptor: `{ElemCount:1, nSupportedTypes:1, types:[..], decide:None}`. |
| `CheckTagTypePlugin` | exported | 130 | Write custom tags, save to mem, reopen w/o plugin (expect read to fail) and with context (expect success) | complex | Needs profile save/open in memory, tag linking, context-bound reading. Error handler silencing removed. |
| `EvaluateNegate` | static | 8 | MPE stage eval `1-x` on 3 floats | simple | Closure on `[f32;3]`. |
| `StageAllocNegate` | static | 5 | `_cmsStageAllocPlaceholder` with type sig 'n   ' | simple | `Stage::custom(sig, n_in, n_out, eval_fn, dup, free)`; Rust: `Box<dyn StageImpl>`. |
| `Type_negate_Read/Write` | static | 20 | MPE tag type serializer (u16 channels = 3) | simple | |
| `CheckMPEPlugin` | exported | 130 | Pipeline with the custom stage, save DToB3 tag, reload with and without plugin | complex | MPE tag read fails without plugin (must return `Err`/None, not panic). `cmsPipelineEvalFloat`. |
| `FastEvaluateCurves` | static | 6 | `Out[0] = In[0]` | simple | |
| `MyOptimize` | static | 30 | Optimization plugin: accept only 1-curve-set pipelines with `cmsEstimateGamma(curve, 0.1) <= 1.0`; sets NOCACHE and installs an eval | complex | Needs `cmsEstimateGamma`, `cmsStageType`, `cmsStageData`, `_cmsStageToneCurvesData` (becomes a `ToneCurvesData` accessor). Mutates `Lut`, formats, flags through `&mut`. |
| `CheckOptimizationPlugin` | exported | 40 | Gray8 identity via linearization devicelink | complex | Final transform must yield `Out==In`. |
| `MyNewIntent` | static | 30 | Intent 300; gray-to-gray bypass else `_cmsDefaultICCintents` with substituted intent | complex | Calls default intents (needs default available as `pub fn default_icc_intents(..)`). Fixed array `ICCIntents[256]` (no bounds check in C: `nProfiles` max 255; Rust uses `Vec`/`SmallVec`). |
| `CheckIntentPlugin` | exported | 45 | Intent 300 transform with gamma 3.0 and 0.1 gray links: data must pass unchanged | complex | |
| `TrancendentalTransform` | static | 10 | Full transform that writes 0x42 into the output | simple | Note `Size` is the pixel count, writes one byte per pixel; correct only for Gray8 output. |
| `TransformFactory` | exported | 15 | Returns custom xform only for GRAY_8 output | simple | `trait TransformPlugin { fn factory(&self, lut:&mut Pipeline, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32)->Option<Box<dyn TransformFn>> }`. `UserData`/`FreePrivateDataFn` become struct fields and `Drop`. |
| `CheckTransformPlugin` | exported | 40 | Output must be `0x42` bytes | simple | |
| `MyMtx*` | static | 40 | Mutex plugin | n/a | Drop. |
| `CheckMutexPlugin` | exported | 40 | | n/a | Drop (see section 1). |
| `CheckMethodPackDoublesFromFloat` | exported | 70 | Lab(double) -> CMYK planar double (`FLOAT_SH(1)`, `BYTES_SH(0)` = 8 bytes) via test2.icc with full-transform plugin installed; checks ink >= 85/90 | complex | Needs `test2.icc` and `cmsLabEncoded2Float`. Uses `include_bytes!`. The installed `FullTransformPluginSample` only applies for GRAY_8 output so it does not interfere. Note: `Fail(..)` without `return 0`. |
| `ReadHeaderPluginSample`, `WriteHeaderPluginSample` | static | 20, 17 | Header plugin read/write callbacks at fixed offset 100 | simple | See section 3 (IO handler trait). |
| `CheckHeaderPlugin` | exported | 160 | Incomplete plugin rejection, version ceiling, write call counts (1/3/5), stateless output, core rejects ICC > 4.4 w/o plugin, read count | complex | Call-count assertions depend on internal sizing/save pass structure. See section 7. |
| `FreeProfileUserData`, `CheckProfileUserData` | static/exported | 8, 105 | Profile user data ownership | simple | See section 1. |

Total about 35 functions (about 22 of which are `Check*` or plugin callbacks of consequence).

## 3. Data structures and Rust mapping

| C | Rust |
|---|---|
| `cmsContext` (opaque `void*`, with allocator, plugin chunks, user data) | `Context` = `Arc<ContextInner>`. Fields: `user_data: Option<Arc<dyn Any + Send + Sync>>`, `alarm_codes: [u16;16]`, `adaptation_state: f64`, and plugin registries (`Vec<Arc<dyn InterpolationPlugin>>` and so on). `dup(&self, user: Option<..>) -> Context` deep-copies registries (cheap `Arc` clones), inherits user data when the argument is `None`. "NULL context" = `Context::default()` / a global lazily-initialized default, with no plugins. |
| `cmsPlugin(THR)(ctx, void*)` with `cmsPluginBase{Magic, ExpectedVersion, Type, Next}` | `ctx.register(Plugin)`, where `enum Plugin { Interpolation(Arc<dyn ..>), ParametricCurve(..), Formatters(..), TagType(..), Tag(..), Mpe(..), Optimization(..), Intent(..), Transform(..), Header(..) }`. Magic and version checks disappear (type safety). The plugin `Next` chain is replaced by registering a `Vec<Plugin>`. Returns `Result<(), Error>`. |
| `cmsPluginInterpolation.InterpolatorsFactory` returning `cmsInterpFunction` union `{Lerp16, LerpFloat}` | `trait InterpolationPlugin { fn get(&self, n_in:u32, n_out:u32, flags:InterpFlags) -> Option<InterpFn> }`, `enum InterpFn { Lerp16(fn(&[u16], &mut [u16], &InterpParams)), LerpFloat(fn(&[f32], &mut [f32], &InterpParams)) }`. `p->Table` (`void*`) becomes `enum Table<'a> { U16(&'a [u16]), F32(&'a [f32]) }`. `p->Domain[0]` is `u32`. In `Fake1Dfloat`, `LutTable[p->Domain[0]]` reads index Domain (that is, `nSamples-1`). |
| `cmsPluginParametricCurves{nFunctions, FunctionTypes[], ParameterCount[], Evaluator}` | `struct ParametricCurvePlugin { types: Vec<i32>, param_counts: Vec<u32>, eval: fn(i32,&[f64],f64)->f64 }` or a trait. Negative type = inverse. Return `-1.0` for unknown. |
| `cmsPluginFormatters` / `cmsFormatter` (union Fmt16/FmtFloat) | `enum Formatter { Fmt16(fn(&mut TransformInfo,&mut [u16],&[u8],stride)->usize), FmtFloat(..) }`. The unroll/pack functions in C walk a raw `cmsUInt8Number*` and return an advanced pointer; in Rust return the number of bytes consumed (or the remaining slice). `CMSREGISTER` ignored. |
| `cmsPluginTag` + `cmsTagDescriptor` (`ElemCount`, `nSupportedTypes`, `SupportedTypes[]`, `DecideType`) | `struct TagDescriptor { elem_count:u32, supported_types:&'static [TagTypeSig], decide: Option<fn(f64, &dyn Any)->TagTypeSig> }`. |
| `cmsPluginTagType` + `cmsTagTypeHandler` (`Signature`, Read/Write/Dup/Free, `ContextID`, `ICCVersion`) | `trait TagTypeHandler { fn signature(&self)->TagTypeSig; fn read(&self, io:&mut dyn IoHandler, size:u32)->Result<TagValue>; fn write(&self, io:&mut dyn IoHandler, v:&TagValue)->Result<()>; }` with `Dup` supplied by `Clone` on the value, `Free` by `Drop`. `void*` tag payloads become `enum TagValue { Pipeline(Pipeline), U32(u32), Custom(Box<dyn CustomTag>), ... }` or `Box<dyn Any + Send + Sync>`. The test's `Ptr` payload `u32*` maps to `Custom`/`Any` downcast. |
| `cmsPluginMultiProcessElement` | uses the same `TagTypeHandler` trait, with `Read` returning `TagValue::Stage(Stage)`. `_cmsStageAllocPlaceholder(ctx, sig, nIn, nOut, EvalPtr, DupPtr, FreePtr, Data)` becomes `Stage { sig, n_in, n_out, imp: Box<dyn StageImpl> }` and `trait StageImpl { fn eval(&self, in:&[f32], out:&mut [f32]); fn box_clone(&self)->Box<dyn StageImpl>; }`. |
| `cmsPluginOptimization.OptimizePtr(cmsPipeline** Lut, Intent, *InFmt, *OutFmt, *Flags)` | `fn optimize(&self, lut:&mut Pipeline, intent:u32, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32) -> bool` (trait `OptimizationPlugin`). `_cmsPipelineSetOptimizationParameters(Lut, Eval16, Data, Free, Dup)` becomes `lut.set_optimization(Box<dyn Fn(&[u16], &mut [u16]) + Send + Sync>)`. |
| `cmsPluginRenderingIntent{Intent, Link, Description}` | `trait IntentPlugin { fn intent(&self)->u32; fn description(&self)->&str; fn link(&self, ctx, intents:&mut [u32], profiles:&[&Profile], bpc:&[bool], adapt:&[f64], flags:u32)->Result<Pipeline> }`. |
| `cmsPluginTransform` / `_cmsTransformFactory` (`xformPtr`, `UserData`, `FreePrivateDataFn`, `Lut`, formats, flags) | `trait TransformPlugin { fn factory(&self, lut:&mut Pipeline, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32) -> Option<Box<dyn TransformFn>> }` and `trait TransformFn { fn run(&self, input:&[u8], output:&mut [u8], pixels:u32, stride:Stride) }`. User data is owned by the `Box<dyn TransformFn>`. The `void* InputBuffer`/`OutputBuffer` become byte slices (the C code writes `Size` bytes where `Size` is pixel count, so its meaning is "pixel count"). |
| `cmsPluginHeader {ExpectedVersion, ReadPtr, WritePtr}` | `trait HeaderPlugin { fn max_version(&self)->u32; fn read(&self, ctx:&Context, p:&Profile, io:&mut dyn IoHandler)->bool; fn write(...)->bool; }`. The test checks "incomplete plug-in rejected" (NULL read or write callback). With traits both methods are mandatory, so these two assertions become compile-time guarantees and can be dropped, or retained as tests on a builder that takes `Option<fn>`. |
| `cmsIOHANDLER` (`Read/Seek/Tell/Write` function pointers; `void* stream`) | `trait IoHandler { fn read(&mut self, buf:&mut [u8], size, count)->usize; fn seek(&mut self, off:u32)->bool; fn tell(&self)->u32; fn write(&mut self, data:&[u8])->bool; }`. The header plugin deliberately leaves the cursor displaced, and the core must save and restore the position. Note `io->Read(io, buf, size, n)`. |
| `HeaderPluginContext/ReadCount/WriteCount/BadParameters` static globals | Test-local `Arc<AtomicU32>` / `Arc<Mutex<..>>` captured by the plugin struct (no `static mut`). |
| `ProfileUserData` (`_cmsGetProfileUserData`, `_cmsSetProfileUserData(Icc, Data, FreeFn)`) | `profile.set_user_data(Option<Box<dyn Any+Send+Sync>>)` and `profile.user_data()`. `Drop` replaces `FreeFn`. |
| `_cmsICCPROFILE*` cast from `cmsHPROFILE` | `Profile` is a struct. Tests that cast access crate-internal API (`pub(crate)` or `#[doc(hidden)]`). |
| `_cmsStageToneCurvesData{nCurves, TheCurves[]}` accessed via `cmsStageData` | `stage.as_tone_curves() -> Option<&[ToneCurve]>`. |
| `cmsFormatterDirection`, `cmsInterpFunction`, `cmsPluginMagicNumber`, `*Sig` | `enum Direction { Input, Output }`; magic and sigs removed (but the tag/tagtype `u32` signatures stay). |
| `TYPE_RGB_565` custom pixel type with bit 23 and `BYTES_SH(0)` | A `Format(u32)` newtype keeps the raw bit layout, so a plugin can claim unknown raw formats. |

Ownership notes:
- Contexts: C contexts are reference-chained manually (`cmsDupContext` copies chunks); a dup'd context must remain valid after the parent is deleted (tests delete `ctx` and `cpy` before using `cpy2`). `Arc` registries satisfy that. Profiles, transforms, curves and pipelines created "in" a context must hold a `Context` clone (or `Arc`) so the plugins they depend on stay alive. In particular `cmsOpenProfileFromMemTHR(cpy2, ...)` binds the plugin tag types at read time.
- Lifetimes: avoid lifetime params on `Context`. Plugins are `'static + Send + Sync` trait objects.

## 4. Numeric fidelity notes

Most checks use tolerances (0.001 to 0.01), but these snippets are exact and must be reproduced bit-for-bit, because they define the expected data of the differential tests.

1. RGB565 unpack. Doubles and `floor(x+0.5)`, not integer rounding:
```c
double r = floor(((double) (pixel & 31) * 65535.0) / 31.0 + 0.5);
double g = floor((((pixel >> 5) & 63) * 65535.0) / 63.0 + 0.5);
double b = floor((((pixel >> 11) & 31) * 65535.0) / 31.0 + 0.5);
wIn[2] = (cmsUInt16Number) r;  wIn[1] = (cmsUInt16Number) g;  wIn[0] = (cmsUInt16Number) b;
```
Note that the integer-valued `pixel & 31` is cast to double before multiplying by `65535.0`, while `g` and `b` multiply an `int` by a double constant (promoted to double: same result). Use `f64` arithmetic and `f64::floor` (`libm::floor` under no_std). Do not replace with integer math: `(v*65535+15)/31` may differ for some inputs.

2. RGB565 pack:
```c
r = (int) floor(( wOut[2] * 31) / 65535.0 + 0.5);
g = (int) floor(( wOut[1] * 63) / 65535.0 + 0.5);
b = (int) floor(( wOut[0] * 31) / 65535.0 + 0.5);
pixel = (r & 31) | (( g & 63) << 5) | ((b & 31) << 11);
```
`wOut[2]*31` is an `int` (u16 promoted) and `int / 65535.0` is a double division. The `& 31` / `& 63` masks matter for `wOut = 0xffff` (`r == 31`, in range). The test is a round-trip: input words `{0xffff, 0x1234, 0x0000, 0x33dd}` (as 16-bit pixels) pass through the null transform (`cmsFLAGS_NULLTRANSFORM` skips color conversion) and must equal the input, thus unroll then pack must be an exact identity on all 16-bit pixel values reachable by the test. Differential test it across all 65536 pixel values: `pack(unroll(p)) == p`.

3. Fake 1D float interpolator:
```c
if (Value[0] >= 1.0) { Output[0] = LutTable[p->Domain[0]]; return; }
val2 = p->Domain[0] * Value[0];     // u32 * f32 -> f32 (float arithmetic!)
cell = (int) floor(val2);           // floor of f32 promoted to double
```
`p->Domain[0] * Value[0]` is a `cmsUInt32Number * cmsFloat32Number`, so the `u32` is converted to `f32` and the product is rounded in `f32`. Rust: `(domain as f32) * v` then `(f64::from(val2)).floor() as i32`. Expect 0.55f * 10 = 5.5 -> cell 5 -> 0.5; 0.13f*10 = 1.3 -> 0.1; 0.9999f*10 = 9.999 -> cell 9 -> 0.9. The caller (curve eval float path) first clamps and may also have a different slot (`nSamples` vs `Domain`): reproduce whatever `cmsEvalToneCurveFloat` does with the supplied interpolator (not in this file).

4. Fake 3D 16-bit: pure integer, `0xFFFF - Input[k]` (use plain `u16` subtraction, which cannot underflow).

5. Parametric curves: the C code uses `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `pow` from libm and `M_PI` (`3.14159265358979323846`). In wasm32, `std` maps to the Rust `f64` methods, which call the platform libm (on `wasm32-unknown-unknown`, Rust's compiler-builtins/libm implementation, which may differ in last ulp from glibc/macOS libm). For bit-exact differential testing across platforms, compare with ulp tolerance (<= 1-2 ulp) for the transcendental functions, or use the `libm` crate consistently in the Rust build and in the harness. Eval path passes through `cmsEvalToneCurveFloat`, which for parametric curves at float precision calls the evaluator directly on `f64` (the result is cast to `f32`); tests check `|f32 - f64| < 0.001`.
   `Rec709Math`: forward `R <= P3*P4 ? R/P3 : pow((R-P2)/P1, P0)`, inverse `R <= P4 ? R*P3 : P1*pow(R, 1/P0) + P2`. Keep the exact parenthesization `(1/Params[0])` (integer literal 1 is promoted to a double: no integer division issue in Rust as long as `1.0 / p0` is used).
   Reverse curve: `cmsReverseToneCurve` for a parametric curve with a plugin type uses type `-Type` with the same parameters (a negative type function). This relies on `Params[0]` of 1 for `my_fns`.

6. Float Lab in `CheckMethodPackDoublesFromFloat`: `cmsLabEncoded2Float` converts `u16` Lab via V4 encoding (L = v*100/65280, a/b = v/257 - 128): `{0, 32768, 32768}` -> `L=0, a=b=0.0`. The first assertion is only a threshold test (>= 85 and >= 90 on channel 0 of a planar double CMYK output, 0..100 scale), but the pipeline result must match C to within tolerance for the 8-element output; `PLANAR_SH(1)` with 1 pixel means the output is stride-by-pixel-count (`cmyk[ch * pixelCount]`). Differential-test the full 4 values.

7. MPE negate: `1.0f - In[k]` in `f32`. The test compares with `1.0-In[0]` where `In[0]` is `f32` promoted to `double`, with tolerance 0.001.

8. Gray8 linearization transforms: `CheckOptimizationPlugin`, `CheckIntentPlugin` and `CheckMutexPlugin` push the u8 values `{10,20,30,40}` through an identity link or custom pipelines, so the 8-bit to 16-bit conversion (`FROM_8_TO_16(v) = (v<<8)|v`) and back (`FROM_16_TO_8` with `(((rgb) * 65281U + 8388608U) >> 24) & 0xFFFFU`) must be exact, otherwise `In != Out`. The identity gamma 1.0 builds a pipeline whose 16-bit eval (curve eval with linear interpolation or the 16-bit curve path) must be exact for these inputs. This is the numerically sensitive part: in C, with `cmsBuildGamma(ctx,1.0)`, the table is built through `cmsBuildParametricToneCurve(type 1)` and uses a 4096-entry (or smaller) table with `_cmsQuickSaturateWord(65535.0 * ...)`. With the optimization plugin, the pipeline is replaced by `Out[0]=In[0]`.

9. Interp3D plugin `Out[i] = 0xFFFF - In[2-i]`; without plugin, a 2-point CLUT identity on a "RGB cube" table interpolated with tetrahedral for 16 bits: `In=0x1234,0x5678,0x9ABC` must be reproduced exactly (`IsGoodWord` with tolerance 0). This verifies exact fixed-point tetrahedral interpolation (`FIXED_TO_INT`, `_cmsToFixedDomain`, `ROUND_FIXED_TO_INT`) at a 2-grid-point identity, which is the strictest numeric check in this file. The Rust tetrahedral/trilinear interpolation in `lcms_core::intrp` must reproduce it exactly. Verify the `IsGoodWord` tolerance (defined in testcms2.c, allows up to 0 or small `Max`).

10. Header plugin pass: the profile bytes `Data1`/`Data2` compared with `memcmp`. The marker `{0x4c,0x43,0x4d,0x53}` ('LCMS') is at offset 100 (ICC header reserved bytes 100..127). The profile ID (MD5) is computed over the profile with the header ID field zeroed: if the header plugin modifies bytes 100..103, the profile ID, if computed, must be computed after the plug-in write for parity with C (check in `cmsSaveProfileToMem`'s order: header write -> (plug-in) -> tag directory ...). Do not reorder.

## 5. wasm32 / no_std concerns

- `lcms-core` is `no_std + alloc`. Tests that use `std` (threads, files) belong in `lcms-std` or `std`-enabled integration tests. The core's own tests can use `#[cfg(test)] extern crate std`.
- File I/O: `cmsOpenProfileFromFileTHR(ctx, "test2.icc", "r")` appears in `CheckMethodPackDoublesFromFloat`. Use `include_bytes!("../../../littlecms/testbed/test2.icc")` plus `open_from_mem` in core-level tests, and the file route only in `lcms-std`.
- Threads/mutex: `CheckMutexPlugin` is dropped. Contexts and plugin registries are `Arc`-based, so `Send + Sync` bounds on every plugin trait object are required (the rayon path in `lcms-std`). For wasm32 without threads, `Arc` is still fine (atomics emulated or single-threaded). Avoid `std::sync::Mutex` in core. Use `spin`/`core::cell::RefCell` per cfg if interior mutability is needed. Global default context: a `static` needs `once_cell::race`/`spin::Once` in no_std.
- libm: `floor`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `pow` are not in `core`. Use the `libm` crate under no_std (`#[cfg(not(feature="std"))]`). Numeric differences from the C libm are possible in the last ulp (see section 4).
- Unaligned reads: `*(cmsUInt16Number*) accum` in `my_Unroll565` assumes alignment and native endianness. Use `u16::from_ne_bytes([accum[0], accum[1]])` (wasm32 is little-endian, like x86 and arm64).
- Allocation failure checks (`if (Ptr == NULL)`, `malloc failed`) disappear (`alloc` panics/aborts on OOM). A Rust `Result` still models "failed to read".
- Fixed-size stack arrays: `ICCIntents[256]` in `MyNewIntent` is unchecked against `nProfiles` (C limit is `cmsMAX_PROFILES`/255 in the callers); use a bounded `Vec` or an explicit check.
- `memset/memcmp/malloc/free` are replaced by `Vec<u8>` and slice comparison.
- Global mutable test state (`HeaderPluginContext`, counters, `ProfileUserDataFreeCount`) must become per-test `Arc<Atomic*>`. Cargo runs tests in parallel threads, and C statics would race.
- Time/SIMD: none in this file.
- Platform `#ifdef`: `CMSREGISTER` only. No platform-specific code.
- `printf`-style `Fail(...)` formatting becomes `assert!` messages.

## 6. Proposed port units

All units live in a Rust test tree (suggested: `lcms-core/tests/plugins/{context,interp,curves,formatters,tags,mpe,optimization,intent,transform,header,user_data}.rs`, with `lcms-std/tests/` for file and thread tests). They depend on the port of the library code being available (context, plugin traits, pipelines, profile IO), so they sit at the end of the port order. Unit list, in dependency order:

| Unit | Functions | Complexity | Reason | Est. C LOC | Depends on |
|---|---|---|---|---|---|
| `testplugin_context` | `DupContext`, `CheckSimpleContext`, `CheckAlarmColorsContext`, `CheckAdaptationStateContext`, (`CheckAllocContext` replaced by a drop/leak smoke test) | simple | State propagation only, no numeric content | 170 | context (cmscontext), alarm codes and adaptation state |
| `testplugin_userdata_mutex_replacement` | `FreeProfileUserData`, `CheckProfileUserData` (rewritten to `Drop` counting), a new threaded-transform smoke test in `lcms-std` replacing `CheckMutexPlugin` | simple | Ownership semantics, mechanical | 150 | profile placeholder, transform build (gray8), rayon in `lcms-std` |
| `testplugin_interp` | `Fake1Dfloat`, `Fake3D16`, `my_Interpolators_Factory`, `CheckInterp1DPlugin`, `CheckInterp3DPlugin` | complex | `f32` arithmetic in the fake interpolator, exact identity through default tetrahedral CLUT, depends on how curves/CLUT stages pick interpolators | 200 | intrp, tone curves, pipeline, CLUT stage |
| `testplugin_curves` | `my_fns`, `my_fns2`, `Rec709Math`, plugin descriptors, `CheckParametricCurvePlugin` | complex | libm determinism, inverse (negative) types, layered contexts | 180 | tone curve (cmsgamma) plugin, reverse curve |
| `testplugin_formatters` | `my_Unroll565`, `my_Pack565`, factories, `CheckFormattersPlugin` | complex | floor-rounding rules (section 4), raw format bit layout, null transform | 150 | packing (cmspack) plugin hook, transform |
| `testplugin_tags_mpe` | `Type_int_*`, tag plugin descriptors, `CheckTagTypePlugin`, `EvaluateNegate`, `StageAllocNegate`, `Type_negate_*`, `CheckMPEPlugin` | complex | Profile serialize/deserialize round trip, context-bound tag type lookup, failure without plugin, MPE stage placeholder | 330 | tag-type registry (cmstypes), profile IO (cmsio0/1), pipeline stages, io handler |
| `testplugin_opt_intent_xform` | `FastEvaluateCurves`, `MyOptimize`, `CheckOptimizationPlugin`, `MyNewIntent`, `CheckIntentPlugin`, `TrancendentalTransform`, `TransformFactory`, `CheckTransformPlugin` | complex | Pipeline introspection, mutable access to flags and formats, intent chaining, default intents call, 8-bit exactness | 300 | optimization framework (cmsopt), intents (cmscnvrt), transform (cmsxform), gamma estimate |
| `testplugin_header` | `Read/WriteHeaderPluginSample`, `HeaderPluginSample`, `CheckHeaderPlugin` | complex | Exact plugin call counts (1, 3, 5), IO cursor save/restore, version ceilings, memcmp of two serializations | 230 | profile save/open (cmsio0), IO handler trait, sRGB builtin profile, ICC version handling |
| `testplugin_pack_doubles` | `CheckMethodPackDoublesFromFloat` | complex | float planar double pack, Lab to CMYK through a real profile (test2.icc) | 70 | cmspack, cmsxform, Lab helpers, `test2.icc` bytes |

(Estimated C line counts are for the corresponding C portions, they total about 1780 and the original file about 1955.)

## 7. Suggested differential tests

The differential harness links the C build (via `cc` + a small FFI shim in a dev-only crate, since C ABI is not otherwise needed) and compares against Rust.

1. Context state: for random sequences of `{dup(with/without userdata), set alarm codes, set adaptation state}` compare observable state of the final context in both implementations (alarm codes, adaptation state value returned from `set(-1)`, user data tag). The C global default context must remain unchanged after c1 changes (`old1 == old2` check).
2. Interp1D plugin: for 11-point linear tables and random `x` in `[0,1]` (including 1.0, 0.9999, 0.0, 0.55) compare the output of the plugin-driven `eval_float` byte-for-byte (`f32::to_bits`). Include tables with `nEntries` in `{2, 3, 11, 256}` so `Domain[0]` differs from 10.
3. Interp3D plugin and default: with the CLUT identity cube and all corner and 10^5 random inputs, compare `Out[3]` exactly (u16) with the plugin (equal to `0xFFFF - In[2-i]`) and without (equals `In` for this identity cube, and compare against C for a random non-identity 2-grid table).
4. Parametric curves: for `x` in a dense grid in `[0,1]` for types {1000, 1010, 1020, 709 with Rec709 parameters `{1/0.45, 1/1.099, 0.099/1.099, 1/4.5, 0.018}`}, compare `eval_float` and the reversed curve against C. Use `f32` bit equality when both use the same libm, otherwise <= 2 ulp. Also compare against the table-built curve resulting from `cmsReverseToneCurve` (sampled 4096-point). Add unsupported type -> `-1.0` handling check.
5. RGB565: exhaustive 65536-pixel check `unroll` (C vs Rust, full `[u16;3]` equality), exhaustive 65536-word `pack` for each channel (all 65536 `wOut` values -> 5-bit and 6-bit result), and the full-transform null-transform round-trip on random buffers (sizes 1..64 pixels).
6. Tag type plugin: write `u32` payloads (random) with Rust, read them back with the C library with the same plugin installed through the shim (and vice versa), then compare the serialized profile bytes exactly (header, tag directory, padding, the tag type base `'tttH'` + 4 reserved bytes + the value). Without the plugin: reading the 'tttH' tag must yield an error/None in both.
7. MPE plugin: random `f32` triples through the negate stage; also compare serialized DToB3 tag bytes between C and Rust (`u16 Chans = 3` payload, MPE header with tag type 'mpet', `n/a`). Read without plugin must fail in both.
8. Optimization plugin: gray8 identity pipeline for all 256 inputs compared with C (including flags `cmsFLAGS_NOCACHE` set by the plugin and the formats passed through). Add a negative case (gamma 2.2 or 2-curve set) where `MyOptimize` returns false: output must equal C's regular optimized result.
9. Intent plugin: gray8 transform with gamma 3.0 and 0.1 links for all 256 inputs under intent 300 (passthrough) and `INTENT_PERCEPTUAL` (default path, must match C output bit-for-bit); also RGB profiles (sRGB to sRGB) under intent 300 to cover the `_cmsDefaultICCintents` fallthrough.
10. Full-transform plugin: gray8 output yields `0x42` fill; non-gray8 output (e.g. RGB8) falls back to the default transform and must equal C. Include `BYTES_SH(0)` float formats (e.g. the double-from-float test) to make sure an unrelated installed transform plugin does not interfere.
11. `CheckMethodPackDoublesFromFloat`: for an 8x8x8 Lab grid (encoded and float), transform Lab double to planar double CMYK with `test2.icc` and compare all four planes against C (`f64::to_bits`, or 1 ulp for libm differences). Planar layout with 1 pixel and with N pixels.
12. Header plugin: serialize an sRGB profile (ICC v5.0 header) with the header plug-in in both implementations and compare `Data1` bytes and `BytesNeeded` exactly, including the profile ID. Verify call-count tuple `(write_count after sizing, after first save, after second save) == (1, 3, 5)` and `read_count == 1`. This is internal structure that the Rust port should reproduce, since profile-size computation does a dry-run save, and each of the later saves does two header write calls (a sizing pass and a real pass). Check the rejected versions (0x05100000 with plugin, 0x04500000 and 0x05000000 without) return `Err` in the same cases as C. Check the IO cursor is restored after the plugin leaves it displaced (`io.tell()` value after the plugin call).
13. Profile user data: Drop-counting type tests described in section 1 (no C counterpart needed, since the C semantics are expressed by free-callback counts: 0 -> 1 on replace, 2 on clear, 3 on close).
14. Layered contexts: install plugin A in `ctx`, dup to `cpy`, install B, dup to `cpy2`, install C, and assert that A, B and C functions resolve in `cpy2`, but only A resolves in `ctx` and only A and B in `cpy`. Drop `ctx` and `cpy` before using `cpy2`.
15. Memory-related checks (replacement for `CheckAllocContext`): run all the tests above under `cargo miri` (native) or a counting `#[global_allocator]` test to prove no leaks after dropping all contexts.
