# Porting spec: api-headers (lcms2.h, lcms2_plugin.h, lcms2_internal.h)

Files: `include/lcms2.h` (2031 lines, ~304 `CMSEXPORT` decls, 178 `TYPE_*` pixel-format macros), `include/lcms2_plugin.h` (730 lines, ~69 `CMSEXPORT` decls), `src/lcms2_internal.h` (1176 lines).
Version: `LCMS_VERSION 2200` (2.20, "LittleCMS Pro" tree: adds parallelization plugin, header plugin, cicp/MHC2 tags, OkLab profile, cube-file devicelink, premultiplied-alpha formats, `cmsFLAGS_COPY_ALPHA`, `cmsGetTransformPipeline`, UTF-8 MLU/profile-info).
No AGENTS.md exists in the repo (the user's global CLAUDE.md asked to read it first; it is absent).

---------------------------------------------------------------------------------------------------

## 1. Overview and role in the pipeline

These three headers contain no algorithms of consequence; they are the **type system and contract** of the whole library:

* `lcms2.h` = public API: base numeric typedefs, ICC signature enums (tag/type/colorspace/class/platform/stage/curve-seg/technology), the 32-bit pixel-format bitfield (`TYPE_*`, `T_*`, `*_SH`), CIE colour structs, tone curve / pipeline / stage / MLU / named-colour / profile-sequence / dict / IT8 / GBD / transform / profile-IO / virtual-profile / PostScript APIs, intents and `cmsFLAGS_*`.
* `lcms2_plugin.h` = plugin API: vector/matrix helpers, MD5, memory hooks, `cmsIOHANDLER` vtable, endian/fixed-point/date helpers, the `cmsPluginBase` linked-list plugin protocol and one plugin struct per extension point (memory, interpolation, parametric curves, formatters, tag type, tag, intent, MPE, optimization, transform, mutex, parallelization, header), and the stage-data structs (`_cmsStageToneCurvesData`, `_cmsStageMatrixData`, `_cmsStageCLutData`) and `cmsInterpParams`.
* `lcms2_internal.h` = private glue: fixed-point and quick-floor helpers, alignment macros, mutex primitives, the **context struct** with per-plugin "chunks", sub-allocator, in-memory MLU / named-colour / ICC-profile / curve / stage / pipeline / transform structs, and declarations of cross-file internal functions.

Position in the dependency graph: every other `src/*.c` includes `lcms2_internal.h`. Porting this unit **first** (as crate-level types, enums, constants, traits and the small numeric helpers) unblocks all other units. In Rust it dissolves into: `lcms_core::{types, sig, format, plugin(traits), context, fixed}` plus the *struct layouts* that other modules own (curve, stage, pipeline, profile, transform, MLU, named-colour), which should be defined in the module that owns the behaviour and not here.

Headers contain only 8 inline functions with logic (all in `lcms2_internal.h`): `_cmsToFixedDomain`, `_cmsFromFixedDomain`, `_cmsQuickFloor`, `_cmsQuickFloorWord`, `_cmsQuickSaturateWord`, plus macros `FROM_8_TO_16`, `FROM_16_TO_8`, `FIXED_TO_INT`, `FIXED_REST_TO_INT`, `ROUND_FIXED_TO_INT`, `_cmsALIGNLONG`, `_cmsALIGNMEM`. Everything else is declaration. Usage counts of the numeric helpers across the code base (so tests prioritise them): cmspack.c 138, cmsintrp.c 46, cmsopt.c 25, fast_float/* ~50, cmsalpha.c 11, cmscnvrt.c 6.

---------------------------------------------------------------------------------------------------

## 2. Function inventory

Legend: `E` = exported (CMSAPI/CMSEXPORT), `S` = static inline / macro in header, `D` = declaration only (implemented in another .c; the implementing unit's spec owns the port). "Complexity" is for the *header-level* work (type + signature), not the implementing algorithm; implementer-unit complexity is noted in "notes" where it matters.

### 2.1 Logic that lives in the headers

| name | S/E | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsQuickFloor(f64)->int` | S | 16 | magic-number floor (2^36*1.5 trick) | **complex** | Must replicate the double-rounding behaviour, not `f64::floor`. See sec 4.1. `CMS_DONT_USE_FAST_FLOOR` variant is not what the reference build uses; differential build must use default. |
| `_cmsQuickFloorWord(f64)->u16` | S | 3 | floor(d) for 0..65535 via QuickFloor(d-32767)+32767 | complex | Cast chain `(u16)(int) + 32767U` then truncation to u16; see 4.2. |
| `_cmsQuickSaturateWord(f64)->u16` | S | 6 | `d+=0.5` clamp to 0..0xffff then QuickFloorWord | complex | NaN falls through both comparisons (see 4.3). |
| `_cmsToFixedDomain(int)->S15F16` | S | 1 | 0..65535 -> 0..65536 domain: `a + ((a+0x7fff)/0xffff)` | complex | Signed truncating division; wrapping ops (4.4). |
| `_cmsFromFixedDomain(S15F16)->int` | S | 1 | inverse: `a - ((a+0x7fff)>>16)` | complex | Arithmetic shift of signed int. |
| `FROM_8_TO_16`, `FROM_16_TO_8` | S(macro) | 2 | 8<->16 bit replicate / round | simple (but bit-exact) | `FROM_16_TO_8` = `((v*65281u + 8388608u) >> 24) & 0xFF` in u32. |
| `FIXED_TO_INT`, `FIXED_REST_TO_INT`, `ROUND_FIXED_TO_INT` | S(macro) | 3 | 16.16 fixed-point split/round | simple | Operate on whatever integer type the caller has (usually `i32`/`u32`); make them generic or provide `i32`/`u32` variants; `>>` on signed is arithmetic. |
| `_cmsALIGNLONG`, `_cmsALIGNMEM` | S(macro) | 2 | round up to 4 / ptr-size | simple | `_cmsALIGNLONG` is needed for ICC tag padding (4 bytes) - keep. `_cmsALIGNMEM` only serves the sub-allocator and mem plugin: **drop**. |
| `MAX_ENCODEABLE_XYZ`, `MIN/MAX_ENCODEABLE_ab2/ab4`, `MATRIX_DET_TOLERANCE`, `MAX_STAGE_CHANNELS(128)`, `MAX_TABLE_TAG(100)`, `M_PI`, `M_LOG10E` | S(const) | 10 | numeric constants | simple | `const f64`; `core::f64::consts::PI`, `LOG10_E` give bit-identical values to the literals. |
| `cmsUNUSED_PARAMETER`, `cmsINLINE`, `CMS_NO_SANITIZE`, `_cmsAssert`, `CMSREGISTER`, `CMSCHECKPOINT`, MSVC shims | S | ~60 | compiler glue | simple | Drop. `_cmsAssert` -> `debug_assert!`. |
| `_cmsLockPrimitive/_cmsUnlockPrimitive/_cmsInitMutexPrimitive/_cmsDestroyMutexPrimitive/_cmsEnterCriticalSectionPrimitive/_cmsLeaveCriticalSectionPrimitive` (3 variants: win32 CRITICAL_SECTION, pthread, no-op `int`) | S | ~190 | mutex primitives | simple | **Drop entirely** in lcms-core. Needed shared state is `Arc`/`Mutex` (std) or `spin`/`RefCell` in lcms-std only. See sec 3.7. |

### 2.2 Exported public API groups (lcms2.h) - declarations only; implemented elsewhere

| group (representative names) | S/E | ~decl count | purpose | complexity (of header port) | porting notes |
|---|---|---|---|---|---|
| Version / non-std: `cmsGetEncodedCMMversion`, `cmsstrcasecmp`, `cmsfilelength` | E | 3 | version, case-insensitive compare, FILE length | simple | `cmsfilelength` -> lcms-std only. `cmsstrcasecmp` -> ASCII `eq_ignore_ascii_case` (C uses locale-free toupper). |
| Context: `cmsCreateContext`, `cmsDeleteContext`, `cmsDupContext`, `cmsGetContextUserData` | E | 4 | per-context plugin/user-data container | complex (design) | -> `Context` struct (sec 3.2). `ContextID` params vanish from every API; `THR` twins collapse into one function taking `&Context`. |
| Plugin reg.: `cmsPlugin`, `cmsPluginTHR`, `cmsUnregisterPlugins[THR]` | E | 4 | register `cmsPluginBase` chain | complex (design) | -> typed registration methods on `Context`/`ContextBuilder` (sec 3.3). |
| Error logging: `cmsSetLogErrorHandler[THR]`, `cmsERROR_*` (14 codes), `cmsSignalError` | E | 3 + 14 | log callback | simple | Result-based; keep `ErrorCode` enum for `Error` kind; optional `log` callback trait kept (decision: error-handler *plugin* removed, but diagnostics hook is optional - see open questions). |
| Colorimetry: `cmsD50_XYZ/xyY`, `cmsXYZ2xyY`, `cmsxyY2XYZ`, `cmsXYZ2Lab`, `cmsLab2XYZ`, `cmsLab2LCh`, `cmsLCh2Lab`, `cmsLabEncoded2Float[V2]`, `cmsFloat2LabEncoded[V2]`, `cmsXYZEncoded2Float`, `cmsFloat2XYZEncoded`, DeltaE x5, `cmsWhitePointFromTemp`, `cmsTempFromWhitePoint`, `cmsAdaptToIlluminant` | E | 22 | cmspcs.c / cmswtpnt.c | simple signature | Out-pointers -> return values (`fn xyz2lab(wp:&CIEXYZ, xyz:&CIEXYZ)->CIELab`). Math is owned by the implementing units (see cmspcs/cmswtpnt specs). |
| CIECAM02: `cmsCIECAM02Init/Done/Forward/Reverse`, `cmsViewingConditions` | E | 4 | cmscam02.c | simple signature | `Init`->`Cam02::new(&ViewingConditions)->Option<Cam02>`; `Done` -> Drop. |
| Tone curves: `cmsBuild{Segmented,Parametric,Gamma,TabulatedToneCurve16,TabulatedToneCurveFloat}`, `cmsFreeToneCurve[Triple]`, `cmsDupToneCurve`, `cmsReverseToneCurve[Ex]`, `cmsJoinToneCurve`, `cmsSmoothToneCurve`, `cmsEvalToneCurveFloat/16`, `cmsIs*`, `cmsGetToneCurveParametricType`, `cmsEstimateGamma`, `cmsGetToneCurveSegment`, `cmsGetToneCurveEstimatedTable[Entries]` | E | 21 | cmsgamma.c | simple signature | `ToneCurve` owns Vecs; no Free. `cmsCurveSegment` -> enum Segment (3.5). |
| Pipelines & stages: `cmsPipelineAlloc/Free/Dup/Cat/Eval16/EvalFloat/EvalReverseFloat/InsertStage/UnlinkStage/CheckAndRetreiveStages(varargs)/SetSaveAs8bitsFlag`, `cmsStageAlloc{Identity,ToneCurves,Matrix,CLut16bit,CLutFloat,CLut16bitGranular,CLutFloatGranular}`, `cmsStageDup/Free/Next/Input/OutputChannels/Type/Data`, `cmsStageSampleCLut16bit/Float`, `cmsSliceSpace16/Float`, `SAMPLER_INSPECT` | E | ~40 | cmslut.c | simple signature; `CheckAndRetreiveStages` is **complex** (C varargs) | Stage `Next` pointer linked list -> `Vec<Stage>`. `CheckAndRetreiveStages` -> a pattern-match helper `fn match_stages(&self, types:&[StageSig]) -> Option<Vec<&Stage>>` (no varargs). Samplers -> closures / `FnMut(&[u16],&mut [u16])->bool`. |
| MLU: `cmsMLUalloc/free/dup/setASCII/setWide/setUTF8/getASCII/getWide/getUTF8/getTranslation/translationsCount/translationsCodes`, `cmsNoLanguage`, `cmsNoCountry`, `cmsV2Unicode` | E | 13 | cmsnamed.c | simple signature | `wchar_t` is 4 bytes on most C targets and 2 on Windows, but 4 on **wasm32/emscripten**; Rust port should use `&str`/`Vec<u16>` (UTF-16 as stored in ICC) and not expose `wchar_t`. Language/country codes -> `[u8;2]`. |
| Named colours: `cmsAllocNamedColorList`, `cmsAppendNamedColor`, `cmsNamedColor{Count,Index,Info}`, `cmsGetNamedColorList(xform)` | E | 8 | cmsnamed.c | simple | `Vec<NamedColor>`. Fixed-size `char Name[256]` -> `String` (truncate at 255 bytes to match). |
| Profile seq: `cmsAllocProfileSequenceDescription`, `cmsDup...`, `cmsFree...`, `cmsPSEQDESC`, `cmsSEQ` | E | 3 | cmsnamed.c | simple | `Vec<ProfileSeqDesc>`. |
| Dictionary: `cmsDict{Alloc,Free,Dup,AddEntry,GetEntryList,NextEntry}`, `cmsDICTentry` | E | 6 | cmsnamed.c | simple | intrusive singly-linked list -> `Vec<DictEntry>` with insertion order preserved *as the C list order* (C prepends; verify in cmsnamed.c spec). |
| Profile access: `cmsCreateProfilePlaceholder`, `cmsGetTagCount/Signature/OffsetAndSize`, `cmsIsTag`, `cmsReadTag`, `cmsWriteTag`, `cmsLinkTag`, `cmsTagLinkedTo`, `cmsReadRawTag`, `cmsWriteRawTag`, header getters/setters (~30), `cmsIsIntentSupported/MatrixShaper/CLUT`, `_cmsICCcolorSpace`, `_cmsLCMScolorSpace`, `cmsChannelsOf[ColorSpace]`, `cmsFormatterForColorspaceOfProfile`, `cmsFormatterForPCSOfProfile`, `cmsGetProfileInfo[ASCII/UTF8]` | E | ~55 | cmsio0.c / cmsio1.c | **complex** (tag read/write typing) | `cmsReadTag` returns `void*` whose true type depends on the sig -> `enum TagData` + typed accessors (sec 3.4). |
| Profile IO: `cmsOpenProfileFromFile[THR]`, `...FromStream[THR]`, `...FromMem[THR]`, `...FromIOhandlerTHR`, `...FromIOhandler2THR`, `cmsCloseProfile`, `cmsSaveProfileToFile/Stream/Mem/IOhandler` | E | 13 | cmsio0.c | simple signature | File/Stream variants -> lcms-std; Mem + IOhandler stay in core (as `&[u8]`, `Vec<u8>` and `trait IoHandler`). `sAccess` ("r"/"w") -> `OpenMode` enum. |
| Virtual profiles: `cmsCreate{RGB,Gray,LinearizationDeviceLink,InkLimitingDeviceLink,DeviceLinkFromCubeFile,Lab2,Lab4,XYZ,_sRGB,_OkLab,BCHSWabstract,NULL}Profile[THR]`, `cmsTransform2DeviceLink` | E | 24 | cmsvirt.c | simple signature | `...FromCubeFile(char* file)` is file I/O -> lcms-std wrapper over a core `from_cube_str(&str)`. |
| Intents / flags: `INTENT_*` (10 values), `cmsGetSupportedIntents[THR]`, `cmsFLAGS_*` (22 values + `cmsFLAGS_GRIDPOINTS(n)`) | E | 2 + const | flags | simple | `bitflags!`-style newtype `Flags(u32)` (must keep numeric values; some are overloaded: `cmsFLAGS_CLUT_POST_LINEARIZATION=0x1`, `cmsFLAGS_FORCE_CLUT=0x2`, `cmsFLAGS_NOWHITEONWHITEFIXUP=0x4`, `cmsFLAGS_CAN_CHANGE_FORMATTER=0x02000000` is internal-only; `cmsFLAGS_NODEFAULTRESOURCEDEF=0x01000000` is PS-only and collides numerically with `SAMPLER_INSPECT=0x01000000` which is a *different* flag-space). Keep as `u32` consts in separate namespaces. |
| Transforms: `cmsCreateTransform[THR]`, `cmsCreateProofingTransform[THR]`, `cmsCreateMultiprofileTransform[THR]`, `cmsCreateExtendedTransform`, `cmsDeleteTransform`, `cmsDoTransform`, `cmsDoTransformStride`, `cmsDoTransformLineStride`, alarm codes get/set [THR], `cmsSetAdaptationState[THR]`, getters (`cmsGetTransformContextID/InputFormat/OutputFormat/Pipeline/GamutCheckPipeline/InputColorants/OutputColorants`), `cmsChangeBuffersFormat` | E | 30 | cmsxform.c | simple signature; `cmsDoTransform*` are the hot path | `void* in, void* out` byte buffers -> typed-by-format: provide `do_transform_bytes(&self, &[u8], &mut [u8], pixels)` plus generic `do_transform<I:Pixel,O:Pixel>(...)`. The alarm-codes and adaptation-state are *context-global mutable state* (sec 3.2). |
| PostScript: `cmsGetPostScriptColorResource`, `cmsGetPostScriptCSA/CRD`, `cmsPSResourceType` | E | 3 | cmsps2.c | simple | Output to `IoHandler` / `Vec<u8>`. |
| IT8/CGATS: `cmsIT8*` (~45) | E | 45 | cmscgats.c | simple signature | `char***` out-params -> return `Vec<String>`. `cmsIT8LoadFromFile/SaveToFile` -> lcms-std. |
| Gamut boundary: `cmsGBDAlloc/Free`, `cmsGDBAddPoint/Compute/CheckPoint` | E | 5 | cmssm.c | simple signature | Note the C typo `GDB` vs `GBD` in names; in Rust use `GamutBoundary::{add_point, compute, check_point}`. |
| Feature detect: `cmsDetectBlackPoint`, `cmsDetectDestinationBlackPoint`, `cmsDetectTAC`, `cmsDetectRGBProfileGamma`, `cmsDesaturateLab` | E | 5 | cmssamp.c / cmsgmt.c | simple signature | |

### 2.3 Exported plugin API (lcms2_plugin.h)

| group | S/E | ~decl | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| Vec/Mat: `_cmsVEC3init/minus/cross/dot/length/distance`, `_cmsMAT3identity/isIdentity/per/inverse/solve/eval`, `cmsVEC3`, `cmsMAT3` | E | 12 | 3x3 double math (cmsmtrx.c) | **complex** (numerics: `inverse` uses det tolerance `MATRIX_DET_TOLERANCE`, `solve` calls inverse; `isIdentity` uses `CloseEnough` 1/65535) | `#[repr(C)] struct Vec3([f64;3]); struct Mat3([Vec3;3])`. Keep operation order identical (FP non-associativity). |
| MD5: `cmsMD5alloc/add/finish` | E | 3 | profile ID | simple | `Md5` struct with `update`/`finalize` (or a tested crate; but bit-exact digest is deterministic so any correct MD5 works). `finish` writes `cmsProfileID` (16 bytes). |
| Error: `cmsSignalError(ctx, code, fmt, ...)` | E | 1 | printf-style varargs | simple | `format_args!` / `Error` constructors. 2 KB truncation of messages is a C artefact; ignore. |
| Memory: `_cmsMalloc/MallocZero/Calloc/Realloc/Free/DupMem`, `_cmsPluginMalloc`, `_cmsSubAlloc*`, `_cmsInstallAllocFunctions`, `_cmsRegisterMemHandlerPlugin`, `cmsPluginMemHandler`, `_cmsMemPluginChunkType` | E/D | 6+8 | allocators | simple (delete) | **Removed by decision.** Callers use `Vec`/`Box`. Note `_cmsMalloc` limits: refuses size > 512 MiB-ish (`MAX_MEMORY_FOR_ALLOC`, in cmserr.c) - allocations above that return NULL and callers fail gracefully; port should keep an explicit `try_reserve` cap where C had it (check cmserr.c spec) so fuzz-like inputs do not OOM wasm. |
| IO handler: `struct _cms_io_handler` (+ `Read/Seek/Close/Tell/Write` fn ptrs), `_cmsReadUInt8/16/32/64/Float32/15Fixed16/XYZ/UInt16Array`, `_cmsWrite*` (8), `_cmsAdjustEndianess16/32/64`, `_cmsReadTypeBase/_cmsWriteTypeBase`, `_cmsReadAlignment/_cmsWriteAlignment`, `_cmsIOPrintf` | E | 27 | big-endian ICC read/write (cmsplugin.c) | simple (but byte-exact) | `trait IoHandler { fn read(&mut self, buf:&mut [u8])->usize; fn seek(&mut self, off:u32)->bool; fn tell(&self)->u32; fn write(&mut self, buf:&[u8])->bool; fn used_space(&self)->u32; fn reported_size(&self)->u32; }` + `MemReader`, `MemWriter`, `NullIo` in core; `FileIo` in lcms-std. `Close` -> Drop. `_cmsIOPrintf` -> `write_fmt`. Endianness helpers become `u16::from_be_bytes` etc.; `_cmsAdjustEndianess64` takes (Result*, QWord*) pointers -> `u64::swap_bytes`. |
| Fixed-point: `_cms8Fixed8toDouble`, `_cmsDoubleTo8Fixed8`, `_cms15Fixed16toDouble`, `_cmsDoubleTo15Fixed16` | E | 4 | ICC fixed formats (cmsplugin.c) | **complex** | Exact rounding: see 4.5. |
| Date: `_cmsEncodeDateTimeNumber`, `_cmsDecodeDateTimeNumber`, `struct tm` | E | 2 | ICC dateTimeNumber | simple | `struct tm` -> own `DateTime{year,month,day,hour,min,sec}` struct; **no libc `time`/`gmtime`** (wasm). `_cmsGetTime` (internal) -> pluggable clock: lcms-std uses `SystemTime`, wasm uses `js_sys::Date`, core takes a value. |
| Plugin foundation: `cmsPluginBase`, `cmsPlugin*Sig` x14, `cmsPluginMagicNumber`, `MAX_TYPES_IN_LCMS_PLUGIN=20` | E | 15 | tagged linked list of plugin structs | simple (delete) | Replaced by traits + `Vec<Box<dyn ...>>`. No magic/version/`Next`. |
| Interpolation plugin: `_cmsInterpFn16`, `_cmsInterpFnFloat`, `cmsInterpFunction` (union), `cmsInterpFnFactory`, `cmsInterpParams`, `CMS_LERP_FLAGS_*`, `MAX_INPUT_DIMENSIONS=15`, `cmsPluginInterpolation` | E | 7 | | **complex** (union + `const void* Table`) | See 3.5/3.6. |
| Parametric curve plugin: `cmsParametricCurveEvaluator`, `cmsPluginParametricCurves` | E | 2 | | simple | `trait ParametricCurveEvaluator`. |
| Formatter plugin: `cmsFormatter16`, `cmsFormatterFloat`, `cmsFormatter` (union), `cmsFormatterFactory`, `cmsFormatterDirection`, `CMS_PACK_FLAGS_*`, `cmsPluginFormatters` | E | 6 | | **complex** (formatters walk raw byte buffers and return advanced pointer) | See 3.6. |
| Tag-type plugin: `cmsTagTypeHandler` (4 fn ptrs + ContextID + ICCVersion), `cmsPluginTagType` | E | 2 | | **complex** (void* data) | See 3.4. |
| Tag plugin: `cmsTagDescriptor` (ElemCount, SupportedTypes[20], DecideType fn), `cmsPluginTag` | E | 2 | | simple | `struct TagDescriptor{ elem_count, supported_types: &'static [TagTypeSig], decide_type: fn(f64,&TagData)->TagTypeSig }`. |
| Intent plugin: `cmsIntentFn`, `cmsPluginRenderingIntent`, `_cmsDefaultICCintents` | E | 3 | | simple | `trait RenderingIntent`. |
| MPE plugin / stages: `_cmsStageEvalFn/DupElemFn/FreeElemFn`, `_cmsStageAllocPlaceholder`, `cmsPluginMultiProcessElement`, `_cmsStageToneCurvesData`, `_cmsStageMatrixData`, `_cmsStageCLutData` | E | 3 | | **complex** (`void* Data` + 3 fn ptrs) | `trait StageImpl: Send+Sync { fn eval(&self,&[f32],&mut [f32]); fn dup(&self)->Box<dyn StageImpl>; }` and `enum StageData`. |
| Optimization plugin: `_cmsOPToptimizeFn`, `_cmsPipelineEval16Fn`, `_cmsPipelineEvalFloatFn`, `_cmsPipelineSetOptimizationParameters`, `cmsPluginOptimization` | E | 4 | | **complex** | `trait Optimizer { fn optimize(&self, lut:&mut Pipeline, intent, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32)->bool; }`. Eval16 closure owns its private data -> `Box<dyn Fn(&[u16],&mut [u16])>`; FreeData/DupData callbacks disappear (closure captures + `Clone`). |
| Transform plugin: `cmsStride`, `_cmsTransformFn`, `_cmsTransform2Fn`, factories, `_cmsSetTransformUserData`, `_cmsGetTransformUserData`, `_cmsGetTransformFormatters16/Float`, `_cmsGetTransformFlags`, `cmsPluginTransform` | E | 7 | | **complex** | `trait TransformFactory`; transform kernel is `Box<dyn Fn(&Transform,&[u8],&mut [u8],u32 px,u32 lines,&Stride)>`; user data lives inside the closure. |
| Mutex plugin: `_cmsCreateMutex/Destroy/Lock/Unlock`, `cmsPluginMutex` | E | 5 | | simple (delete) | **Removed by decision.** |
| Parallelization plugin: `_cmsGetTransformWorker/MaxWorkers/WorkerFlags`, `CMS_GUESS_MAX_WORKERS=-1`, `cmsPluginParalellization` (note spelling) | E | 4 | scheduler callback splits scanlines across workers | complex (design) | In lcms-core: `trait Scheduler { fn run(&self, xform:&Transform, ..., worker:&dyn Fn(range)) }` defaulting to serial; lcms-std provides rayon impl. |
| Header plugin: `_cmsSetProfileUserData`, `_cmsGetProfileUserData`, `_cmsReadProfileHeaderFn`, `_cmsWriteProfileHeaderFn`, `cmsPluginHeader` | E | 4 | custom ICC header hook (e.g. iccMAX v5) | simple | `trait HeaderHandler { fn read(&self,&mut Profile,&mut dyn IoHandler)->bool; fn write(...)->bool; }`; user data = `Option<Box<dyn Any+Send+Sync>>` on `Profile`. |

### 2.4 Internal (lcms2_internal.h) cross-file declarations

| group | S/E | count | purpose | complexity | notes |
|---|---|---|---|---|---|
| `_cmsRegister*Plugin` (14) | D | 14 | plugin installers in each .c | simple | Replaced by `Context::register_*`. |
| `_cmsContextGetClientChunk`, `_cmsGetContext`, `_cmsAlloc*Chunk` (13), chunk typedefs (13), `Context0` globals `_cms*Chunk` (13 externs) | D/S | ~40 | context-client chunks with copy-on-dup | **complex** (design) | See 3.2. |
| `_cmsSubAllocator` (+4 funcs) | D | 5 | bump allocator for context data & MPE/linked-list nodes | simple (delete) | Replace with owned Rust containers. |
| Struct defs: `_cmsMLUentry`, `_cms_MLU_struct`, `_cmsNAMEDCOLOR`, `_cms_NAMEDCOLORLIST_struct`, `_cmsICCPROFILE`, `_cms_curve_struct`, `_cmsStage_struct`, `_cmsPipeline_struct`, `_cmsCACHE`, `_cmstransform_struct` | S | 10 | in-memory layouts | **complex** (profile & transform) | See 3.5. Each is owned by the implementing module. |
| Internal fn decls: `_cmsReadHeader/_cmsWriteHeader/_cmsSearchTag`, `_cmsGetTagTypeHandler/_cmsGetTagTrueType/_cmsGetTagDescriptor/_cmsAvoidTypeCheckOnTags`, `_cmsTagSignature2String`, `_cmsComputeInterpParams[Ex]`, `_cmsFreeInterpParams`, `_cmsSetInterpolationRoutine`, special stages (`_cmsStageAlloc{Lab2XYZ,XYZ2Lab,LabPrelin,LabV2ToV4,LabV2ToV4curves,LabV4ToV2,NamedColor,IdentityCurves,IdentityCLut}`, `_cmsStageNormalize{From,To}{Lab,Xyz}Float`, `_cmsStageClipNegatives`, `_cmsStageGetPtrToCurveSet`), `_cmsRead{Input,Output,Devicelink}LUT`, `_cmsReadMediaWhitePoint`, `_cmsReadCHAD`, `_cmsLinkProfiles`, `_cmsReadProfileSequence/_cmsWriteProfileSequence/_cmsCompileProfileSequence`, `_cmsQuantizeVal`, `_cmsReasonableGridpointsByColorspace`, `_cmsEndPointsBySpace`, `_cmsOptimizePipeline`, `_cmsCreateGamutCheckPipeline`, `_cmsFormatterIsFloat/Is8bit`, `_cmsGetFormatter`, `_cmsHalf2Float/_cmsFloat2Half`, `_cmsHandleExtraChannels`, `_cmsChain2Lab`, `_cmsBuildKToneCurve`, `_cmsAdaptationMatrix`, `_cmsBuildRGB2XYZtransferMatrix`, `_cmsGetTime` | D | ~50 | cross-module contracts | n/a | These become `pub(crate)` functions in the module that implements them. |

---------------------------------------------------------------------------------------------------

## 3. Data structures and Rust mapping

### 3.1 Base types

| C | Rust |
|---|---|
| `cmsUInt8/Int8/UInt16/Int16/UInt32/Int32/UInt64/Int64Number` | `u8,i8,u16,i16,u32,i32,u64,i64`. The `CMS_DONT_USE_INT64` `[u32;2]` fallback is dropped. |
| `cmsFloat32Number/Float64Number` | `f32/f64` |
| `cmsBool` (int) | `bool` in Rust APIs. Careful: a few C paths store `cmsBool` into formats/flags or compare to `TRUE` literal; none relies on non-0/1 values in the headers. |
| `cmsS15Fixed16Number` | `type S15Fixed16 = i32` (newtype optional; plain alias recommended for bit-exact ports) |
| `cmsU8Fixed8Number` / `cmsU16Fixed16Number` | `u16` / `u32` |
| `cmsSignature` + 8 big enums | `#[repr(transparent)] struct Signature(u32)` **not** Rust `enum`: ICC files contain arbitrary unknown signatures and C code freely casts any u32 into them (e.g. unknown tag, plugin-defined tag types, custom stage types like `cmsSigXYZ2LabElemType`). Provide `TagSig(u32)`, `TagTypeSig(u32)`, `ColorSpaceSig(u32)`, `ProfileClassSig(u32)`, `PlatformSig(u32)`, `TechnologySig(u32)`, `StageSig(u32)`, `CurveSegSig(u32)` newtypes with `pub const` associated constants for each named value (about 110 tag consts, ~35 type, ~45 colourspace, 11 class, 6 platform, 26 technology, 16 stage). Note aliases (`cmsSigBlueColorantTag == cmsSigBlueMatrixColumnTag == 'bXYZ'`; `cmsSigChromaticityType/Tag == 'chrm'`; `cmsSigNamedColorClass == cmsSigNamedData == 'nmcl'`; `cmsSigXYZType == cmsSigXYZData == 'XYZ '`) - a Rust `enum` would **not** allow duplicate discriminants, which is the second reason to use consts. |
| `cmsProfileID` union (ID8[16]/ID16[8]/ID32[4]) | `struct ProfileId([u8;16])` with `id16()/id32()` accessors that decode via `from_ne_bytes`? **Note**: C union reads are native-endian. Only ID8 is used for serialization (MD5 output is a byte string); ID16/ID32 are used in the `cmsMD5finish` byte-swap path (see cmsmd5.c spec). Do not expose ID16/ID32 except where cmsmd5.c needs them; define semantics as little-endian host (wasm32 and x86 are LE). |
| `cmsCIEXYZ/xyY/Lab/LCh/JCh/XYZTRIPLE/xyYTRIPLE` | `#[derive(Copy,Clone,Debug,PartialEq,Default)] struct` with identical field names (`X,Y,Z`; `x,y,Y`; `L,a,b`; ...). Use `#[allow(non_snake_case)]`. |
| `cmsICCHeader`, `cmsTagEntry`, `cmsTagBase`, `cmsDateTimeNumber`, `cmsEncodedXYZNumber` | Do **not** reproduce as `repr(C)` and transmute. Header is parsed/serialised field by field with BE helpers (the C code does that too, in `_cmsReadHeader`). Keep `struct IccHeader` for convenience. |
| `cmsICCData` (flexible array `data[1]`) | `struct IccData{ flag:u32, data:Vec<u8> }` (`len` field redundant; but note `len` semantic: includes the trailing NUL for ASCII - see cmstypes spec). |
| `cmsICCMeasurementConditions`, `cmsICCViewingConditions`, `cmsViewingConditions`, `cmsVideoSignalType` (cicp), `cmsMHC2Type` | plain structs. `cmsMHC2Type` has three raw `cmsFloat64Number*` curves of `CurveEntries` -> `Vec<f64>` x3; `XYZ2XYZmatrix[3][4]` -> `[[f64;4];3]`. |
| `cmsHANDLE`/`cmsHPROFILE`/`cmsHTRANSFORM` (`void*`) | Concrete owning types: `Profile`, `Transform`, `It8`, `GamutBoundary`, `Cam02`, `Dict`. No generic handle. |
| `cmsContext` (pointer to struct, with NULL = global Context0) | `Context` struct (3.2). The "NULL context" default maps to `Context::default()` (a global-free value); there is no mutable global. |
| `FILE*` | absent from core; lcms-std only. |
| `struct tm` | own `DateTime` (see 2.3). |
| `wchar_t*` | `&[u16]`/`String`. |

### 3.2 Context struct and chunks (core design)

C: `struct _cmsContext_struct { Next; MemPool; void* chunks[MemoryClientMax=17]; DefaultMemoryManager }`, enum `_cmsMemoryClient { UserPtr, Logger, AlarmCodesContext, AdaptationStateContext, MemPlugin, InterpPlugin, CurvesPlugin, FormattersPlugin, TagTypePlugin, TagPlugin, IntentPlugin, MPEPlugin, OptimizationPlugin, TransformPlugin, MutexPlugin, ParallelizationPlugin, HeaderPlugin }`. A chunk that is NULL falls back to the static Context0 chunk (`_cmsInterpPluginChunk`, etc.); `cmsDupContext` deep-copies each chunk with `_cmsAlloc*Chunk(ctx, src)`.
There is also a global linked list of contexts and a **global mutex-protected `contexts` list** (cmsplugin.c); and `_cmsGetContext` verifies a magic number.

Rust design:

```rust
pub struct Context {
    user_data: Option<Arc<dyn Any + Send + Sync>>,          // UserPtr
    logger: Option<Arc<dyn Fn(ErrorCode, &str) + Send + Sync>>, // Logger chunk (optional)
    alarm_codes: [u16; MAX_CHANNELS],                        // AlarmCodesContext, default all 0 except [0..3]=0x7F00 -> see below
    adaptation_state: f64,                                   // default 1.0
    interpolators: Option<Arc<dyn InterpFactory>>,           // single factory (C stores 1)
    parametric_curves: Vec<Arc<dyn ParametricCurveSet>>,     // linked list, newest first
    formatters: Vec<Arc<dyn FormatterFactory>>,              // newest first
    tag_types: Vec<Arc<dyn TagTypeHandler>>,                 // newest first
    tags: Vec<(TagSig, TagDescriptor)>,                      // newest first
    intents: Vec<RegisteredIntent>,
    mpe_types: Vec<Arc<dyn TagTypeHandler>>,
    optimizers: Vec<Arc<dyn Optimizer>>,
    transform_factories: Vec<Arc<dyn TransformFactory>>,
    scheduler: Option<Arc<dyn Scheduler>>, max_workers: i32, worker_flags: u32,   // ParallelizationPlugin
    header_plugin: Option<HeaderHandler>, icc_version: u32,                       // HeaderPlugin
}
```

* `Context: Clone` replaces `cmsDupContext`. `Arc` for cheap duplication, `Send+Sync` bounds because lcms-std wants rayon.
* The default (built-in) tables (parametric curve types 1..8 & 108/109 etc., default intents, default tag descriptors, default tag types, default formatters, default optimizations) are the "Context0 fallback". In Rust they are **built-ins consulted after `context.registered` lists**; they need not be stored in `Context`. **Order of search matters** (plugin first, then built-in) - preserve it.
* Mem and Mutex plugin chunks: deleted. `UsrMutex` in `_cmsICCPROFILE` (per-profile mutex for `cmsReadTag` caching) -> in Rust, `Profile::read_tag(&mut self)` or interior `Mutex` under `std` feature. In core: `RefCell`-free design by taking `&mut self` (breaking the `&self` C shape, simplest and `no_std`-safe) or `spin::Mutex` behind a cfg.
* `cmsSetAdaptationState` returns previous value; `cmsSetAlarmCodes` mutate context -> `&mut Context` methods. Because contexts are used behind `Arc` in transforms, **read** these at transform creation time (C reads alarm codes at `cmsCreateTransform`... verify in cmsxform spec: `Alarm codes` are read via `cmsGetAlarmCodesTHR` in `_cmsCreateExtendedTransform` gamut-check setup and `AdaptationState` via `_cmsGetAdaptationState`-like read in `cmsCreateExtendedTransform`). Snapshot semantic = Rust copy at creation.
* Default alarm codes: check cmserr.c `_cmsAlarmCodesChunk = {{0x7F00, 0x7F00, 0x7F00, 0, ...}}` (spec owner: cmserr/cmsplugin). Default adaptation `1.0` (cmscnvrt.c `_cmsAdaptationStateChunk = {1.0}`).

### 3.3 Plugin system -> traits

C `cmsPluginBase {Magic='acpp', ExpectedVersion, Type, Next}` plus tagged structs, cast from `void*` inside `cmsPlugin()`. Rust: no `void*`. Provide

```rust
pub enum Plugin {                       // closed set; replaces cmsPluginBase chain
    Interpolation(Arc<dyn InterpolatorFactory>),
    ParametricCurves(Arc<dyn ParametricCurves>),
    Formatters(Arc<dyn FormatterFactory>),
    TagType(Arc<dyn TagTypeHandler>),
    Tag { sig: TagSig, desc: TagDescriptor },
    RenderingIntent { intent: u32, description: String, link: Arc<dyn IntentLinker> },
    MultiProcessElement(Arc<dyn TagTypeHandler>),
    Optimization(Arc<dyn Optimizer>),
    Transform(Arc<dyn TransformFactory>),
    Parallelization { max_workers: i32, flags: u32, scheduler: Arc<dyn Scheduler> },
    Header { icc_version: u32, handler: Arc<dyn HeaderHandler> },
}
impl Context { pub fn register(&mut self, p: Plugin) -> Result<(), Error>; pub fn unregister_all(&mut self); }
```

`ExpectedVersion` check (`plugin.ExpectedVersion > LCMS_VERSION` -> reject "plugin needs newer lcms") is dropped (static typing). `Next` chains: caller passes iterator / multiple `register` calls. Behavioural details that **must** be preserved (owned by cmsplugin.c, but dictated by header semantics):
* registration of NULL (`Plugin==NULL`) = reset to defaults (`cmsUnregisterPlugins`);
* each plugin type *prepends* to its list so newest wins; interpolation and parallelization and header plugins are *single-slot* replace;
* formatter factory returns `cmsFormatter` union with both pointers NULL meaning "not handled", and the search then continues.

Trait sketches (all `Send + Sync`):

```rust
pub trait InterpolatorFactory { fn make(&self, n_in:u32, n_out:u32, flags:u32) -> Option<InterpFn>; }
pub enum InterpFn { Lerp16(fn(&[u16], &mut [u16], &InterpParams)), LerpFloat(fn(&[f32], &mut [f32], &InterpParams)) } // replaces union
pub trait ParametricCurves { fn function_types(&self)->&[(u32 /*type*/, u32 /*nparams*/)]; fn eval(&self, ty:i32, params:&[f64;10], r:f64)->f64; }
pub trait FormatterFactory { fn get(&self, ty:u32, dir:Direction, flags:u32) -> Option<Formatter>; }
pub enum Formatter { F16(fn(&mut TransformInfo, &mut [u16], &mut [u8]/*cursor*/, stride)->usize), FFloat(...) }
pub trait TagTypeHandler { fn signature(&self)->TagTypeSig; fn read(&self, io:&mut dyn IoHandler, size_of_tag:u32) -> Result<(TagData, u32 /*n_items*/)>; fn write(&self, io:&mut dyn IoHandler, data:&TagData, n_items:u32)->Result<()>; fn dup(&self, d:&TagData, n:u32)->TagData; /* free = Drop */ }
pub trait IntentLinker { fn link(&self, ctx:&Context, intents:&[u32], profiles:&[&Profile], bpc:&[bool], adapt:&[f64], flags:u32) -> Option<Pipeline>; }
pub trait Optimizer { fn optimize(&self, lut:&mut Pipeline, intent:u32, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32)->bool; }
pub trait StageImpl: Send + Sync { fn eval(&self,in_:&[f32],out:&mut [f32]); fn dup(&self)->Box<dyn StageImpl>; fn as_any(&self)->&dyn Any; }
pub trait TransformFactory { fn make(&self, lut:&mut Pipeline, in_fmt:&mut u32, out_fmt:&mut u32, flags:&mut u32) -> Option<TransformKernel>; }
pub trait Scheduler { fn run(&self, x:&Transform, inp:&[u8], out:&mut [u8], ppl:u32, lines:u32, stride:&Stride); }
pub trait HeaderHandler { fn read(&self,p:&mut Profile,io:&mut dyn IoHandler)->bool; fn write(&self,p:&Profile,io:&mut dyn IoHandler)->bool; }
```

`cmsFormatter16` signature takes `CMSREGISTER cmsUInt16Number Values[]` and returns `cmsUInt8Number*` (advanced pointer). In Rust, return the number of bytes consumed or a `&mut` cursor; the hot loops (cmspack.c, 138 numeric-helper uses) should take `(&[u8]/&mut [u8], offset)` slices, with `Stride` (planar) as a *byte offset*; the cargo-cult of pointer arithmetic with extra-channel skipping needs care (cmspack spec).

### 3.4 Tag data (`void*` -> enum)

`cmsReadTag` returns `void*` pointing to a type-specific C struct (`cmsToneCurve*`, `cmsMLU*`, `cmsCIEXYZ*`, `cmsPipeline*`, `cmsNAMEDCOLORLIST*`, `cmsSEQ*`, `cmsICCData*`, `cmsScreening*`, `cmsUcrBg*`, `cmsICCMeasurementConditions*`, `cmsICCViewingConditions*`, `cmsVideoSignalType*`, `cmsMHC2Type*`, `cmsHANDLE` (dict), `cmsCIExyYTRIPLE*`, `cmsUInt32Number*` (sig/tech/uint arrays), `cmsDateTimeNumber`/`struct tm*`, `cmsFloat64Number[9]` chad, `cmsUInt16Number*`...). Rust:

```rust
pub enum TagData {
    Xyz(CIEXYZ), XyzArray(Vec<CIEXYZ>)?, Chromaticity(CIExyYTriple), Curve(ToneCurve), Mlu(Mlu), Lut(Pipeline), NamedColors(NamedColorList),
    ProfileSeq(ProfileSeq), IccData(IccData), Measurement(MeasurementConditions), ViewingConditions(ViewingConditions),
    Screening(Screening), UcrBg(UcrBg), Dict(Dict), DateTime(DateTime), Signature(u32), U16Array(Vec<u16>), U32Array(Vec<u32>), U64Array(Vec<u64>), U8Array(Vec<u8>),
    S15F16Array(Vec<f64>), Cicp(VideoSignalType), Mhc2(Mhc2), Chad(Mat3 /* 9 doubles */), ColorantTable(NamedColorList), Vcgt([ToneCurve;3]), Raw(Vec<u8>), Custom(Box<dyn Any+Send+Sync>) /* plugin types */
}
```
Typed accessors (`profile.read_tag_xyz(sig) -> Option<&CIEXYZ>` etc.) are layered on top; `cmsWriteTag(sig, const void* data)` becomes `write_tag(sig, TagData)`. The `_cmsAvoidTypeCheckOnTags` / `_cmsGetTagTrueType` / `DecideType(ICCVersion, Data)` machinery maps naturally onto matching `TagData` variants. `nItems` (array count) is an out-param in `ReadPtr`; `ElemCount` in descriptor. Preserve both.

### 3.5 Internal structs

* **`cmsInterpParams`** (`ContextID, dwFlags, nInputs, nOutputs, nSamples[15], Domain[15], opta[15], const void* Table, cmsInterpFunction Interpolation`): `struct InterpParams { flags:u32, n_inputs:u32, n_outputs:u32, n_samples:[u32;15], domain:[u32;15], opta:[u32;15], table: Table, interp: InterpFn }` where `enum Table { U16(Arc<[u16]>/Vec<u16>), F32(Vec<f32>) }` replaces `const void*` (sampled as u16 or f32 depending on `CMS_LERP_FLAGS_FLOAT`). `Interpolation` union -> `InterpFn` enum. **Ownership risk**: C `Table` is a *borrowed* pointer into the stage's table (`_cmsStageCLutData::Tab.T`) or curve `Table16`; the params struct is allocated separately. In Rust either (a) have `Clut` own the table and the params hold only metadata + evaluate takes the table slice as an argument (`lerp(&self, table:&[u16], input, output)`), or (b) `Arc<[u16]>`. Recommend (a): zero-copy and no self-reference. Pick one convention in the interp spec and apply to curves/CLUT/optimizer.
* **`_cms_curve_struct`**: `{ InterpParams*, nSegments, Segments*, SegInterp**, Evals*, nEntries, Table16* }` -> `struct ToneCurve { interp: InterpParams, segments: Vec<CurveSegment>, seg_interp: Vec<Option<InterpParams>>, evals: Vec<ParamEval>, table16: Vec<u16> }`. `cmsCurveSegment { x0:f32, x1:f32, Type:i32, Params:[f64;10], nGridPoints, SampledPoints:*f32 }` -> `enum CurveSegment { Parametric{x0,x1,ty:i32,params:[f64;10]}, Sampled{x0,x1,points:Vec<f32>} }` (Type==0 means sampled). The `Evals` array holds a *function pointer per segment*: `type ParamEval = fn(i32,&[f64;10],f64)->f64` (built-in) or `Arc<dyn ParametricCurves>` (plugin).
* **`_cmsStage_struct`**: `{ContextID, Type, Implements, InputChannels, OutputChannels, EvalPtr, DupElemPtr, FreePtr, void* Data, Next}` -> `struct Stage { ty:StageSig, implements:StageSig, n_in:u32, n_out:u32, data: StageData }` with `enum StageData { Curves(Vec<ToneCurve>), Matrix{ coeffs:Vec<f64>, offset:Option<Vec<f64>>, rows, cols }, CLut(CLutData), Identity, Lab2Xyz, Xyz2Lab, LabV2ToV4(Mat), LabV4ToV2(Mat), NamedColor{..}, Normalize.., ClipNegatives, Custom(Box<dyn StageImpl>) }`; `EvalPtr` becomes a `match` (static dispatch for built-ins; `dyn` for plugin). `Next` -> `Vec<Stage>` in `Pipeline`. `_cmsStageCLutData` has a union `{u16* T; f32* TFloat}` + `HasFloatValues` -> `enum ClutTable { U16(Vec<u16>), F32(Vec<f32>) }`.
* **`_cmsPipeline_struct`**: `{Elements, InputChannels, OutputChannels, void* Data, Eval16Fn, EvalFloatFn, FreeDataFn, DupDataFn, ContextID, SaveAs8Bits}` -> `struct Pipeline { stages: Vec<Stage>, n_in, n_out, eval16: Option<Eval16>, eval_float: Option<EvalFloat>, save_as_8bits: bool }` where `Eval16 = Arc<dyn Fn(&[u16], &mut [u16]) + Send + Sync>`; `Data/FreeDataFn/DupDataFn` disappear (captured by the closure; `Arc` makes `Dup` cheap - *but* C `DupDataFn==NULL` means the optimized evaluator is **dropped** on `cmsPipelineDup` and the pipeline re-evaluates through stages; preserve that: only set `eval16` on dup if the optimizer provided a duplicable closure).
* **`_cms_MLU_struct`**: `Entries[]` (Language u16, Country u16, StrW offset, Len) + pooled UTF-16 buffer -> `struct Mlu { entries: Vec<MluEntry{lang:u16,country:u16,off:u32,len:u32}>, pool: Vec<u16> }`. **Keep offsets/len in bytes** exactly as C stores (`Len` in bytes; `StrW` byte offset) because tag writer lays them out from there. Language codes are packed with `_cmsAdjustEndianess16`-like (`strTo16`): `(c0<<8)|c1`.
* **`_cmsNAMEDCOLOR`/`_cms_NAMEDCOLORLIST_struct`**: `Name[256]`, `PCS[3]`, `DeviceColorant[16]`; `Prefix[33]`, `Suffix[33]` -> `String`s with the same truncation (32 chars) behaviour.
* **`_cmsICCPROFILE`**: `IOhandler`, `ContextID`, `struct tm Created`, header fields, `TagNames[100]/TagLinked/TagSizes/TagOffsets/TagSaveAsRaw/TagPtrs/TagTypeHandlers` parallel arrays, `IsWrite`, `UsrMutex`, `UsrData`, `FreeUsrData` -> `struct Profile { io: Option<Box<dyn IoHandler>>, created: DateTime, header..., tags: Vec<TagEntry{sig, linked:Option<TagSig>, size, offset, save_as_raw, data:Option<TagData>, handler:Option<Arc<dyn TagTypeHandler>>}> /* max 100 = MAX_TABLE_TAG, enforce */, is_write, user_data: Option<Box<dyn Any+Send+Sync>> }`. Keep the `MAX_TABLE_TAG=100` limit (reading a profile with TagCount>100 is an error in C).
* **`_cmstransform_struct`**: contains formatters (`cmsFormatter16 FromInput/ToOutput`, float variants), `_cmsTransform2Fn xform`, 1-pixel `_cmsCACHE {CacheIn[16],CacheOut[16]}`, `cmsPipeline* Lut`, `GamutCheck`, colorant lists, entry/exit colourspace & whitepoints, `cmsSEQ* Sequence`, flags, `AdaptationState`, `RenderingIntent`, `UserData/FreeUserData`, legacy `OldXform`, `Worker/MaxWorkers/WorkerFlags` -> `struct Transform` owning all of these; `UserData` removed (closure captured); **cache is mutable per call** - make it a local on the stack of the kernel (or thread-local per worker), *not* a field, to allow `&self` + parallelism. For bit-exactness note cache semantics: cache seeds with the output of input value 0 (see cmsxform spec).

### 3.6 Function-pointer typedefs -> Rust

`_cmsInterpFn16(const u16 In[], u16 Out[], const interp_params*)` -> `fn(&[u16], &mut [u16], &InterpParams)`. `cmsParametricCurveEvaluator` -> `fn(i32,&[f64;10],f64)->f64`. `cmsSAMPLER16/FLOAT (In, Out, void* Cargo) -> i32` -> `FnMut(&[u16], &mut [u16]) -> bool` (Cargo folded into closure; **return `0`=abort, non-zero=continue** - convert to `bool`). `cmsIntentFn`, `_cmsOPToptimizeFn`, `_cmsTransform*Factory`, `_cmsFreeUserDataFn/_cmsDupUserDataFn` as in 3.3 (free/dup vanish). `cmsLogErrorHandlerFunction` -> `Fn(ErrorCode,&str)`.

### 3.7 Threading primitives and global state

* Everything in `lcms2_internal.h` Pthread block is deleted. `CMS_MUTEX_INITIALIZER` / `_cmsMutex` used in cmsplugin.c (context list), cmsintrp/cmsgamma (none), cmsio0.c (profile read tag). In Rust core: no globals, no mutexes; where profile tag cache needs interior mutability under `&self`, use `core::cell::RefCell` for single-thread/wasm and `std::sync::Mutex` gated on a `std` feature (lcms-std).
* Global state removed: `_cms*Chunk` Context0 statics (13), global context list, `_cmsContextPoolHeadMutex`, `_cmsLogErrorChunk`. Replace with built-in default constants.

### 3.8 Pixel format (u32 bitfield)

The `cmsUInt32Number` format word with `T_*` accessors must be kept as a **`u32` newtype `PixelFormat(u32)`** so that values are binary compatible with the C library (differential tests pass formats directly), with `const fn` builders (`colorspace_sh(x)`) and ~178 `pub const TYPE_*` generated mechanically. Do not convert to a struct of fields in the public API; internal code can decode once (`T_COLORSPACE(s) = (s>>16)&31`, `T_CHANNELS=(c>>3)&15`, `T_BYTES = b&7`, `T_EXTRA=(e>>7)&7`). Layout: bit 23 PREMUL, 22 FLOAT, 21 OPTIMIZED, 20..16 colourspace(5), 14 SWAPFIRST, 13 FLAVOR, 12 PLANAR, 11 ENDIAN16, 10 DOSWAP, 9..7 EXTRA(3), 6..3 CHANNELS(4), 2..0 BYTES(3). **`BYTES_SH(0)` means 8-byte double** (comment in header: 8 overflows the 3-bit field) - keep this special case in `bytes_per_sample()` (`if b==0 {8}`). `TYPE_*_HALF_FLT` uses BYTES=2 with FLOAT bit (half), `TYPE_*_FLT` BYTES=4 with FLOAT bit, `TYPE_*_DBL` BYTES=0 with FLOAT bit. Plus `PT_*` pixel types 0..30 (PT_ANY=0, GRAY=3, ..., LabV2=30) and `TYPE_NAMED_COLOR_INDEX`.

### 3.9 Errors

C returns NULL/FALSE and logs via `cmsSignalError(ctx, code, fmt, ...)`. Rust: `pub enum ErrorCode { Undefined=0, File, Range, Internal, Null, Read, Seek, Write, UnknownExtension, ColorspaceCheck, AlreadyDefined, BadSignature, CorruptionDetected, NotSuitable }` (values 0..13 keep numeric `#[repr(u32)]`), `struct Error { code: ErrorCode, msg: String }` (msg `alloc::string::String`, formatted lazily), API returns `Result<T, Error>`. Parity caveat for differential tests: C sometimes *logs* and continues and returns a usable result (warnings), sometimes logs and returns FALSE; the Rust port must distinguish `Err` from "ok + warning via logger". Owned by each implementing unit.

---------------------------------------------------------------------------------------------------

## 4. Numeric fidelity notes (bit-exact behaviour to reproduce)

### 4.1 `_cmsQuickFloor` (default build: fast path)

```c
cmsINLINE int _cmsQuickFloor(cmsFloat64Number val)
{
    const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5, (52-16=36) uses limited precision to floor
    union { cmsFloat64Number val; int halves[2]; } temp;
    temp.val = val + _lcms_double2fixmagic;
#ifdef CMS_USE_BIG_ENDIAN
    return temp.halves[1] >> 16;
#else
    return temp.halves[0] >> 16;
#endif
}
```

Rust (little-endian only; wasm32 is LE):

```rust
#[inline(always)]
pub fn quick_floor(val: f64) -> i32 {
    const MAGIC: f64 = 68719476736.0 * 1.5;
    ((val + MAGIC).to_bits() as u32 as i32) >> 16     // low 32 bits of the double, arithmetic shift
}
```
Key semantics to preserve (and test against `f64::floor`):
1. The add is rounded to nearest-even at a **2^-16** resolution (ulp of 1.5*2^36 is 2^-16), so the result is *not* `floor(val)` for fractions within 2^-17 of the next integer: e.g. `val = 0.99999999` -> `1`, whereas `floor` -> `0`. Also ties at exactly `k + 0.5*2^-16`... irrelevant, because the low 16 bits are discarded by `>>16`, but they *do* decide round-up through the carry. Reproduce by actually performing the f64 add (never by `floor`).
2. Valid range is approximately (-32768, 32768). Beyond, the 32-bit signed wrap makes garbage; Rust must wrap the same (use `as u32 as i32`, not `i32::try_from`). Callers (interp code) pre-clamp. Calls with NaN/inf: `to_bits()` of NaN is implementation-defined in payload but Rust's `val + MAGIC` of NaN yields a canonical/propagated NaN: low word may differ vs x86 C (x86 default NaN is 0xFFF8_0000_0000_0000 -> low word 0 -> result 0; wasm NaN is 0x7FF8_0000_0000_0000 -> low word 0 -> result 0). Both give 0. OK.
3. f64 arithmetic must be IEEE double with no x87 extended precision. wasm32 and x86-64 SSE2 are fine; **the C reference must be built with SSE2 math** (not `-mfpmath=387`).
4. `CMS_DONT_USE_FAST_FLOOR` makes it `(int)floor(val)`: **not** the default; confirm the reference C build does not define it.

### 4.2 `_cmsQuickFloorWord`, 4.3 `_cmsQuickSaturateWord`

```c
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
{ return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }

cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{
    d += 0.5;
    if (d <= 0) return 0;
    if (d >= 65535.0) return 0xffff;
    return _cmsQuickFloorWord(d);
}
```
Rust:
```rust
pub fn quick_floor_word(d: f64) -> u16 { ((quick_floor(d - 32767.0) as u16 as u32).wrapping_add(32767)) as u16 }
pub fn quick_saturate_word(mut d: f64) -> u16 { d += 0.5; if d <= 0.0 { return 0 } if d >= 65535.0 { return 0xffff } quick_floor_word(d) }
```
Notes: `(cmsUInt16Number)int` truncates mod 2^16 (so -32767..32767 -> 0x8001..0x7FFF), then `+32767U` is in `unsigned int` and the return statement truncates to 16 bits; net result is `floor(d)` for d in [0,65535]. For NaN input: `d<=0` and `d>=65535` are false -> `quick_floor_word(NaN)` -> `quick_floor(NaN-32767)` = 0 -> `32767`. Reproduce (do **not** insert `is_nan` handling). `quick_saturate_word` is thus "round half up with 2^-16 slack": `d + 0.5` then magic-floor (so 0.49999999 may round to 1).

### 4.4 `_cmsToFixedDomain` / `_cmsFromFixedDomain`

```c
cmsINLINE cmsS15Fixed16Number _cmsToFixedDomain(int a)                   { return a + ((a + 0x7fff) / 0xffff); }
cmsINLINE int                 _cmsFromFixedDomain(cmsS15Fixed16Number a) { return a - ((a + 0x7fff) >> 16); }
```
Rust: `a.wrapping_add((a.wrapping_add(0x7fff)) / 0xffff)` (Rust `/` on `i32` truncates toward zero like C99; division by constant never panics; `i32::MIN / -1` n/a) and `a.wrapping_sub(a.wrapping_add(0x7fff) >> 16)` (`>>` on `i32` is arithmetic). Use wrapping ops because C has `CMS_NO_SANITIZE` signed-overflow comment (clang UBSan suppression) - overflow occurs for |a| near 2^31 and must wrap, not panic in debug builds. For `a in 0..=65535` -> `0..=65536`.

### 4.5 8/16-bit conversions and 16.16 helpers

```c
#define FROM_8_TO_16(rgb) (cmsUInt16Number) ((((cmsUInt16Number) (rgb)) << 8)|(rgb))
#define FROM_16_TO_8(rgb) (cmsUInt8Number) ((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)
#define FIXED_TO_INT(x)         ((x)>>16)
#define FIXED_REST_TO_INT(x)    ((x)&0xFFFFU)
#define ROUND_FIXED_TO_INT(x)   (((x)+0x8000)>>16)
```
* `FROM_8_TO_16(v)`: `((v as u16) << 8) | (v as u16)`: **note the macro's second `(rgb)` is not cast to 16 bits first; with u8 inputs it is identical to `v*257`.** For `u16`-typed arguments passed by C callers (some callers pass int expressions >255 - `grep` in cmspack.c: always byte-typed) the `<<8` is applied after a u16 cast and `|` with the raw int; in Rust define `fn from_8_to_16(v:u8)->u16 { (v as u16)<<8 | v as u16 }` and audit call sites.
* `FROM_16_TO_8(v)`: u32 math `(v*65281 + 8388608) >> 24`, masked to 8 bits. With `v <= 65535` no overflow (max 4,286,578,943 < 2^32). If a caller passes a larger 32-bit value, C wraps in u32: use `wrapping_mul/wrapping_add` and `v as u32`. Equivalent to `round(v/257)` for all v in 0..=65535 (should be asserted exhaustively in a test).
* `ROUND_FIXED_TO_INT(x)`: `(x + 0x8000) >> 16`; the type of `x` is the caller's (typically `cmsS15Fixed16Number`/`int`, or `cmsUInt32Number`). With `int` it is an *arithmetic* shift; with `u32` a logical shift. Rust: provide `round_fixed_to_int_i32` and `_u32`; do not unify.
* Header-declared (implemented in cmsplugin.c) 8.8/15.16 conversions -- exact rules to document for the implementer:
  * `_cms8Fixed8toDouble(u16 fixed8)`: `lsb = fixed8 & 0xff; msb = (fixed8>>8)&0xff; return (f64)msb + ((f64)lsb / 256.0)`.
  * `_cmsDoubleTo8Fixed8(f64 val)`: `GammaFixed32 = _cmsDoubleTo15Fixed16(val); return (u16)((GammaFixed32 >> 8) & 0xFFFF)`.
  * `_cms15Fixed16toDouble(i32 fix32)`: `sign = fix32<0 ? -1 : 1; fix32 = abs; whole = (u16)((fix32>>16)&0xffff); fracPart = (u16)(fix32&0xffff); mid = fracPart/65536.0; floater = whole + mid; return sign*floater;` (note: `abs(i32::MIN)` is UB in C; use `wrapping_abs()`/`unsigned_abs` carefully to match typical x86 result which is `i32::MIN` -> negative -> `whole` bit-pattern).
  * `_cmsDoubleTo15Fixed16(f64 v)`: `return ((cmsS15Fixed16Number) floor((v)*65536.0 + 0.5));` -> `((v*65536.0 + 0.5).floor()) as i32`. **`as i32` in Rust saturates** while C float->int cast overflow is UB (x86 `cvttsd2si` gives `0x80000000`; wasm `i32.trunc_f64_s` traps unless saturating form is used!). Use `.floor()` then `as i32` (Rust's saturating cast; document NaN->0). Differential tests should not include out-of-range inputs, and must not rely on that.
* **Float-to-int casts**: C `(int)x`, `(cmsUInt16Number)x` truncate toward zero; Rust `as` truncates toward zero but *saturates*; where C code relies on `_cmsQuickFloorWord` it is already range-clamped. Flag every `(cmsUInt16Number)`-of-double cast in the implementing units.

### 4.6 Alignment

`_cmsALIGNLONG(x) = (x + 3) & ~3` (in `usize`/`u32`, used for ICC tag padding and size-of-tag calcs; see `_cmsWriteAlignment` in cmsplugin.c) must be preserved exactly. Use `u32`, with wrapping/checked add to avoid overflow in release.

### 4.7 Matrix tolerance & other constants

* `MATRIX_DET_TOLERANCE 0.0001` (used by `_cmsMAT3inverse`: `if (fabs(det) < MATRIX_DET_TOLERANCE) return FALSE`).
* `MAX_ENCODEABLE_XYZ = (1.0 + 32767.0/32768.0)`, `MIN_ENCODEABLE_ab2 = -128.0`, `MAX_ENCODEABLE_ab2 = (65535.0/256.0) - 128.0`, `MIN/MAX_ENCODEABLE_ab4 = -128.0 / 127.0`: define as `const f64` using the *same* expressions (constant folding in Rust is exact IEEE double, same as C compile-time folding).
* D50 constants `cmsD50X=0.9642, cmsD50Y=1.0, cmsD50Z=0.8249`; perceptual black `0.00336, 0.0034731, 0.00287`. `cmsD50_xyY()` is a distinct static computed by `cmsXYZ2xyY` at init? (`cmsD50_xyY` returns `{0.3457, 0.3585, 1.0}` in cmswtpnt.c - verify in that spec.)

### 4.8 Struct layout sensitive items

* `cmsProfileID` union: native-endian aliasing (see 3.1).
* `cmsICCHeader` is only 128 bytes when serialized, but is **not** read via struct memcpy in modern lcms - fields are read with BE helpers; no need for `repr(C)` + `transmute`. Check `_cmsReadHeader` (cmsio0.c) for the `reserved[28]` copy and the profileID field handling.
* `cmsFloat32Number` bit patterns in half<->float tables are in cmshalf.c (separate unit).

---------------------------------------------------------------------------------------------------

## 5. wasm32 / no_std concerns

| item | concern | resolution |
|---|---|---|
| `<stdio.h>` `FILE*`, `cmsfilelength`, `cmsOpenProfileFromFile/Stream`, `cmsSaveProfileToFile/Stream`, `cmsIT8LoadFromFile/SaveToFile`, `cmsCreateDeviceLinkFromCubeFile` | file I/O | lcms-std only, behind `std` feature; core provides `from_mem`/`to_vec`/`IoHandler` equivalents. WASM JS API passes `Uint8Array`. |
| `<time.h>` `struct tm`, `_cmsGetTime` (uses `gmtime_r`/`gmtime_s`/mutex-guarded `gmtime`) | no libc time on wasm32-unknown-unknown | own `DateTime`; `created` set from an injected clock (core: `Option<DateTime>` param defaulting to epoch/zero; lcms-std: `SystemTime`; lcms-wasm: `js_sys::Date::new_0()`). This is the only non-deterministic input to the library - differential tests must pin it. |
| `<ctype.h>`, `<string.h>`, `<math.h>` | libm in `no_std` | `core` f64 lacks `floor/pow/exp/log/sin/cos/sqrt/atan2/cbrt/fabs` on stable `no_std`; use the `libm` crate (or `core::f64` intrinsics for `abs`/`sqrt` under `std`). **Bit-exactness caveat**: C reference uses glibc/Apple libm; Rust `libm` (MUSL port) may differ in the last ulp for `pow`, `exp`, `log`, `sin`, `cos`, `atan2`, `cbrt`. `floor`, `fabs`, `sqrt` are exact. Parametric curves (`pow`), `cmsBuildGamma`, Lab<->XYZ (cbrt/pow), CIECAM02, DeltaE2000 are affected: differential tests need `ulp<=N` tolerance for those, or build the C reference against the same libm (MUSL) for a strict test. `fast_float` and lcms table builders then quantise to u16, which usually hides the diff. |
| `wchar_t` (`cmsMLUsetWide`, `cmsDICTentry.Name/Value`) | width differs (2 on Windows, 4 elsewhere incl. wasm32) | Use UTF-16 `Vec<u16>` internally, `&str` externally. Dict names are written to files as UTF-16BE; `wchar_t` is size-dependent in C (`_cmsWriteWCharArray`: truncates each wchar to u16; recent commit "Fix GCC -Wtype-limits warning in _cmsWriteWCharArray"). Rust: reject/replace code points > 0xFFFF per spec decision (C silently truncates!). Note this divergence. |
| `void*`/pointer alignment (`_cmsALIGNMEM`, sub-allocator, `CMS_PTR_ALIGNMENT`) | wasm32 pointers are 4 bytes | deleted (no custom allocator). |
| Pthreads / Windows CRITICAL_SECTION | no threads on wasm32-unknown-unknown by default | deleted; lcms-std may offer rayon scheduler only on native targets. wasm threads require `atomics`+SharedArrayBuffer; out of scope. `Context` must be `Send+Sync` only when `std` + `threads` features on; keep `Arc<dyn ... + Send + Sync>` under a type alias that relaxes bounds in single-thread builds. |
| `snprintf/vsnprintf/_cmsIOPrintf` (2048-byte limit) | formatted text I/O used by PostScript, IT8 writer, `cmsSignalError` | `core::fmt::Write`. `%g`/`%.*f`/`%d` C format semantics (esp. IT8 `DoubleFormatter "%.10g"`) are **not** in core: IT8 writer must hand-roll `%g` formatting to match. Called out for the cmscgats unit. |
| Big-endian (`CMS_USE_BIG_ENDIAN`) | n/a | wasm and x86/ARM64 are LE; drop big-endian paths, but all ICC IO must use explicit `to_be_bytes/from_be_bytes`. `_cmsQuickFloor` assumes LE `halves[0]`. |
| `CMS_NO_HALF_SUPPORT`, `HasTHREADS`, MSVC shims, `CMSAPI/CMSEXPORT` visibility | build toggles | drop; half-float support is unconditional (cmshalf.c computes it arithmetically or via tables). |
| `memcpy/memset/malloc caps` | OOM on wasm | `Vec::try_reserve` at allocations driven by untrusted sizes (tag size, nEntries, clut grid points). C refuses `size > 512 MB`-class in `_cmsMalloc` (`MAX_MEMORY_FOR_ALLOC`); keep an equal explicit cap in core so malformed ICC inputs return `Err` rather than abort. |
| `CMSREGISTER`, hot-loop signatures | | irrelevant in Rust. |
| `cmsFLAGS_*` + `cmsFLAGS_GRIDPOINTS(n)` | `((n)&0xFF)<<16` | `const fn`. Decoding `_cmsReasonableGridpointsByColorspace`: `(dwFlags >> 16) & 0xFF`. |
| SIMD | headers have none. `fast_float` plugin (separate units) will use `core::arch::wasm32` behind `simd128` feature. | n/a here |

---------------------------------------------------------------------------------------------------

## 6. Proposed port units

Rust module: `lcms_core::{sig, types, format, flags, fixed, errors, context, plugin, io}`. Each unit ~150-400 C-lines equivalent; the signature tables are large but mechanical (macro-generated).

| unit | contents (C names) | complexity | est C LOC | depends on |
|---|---|---|---|---|
| **U1 `api-sigs-consts`** | all enums in lcms2.h: `cmsTagTypeSignature` (~38), `cmsTagSignature` (~100, with aliases), `cmsTechnologySignature`, `cmsColorSpaceSignature`, `cmsProfileClassSignature`, `cmsPlatformSignature`, `cmsStageSignature`, `cmsCurveSegSignature`, `cmsSigStatus*`, `cmsSigDN*`, reference-gamut / image-state constants, `cmsMagicNumber`, `lcmsSignature`, `cmsMAXCHANNELS`, `cmsMAX_PATH`, `cmsD50*`, `cmsPERCEPTUAL_BLACK_*`, `cmsILLUMINANT_TYPE_*`, `AVG_SURROUND..`, `D_CALCULATE`, `INTENT_*`, `cmsFLAGS_*`, `cmsERROR_*`, `cmsSPOT_*`, `cmsPRINTER_*`, `cmsEmbedded*/cmsUse*`, `LCMS_USED_AS_*`, `cmsInfoType`, `cmsPSResourceType`, `cmsStageLoc`, `LCMS_VERSION`, `SAMPLER_INSPECT`, `CMS_LERP_FLAGS_*`, `CMS_PACK_FLAGS_*`, `MAX_*` constants, `cmsPlugin*Sig` (drop) | simple | 450 | none |
| **U2 `api-pixel-format`** | `*_SH`, `T_*` macros, `PT_*`, all 178 `TYPE_*` constants (incl. FLT/DBL/HALF/PREMUL/OKLAB), `cmsChannelsOf` helper types, `FROM_8_TO_16`, `FROM_16_TO_8` | simple | 300 (mostly macro list) | U1 |
| **U3 `api-structs`** | colour structs (`cmsCIEXYZ`, `xyY`, `Lab`, `LCh`, `JCh`, triples), `cmsICCHeader`, `cmsTagEntry`, `cmsDateTimeNumber`, `cmsEncodedXYZNumber`, `cmsProfileID`, `cmsICCData`, `cmsICCMeasurementConditions`, `cmsICCViewingConditions`, `cmsVideoSignalType`, `cmsMHC2Type`, `cmsViewingConditions`, `cmsScreening*`, `cmsUcrBg`, `cmsPSEQDESC`, `cmsSEQ`, `cmsDICTentry`, `cmsCurveSegment`, `cmsVEC3`, `cmsMAT3`, `cmsStride`, `DateTime`, error enum + `Error` + `Result` | simple | 300 | U1 |
| **U4 `api-fixed-numeric`** | `_cmsQuickFloor`, `_cmsQuickFloorWord`, `_cmsQuickSaturateWord`, `_cmsToFixedDomain`, `_cmsFromFixedDomain`, `FIXED_TO_INT`/`FIXED_REST_TO_INT`/`ROUND_FIXED_TO_INT`, `_cmsALIGNLONG`, `MAX_ENCODEABLE_*`, `MATRIX_DET_TOLERANCE`, `M_PI`, `M_LOG10E`, (declared here, implemented in cmsplugin.c: `_cms8Fixed8toDouble`, `_cmsDoubleTo8Fixed8`, `_cms15Fixed16toDouble`, `_cmsDoubleTo15Fixed16`, `_cmsAdjustEndianess16/32/64`) | **complex** (bit-exact) | 120 | U1 |
| **U5 `api-context-plugin-traits`** | `Context` (chunks collapsed), `Plugin` enum, traits: `InterpolatorFactory`, `ParametricCurves`, `FormatterFactory`, `TagTypeHandler`, `TagDescriptor`, `IntentLinker`, `StageImpl`, `Optimizer`, `TransformFactory`, `Scheduler`, `HeaderHandler`, `IoHandler`; `MemIo` reader/writer; `InterpFn`/`Formatter` enums; `ErrorLogger`; removal of mem/mutex plugin chunks; Context0 default semantic; `cmsCreateContext/Delete/Dup/GetContextUserData`, `cmsPlugin*`, `cmsUnregisterPlugins*`, `cmsSet/GetAlarmCodes`, `cmsSetAdaptationState`, `_cmsContextGetClientChunk`, `_cmsAlloc*Chunk` x13 (as `Clone`) | **complex** (design, trait object bounds, `no_std` + `alloc`, dup semantics) | 400 | U1-U4 |
| **U6 `api-internal-structs`** | the *skeletons only* of `ToneCurve`, `Stage`/`StageData`, `Pipeline`, `Mlu`, `NamedColorList`, `Profile`, `Transform`, `InterpParams`, `_cmsStageToneCurvesData`/`_cmsStageMatrixData`/`_cmsStageCLutData`, `_cmsCACHE`, `MAX_TABLE_TAG` (fields only; behaviour is in cmsgamma/cmslut/cmsnamed/cmsio0/cmsxform units). Decide here the ownership convention for interp table (see 3.5) and the `TagData` enum | **complex** (cross-cutting ownership decisions, self-reference avoidance) | 350 | U1-U5 |
| **U7 `api-io-helpers-decl`** (optional, only declarations/trait impls if cmsplugin unit does not do them) | `IoHandler` trait, `MemReader`, `MemWriter`, `NullWriter`, wrappers `read_u16/u32/f32/u64/s15f16/xyz/u16_array`, `write_*` (declared in lcms2_plugin.h) | simple | 200 | U3, U4 |

Delete (no port): `_cmsMalloc*`, `_cmsSubAlloc*`, `_cmsMemPluginChunkType`, `cmsPluginMemHandler`, `_cmsInstallAllocFunctions`, `_cmsRegisterMemHandlerPlugin`, `_cmsRegisterMutexPlugin`, `cmsPluginMutex`, `_cmsCreateMutex...`, all `_cmsLockPrimitive` family and `_cmsMutex`, `CMSAPI/CMSEXPORT/CMSREGISTER`, MSVC/Borland shims, `CMS_USE_BIG_ENDIAN` logic, `CMS_DONT_USE_INT64`, `cmsPluginBase` and `cmsPlugin*Sig`, `_cmsRegister*Plugin` x14 (reimplemented as `Context::register`).

Suggested coder assignment: U1, U2, U3, U7 -> Haiku (mechanical). U4, U5, U6 -> Sonnet (U4 numerics, U5/U6 design that every other unit depends on; do U5/U6 **before** the other analysis units' coders start, since all other ports consume these types).

---------------------------------------------------------------------------------------------------

## 7. Suggested differential tests

Build the C reference as a static lib with `-DCMS_NO_PTHREADS -O2 -ffp-contract=off -msse2 -mfpmath=sse` (no FMA contraction, no x87), little-endian, default fast floor. Expose the header inlines via a tiny C shim (`diff_shim.c`: wrap each `cmsINLINE` function and macro as a non-inline export, since they are `static inline` and not linkable) and drive both with the same inputs from Rust test harness (`cc` crate + `libc` FFI, native only).

1. **`quick_floor` exhaustive-ish**: all f64 in (-32768, 32768) sampled as: every integer k and `k +/- {0, 2^-18, 2^-17-eps, 2^-17, 2^-17+eps, 2^-16, 1e-9, 0.5, 1-1e-9}`; 2^24 random doubles uniformly in range; boundary +/-32768, +/-32767.99998, +/-1e6 (wrap behaviour), `-0.0`, `NaN`, `+-inf`, subnormals. Assert `rust == c` bitwise. Also assert the documented deviation `quick_floor(x) != floor(x)` exists for some x (guards against someone "fixing" it).
2. **`quick_floor_word` / `quick_saturate_word`**: all 65536 integers x fractions {0, 1e-6, 0.4999999, 0.5, 0.5000001, 0.9999999, 0.99999999999}; plus -1, 65535, 65535.4999, 65535.5, 1e9, -1e9, NaN, +/-inf.
3. **`to_fixed_domain` / `from_fixed_domain`**: all `a` in 0..=65535 (and -100000..=100000), plus `i32::MIN`, `i32::MAX`, `i32::MAX-0x7fff..=i32::MAX` (wraparound) and round-trip property `from(to(a)) == a` for 0..=65535 (guards C semantics).
4. **`from_16_to_8` / `from_8_to_16`**: exhaustive u16 (65536) and u8 (256); additionally assert `from_16_to_8(x) == (x as f64/257.0).round()` for all x, and `from_16_to_8(from_8_to_16(b)) == b`.
5. **`FIXED_TO_INT`/`FIXED_REST_TO_INT`/`ROUND_FIXED_TO_INT`**: random i32 and u32 (10^7), both types, edges `0x7FFF`, `0x8000`, `0xFFFF`, `0x7FFF_FFFF`, `i32::MIN`.
6. **`_cmsALIGNLONG`**: `0..=1000`, `u32::MAX-3..=u32::MAX`.
7. **ICC fixed-point helpers** (declared in plugin.h; compare with C exported functions directly, no shim): `_cmsDoubleTo15Fixed16` on random doubles in +/-32768, exact `k/65536 +/- 0.5/65536` ties (`floor(v*65536+0.5)` tie direction), `_cms15Fixed16toDouble` over all `i32` sampled 2^26 (incl. negatives, `i32::MIN`), `_cms8Fixed8toDouble` all 65536 `u16`, `_cmsDoubleTo8Fixed8` on 2^20 random doubles in [0,256) and edge values; bit-exact f64 compare via `to_bits()`.
8. **Pixel-format constants**: generate the full `TYPE_*` table from a C program that prints every macro value (`#define`-scrape of lcms2.h) and compare with the Rust constants one-by-one; test `T_*` accessors on all 178 values and on random u32; test `BYTES_SH(0)==8 byte` handling.
9. **Signature constants**: scrape all `cmsSig*` `= 0x........` values (regex over lcms2.h, includes aliases) and compare name/value against Rust consts (a generated test, fails if a name is missing or the value differs). Also test the alias pairs (`cmsSigBlueColorantTag == cmsSigBlueMatrixColumnTag`, etc.).
10. **Constants**: `MAX_ENCODEABLE_*`, `MATRIX_DET_TOLERANCE`, `M_PI`, `M_LOG10E`, D50 values compared bitwise to C-evaluated values via shim.
11. **Context / plugin semantic smoke tests** (behavioural parity, driven through public APIs of other units, but specified here): (a) register a custom parametric-curve plugin, build the curve, eval `cmsEvalToneCurveFloat` at 1024 points and compare with C using an equivalent C plugin; (b) register a plugin *and* a built-in type with the same signature - newest wins (list prepend order); (c) `Context::clone` (== `cmsDupContext`) then mutate the clone's alarm codes/adaptation state/plugin list - the original must be unchanged and vice versa; (d) `unregister_all` restores defaults; (e) formatter plugin returning "not handled" falls through to built-in; (f) intent plugin number collides with built-in intents 0..3, 10..15 -> custom takes precedence; (g) default values: alarm codes `{0x7F00,0x7F00,0x7F00,0..}`, adaptation state `1.0` (verify against C runtime via `cmsGetAlarmCodesTHR`, `cmsSetAdaptationState(-1)` returns the current value).
12. **Vec3/Mat3** (`_cmsVEC3*`, `_cmsMAT3*`, exported from C so directly callable): 10^6 random (including near-singular matrices around `MATRIX_DET_TOLERANCE`, identity-ish within 1/65535, `solve` with singular/near-singular) compare `to_bits()` for every output double and the returned bool. Requires identical operation ordering (`det = a00*(a11*a22 - a12*a21) - ...`; copy expression structure from cmsmtrx.c).
13. **IoHandler helpers** (declared in plugin.h): random byte buffers, round-trip `_cmsRead*/_cmsWrite*` for all widths on both mem handlers; truncated buffers return FALSE at the same byte offsets (compare `Tell`/`UsedSpace` after failure); `_cmsReadAlignment/_cmsWriteAlignment` at all offsets 0..8; `_cmsReadTypeBase` + reserved bytes; `_cmsIOPrintf` is excluded (format semantics are in the PS/IT8 units).
14. **Struct size sanity** (compile-time asserts, not differential): `size_of::<IccHeader-serialised>() == 128`, `TagEntry == 12` bytes on-wire, `MAX_TABLE_TAG == 100`, `MAX_INPUT_DIMENSIONS == 15`, `cmsMAXCHANNELS == 16`, `MAX_STAGE_CHANNELS == 128`.

---------------------------------------------------------------------------------------------------

## Appendix A. Observations and risks worth flagging to other spec owners

* The `cmsFLAGS_*` space overlaps by intent: e.g. `cmsFLAGS_NODEFAULTRESOURCEDEF (0x01000000)` is the same bit value as `SAMPLER_INSPECT`, and `cmsFLAGS_CAN_CHANGE_FORMATTER 0x02000000` is internal; `cmsFLAGS_COPY_ALPHA` is `0x04000000`; `cmsFLAGS_GRIDPOINTS(n)` occupies bits 16-23 (`0x00FF0000`). Because bits 16-23 are shared with `cmsFLAGS_NOCACHE=0x40` etc. only in different bits there is no collision, but 0x01000000/0x02000000/0x04000000 are *the* high flags: keep them `pub const u32`, not a `bitflags` with exclusive semantics.
* `_cmsTransform2Fn` / `cmsStride` / `cmsDoTransformLineStride` and the parallelization plugin are Pro-era additions: `MaxWorkers` can be `CMS_GUESS_MAX_WORKERS (-1)`. The scheduler function in `cmsPluginParalellization` is typed `_cmsTransform2Fn` (a *transform* function that internally calls the worker - `_cmsGetTransformWorker`): a trait `Scheduler` whose `run` receives the per-worker kernel is a cleaner mapping. Needs coordination with cmsxform spec.
* `cmsCreateDeviceLinkFromCubeFile` (`.cube` 3D LUT), `cmsCreate_OkLabProfile`, `TYPE_OKLAB_DBL` (MCH3 + FLOAT + BYTES 0) and `cmsSigcicpType/Tag`, `cmsSigMHC2Type/Tag`, `cmsMHC2Type` are LittleCMS 2.17+/Pro additions; they must be part of the Rust surface but are lowest priority in the differential plan.
* Typos in the public API to preserve as aliases or normalise deliberately: `cmsGDBAddPoint/Compute/CheckPoint` (GDB vs GBD), `cmsPluginParalellization` / `cmsPluginParalellizationSig` (`Paralellization`), `cmsPipelineCheckAndRetreiveStages` (`Retreive`). Rust API should use correct spellings; the lcms-wasm layer can expose both if JS compatibility with an existing binding matters.
* `cmsMLUsetWide`/`cmsMLUgetWide` and Dict APIs depend on `wchar_t`; any differential harness running on Linux (wchar 4B) vs Windows (2B) will see different behaviour only for non-BMP code points.
* `cmsOpenProfileFromIOhandler2THR(ctx, io, write)` (Pro addition) lets callers build write-mode profiles on a user IO handler - the Rust `Profile::open_io(io, mode)` should cover it.

## Appendix B. Open questions

1. Is a user-supplied error/diagnostic logger retained as an optional `Context` field, or are errors only `Result`? (Decision says error-handler plugin removed; the spec keeps an optional logger because C emits non-fatal warnings - e.g. "Unknown extension" - that have no `Err` equivalent.)
2. Whether interp tables are borrowed (`&[u16]` passed to eval) or `Arc<[u16]>` inside `InterpParams` (3.5). Impacts cmsintrp, cmslut, cmsgamma, cmsopt, fast_float.
3. Strictness level of numeric match for libm-dependent functions (sec 5): require a libm that is bit-identical to the reference C (e.g. build the reference against MUSL or vendor a fixed libm into the harness) or accept tolerance.
4. Should `PixelFormat` stay a `u32` newtype for public API (recommended) or be modelled as a builder struct with `From<PixelFormat> for u32` (nicer but must round-trip exactly)?
5. Is `lcms2_internal.h`'s `CMS_PTR_ALIGNMENT`-related `Context` DefaultMemoryManager ever observable? (No: only through the removed memory plugin.)
