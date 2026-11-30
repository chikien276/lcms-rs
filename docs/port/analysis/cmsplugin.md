# Porting spec: cmsplugin.c (unit `cmsplugin`)

Source: `src/cmsplugin.c` (1068 lines). Proposed Rust home: `lcms_core::plugin` (IO primitives: `lcms_core::io_codec`; context: `lcms_core::context`).

## 1. Overview and role

cmsplugin.c has three unrelated responsibilities:

1. **ICC wire-format codec helpers** (lines 30-478): big-endian swap, read/write of u8/u16/u32/u64/f32, s15Fixed16, XYZ numbers, ICC date-time, tag type base (8 bytes: sig + 4 reserved), 4-byte alignment padding, and a 2K `printf` helper for text streams (PostScript generator). Every tag-type handler (cmstypes.c), the profile reader/writer (cmsio0.c), the PS generator (cmsps2.c) and cmsio1 depend on these. They all go through a `cmsIOHANDLER` (Read/Write/Seek/Tell vtable).
2. **Plug-in dispatcher** (`cmsPluginTHR`, lines 541-627): walks a linked list of `cmsPluginBase` nodes, validates magic/version, and dispatches on `Type` to per-subsystem `_cmsRegister*Plugin` functions defined in other files.
3. **Context management** (lines 637-1037): global context, context pool linked list guarded by a mutex, client-chunk table (17 slots), create/dup/delete context, per-context sub-allocator pool, user data. Plus `_cmsGetTime` (gmtime wrapper).

Role in pipeline: (1) is hot-path-adjacent for profile open/save (not pixel path). (2)/(3) are infrastructure: every `*THR` API takes a `cmsContext`, and every plugin-capable subsystem looks up its chunk through `_cmsContextGetClientChunk`. In the Rust design (memory/mutex/error-handler plugins removed, Result-based errors, traits for plugins), (3) collapses to a plain `Context` struct and (2) becomes a typed builder/registration API. Part (1) ports almost 1:1 and is where bit-exactness matters.

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsAdjustEndianess16` | exported | 14 | byte swap u16 (no-op if CMS_USE_BIG_ENDIAN) | simple | `u16::from_be`/`to_be`; or drop and use `from_be_bytes`. Little-endian host assumed by C; Rust always correct on any host. |
| `_cmsAdjustEndianess32` | exported | 16 | byte swap u32 | simple | `swap_bytes()`/`from_be_bytes`. Pointer-juggling in C is just a swap. |
| `_cmsAdjustEndianess64` | exported | 30 | byte swap u64 via out-param | simple | return `u64`; no out pointer. CMS_DONT_USE_INT64 branch dropped (u64 always available). |
| `_cmsReadUInt8Number` | exported | 12 | read 1 byte; `n` optional (NULL = skip) | simple | `fn read_u8(io:&mut dyn IoHandler)->Result<u8>`; skip variant -> separate `skip`/discard result. |
| `_cmsReadUInt16Number` | exported | 11 | read BE u16 | simple | same |
| `_cmsReadUInt16Array` | exported | 17 | read n u16s; Array optional | simple | `read_u16_array(io, &mut [u16])`; NULL-array = skip n*2 bytes by reading (not seek) - keep read semantic so short-read fails identically. |
| `_cmsReadUInt32Number` | exported | 11 | read BE u32 | simple | |
| `_cmsReadFloat32Number` | exported | 35 | read BE f32 with sanity filter | **complex** (small) | see section 4: range check + fpclassify zero/normal only; subnormal/NaN/inf rejected; value is stored into `*n` BEFORE the check. |
| `_cmsReadUInt64Number` | exported | 16 | read BE u64 | simple | |
| `_cmsRead15Fixed16Number` | exported | 15 | read s15.16 -> f64 | simple | `i32 as f64 / 65536.0` |
| `_cmsReadXYZNumber` | exported | 16 | read 12 bytes -> CIEXYZ f64 | simple | read 12 bytes once (a single Read of 12), decode 3 BE i32 |
| `_cmsWriteUInt8Number` | exported | 8 | write u8 | simple | |
| `_cmsWriteUInt16Number` | exported | 11 | write BE u16 | simple | |
| `_cmsWriteUInt16Array` | exported | 12 | write n u16 | simple | slice instead of (n, ptr); C asserts non-NULL |
| `_cmsWriteUInt32Number` | exported | 11 | write BE u32 | simple | |
| `_cmsWriteFloat32Number` | exported | 13 | write BE f32 bits | simple | `f.to_bits().to_be_bytes()`; no NaN canonicalisation (preserve bits). |
| `_cmsWriteUInt64Number` | exported | 11 | write BE u64 (takes pointer) | simple | take by value |
| `_cmsWrite15Fixed16Number` | exported | 12 | f64 -> s15.16 -> BE write | simple | uses `_cmsDoubleTo15Fixed16` (see section 4) |
| `_cmsWriteXYZNumber` | exported | 13 | write CIEXYZ as 12 bytes | simple | single 12-byte Write. NOTE returns raw `io->Write` result (cmsBool) |
| `_cms8Fixed8toDouble` | exported | 3 | u8.8 -> f64 | simple | `x as f64 / 256.0` |
| `_cmsDoubleTo8Fixed8` | exported | 4 | f64 -> u8.8 | **complex** (small) | via 15.16 then `>>8 & 0xFFFF`; arithmetic shift on signed i32; see section 4 |
| `_cms15Fixed16toDouble` | exported | 3 | s15.16 -> f64 | simple | `x as f64 / 65536.0` |
| `_cmsDoubleTo15Fixed16` | exported | 3 | f64 -> s15.16, round half up | **complex** (small) | floor(v*65536+0.5) then C cast; out-of-range is UB in C; define Rust behaviour explicitly |
| `_cmsDecodeDateTimeNumber` | exported | 15 | ICC dateTimeNumber -> `struct tm` | simple | Rust `DateTime` struct with i32 fields mimicking tm; no validation; `tm_wday=-1,tm_yday=-1` |
| `_cmsEncodeDateTimeNumber` | exported | 12 | `struct tm` -> ICC dateTimeNumber | simple | truncating `as u16` casts |
| `_cmsReadTypeBase` | exported | 11 | read 8-byte type base, return sig (0 on failure) | simple | Returns 0 (not Err) on short read in C; port as `Result<TagTypeSig>` or keep `Option`; callers treat 0 as failure - check callers when porting cmstypes |
| `_cmsWriteTypeBase` | exported | 9 | write sig + 4 zero bytes | simple | |
| `_cmsReadAlignment` | exported | 16 | consume pad bytes to 4-byte boundary | simple | uses `Tell`; `>4` check is dead (max 3) but keep |
| `_cmsWriteAlignment` | exported | 16 | write zero pad to 4-byte boundary | simple | same |
| `_cmsIOPrintf` | exported | 32 | vsnprintf into 2K buffer, ','->'.', write | **complex** (small) | C varargs -> Rust `core::fmt::Arguments` (`write_fmt` into a bounded buffer). See sections 4/5 |
| `_cmsPluginMalloc` | exported (non-CMSEXPORT) | 18 | alloc from context MemPool (freed at context delete) | simple | **Drop**: Rust ownership. Plugin data lives in typed registries owned by Context |
| `cmsPlugin` | exported | 3 | cmsPluginTHR(NULL, p) | simple | `Context::global()` convenience (see context notes) |
| `cmsPluginTHR` | exported | 88 | validate + dispatch plugin chain | **complex** (design) | Not numerically subtle but architectural: needs the trait set from every other subsystem. See section 3 |
| `cmsUnregisterPlugins` | exported | 3 | wrapper for global ctx | simple | |
| `globalContext` (static) | static data | 28 | static default context w/ pointers to default chunks | simple | Becomes `Context::default()` / per-chunk `Default` impls |
| `_cmsContextPoolHeadMutex`, `_cmsContextPoolHead` | static data | 2 | registry of live contexts | simple | **Drop** (see below) |
| `InitContextMutex` | static | 42 | Windows lazy mutex init | simple | **Drop** entirely |
| `_cmsGetContext` | exported (internal) | 30 | validate ContextID against pool; fallback to global if unknown | simple | **Drop validation**: Rust `&Context` is valid by construction. NULL -> global becomes explicit default context |
| `_cmsContextGetClientChunk` | exported (internal) | 26 | fetch chunk by enum index, fall back to global chunk if ctx slot NULL | simple | Replace with typed fields on `Context` (`ctx.interp_plugin`, etc.); the "NULL -> global default" fallback becomes "field is `Default`" |
| `cmsUnregisterPluginsTHR` | exported | 15 | reset all 13 plugin chunks | simple | `ctx.plugins = PluginRegistry::default()` |
| `_cmsFindMemoryPlugin` | static | 20 | find mem-handler plugin in bundle | simple | **Drop** (memory plugin removed) |
| `cmsCreateContext` | exported | 65 | alloc ctx, link in pool, alloc chunks, register plugins, roll back on failure | **complex** (design) | `Context::new(plugins: &[Plugin], user_data) -> Result<Context>`; failure rollback is automatic via Drop |
| `cmsDupContext` | exported | 73 | clone ctx + all chunks (each `_cmsAlloc*Chunk(ctx, src)` deep-copies the plugin lists) | **complex** (design) | `#[derive(Clone)]` on registry with `Arc<dyn Trait>`/`Rc` entries; user-data duplication semantic differs (see section 3) |
| `cmsDeleteContext` | exported | 55 | unregister, destroy pool, unlink, free | simple | `Drop`; nothing to write. The `ContextID==NULL` branch (reset global) -> `Context::global_reset()` if a global exists at all |
| `cmsGetContextUserData` | exported | 3 | return user pointer | simple | generic user data: `Option<Box<dyn Any + Send + Sync>>` or `Arc<dyn Any>`; or drop in favour of closures |
| `_cmsGetTime` | exported (internal) | 28 | thread-safe `gmtime(time(NULL))` | simple | wasm/no_std: inject clock (section 5) |

Totals: 49 definitions counting statics; 42 functions with bodies (incl. 3 static funcs), of which 40 are non-static. Calls into other files: `_cmsRegister{MemHandler,Interp,TagType,Tag,Formatters,RenderingIntent,ParametricCurves,MultiProcessElement,Optimization,Transform,Mutex,Parallelization,Header}Plugin`, `_cmsAlloc*Chunk` (x16), `_cmsCreateSubAlloc/_cmsSubAlloc/_cmsSubAllocDestroy`, `_cmsInstallAllocFunctions`, `cmsSignalError`, `_cmsMalloc/_cmsFree`, critical-section primitives.

## 3. Data structures and Rust mapping

### 3.1 IO handler (`cmsIOHANDLER`, defined in lcms2.h, used here)
C: struct with `Read(io, buf, size, count) -> cmsUInt32Number` (returns count of items), `Write(io, size, buf) -> cmsBool`, `Seek`, `Tell`, `Close`, `UsedSpace`, `ReportedSize`, `PhysicalFile`, `stream` void*.
Rust (lcms-core, no_std+alloc):
```rust
pub trait IoHandler {
    fn read(&mut self, buf: &mut [u8]) -> bool;       // all-or-nothing, like Read(io,buf,size,1)==1
    fn write(&mut self, buf: &[u8]) -> bool;
    fn seek(&mut self, pos: u32) -> bool;
    fn tell(&self) -> u32;
    // used_space/reported_size as needed by cmsio0 (separate unit)
}
```
Semantics to preserve: reads are all-or-nothing, `count` is always 1 in this file; the primitives return failure on any short read. Short writes fail. Concrete impls: `MemReader`, `MemWriter` (lcms-core), `FileIo` (lcms-std). Use `&mut dyn IoHandler` so tag handlers are not generic-bloated (wasm size).
Error type: C returns `cmsBool`; Rust should use `Result<T, IoError>` with a unit-like error, since the C API gives no detail. Do not use `?`-driven panics.

### 3.2 `cmsEncodedXYZNumber`, `_cmsTagBase`, `cmsDateTimeNumber`
- `cmsEncodedXYZNumber { X,Y,Z: s15Fixed16 }` (12 bytes): do NOT transmute; read `[u8;12]` and decode with `i32::from_be_bytes`.
- `_cmsTagBase { sig: u32, reserved: [u8;4] }` (8 bytes): read `[u8;8]`, sig = BE u32 of first 4; reserved ignored on read, zeros on write.
- `cmsDateTimeNumber { year, month, day, hours, minutes, seconds : u16 }` (stored BE, 12 bytes). Port as a plain struct of host-order u16 plus an explicit `from_be_bytes/to_be_bytes` (C stores swapped values in the struct and swaps on decode; callers in cmstypes read the struct raw with Read(12) - the Rust port of that caller should decode to host order then use `DateTimeNumber -> DateTime`). `struct tm` -> `pub struct DateTime { sec,min,hour,mday,mon,year: i32, wday: i32, yday: i32, isdst: i32 }` (mimic fields, mon 0-based, year since 1900) in core, no libc dependence.

### 3.3 `cmsPluginBase` and the plugin chain
C: `{ Magic, ExpectedVersion, Type, Next* }` heads a linked list of heterogeneous plugin structs, downcast by `Type`. Rust: 
```rust
pub enum Plugin<'a> {            // or Box<dyn ...> values
    Interpolation(Arc<dyn InterpolationPlugin>),
    TagType(Arc<dyn TagTypeHandlerPlugin>),
    Tag(TagDescriptorPlugin),
    Formatters(Arc<dyn FormattersPlugin>),
    RenderingIntent(Arc<dyn IntentPlugin>),
    ParametricCurves(ParametricCurvesPlugin),
    MultiProcessElement(Arc<dyn MpeTypePlugin>),
    Optimization(Arc<dyn OptimizationPlugin>),
    Transform(Arc<dyn TransformPlugin>),
    Header(Arc<dyn HeaderPlugin>),
    // MemHandler, Mutex: REMOVED.  Parallelization: replaced by lcms-std rayon feature, maybe retained as trait.
}
impl Context { pub fn register(&mut self, plugins: impl IntoIterator<Item = Plugin>) -> Result<(), Error>; }
```
- `Magic` check and `ExpectedVersion > LCMS_VERSION` check (`LCMS_VERSION` = 2200, so version is the lcms 2.x API level, not crate version) become unnecessary for compiled-in Rust traits. Drop them, but keep `cmsERROR_UNKNOWN_EXTENSION` equivalent for "unsupported/removed plugin type" (Mem/Mutex).
- The "Unrecognized plugin type" default branch disappears with the enum (exhaustive match).
- Chain semantics to keep: **registration is a left-to-right loop and aborts on first failure, but earlier plugins in the chain stay registered** (no rollback in `cmsPluginTHR`; `cmsCreateContext` then deletes the whole context). `register` must preserve "partial registration on error" only if tests rely on it; `Context::new` discards the context on error anyway.
- `Plugin == NULL` (empty chain) returns TRUE; `_cmsRegister*Plugin(ctx, NULL)` is the reset call used by `cmsUnregisterPluginsTHR`. Rust: `Vec::is_empty()` ok; reset = clear.
- Plugin structs live in `_cmsPluginMalloc`'ed pool memory; Rust: owned by the registries (`Vec`/linked list inside `Context`) with `Arc` for sharing across `dup`.

### 3.4 Context
C `_cmsContext_struct`: `Next*`, `MemPool*`, `chunks[17]` (void* array indexed by `_cmsMemoryClient` enum: UserPtr, Logger, AlarmCodes, AdaptationState, MemPlugin, InterpPlugin, CurvesPlugin, FormattersPlugin, TagTypePlugin, TagPlugin, IntentPlugin, MPEPlugin, OptimizationPlugin, TransformPlugin, MutexPlugin, ParallelizationPlugin, HeaderPlugin), `DefaultMemoryManager`.
Rust:
```rust
pub struct Context {
    user_data: Option<Arc<dyn Any + Send + Sync>>,
    logger: LogErrorChunk,           // see below
    alarm_codes: [u16; 16],          // default {0x7F00,0x7F00,0x7F00,0,...}
    adaptation_state: f64,           // default 1.0
    interp: InterpRegistry, curves: CurvesRegistry, formatters: FormatterRegistry,
    tag_types: TagTypeRegistry, tags: TagRegistry, intents: IntentRegistry,
    mpe_types: MpeTypeRegistry, optimization: OptimizationRegistry,
    transform: TransformRegistry, header: Option<Arc<dyn HeaderPlugin>>,
}
```
- Replace void* chunk array with typed fields (an enum index table is pointless in Rust).
- The "global context" (ContextID NULL) is a mutable global in C (`cmsPlugin()`, `cmsSetLogErrorHandler`, alarm codes, adaptation state set on NULL). In Rust: no mutable globals in core (no_std, wasm single-threaded but still unsound without sync). Provide `Context::default()` as the default everywhere and make all APIs take `&Context`/`&mut Context`. If a global convenience is wanted, put it in lcms-std behind `OnceLock<RwLock<Context>>` and in lcms-wasm a `thread_local!`/`static` RefCell. The ported `_THR` functions become the only functions; non-THR variants are thin wrappers in lcms-std.
- The lookup fallback "if ctx chunk NULL use global chunk" means a context created with no plug-ins observes the *global* context's plugin state at call time? NO: `cmsCreateContext` allocs every chunk with `NULL` src, which fills defaults (not copy of global). The fallback only triggers for chunks never allocated (e.g. HeaderPlugin created lazily, or the "unknown ContextID => global" path). Port: each field has `Default`; HeaderPlugin = `None`.
- `_cmsGetContext` accepting unknown pointers and silently using the global is a lenient-error behaviour that cannot exist in Rust; no test should depend on it.
- `cmsDupContext` subtleties to preserve: new user data = `NewUserData` if non-NULL else src's; default allocator copied; chunks deep-copied by each `_cmsAlloc*Chunk(ctx, src)` (plugin lists duplicated, not shared; sub-lists get fresh nodes); after alloc it checks `src->chunks[i]==NULL` (note: checks **src**, probably a bug - should be `ctx`; failure can't normally occur). Rust: `Clone` of registries. Document that the src check is a no-op in the Rust version.
- `cmsDupContext(ContextID==NULL)` duplicates the *global* context, including whatever plugins were registered on it.
- `cmsCreateContext`: `Plugin` list may include a mem-handler plugin; removed in Rust -> error `UnknownExtension` if a legacy plugin type appears (not applicable to Rust-native Plugin enum).
- `cmsDeleteContext(NULL)` unregisters all plugins on the global context and destroys its pool; i.e. "reset global".

### 3.5 Logging chunk
`_cmsLogErrorChunk` is allocated here but defined elsewhere (cmserr.c). In Rust the "error handler plugin" is removed (Result). If a log callback is kept for non-fatal diagnostics (cmsSignalError is also used for warnings during tag parse), make it a `Option<Arc<dyn Fn(ErrorCode,&str)>>` field on `Context`. Decision needed by the cmserr analysis; flag here only.

### 3.6 Sub-allocator (`_cmsCreateSubAlloc` etc., in cmserr.c)
Only used by plugin memory (`_cmsPluginMalloc`). Not ported.

## 4. Numeric fidelity notes

All byte-level ICC fields are big-endian; wire formats must match exactly. Items needing care:

### 4.1 s15Fixed16 <- f64 (round half up via floor)
```c
cmsS15Fixed16Number CMSEXPORT _cmsDoubleTo15Fixed16(cmsFloat64Number v)
{
    return ((cmsS15Fixed16Number) floor((v)*65536.0 + 0.5));
}
```
Rust: `((v * 65536.0 + 0.5).floor()) as i32` - reproduce *exactly* the operation order (multiply, add 0.5 in f64, floor; do not use `round()` which rounds half away from zero: -0.5 -> -1 in `round`, but floor(-32768.0*... ) differs, e.g. v = -1/131072 gives floor(-0.5+0.5)=0 vs round -> -1... ensure `floor`). `f64::floor` in no_std requires `libm` (or `core::f64::math` unstable): use `libm::floor` (bit-exact, correctly rounded since floor is exact) - or implement via `as i64` truncation with a fixup; floor is exact so any correct implementation matches.
Out-of-range / NaN: the C cast is undefined behaviour; on x86-64 (cvttsd2si) it yields `INT_MIN (0x80000000)` for NaN, +-inf and any value outside i32; on ARM64/wasm-saturating it differs (wasm `i32.trunc_f64_s` traps; `trunc_sat` saturates, NaN -> 0). Rust `as i32` saturates and NaN -> 0. Decision: use saturating `as` (deterministic) and document; the differential harness must restrict inputs to |v| < 32768 (representable range [-32768, 32767.99998]) and exclude NaN/inf. Note that cmstypes/cmsio0 callers feed header/XYZ values, which are in range in practice.

### 4.2 s15Fixed16 -> f64
```c
return fix32 / 65536.0;
```
Exact in f64 (division by power of two). `i32 as f64 / 65536.0`.

### 4.3 u8.8 conversions
```c
return fixed8 / 256.0;                                  // u16 -> f64, exact
cmsS15Fixed16Number GammaFixed32 = _cmsDoubleTo15Fixed16(val);
return (cmsUInt16Number) ((GammaFixed32 >> 8) & 0xFFFF);
```
`>>` on a negative signed int is implementation-defined (arithmetic on all supported compilers); Rust `i32 >> 8` is arithmetic. Result then masked to 16 bits: `((x >> 8) & 0xFFFF) as u16`. Note truncation (not rounding) of the 15.16 value to 8.8 after the 15.16 rounding - double step must be kept for bit-exactness (e.g. val=1/512 -> 0x80 in 15.16 -> >>8 = 0; do NOT compute `floor(val*256+0.5)`).

### 4.4 Float32 read sanity filter
```c
tmp.integer = _cmsAdjustEndianess32(tmp.integer);
*n = tmp.floating_point;
// Safeguard which covers against absurd values
if (*n > 1E+20 || *n < -1E+20) return FALSE;
...
return ((fpclassify(*n) == FP_ZERO) || (fpclassify(*n) == FP_NORMAL));
```
- Output is written to `*n` before validation; callers that ignore the return still see the raw value (Rust: return `Result<f32, ..>`; tag code treats Err as failure everywhere so equivalence holds. If any caller ignores the bool, mirror by returning the value in the error variant.)
- The comparison `1E+20` is a **double** literal compared with a promoted float: `(f64)f > 1e20`. In Rust compare as `(f as f64) > 1e20` (a `f32` literal 1e20 would round differently: 1e20f32 = 100000002004087734272, so values between 1e20 and 1.00000002e20 would be wrongly accepted).
- NaN: comparisons false -> falls to fpclassify -> FP_NAN -> FALSE. Inf: caught by range check. Subnormal: FP_SUBNORMAL -> FALSE. So accept iff value == 0.0 (either sign) or `f.classify()` is `Normal`, and within +-1e20. Use `f32::classify()` (core, no libm). On wasm, subnormals are preserved (no FTZ), fine. Only the `n != NULL` path validates: a "skip read" (NULL) never fails on content.
- The `#if` ladder for old MSVC/Borland/C89 returns TRUE without fpclassify: ignore (modern compiler path is the reference).
- Writing: `_cmsWriteFloat32Number` writes raw bits, no validation (NaN payloads preserved).

### 4.5 Date/time
```c
Dest->tm_mon   = _cmsAdjustEndianess16(Source->month) - 1;
Dest->tm_year  = _cmsAdjustEndianess16(Source->year) - 1900;
```
u16 promoted to int; no range check; month 0 gives tm_mon -1. Rust: `(x as i32) - 1`. Encode: `(Source->tm_mon + 1)` cast to u16 (truncation, wrapping) - `as u16` on i32 wraps identically. `tm_wday=-1`, `tm_yday=-1`, `tm_isdst=0` set; `tm_gmtoff`/`tm_zone` (glibc/BSD extension fields) are left untouched in C - irrelevant to Rust struct.

### 4.6 Alignment
```c
#define _cmsALIGNLONG(x) (((x)+(sizeof(cmsUInt32Number)-1)) & ~(sizeof(cmsUInt32Number)-1))
At = io->Tell(io);  NextAligned = _cmsALIGNLONG(At);
```
Note `sizeof()` is `size_t` (64-bit on 64-bit hosts, 32-bit on wasm32): `At` is u32; `x+3` computed in size_t, then `~3` mask in size_t; result truncated to u32 on assignment. For `At` near `u32::MAX` (0xFFFFFFFD..FF) the 64-bit host gives NextAligned = 0 (after truncation: 0x100000000 -> 0) and wasm32 gives 0 as well -> `BytesToNextAlignedPos = 0 - At` wraps to small value (3,2,1). Rust: use `wrapping_add`/`wrapping_sub` on u32 to replicate (`next = at.wrapping_add(3) & !3`). Edge case, harmless, but keep wrapping to avoid debug-mode panics.
Read alignment *reads and discards* the pad bytes (fails on EOF), Write writes zeros. Not `Seek`.

### 4.7 `_cmsIOPrintf`
- `vsnprintf(Buffer, 2047, ...)`: formatted size must be < 2047 else FALSE (nothing written; truncated => fatal). Rust: format into a `heapless`-style fixed 2047-byte stack buffer or `String` and check `len >= 2047` -> Err. Any bytes `,` replaced by `.` **after** formatting (affects every comma, including commas in literal text of the format string; only locale-dependent in C, but the replacement is unconditional). Replace byte-wise on the final text.
- Float formatting is the real fidelity risk: callers (cmsps2.c) use `%.4f`, `%g`, `%.6f` etc. C printf rounding is exact (correctly rounded decimal of binary value, glibc). Rust `format!("{:.4}")` is also correctly rounded (round-half-even on exact decimal expansion = same as glibc for exactly representable ties), so `%.Nf` matches. `%g`/`%e` have no Rust equivalent: need small helper (`fmt_g`) or restrict to the spec formats used by cmsps2.c. Audit cmsps2.c format strings in that unit's analysis. Also `%d`, `%u`, `%s`, `%x`/`%02X`, `%c`.
- Rust API: `io_printf(io, format_args!(...)) -> Result` (macro `io_printf!`). Note `ptr` loop stops at first NUL, so an embedded `\0` in a `%s` arg would truncate the comma scan only, not the write length (`len` is used) - negligible; scan the whole buffer.

### 4.8 Misc
- `_cmsReadUInt16Array` with `Array==NULL` still reads (and discards) each element -> same IO consumption as with output.
- `_cmsWriteXYZNumber` returns the Write result, which is the cmsBool; ok.
- No floating-point anywhere on the pixel path in this file; all float code is scalar IEEE-754 binary64 with no FMA opportunity (`v*65536.0 + 0.5`: **a compiler may contract this to an fma on aarch64/with -ffp-contract**; GCC defaults `-ffp-contract=fast` for non-ISO mode on targets with FMA. For |v*65536| < 2^52 the fused and unfused result of `x*65536+0.5` are identical because multiplication by a power of two is exact, so no divergence.) Rust never contracts automatically. Good.

## 5. wasm32 / no_std concerns

- **File I/O**: none in this file (works via IoHandler); `cmsIOHANDLER` file implementations live in cmsio0.c -> lcms-std.
- **Time**: `_cmsGetTime` uses `time()`/`gmtime_r`. `core` has no clock. Options: (a) `lcms_core` defines `trait Clock { fn now_unix(&self) -> i64 }` held by `Context` (or a param to profile-creation functions, as the only consumer is header creation `cmsCreateProfilePlaceholder` / `cmsWriteTag` for dates); (b) lcms-std provides `SystemClock` via `std::time::SystemTime`; (c) lcms-wasm uses `js_sys::Date::now()`. Provide a pure `unix_to_datetime(secs:i64)->DateTime` (civil-from-days algorithm, bit-exact with gmtime for the normal range; spec: tm_year = year-1900, tm_wday, tm_yday computed, tm_isdst=0) so output is testable. Default (no clock) = epoch/1970 or explicit error; tests must inject a fixed clock to be deterministic.
- **Mutex / critical sections**: all dropped. Context pool linked list and `InitContextMutex` (Windows) removed. If lcms-std wants a shared global context, use `std::sync`. Contexts in wasm32 are single-thread unless atomics; make `Context` `Send + Sync` by using `Arc<dyn Trait + Send + Sync>`, but allow an `Rc` feature if wasm size matters (probably not).
- **varargs/printf**: replaced by `core::fmt`. In no_std, build `fmt::Write` adapter over a bounded `[u8; 2047]`/`Vec<u8>`. `libm` needed only for `floor` (or hand-written).
- **Pointer size**: `sizeof(size_t)` differences only matter in `_cmsALIGNLONG` (see 4.6).
- **Allocation**: the sub-allocator is gone. `cmsCreateContext` allocation-failure (`NULL` returns) paths vanish (Rust aborts/OOM); wasm32 `alloc` failure traps.
- **Endianness**: always use explicit `from_be_bytes/to_be_bytes`; `CMS_USE_BIG_ENDIAN` is irrelevant; wasm32 is little-endian.
- **Unsafe**: none required. All type punning (union float/u32, struct-of-bytes casts) replaced with `from_bits`, `from_be_bytes`.

## 6. Proposed port units

### Unit A: `plugin_endian_fixed` (SIMPLE)
Functions: `_cmsAdjustEndianess16/32/64`, `_cms8Fixed8toDouble`, `_cmsDoubleTo8Fixed8`, `_cms15Fixed16toDouble`, `_cmsDoubleTo15Fixed16`, `_cmsDecodeDateTimeNumber`, `_cmsEncodeDateTimeNumber`, `DateTime`/`DateTimeNumber` structs, `unix_to_datetime`.
Rationale: mechanical, but `_cmsDoubleTo15Fixed16`/`8Fixed8` carry the saturation/floor decisions in section 4 - spec is explicit enough for a simple coder. (~110 C LOC)
Rust: `lcms_core::fixed`, `lcms_core::datetime`. Depends: none (libm for floor).

### Unit B: `plugin_io_codec` (SIMPLE; one COMPLEX function)
Functions: `IoHandler` trait + `MemReader`/`MemWriter`, `_cmsRead/Write` UInt8/16/32/64, UInt16Array, Float32 (**complex**: section 4.4 pitfalls - the double-promoted compare), s15Fixed16, XYZNumber, TypeBase, Alignment (read/write), `_cmsIOPrintf`.
Rationale: serialization; the Float32 reader and printf (`%g` coverage) need review. Recommend: Haiku does everything except `_cmsReadFloat32Number` and `io_printf` which a Sonnet reviewer verifies (or move them to Unit C below). (~330 C LOC)
Depends on: Unit A.

### Unit B2: `plugin_io_printf` (COMPLEX, tiny)
`_cmsIOPrintf` + `fmt_g` helper if cmsps2 needs `%g`. Depends on IoHandler trait. (~35 C LOC + helper) -- split from B if the orchestrator prefers an all-Sonnet unit.

### Unit C: `plugin_context` (COMPLEX - design-heavy, not numeric)
Functions: `Context` struct with typed registries and defaults, `cmsCreateContext`, `cmsDupContext`, `cmsDeleteContext` (Drop), `cmsGetContextUserData`, `cmsUnregisterPlugins[THR]`, `_cmsContextGetClientChunk` (dropped), `_cmsGetContext` (dropped), `_cmsGetTime` (Clock trait), globalContext default.
Rationale: touches every subsystem's registry type; ownership/`Arc`/`Clone` choices and global-state handling need judgement; cross-crate (global in lcms-std). (~330 C LOC, mostly deleted). Depends on: registry types from interp, curves, formatters, tagtypes, tags, intents, mpe, optimization, transform, header, logger, alarm/adaptation chunks (all other analysis units). Should be implemented **last**, after their trait definitions exist; initial version can use placeholder empty registries.

### Unit D: `plugin_dispatch` (COMPLEX - architectural)
`cmsPlugin`, `cmsPluginTHR` -> `Plugin` enum + `Context::register`. Depends on Unit C and all trait definitions. Mem/Mutex variants removed (return Err(UnknownExtension) in a compat enum if desired). (~90 C LOC)

Dropped (no Rust port): `_cmsPluginMalloc`, `InitContextMutex`, `_cmsFindMemoryPlugin`, context pool list, `_cmsGetContext`, `_cmsContextGetClientChunk` (replaced by field access).

Dependency order: A -> B (-> B2) -> [other units' traits] -> C -> D.

## 7. Suggested differential tests

Build a small C test harness (link `liblcms2` with `cmsplugin.c`, using a memory IOHANDLER via `cmsOpenIOhandlerFromMem` / `cmsOpenIOhandlerFromNULL`) and a matching Rust test; compare via byte vectors / bit patterns (use `f64::to_bits`).

1. **Endianness/ints**: for random + boundary u16/u32/u64 (0, 1, 0x80.., MAX, 0x0102030405060708): C write to mem handler vs Rust write -> identical bytes; C read of random 8-byte buffers vs Rust read -> equal; array read/write n in 0..64; NULL-skip read consumes same bytes (compare final `Tell`).
2. **Short IO**: buffers truncated at every length 0..N for each primitive; compare success/fail and bytes consumed. Write to a fixed-size `cmsOpenIOhandlerFromMem(..., size)` handler with insufficient space - compare failure.
3. **Float32 read**: exhaustive over meaningful classes plus 5M random u32 patterns: all NaN payloads, +-inf, +-0, subnormal boundaries (0x007FFFFF, 0x00800000, 0x00000001), +-1e20 neighbours (bit patterns of `1.0e20f` +- a few ulps, and `1.00000001e20`), FLT_MAX. Compare (accept/reject, output bits). Also verify with NULL out param (never fails on content).
4. **Float32 write**: random bit patterns incl. NaNs; bytes identical.
5. **15.16**: `_cmsDoubleTo15Fixed16` over: random f64 in [-32768, 32768), exact ties (`k/131072`), values near +-32768 boundary, +-0.0, subnormal, `0.5/65536` neighbours (nextafter); full sweep over all 2^32 i32 round trips `Doubleto(toDouble(x)) == x`. Assert bitwise equal i32. Out-of-range/NaN/inf: *not* compared (UB) - Rust test asserts saturation behaviour only. Same for `_cms15Fixed16toDouble` over random i32 (bits equal).
6. **8.8**: sweep all 65536 u16 for `_cms8Fixed8toDouble`; `_cmsDoubleTo8Fixed8` over a dense grid (k/65536 and k/256 +- 1ulp), negative values, values >= 256 (wraparound to 16 bits), compare u16.
7. **XYZ**: random CIEXYZ incl. negatives, values near D50, >2; write bytes equal; read random 12-byte blobs equal bit-for-bit; round-trip.
8. **Date/time**: random 12-byte `cmsDateTimeNumber` blobs (including zero month, year < 1900, huge values) decode -> compare all 9 `tm` fields we define (sec,min,hour,mday,mon,year,wday,yday,isdst). Encode random `tm` values (incl. negative) -> compare bytes. `unix_to_datetime`: compare against `gmtime_r` for random time_t in [0, 2^33), negative dates, leap days (2000-02-29, 2100-03-01), year-end - on all fields incl. wday and yday.
9. **Type base / alignment**: write sig random -> bytes; read 8-byte blobs -> sig (0 on short read); alignment at positions 0..16 and near `0xFFFFFFFC..=0xFFFFFFFF` using a fake handler with a controllable `Tell` -> bytes written/consumed and return values.
10. **Printf**: corpus of the real format strings from cmsps2.c (`%d`, `%.4f`, `%g`, `%02X`, `%s`, `%c`) with random args, locale set to a comma-decimal locale in the C harness (e.g. `de_DE`) to confirm comma replacement; lengths of 2045..2049 to verify the 2047 truncation cutoff (len>=2047 -> FALSE, nothing written); string args containing commas.
11. **Context / plugin dispatch**: no C-bit comparison possible; behavioural tests: create context with chain of 3 plugins -> all registered in order; failure in middle plugin leaves first registered (when using `register` on an existing context) and `Context::new` returns Err; `dup` then mutate original -> dup unaffected (deep copy); user data override semantics (`NewUserData` non-null wins); unregister resets to default behaviour (e.g. interpolation falls back to built-in, verified by differential on `cmsStageAllocCLut16bit` results before/after); Mem/Mutex plugin types rejected.
12. **Whole-profile smoke**: once units A/B are in, round-trip all test profiles in `testbed/` header + tag directory + XYZ/date tags through Rust reader/writer and compare to C `cmsSaveProfileToMem` output byte-for-byte (the creation date is time-dependent: inject fixed clock into both sides, C side by overriding `_cmsGetTime` via `LD_PRELOAD`/link shim or patching header bytes 24..36 before comparing).
