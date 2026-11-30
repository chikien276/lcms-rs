# Analysis: cmstypes-a (src/cmstypes.c, lines 1-2122)

Scope: lines 1-2100 extended to whole-function boundary => ends at the closing brace of `Type_LUT8_Read` (line 2122). `Type_LUT8_Write` (2126+) and everything after belongs to cmstypes-b/c.

## 1. Overview and role

`cmstypes.c` implements every ICC *tag type* (the on-disk encoding of a tag payload) as a `cmsTagTypeHandler` = {Signature, ReadPtr, WritePtr, DupPtr, FreePtr, ContextID, ICCVersion}. `cmsio0.c` (`cmsReadTag`/`cmsWriteTag`/`SaveTags`) looks a handler up by type signature (`_cmsGetTagTypeHandler`) and calls `ReadPtr(self, io, &nItems, SizeOfTag)` to produce an opaque `void*` (a `cmsCIEXYZ*`, `cmsMLU*`, `cmsToneCurve*`, `cmsPipeline*`, ...) or `WritePtr(self, io, Ptr, nItems)` to serialize it. `Decide*` functions choose the *written* type signature from ICC version + payload (v2 vs v4 dichotomy).

This slice (part A) contains:
1. Plugin glue for type registration (linked list; being deleted) and the generic `GetHandler` lookup.
2. UTF-16 <-> `wchar_t` I/O helpers (`_cmsReadWCharArray`, `_cmsWriteWCharArray`, surrogate conversion).
3. Generic "position table" read/write helpers (offset/size directory used by later types: ProfileSequenceDesc/Id, Dictionary, MPE).
4. The simple types: XYZ, chromaticity, colorantOrder, uInt8/uInt32/uInt64 arrays, s15Fixed16 array, u16Fixed16 array, signature, text, data, textDescription, curv, para, dateTime, measurement, multiLocalizedUnicode.
5. LUT type selectors (`DecideLUTtypeA2B/B2A`), the lut8 helpers (`Read8bitTables`, `Write8bitTables`, `uipow`) and `Type_LUT8_Read`.

All 90 functions are `static` (file-local). Nothing here is `CMSEXPORT`; the only reachable surface is the handler table (built in the later part of the file, ~line 5950+) and `cmsio0.c`. In Rust the unit boundary is the `TagTypeHandler` trait + `TagValue` enum.

Pipeline position: ICC profile bytes -> `cmsio0` tag directory -> **cmstypes** (decode to XYZ/MLU/curve/pipeline) -> cmsgamma/cmslut/cmsnamed objects -> cmsopt/cmsxform. For output: objects -> cmstypes encode -> cmsio0 `SaveTags`. Byte-exactness of encode matters for profile round trip (and for md5 profile ID `cmsMD5computeID`, which hashes saved bytes).

## 2. Function inventory

Legend: all are `static`. "Dup/Free" quartets collapse into `Clone`/`Drop` in Rust, so counts below are C functions; the Rust function count will be about 55. cx = complexity.

### 2.1 Infrastructure

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| RegisterTypesPlugin | static | 25 | push `Plugin->Handler` on head of per-context linked list; NULL data resets list | simple | Replace with `Registry::register(Box<dyn TagTypeHandler>)` pushing to the FRONT (or searching plugins in reverse) so later registration shadows earlier. Shared for normal types and MPE (`_cmsMemoryClient pos`) -> two registries |
| GetHandler | static | 20 | linear search plugin list, then default list, by signature | simple | `plugins.iter().find(..).or_else(defaults...)`. Defaults = compile-time table (built in cmstypes-b/c part) |
| _cmsWriteWCharArray | static | 33 | write n wchar_t as u16 BE | **complex** | See 4.6: wchar_t==4 branch maps non-BMP and surrogate code points to `'?'` (0x3F) |
| is_surrogate / is_high_surrogate / is_low_surrogate / surrogate_to_utf32 | static inline | 8 | surrogate helpers | simple | `is_surrogate(uc) = uc.wrapping_sub(0xd800) < 2048`; `(high<<10) + low - 0x35fdc00` with u32 wrapping arithmetic |
| convert_utf16_to_utf32 | static inline | 28 | read n u16 units, combine surrogate pairs to 1 wchar | **complex** | Quirks in 4.6: may consume one u16 BEYOND n; invalid pair => FALSE; output shorter than n after pairs |
| _cmsReadWCharArray | static | 28 | read n u16 -> wchar_t array (or skip if Array==NULL) | **complex** | 4-byte path delegates to convert_utf16_to_utf32; NULL array (skip) path reads n u16 |
| ReadPositionTable | static | 50 | read Count (offset,size) pairs, seek+invoke callback per element | simple | Callback becomes closure `FnMut(&mut dyn IoHandler, idx, size) -> bool`. Mind u32 wrap in `ReportedSize - currentPosition` (4.7) |
| WritePositionTable | static | 62 | write placeholder directory, callbacks, then back-patch offsets/sizes | simple | Needs `Seek` on write io (NULL io and memory io support it). Offsets are relative to `BaseOffset` (u32 wrapping sub) |

### 2.2 Scalar and array types

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| Type_XYZ_Read/Write/Dup/Free, DecideXYZtype | static | 45 | XYZType: one `cmsCIEXYZ` as 3x s15Fixed16 (12 B) | simple | `_cmsReadXYZNumber` lives in cmsplugin; DecideXYZtype always returns `cmsSigXYZType`. (`cmsCorbisBrokenXYZtype` #define unused here) |
| Type_Chromaticity_Read/Write/Dup/Free, SaveOneChromaticity | static | 90 | chrm tag: nChans(u16)=3, table(u16), 6 x s15Fixed16 | simple | lcms1-bug recovery `nChans==0 && SizeOfTag==32` (4.2). Read forces `Y=1.0`. Write ignores Y |
| Type_ColorantOrderType_* | static | 65 | up-to-16 colorant indices, 0xFF = end marker | simple | **Write quirk** (4.3) |
| Type_UInt8_*, Type_UInt32_*, Type_UInt64_* | static | 3x55 | arrays; n = SizeOfTag/elemsize (trailing bytes ignored) | simple | `Vec<u8/u32/u64>`; nItems = Vec len. Dup/Free vanish |
| Type_S15Fixed16_* | static | 50 | f64 array from s15Fixed16; n = SizeOfTag/4 | simple | read uses `_cmsRead15Fixed16Number`, write uses `_cmsWrite15Fixed16Number` (rounding in 4.1) |
| Type_U16Fixed16_* | static | 65 | f64 array from u16Fixed16 | simple | `v / 65536.0`; write `floor(x*65536+0.5)` cast to u32 (4.1) |
| Type_Signature_* | static | 35 | single u32 signature | simple | Read leaks on failure in C; nItems left unset on failure |
| Type_Data_* | static | 65 | ICC `data` type: flag u32 + raw bytes in `cmsICCData{len,flag,data[]}` | simple | `struct IccData{flag:u32, data:Vec<u8>}` (len = data.len()). Reject `SizeOfTag<4` and `LenOfData > INT_MAX` |
| Type_DateTime_* | static | 55 | 12-byte dateTimeNumber <-> `struct tm` | simple | Own `DateTime{sec,min,hour,mday,mon,year,wday,yday,isdst}` i32s; reads/writes via cmsplugin `_cmsDecode/EncodeDateTimeNumber` (wday=yday=-1, isdst=0 on decode; no validation) |
| Type_Measurement_* | static | 55 | observer u32, XYZ backing, geometry u32, flare s15F16, illuminant u32 | simple | plain struct `IccMeasurementConditions` |

### 2.3 Text types

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| Type_Text_Read | static | 40 | `text` -> MLU (1 entry, no language) | simple | `SizeOfTag==UINT_MAX` rejected; whole payload used; string terminates at first NUL (via cmsMLUsetASCII/strlen) |
| Type_Text_Write | static | 28 | MLU -> ASCII, written with NUL | simple | `size = cmsMLUgetASCII(NULL..)` (len+1). `size==0` => FALSE |
| Type_Text_Dup/Free, DecideTextType | static | 35 | MLU dup / free; v>=4.0 -> mluc else text | simple | `ICCVersion >= 4.0` f64 compare |
| Type_Text_Description_Read | static | 100 | v2 `desc` -> MLU (ASCII entry + "\xff\xff" unicode entry) | **complex** | Tolerant multi-stage parse with early `Done`/`Error` exits (4.4) |
| Type_Text_Description_Write | static | 92 | MLU -> desc with ASCII+Unicode+ScriptCode + 4-byte alignment | **complex** | Size/alignment arithmetic exact (4.4) |
| Type_Text_Description_Dup/Free, DecideTextDescType | static | 25 | MLU dup/free; v>=4 -> mluc else desc | simple | |
| Type_MLU_Read | static | 92 | multiLocalizedUnicode -> MLU | **complex** | Offset validation + unit scaling between u16 and wchar (4.5); platform-dependent odd-size check |
| Type_MLU_Write | static | 40 | MLU -> mluc | **complex** | Header size + offset arithmetic; `Ptr==NULL` placeholder |
| Type_MLU_Dup/Free | static | 15 | | simple | |

### 2.4 Curves

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| Type_Curve_Read | static | 52 | `curv`: Count 0 => gamma 1.0, 1 => u8Fixed8 gamma, else table16 | simple | Count > 0x7FFF rejected. Uses `cmsBuildParametricToneCurve(1,..)` / `cmsBuildTabulatedToneCurve16(Count, NULL)` then fills `Table16` directly (no smoothing/analysis) |
| Type_Curve_Write | static | 22 | single-gamma (nSegments==1 && Type==1) as 8.8 else table | simple | 8.8 rounding in 4.1 |
| Type_Curve_Dup/Free | static | 15 | `cmsDupToneCurve`/free | simple | `ToneCurve: Clone` |
| DecideCurveType | static | 11 | v4 + 1 segment + 0<Type<=5 => `para`, else `curv` | simple | Note test is `Type < 0` / `Type > 5`, so Type==0 (not valid) falls through to `para` |
| Type_ParametricCurve_Read | static | 32 | `para`: type 0..4, reserved u16, 1/3/4/5/7 s15F16 params | simple | `Type>4` -> error `cmsERROR_UNKNOWN_EXTENSION`, curve built with type Type+1 |
| Type_ParametricCurve_Write | static | 33 | inverse | simple | Writes `Type-1`; errors for multi-segment, inverted (typen<1), typen>5 |
| Type_ParametricCurve_Dup/Free | static | 15 | | simple | |

### 2.5 LUT8 and LUT selectors

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| DecideLUTtypeA2B / DecideLUTtypeB2A | static | 28 | v<4: `Lut->SaveAs8Bits ? lut8 : lut16`; v4: mAB / mBA | simple | needs `Pipeline.save_as_8_bits` flag |
| Read8bitTables | static | 46 | read `nChannels` x 256-byte tables -> tone-curve stage appended to pipeline | **complex** | 8->16 expansion macro; allocation order; stage dups curves (4.1) |
| Write8bitTables | static | 36 | write tables, identity (2-entry 0..65535) shortcut, else require 256 entries and quantize | **complex** | FROM_16_TO_8 rounding; `Tables==NULL` silently writes NOTHING (4.1) |
| uipow | static | 22 | overflow-checked `n * a^b` for CLUT size | **complex** | Conservative overflow rule rejects valid sizes (4.8) |
| Type_LUT8_Read | static | 98 | lut8Type -> Pipeline [Matrix?] [in curves] [CLUT?] [out curves] | **complex** | See 4.8 and sec. 6 |

Totals: 90 C functions, 0 exported.

## 3. Data structures and Rust mapping

### 3.1 Handler / registry
```c
typedef struct _cmsTagTypeLinkedList_st { cmsTagTypeHandler Handler; struct ..* Next; } _cmsTagTypeLinkedList;
// cmsTagTypeHandler = { Signature, ReadPtr, WritePtr, DupPtr, FreePtr, ContextID, ICCVersion }
#define TYPE_HANDLER(t, x)  { (t), READ_FN(x), WRITE_FN(x), DUP_FN(x), FREE_FN(x), NULL, 0 }
#define TYPE_MPE_HANDLER(t, x)  { (t), READ_FN(x), WRITE_FN(x), GenericMPEdup, GenericMPEfree, NULL, 0 }
```
Rust (matching the proposal already in cmsio0.md):
```rust
pub trait TagTypeHandler: Send + Sync {
    fn signature(&self) -> u32;
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32 /*n_items*/), Error>;
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<(), Error>;
    // dup -> TagValue: Clone, free -> Drop. Plugin-defined types use TagValue::Custom(Box<dyn CustomTag>) with dup_box().
}
pub struct HandlerCx<'a> { pub icc_version: f64 /* ICCVersion field copied by cmsio0 */, pub ctx: &'a Context }
```
`self->ContextID` was only used for allocation and `cmsSignalError`; `self->ICCVersion` is consumed by later parts (mpe). Registry: `struct TypeRegistry { plugins: Vec<Box<dyn TagTypeHandler>>, builtins: &'static [..] }`; lookup iterates `plugins.iter().rev()` (head insertion => newest first) then builtins. Two instances: tag types and MPE types.

The `Decide*` function-pointer table (`cmsTagDescriptor.DecideType`) is part of the tag descriptor (later part). Port them as free functions `fn decide_xyz(v: f64, d: &TagValue) -> u32`.

### 3.2 `void*` payloads -> `TagValue` enum (owned; shared with other cmstypes-* units)
| C payload | Rust variant |
|---|---|
| `cmsCIEXYZ*` | `Xyz(CieXyz)` |
| `cmsCIExyYTRIPLE*` | `Chromaticity(CieXyYTriple)` |
| `cmsUInt8Number[cmsMAXCHANNELS=16]` (0xFF fill) | `ColorantOrder([u8; 16])` |
| `cmsUInt8Number*`, n | `UInt8Array(Vec<u8>)` |
| `cmsUInt32Number*`, n | `UInt32Array(Vec<u32>)` |
| `cmsUInt64Number*`, n | `UInt64Array(Vec<u64>)` |
| `cmsFloat64Number*`, n (s15Fixed16 and u16Fixed16 share representation) | `F64Array(Vec<f64>)` |
| `cmsSignature*` | `Signature(u32)` |
| `cmsMLU*` (text, desc, mluc) | `Mlu(Mlu)` (struct defined in cmsnamed; pool `Vec<WChar>`, WChar = i32, entry offsets/lengths in WChar units per cmsnamed.md 3.1) |
| `cmsICCData*` (flexible array member) | `Data(IccData{flag:u32, data:Vec<u8>})` |
| `cmsToneCurve*` | `Curve(ToneCurve)` (cmsgamma unit) |
| `struct tm*` | `DateTime(DateTimeTm)` |
| `cmsICCMeasurementConditions*` | `Measurement(IccMeasurementConditions{observer:u32, backing:CieXyz, geometry:u32, flare:f64, illuminant_type:u32})` |
| `cmsPipeline*` (lut8/16/mAB) | `Pipeline(Pipeline)` (cmslut unit) |
| (later parts) | `ProfileSeq`, `NamedColorList`, `ColorantTable`, `UcrBg`, `Screening`, `ViewingConditions`, `Dict`, `VideoSignal`, `Mhc2`, `Vcgt`, `Stage(Stage)` (MPE) ... |
| plugin | `Custom(Box<dyn CustomTagValue>)` |

`nItems` out-param: for array variants it is `Vec::len()`; for scalars it is 1. Return `(TagValue, nItems)` anyway so cmsio0 can keep `Type_*_Write(nItems)` arguments; the ABI of "returns NULL with *nItems==0" becomes `Err`. NOTE: several C readers return NULL while leaving `*nItems` at a stale value; callers only test the pointer. Treat every failed read as `Err` (no partial result).

`Type_Text_*` payload is an `Mlu` rather than a raw string. This is deliberate in C: tags `cmsSigCopyrightTag` etc. are all MLUs.

### 3.3 Position-table callback
`PositionTableEntryFn(self, io, void* Cargo, n, SizeOfTag)` -> generic `FnMut(&mut dyn IoHandler, u32 index, u32 size) -> Result<(), Error>`; Cargo becomes a closure capture. Directory vectors are `Vec<u32>` (use `try_reserve`/cap by remaining bytes to avoid 4 GiB allocs: see 5).

### 3.4 Error handling
`cmsSignalError(ctx, code, fmt)` -> `Err(Error::{UnknownExtension(String), Range(..), Read, Write, ...})`. Only 5 call sites in this slice:
- Type_ParametricCurve_Read: `cmsERROR_UNKNOWN_EXTENSION` "Unknown parametric curve type '%d'"
- Type_ParametricCurve_Write x2: `UNKNOWN_EXTENSION` ("Multisegment or Inverted parametric curves cannot be written", "Unsupported parametric curve")
- Type_MLU_Read: `UNKNOWN_EXTENSION` "multiLocalizedUnicodeType of len != 12 is not supported."
- Write8bitTables: `cmsERROR_RANGE` "LUT8 needs 256 entries on prelinearization"
Diff tests should compare success/failure only (not strings).

## 4. Numeric fidelity and behavior notes (bit-exactness)

### 4.1 Fixed point and rounding
All helpers below are in cmsplugin.c / lcms2_internal.h (other units) but this slice's output depends on them exactly; the cmstypes port must call the SAME Rust implementations:
```c
cmsS15Fixed16Number _cmsDoubleTo15Fixed16(cmsFloat64Number v) { return ((cmsS15Fixed16Number) floor((v)*65536.0 + 0.5)); }
cmsFloat64Number    _cms15Fixed16toDouble(cmsS15Fixed16Number fix32) { return fix32 / 65536.0; }
cmsFloat64Number    _cms8Fixed8toDouble(cmsUInt16Number fixed8)      { return fixed8 / 256.0; }
cmsUInt16Number     _cmsDoubleTo8Fixed8(cmsFloat64Number val) {
    cmsS15Fixed16Number GammaFixed32 = _cmsDoubleTo15Fixed16(val);
    return  (cmsUInt16Number) ((GammaFixed32 >> 8) & 0xFFFF);      // arithmetic shift of i32, then mask
}
```
- Chromaticity write: `(cmsUInt32Number) _cmsDoubleTo15Fixed16(x)` (i32 bit-reinterpreted as u32 -> `as u32` on the i32).
- U16Fixed16 write: `(cmsUInt32Number) floor(Value[i]*65536.0 + 0.5)` -- direct double->u32 cast. For values in [0, 65535.99998] this is exact. Out of range (negative, >=65536.0) is UB in C (x86-64 gcc/clang typically gives wraparound through a 64-bit cvttsd2si then truncation, ARM saturates). Rust `as u32` saturates. Policy: port must use the in-range semantic; for negatives mimic x86-64 with `(x as i64) as u32`. Document and exclude out-of-range values from differential tests unless the reference machine is pinned.
- Same issue for `_cmsDoubleTo15Fixed16`: double->i32 overflow is UB (x86 gives 0x80000000, Rust saturates). Exclude |v| >= 32768 from differential fuzz or add a deliberate `x86_cvttsd2si32` emulation in cmsplugin port.
- U16Fixed16 read: `(cmsFloat64Number)(v / 65536.0)` where `v` is u32 (so `v/65536.0` is double division; exact).
- Curve single gamma: `SingleGamma = _cms8Fixed8toDouble(raw)` ; written via `_cmsDoubleTo8Fixed8(Segments[0].Params[0])`. Round trip of gamma 2.2 gives 2.19921875.
- `FROM_8_TO_16(rgb) (cmsUInt16Number)((((cmsUInt16Number)(rgb)) << 8)|(rgb))` => v*257.
- `FROM_16_TO_8(rgb) (cmsUInt8Number)((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)` (u32 arithmetic; max 65535*65281+8388608 = 4_286_...< 2^32, no wrap). Port as `(((v as u32) * 65281 + 8388608) >> 24) as u8`.
- Write8bitTables identity shortcut: only if `nEntries == 2 && Table16[0] == 0 && Table16[1] == 65535`; writes bytes 0..=255. Otherwise requires `nEntries == 256` exactly and writes `FROM_16_TO_8(Table16[j])`; any other size => `cmsERROR_RANGE`, FALSE. **If `Tables == NULL` the loop body is skipped and nothing is written at all for that channel; function returns TRUE.** Callers in later part rely on never passing NULL for non-empty tables; port should preserve (write nothing) but see cmstypes-b for the caller guard.
- Read8bitTables: after building all `nChannels` tables (allocated up front, 256 entries each), for each channel one `io->Read(io, Temp, 256, 1) != 1` read; `Table16[j] = FROM_8_TO_16(Temp[j])`. `cmsStageAllocToneCurves(ContextID, n, Tables)` duplicates the curves, then originals are freed. (Check that port's `ToneCurve` constructor from raw table16 does not run the same post-processing differently than `cmsBuildTabulatedToneCurve16(…, NULL)` + in-place fill: in C `Table16` is filled AFTER construction so no segment-fit/`InterpParams` rebuild occurs on the data written; InterpParams are bound to the Table16 pointer. Rust: construct the curve with a final table in one step, which must give identical `nEntries`, `Table16` and a default interpolator over them.)

### 4.2 Chromaticity read
```c
if (!_cmsReadUInt16Number(io, &nChans)) goto Error;
// Let's recover from a bug introduced in early versions of lcms1
if (nChans == 0 && SizeOfTag == 32) {
    if (!_cmsReadUInt16Number(io, NULL)) goto Error;
    if (!_cmsReadUInt16Number(io, &nChans)) goto Error;
}
if (nChans != 3) goto Error;
if (!_cmsReadUInt16Number(io, &Table)) goto Error;   // value ignored
... 6 x _cmsRead15Fixed16Number; Red.Y = Green.Y = Blue.Y = 1.0
```
Chromaticity write: nChans=3, Table=0 (u16 each), then x,y pairs through `SaveOneChromaticity`; total 4+24 = 28 bytes.

### 4.3 ColorantOrder
Read: `Count` (u32) > `cmsMAXCHANNELS`(16) => fail; buffer is 16 bytes pre-filled with `0xFF`; reads `Count` raw bytes into the front (short read => fail).
Write quirk:
```c
for (Count=i=0; i < cmsMAXCHANNELS; i++) { if (ColorantOrder[i] != 0xFF) Count++; }
_cmsWriteUInt32Number(io, Count);
sz = Count * sizeof(cmsUInt8Number);
io->Write(io, sz, ColorantOrder)      // writes the FIRST Count bytes, not the non-FF bytes
```
Identical when 0xFF entries are only trailing (always true for data produced by Read). Reproduce literally (count non-0xFF then write first `Count` bytes) so that holes produce identical bytes.

### 4.4 Text description
Read: reads u32 AsciiCount (`> 0x7ffff` => NULL); `SizeOfTag -= 4`; `SizeOfTag < AsciiCount` => NULL; MLU created with 2 entries; ASCII (`AsciiCount` bytes, NUL appended; MLU set with `cmsNoLanguage`/`cmsNoCountry` -> `strlen` semantics so embedded NUL truncates). Then, TOLERANT section (all `goto Done` => success with ASCII only, `*nItems = 1`):
- `SizeOfTag < 8` => Done; read UnicodeCode u32 (ignored), UnicodeCount u32; `SizeOfTag -= 8`
- `UnicodeCount == 0 || > 0x7ffff || SizeOfTag < UnicodeCount*2` => Done
- read UnicodeCount UTF-16 units through `_cmsReadWCharArray` into a zeroed (UnicodeCount+1) buffer; failure => Done; set `UnicodeString[UnicodeCount]=0`; `cmsMLUsetWide(mlu, cmsV2Unicode("\xff\xff"), cmsV2Unicode, UnicodeString)`; failure => Done. NOTE the wide string passed to setWide is NUL-terminated by `wcslen` semantics so embedded NUL truncates and surrogate pairs shorten.
- `SizeOfTag -= UnicodeCount*2`; if `SizeOfTag >= 2+1+67` read ScriptCode u16, count u8 (failure => Done), then loop 67 times `io->Read(io, &Dummy, 1, 1)`; ANY failure => `goto Error` (whole tag fails, returns NULL). Dummy is declared `cmsUInt16Number` but only 1 byte is read; harmless.
Callers are also embedded-type readers (ProfileSequenceDesc) so the stream position after Read must be: ASCII+8+2*UnicodeCount+(70 if script present). Port must not "helpfully" seek to the end of tag.

Write (alignment and sizes, all u32):
```c
len = cmsMLUgetASCII(mlu, cmsNoLanguage, cmsNoCountry, NULL, 0);     // chars+1, or 0 if no entry
if (len <= 0) { Text = ""; Wide = L""; }
else { Text = calloc(len); Wide = calloc(len, wchar); cmsMLUgetASCII(..Text, len*sizeof(char)); cmsMLUgetWide(mlu, cmsV2Unicode, cmsV2Unicode, Wide, len*sizeof(wchar_t)); }
len_text = (cmsUInt32Number) strlen(Text) + 1;                // strlen! truncates at embedded NUL
len_tag_requirement = (8+4+len_text+4+4+2*len_text+2+1+67);
len_aligned = _cmsALIGNLONG(len_tag_requirement);             // (x + 3) & ~3
write u32 len_text; write len_text bytes of Text (incl NUL);
write u32 0 (ucLanguageCode); write u32 len_text; _cmsWriteWCharArray(io, len_text, Wide);
write u16 0; write u8 0; write 67 zero bytes;
if (len_aligned > len_tag_requirement) write (len_aligned - len_tag_requirement) zero bytes;
```
Pitfalls: (a) `Wide` comes from `cmsMLUgetWide` with the v2-unicode language (falls back through `_cmsMLUgetWide` language matching, see cmsnamed), buffer of `len` wchars. If the MLU holds a different wide string than the ASCII one (e.g. ASCII clipped), `Wide` only has `len` wchars of which the last may not be NUL; `_cmsWriteWCharArray(len_text)` reads `len_text <= len` entries. Write exactly `len_text` wchars from `Wide` (padding with 0 if Wide shorter). (b) The 8 in `len_tag_requirement` accounts for the 8-byte type base header written by the caller; the alignment pad is computed including it. (c) For zero-length `len` the `L""` buffer has exactly one wchar. Output sizes for ASCII "ABC": len_text=4; req = 8+4+4+4+4+8+2+1+67 = 102 -> aligned 104 -> 2 pad bytes.

### 4.5 MLU read/write (unit scaling is the hard part)
C code is written in bytes of `wchar_t`; the Rust MLU stores `Vec<WChar>` (WChar=i32) with `start/len` in wchar units (per cmsnamed.md). Derive:
```c
// read
SizeOfHeader = 12 * Count + sizeof(_cmsTagBase);          // _cmsTagBase = {sig u32, reserved u32}= 8
Offset & 1  -> Error                                        // must be even
Offset < SizeOfHeader + 8 -> Error
((Offset + Len) < Len) || ((Offset + Len) > SizeOfTag + 8) -> Error    // u32 wrap checks
BeginOfThisString = Offset - SizeOfHeader - 8;               // bytes into the UTF-16 block
mlu->Entries[i].Len  = (Len * sizeof(wchar_t)) / sizeof(cmsUInt16Number);        // wchar bytes
mlu->Entries[i].StrW = (BeginOfThisString * sizeof(wchar_t)) / sizeof(cmsUInt16Number);
EndOfThisString = BeginOfThisString + Len;  LargestPosition = max(...)
SizeOfTag   = (LargestPosition * sizeof(wchar_t)) / sizeof(cmsUInt16Number);     // bytes of wchar pool
if (SizeOfTag == 0) Block = NULL; else { if (SizeOfTag & 1) goto Error;
   Block = calloc(1, SizeOfTag);  NumOfWchar = SizeOfTag / sizeof(wchar_t);  _cmsReadWCharArray(io, NumOfWchar, Block) }
mlu->PoolSize = mlu->PoolUsed = SizeOfTag;
```
With `sizeof(wchar_t)==4` (reference): Entries.Len(bytes)=2*Len; in WChar units = `Len/2` (floor); StrW units = `BeginOfThisString/2` (floor); pool bytes = 2*LargestPosition so pool wchars = LargestPosition/2 for even LargestPosition. NumOfWchar = `(2*LargestPosition)/4 = floor(LargestPosition/2)` -- it reads that many UTF-16 UNITS (not bytes). Hmm: `LargestPosition` counts BYTES of UTF-16 so reading LargestPosition/2 units is exactly the number of bytes present. Good. If LargestPosition is odd (odd Len), the final byte is never read: floor.
- **Platform-dependence**: the `if (SizeOfTag & 1) goto Error` check cannot trigger when sizeof(wchar_t)==4 (SizeOfTag is a multiple of 2*...). With wchar 2 bytes it triggers for odd LargestPosition. Port must follow 4-byte semantics: NEVER error on odd LargestPosition.
- `Count`: `cmsMLUalloc(Count)` allocates `Count` entries (0 -> 2). `mlu->UsedEntries = Count` set before the loop; failing mid loop frees. Hostile Count up to 2^32 -> C tries a 16*Count byte calloc. Rust: bound `Count` against remaining io bytes (`Count*12 <= ReportedSize - pos`, u64 math) before allocating; failure outcome identical (read error).
- `RecLen != 12` => error `UNKNOWN_EXTENSION`.
- Surrogates: after UTF-16 -> UTF-32 combining (convert_utf16_to_utf32) a valid pair yields ONE wchar yet entry offsets/lengths were computed assuming one wchar per u16. For strings with astral chars the pool is shifted and zero-padded at the end (calloc'd). Bit-for-bit behaviour = replicate `convert_utf16_to_utf32` exactly and keep entry offsets as computed. (Whole read fails on an unpaired/invalid surrogate.)
Write:
```c
HeaderSize = 12 * mlu->UsedEntries + sizeof(_cmsTagBase);
Len    = (mlu->Entries[i].Len * sizeof(cmsUInt16Number)) / sizeof(wchar_t);            // wchar bytes -> utf16 bytes = Len_chars*2
Offset = (mlu->Entries[i].StrW * sizeof(cmsUInt16Number)) / sizeof(wchar_t) + HeaderSize + 8;
write Language u16, Country u16, Len u32, Offset u32;
_cmsWriteWCharArray(io, mlu->PoolUsed / sizeof(wchar_t), (wchar_t*) mlu->MemPool)
```
In WChar units: `Len = len_chars * 2`, `Offset = start_chars * 2 + HeaderSize + 8`, pool wchars written = `pool_used_bytes / 4`. Make sure the cmsnamed MLU exposes `pool_used` in wchars; the odd half-wchar case from reading (PoolUsed in bytes could be 2 mod 4) is lost: floor. `Ptr == NULL` writes {count 0, reclen 12}; in Rust use `TagValue` Option or a dedicated empty-MLU path.
Entries with Offset>u32: `start*2` wrapping not a practical concern.

### 4.6 UTF-16 helpers (sizeof(wchar_t)==4 branch)
```c
// write: cmsUInt16Number out
if ((v & ~0xFFFFu) == 0 && !(v >= 0xD800 && v <= 0xDFFF)) out = (u16) v; else out = '?';   // v is wchar_t (signed int) promoted; negative => '?'
```
Note: for signed 32-bit wchar_t, `v & ~0xFFFFu` converts v to unsigned; v<0 sets high bits -> '?'. `v >= 0xD800 && v <= 0xDFFF` compares signed. Surrogate wchars written as '?'. NOTE this means non-BMP chars and surrogates are LOSSY ('?') on write -- do not "improve" to emit surrogate pairs.
```c
is_surrogate(uc)      = (uc - 0xd800u) < 2048u        // uc is u16 promoted to u32; 0xD800..=0xDFFF
is_high_surrogate(uc) = (uc & 0xfffffc00) == 0xd800
is_low_surrogate(uc)  = (uc & 0xfffffc00) == 0xdc00
surrogate_to_utf32(high, low) = (high << 10) + low - 0x35fdc00
convert_utf16_to_utf32: while (n > 0) { read uc; n--; if (!is_surrogate(uc)) *out++ = uc;
   else { read low; n--;  if (is_high(uc) && is_low(low)) *out++ = to_utf32(uc, low); else return FALSE; } }
```
Behaviours to replicate: (i) `n` is `cmsInt32Number` (param is cast from u32; `n >= 2^31` becomes negative => loop does nothing & returns TRUE -- unreachable in practice because of size caps); (ii) if the LAST requested unit is a surrogate the code reads ONE EXTRA u16 (consumes it from the stream) and n goes to -1; (iii) a lone low surrogate or lone high without low returns FALSE (consumed bytes stay consumed); (iv) number of output wchars <= n, remaining Array slots untouched (callers pre-zero them: `_cmsMallocZero` in TextDesc, `_cmsCalloc` in MLU).
`_cmsReadWCharArray(io, n, NULL)` on 4-byte wchar goes through the generic loop and just skips n u16 values (no surrogate validation).

### 4.7 Position tables
```c
currentPosition = io->Tell(io);
if (((io->ReportedSize - currentPosition) / (2 * sizeof(cmsUInt32Number))) < Count) return FALSE;   // u32 wrap if currentPosition > ReportedSize
...
ElementOffsets[i] += BaseOffset;          // u32 wrapping
io->Seek(io, ElementOffsets[i]) ; ElementFn(self, io, Cargo, i, ElementSizes[i])
```
Note ReadPositionTable restores no position afterward (stream is left wherever the last callback ended). ReportedSize is 0 for memory handler opened in write mode, so ReadPositionTable on such an io fails for Count>0 (that case never arises in practice). Use `wrapping_sub` to mimic; if the Rust `IoHandler` exposes `reported_size()`, port identical.
WritePositionTable: directory written as zero pairs first, `ElementOffsets[i] = Before - BaseOffset` (u32 wrapping), `ElementSizes[i] = Tell - Before`; after all elements, Seek back to DirectoryPos, write real directory, Seek to CurrentPos. The NULL io handler's Seek/Tell must support this (it does) so that size computation passes produce the same sizes as real writes. SizeOfTag is passed through unchanged to each element writer.

### 4.8 LUT8 read and uipow
```c
static cmsUInt32Number uipow(cmsUInt32Number n, cmsUInt32Number a, cmsUInt32Number b)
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
Semantics to keep EXACTLY: the post-multiply test `rv > UINT_MAX / a` is conservative: it rejects any intermediate/final power `a^k` with `a^k > floor(UINT_MAX/a)` even though it still fits in u32 (e.g. a=17,b=7: 17^7=410,338,673 > 252,645,135 => returns 0xFFFFFFFF). Also `b==0` => `n`. Result `0xFFFFFFFF` is the error sentinel (a legitimately large size equal to u32::MAX is indistinguishable). Final `rc = rv * n` wraps; check `rv != rc / n`. Port with `wrapping_mul` and the identical conditions; do NOT replace with `checked_pow`.

`Type_LUT8_Read` sequence (order matters for stream consumption and for stage order):
1. u8 InputChannels, u8 OutputChannels, u8 CLUTpoints; `CLUTpoints == 1` => fail; skip 1 pad byte. `Input/Output == 0 || > 16` => fail. (CLUTpoints can be 0 => no CLUT, or 2..255.)
2. `cmsPipelineAlloc(In, Out)`.
3. Read 9 s15Fixed16 -> `Matrix[3*3]` (f64, row-major, file order e00..e22).
4. If `InputChannels == 3 && !_cmsMAT3isIdentity(Matrix)` => insert matrix stage 3x3 (no offset) at BEGIN. Identity test is `fabs(b-a) < 1.0/65535.0` per element, so tiny deviations are treated as identity and DROPPED (matrix not inserted).
5. `Read8bitTables(In)` -> tone curve stage at END.
6. `nTabSize = uipow(OutputChannels, CLUTpoints, InputChannels)`; `== 0xFFFFFFFF` => fail; `> 0` => read `nTabSize` bytes in one `io->Read(Temp, nTabSize, 1)`; expand each `FROM_8_TO_16`; `cmsStageAllocCLut16bit(CLUTpoints, In, Out, T)` (which itself fails for >8 input dims or grid overflows; propagate failure). Note nTabSize>0 even for CLUTpoints==0? No: `a==0` => 0 => no CLUT stage.
7. `Read8bitTables(Out)`.
Unconsumed bytes at the end of the tag are ignored. 8-bit CLUT data are NOT rescaled to v4 PCS here (comment is aspirational).
Memory safety: nTabSize can be ~4 GB; Rust must verify `nTabSize <= remaining bytes` (or let the memory io fail) BEFORE allocating the Vec to avoid OOM on wasm32. Outcome (error) is identical.

### 4.9 DecideXXX
`ICCVersion >= 4.0` is a plain f64 compare; the profile's version is stored as f64 (e.g. 4.4 from header). `DecideCurveType`: `Type < 0` or `> 5` => curv. `DecideLUTtypeA2B/B2A`: v>=4 => `cmsSigLutAtoBType`/`cmsSigLutBtoAType`; v<4 => lut8 if `Lut->SaveAs8Bits` else lut16.

### 4.10 Parametric curve I/O
Read: `Type` u16, reserved u16 skipped; `Type > 4` => error; params `ParamsByType[]={1,3,4,5,7}`, each s15Fixed16 -> f64; builds `cmsBuildParametricToneCurve(Type+1, Params)` (internal type numbers 1..5). `*nItems=1` even if build returned NULL (caller checks pointer). Write: `typen = Segments[0].Type` is read BEFORE the nSegments check; `nSegments>1 || typen<1` => error; `typen>5` => error; params count `{0,1,3,4,5,7}[typen]`; written `Type-1` as u16. Params written via `_cmsWrite15Fixed16Number(Params[i])`, i.e. rounded to 1/65536 (lossy; round trip of e.g. 2.4 => 2.39999 (157286/65536)).

### 4.11 Other bits
- `Type_Curve_Read` default branch: `Count > 0x7FFF` => NULL; table of `Count` entries read as u16 BE directly into `Table16`; `cmsBuildTabulatedToneCurve16(ctx, Count, NULL)` creates a curve with NO segment info (`nSegments==0`), which affects `Type_Curve_Write` (`nSegments==1` test fails, so writes `nEntries` + table) and `DecideCurveType` (nSegments != 1 => `curv`).
- `Type_Curve_Write` single-gamma condition: `nSegments == 1 && Segments[0].Type == 1`. For Type==1 curves built with ICC `para` type 0 (Y=X^g) from curv Count==1 or Count==0 (gamma 1.0 => Count=1 on write with value 0x0100).
- Text (`text` type): Read allocates SizeOfTag+1 bytes; `SizeOfTag` is the tag payload size (cmsio0 computes `TagSize - 8`). Write writes `strlen+1` bytes.
- Dup functions: `Type_Text_Dup` etc. use `cmsMLUdup`; `Type_DateTime_Dup` copies `sizeof(struct tm)`; all become `Clone`.
- `Type_Signature_Read` and `Type_Measurement_Read`/`Type_DateTime_Read` can leak on failure and leave nItems untouched; not reproduced.

## 5. wasm32 / no_std concerns

- **wchar_t**: the source is parameterized on `sizeof(wchar_t)`. Fix at 4 bytes, signed (WChar=i32); delete the 2-byte branches (matches reference Linux/macOS/emscripten build). The u16 I/O boundary is `_cmsRead/WriteWCharArray` only.
- **`struct tm`**: replace with own `DateTimeTm` (no libc). Decode: `mon = month-1`, `year = year-1900`, `wday=yday=-1`, `isdst=0`, using i32 from u16 (no range validation). `struct tm` is also used by the profile header (`Created`) and `cmsGetHeaderCreationDateTime`; one shared type.
- **Allocation**: `_cmsMalloc/_cmsCalloc/_cmsDupMem/_cmsFree/_cmsMallocZero` vanish (Vec). `Calloc(n, size)` overflow checks vanish but UNTRUSTED sizes (UInt8/32/64 `SizeOfTag/…`, Data `LenOfData`, MLU `Count`, ReadPositionTable `Count`, LUT8 `nTabSize`, Text `SizeOfTag+1`) can still demand multi-GB allocations in 32-bit wasm: cap by `SizeOfTag`/`io.reported_size()` and use `try_reserve_exact`; map failure to `Err`.
- **Reads that bypass helpers**: `io->Read(io, &timestamp, sizeof(cmsDateTimeNumber), 1)`, `io->Read(buf, 1, Count)` etc. map to `io.read(&mut buf) -> bool` returning exact-length success (cmsio0 `Read(size,count)` returns count of items; full or nothing semantic for memory io).
- **Endianness**: all multi-byte values through `_cmsRead*/_cmsWrite*` helpers = big-endian (`from_be_bytes`); wasm32 is little-endian so no conditional; remove `_cmsAdjustEndianess*`. The `cmsDateTimeNumber` is read raw (6 x BE u16) - parse explicitly instead of memcpy to a struct.
- **Time/threads/files/SIMD**: none in this slice. `cmsSignalError`/`wchar_t`/`struct tm`/`printf %d` formatting (error strings only) are the only libc coupling. Floating point: only `floor` (f64::floor needs `libm`/`core` in no_std: `f64::floor` is NOT in core before Rust 1.85? Use `libm::floor` or `core::f64::math` if stable; wasm32 has native `f64.floor`) -- put in a single `fixed_point` helper in the shared crate.
- **Statics**: none mutated at runtime (`ParamsByType` are constants). Plugin registries live in the context object (already planned).
- **Recursion/stack**: none.

## 6. Proposed port units

| unit | functions | complexity | depends on | est C LOC |
|---|---|---|---|---|
| cmstypes_a_core | `TagTypeHandler` trait + `TypeRegistry` (RegisterTypesPlugin, GetHandler), `TagValue` enum skeleton (this slice's variants), `HandlerCx`; `_cmsReadWCharArray`, `_cmsWriteWCharArray`, `is_surrogate`/`is_high_surrogate`/`is_low_surrogate`/`surrogate_to_utf32`, `convert_utf16_to_utf32`; `ReadPositionTable`, `WritePositionTable` | **complex** (design-critical API; UTF-16 quirks, io position semantics) | cmsio0 IoHandler, cmsplugin read/write helpers, Error type | 270 |
| cmstypes_a_scalars | XYZ(+Decide), Chromaticity(+SaveOne), ColorantOrderType, UInt8, UInt32, UInt64, S15Fixed16, U16Fixed16, Signature, Data, DateTime, Measurement (R/W/Dup/Free each) | simple | core, cmsplugin helpers (`_cmsReadXYZNumber`, `_cmsRead15Fixed16Number`, `_cmsDoubleTo15Fixed16`, `_cmsDecode/EncodeDateTimeNumber`) | 560 |
| cmstypes_a_text | Text (R/W/Dup/Free, DecideTextType), Text_Description (R/W/Dup/Free, DecideTextDescType), MLU (R/W/Dup/Free) | **complex** (size/alignment arithmetic, wchar scaling, tolerant parser) | core (wchar helpers), cmsnamed Mlu API (`cmsMLUalloc/setASCII/setWide/getASCII/getWide/dup`), `_cmsALIGNLONG` | 450 |
| cmstypes_a_curves | Curve (R/W/Dup/Free), DecideCurveType, ParametricCurve (R/W/Dup/Free) | simple (8.8/15.16 helpers do the numerics) | core, cmsgamma (`cmsBuildParametricToneCurve`, `cmsBuildTabulatedToneCurve16`, `cmsDupToneCurve`, `_cmsDoubleTo8Fixed8`, `_cms8Fixed8toDouble`) | 220 |
| cmstypes_a_lut8 | DecideLUTtypeA2B, DecideLUTtypeB2A, Read8bitTables, Write8bitTables, uipow, Type_LUT8_Read | **complex** (uipow rule, FROM_16_TO_8, stage assembly) | core, cmslut (`Pipeline`, `Stage::tone_curves`, `matrix`, `clut16`, `_cmsMAT3isIdentity`), cmsgamma | 300 |

Ordering: core -> {scalars, curves, text, lut8}. `cmstypes_a_text` and `cmstypes_a_lut8` can proceed in parallel once the cmsnamed/cmslut APIs exist (they only need signatures). Later parts (cmstypes-b/c: LUT16, mAB/mBA, named colors, profile sequence, dictionary, MPE, vcgt, MHC2, handler table + tag descriptor table) consume `ReadPositionTable`/`WritePositionTable`, `_cms{Read,Write}WCharArray`, `Read8bitTables`/`Write8bitTables` (LUT8 write is in part b), `uipow` (LUT16 read too) and the `TagValue`/handler trait: those items must be `pub(crate)`.

## 7. Suggested differential tests

Harness: build the C library with a thin test shim `#include "cmstypes.c"`-style (or a debug-only export) to call static handlers directly with a memory `cmsIOHANDLER`, plus public-API round trips (`cmsWriteTag` -> `cmsSaveProfileToMem` -> `cmsReadTag`). Compare (a) success/failure, (b) decoded value (f64 bits, via `to_bits`), (c) serialized bytes, (d) final `io->Tell`.

1. **Reader fuzz, per type**: for each signature (XYZ, chrm, clro, ui08, ui32, ui64, sf32, uf32, sig, text, data, desc, curv, para, dtim, meas, mluc, mft1) random byte strings of random `SizeOfTag` (including 0, 1, 3, 4, 5, 31, 32, 33, 0x7ffff+) with the memory io `ReportedSize=len`; compare accept/reject, value and stream position after read.
2. **Round trip write**: random values -> write via NULL io (size) and memory io (bytes); compare byte-for-byte incl. size equality between NULL and memory pass. Include chromaticity values at +-0.5/65536 boundaries (floor(x+0.5) rounding ties), negative XYZ, s15Fixed16 extremes (+-32767.99998), u16Fixed16 up to 65535.99998 (exclude out-of-range as in 4.1), gamma values for 8.8 (e.g. 2.2, 1.0, 0.0039, 255.99), `para` types 0..4 with random params, v2/v4 `Decide*` for ICCVersion in {2.1, 3.9999, 4.0, 4.4}.
3. **ColorantOrder**: arrays with holes (`01 FF 02 ...`) to check the "count non-FF but write first Count bytes" quirk; Count 0..17 on read.
4. **chrm recovery**: `nChans==0 && SizeOfTag==32` vs 31/33.
5. **Text/desc/MLU**: ASCII with high bytes (>=0x80 sign-extension -> '?' mapping), embedded NULs, empty string, lengths 0..9 (alignment pad = 0..3 bytes), Unicode with BMP, astral (surrogate pairs), lone surrogates, odd Len/Offset fields, Count=0/1/many, RecLen!=12, Offset<header, Offset+Len wrap, Offset+Len == SizeOfTag+8 boundary, truncated tag. Compare parsed MLU via `cmsMLUgetWide/ASCII/UTF8` for several language/country pairs, and re-serialization bytes. Specific case: desc with ASCII count but missing Unicode part; with script part truncated by 1..70 bytes (Done vs Error); stream position after read for embedded use (ProfileSequenceDesc).
6. **UTF-16 helper unit test**: `convert_utf16_to_utf32` on sequences ending in a high surrogate (extra-read quirk), lone low, high+non-low, n=0.
7. **Position tables**: Count 0/1/N, offsets pointing backwards/overlapping/beyond end, `ReportedSize < Tell` wrap, shared offsets; write with callbacks of varying sizes: compare directory bytes and final positions; run through NULL io then memory io.
8. **LUT8 read**: structured generator: In/Out in 0..17 incl. 3-in with near-identity matrices (diff < 1/65535 and just above), CLUTpoints in {0,1,2,3,17,33,255}, truncated inputs at every section boundary; compare pipeline by evaluating `cmsPipelineEvalFloat`/`Eval16` on a grid (needs cmslut/cmsintrp ports) and also stage list shape. `uipow` exhaustive-ish: n in 0..255, a in 0..255, b in 0..16 comparing to C including the conservative-rejection cases (17^7 etc.).
9. **Write8bitTables**: curves with nEntries in {2 (identity and non-identity), 256, 257, 1024}; all 65536 u16 values for `FROM_16_TO_8` vs C; verify error on non-256 and silent skip on NULL.
10. **Curves**: `curv` Count 0, 1, 2, 0x7FFF, 0x8000; para types 0..5 + invalid; segmented/inverted curves into Curve_Write/ParametricCurve_Write error paths; DecideCurveType over all `Segments[0].Type` in -6..8.
11. **DateTime**: all-zero, month 0/13, year 1900-boundary, 65535 fields: compare struct fields and re-encoded bytes.
12. **Registry**: register two plugin handlers for the same signature, check the newer wins, and that builtins are shadowed; MPE registry independent.
