# Analysis: cmstypes-b (src/cmstypes.c, lines ~2024-4212)

Scope requested: 2100-4200, extended to whole-function boundaries: `Type_LUT8_Read` (starts 2024) through `Type_ViewingConditions_Free` (ends 4212). The preceding helpers (`Read8bitTables` 1909, `Write8bitTables` 1958, `uipow` 1996) and `ReadPositionTable`/`WritePositionTable` (239/293) are in the other half and are *dependencies* here. `uipow` is listed because every LUT type in this unit depends on it.

## 1. Overview and role in the pipeline

`cmstypes.c` holds the ICC "tag type handlers": for each tag type signature there is a `{Read, Write, Dup, Free}` quadruple (`cmsTagTypeHandler`) that converts between the big-endian byte stream of an ICC tag and an in-memory object. This unit covers these tag types:

| Tag type sig | Handler prefix | In-memory object |
|---|---|---|
| `lut8Type` ('mft1') | `Type_LUT8_*` | `cmsPipeline` |
| `lut16Type` ('mft2') | `Type_LUT16_*` | `cmsPipeline` |
| `lutAtoBType` ('mAB ') | `Type_LUTA2B_*` | `cmsPipeline` |
| `lutBtoAType` ('mBA ') | `Type_LUTB2A_*` | `cmsPipeline` |
| `colorantTableType` ('clrt') | `Type_ColorantTable_*` | `cmsNAMEDCOLORLIST` |
| `namedColor2Type` ('ncl2') | `Type_NamedColor_*` | `cmsNAMEDCOLORLIST` |
| `profileSequenceDescType` ('pseq') | `Type_ProfileSequenceDesc_*` | `cmsSEQ` |
| `profileSequenceIdType` ('psid') | `Type_ProfileSequenceId_*` | `cmsSEQ` |
| `ucrbgType` ('bfd ') | `Type_UcrBg_*` | `cmsUcrBg` |
| `crdInfoType` ('crdi') | `Type_CrdInfo_*` | `cmsMLU` (5 entries, lang "PS") |
| `screeningType` ('scrn') | `Type_Screening_*` | `cmsScreening` |
| `viewingConditionsType` ('view') | `Type_ViewingConditions_*` | `cmsICCViewingConditions` |

Pipeline role: these are invoked by `cmsReadTag`/`cmsWriteTag` (cmsio0.c) via the handler registry (the registry table and `_cmsGetTagTypeHandler` live in cmstypes-c, the tail of the file). The LUT types are the most important: all device profile A2B/B2A tags (the heart of the transform pipeline, cmsio1.c `_cmsReadInputLUT`/`_cmsReadOutputLUT`) go through them. Everything is I/O-heavy; numerics are limited to 8<->16 bit scaling and s15.16 fixed point conversion. All handlers take `cmsIOHANDLER*` (memory or file) and a `struct _cms_typehandler_struct* self` supplying `ContextID` and `ICCVersion`.

Not in scope but called from here (defined elsewhere in cmstypes.c, other agents): `Type_Curve_Read/Write`, `Type_ParametricCurve_Read/Write`, `Type_Text_Read`, `Type_Text_Description_Read/Write`, `Type_MLU_Read/Write`, `Read8bitTables`, `Write8bitTables`, `ReadPositionTable`, `WritePositionTable`, `_cmsReadTypeBase/_cmsWriteTypeBase`, `_cmsReadAlignment/_cmsWriteAlignment`.

## 2. Function inventory

Everything in this unit is `static` (reached only through the handler table). There are NO exported functions. Counts: 62 functions (counting the unused-parameter-only Dup/Free thunks).

Complexity key: S = simple, C = complex (per the harness definition).

| Name | Linkage | C lines | Purpose | Cx | Porting notes |
|---|---|---|---|---|---|
| `Type_LUT8_Read` | static | 2024-2122 (~100) | Parse mft1: header, 3x3 matrix (only if 3 inputs and non-identity), 8-bit input curves, CLUT (8->16 scaled), 8-bit output curves | C | Order of validation and quirky early outs matter (see 4). Uses `uipow` overflow guard. Matrix goes at `cmsAT_BEGIN` (LUT16 uses `AT_END`; equivalent on an empty pipeline but port should keep order). |
| `Type_LUT8_Write` | static | 2125-2235 (~110) | Decompose pipeline into [Matrix][Curves][CLUT][Curves] and write mft1 | C | Stage-pattern matching, FROM_16_TO_8 rounding, early error returns before any write. |
| `Type_LUT8_Dup` / `_Free` | static | 2238-2254 | `cmsPipelineDup`/`cmsPipelineFree` | S | `Clone`/`Drop`. |
| `Read16bitTables` | static | 2261-2302 | Read N 16-bit tabulated curves into a ToneCurves stage | S | Note `nEntries<=0` returns TRUE with nothing read; `<2` fails. |
| `Write16bitTables` | static | 2304-2327 | Write all `Table16` entries of every curve in a ToneCurves stage | S | Writes each curve's own `nEntries` (no consistency check). |
| `Type_LUT16_Read` | static | 2329-2417 (~90) | Parse mft2 | C | Same shape as LUT8_Read; 16-bit tables; note entry-count limit 0x7FFF. |
| `Type_LUT16_Write` | static | 2422-2557 (~135) | Write mft2 | C | Defaults for missing parts (2-entry identity curve), curve-count taken from `TheCurves[0]->nEntries` only. |
| `Type_LUT16_Dup/_Free` | static | 2559-2575 | pipeline dup/free | S | |
| `ReadMatrix` | static | 2585-2613 | Seek, read 9 + 3 s15.16, make 3x3 matrix stage with offset | S | `Seek` failure -> None. |
| `ReadCLUT` | static | 2620-2681 (~60) | Seek, read 16 grid bytes, precision, 3 pad, allocate granular 16-bit CLUT, fill from 8 or 16 bit data | C | 8->16 by `FROM_8_TO_16`; granular alloc must come from cmslut port (cmsStageAllocCLut16bitGranular); grid point `1` rejected, `0` entries allowed (for dims beyond nInputs). |
| `ReadEmbeddedCurve` | static | 2683-2707 | Read type base, dispatch to `Type_Curve_Read` or `Type_ParametricCurve_Read` | S | Passes `SizeOfTag=0`. Unknown type -> error + None. |
| `ReadSetOfCurves` | static | 2711-2740 | Seek to offset, read nCurves embedded curves each followed by 4-byte alignment, build ToneCurves stage | S | `nCurves > 16` and Seek failure return NULL (typed `FALSE` in C). Curves freed on both paths (Rust ownership resolves). |
| `Type_LUTA2B_Read` | static | 2764-2830 (~65) | Parse mAB: directory of 5 offsets, insert stages A,CLUT,M,Matrix,B in that order | C | Offsets relative to `BaseOffset = Tell - 8`. Channel checks use `>= cmsMAXCHANNELS` (i.e. max 15). Insert of NULL stage fails the whole read. |
| `WriteMatrix` | static | 2833-2866 | Write matrix (n=in*out doubles) then offsets (or zeros) as s15.16 | S | Note: writes `mpe->InputChannels*mpe->OutputChannels` doubles, always 9 for valid inputs. |
| `WriteSetOfCurves` | static | 2870-2920 | Write curves, choose 'curv' vs 'para' type per curve, each + alignment | C | Subtle selection logic (see 4.5). |
| `WriteCLUT` | static | 2923-2967 | Grid bytes[16], precision, pad, 8 or 16-bit data, alignment | C | Rejects float CLUT. FROM_16_TO_8 rounding. |
| `Type_LUTA2B_Write` | static | 2972-3059 (~90) | Pattern-match pipeline to 1 of 4 mAB layouts; write placeholder directory; write parts; seek-back to patch directory | C | Needs `Seek`/`Tell` on writer; back-patching. Order written A,CLUT,M,Matrix,B. |
| `Type_LUTA2B_Dup/_Free` | static | 3062-3078 | dup/free | S | |
| `Type_LUTB2A_Read` | static | 3083-3150 (~65) | Parse mBA: stages inserted B,Matrix,M,CLUT,A | C | Note: `inputChan/outputChan` roles in the curve-count args differ from A2B (see 4.7). |
| `Type_LUTB2A_Write` | static | 3160-3241 (~80) | mBA write; 4 allowed layouts | C | |
| `Type_LUTB2A_Dup/_Free` | static | 3245-3261 | dup/free | S | |
| `Type_ColorantTable_Read` | static | 3276-3316 | count (<=16), N x (32 byte name + 3 x u16 PCS) into named color list | S | |
| `Type_ColorantTable_Write` | static | 3321-3349 | inverse | S | `return 0` on info failure == FALSE. Name truncation behavior (see 4.9). |
| `Type_ColorantTable_Dup/_Free` | static | 3352-3370 | `cmsDupNamedColorList`/free | S | |
| `Type_NamedColor_Read` | static | 3388-3444 | ncl2: vendor flag, count, nDeviceCoords, prefix[32], suffix[32], entries | S | Validation order: alloc happens BEFORE nDeviceCoords>16 check. |
| `Type_NamedColor_Write` | static | 3448-3491 | inverse; vendorFlag written as 0 | S | Prefix/suffix NUL-forced at index 32 but written 32 bytes. |
| `Type_NamedColor_Dup/_Free` | static | 3493-3512 | dup/free | S | |
| `ReadEmbeddedText` | static | 3526-3557 | type base dispatch: 'text', 'desc', 'mluc' into an MLU | S | Replaces `*mlu` (frees old). Unknown type -> FALSE. |
| `Type_ProfileSequenceDesc_Read` | static | 3560-3611 | pseq: count, then per-entry mfg/model/attributes(u64)/technology + 2 embedded texts, with SizeOfTag accounting | S | Note SizeOfTag is *not* decremented by the embedded texts and passed in decremented state. |
| `SaveDescription` | static | 3616-3628 | write 'desc' if ICC version < 4.0, else 'mluc' | S | Uses `self->ICCVersion` (needs handler context). |
| `Type_ProfileSequenceDesc_Write` | static | 3631-3655 | inverse | S | |
| `Type_ProfileSequenceDesc_Dup/_Free` | static | 3658-3674 | dup/free | S | |
| `ReadSeqID` | static | 3688-3702 | PositionTable element callback: 16 byte profile ID + embedded text | S | Function-pointer callback `PositionTableEntryFn` with `void* Cargo`; becomes closure/generic. |
| `Type_ProfileSequenceId_Read` | static | 3706-3738 | psid: base offset, count, ReadPositionTable | S | |
| `WriteSeqID` | static | 3741-3758 | callback writer | S | |
| `Type_ProfileSequenceId_Write` | static | 3760-3778 | psid write via WritePositionTable | S | |
| `Type_ProfileSequenceId_Dup/_Free` | static | 3780-3796 | dup/free | S | |
| `Type_UcrBg_Read` | static | 3808-3875 (~65) | bfd: UCR curve, BG curve, ASCII description with remaining size accounting | C | Signed-int size accounting with careful overflow semantics (see 4.8). Classified complex only for that; logic otherwise mechanical. |
| `Type_UcrBg_Write` | static | 3877-3903 | inverse | S | Writes text incl. its NUL (TextSize from `cmsMLUgetASCII` includes terminator). |
| `Type_UcrBg_Dup/_Free` | static | 3905-3932 | deep-copy Ucr/Bg curves and MLU | S | |
| `ReadCountAndString` | static | 3954-3982 | u32 count + bytes -> `cmsMLUsetASCII(mlu,"PS",Section,...)`, decrements remaining size | S | |
| `WriteCountAndString` | static | 3984-4001 | inverse; text size includes NUL | S | Count written includes terminating NUL! (asymmetry with read, see 4.10) |
| `Type_CrdInfo_Read/_Write/_Dup/_Free` | static | 4003-4061 | 5 count+string pairs (`nm`,`#0`..`#3`) | S | MLU keyed by language "PS", country=Section. |
| `Type_Screening_Read/_Write/_Dup/_Free` | static | 4070-4145 | flag, nChannels (clamped to 15), per channel freq/angle (s15.16) + spot shape | S | `nChannels` clamp is silent (read) but write writes `sc->nChannels` as-is. |
| `Type_ViewingConditions_Read/_Write/_Dup/_Free` | static | 4155-4212 | 2 XYZ numbers (s15.16) + illuminant type u32 | S | |
| `uipow` (dependency, 1996-2017) | static | 22 | overflow-checked `n * a^b`, returns `(u32)-1` on overflow | C | Must be ported with exact overflow semantics, used by all LUT read/write. Port here or share with cmstypes-a unit. |

## 3. Data structures and Rust mapping

C object ownership is `void*` returned from `Read` and managed by Dup/Free. In Rust, tag objects become variants of an enum (the same enum used across cmstypes units), e.g.

```rust
pub enum TagData {
    Pipeline(Pipeline),              // lut8/lut16/mAB/mBA
    NamedColorList(NamedColorList),  // clrt / ncl2
    ProfileSeq(ProfileSequence),     // pseq / psid
    UcrBg(UcrBg),
    Mlu(Mlu),                        // crdi (and embedded text in pseq)
    Screening(Screening),
    ViewingConditions(IccViewingConditions),
    /* ...other units */
}
```

and the handler quadruple becomes a trait:

```rust
trait TagTypeHandler {
    fn read(&self, ctx: &HandlerCtx, io: &mut dyn IoRead, size_of_tag: u32) -> Result<TagData, Error>;
    fn write(&self, ctx: &HandlerCtx, io: &mut dyn IoWrite, data: &TagData) -> Result<(), Error>;
    // Dup = Clone on TagData; Free = Drop. No Dup/Free methods needed.
}
```

Specifics:

- `nItems` out param: always 1 on success, 0 on failure. Drop it (Rust `Result`); keep a count only where `nItems>1` is meaningful (not in this unit; always 1). The write `nItems` param is unused in this unit.
- `struct _cms_typehandler_struct* self` here is used only for `ContextID` and `ICCVersion` (SaveDescription). Port `HandlerCtx { icc_version: u32 }`; ContextID disappears (no plugins/mem/error plugin). `cmsSignalError` calls become `Error` variants (`UnknownExtension`, `NotSuitable`, `Range`) in the `Err` value; tests may need the message text only for diagnostics.
- `cmsPipeline`: linked list of `cmsStage` (`Elements`, `Next`). Rust: `Pipeline { stages: Vec<Stage>, in_ch, out_ch, save_as_8bits }`. The write-side stage matching (`mpe->Next` walking, `cmsPipelineCheckAndRetreiveStages(Lut, n, types..., &out ptrs)`) becomes `match`/slice-pattern on a `&[Stage]` by `StageKind`; return borrowed `&Stage` refs (lifetime tied to the pipeline). `cmsPipelineCheckAndRetreiveStages` itself is in cmslut; the port needs `fn check_and_retrieve(&self, kinds: &[StageType]) -> Option<Vec<&Stage>>` or direct slice matching.
- `cmsStage->Data` (`void*`) -> `enum StageData { Matrix(MatrixData), Curves(ToneCurvesData), CLut(CLutData), ... }`. Here accessed: `_cmsStageMatrixData{Double[], Offset (nullable)}` -> `MatrixData { coeffs: Vec<f64>, offset: Option<Vec<f64>> }`; `_cmsStageToneCurvesData{nCurves, TheCurves}` -> `Vec<ToneCurve>`; `_cmsStageCLutData{Tab.T (u16* or float*), HasFloatValues, nEntries, Params->nSamples[], nInputs}` -> `CLutData { table: ClutTable /* enum U16(Vec<u16>)|F32(Vec<f32>) */, params: InterpParams }`. `HasFloatValues` check becomes a match on the enum.
- `cmsToneCurve`: need `n_entries`, `table16: Vec<u16>`, `segments` (with `.type_` signed int: `<0` means inverse parametric, `0` means sampled segment, `n_segments`). WriteSetOfCurves needs these exact fields.
- `cmsNAMEDCOLORLIST`: fixed char arrays `Prefix[33]`, `Suffix[33]`, entries `Name[256]`. Prefix/Suffix are NUL-terminated C strings in C. Rust: `Vec<u8>` or `String` truncated at first NUL, max 32 bytes (see 4.9). Entries: `{ name: [u8;256] or Vec<u8>, pcs: [u16;3], device_colorant: [u16;16] }`.
- `cmsSEQ`/`cmsPSEQDESC`: `{ device_mfg: u32, device_model: u32, attributes: u64, technology: u32 (cmsTechnologySignature -> u32 newtype), profile_id: [u8;16], manufacturer: Option<Mlu>, model: Option<Mlu>, description: Option<Mlu> }`. In `ReadEmbeddedText`, `Option<Mlu>` is replaced (drop old). `SaveDescription` with a `None` MLU: C passes NULL MLU to `Type_Text_Description_Write`/`Type_MLU_Write`, which handle NULL (write empty text). The Rust `Mlu` writers must accept `Option<&Mlu>`.
- `cmsUcrBg`: `{ ucr: Option<ToneCurve>, bg: Option<ToneCurve>, desc: Option<Mlu> }` (Write dereferences `Ucr`,`Bg` unconditionally: Rust can store non-optional after read; Dup of partially-built struct is not a concern).
- `cmsScreening`: `{ flag: u32, n_channels: u32, channels: [ScreeningChannel; 16] }` with `ScreeningChannel { frequency: f64, screen_angle: f64, spot_shape: u32 }`; `Dup` = `Clone`. Because Write loops to `sc->nChannels` and Channels has 16 elements, a user-supplied nChannels >16 would read out of bounds in C; Rust should clamp or return Err (use `min(n,16)`, or error).
- `cmsICCViewingConditions`: `{ illuminant_xyz: CieXyz(f64 x3), surround_xyz: CieXyz, illuminant_type: u32 }`, `Copy`.
- Callback `PositionTableEntryFn(self, io, void* Cargo, n, SizeOfTag)` used with `ReadSeqID`/`WriteSeqID`: make `read_position_table<T>(ctx, io, count, base_offset, state: &mut T, f: impl FnMut(&mut T, &mut dyn IoRead, usize, u32) -> Result<()>)`. Cargo `void*` is `&mut ProfileSequence` for read and `&ProfileSequence` for write.
- IO handler: `cmsIOHANDLER` (Read/Write/Seek/Tell/ReportedSize function pointers) becomes traits `Read + Seek` / `Write + Seek` over `&mut [u8]`/`Vec<u8>` for core; file I/O in lcms-std. LUTA2B/LUTB2A write need `Seek` on the writer (directory back-patch) - the memory writer must support seek-back and writes in the middle. `io->Read(io, buf, size, count)` returns count items read (0 or count; partial reads count as failure); port as `read_exact`.

## 4. Numeric fidelity notes (bit-for-bit)

This unit has no interpolation or float transcoding beyond the following.

### 4.1 8<->16 bit scaling
```c
#define FROM_8_TO_16(rgb) (cmsUInt16Number) ((((cmsUInt16Number) (rgb)) << 8)|(rgb))
#define FROM_16_TO_8(rgb) (cmsUInt8Number) ((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)
```
- 8->16: `v*257` (`(v<<8)|v`). Note `(cmsUInt16Number)(rgb) << 8` promotes to int; result fits in u16.
- 16->8: `((v as u32) * 65281 + 8388608) >> 24`, `& 0xFF`. u32 multiplication can't overflow (65535*65281 < 2^32). Use `wrapping_mul` or u32 anyway. This is *not* `(v+128)/257`; replicate the exact formula. Used in LUT8_Write (CLUT bytes; and in `Write8bitTables` for curves), `WriteCLUT` precision 1.
- Reading 8-bit CLUT in LUT8_Read: reads `nTabSize` bytes at once then converts; `ReadCLUT` precision 1: byte by byte. Same result.

### 4.2 s15.16 fixed point (helpers in cmsplugin.c, not this unit but used on every matrix/screening/XYZ)
```c
cmsFloat64Number _cms15Fixed16toDouble(cmsS15Fixed16Number fix32) { return fix32 / 65536.0; }
cmsS15Fixed16Number _cmsDoubleTo15Fixed16(cmsFloat64Number v) { return ((cmsS15Fixed16Number) floor((v)*65536.0 + 0.5)); }
```
- Read: `(i32 as f64) / 65536.0`. Write: `(v*65536.0 + 0.5).floor() as i32` then cast to u32 and big endian. The C cast of an out-of-range double to int32 is UB (x86: 0x80000000); Rust `as i32` saturates. Differential tests should avoid out-of-range values, or document this; for wasm32 the result may be saturating in both. `no_std` note: `f64::floor` is NOT in `core` (stabilized in core only recently: `f64::floor` in core since Rust 1.85? It is available only under `std` historically, with `libm` as alternative). Use `libm::floor` or implement via `as i64` trunc with adjustment. Must produce identical results to C `floor`.
- Matrix coefficients in `Matrix[9]` are doubles that came from s15.16 so re-writing them is round trip safe; `LUT8/16_Write` of `MatMPE->Double[i]` -> `_cmsDoubleTo15Fixed16`. `Matrix` stage keeps `Double` copies (see cmslut). The stage may also have `Offset` from `ReadMatrix`.
- In LUT8/LUT16 Read the identity test is exact: `_cmsMAT3isIdentity((cmsMAT3*)Matrix)` is `_cmsMAT3isIdentity`: it uses `CloseEnough(a,b) = fabs(b-a) < (1.0/65535.0)` per element. Port the test from cmsmtrx.c exactly; the matrix is *not* inserted when identity within that tolerance (so slightly-non-identity data below 1/65535 is dropped on read). Note the pointer cast of `cmsFloat64Number[9]` to `cmsMAT3` (struct of 3 `cmsVEC3` of 3 doubles; layout-compatible with `[f64;9]` row-major). In Rust use `[[f64;3];3]` or `[f64;9]` consistently.

### 4.3 `uipow` overflow check
```c
cmsUInt32Number uipow(cmsUInt32Number n, cmsUInt32Number a, cmsUInt32Number b)
{
    cmsUInt32Number rv = 1, rc;
    if (a == 0) return 0;
    if (n == 0) return 0;
    for (; b > 0; b--) {
        rv *= a;
        // Check for overflow
        if (rv > UINT_MAX / a) return (cmsUInt32Number) -1;
    }
    rc = rv * n;
    if (rv != rc / n) return (cmsUInt32Number) -1;
    return rc;
}
```
Computes `n * a^b` (n = out channels, a = grid points, b = in channels), 32-bit unsigned with the specific (slightly conservative) overflow checks: `rv > UINT_MAX/a` is checked *after* multiplication in wrapping arithmetic. Port with `wrapping_mul` and the same checks, returning `u32::MAX` as sentinel (or `Option` but preserve the exact boundary behaviour: e.g. rv == UINT_MAX/a exactly is accepted). Note: `a == 0` -> 0 means "no CLUT" (LUT8/LUT16 with CLUTpoints == 0). Also `b` is 1..16 so loop is short, but `b` could be... fine.

### 4.4 LUT8/LUT16 read ordering and validation quirks (error-vs-success behaviour must match)
LUT8_Read:
1. read in, out, CLUTpoints; `CLUTpoints == 1` -> error (before the pad byte read); pad byte; `in==0||in>16`, `out==0||out>16` -> error (note `> cmsMAXCHANNELS` here, but `>= 16` in mAB types).
2. Allocate pipeline; read 9 s15.16; if `in == 3` and not identity insert matrix at **BEGIN**.
3. `Read8bitTables(in channels)` - appends a ToneCurves stage with 256-entry curves (`Table16[j] = FROM_8_TO_16(Temp[j])`, in cmstypes-a).
4. `nTabSize = uipow(out, CLUTpoints, in)`; `-1` -> error; `>0` read `nTabSize` bytes, convert, `cmsStageAllocCLut16bit(CLUTpoints, in, out, T)`.
5. `Read8bitTables(out channels)`.

LUT16_Read differences: no early `CLUTpoints==1` check; the check comes after reading InputEntries/OutputEntries (`>0x7FFF` -> error, `CLUTpoints==1` -> error); matrix inserted at END; `Read16bitTables(nEntries)` skips when nEntries==0 (extension) and errors when `1`.
Also LUT16_Read returns NULL directly (no pipeline allocated yet) for early read failures; behaviour is identical in effect.

Failure after partial construction frees the pipeline: with Rust `Result` and ownership this is automatic.

`cmsStageAllocCLut16bit(ContextID, nGridPoints, in, out, T)` - uses `uipow`-style size computation internally (`CubeSize`) and copies `T` into the new stage. `cmsStageAllocCLut16bitGranular` sets per-dimension grid points; port in cmslut unit.

### 4.5 `WriteSetOfCurves` curve-type decision
```c
CurrentType = Type;                       // cmsSigParametricCurveType from callers
if ((Curves[i]->nSegments == 0) ||                                         // 16 bits tabulated
    ((Curves[i]->nSegments == 3) && (Curves[i]->Segments[1].Type == 0)) )  // Floating-point tabulated
    CurrentType = cmsSigCurveType;
else
if (Curves[i]->Segments[0].Type < 0)
    CurrentType = cmsSigCurveType;
```
Followed by `_cmsWriteTypeBase(io, CurrentType)`, `Type_Curve_Write`/`Type_ParametricCurve_Write(..., 1)`, then `_cmsWriteAlignment` (pads to 4 bytes). Reading uses `_cmsReadAlignment` after each curve. Unknown-type error message prints `Type` not `CurrentType` (cosmetic).

### 4.6 CLUT table copying
`Type_LUT8_Write` writes `clut->Tab.T[j]` for `j < nTabSize` where `nTabSize = uipow(NewLUT->OutputChannels, clutPoints, NewLUT->InputChannels)` (uses *pipeline* channels, not the clut's). `Type_LUT16_Write` uses `_cmsWriteUInt16Array(io, nTabSize, clut->Tab.T)`. If the CLUT is a float CLUT (`Tab.TFloat`), LUT8/16 write would reinterpret as u16 in C (type pun on the union `Tab.T`/`Tab.TFloat`); the Rust enum must define behaviour: return `Err(NotSuitable)` for float CLUTs (C would produce garbage; no differential test possible). `WriteCLUT` (mAB) does check `HasFloatValues` and fails.

LUT8/16 Write requirement: all `nSamples[i]` for `i < InputChannels` equal (else error). The loop in LUT8_Write uses `cmsPipelineInputChannels(NewLUT)` and indexes `nSamples[i]`.

Important: in `Type_LUT8_Write`, the check `clut` for `mpe->Type == cmsSigMatrixElemType` rejects non 3x3, before the empty-check ordering: empty-LUT check comes first (LUT8 only; LUT16 accepts an empty pipeline and writes identity defaults).
LUT16 writes `PreMPE->TheCurves[0]->nEntries` as the table entry count for all channels (assumes uniform); `0` pre-curve gives `2`-entry identity `0, 0xFFFF` per channel.
Narrowing casts: `(cmsUInt16Number) nEntries`, `(cmsUInt8Number) clutPoints` (silent truncation if > 255/65535). Rust must use `as u8`/`as u16` (wrapping) not `try_from`.

### 4.7 mAB/mBA subtleties
- `BaseOffset = io->Tell(io) - sizeof(_cmsTagBase)`; `sizeof(_cmsTagBase)` = 8 (sig + 4 reserved bytes). Arithmetic is u32 wrapping (if Tell < 8 it wraps - test: memory io positions always >= 8 after reading the base).
- Read stage order: A2B: A, CLUT, M, Matrix, B (curve counts: A uses `inputChan`, M and B use `outputChan`). B2A: B (`inputChan`), Matrix, M (`inputChan`), CLUT (`inputChan, outputChan`), A (`outputChan`). In B2A the "input" are the B curves' channel count `inputChan`; follow exactly.
- Each read part does `Seek(BaseOffset + offsetX)`; offsets are u32 and the addition wraps; `Seek` fails if beyond the buffer.
- Write: parts are written in order A, CLUT, M, Matrix, B, but the *directory order* is B, Matrix, M, CLUT, A. Offsets for absent parts are 0. After writing all, `CurrentPos = Tell`, `Seek(DirectoryPos)`, write 5 u32, `Seek(CurrentPos)`. `SaveAs8Bits` picks CLUT precision 1, else 2.
- mAB write A2B: `if (Lut->Elements != NULL)` guard: an empty pipeline *skips* the matching and writes a LUT with no stages (all offsets 0). B2A write has no such guard and errors for empty pipelines. Preserve.
- `cmsPipelineCheckAndRetreiveStages` order of patterns tried matters only for which match wins; patterns are mutually exclusive by length (1,3,3,5), except the two 3-stage ones differ by the middle type. Both A2B 3-stage patterns reuse `B`; but the first 3-stage pattern is [Curve,Matrix,Curve]=>(M,Matrix,B), second [Curve,CLUT,Curve]=>(A,CLUT,B).
- WriteCLUT: `gridPoints[16]` zero-filled then first `nInputs` set with `(u8) nSamples[i]` (truncation), written as 16 raw bytes; then precision byte + 3 pad bytes; then data; then `_cmsWriteAlignment`.
- ReadCLUT grid points: reads all 16 bytes and fails on any `== 1`; all 16 are passed as `GridPoints[]` to `cmsStageAllocCLut16bitGranular` which uses only the first `InputChannels`.
- ReadCLUT precision values other than 1 or 2 -> error (Stage freed).

### 4.8 UcrBg read: size accounting
```c
cmsInt32Number SignedSizeOfTag = (cmsInt32Number)SizeOfTag;
if (SignedSizeOfTag < (cmsInt32Number) sizeof(cmsUInt32Number)) return NULL;
...CountUcr read...
SignedSizeOfTag -= sizeof(cmsUInt32Number);
n->Ucr = cmsBuildTabulatedToneCurve16(ContextID, CountUcr, NULL);
if (SignedSizeOfTag < (cmsInt32Number)(CountUcr * sizeof(cmsUInt16Number))) goto error;
...
SignedSizeOfTag -= CountUcr * sizeof(cmsUInt16Number);
...
if (SignedSizeOfTag < 0 || SignedSizeOfTag > 32000) goto error;
```
`sizeof()` is `size_t` so arithmetic between `cmsInt32Number` and `size_t` is performed in `size_t` (64-bit on 64-bit host; 32-bit on wasm32!). On the reference C (64-bit host), `SignedSizeOfTag -= ...` converts back to int32 (implementation-defined wrap). Rust: use `i32` with `wrapping_sub` and u32 `wrapping_mul` for `CountUcr * 2`? On 64-bit C, `CountUcr * sizeof(u16)` is a 64-bit product (no wrap), then cast to `cmsInt32Number` truncates. Port should compute `(CountUcr as u64 * 2) as i32` to match 64-bit C (and to behave identically on wasm32). `cmsBuildTabulatedToneCurve16(CountUcr)` with a huge `CountUcr` fails (alloc/limit) first anyway; must verify `BuildTabulatedToneCurve16` for `nEntries == 0` returns a curve vs NULL (in cmsgamma.c; with 0 entries `Ucr` is built with 0 entries? check cmsgamma port notes). The description text length is `SignedSizeOfTag` remaining (0..32000), read as raw bytes, `ASCIIString[len]=0`, `cmsMLUsetASCII` (uses strlen, so embedded NUL truncates the string; the stored MLU is therefore the prefix up to first NUL). `ASCIIString` malloc is unchecked (ignore).
`Type_UcrBg_Write`: writes u32 `nEntries`, raw u16 array, same for Bg, then `TextSize = cmsMLUgetASCII(Desc, cmsNoLanguage, cmsNoCountry, NULL, 0)` = strlen+1 (includes NUL), and writes `TextSize` bytes *including the terminating NUL*. Read of such data yields text with trailing NUL removed by strlen. Round trip stable. (`cmsNoLanguage`/`cmsNoCountry` are "\0\0" => `"\0\0\0"` codes of zeros.)

### 4.9 Named colors / colorant table strings
- Colorant table read: 32 bytes into `Name[34]`, `Name[32]=0`; `cmsAppendNamedColor` does `strncpy(Name, Name, cmsMAX_PATH-1)` -> effectively the C string up to the first NUL (max 32 chars if no NUL in the 32 bytes). Write: `root[256]` zero-filled, `cmsNamedColorInfo` strcpy's the name (could be long), `root[32]=0`, writes the first 32 bytes verbatim (so a name of >=32 chars writes 32 chars with no NUL; shorter names are NUL padded). Rust: take bytes of name up to first NUL, truncate to 32, zero pad to 32.
- `Type_NamedColor_Read`: `prefix[31]=suffix[31]=0`, so only 31 chars; stored via `strncpy(..., 32)`. `Type_NamedColor_Write`: copies 33 bytes of stored Prefix, `[32]=0`, writes the first 32 bytes (stored prefix is at most 32 chars since strncpy(sizeof-1=32) -> up to 32 chars possible via `cmsAllocNamedColorList` API with long prefix; read path never gives more than 31). Reproduce: bytes of stored string, zero-padded/truncated to 32.
- Note memory initialisation: in C the `prefix`/`suffix` stack arrays are uninitialised beyond the NUL but `strncpy` copies only up to NUL, so garbage is never observable. The Rust port must not store trailing bytes after the NUL.
- Named color `count`: `cmsAllocNamedColorList(count, ...)` allocates `count` entries up front; huge `count` -> allocation failure -> error "Too many named colors" (C: `Allocate` fails when n > UINT_MAX/ sizeof(entry) or malloc fails; in cmsnamed.c `GrowNamedColorList` checks `ThisElementCount`... see cmsnamed analysis). Rust must not `Vec::with_capacity(count)` blindly (wasm32 OOM abort!). Cap on `count` against remaining bytes (`ReportedSize`) while keeping the *error result* identical for valid-sized profiles. Note C reads entries lazily and fails on short data, so a hostile count gives an error either way; only the allocation order differs.
- Device coords: `nDeviceCoords > 16` -> error after alloc. Entries read: 3 u16 PCS then `nDeviceCoords` u16 (rest of `Colorant[16]` zero from memset). Write writes `ColorantCount` u16s from a zeroed 16-array (if `ColorantCount > 16` C overflows the array read; Rust: clamp / error).
- `Type_NamedColor_Write` writes `vendorFlag = 0` always (ignores the original flag, which is not stored).

### 4.10 CrdInfo asymmetry (preserve for byte-exact round-trips)
Write: `TextSize = cmsMLUgetASCII(mlu, "PS", Section, NULL, 0)` (strlen+1, includes NUL; returns 0 if the entry missing; then `Text = _cmsMalloc(0)`); writes `u32 TextSize` then `TextSize` bytes of text *including NUL*; `cmsMLUgetASCII(...,Text,TextSize) == 0 -> FALSE` (a missing section fails the write). Read: `Count` bytes read, `Text[Count]=0`, then `cmsMLUsetASCII` (strlen semantic, so the trailing NUL is dropped). Size check: `*SizeOfTag < Count + sizeof(u32)` is performed in `size_t` (64-bit in reference), plus `Count > UINT_MAX - 4` rejected; on wasm32 `size_t` is 32 bit but the preceding guard prevents wrap; port with u64 or checked add -> same result.
Also `Type_CrdInfo_Read`: `cmsMLUalloc(ctx, 5)` is not NULL-checked; port irrelevant.

### 4.11 Profile sequence description size accounting
`SizeOfTag` is decremented per fixed field; `ReadEmbeddedText(..., SizeOfTag)` receives the *current* remainder, but the remainder is NOT reduced by the text size consumed; only the 'text'/'desc' handlers use it as an upper bound for their own reads (`Type_Text_Read` etc. use `SizeOfTag` - so what they read is bounded by too large a value; must match C exactly, i.e. do not "fix" it). ReadSeqID passes the element size from the position table. Count is not bounded against SizeOfTag aside from `cmsAllocProfileSequenceDescription` limit (`n > 255` fails there, see cmsnamed). Each pseq record: `u32 mfg, u32 model, u64 attributes, u32 technology` (the u64 is big-endian written/read by `_cmsReadUInt64Number`/`_cmsWriteUInt64Number(io, &value)` which takes a pointer on write: 2 x 32-bit with `_cmsAdjustEndianess64`).

### 4.12 Screening
`sc->nChannels` clamp: `if (sc->nChannels > cmsMAXCHANNELS - 1) sc->nChannels = cmsMAXCHANNELS - 1;` (i.e. 15) is applied to the in-memory struct (so a Write of the read value writes 15). Frequency and angle are s15.16 doubles (4.2).

## 5. wasm32 / no_std concerns

- No file I/O, threads, SIMD, time or platform ifdefs in this unit. All `cmsIOHANDLER` access is through the abstract io; Seek/Tell semantic on memory buffers is needed (random-access write for back-patching in mAB/mBA). Memory writer should be `Vec<u8>` with `Seek` support (overwrite in place, never extend on seek; C memory write handler with `Seek` beyond `Size` fails).
- `no_std + alloc`: need `alloc::vec::Vec`, `alloc::string::String`/`Vec<u8>`, `alloc::boxed::Box`. `thiserror`-less custom `Error` enum.
- Floating point: `floor` for `_cmsDoubleTo15Fixed16` and `fabs` are not in `core` for f64 on older toolchains; use `libm` crate (or `core::f64::math` where stable) with identical IEEE behaviour. Division `/ 65536.0` is exact.
- `size_t`: C reference (64-bit host) vs wasm32 (32-bit `usize`): the places where arithmetic is done in `size_t` (UcrBg size, ReadCountAndString size checks, `sizeof` mixes) must be coded explicitly with `u64`/`i64` then truncated so that results don't depend on `usize` width. Avoid `usize` for file offsets; use `u32` with explicit wrapping (`BaseOffset` etc.).
- Memory exhaustion on wasm32: attacker-controlled counts (`ColorantTable`/`NamedColor` count, `UcrBg` counts, `ReadCountAndString` Count up to ~4GB, `uipow` up to 4G u16 entries = 8GB) must not pre-allocate unbounded memory; use fallible reservation (`try_reserve`) or bound by `io.reported_size()` before allocating, returning the same `Err` the C code would produce (C also fails: calloc failure -> NULL -> Error). Specifically LUT CLUT of `nTabSize` up to u32::MAX elements: C `_cmsCalloc` has `MaxAllocSize` limit (512MB default in cmserr.c `_cmsMalloc` > 512*1024*1024 -> NULL) - the port should check against reading actual available bytes first (read fails anyway, same outcome Err).
- `cmsMAX_PATH` (256) stack buffers -> `Vec<u8>`; avoid large stack arrays on wasm (the stack is small, 1MB default): `Name[256]`, `Colorant[16]` are fine.
- `memset/memcpy` -> slice ops; `strncpy`/`strcpy` semantics -> explicit NUL-aware copy.

## 6. Proposed port units

Unit sizes target ~8-20 functions, 150-400 C lines. Dependencies on other analysis units (cmstypes-a helpers, cmslut, cmsgamma, cmsnamed, cmsplugin I/O primitives) are assumed available.

| Unit name | Functions | Complexity | Rationale | C LOC | Depends on |
|---|---|---|---|---|---|
| `lut_common` | `uipow`, `Read16bitTables`, `Write16bitTables`, `ReadMatrix`, `WriteMatrix`, 8/16 scaling helpers (`from_8_to_16`, `from_16_to_8`), s15.16 helpers usage | simple (but numeric-sensitive: 8/16 conversion & uipow) -> **complex** if grouped; keep `uipow` + scaling macros here with unit tests | Shared primitives for all LUT readers/writers; port first | ~160 | cmstypes-a (`Read8bitTables`, `Write8bitTables`), io primitives |
| `lut8_lut16` | `Type_LUT8_Read/Write/Dup/Free`, `Type_LUT16_Read/Write/Dup/Free` | **complex** | Tricky validation order, matrix identity test, uipow, narrowing casts, Stage decomposition | ~330 | `lut_common`, cmslut (Pipeline, stage constructors, `cmsStageAllocCLut16bit`), cmsgamma (`BuildTabulatedToneCurve16`), cmsmtrx (`MAT3isIdentity`) |
| `lut_v4_parts` | `ReadCLUT`, `ReadEmbeddedCurve`, `ReadSetOfCurves`, `WriteSetOfCurves`, `WriteCLUT` | **complex** | Offsets/alignment, curve-type selection, 8/16 precision, granular CLUT | ~190 | `lut_common`, `Type_Curve_*`, `Type_ParametricCurve_*` (cmstypes-a), cmslut (`StageAllocCLut16bitGranular`) |
| `lut_atob_btoa` | `Type_LUTA2B_Read/Write/Dup/Free`, `Type_LUTB2A_Read/Write/Dup/Free` | **complex** | Directory back-patching, stage-pattern matching, per-direction channel semantics | ~270 | `lut_v4_parts`, `lut_common`, cmslut (`CheckAndRetreiveStages` -> slice pattern) |
| `named_color_types` | `Type_ColorantTable_*`, `Type_NamedColor_*` (8 functions) | simple | Mostly serialisation; care with NUL-padded 32 byte strings (section 4.9) | ~190 | cmsnamed (`NamedColorList` API), io primitives |
| `profile_sequence_types` | `ReadEmbeddedText`, `SaveDescription`, `Type_ProfileSequenceDesc_*`, `ReadSeqID`, `WriteSeqID`, `Type_ProfileSequenceId_*` | simple | Serialisation + position-table callbacks as closures | ~230 | cmstypes-a (`ReadPositionTable`, `WritePositionTable`, `Type_Text_*`, `Type_Text_Description_*`, `Type_MLU_*`), cmsnamed (`cmsSEQ`) |
| `ps_misc_types` | `Type_UcrBg_*`, `ReadCountAndString`, `WriteCountAndString`, `Type_CrdInfo_*`, `Type_Screening_*`, `Type_ViewingConditions_*` | simple (UcrBg size arithmetic flagged; give to coder with 4.8 notes) | Small serialisers | ~260 | cmsgamma (tone curve build/dup), cmsnamed (`Mlu` get/setASCII), io primitives |

If the orchestrator prefers coarser units, merge `lut_common`+`lut_v4_parts` and `named_color_types`+`ps_misc_types`.

## 7. Suggested differential tests

All tests compare Rust output vs the C library, using the C build (`cmsOpenProfileFromMem`, `cmsReadTag`, `cmsWriteTag`, `cmsSaveProfileToMem`, and `cmsPipelineEvalFloat`/`cmsPipelineEval16` for the pipeline objects). Test at the tag-handler level via round trips through memory profiles.

1. **LUT8/LUT16 read**: corpus of real profiles (e.g. `testbed/*.icc`, CMYK profiles with A2B0 of type mft1/mft2). Read the tag with both implementations; compare channel counts, stage list (types, in/out channels), matrix doubles (bit equal as f64), curve `Table16` arrays, CLUT `Tab.T` arrays (u16 equal), and `Eval16` results over a grid.
2. **LUT8/LUT16 write**: build pipelines with each allowed layout ([], [Matrix], [Curves], [CLUT], [Matrix,Curves,CLUT,Curves], etc.), `cmsWriteTag` into a memory profile with both implementations, compare tag bytes exactly. Include CLUT grid 2..33, 1-4 input channels, 1..N output channels, 8-bit curves with varied values (`FROM_16_TO_8` exhaustive over all 65536 values: write a 65536-entry curve? only 256 for 8-bit; use CLUT arrays covering all u16 values). Include negative cases: different samples per dimension, extra stages, float CLUT, non-3x3 matrix; expect same failure.
3. **FROM_8_TO_16 / FROM_16_TO_8 exhaustive**: all 256 and all 65536 inputs against C macros (cheap, catches formula errors).
4. **uipow**: randomised + boundary tests (n in 0..=16, a in 0..=255, b in 0..=16) against C, include overflow edges (2^32/ a).
5. **s15.16**: matrices from random doubles (including values at .5 ulp boundaries: `k/65536 + 0.5/65536`, negative values) written via LUT write and compared byte-wise; identity-tolerance test for `_cmsMAT3isIdentity` with values `1 ± {0, 1/65536, 1/65535-epsilon, 1/65535}`.
6. **mAB/mBA**: profiles with A2B/B2A of each of the 4 layouts, with parametric (types 1-5, 6-8 inverses are negative types) and sampled curves (including 'curv' with 0, 1, N entries, and float-tabulated 3-segment curves), matrix with and without offset, 8 and 16 bit CLUT (`SaveAs8Bits` true/false), CLUT grids with different per-dimension sizes (grid 17,33,9,... in 3-4D); compare written bytes (including alignment padding and directory offsets) and read-back pipelines. Test empty pipeline for A2B (writes OK in C) vs B2A (fails).
7. **Malformed input fuzzing** for each Read: truncated buffers at every byte offset, offsets pointing past the end/inside header, `inputChan` = 0/15/16/17, `CLUTpoints` = 0/1/2/255, precision byte 0/1/2/3, `nEntries` = 0/1/0x7FFF/0x8000, counts huge (ColorantTable 17, NamedColor count 2^31, nDeviceCoords 17, UcrBg counts 2^30, pseq count 2^20). Compare: success/failure equality and, on success, identical objects. (Use libFuzzer/AFL corpus from lcms `fuzzers/` plus mutational fuzzing of tag payloads.) Include an assertion that the Rust implementation never allocates more than ~ input size * const.
8. **Colorant table / named color**: names of length 0, 31, 32 (no NUL), 33+, with non-ASCII bytes and embedded NULs; prefix/suffix of various lengths up to 32; `ColorantCount` 0..16; compare bytes written and objects read.
9. **Profile sequence desc/id**: sequences created via `cmsAllocProfileSequenceDescription`, with each of ICC v2 (`desc` type) and v4 (`mluc`) `self->ICCVersion`, with NULL and non-NULL MLUs, multilingual MLU in v2 (desc only keeps first/one language), attributes with high 32 bits set, technology codes; compare bytes and read-back. Also mixed embedded text types on read ('text', 'desc', 'mluc').
10. **UcrBg**: curves of 0..N entries, descriptions of length 0..100 with NUL boundary; remaining-size accounting edge: tag size exactly equal to fields, size just below; text longer than 32000 -> reject. Compare bytes and objects.
11. **CrdInfo**: all 5 strings present/missing (missing -> write failure in C), long strings, Count such that `Count + 4 > SizeOfTag` by exactly one.
12. **Screening and ViewingConditions**: random f64 (s15.16 representable and not), `nChannels` 0..20 (read clamp to 15), write after read; XYZ round trip.
13. **Dup/Free**: clone equality of each object type (compare via serialise-after-clone with C `cmsDupXXX` + write).
14. End-to-end: run whole-profile open/save/open cycles on lcms `testbed` profiles and compare saved profile bytes and transform output (`cmsDoTransform` 16-bit and float) between C and Rust for default intents.
