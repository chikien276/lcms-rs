# Little-CMS 2 to Rust: master porting plan

> **DECISION 2026-11-30 (user): GPL-3.0 plugins are EXCLUDED.** `plugins/fast_float` and `plugins/threaded` are GPL-3.0; the Rust port is MIT-only and must not port, translate, or consult their code. All `ff*`, `threaded-*` and `test-fastfloat-diff` units are marked `"excluded"` in `units.json`. `lcms-diff` compiles only `src/*.c` (no `plugins/`). Any later SIMD/threading work must be designed clean-room from the MIT core, not from the plugin sources. Disregard plugin-related text elsewhere in this plan.

Status: architecture baseline for the coding stages. The plan is based on 42 analysis specs in `docs/port/analysis/*.md`. The unit list is in `docs/port/units.json`, generated with validation: unique ids, every dependency resolves, no cycles, waves = longest dependency path.

Note: the global instruction to read `AGENTS.md` first could not be followed, because there is no `AGENTS.md` in this repository.

Fixed inputs, not up for debate here:

- Three crates. `lcms-core` is `no_std + alloc` and works on memory buffers only. `lcms-std` adds file I/O and optional rayon threading. `lcms-wasm` provides the wasm-bindgen JS API.
- The memory, mutex and error-handler plugins are removed. Rust uses its allocator and `Result`. Function-pointer plugins become traits.
- No C ABI. Output must be bit-identical to the C library wherever feasible, and is checked by differential tests against the C build.
- Complex units go to Sonnet coders and simple units go to Haiku coders.

---

## 1. Headline numbers

| | units | est. C LOC |
|---|---|---|
| Library, complex (Sonnet) | 97 | 26,068 |
| Library, simple (Haiku) | 65 | 16,535 |
| Tests and benches, complex (Sonnet) | 27 | 7,965 |
| Tests and benches, simple (Haiku) | 15 | 4,440 |
| **Total** | **204** | **55,008** |

- There are 20 waves (0 to 19). Library work finishes in wave 18 (`wasm-api`, `ps2-crd-api` in 17). Tests trail their subjects by one or two waves.
- Some estimates are lower than the real line counts: `diff-harness` and `wasm-api` are new code with `est_c_loc = 0`.
- Other estimates are higher, because analysts counted header macros and tables. The real C source is about 29k lines in `src`.

---

## 2. Crate and module layout

```
lcms-rs/                      (cargo workspace, edition 2021, MSRV 1.81)
  lcms-core/   #![no_std] extern crate alloc;  deps: libm (always), optional: none
  lcms-std/    std; deps: lcms-core, rayon (feature "threads"), criterion (dev)
  lcms-wasm/   cdylib; deps: lcms-core, wasm-bindgen, js-sys
  lcms-diff/   dev-only std crate: builds the C library with cc and exposes the reference; never published
  fuzz/        cargo-fuzz targets (native only)
```

### 2.1 lcms-core modules and their C sources

| Rust module | C source | Units (prefix) |
|---|---|---|
| `sig`, `format`, `types`, `error` | lcms2.h, lcms2_plugin.h, lcms2_internal.h, cmserr.c (part) | core-sig-consts, core-pixel-format, core-structs, core-error-log |
| `fixed`, `math` | lcms2_internal.h inline helpers, cmsplugin.c (fixed point), cmslut.c (quantize) | core-numeric |
| `cfmt` | vsnprintf replacement (cmsplugin/cmscgats/cmsps2) | core-cfmt |
| `context` (+ `Plugin` enum) | cmsplugin.c (context, dispatch), cmserr.c (plugin glue) | core-context |
| `io`, `io::codec` | cmsio0.c (NULL/memory handlers), cmsplugin.c (codec) | io-handlers, io-codec |
| `half` | cmshalf.c | core-half |
| `mtrx`, `md5`, `wtpnt` | cmsmtrx.c, cmsmd5.c, cmswtpnt.c | core-mtrx, core-md5, wtpnt |
| `pcs` | cmspcs.c | pcs-* |
| `cam02` | cmscam02.c | cam02-* |
| `gbd` | cmssm.c | cmssm-gbd |
| `intrp` | cmsintrp.c | intrp-* |
| `gamma` | cmsgamma.c | gamma-* |
| `lut` | cmslut.c | lut-* |
| `named` | cmsnamed.c | mlu-*, namedcolor-*, pseq-dict |
| `alpha` | cmsalpha.c | alpha-* |
| `pack` | cmspack.c | pack-*, unroll* |
| `cgats` | cmscgats.c (bytes only; include resolver trait) | cgats-* |
| `tagtypes` | cmstypes.c | types-* |
| `profile` | cmsio0.c (profile container, header, tag directory, save) | io0-* |
| `iccio` | cmsio1.c | io1-* |
| `opt` | cmsopt.c | opt-* |
| `xform` | cmsxform.c | xform-* |
| `intents` | cmscnvrt.c | intents-registry, pcs-conversion, icc-link, black-preserve-* |
| `gmt`, `samp` | cmsgmt.c, cmssamp.c | gmt-*, bp-* |
| `virt` | cmsvirt.c | virt-* |
| `ps2` | cmsps2.c | ps2-* |

### 2.2 lcms-std

| Module | Content | Units |
|---|---|---|
| `io` | `FileIo: IoHandler`, open and save profile from path or stream, `cmsfilelength` | std-file-io |
| `cgats` | `It8::load_file`, `save_file`, cube from file, `FsIncludeResolver` | std-file-io |
| `clock` | `SystemClock: Clock` | std-file-io |
| `threaded` | `RayonScheduler: Scheduler`, `threaded_extensions()` | threaded-scheduler |
| `cli` + bins | transicc, linkicc, psicc | utils-*, transicc-*, linkicc-bin, psicc-bin |
| examples | vericc, wtpt, roundtrip, mktiff8 | samples-tools |
| benches | criterion speed tests | bench-speed |
| tests | zoo, file-backed testbed variants | test-zoo |

### 2.3 lcms-wasm (unit `wasm-api`)

The JS surface is deliberately small. It is snake_case in Rust and camelCase in JS through `#[wasm_bindgen(js_name)]`.

- `Profile.fromBytes(u8[])`, `Profile.srgb()`, `.lab4(wp?)`, `.lab2()`, `.xyz()`, `.okLab()`, `.gray(wp, gamma)`, `.rgb(wp, primaries, gamma[3])`, `.toBytes()`, `.info(kind, lang, country)`, `.colorSpace`, `.pcs`, `.deviceClass`, `.version`, `.isIntentSupported(i, dir)`.
- `Transform.create(inProfile, inFormat, outProfile, outFormat, intent, flags)`, `.multi(profiles[], ...)`, `.proofing(...)`, `.apply(input: TypedArray, output: TypedArray, pixels)`, `.applyInPlace(buf, pixels)`, `.applyLines(...)`, `.toDeviceLink(version, flags)`.
- `It8.parse(u8[])`, `.toBytes()`, data and property accessors.
- `postscriptCsa`, `postscriptCrd`, `detectBlackPoint`, `detectTac`, `deltaE*`, and the CIECAM02 helpers.
- Format constants are exported as a frozen JS object (`TYPE_RGB_8`, ...).
- Errors become `JsError` with `{code, message}`. Warnings go to `console.warn`. The clock is a `JsDateClock` based on `js_sys::Date`.
- Aliases for the C typos (`cmsFLAGS_GAMUTCHECK`, `Paralellization`, ...) exist only in JS.

---

## 3. Core type and trait design

Unit `infra-workspace` writes these declarations, with `todo!()` bodies, before anything else. Coders must not change a public signature on their own initiative. If a signature is impossible, raise it in the unit report and the orchestrator will amend this file.

### 3.1 Errors

```rust
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {               // numeric values == cmsERROR_*
    Undefined = 0, File, Range, Internal, Null, Read, Seek, Write, UnknownExtension,
    ColorspaceCheck, AlreadyDefined, BadSignature, CorruptionDetected, NotSuitable,
}
#[derive(Clone, Debug)]
pub struct Error { pub code: ErrorCode, pub msg: alloc::borrow::Cow<'static, str> }
pub type Result<T> = core::result::Result<T, Error>;
macro_rules! cms_err { ($code:ident, $($fmt:tt)*) => { Error::new(ErrorCode::$code, alloc::format!($($fmt)*)) } }

/// Non-fatal diagnostics. C logs these and carries on.
pub trait LogSink: Send + Sync { fn log(&self, code: ErrorCode, msg: &str); }
```

The rules for C functions that log:

- C logs and returns NULL or FALSE: Rust returns `Err`.
- C logs and continues: Rust calls `ctx.warn(code, msg)` and returns `Ok`.

`Error` never panics. A panic in library code is a bug, except for `debug_assert!` on internal invariants.

### 3.2 Context

```rust
#[derive(Clone)]                          // Clone == cmsDupContext (cheap Arc clone + COW on register)
pub struct Context(alloc::sync::Arc<ContextInner>);

pub struct ContextInner {
    pub(crate) user_data: Option<Arc<dyn core::any::Any + Send + Sync>>,
    pub(crate) log: Option<Arc<dyn LogSink>>,
    pub(crate) alarm_codes: [AtomicU16; MAX_CHANNELS],   // default [0x7F00;3] + zeros
    pub(crate) adaptation_state: AtomicU64,               // f64 bits, default 1.0
    pub(crate) interp: Option<Arc<dyn InterpolatorFactory>>,         // single slot
    pub(crate) curves: Vec<Arc<dyn ParametricCurves>>,                // newest first
    pub(crate) formatters: Vec<Arc<dyn FormatterFactory>>,            // newest first
    pub(crate) tag_types: Vec<Arc<dyn TagTypeHandler>>,               // newest first
    pub(crate) mpe_types: Vec<Arc<dyn TagTypeHandler>>,               // newest first
    pub(crate) tags: Vec<(TagSig, TagDescriptor)>,                    // newest first
    pub(crate) intents: Vec<IntentEntry>,                             // newest first
    pub(crate) optimizers: Vec<Arc<dyn Optimizer>>,                   // newest first
    pub(crate) xform_factories: Vec<Arc<dyn TransformFactory>>,       // newest first
    pub(crate) scheduler: Option<SchedulerEntry>,                     // single slot
    pub(crate) header: Option<HeaderEntry>,                           // single slot (icc_version + handler)
}

impl Context {
    pub fn new() -> Self;                                   // == cmsCreateContext(NULL, NULL)
    pub fn with_user_data(d: Arc<dyn Any + Send + Sync>) -> Self;
    pub fn register(&mut self, p: Plugin) -> Result<()>;    // Arc::make_mut (COW); prepend or replace semantics as in C
    pub fn register_all(&mut self, ps: impl IntoIterator<Item = Plugin>) -> Result<()>; // partial registration on failure, like C
    pub fn unregister_plugins(&mut self);
    pub fn user_data(&self) -> Option<&(dyn Any + Send + Sync)>;
    pub fn set_log_sink(&mut self, s: Option<Arc<dyn LogSink>>);
    pub fn set_alarm_codes(&self, c: &[u16; MAX_CHANNELS]);  // &self: atomics; visible to existing transforms (C semantics)
    pub fn alarm_codes(&self) -> [u16; MAX_CHANNELS];
    pub fn set_adaptation_state(&self, d: f64) -> f64;       // d < 0 queries only, returns previous
    pub(crate) fn warn(&self, code: ErrorCode, msg: &str);
}
impl Default for Context { fn default() -> Self { Context::new() } }

pub enum Plugin {
    Interpolation(Arc<dyn InterpolatorFactory>),
    ParametricCurves(Arc<dyn ParametricCurves>),
    Formatters(Arc<dyn FormatterFactory>),
    TagType(Arc<dyn TagTypeHandler>),
    MultiProcessElement(Arc<dyn TagTypeHandler>),
    Tag { sig: TagSig, desc: TagDescriptor },
    RenderingIntent { intent: u32, description: String, link: Arc<dyn IntentLinker> },
    Optimization(Arc<dyn Optimizer>),
    Transform(Arc<dyn TransformFactory>),
    Parallelization { max_workers: i32, flags: u32, scheduler: Arc<dyn Scheduler> },
    Header { icc_version: u32, handler: Arc<dyn HeaderHandler> },
}
```

Every library entry point that took `cmsContext` takes `&Context`. There is no global context and no `THR` suffix. The C NULL context maps to `Context::default()`, and `lcms-wasm` keeps one lazily created default.

Built-in tables are never stored in the Context. They are `static` slices in the owning module, searched after the plugin list. Keep the C search order exactly.

### 3.3 I/O

```rust
pub trait IoHandler {
    fn read(&mut self, buf: &mut [u8]) -> Result<()>;      // exact read: size*count semantics folded in by caller
    fn seek(&mut self, pos: u32) -> Result<()>;
    fn tell(&self) -> u32;
    fn write(&mut self, data: &[u8]) -> Result<()>;
    fn reported_size(&self) -> u32;                        // ReportedSize
    fn used_space(&self) -> u32;                           // UsedSpace
    fn physical_file(&self) -> Option<&str> { None }
}
pub struct MemIo { /* read-only borrowed or owned Vec, write-capped */ }
pub struct NullIo { /* size counting */ }
pub trait Clock: Send + Sync { fn now_utc(&self) -> DateTime; }   // core has FixedClock(DateTime)
// codec: free functions over &mut dyn IoHandler: read_u16, read_u32, read_s15f16, write_xyz, read_type_base, write_alignment, ...
```

### 3.4 Pixel formats and formatters

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] #[repr(transparent)]
pub struct PixelFormat(pub u32);        // bit layout == C; T_* accessors as const fn methods; bytes()==0 means f64

pub struct TransformInfo<'a> { pub in_fmt: PixelFormat, pub out_fmt: PixelFormat, pub ctx: &'a Context, pub flags: u32 }

/// Unroll: reads one pixel at `pos`, fills `w`, returns the position of the next pixel.
pub type Unroll16 = fn(info: &TransformInfo, w: &mut [u16; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize;
pub type Pack16   = fn(info: &TransformInfo, w: &[u16; MAX_CHANNELS],     buf: &mut [u8], pos: usize, stride: u32) -> usize;
pub type UnrollF  = fn(info: &TransformInfo, w: &mut [f32; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize;
pub type PackF    = fn(info: &TransformInfo, w: &[f32; MAX_CHANNELS],     buf: &mut [u8], pos: usize, stride: u32) -> usize;
#[derive(Clone)]
pub enum Formatter { In16(Unroll16), InFloat(UnrollF), Out16(Pack16), OutFloat(PackF),
                     Dyn16In(Arc<dyn Fn(&TransformInfo,&mut [u16;16],&[u8],usize,u32)->usize + Send + Sync>), /* ... and the other three Dyn variants */ }
pub enum Direction { Input, Output }
pub trait FormatterFactory: Send + Sync { fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter>; }
```

`stride` means what the C `Stride` argument means: bytes per plane for planar formats. All loads and stores use `from_ne_bytes`/`to_ne_bytes` on slices. Never cast a pointer. Index arithmetic is done in `u32` the way C does it, then converted to `usize`, then the slice is indexed with bounds checks.

### 3.5 Interpolation

```rust
pub struct InterpParams {             // owns NO table
    pub flags: u32, pub n_inputs: u32, pub n_outputs: u32,
    pub n_samples: [u32; MAX_INPUT_DIMENSIONS], pub domain: [u32; MAX_INPUT_DIMENSIONS], pub opta: [u32; MAX_INPUT_DIMENSIONS],
    pub interp: Interpolator,
}
#[derive(Clone)]
pub enum Interpolator {
    L16(fn(&InterpParams, table: &[u16], input: &[u16], out: &mut [u16])),
    F32(fn(&InterpParams, table: &[f32], input: &[f32], out: &mut [f32])),
    Dyn16(Arc<dyn Fn(&InterpParams, &[u16], &[u16], &mut [u16]) + Send + Sync>),
    DynF32(Arc<dyn Fn(&InterpParams, &[f32], &[f32], &mut [f32]) + Send + Sync>),
}
impl InterpParams {
    pub fn new(ctx: &Context, n_samples: &[u32], n_in: u32, n_out: u32, flags: u32) -> Result<Self>; // _cmsComputeInterpParamsEx
    #[inline] pub fn eval16(&self, t: &[u16], i: &[u16], o: &mut [u16]);
    #[inline] pub fn eval_f32(&self, t: &[f32], i: &[f32], o: &mut [f32]);
}
pub trait InterpolatorFactory: Send + Sync { fn make(&self, n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator>; }
```

### 3.6 Tone curves

```rust
#[derive(Clone)]
pub enum CurveSegment {
    Parametric { x0: f32, x1: f32, ty: i32, params: [f64; 10] },
    Sampled    { x0: f32, x1: f32, points: Vec<f32> },
}
pub type ParamEval = Arc<dyn ParametricCurves>;          // built-ins are a static impl
pub trait ParametricCurves: Send + Sync {
    fn types(&self) -> &[(i32 /*type, positive*/, u32 /*n params*/)];
    fn eval(&self, ty: i32, params: &[f64; 10], r: f64) -> f64;
}
#[derive(Clone)]
pub struct ToneCurve {
    pub(crate) interp: InterpParams,                         // over table16
    pub(crate) segments: Vec<CurveSegment>,
    pub(crate) seg_interp: Vec<Option<InterpParams>>,        // for Sampled segments (table = points)
    pub(crate) evals: Vec<Option<ParamEval>>,
    pub(crate) table16: Arc<[u16]>,
}
impl ToneCurve {
    pub fn build_parametric(ctx: &Context, ty: i32, params: &[f64]) -> Result<Self>;
    pub fn build_segmented(ctx: &Context, segs: &[CurveSegment]) -> Result<Self>;
    pub fn build_tabulated16(ctx: &Context, values: &[u16]) -> Result<Self>;
    pub fn build_tabulated_f32(ctx: &Context, values: &[f32]) -> Result<Self>;
    pub fn build_gamma(ctx: &Context, g: f64) -> Result<Self>;
    pub fn eval_f32(&self, v: f32) -> f32;
    pub fn eval16(&self, v: u16) -> u16;
    pub fn reverse(&self, ctx: &Context) -> Result<Self>;
    pub fn reverse_ex(&self, ctx: &Context, n: u32) -> Result<Self>;
    pub fn join(ctx: &Context, x: &Self, y: &Self, n: u32) -> Result<Self>;
    pub fn smooth(&mut self, lambda: f64) -> bool;
    pub fn table16(&self) -> &[u16];
    #[doc(hidden)] pub fn table16_mut(&mut self) -> &mut [u16];  // test-only poke (Arc::make_mut)
    // linear/monotonic/descending/estimate_gamma/parametric_type/segment/...
}
```

### 3.7 Stages and pipelines

```rust
pub enum ClutTable { U16(Arc<[u16]>), F32(Arc<[f32]>) }
pub struct ClutData { pub table: ClutTable, pub params: InterpParams, pub n_entries: u32 }
pub enum StageData {
    Identity,
    Curves(Vec<ToneCurve>),
    Matrix { coeffs: Vec<f64>, offset: Option<Vec<f64>> },   // rows*cols row-major
    Clut(ClutData),
    Lab2Xyz, Xyz2Lab, ClipNegatives,
    NamedColor { list: Arc<NamedColorList>, use_pcs: bool },
    Custom(Box<dyn StageImpl>),
}
pub struct Stage { pub ty: StageSig, pub implements: StageSig, pub n_in: u32, pub n_out: u32, pub data: StageData }
pub trait StageImpl: Send + Sync {
    fn eval(&self, input: &[f32], out: &mut [f32]);
    fn box_clone(&self) -> Box<dyn StageImpl>;
    fn as_any(&self) -> &dyn core::any::Any;
}
pub trait OptimizedEval16: Send + Sync {
    fn eval16(&self, input: &[u16], out: &mut [u16]);
    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>>;   // None == C DupDataFn NULL => dropped on dup
}
pub struct Pipeline {
    pub(crate) stages: Vec<Stage>, pub(crate) n_in: u32, pub(crate) n_out: u32,
    pub(crate) eval16: Option<Box<dyn OptimizedEval16>>,       // None => evaluate stages (_LUTeval16)
    pub(crate) save_as_8bits: bool,
}
impl Pipeline {
    pub fn new(n_in: u32, n_out: u32) -> Result<Self>;
    pub fn insert_stage(&mut self, at: StageLoc, s: Stage) -> Result<()>;   // StageLoc::{Begin, End}
    pub fn unlink_stage(&mut self, at: StageLoc) -> Option<Stage>;
    pub fn cat(&mut self, other: &Pipeline) -> Result<()>;
    pub fn eval16(&self, i: &[u16], o: &mut [u16]);
    pub fn eval_f32(&self, i: &[f32], o: &mut [f32]);
    pub fn eval_reverse_f32(&self, target: &[f32], result: &mut [f32], hint: Option<&[f32]>) -> bool;
    pub fn stages(&self) -> &[Stage]; pub fn stages_mut(&mut self) -> &mut Vec<Stage>;
    pub fn check_and_retrieve(&self, sigs: &[StageSig]) -> Option<Vec<usize>>;
    pub fn set_optimized(&mut self, e: Box<dyn OptimizedEval16>);
}
// Samplers: FnMut(&[u16], &mut [u16]) -> bool  (false == abort, C returned 0)
```

### 3.8 Tags and profiles

```rust
pub enum TagValue {
    Xyz(CieXyz), Chromaticity(CieXyYTriple), Curve(ToneCurve), Vcgt([ToneCurve; 3]), Mlu(Mlu), Lut(Pipeline),
    NamedColors(NamedColorList), ColorantOrder(Vec<u8>), ProfileSeq(Seq), IccData(IccData),
    Measurement(MeasurementConditions), ViewingConditions(ViewingConditions), Screening(Screening),
    UcrBg(UcrBg), CrdInfo(Mlu /*x? see cmstypes-b*/ ), Dict(Dict), DateTime(DateTime), Signature(u32),
    U8Array(Vec<u8>), U16Array(Vec<u16>), U32Array(Vec<u32>), U64Array(Vec<u64>), F64Array(Vec<f64>) /* s15/u16 fixed arrays, chad */,
    VideoSignal(VideoSignalType), Mhc2(Mhc2), Custom(Box<dyn core::any::Any + Send + Sync>),
}
pub struct HandlerCx<'a> { pub ctx: &'a Context, pub icc_version: u32 }
pub trait TagTypeHandler: Send + Sync {
    fn signature(&self) -> TagTypeSig;
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32 /*n_items*/)>;
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()>;
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue>;      // usually Clone
}
pub struct TagDescriptor {
    pub elem_count: u32, pub supported_types: &'static [TagTypeSig],   // plugins: Vec via Cow
    pub decide_type: Option<fn(icc_version: f64, v: &TagValue) -> TagTypeSig>,
}
pub struct TagSlot {
    pub sig: TagSig, pub linked: Option<TagSig>, pub offset: u32, pub size: u32, pub save_as_raw: bool,
    pub(crate) cooked: core::cell::OnceCell<Arc<TagValue>>,  // lazy decode cache
    pub(crate) raw: Option<Vec<u8>>, pub(crate) handler: Option<Arc<dyn TagTypeHandler>>,
}
pub struct Profile {
    pub(crate) ctx: Context, pub(crate) io: Option<Box<dyn IoHandler + Send>>,
    pub(crate) header: IccHeader, pub(crate) created: DateTime, pub(crate) tags: Vec<TagSlot>,  // <= MAX_TABLE_TAG (100)
    pub(crate) is_write: bool, pub(crate) user_data: Option<Box<dyn Any + Send>>,
}
impl Profile {
    pub fn open_mem(ctx: &Context, bytes: &[u8]) -> Result<Self>;          // copies bytes into an owned MemIo
    pub fn open_io(ctx: &Context, io: Box<dyn IoHandler + Send>, write: bool) -> Result<Self>;
    pub fn placeholder(ctx: &Context) -> Self;
    pub fn read_tag(&self, sig: TagSig) -> Result<Option<Arc<TagValue>>>;
    pub fn write_tag(&mut self, sig: TagSig, v: Option<TagValue>) -> Result<()>;   // None == delete
    pub fn read_raw_tag(&self, sig: TagSig) -> Result<Option<Vec<u8>>>;
    pub fn write_raw_tag(&mut self, sig: TagSig, data: &[u8]) -> Result<()>;
    pub fn link_tag(&mut self, sig: TagSig, dest: TagSig) -> Result<()>;
    pub fn save_to_vec(&self, clock: &dyn Clock) -> Result<Vec<u8>>;
    pub fn save_to_io(&self, io: &mut dyn IoHandler, clock: &dyn Clock) -> Result<u32>;
    pub fn compute_md5_id(&mut self) -> Result<()>;
}
pub trait HeaderHandler: Send + Sync {
    fn read(&self, p: &mut Profile, io: &mut dyn IoHandler) -> bool;
    fn write(&self, p: &Profile, io: &mut dyn IoHandler) -> bool;
}
```

A `Profile` is `Send` but not `Sync`, because of the `OnceCell` cache. Transforms copy the pipelines they need, so they never hold a `Profile`.

### 3.9 Transforms, intents, optimizers, scheduling

```rust
pub struct Transform {
    pub(crate) ctx: Context,
    pub(crate) in_fmt: PixelFormat, pub(crate) out_fmt: PixelFormat, pub(crate) flags: u32,
    pub(crate) lut: Option<Pipeline>, pub(crate) gamut_check: Option<Pipeline>,
    pub(crate) from_input: Option<Formatter>, pub(crate) to_output: Option<Formatter>,
    pub(crate) kernel: Kernel,                                   // which xform runner
    pub(crate) cache_in: [u16; MAX_CHANNELS], pub(crate) cache_out: [u16; MAX_CHANNELS],  // seed only; per-call copy
    pub(crate) entry_cs: ColorSpaceSig, pub(crate) exit_cs: ColorSpaceSig,
    pub(crate) entry_wp: CieXyz, pub(crate) exit_wp: CieXyz,
    pub(crate) sequence: Option<Seq>, pub(crate) input_colorants: Option<NamedColorList>, pub(crate) output_colorants: Option<NamedColorList>,
    pub(crate) rendering_intent: u32, pub(crate) adaptation_state: f64,
    pub(crate) worker: Option<SchedulerEntry>,
}
pub enum Kernel { Builtin(fn(&Transform, &[u8], &mut [u8], u32 /*ppl*/, u32 /*lines*/, &Stride)),
                  Plugin(Box<dyn TransformKernel>) }
pub trait TransformKernel: Send + Sync {
    fn run(&self, x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride);
    fn run_in_place(&self, x: &Transform, buf: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
        let tmp = buf.to_vec(); self.run(x, &tmp, buf, ppl, lines, stride)
    }
}
impl Transform {
    pub fn new(ctx: &Context, input: &Profile, in_fmt: PixelFormat, output: Option<&Profile>, out_fmt: PixelFormat, intent: u32, flags: u32) -> Result<Self>;
    pub fn new_multiprofile(ctx: &Context, ps: &[&Profile], in_fmt: PixelFormat, out_fmt: PixelFormat, intent: u32, flags: u32) -> Result<Self>;
    pub fn new_extended(ctx: &Context, ps: &[&Profile], bpc: &[bool], intents: &[u32], adapt: &[f64],
                        gamut: Option<&Profile>, gamut_pcs_pos: u32, in_fmt: PixelFormat, out_fmt: PixelFormat, flags: u32) -> Result<Self>;
    pub fn new_proofing(...) -> Result<Self>;
    pub fn apply(&self, input: &[u8], out: &mut [u8], pixels: u32);
    pub fn apply_in_place(&self, buf: &mut [u8], pixels: u32);
    pub fn apply_line_stride(&self, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, bpl_in: u32, bpl_out: u32, bpp_in: u32, bpp_out: u32);
    pub fn change_buffers_format(&mut self, in_fmt: PixelFormat, out_fmt: PixelFormat) -> Result<()>;
}
pub trait IntentLinker: Send + Sync {
    fn link(&self, ctx: &Context, intents: &[u32], profiles: &[&Profile], bpc: &[bool], adapt: &[f64], flags: u32) -> Result<Pipeline>;
}
pub trait Optimizer: Send + Sync {
    /// Returns true if it optimized. May replace the pipeline and change the formats or flags (C in/out params).
    fn optimize(&self, ctx: &Context, lut: &mut Pipeline, intent: u32, in_fmt: &mut PixelFormat, out_fmt: &mut PixelFormat, flags: &mut u32) -> bool;
}
pub trait TransformFactory: Send + Sync {
    fn make(&self, ctx: &Context, lut: &mut Option<Pipeline>, in_fmt: &mut PixelFormat, out_fmt: &mut PixelFormat, flags: &mut u32)
        -> Option<Box<dyn TransformKernel>>;
}
pub trait Scheduler: Send + Sync {
    fn run(&self, x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride, kernel: &dyn Fn(&WorkSlice, &[u8], &mut [u8]));
}
```

**In-place transforms.** `apply_in_place` uses the same buffer for the read cursor and the write cursor. The two accesses happen in sequence: unroll pixel *i* with `&buf`, then pack pixel *i* with `&mut buf`. This is sound because C requires the output pixel to be no larger than the input pixel, which is checked. Built-in kernels implement in-place directly. Plugin kernels get the copy fallback shown above.

---

## 4. Conventions for all coders

### 4.1 Numeric fidelity (non-negotiable)

1. **Shared helpers come from `lcms_core::fixed`.** That includes `quick_floor`, `quick_floor_word`, `quick_saturate_word`, `to_fixed_domain`, `from_fixed_domain`, `fixed_to_int`, `fixed_rest_to_int`, `round_fixed_to_int`, `from_8_to_16`, `from_16_to_8`, `double_to_s15f16`, `s15f16_to_double`, `double_to_u8f8`, `quantize_val` and `lerp_u16` (LinearInterp). Do not re-implement them locally.
   - `quick_floor` is the 2^36·1.5 magic-number floor, implemented as `((v + MAGIC).to_bits() as u32 as i32) >> 16`.
   - It is *not* `floor`: it rounds up when the fraction is within 2^-17 of the next integer. Its NaN result is well defined and matches x86 C.
   - The reference C build does not define `CMS_DONT_USE_FAST_FLOOR`.
2. **Keep the C precision of every intermediate.**
   - `float` in C is `f32` in Rust and `double` is `f64`. Write the promotions explicitly, e.g. `(x as f64) * 65535.0`.
   - An unsuffixed C literal is `f64`. An `F`-suffixed literal is `f32`.
   - Keep the C association order: `a + b + c` means `(a + b) + c`.
   - Never use `mul_add`, `f32::clamp`, `f64::min`/`max` or `powi`. Write the C ternary as written, because NaN behaviour differs.
3. **Integer semantics.**
   - C signed overflow that the code relies on becomes `wrapping_*`.
   - C `>>` on a signed int is an arithmetic shift, so use `i32 >> n`. On unsigned it is a logical shift.
   - Make C's implicit `u32`/`i32` mixing explicit with `as` casts in the same order as C.
   - Build with `overflow-checks = true` in test and fuzz profiles. A panic there marks a missing `wrapping_`.
4. **Float to int.** For in-range values, replicate the C cast exactly (`as` truncates toward zero). Out-of-range values are UB in C. Rust saturates, and the differential corpus excludes those inputs (D9).
5. **Transcendentals.** All of them go through `lcms_core::math` (`pow`, `exp`, `log`, `log10`, `sqrt`, `cbrt`, `sin`, `cos`, `atan`, `atan2`, `floor`, `ceil`, `fabs`, `floorf`, `ceilf`, `powf`, plus `fabsf`, `sqrtf`, `sinf`, `fmod`). There are two modes, both 0 ulp:
   - **Default (`libm` crate, every target incl. wasm32).** Results are identical on all targets. The shimmed C reference of `lcms-diff` is routed to the same functions (D1, `ref_libm.h` -> `lcmsref_*` -> `lcms_core::math`).
   - **Feature `system-libm` (native only, `compile_error!` on wasm32; on by default in `lcms-std`).** Each function calls the platform C math library through `extern "C"`, so results are bit-identical to an unmodified C Little-CMS built on the same host (user decision 2026-12-01). The FFI lives in one audited module, `math::sys` (PLAN 4.4 exception).
   - Turn it off in `lcms-std` with `default-features = false` / `--no-default-features`.
6. **Constants.** Copy them verbatim from C, such as the truncated pi `3.141592654` in cam02 and the Robertson table. Never substitute `core::f64::consts`.
7. **Bit-exact by default.** Any tolerance needs a comment `// FIDELITY: <reason>` and an entry in the unit report.

### 4.2 Quirk policy (D10)

- **Replicate** every C behaviour that shows in output bytes or return values: stale state, odd rounding, unsorted keyword tables, truncation lengths, dictionary order reversal, and similar.
- **Fix** undefined behaviour and memory-safety bugs: out-of-bounds reads, uninitialised reads, NULL dereferences, infinite tag-link cycles, `channels+extra > 16` overflows.
  - Pick the closest well-defined behaviour, e.g. clamp the index or return `Err`/`None`.
  - Mark the code `// DIVERGENCE(Dn): ...`.
  - List the divergence in `docs/port/DIVERGENCES.md`. The first unit that hits one creates the file.
- The analysis spec of each unit names the quirks. When it says "replicate", replicate.

### 4.3 no_std rules

- `lcms-core` starts with `#![no_std]` and `extern crate alloc`. It must not use `std`, `HashMap`, or `f64::floor`/`sqrt` methods: use `math::`.
- It may use `core::cell::OnceCell`, `core::sync::atomic`, `alloc::{vec, string, boxed, sync::Arc, borrow::Cow, collections::BTreeMap}`.
- CI builds `--target wasm32-unknown-unknown --no-default-features`.
- **Allocation caps.** Use `crate::alloc_util::try_vec(n, cap)`, which calls `try_reserve` with the cap. Use it for any size that comes from untrusted input. Caps: 512 MiB total, like C's `MAX_MEMORY_FOR_ALLOC`. The tag size must also fit in the remaining I/O bytes.
- No recursion deeper than 16, except the interpolation N-D recursion (at most 15). No stack arrays larger than 4 KiB: anything bigger goes in a `Vec`/`Box` (the wasm stack is 1 MiB).
- `lcms-core` has no globals except `static` immutable tables.

### 4.4 Unsafe policy

- `lcms-core` uses `#![forbid(unsafe_code)]` (`deny` when feature `system-libm` is on, see the next bullet). The exception is:
  - `math::sys` (feature `system-libm`, native only): the `extern "C"` declarations of the platform libm and their one-line safe wrappers. Plain by-value float calls, one module-level `// SAFETY:` argument; nothing else in the crate may be `unsafe`.
- `lcms-std` has no unsafe code.
- No `transmute`, no `static mut`, no raw pointers anywhere else.

### 4.5 Naming and structure

- Rust names are snake_case and drop the `cms`/`_cms` prefix and the `THR` suffix: `cmsCreateTransformTHR` becomes `Transform::new`, `_cmsQuickSaturateWord` becomes `fixed::quick_saturate_word`, `cmsEvalToneCurve16` becomes `ToneCurve::eval16`.
- Private C `static` helpers keep their C name in snake_case so specs stay searchable: `ComputeIncrementsForChunky` becomes `compute_increments_for_chunky`.
- Each Rust fn ported from C carries a doc line `/// C: \`FunctionName\` (src/file.c)`. Reviewers grep for it to confirm coverage.
- C typos are fixed in Rust names (`check_and_retrieve_stages`, `parallelization`). C names stay in the `/// C:` doc line.
- One unit maps to one or more files under its module. Do not edit another unit's files except to replace a `STUB` you own, or to append rows to a registry table when told to do so.

### 4.6 The STUB convention (cross-wave forward references)

A few real call cycles exist in C:

- `xform` → `intents` → `xform` (K-preserving intents build transforms)
- `xform` → `gmt` (gamut check)
- `icc-link` → `samp` (black point compensation)
- `opt-registry` → the optimizers
- `pack-registry` → profile getters

When your unit needs a function owned by a unit in the same or a later wave:

1. Put the exact signature given in this plan, or derived from the C prototype, in the owner's module.
2. Give it the body `todo!("STUB(owner-unit-id)")` and a `// STUB(owner-unit-id)` marker.
3. The owning unit replaces it.

Tests that hit a stub are `#[ignore = "STUB(owner)"]` until then. The orchestrator greps for `STUB(` at the end of each wave.

### 4.7 Tests and differential testing

**Per-unit tests.** Each unit ships:

- `#[cfg(test)]` unit tests with hand-computed or C-captured values.
- Differential tests in `lcms-diff/tests/<module>.rs` that drive the Rust function and the C function with the same inputs through `proptest`, comparing bit for bit.

**Exhaustiveness.**

- When the domain is 2^16 or smaller, test it exhaustively: u16 inputs, half floats, 8-bit LUTs.
- When it is larger, use `proptest` with 10^5 cases plus edge cases: 0, 0xFFFF, ±0, subnormals, values near 1.0 and near the grid nodes, NaN only where the spec says it is defined.

**Ignored tests.** Slow exhaustive tests are `#[ignore]` and run in the nightly CI job.

**The `lcms-diff` crate (unit `diff-harness`).**

- `build.rs` compiles `src/*.c` unmodified with `cc`:
  ```
  -O2 -std=c99 -ffp-contract=off -fno-fast-math -fno-strict-aliasing
  -DCMS_NO_REGISTER_KEYWORD
  -include lcms-diff/c/ref_libm.h
  ```
  - On x86-64 add `-msse2 -mfpmath=sse`.
  - `CMS_DONT_USE_FAST_FLOOR`, `CMS_NO_HALF_SUPPORT` and `CMS_USE_BIG_ENDIAN` are left undefined.
- `ref_libm.h` `#define`s `pow`, `exp`, `log`, `log10`, `sqrt`, `cbrt`, `sin`, `cos`, `atan`, `atan2`, `floor`, `ceil`, `fabs`, `powf`, `floorf` and `ceilf` to `lcmsref_*` symbols. `lcms-diff` exports those from Rust as `#[no_mangle] extern "C"` functions that call the same `libm` crate (D1).
- Static C functions are reached through shim translation units (`lcms-diff/c/shim_pack.c` and similar) that `#include "../../littlecms/src/cmspack.c"` and export `ref_Unroll4Bytes` etc. No C source is edited.
- The C side gets a fixed clock: the shim overrides `time()` via `-Dtime=lcmsref_time`. Profile dates and IDs are therefore deterministic, and saved profiles compare byte for byte.
- Helpers: `assert_bits_eq!(rust, c)` reports the first mismatching index with hex dumps; `assert_ulps!(a, b, n)` exists for documented `FIDELITY` exceptions only; `fmt_strategy()` covers all `TYPE_*` constants; `pixels_strategy(fmt, n)`.
- How to run:
  - `cargo test -p lcms-diff` for the fast set.
  - `cargo test -p lcms-diff -- --include-ignored` for the exhaustive set.
  - `cargo test -p lcms-core --target wasm32-unknown-unknown` with `wasm-bindgen-test` runs the pure-Rust tests on wasm. Its golden vectors are captured from `lcms-diff` into `lcms-core/tests/golden/*.bin` by `cargo run -p lcms-diff --bin capture`.
- **Two reference builds (numeric-fidelity modes).**
  - *Shimmed* (everything above): `lcms2ref`, libm calls routed to `lcms_core::math` via `ref_libm.h`/`libm_export.rs`. It holds in both libm modes and keeps the existing `lcms-diff/tests/*.rs` valid whichever libm lcms-core uses. `lcms-diff` has a default feature `system-libm` that builds lcms-core with the platform libm.
  - *Stock* (`lcms2stock`, `build_stock` in `lcms-diff/build.rs`): `src/*.c` with the same flags but NO `ref_libm.h`, no shims and the real `time()`, so C resolves `pow` etc. to the platform libm. Its external symbols collide with `lcms2ref`, so they are renamed `lcmsstock_<name>` with `-D` macros; the list comes from `nm -g` of a first compile pass (needs `nm` on PATH). It also passes `-fmath-errno`: Apple clang defaults to `-fno-math-errno` and then rewrites `pow(x,0.5)` to `sqrt(x)`, which differs from libm `pow` by up to 1 ulp and no other implementation can follow; GCC on Linux and ISO C default to errno on.
  - `lcms-diff/tests/stock_c_fidelity.rs` (requires feature `system-libm`; empty otherwise) compares bit-for-bit: sRGB<->Lab 16-bit and float transforms, every parametric curve type (+/-1..8, 108, 109; f32 ramp and all 65536 u16), CIECAM02 forward/reverse, gamma detection, black point detection, and transforms through the v4/v2 LUT testbed fixtures (`include_bytes!`). It extends, never replaces, the shimmed tests.
  - Rust-vs-stock is expected to be exact only with `system-libm` on the same host; with the `libm` crate, 1-ulp differences against stock C are possible and are not a defect.
- **Platform scope.** The reference host is x86-64 Linux in CI. Everything also runs on arm64 macOS.

**Testbed ports.** These are the `test-*` units:

- `testcms2.c` checks become `lcms-core/tests/*.rs`. File-backed variants go in `lcms-std/tests`.
- Fixtures (`testbed/*.icc`) are embedded with `include_bytes!`.
- The checks keep their C tolerances. Wherever a C function can be called, the test also adds a bit-exact differential assertion.

---

## 5. Build waves

Bold marks a Sonnet (complex) unit. Plain text marks a Haiku (simple) unit. Units in the same wave are independent and can run in parallel. The orchestrator runs `cargo build`, `cargo test` and the `STUB` grep after every wave.

| wave | units |
|---|---|
| 0 | **infra-workspace** |
| 1 | core-sig-consts, **core-numeric**, **core-cfmt**, core-half, core-md5, **diff-harness**, **mlu-codec** |
| 2 | core-pixel-format, core-structs, core-error-log, **intrp-16-1d-3d**, **intrp-float-1d-3d**, lut-core-stages, mlu-store, **cgats-numeric**, test-harness |
| 3 | **core-mtrx**, **core-context**, io-handlers, pcs-colorspace-tables, **pcs-xyz-lab**, **cam02-kernel**, **intrp-nd**, **mlu-get**, namedcolor-list, pseq-dict, alpha-convert, pack-helpers, cgats-types-tables, test-fixedpoint, test-registry-fixtures |
| 4 | io-codec, **pcs-lch-deltae**, **wtpnt**, cam02-api, **cmssm-gbd**, intrp-params-factory, **gamma-parametric**, **namedcolor-stage**, **alpha-quantize-extra**, unroll16-fixed, **unroll16-generic**, **unroll-float-to16**, **unroll-to-float**, **pack16-generic**, pack16-4ch-6ch-lab, pack16-3ch-1ch, pack16-3ch-skip1, **pack-from16-float-dest**, **pack-from-float-generic**, **pack-lab-xyz-from-float**, **pack-half**, cgats-charclass-strings, io0-profile-struct, intents-registry |
| 5 | **gamma-curve**, **lut-stage-clut**, pack-tables, **cgats-keylist**, **cgats-lexer**, **types-core**, **io0-version**, ps2-writer-static, **test-interp1d**, **test-interp3d**, **test-colorimetry**, test-alpha-fixed |
| 6 | **gamma-reverse-analysis**, **lut-stage-eval-pcs**, pack-registry, cgats-container-api, types-scalars-1, types-scalars-2, **types-text-desc**, **types-mlu**, types-curves, types-named-color, types-ps-misc, **types-mpe-curves**, types-mpe-matrix-clut, types-cicp-mhc2, types-tag-registry, types-type-registry, **io0-header-rw**, **test-parametric-oracles** |
| 7 | **gamma-smooth**, **lut-pipeline**, cgats-dataset, types-profile-sequence, **types-vcgt**, **types-dict-elems**, io0-tag-dir, **ps2-gamma-clut**, **test-gamma-basic**, **test-gamma-join**, **test-formatters16** |
| 8 | **lut-reverse-eval**, cgats-writer, **cgats-parser**, **types-lut-common**, **types-mpe-dispatch**, **types-dictionary**, **io0-tag-rw**, opt-simple, opt-evaluators-basic, xform-ctx-state, **pcs-conversion**, test-lut-blocks |
| 9 | **cgats-cube**, **types-lut8-lut16**, **types-lut-v4-parts**, **io0-save**, io1-info-whitepoint, io1-profile-sequence, **opt-prelin8**, **opt-resample-support**, **opt-join-curves**, opt-registry, **xform-runners**, **virt-rgb-srgb**, **test-reverse-interp**, test-pipeline-chains, test-mlu-namedcolor, test-tags-simple, **test-profile-io** |
| 10 | **types-lut-atob-btoa**, **io1-matrix-shaper**, **opt-resample**, **opt-linearize**, **opt-matshaper**, **xform-create-helpers**, virt-common-simple, **virt-oklab**, std-file-io, **test-tags-complex** |
| 11 | **io1-lut-readers**, **test-interp-nd**, **test-profile-creation** |
| 12 | **icc-link** |
| 13 | **xform-create** |
| 14 | **gmt-chain-ktone**, **gmt-math-detect**, **bp-helpers**, **virt-sampled-clut**, **virt-transform2devicelink**, utils-common-core, **test-profile-builders**, **test-formatters-float-half**, test-error-paths, test-xform-helpers, bench-speed, test-plugin-context |
| 15 | **gmt-gamut-check**, **bp-detect**, **black-preserve-k-only**, utils-std-support, transicc-core-print, **test-curves-lab**, **test-matshaper-srgb**, **test-exact-golden-xforms**, **test-float-xform-curves**, **test-plugin-interp-curves**, **test-plugin-formatters-pack**, **test-plugin-tags-mpe**, **test-plugin-header** |
| 16 | **black-preserve-k-plane**, **ps2-csa**, linkicc-bin, transicc-core-cgats, samples-tools, test-gray-simple-xforms, **test-cmyk-gamut** |
| 17 | **ps2-crd-api**, transicc-bin, **test-cmyk-black-preserving**, **test-plugin-opt-intent-xform** |
| 18 | wasm-api, psicc-bin, **test-it8-postscript**, test-profile-walk-fuzz |
| 19 | test-zoo |

Waves 12 and 13 (`icc-link`, `xform-create`) form the critical path, each a single unit. Start their reviews early, and have the same Sonnet coder take `io1-lut-readers`, `icc-link` and `xform-create` so the context carries over.

**Registry rows.** The registry units create empty tables with numbered slots that follow C order:

- `types-type-registry` creates `SUPPORTED_TAG_TYPES`.
- `types-tag-registry` creates `SUPPORTED_TAGS`.
- `pack-tables` creates the formatter tables.
- `opt-registry` creates the optimizer list.
- `black-preserve-k-plane` creates `DEFAULT_INTENTS`.

Each handler unit fills in its own rows. The registry unit's tests assert the final order once the wave closes.

---

## 6. Decisions

| id | decision |
|---|---|
| D1 | **libm parity.** `lcms-core` always uses the `libm` crate, on native and wasm alike. The differential C build routes its libm calls to the same Rust functions through `ref_libm.h`. This makes transcendental results 0-ulp comparable, so the native and wasm builds of the Rust port also agree exactly with each other. Tests against system-libm C builds (e.g. `transicc` golden stdout) allow 1 ulp, or 1 LSB on 16-bit output, and are flagged as such. |
| D2 | **Fast floor** is replicated with the magic number, as in the default C build. |
| D3 | **Alarm codes and adaptation state** live in the `Context` as atomics. Transforms read alarm codes at run time and adaptation state at creation, exactly like C. A transform holds a `Context` clone, which shares the same `Arc`. |
| D4 | **Tag cache.** `read_tag(&self)` uses a per-slot `OnceCell<Arc<TagValue>>`. `Profile` is `Send` but not `Sync`. No mutex. |
| D5 | **Table ownership.** `InterpParams` never owns a table. Stages own `Arc<[u16]>`/`Arc<[f32]>`. Optimized evaluators clone the `Arc`. Mutating passes such as `PatchLUT` and `FixWhiteMisalignment` run before the `Arc` is shared, or use `Arc::make_mut`, and coders must keep the C order of observable effects. The eval functions take the table slice as a parameter. |
| D6 | **Out-of-bounds node reads** happen in the float interpolators when the input is just below 1.0. Rust clamps the index to the last node. The divergence is only visible for inputs where C reads past the end of the table. |
| D7 | **In-place transforms** have an explicit `apply_in_place` API, with formatters using the `(slice, pos) -> pos` convention. Built-in kernels support it natively. |
| D8 | **Errors** use `Result` plus an optional `LogSink` for warnings. The C error-handler plugin is gone. Tests assert on `Err`/`Ok` instead of counting logged errors (e.g. C's "9 errors" check). |
| D9 | **Out-of-range float-to-int** casts are UB in C. Rust saturates, and the differential corpus excludes those inputs. This covers `_cmsDoubleTo15Fixed16`, the u16Fixed16 write and the quantizers. |
| D10 | **Quirk policy**: see 4.2. Replicate observable behaviour and fix UB and memory-safety bugs. |
| D11 | **Context** is explicit everywhere (`&Context`). There is no global and no `THR` variants. |
| D12 | **wchar.** The MLU pool is `Vec<i32>`, matching the 4-byte signed `wchar_t` of the reference. The 2-byte branches are dropped. The public API is `&str`/`String` plus `Vec<u16>` for raw UTF-16. Non-BMP output follows C (truncate or '?'), as cmstypes-a documents. |
| D13 | **Clock** is injected (`Clock` trait). `FixedClock` in core, `SystemClock` in std, `JsDateClock` in wasm. Saving a profile requires `&dyn Clock`. |
| D14 | **CGATS quirks** are replicated: the unsorted `TabKeysCUBE` binary search, the `EnumPropertyMulti` repeat-first-subkey bug and the `Writef` 4094-byte truncation. The `title` memcpy over-read is fixed by truncating at NUL and at 1023 bytes. `CMS_STRICT_CGATS` becomes the cargo feature `strict-cgats`, default off. |
| D15 | **K-plane** keeps the debug-only colorimetric and black-preserving Lab transforms, so that error behaviour matches when proof-output creation fails. `MaxError` becomes a local variable. |
| D19 | **Unknown parametric curve type** at build time returns `Err` instead of a NULL evaluator. |
| D20 | **Pixel formats** are `PixelFormat(u32)` with C-identical bits. `TYPE_*` constants are generated by a script from the headers. |
| D21 | **Pipeline stages** are stored in a `Vec<Stage>`. Stage references are indices. `Pipeline::clone` drops an optimized evaluator whose `box_clone()` returns `None`, as C does when `DupDataFn` is NULL. |
| D22 | **Getter off-by-one.** `cmsGetTagSignature(n == TagCount)` and `cmsGetTagOffsetAndSize` are fixed to return `None`. Recorded as a divergence. |
| D23 | **Header plugin.** The save path makes the same passes as C (NULL-count pass and write pass), so the plugin's write counts (1/3/5) match `testplugin`. |

### 6.1 Plugins (not ported)

The GPL-3.0 `fast_float` and `threaded` plugins are not part of the port (see the DECISION note at the top). Native multithreading in `lcms-std` is a clean-room design (`docs/port/progress/scheduler-cleanroom.md`). Any future SIMD or fast paths are designed from the MIT core only.

### 6.3 Utils and samples

| Item | Decision |
|---|---|
| transicc, linkicc, psicc | **Ported** as `lcms-std` binaries. They are differential end-to-end drivers: golden stdout and file comparison against the C tools. |
| vericc, wtpt, roundtrip, mktiff8 samples | **Ported** as `lcms-std` examples. |
| jpgicc, tificc, tifdiff (`utils-image`) | **Dropped**. They need libjpeg/libtiff, and in wasm the JS host decodes images. The C tools remain available as references. |
| itufax, mkcmy, mkgrayer | **Dropped**. They use the lcms1 API and do not compile against this repo. |
| icctrans (MATLAB MEX) | **Dropped**. |
| TIFF Lab and ITU helpers, tifdiff stats | **Dropped**. They can be resurrected later as an optional unit (about 400 LOC). |

### 6.4 Tests

| Source | Decision |
|---|---|
| `testcms2.c` | Ported in full across the test units above, except the debug memory plug-in, the mutex checks and the "count of logged errors" assertions, which become `Err` checks. |
| `testplugin.c` | Ported. `CheckAllocContext` becomes a drop smoke test. `CheckMutexPlugin` becomes a Send+Sync threaded-transform test in `lcms-std`. |
| `alpha_test.c` | Ported. Exhaustive runs are `#[ignore]`. |
| `zoo_icc.c` | Becomes `lcms-std/tests/zoo.rs`. It reads the directory in `LCMS_ZOO_DIR` and is skipped when the variable is unset. |
| `CheckLinearSpacesOptimization` (`#if 0`) | Not ported. |
| Speed tests | Become criterion benches (low priority). |

### 6.5 Fuzz targets (`fuzz/`, cargo-fuzz, from `fuzzers.c` plus the analyses)

| Target | What it exercises |
|---|---|
| `profile_all` | Port of `LLVMFuzzerTestOneInput`: open, read every tag cooked and raw, info strings, all LUTs, black point, TAC, CSA/CRD |
| `profile_roundtrip` | open, save, reopen, byte compare second-generation saves |
| `transform_build` | Arbitrary pair of fuzzed/stock profiles, formats, intent and flags, then a transform of 64 random pixels |
| `pipeline_eval` | Arbitrary stage list, then eval16, evalFloat and reverse eval |
| `tag_types` | Each `TagTypeHandler::read` on raw bytes, then write and re-read |
| `cgats_parse` | It8 parse, then save, then reparse |
| `cube_parse` | `.cube` to device link |
| `it8_roundtrip` | Structured It8 built with `Arbitrary`, then save and parse |
| `postscript` | CSA/CRD from a fuzzed profile |

Fuzzing runs with `overflow-checks` and `debug-assertions` on. Any panic counts as a bug. The seed corpus is `testbed/*.icc` plus `testbed/*.it8`. The corpus is also replayed under `wasm32-wasip1` with wasmtime in nightly CI.

### 6.6 Functions intentionally dropped (not assigned to any unit)

| Source | Dropped functions | Reason |
|---|---|---|
| cmserr.c | `_cmsMallocDefaultFn`, `_cmsMallocZeroDefaultFn`, `_cmsFreeDefaultFn`, `_cmsReallocDefaultFn`, `_cmsCallocDefaultFn`, `_cmsDupDefaultFn`, `_cmsAllocMemPluginChunk`, `_cmsInstallAllocFunctions`, `_cmsRegisterMemHandlerPlugin`, `_cmsMalloc`, `_cmsMallocZero`, `_cmsCalloc`, `_cmsRealloc`, `_cmsFree`, `_cmsDupMem`, `_cmsCreateSubAllocChunk`, `_cmsCreateSubAlloc`, `_cmsSubAllocDestroy`, `_cmsSubAlloc`, `_cmsSubAllocDup`, `defMtxCreate`, `defMtxDestroy`, `defMtxLock`, `defMtxUnlock`, `_cmsAllocMutexPluginChunk`, `_cmsRegisterMutexPlugin`, `_cmsCreateMutex`, `_cmsDestroyMutex`, `_cmsLockMutex`, `_cmsUnlockMutex` | memory and mutex plugins removed |
| cmsplugin.c | `_cmsContextGetClientChunk`, `_cmsGetContext`, `_cmsPluginMalloc`, `InitContextMutex`, `_cmsFindMemoryPlugin`, the global context pool list and its mutex | replaced by the typed `Context` |
| lcms2_internal.h | `_cmsLockPrimitive`, `_cmsUnlockPrimitive`, `_cmsInitMutexPrimitive`, `_cmsDestroyMutexPrimitive`, `_cmsCreateMutex` wrappers, `CMS_USE_BIG_ENDIAN` branches, `CMS_DONT_USE_INT64` branches | mutexes removed; endian and int64 fallbacks not needed |
| cmsxform.c | `_cmsTransform2toTransformAdaptor` and the `OldXform` legacy plugin path | only the v2 transform plugin is supported |
| cmsio0.c | `UsrMutex` | per-profile mutex no longer needed (see D4) |
| cmssm.c | `#if 0` VRML dump | disabled code |
| utils/jpgicc, utils/tificc, tifdiff, utils-image helpers | all functions in `docs/port/analysis/utils-image.md` | tools dropped (6.3) |
| utils/samples | `itufax` (`ITU2Lab`, `Lab2ITU`, `main`, samplers), `mkcmy` (`Forward`, `Reverse`, `InitCargo`, `FreeCargo`, `main`), `mkgrayer` (`Forward`, `main`), `icctrans.c` | lcms1 API or MATLAB-only |
| testbed | debug memory plug-in (`DebugMalloc`, `DebugFree`, `DebugRealloc`, ...), `CheckAllocContext` body, `CheckMutexPlugin` body | memory and mutex plugins removed |

**Duplicate claims.** Some functions were claimed by two analyses. Each is assigned to exactly one unit:

| Function | Assigned unit |
|---|---|
| `Pack4BytesReverse` | pack16-4ch-6ch-lab |
| `satoi` | cgats-charclass-strings |
| `AllocateDataFormat`, `GetDataFormat`, `cmsIT8GetPropertyMulti` | cgats-container-api |
| `uipow`, `Read8bitTables` / `Write8bitTables` | types-lut-common |
| `Type_LUT8_Read` | types-lut8-lut16 |
| `Type_ViewingConditions_Dup` / `Free` | types-ps-misc |
| `Check4StageLUT` | test-pipeline-chains |
| `CheckKPlaneBlackPreserving` | test-cmyk-black-preserving |

**Units merged from analyst proposals:**

- cmserr core and logging
- plugin printf, cgats dblfmt and ps2 `fmt_g`, merged into `core-cfmt`
- gamma G3 and G4
- alpha quantize, layout and handle-extra
- ps2 writer and static emit
- testcms2-a T5 and T6
- `md5_profile_id`, folded into `io0-save`

**Units split from analyst proposals:**

- cmstypes scalars
- cmstypes text into desc and MLU
- dictionary helpers and handler
- xform create into helpers and API
- gmt chain/gamut into K-tone and gamut check
- transicc core into print and CGATS

---

## 7. Risks

1. **Transitive bit-exactness through the critical path**, from `core-numeric` through intrp, gamma, lut, opt and xform. A 1-LSB slip in an early unit fails hundreds of downstream golden tests and is hard to localise.
   - *Mitigation:* exhaustive differential tests at each leaf, so that no unit closes with a red diff, plus the stage-by-stage pipeline dump comparison helper in `lcms-diff`.
2. **libm shim fidelity.** If the `-include ref_libm.h` macro trick misses a call (e.g. `powf` versus `pow`, or a call through a function pointer), C and Rust drift silently.
   - *Mitigation:* `nm` the C objects in `build.rs` and fail the build if `pow`, `exp`, `log`, `sin`, `cos`, `atan2`, `cbrt` or `floor` remain undefined references to the system libm.
3. **FMA and contraction in the reference build** (arm64 clang).
   - *Mitigation:* `-ffp-contract=off` is mandatory. A canary test (`a*b+c` known to differ under FMA) runs in `diff-harness`.
4. **Ownership redesign around shared tables** (D5): optimizers patch a CLUT after installing an evaluator in C. A wrong ordering gives subtle diffs only on profiles that trigger white fix-up.
5. **The cmsio0 save path and Keep-snapshot semantics.** `&self` save must still reproduce the C bytes, including stale offsets on skipped tags and link placement. Header-plugin call counts must also match.
6. **Volume of quirks in cmstypes and cmscgats.** Haiku units there must follow the spec checklists exactly. Reviews should diff the save bytes against C for every testbed profile.
7. **Performance on wasm.** K-plane and gamut-check creation run more than 80k and about 600k single-pixel transforms respectively. Float CMYK resampling costs 1.2M to 5.8M pipeline evaluations.
   - *Mitigation:* no per-call allocation in the transform kernels, and creation benchmarks run on wasm in CI.
8. **Critical-path serialisation** (waves 11 to 13 have few units). Schedule experienced Sonnet coders and fast reviews there.
9. **Spec errors.** Analysts flagged some numeric constants as "from memory", notably the testcms2-b constants. Coders verify against C source lines, not against the spec text, whenever they disagree.

## 8. Open questions needing a human decision

> **DECISIONS 2026-12-01 (user), answering section 8:**
> - **Q4 API naming:** idiomatic JS in `lcms-wasm` (`createTransform`, `Profile.fromBytes`, camelCase methods). No C-name aliases and no `lcms-compat` crate.
> - **Q5 MSRV:** 1.81.
> - **Q7 assets:** embed `testbed/*.icc` fixtures with `include_bytes!`. **ZOO test skipped** (`test-zoo` marked excluded).
> - **Q2 libm / fidelity:** **bit-exact against an unmodified C build**, not just against the shimmed one, and no 1-ulp tolerance. On native targets, `lcms_core::math` must call the platform's system libm (feature `system-libm`, on by default in `lcms-std`), so results match stock C built on the same host. wasm32 keeps the `libm` crate. `lcms-diff` gains a second "stock" C build without `ref_libm.h` for this comparison.

1. **Reference platform.** Confirm x86-64 Linux CI as the bit-exact reference.
2. **libm policy.** The proposal is the `libm` crate everywhere, with C linked to it through the shim (D1). Is a 1-ulp tolerance acceptable for comparisons against stock, system-libm C tools? The alternative is pinning the Rust build to the host libm on native.
3. **Quirk policy.** Approve D10, D14, D22 and D6 (clamping out-of-bounds reads).
4. **Public API naming.** The proposal is idiomatic Rust names plus JS aliases for the C names in `lcms-wasm` only. Is a thin `lcms-compat` crate with C-like names wanted?
5. **MSRV.** The proposal is 1.81. It requires `core::cell::OnceCell`. Is a newer MSRV acceptable, for example to get `round_ties_even` in core?
6. **Profile mutability.** `Profile` is `!Sync` (D4). Do users of `lcms-std` need to share a `&Profile` across threads? If so, add a `std`-feature `Mutex` cache variant.
7. **Assets.** Can the `testbed/*.icc` fixtures, about 1 MB, be embedded in the test binaries? Where does a ZOO corpus come from?
8. **Dropped tools.** Confirm that dropping jpgicc, tificc, tifdiff, the lcms1 samples and icctrans is acceptable.
9. **Licensing and branding.** The repository's README now advertises "LittleCMS Pro" (latest commit). Confirm that the open-source MIT `src/` and `plugins/` trees are the basis of the port, and that the fast_float and threaded plugins may be ported under the license the port intends to use. In this repo both carry GPL-3.0 headers and `COPYING.GPL3` (verified), while `src/` is MIT. A Rust port of them is a derivative work under GPL-3.0. **This blocks the `ff-*` and `threaded-*` units, or forces those crates or features to be GPL.**

## 9. Cost estimate for the coding stages

| class | units | C LOC | share of library LOC |
|---|---|---|---|
| Sonnet, library | 97 | 26,068 | 61% |
| Haiku, library | 65 | 16,535 | 39% |
| Sonnet, tests | 27 | 7,965 | |
| Haiku, tests and benches | 15 | 4,440 | |

- Unit sizes have a median of about 250 C LOC.
- A few units fall outside the 150 to 400 target:
  - `core-half` (535) is mostly generated tables.
  - `core-sig-consts` (450) is mostly constants.
  - The `test-interp-nd`, `test-exact-golden-xforms` and `bench-speed` units are repetitive test code.
  - Several glue units are 110 to 130 lines. They are kept separate because of their dependency position.
- Sonnet carries about 61% of the library LOC. Complexity concentrates in intrp, gamma, lut, opt, pack float paths, cmstypes LUT/MPE, xform and intents.
- Expect about 1.3 to 1.6 lines of Rust per line of C for the Sonnet units, because of the explicit casts and the tests, and about 1.0 to 1.2 for the Haiku units.
- Budget one review pass per Sonnet unit (diff-test gated) and spot-checks for Haiku units, with a full review of the Haiku cmstypes, cgats and pack units because of their quirk density.
