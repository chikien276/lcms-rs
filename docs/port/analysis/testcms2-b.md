# testcms2-b: testbed/testcms2.c lines 3401-6856 (test analysis)

Effective range after extending to function boundaries: `Check4StageLUT` (3401) through the end of `CheckKPlaneBlackPreserving` (6855). Functions starting before 3400 (Check1..3StageLUT, CheckStagesLUT, CheckFullLUT) are covered by testcms2-a but are referenced here because every `CheckNStageLUT` shares them. Everything in scope is `static` except a few functions that lack `static` (marked "file-scope" below; no header declares them, so effectively private).

Note: AGENTS.md does not exist in this repo (nothing to apply).

## 1. Overview and role in the pipeline

This section of the LittleCMS regression testbed (`testbed/testcms2.c`) exercises, from the public API only:

1. Pipeline/stage construction and evaluation (identity matrix/CLUT/curves chains, Lab<->XYZ stages, named-color stage).
2. MLU (multi-localized unicode) and named color lists, including ICC round trip.
3. Pixel formatters (`_cmsGetFormatter`) for every TYPE_* in 16-bit and float paths, plus half-float conversion.
4. `cmsChangeBuffersFormat`.
5. The per-tag write/read round-trip testbed (`CheckProfileCreation`, which calls ~35 `CheckXxx(Pass,...)` helpers) - effectively the ICC tag-type serializer test.
6. Profile header version, bad-profile / bad-transform error paths.
7. Transform accuracy: curves-only, Lab->Lab, matrix-shaper, sRGB float known values, primaries, CMYK->CMYK (needs external `test1.icc`/`test2.icc`), black-preserving intents.

Role for the Rust rewrite: this is the main acceptance suite for lcms-core. Most of it must be ported as Rust `#[test]`s (tests, not library code). Several tests are usable as differential (Rust vs C) oracles (section 7). The file-based tests map to lcms-std; the in-memory equivalents belong in lcms-core.

Global/test-harness state referenced by this range (defined elsewhere in the file): `Fail()`, `SubTest()`, `DbgThread()` (returns a cmsContext created from a debug plugin allocator, goes away with the allocator plugin), `TrappedError`, `SimultaneousErrors`, `ReasonToFailBuffer`, `FatalErrorQuit`, `MaxErr`, `FormatterFailed` (static here), `MaxDE` (static here). Also `IsGoodVal/IsGoodFixed15_16/IsGoodFixed8_8/IsGoodWord/IsGoodWordPrec` (lines 840-890), `Check16LUT`, `CheckFloatLUT`, `AddIdentityMatrix`, `AddIdentityCLUTfloat`, `AddIdentityCLUT16`, `Add3GammaCurves`, `Create_AboveRGB` (all earlier in the file).

## 2. Function inventory

Complexity here describes the porting difficulty of the *test*, with "complex" meaning numerically delicate thresholds or heavy library dependence.

| name | static/exported | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| Check4StageLUT, Check4Stage16LUT | static | 3401-3425 | matrix, CLUT(float/16), 3 gamma(1.0), matrix; `CheckFullLUT(lut,4)` | simple | Builder helpers decide stage mix; 16-bit CLUT variant exercises 16-bit interp |
| Check5StageLUT, Check5Stage16LUT | static | 3427-3454 | + extra 3 gamma curves | simple | same |
| Check6StageLUT, Check6Stage16LUT | static | 3456-3485 | M, curves, CLUT, curves, M, curves | simple | same |
| CheckLab2LabLUT | static | 3487-3502 | Lab2XYZ then XYZ2Lab stages, float eval identity | simple | Needs float-only pipeline eval; `CheckFloatLUT` tolerance is in testcms2-a |
| CheckXYZ2XYZLUT | static | 3504-3520 | XYZ2Lab then Lab2XYZ | simple | |
| CheckLab2LabMatLUT | static | 3522-3537 | Lab2XYZ, identity matrix, XYZ2Lab | simple | |
| CheckNamedColorLUT | static | 3539-3593 | 256-entry named colour list -> NamedColor stage; eval16 of index -> PCS | simple | In C `_cmsStageAllocNamedColor(nc, FALSE)` dups list (list freed right after insert) -> Rust stage must own a clone. Only Inw[0] is initialised (reads uninit Inw[1..2] but stage ignores them) |
| CheckMLU | static | 3595-3718 | MLU set/get ASCII/Wide, 4096 locales, dup, ICC write/read (`mlucheck.icc`, v4.3) | complex | Language/country 2-char codes built from `i%255`, `i/255` bytes (non-ASCII, includes 0 byte!). Lang[0]=0 for i=0,255.. so "" lookup edge cases. File I/O -> use in-memory profile save/open in core |
| CheckMLU_UTF8 | static | 3720-3742 | wide string U+03B2 U+014B -> UTF-8 `ce b2 c5 8b` | simple | Rust: store as Vec<u16>/String; UTF-8 out trivial. wchar_t is 4 bytes on C (Linux/mac), 2 on Windows - wasm: use u32/char at API boundary |
| CheckNamedColorList | static | 3744-3835 | 4096 colours, info lookup, write NamedColor2 tag to file, read, count, index by name | simple | file I/O -> in-memory; `cmsNamedColorIndex(nc2,"#123")` must be 123 |
| CreateNamedColorProfile | static | 3837-3907 | doc example: builds named-color CMYK profile, `cmsFloat2LabEncodedV2` | simple | Exercises V2 Lab encoding (see section 4) |
| CheckSingleFormatter16 | static | 3909-3981 | looks up in/out formatter for Type, round-trips 5 value sets of (i+j) | complex | Depends on `_cmsGetFormatter`, `_cmsTRANSFORM` stub (only Input/OutputFormat used). Stride arg 2 (planar), 1 in debug replay |
| CheckFormatters16 | static | 3983-4160 | ~150 TYPE_* round-trips (the `C(a)` macro), including float/dbl/half types in the 16-bit path | simple | Port as a table of format constants (u32 bitfields). Note it asks for CMS_PACK_FLAGS_16BITS formatters even for FLT/DBL/HALF types - library returns 16-bit wrapper |
| CheckSingleFormatterFloat | static | 4164-4227 | float-formatter round trip, tol 1e-9 | complex | Values up to 8+; HALF must be exactly representable (small ints are) |
| CheckFormattersFloat | static | 4229-4277 | float/dbl/half type list | simple | |
| CheckFormattersHalf | static (`#ifndef CMS_NO_HALF_SUPPORT`) | 4280-4300 | for all i<0xffff: `f=_cmsHalf2Float(i)`; if `f != f` (macro `my_isfinite` is actually isnan - inverted name; so condition is NOT NaN) then `_cmsFloat2Half(f)==i` | complex | Bit-exact half<->float incl. denormals, +-0, +-inf. Note the loop `i < 0xffff` skips 0xffff; tests only non-NaN. Perfect differential candidate |
| CheckOneRGB | static | 4306-4322 | 16-bit transform on a pixel, exact compare | simple | |
| CheckOneRGB_double | static | 4324-4340 | double RGB transform, tol 0.01 | simple | |
| CheckChangeBufferFormat | static | 4342-4375 | sRGB->sRGB 16-bit, `cmsChangeBuffersFormat` to BGR_16 then RGB_DBL | simple | Rust: `Transform::change_buffer_formats`; must validate that optimization still ok |
| CheckXYZ | static | 4377-4401 | tag XYZType round trip (1.0,1.1,1.2) tol 1/65535 | simple | s15Fixed16 |
| CheckGamma | static | 4403-4426 | curve gamma 1.0 round trip, `cmsIsToneCurveLinear` | simple | Gamma 1.0 written as parametric type 1? (checks linear only) |
| CheckTextSingle / CheckText | static | 4428-4497 | textType/textDescription/mluc round trip, five locales | simple | Tag type chosen by tag sig + profile version (v4.3) -> mluc |
| CheckData | static | 4499-4522 | cmsICCData {len=1,flag=0,'?'} | simple | Flexible array member `data[1]` -> Vec<u8> |
| CheckSignature | static | 4524-4544 | signature tag | simple | |
| CheckDateTime | static | 4546-4579 | `struct tm` round trip (hour/min/sec/mday/mon/year). Fields wday/yday uninitialised in C | simple | Rust: own `DateTime` struct, not libc tm (no_std). Mapping tm_mon 0-based <-> ICC 1-based |
| CheckNamedColor | static | 4581-4647 | colorant table (15, no colorant check) and NamedColor2 (4096) tag | simple | Colorant-table tags lose colorants (only PCS+name) |
| CheckLUT | static | 4649-4682 | identity curves+CLUT+curves, write as AToB/BToA/Preview/Gamut (lut16/lut8/mAB selection), read, `Check16LUT` | complex | Selection of lut16 vs lutAtoB by version 4.3; CLUT identity must survive 16-bit quantisation exactly |
| CheckCHAD | static | 4684-4710 | 3x3 double matrix s15Fixed16 | simple | |
| CheckChromaticity | static | 4712-4739 | xyY triple | simple | |
| CheckColorantOrder | static | 4741-4766 | `cmsMAXCHANNELS` (16) bytes | simple | Rust: [u8;16] |
| CheckMeasurement | static | 4768-4804 | cmsICCMeasurementConditions | simple | |
| CheckUcrBg | static | 4806-4839 | UCR (gamma 2.4) and BG (gamma -2.2) curves + MLU desc | simple | Negative gamma -> parametric type; only Desc string verified |
| CheckCRDinfo | static | 4841-4893 | MLU with codes "PS" + "nm","#0".."#3" | simple | Writes crdInfo (PS name + 4 intents); non-language country codes |
| CreateSegmentedCurve | static | 4895-4925 | 3-segment curve: type 6 params(1,0,0,0) (x0=-1e22f), sampled {0,1}, type 6 | complex | Segment x0 `-1E22F` is float literal widened to double (`-1.0000000331813535e22`) |
| CheckMPE | static | 4927-4961 | pipeline LabV2ToV4, identity CLUT float, segmented curves, LabV4ToV2 -> write DToB/BToD (MPE), read, `CheckFloatLUT` | complex | Uses stage types that exist only in MPE serialisation (float CLUT, segmented curves) |
| CheckScreening | static | 4963-4998 | screening tag (freq, angle, spot shape) | simple | |
| CheckOneStr / SetOneStr | static | 5000-5026 | helpers for MLU "Hello, world N"/"Hola, mundo N" | simple | |
| CheckProfileSequenceTag | static | 5028-5114 | 3-entry sequence description (mfg, model MLUs, 64-bit attributes) | simple | `#ifdef CMS_DONT_USE_INT64` branch: drop (use u64) |
| CheckProfileSequenceIDTag | static | 5116-5164 | profile IDs + description MLUs | simple | |
| CheckICCViewingConditions | static | 5166-5206 | viewing conditions, tol 0.001 | simple | |
| CheckVCGT | static | 5208-5241 | three gamma curves 1.1,2.2,3.4 written as vcgt, `cmsEstimateGamma(curve,0.01)` within 0.001 | complex | VCGT stores 16-bit table/formula; estimate-gamma is numeric (see section 4). Note default branch falls through to return 0 |
| CheckDictionary16 | file-scope, non-static, **unused** (commented out in caller) | 5243-5284 | dict tag | simple | Skip port or keep as note; shows dict entry list is returned in reverse insertion order (Name2, Name, Name1, Name0) |
| CheckDictionary24 | file-scope | 5286-5352 | dict with DisplayName MLU | simple | Reverse order; NULL Value vs empty Value distinction (Option<Vec<u16>>) |
| CheckRAWtags | static | 5354-5377 | `cmsWriteRawTag`/`cmsReadRawTag` for unknown sig 0x31323334 | simple | |
| Check_cicp | static | 5379-5411 | cicp tag (4 bytes) | simple | |
| SetMHC2Matrix, CloseEnough, IsOriginalMHC2Matrix, Check_MHC2 | static x3, one file-scope | 5413-5477 | Microsoft MHC2 tag: 3x4 matrix, 3 curves, min/peak luminance | simple | `CloseEnough` tol 1/65535; only matrix and CurveEntries verified. Note: written struct has uninitialised fields in C |
| CheckProfileCreation | static | 5479-5657 | master driver: loops Pass 1,2 over ~60 tags, saving to `alltags.icc` after pass 1 and reopening | complex | Orchestrates everything; profile v4.3. File save/reopen -> in-memory Vec<u8>. Tag ordering/offset layout also matters for bit-compat of saved file |
| CheckVersionHeaderWriting | static | 5659-5696 | version 2.3, 4.08, 4.09, 4.3 round trip within 0.005 | complex | BCD encoding of version, see section 4 |
| CheckMultilocalizedProfile | static | 5698-5720 | reads external `crayons.icc` | simple | Needs test asset |
| ErrorReportingFunction | static | 5722-5729 | log handler: counts errors and stores last text | simple | Rust: error returned as Result<_,Error>; test counts `Err`s |
| CheckBadProfiles | static | 5734-5798 | 9 failing opens (missing file, bad name, "", "..", bad mode "@", bad.icc, toosmall.icc, NULL mem, "123" mem); asserts exactly 9 errors logged | simple | In Rust errors are values: assert each is `Err`. Count of 9 errors is a C logging artifact; not reproducible 1:1 |
| CheckErrReportingOnBadProfiles | static | 5800-5813 | wraps above with handler | simple | |
| CheckBadTransforms | static | 5815-5873 | 6 failing cmsCreateTransform calls: NULL profiles, intent 12345, CMYK_8 input on RGB profile, RGB->CMYK on RGB profile, Lab_8 from sRGB with NULL output, test1.icc BGR from CMYK profile | simple | Validate channel/colour-space/intent checking -> Err |
| CheckErrReportingOnBadTransforms | static | 5875-5893 | wrapper | simple | |
| Check8linearXFORM | static | 5895-5924 | memset(j) input, all channels; max diff <= 2 (note j<0xFF, so 255 excluded) | simple | |
| Compare8bitXFORM | static | 5926-5959 | two transforms, diff <= 2 | simple | |
| Check16linearXFORM | static | 5961-5991 | j<0xFFFF, diff <= 0x200 (note comment says "2 contone"; threshold checked inside loop) | simple | Very loose tolerance: weak oracle |
| Compare16bitXFORM | static | 5993-6027 | two transforms, diff <= 0x200 | simple | |
| CheckFloatlinearXFORM | static | 6029-6052 | float identity, tol 1/65535 (IsGoodFixed15_16) | simple | |
| CompareFloatXFORM | static | 6054-6080 | float equality within 1/65535 | simple | |
| CheckCurvesOnlyTransforms | static | 6082-6158 | gamma 2.2 vs 1/2.2 DevLink (gray) optimisation (curve-only: float, 8, 16-bit), plus non-optimisable compare vs gamma 4.84 | complex | Tests `OptimizeByJoiningCurves` + `OptimizeByResampling` gray paths and 8-bit tolerance |
| CheckOneLab | static | 6160-6181 | Lab_DBL -> Lab_DBL; running-max dE (cmsDeltaE = CIE76) must stay <= 0.003 | complex | Note `MaxDE` is a global running max, never reset except in CheckSeveralLab |
| CheckSeveralLab | static | 6183-6205 | 50x50x50-ish grid: L step 1311, a step 1232, b step 1111 over 0..65535 | simple | Exact loop bounds matter for differential reproduction |
| OneTrivialLab | static | 6207-6221 | wrapper creating Lab xform (RELATIVE_COLORIMETRIC) | simple | |
| CheckFloatLabTransforms | static | 6223-6231 | Lab4/Lab4, Lab2/Lab2, Lab4/Lab2, Lab2/Lab4 | simple | |
| CheckEncodedLabTransforms | static | 6233-6322 | Lab_16 / LabV2_16 encoded values to/from Lab_DBL with exact asserts | complex | Bit-exact encodings (see section 4) |
| CheckStoredIdentities | static | 6324-6395 | `cmsTransform2DeviceLink` of Lab4->Lab4 saved as v3.4 ("abstractv2") and v4.3; reopen, V2/V4 cross-transforms via CheckSeveralLab | complex | `cmsTransform2DeviceLink(xform, 3.4, 0)` - version 3.4 is stored in v2-style; mAB vs lut16 selection; file I/O -> memory |
| CheckMatrixShaperXFORMFloat / 16 / 8 | static | 6397-6480 | AdobeRGB-ish (`Create_AboveRGB`) and sRGB to itself, identity within tolerance | complex | Float uses optimised matrix-shaper (fast path); 16/8 use 1.14 fixed-point path (see section 4) |
| CheckOneRGB_f | static | 6482-6497 | float RGB (R/255) -> XYZ_DBL; compare with err | simple | |
| Chack_sRGB_Float (sic) | static | 6499-6566 | sRGB->XYZ and ->Lab known values (table) | complex | Golden values; table below |
| GetProfileRGBPrimaries | static | 6568-6584 (6568 starts between helper) | transform {1,0,0},{0,1,0},{0,0,1} through sRGB->XYZ w/ NOCACHE|NOOPTIMIZE | simple | Exercises unoptimised pipeline (matrix-shaper + curves) |
| CheckRGBPrimaries | static (returns int) | 6568-6609 | sRGB primaries in absolute colorimetric should equal Rec.709 xy, tol 1/65535; `cmsSetAdaptationState(0)` | complex | Depends on global adaptation state (context-chunk in C) |
| CheckCMYK | static | 6611-6678 | helper: SWOP<->FOGRA CMYK_FLT float, measure max delta L* vs Lab path, needs test1.icc/test2.icc; < 3.0 | complex | Requires external ICC files (CMYK LUT profiles); great differential workload |
| CheckCMYKRoundtrip, CheckCMYKPerceptual | static | 6680-6693 | wrappers | simple | |
| CheckCMYKRelCol | static, `#if 0` | 6695-6701 | disabled | - | do not port |
| CheckKOnlyBlackPreserving | static | 6703-6779 | INTENT_PRESERVE_K_ONLY_PERCEPTUAL SWOP<->FOGRA, K-only ramp dL < 3 | complex | Black-preserving intent (cmscnvrt.c) |
| CheckKPlaneBlackPreserving | static | 6781-6855 | INTENT_PRESERVE_K_PLANE_PERCEPTUAL; dE < 30 | complex | Same; note first loop uses PERCEPTUAL transform, second uses K_PLANE |

Total: ~110 functions/helpers in range (roughly 85 distinct units counting the NStage variants and Check* tag helpers); 0 are CMSEXPORT.

## 3. Data structures and Rust mapping

These tests mostly *use* library types; the test-local ones are tiny.

- `cmsPipeline*` (built by test through `cmsPipelineInsertStage(AT_BEGIN/AT_END)`) -> `Pipeline` with `insert_stage(Position::{Begin,End}, Stage)`. `cmsPipelineFree` -> Drop. Stage factories (`_cmsStageAllocLab2XYZ`, `XYZ2Lab`, `LabV2ToV4`, `LabV4ToV2`, `IdentityCurves`, `IdentityCLut`, `NamedColor`, `ToneCurves`) -> `Stage::lab_to_xyz()` etc. with `enum StageData { Matrix, Curves(Vec<ToneCurve>), CLut(..), Named(NamedColorList), ... }`.
- `cmsHTRANSFORM` -> `Transform`. Tests call `cmsDoTransform(x, in, out, n)` with `void*` pointers of varying element type (u8/u16/f32/f64/cmsCIELab). Rust: typed methods `do_transform_bytes(&[u8], &mut [u8], n)` plus generic `do_transform<I: Pod, O: Pod>`; test must pass slices of matching size (checking size is the Rust win). `cmsCIELab` / `cmsCIEXYZTRIPLE` as `#[repr(C)] f64` structs with bytemuck-like casting for the DBL formats.
- `cmsHPROFILE` -> `Profile`; `cmsReadTag` returns `void*` pointing to library-owned data -> `profile.read_tag(sig) -> Result<TagValue>` where `enum TagValue { XYZ(CIEXYZ), Curve(ToneCurve), Mlu(Mlu), Data(IccData), Signature(u32), DateTime(DateTime), NamedColors(NamedColorList), Pipeline(Pipeline), Chad([f64;9]), Chromaticity(CIExyYTriple), ColorantOrder([u8;16]), Measurement(..), UcrBg(..), Screening(..), ProfileSeq(..), ViewingConditions(..), Vcgt([ToneCurve;3]), Dict(Dict), Cicp(VideoSignalType), Mhc2(Mhc2), Raw(Vec<u8>) }`. `cmsWriteTag(h, sig, void*)` -> `write_tag(sig, &TagValue)`. This replaces the 20 `(T*)cmsReadTag` casts. Tag "type chosen by sig + version" logic stays in the library.
- `struct tm` in CheckDateTime -> `DateTime {year,month,day,hour,min,sec}`; do not use libc tm. Test uses tm_year = 2009-1900 and tm_mon = 5 (0-based) - the library conversion (`_cmsEncodeDateTimeNumber`/`Decode`) must keep the +1900 and tm_mon<->month offsets.
- `cmsMLU` -> `Mlu` holding `Vec<(lang:[u8;2], country:[u8;2], Vec<u16>)>` (UTF-16 as the ICC stores UTF-16BE; C stores `wchar_t` in table and converts on write). Language/country codes are raw 2 bytes (test uses non-ASCII bytes and 0), so key type must be `u16`-ish, not `&str`. API: `set_ascii/set_wide/set_utf8/get_ascii/get_wide/get_utf8`. `cmsMLUalloc(ctx, 0)` size hint -> ignored.
- `cmsNAMEDCOLORLIST` -> `NamedColorList { prefix:[u8;33], suffix:[u8;33], colorant_count, entries: Vec<NamedColor{name:[u8;256], pcs:[u16;3], device:[u16;16]}> }`. `cmsNamedColorInfo` fills out-params with optional (NULL) pointers -> returns a struct / `Option`s.
- `cmsSEQ` (`seq[i].Manufacturer/Model/Description` MLU pointers, `ProfileID` union `{ID8[16], ID16[8], ID32[4]}`, `attributes` u64) -> `Vec<ProfileSeqDesc>` with `ProfileId([u8;16])` (union -> bytes; accessors on top).
- `cmsDICTentry` linked list with `Name`,`Value` (`wchar_t*`, NULL distinct from empty), `DisplayName`,`DisplayValue` MLUs -> `Dict { entries: Vec<DictEntry{name:Vec<u16>/String, value:Option<..>, display_name:Option<Mlu>, display_value:Option<Mlu>}> }`, iteration in *reverse insertion order* (C prepends; wire order keeps this) - verify against C.
- `cmsICCData` has trailing flexible array -> `{flag:u32, data:Vec<u8>}`.
- `cmsScreening` (`Channels[]` fixed array 16) -> `Vec<ScreeningChannel>`.
- `cmsMHC2Type` has raw `double*` curves -> `Vec<f64>` x3.
- `cmsFormatter` union of `{Fmt16, FmtFloat}` function pointers, obtained by `_cmsGetFormatter(ctx, type, dir, flags)` -> Rust `enum Formatter { U16(fn(&TransformInfo,&mut [u16],&mut [u8],stride)->usize), F32(...) }`, or traits `PackFormatter16`/`UnpackFormatter16`. `_cmsTRANSFORM info` stub (memset 0, only InputFormat/OutputFormat set) -> a small `FormatInfo { in_fmt, out_fmt }` input to formatters; the test must not need a full transform. The `_cmsGetFormatter` plugin lookup for the formatters plugin goes through a registry in the context (trait object `FormatterFactory`).
- Format descriptors (`TYPE_*`) are `u32` bitfields via macros `T_CHANNELS`, `T_BYTES`, `COLORSPACE_SH` etc. -> `const fn` / newtype `PixelFormat(u32)` with identical bit layout (needed for bit-exact differential tests and for the table in CheckFormatters16).
- Globals: `FormatterFailed`, `MaxDE`, `MaxErr`, `TrappedError` -> locals or `Cell`; avoid statics (tests run in parallel under cargo).
- Log error handler (`cmsSetLogErrorHandler`) is removed; a Rust test checks `Result::Err`. Optionally lcms-core can expose an `ErrorSink` trait for count parity.

## 4. Numeric fidelity notes

Things in these tests that pin the exact numeric behavior of the library.

### 4.1 Tolerances (the actual pass/fail contract)
```c
#define FIXED_PRECISION_15_16 (1.0 / 65535.0)   // IsGoodFixed15_16
#define FIXED_PRECISION_8_8   (1.0 / 255.0)
IsGoodWord: abs(in-out) > 0   -> exact 16-bit equality
```
- 8-bit linear transforms: max diff <= 2.
- 16-bit linear transforms: max diff <= 0x200 (512!) - extremely loose; do not use as bit-exactness oracle, use C-vs-Rust compare instead.
- Float linear: |out - in| <= 1/65535 (note in float32).
- Lab->Lab: running-max dE76 <= 0.003 (CheckOneLab) with grid L step 1311, a step 1232, b step 1111.
- Encoded-Lab: dE <= 0.0001.
- sRGB float table: XYZ err 1e-4; Lab err 0.01.
- CMYK: dL*max < 3.0 (CMYK/K-only), dE max < 30.0 (K-plane).
- Float formatter round trip: |out - in| <= 1e-9.

### 4.2 Exact (bit) asserts that need bit-exact Rust
1. 16-bit formatter round trip (CheckSingleFormatter16): values `i+j` (and `(i+j)<<8` for 8-bit) through pack->unpack. 8-bit packing uses `FROM_16_TO_8(rgb) = (((rgb)*65281U + 8388608U) >> 24) & 0xFF` and `FROM_8_TO_16(rgb) = (rgb << 8 | rgb)` (cmspack.c) - port exactly. Planar / swapped-endian (`_SE`) / reversed (`_REV` = 0xFFFF - v / 0xFF - v), ExtraFirst/DoSwap flags. Lab V2 types use `_cmsLabV2ToV4`/`_cmsLabV4ToV2` style scaling in cmspack.c/cmspcs.c; the unit owner must quote the exact constants from those files (not verified here).
2. Half float (CheckFormattersHalf): `_cmsHalf2Float` is table-driven (`Mantissa[]`, `Exponent[]`, `Offset[]`, `Base[]`, `Shift[]`); `_cmsFloat2Half` uses `Base[]/Shift[]` tables of 512 entries. For all 65535 non-NaN halves, the round trip must be identity; implement as the same table algorithm (not `half` crate unless verified identical incl. rounding - C truncates mantissa: `Base[e] + ((v & 0x007fffff) >> Shift[e])`, no round-to-nearest).
3. Lab encodings (CheckEncodedLabTransforms):
   - V4 16-bit: L=100 -> 0xFFFF; a=0,b=0 -> 0x8080. i.e. `L16 = L*655.35 -> _cmsQuickSaturateWord(x)` (round half up: `d += 0.5; if (d<=0) return 0; if (d>=65535.0) return 0xFFFF; return _cmsQuickFloor(d)`), `a16 = (a+128)*257`.
   - V2: L=100 -> 0xFF00, a=b=0 -> 0x8000 (`L*652.8`, `(a+128)*256`). In: 0xFF00,0x8000,0x8000 -> Lab (100,0,0).
   - Round trip In={0x1234,0x3434,0x9A9A} -> Lab -> `cmsFloat2LabEncoded` gives same words (exact), and Lab == (7.11070, -76, 26) to dE 1e-4.
   Quote for the unit owner: `_cmsQuickSaturateWord`, `_cmsQuickFloor` (`(int) floor(val + 26843545.5) - 26843545` hack kept for exactness: `_cmsQuickFloor` uses `floor(val + 26843545.5)` ... magic). 
4. XYZ s15Fixed16: `_cms15Fixed16toDouble(fix32) = sign * (whole + frac/65536)`; `_cmsDoubleTo15Fixed16(v) = (cmsS15Fixed16Number) floor(v*65536.0 + 0.5)`. Test values 1.0/1.1/1.2, CHAD 0..0.8, xyY, Backing 0.1/0.2/0.3, Screening freq/angle, all expected within 1/65535.
5. XYZ tag sigs in V4: tag value 1.2 etc. stored in XYZType 3 x s15f16.
6. Version header (CheckVersionHeaderWriting): `cmsSetProfileVersion(h,v)` stores `Version = _cmsAdjustEndianess32(BCD)`: `Icc->Version = ((cmsUInt32Number) floor(Version) << 24) | ((cmsUInt32Number) floor((Version-floor(Version))*10)...` actual code in cmsio0.c: `cmsSetProfileVersion`: `Icc->Version = BaseToBase((cmsUInt32Number) floor(Version * 100.0 + 0.5), 10, 16) << 16;` and read: `Version = BaseToBase(...)`; results must reproduce 2.3->0x02300000, 4.08->0x04800000?? Check against C (4.08 and 4.09 only keep 3 significant digits -> within 0.005). The Rust unit must port `BaseToBase` and `cmsGetProfileVersion` verbatim.
7. Named color/MLU round trip: strings preserved; ASCII conversion (`cmsMLUgetASCII` narrows each wchar to a char with `(char) wchar`, replacing non-ASCII by `?`). UTF-8 encoder in `cmsMLUgetUTF8` must produce standard UTF-8 (BMP, surrogate pairs).
8. Chromatic adaptation: sRGB primaries in ABSOLUTE_COLORIMETRIC with adaptation state 0 reproduce xy to 1/65535: requires `_cmsReadMediaWhitePoint`, Bradford (`_cmsAdaptationMatrix`), D50 constants (0.9642, 1.0, 0.8249), and `cmsCreate_sRGBProfile` building its primaries via `cmsBuildRGB2XYZtransferMatrix` (matrix inversion `_cmsMAT3inverse` with `MATRIX_DET_TOLERANCE 0.0001`, `_cmsMAT3per`). All float64; Rust port must keep operation order identical (no FMA contraction! use plain `a*b+c`, never `mul_add`).
9. sRGB float known values (golden table - reuse as Rust test data):

| in (R,G,B)/255 | out | tol |
|---|---|---|
| 1,1,1 -> XYZ | 0.0002927, 0.0003035, 0.000250 | 1e-4 |
| 127,127,127 | 0.2046329, 0.212230, 0.175069 | 1e-4 |
| 12,13,15 | 0.0038364, 0.0039928, 0.003853 | 1e-4 |
| 128,0,0 | 0.0941240, 0.0480256, 0.003005 | 1e-4 |
| 190,25,210 | 0.3204592, 0.1605926, 0.468213 | 1e-4 |
| 1,1,1 -> Lab | 0.2741748, 0, 0 | 0.01 |
| 127,127,127 | 53.192776, 0, 0 | 0.01 |
| 190,25,210 | 47.052136, 74.565610, -56.883274 | 0.01 |
| 128,0,0 | 26.164701, 48.478171, 39.4384713 | 0.01 |

   These run the float matrix-shaper optimisation (`OptimizeMatrixShaper` for float? - for float formats lcms uses `OptimizeByResampling` skipped; float path with no optimisation for pipelines = "NormalizeXYZ" + float eval), so they test the unoptimised float pipeline (curve eval via parametric type 4 sRGB, `cmsEvalToneCurveFloat`).
10. 16/8-bit matrix-shaper transform "identity within 2 / 0x200": covers `OptimizeMatrixShaper` (cmsopt.c) using 1.14 fixed point: `DOUBLE_TO_1FIXED14(x) = ((cmsS1Fixed14Number) floor((x) * 16384.0 + 0.5))`, `_cmsToFixedDomain(a) = a + ((a + 0x7fff) / 0xffff)`, `FROM_1FIXED14_TO_8`, and 8-bit shaper tables `Shaper1R[256]` of 1.14 values, output `Shaper2R[16385]`. Rust port must have the same 16385 table and rounding (`_cmsQuickSaturateWord`).
11. Gray curves-only transforms: `OptimizeByJoiningCurves` -> joined curve via `cmsJoinToneCurve` samples 4096 points (`PRELINEARIZATION_POINTS 4096`), then `cmsReverseToneCurveEx(4096)`. For non-optimisable branch the h1->h1 (2.2 then 1/2.2... ) vs h3 (gamma 4.84) compare, diff tolerance 2 (8-bit) / 0x200.
12. Eval of the 3-D CLUT with tetrahedral interpolation on identity grid; `Add3GammaCurves(lut,1.0)` produce parametric type-1 gamma 1.0 curve: `cmsBuildGamma(ctx,1.0)` -> `cmsBuildParametricToneCurve(ctx,1,&1.0)`; evaluation of gamma==1.0 curve must be exact identity in 16-bit and float (curve `IsLinear` shortcut).
13. VCGT: `cmsEstimateGamma(curve, 0.01)` (cmsgamma.c): samples x in 0..1 at 256 points (`MAX_NODES_IN_CURVE`?) computing `log(y)/log(x)` average and std-dev -> returns -1 if std > threshold; test requires result within 0.001 of requested gamma (1.1, 2.2, 3.4) after 16-bit table quantisation (written as table 256 entries `cmsSigVcgtTag` type 0 table, 16-bit). Port `cmsEstimateGamma` identically (loop with `n = cmsGetToneCurveEstimatedTableEntries - 1`, `sum += log(y)/log(x)` over i>=1... see source). Quantisation: `_cmsQuickSaturateWord(v*65535.0)`.
14. NamedColor stage: pipeline eval16 of input `Inw[0]=j` returns PCS words for index j; `cmsNamedColorList` `index = _cmsQuickSaturateWord(In[0]*65535.0)` conversion in `EvalNamedColor`: `index = (cmsUInt16Number) _cmsQuickSaturateWord(In[0] * 65535.0)` -> with float input `j/65535.0`. In the test, evaluating via `cmsPipelineEval16` first converts u16 `j` to float `j/65535.0` (`From16ToFloat`) then back; round trip identity must hold for 0..255.
15. Pipeline `Eval16` <-> float conversions use `_cms8Dto16`? no: `From16ToFloat(x) = x / 65535.0f` (f32 division) and `FromFloatTo16(x) = _cmsQuickSaturateWord(x * 65535.0)`. Port as f32 divide, not multiply-by-reciprocal.
16. sRGB / AboveRGB creation (`Create_AboveRGB` in test, earlier) uses `cmsBuildParametricToneCurve(ctx,1,&2.19921875)`; whitepoint D65 xyY (0.3127,0.3290) -> `cmsWhitePointFromTemp`/ `_cmsAdaptMatrixToD50`.
17. Lab transforms with V2 profiles: `_cmsStageAllocLabV2ToV4` is a 3x3 matrix with `0xFFFF/0xFF00` = 65535/65280 scale (`V2ToV4[] = {65535.0/65280.0,0,0, ...}`); `LabV4ToV2` is its inverse `65280/65535`. Quoting: `static const cmsFloat64Number V2ToV4[] = { 65535.0/65280.0, 0, 0, 0, 65535.0/65280.0, 0, 0, 0, 65535.0/65280.0 };` (in cmslut.c) with `cmsStageAllocMatrix(ctx,3,3,V2ToV4,NULL)` and the stage `_cmsStageAllocLabV2ToV4` has `StageLab2xyz` etc.

> Items marked "check against C" in the block above were summarised from knowledge of upstream and need exact verification by the unit owner against the actual lines in cmspack.c/cmspcs.c/cmsio0.c/cmsgamma.c/cmsopt.c before coding; this spec only pins *which* behavior the tests depend on.

### 4.3 Other float subtleties
- Many tests feed `(cmsFloat32Number)(j/65535.0)`: the division is done in f64 then narrowed.
- `CheckSeveralLab` computes inputs in f64: `(L*100.0)/65535.0`, `(a/257.0)-128`, `(b/257.0)-128`.
- `-1E22F` (f32 literal) and `1E22F` are used as segment bounds; Rust: `-1e22_f32 as f64`.
- `cmsDeltaE` = CIE76 `sqrt(dL²+da²+db²)` computed as `pow(...)`? (`_cmsSqrt(sum of squares)`); `cmsDeltaE` uses `sqrt(Sqr(...)...)`.
- Compile with no fast-math, no x87; wasm32 f64 ops are IEEE so differential on f64 is identical provided no `mul_add` and `powf/log/exp` implementations agree (see section 5).

## 5. wasm32 / no_std concerns

- File I/O: CheckMLU (`mlucheck.icc`), CheckNamedColorList (`namedcol.icc`), CreateNamedColorProfile (`named.icc`), CheckProfileCreation (`alltags.icc`), CheckVersionHeaderWriting (`versions.icc`), CheckStoredIdentities (`abstractv2/4.icc`), CheckBadProfiles (missing/dir/"" names), CheckMultilocalizedProfile (`crayons.icc`), CheckBadTransforms and all CMYK tests (`test1.icc`, `test2.icc`) use disk files. In lcms-core, port these using `Profile::save_to_vec()` / `Profile::open_from_mem(&[u8])`; the file-name-based cases (`""`, `".."`, bad access mode `"@"`, non-existent) belong to lcms-std tests only. `cmsOpenProfileFromMemTHR(NULL,3)` and `("123",3)` map to empty/short slice -> `Err`.
- `remove()` cleanup -> `tempfile` in lcms-std tests; the core tests don't touch disk.
- Test assets (`test1.icc`, `test2.icc`, `crayons.icc`, `bad.icc`, `toosmall.icc`, `test0.icc`...) must be embedded with `include_bytes!` for the wasm test target (wasm-bindgen-test has no fs).
- libm: tests use `fabs`, `floor`, `sqrt`, `log`, `pow` (via library). `core` has no transcendental functions: lcms-core needs `libm` crate (or `core::f64::math` once stable). **Differential bit-exactness for `pow`/`log`/`exp` between glibc/macOS libm and Rust `libm` (musl port) is NOT guaranteed**, affecting parametric curve evaluation (gamma, sRGB type-4, `cmsEstimateGamma`, Lab f(t) cube root `pow(t, 1/3)`). Pick one implementation and use the same in both builds for differential runs (e.g. build the C library against musl-compatible libm, or accept 1-ulp tolerance for outputs that go through pow, then quantise to 16 bits and expect <=1 LSB mismatch).
- `wchar_t`: tests use `L"..."` literals; Rust test code should use `&str`/UTF-16 `Vec<u16>`. On Windows wchar_t=2, elsewhere 4; ICC data is UTF-16BE, so the library must not depend on `size_of::<wchar_t>()`. `CheckDictionary24` `memcmp(e->Name, L"Name2", sizeof(wchar_t)*5)` shows names stored as wchar_t -> store as `Vec<u16>` or `String`.
- `struct tm`: no libc time in no_std; use own `DateTime`.
- `cmsMAXCHANNELS` = 16; stack arrays `[u16;16]`. 1024-byte buffers in formatter test fit 16 channels of f64? 16*8=128 ok.
- Performance/time: tests loop ~65k transforms x several; `CheckSeveralLab` 50^3 = 125k transforms; `CheckMLU` 4096 locale MLU (O(n^2) lookup in C, fine). `Check16linearXFORM` does 65535 single-pixel transforms (cheap). CMYK tests are slow in debug builds - mark `#[ignore]`/release only on wasm.
- Threads: none in this range. `DbgThread()` (a context carrying a debugging allocator plugin) disappears; context may remain only for plugin registries.
- SIMD: none directly, but the float 3-channel linear checks are the best oracle for the future simd128 fast-float path (must stay equal to the scalar path within 1/65535 and ideally bit-equal).
- Endianness: wasm32 is little-endian; `_SE` formats swap bytes - fine. All ICC serialisation is explicit BE; use `u32::from_be_bytes`.
- Uninitialised reads in C tests (DateTime wday/yday, MHC2 unset fields, `Inw[1..2]` in NamedColorLUT) have no Rust equivalent; zero-init.

## 6. Proposed port units

These are test-porting units (Rust `#[test]` modules) in `lcms-core/tests/` (and `lcms-std/tests/` for file-based variants). Each depends on the library API being available; test helpers (IsGood*, `Fail`) are a shared `testutil` module from testcms2-a.

| unit | functions | complexity | depends on | est C LOC |
|---|---|---|---|---|
| T1 pipeline_chain_tests | Check4/4_16/5/5_16/6/6_16StageLUT, CheckLab2LabLUT, CheckXYZ2XYZLUT, CheckLab2LabMatLUT, CheckNamedColorLUT | simple | testutil (Check16LUT, CheckFloatLUT, AddIdentity*), testcms2-a Check1-3Stage | 280 |
| T2 mlu_namedcolor_tests | CheckMLU, CheckMLU_UTF8, CheckNamedColorList, CreateNamedColorProfile | simple | Mlu, NamedColorList, profile save/open (mem) | 350 |
| T3 formatter_tests | CheckSingleFormatter16, CheckFormatters16, CheckSingleFormatterFloat, CheckFormattersFloat, CheckFormattersHalf, CheckOneRGB, CheckOneRGB_double, CheckChangeBufferFormat | complex | cmspack equivalents (Unit pack/unpack), half-float, sRGB profile, transform | 500 |
| T4 tag_roundtrip_simple | CheckXYZ, CheckGamma, CheckTextSingle, CheckText, CheckData, CheckSignature, CheckDateTime, CheckNamedColor, CheckCHAD, CheckChromaticity, CheckColorantOrder, CheckMeasurement, CheckScreening, CheckCicp, Check_MHC2 (+SetMHC2Matrix, CloseEnough, IsOriginalMHC2Matrix), CheckRAWtags | simple | Profile, TagValue | 450 |
| T5 tag_roundtrip_complex | CheckLUT, CheckMPE, CreateSegmentedCurve, CheckUcrBg, CheckCRDinfo, CheckProfileSequenceTag, CheckProfileSequenceIDTag, CheckOneStr, SetOneStr, CheckICCViewingConditions, CheckVCGT, CheckDictionary24 (+16 optional) | complex | Pipeline, ToneCurve, estimate_gamma, Mlu, Dict | 420 |
| T6 profile_creation_driver | CheckProfileCreation, CheckVersionHeaderWriting, CheckMultilocalizedProfile | complex | T4, T5 | 250 |
| T7 error_path_tests | ErrorReportingFunction (drop), CheckBadProfiles, CheckErrReportingOnBadProfiles, CheckBadTransforms, CheckErrReportingOnBadTransforms | simple | open_from_mem, create_transform returns Err; lcms-std for file names | 170 |
| T8 xform_accuracy_helpers | Check8linearXFORM, Compare8bitXFORM, Check16linearXFORM, Compare16bitXFORM, CheckFloatlinearXFORM, CompareFloatXFORM | simple | transform | 190 |
| T9 curves_lab_tests | CheckCurvesOnlyTransforms, CheckOneLab, CheckSeveralLab, OneTrivialLab, CheckFloatLabTransforms, CheckEncodedLabTransforms, CheckStoredIdentities | complex | T8, Lab4/Lab2 profiles, transform2devicelink | 330 |
| T10 matrix_shaper_srgb_tests | CheckMatrixShaperXFORMFloat/16/8, CheckOneRGB_f, Chack_sRGB_Float, GetProfileRGBPrimaries, CheckRGBPrimaries | complex | T8, Create_AboveRGB, sRGB, XYZ profile | 230 |
| T11 cmyk_black_preserving_tests | CheckCMYK, CheckCMYKRoundtrip, CheckCMYKPerceptual, CheckKOnlyBlackPreserving, CheckKPlaneBlackPreserving (CheckCMYKRelCol: skip) | complex | embedded test1.icc/test2.icc, intents cmscnvrt | 330 |

(T-units total ~3500 C LOC; the spec's guideline of 150-400 LOC per unit is exceeded by T3 and T6 - split T3 into formatters-16 and float/half/change-format when scheduling.)

## 7. Suggested differential (Rust vs C) tests

Highest-value oracles, in order:

1. **Formatter exhaustive table**: for every `TYPE_*` in the CheckFormatters16 list x each of `cmsFormatterInput/Output`, 16-bit and float: pack/unpack random + boundary vectors (0, 1, 0xFF, 0x100, 0x7FFF, 0x8000, 0xFFFF; f32 incl. NaN/inf/negative/>1 for float->8/16 saturate) and compare *output byte buffers* exactly. Include planar stride > 1 and `Extra`/`DoSwap`/`SwapFirst`/`Flavor` bit variants (the testbed only round-trips; differential tests the packed bytes).
2. **Half float**: all 65536 half patterns -> `_cmsHalf2Float` (compare `f32::to_bits`), and a sweep of f32 (every 2^8-th bit pattern plus all exponent boundaries/denormals/NaN/inf) -> `_cmsFloat2Half` bit-compare. Confirm truncation (not rounding).
3. **Lab encoding**: `cmsFloat2LabEncoded`, `cmsLabEncoded2Float`, V2 variants, `_cmsLabV2ToV4`/`V4ToV2` over all 65536 words per channel (bit compare), and Float->Encoded on a grid including negative/out-of-range values (saturation) and half-way cases.
4. **s15Fixed16 helpers** over random doubles incl. +-32768 boundaries.
5. **Tag serialisation byte identity**: run the full CheckProfileCreation sequence in both implementations (C writes `alltags.icc`, Rust writes bytes) and compare files byte for byte, apart from header date/ID (profile ID MD5 computed only if `cmsMD5computeID` called; creation date in header is `time()`-based -> normalise bytes 24-35 and 84-99). Also cross-read: C reads Rust-written file and Rust reads C-written file; run each `Pass 2` against the foreign file. This is the best single differential test for the tag-type plugins.
6. **Pipeline eval**: for each of the NStage variants (4,5,6, 16/float), evaluate `cmsPipelineEval16` and `cmsPipelineEvalFloat` on dense grids (all 65536 gray diagonal values plus 17^3 random RGB) and compare outputs bit-exactly (16-bit) / f32 bits (float). Include Lab2XYZ/XYZ2Lab, LabV2ToV4 stages and NamedColor stage over all 256 indices + out-of-range index.
7. **Transform bit-exactness**: sRGB<->AboveRGB<->Lab4/Lab2 x {8,16,float,double} x intents with `cmsFLAGS_NOOPTIMIZE`, default optimisation, and `cmsFLAGS_NOCACHE`: feed the same input vectors (all 256 gray, 65536 gray, cube grid 33^3 and Halton random 1e5) and compare output buffers exactly. When libm differs allow +-1 LSB (document). The `Chack_sRGB_Float` table points and primaries (3 vectors) are the seed vectors.
8. **Curves-only gray (CheckCurvesOnlyTransforms)**: compare Rust vs C output for all 8-bit (256), 16-bit (65536) and float (65536) inputs for h1->h2, h1->h1, h3->NULL; additionally compare the joined/optimised curve's table entries (`cmsGetToneCurveEstimatedTable`).
9. **CMYK/black-preserving**: with test1.icc/test2.icc, sweep K 0..100 plus CMY grid in float and 16-bit for intents PERCEPTUAL, RELATIVE_COLORIMETRIC, SATURATION, PRESERVE_K_ONLY_*, PRESERVE_K_PLANE_*, BPC on/off: compare outputs exactly (these exercise cmscnvrt black preserving devicelink construction, tetrahedral CLUT sampling `cmsStageSampleCLut16bit`, ink-limit/TAC).
10. **cmsEstimateGamma + MLU + named colors**: compare estimate over several gamma/parametric types (-1 result cases also); MLU set/get with random locale codes incl. high bytes, dup; named-colour list prefix/suffix truncation to 32 chars, `cmsNamedColorIndex` misses (-1).
11. **Version round trip**: for versions 2.0..4.4 step 0.01 compare the header 4 bytes written and the value read back (`cmsGetProfileVersion`, `cmsGetEncodedICCversion`).
12. **Error behaviour**: for each bad input in CheckBadProfiles/CheckBadTransforms assert both implementations fail (C returns NULL / Rust Err). Not a bitwise test but ensures validation parity; also include truncated variants of a valid ICC (every prefix length) and random byte flips in tag table: Rust must `Err` (or equal the C result) and never panic - fuzz seed corpus.

Harness note: build the C library (`src/*.c`, `plugins/fast_float`) into a test-only static lib driven via `cc`+FFI from a dev-dependency crate (or run C binaries emitting dumps and diff them) - the C ABI is not part of the product but remains the oracle in CI. Dump format suggestion: binary vector files `name.in`/`name.out` generated by a small C program using the exact calls above, replayed by the Rust test.
