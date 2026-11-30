# cmspack-b: src/cmspack.c, second half (Pack* output formatters, half-float, stock tables, formatter registry)

Scope: from `Pack4BytesReverse` (C line 2032, the function straddling line 2040) to EOF (line 4076).
Pack4Bytes (2015) and everything earlier (Unroll*, Pack6*, PackChunky*/PackPlanar*, macros) belong to cmspack-a, except the macros/helpers listed in section 3 that both halves need.
~69 top-level functions in scope, ~2050 C lines.

## 1. Overview and role

cmspack.c converts between user pixel buffers and the pipeline's internal pixel representation.
- Input formatters ("Unroll*") read a pixel from user memory into `wIn[]` (u16 or f32). (First half, plus `UnrollHalfTo16`/`UnrollHalfToFloat` here.)
- Output formatters ("Pack*") take `wOut[]` (u16 or f32) and write one pixel into user memory, returning the advanced pointer. All Pack functions in scope have signature `fn(info:&_cmsTRANSFORM, w:&[u16|f32], out:*u8, stride:u32) -> *u8`.
- The 32-bit format descriptor (`dwInput`/`OutputFormat`, bit-fields FLOAT/COLORSPACE/PLANAR/FLAVOR/SWAPFIRST/DOSWAP/ENDIAN16/EXTRA/CHANNELS/BYTES/OPTIMIZED/PREMUL) selects a formatter by table lookup: `(fmt & ~mask) == type`, first match wins, in table order (order matters: specific before generic).
- Two stock tables each for input and output: 16-bit (`cmsFormatters16`) and float (`cmsFormattersFloat`). Both are selected via `_cmsGetStockInput/OutputFormatter`, wrapped by `_cmsGetFormatter`, which first consults plugin-registered factories (linked list in per-context chunk).
- Called per pixel from the transform drivers (cmsxform.c: `PrecalculatedXFORM`, `CachedXFORM`, float variants, and fast_float/threaded plugins through `_cmsGetFormatter`/`cmsFormatterForColorspaceOfProfile`).
- Tail: two tiny format predicates and two public helpers that synthesize a format descriptor from a profile.

Hot path: the Pack functions run per pixel; the Rust design should make selection once (at transform creation) and monomorphize/dispatch cheaply per pixel (see section 3).

## 2. Function inventory

All `static` unless marked. "info" = `_cmsTRANSFORM*` (only `OutputFormat`/`InputFormat` fields are read in this scope). C lines approximate (incl. blank lines/unused-param noise, ~16 lines for trivial ones).

### 2.1 Fixed-layout 16-bit-source packers (trivial, mechanical)

| name | static/exported | C lines | purpose | cmplx | porting notes |
|---|---|---|---|---|---|
| Pack4BytesReverse | static | 2032 (16) | 4 ch u8, each `0xff - FROM_16_TO_8(w)` | simple | u8 arithmetic: `0xFF - x` cannot overflow |
| Pack4BytesSwapFirst | static | 2050 (16) | out = [w3,w0,w1,w2] as u8 | simple | |
| Pack4BytesSwap | static | 2068 (16) | ABGR order [w3,w2,w1,w0] | simple | |
| Pack4BytesSwapSwapFirst | static | 2085 (16) | [w2,w1,w0,w3] | simple | |
| Pack4Words | static | 2102 (20) | 4x u16 native-endian | simple | native-endian write via `to_ne_bytes` (wasm = LE); NOT aligned in general |
| Pack4WordsReverse | static | 2123 (20) | `0xffff - w` each | simple | |
| Pack4WordsSwap | static | 2145 (20) | reversed order | simple | |
| Pack4WordsBigEndian | static | 2167 (20) | `CHANGE_ENDIAN` (byte swap) each | simple | `u16::swap_bytes` |
| PackLabV2_8 | static | 2189 (15) | 3 ch, `FROM_16_TO_8(FomLabV4ToLabV2(w))` | simple | uses helper `FomLabV4ToLabV2` (sec 4) |
| PackALabV2_8 | static | 2205 (16) | same, but skips 1 leading byte (alpha first) | simple | leaves skipped byte untouched |
| PackLabV2_16 | static | 2222 (18) | 3x u16 `FomLabV4ToLabV2(w)` native-endian | simple | |
| Pack3Bytes | static | 2241 (15) | 3 u8 via FROM_16_TO_8 | simple | |
| Pack3BytesOptimized | static | 2257 (15) | 3 u8 via `w & 0xFF` (no rescale) | simple | for OPTIMIZED_SH formats where pipeline already outputs 8-bit-in-low-byte |
| Pack3BytesSwap | static | 2273 (15) | reversed | simple | |
| Pack3BytesSwapOptimized | static | 2289 (16) | reversed, `& 0xFF` | simple | |
| Pack3Words | static | 2306 (18) | 3x u16 | simple | |
| Pack3WordsSwap | static | 2325 (18) | reversed | simple | |
| Pack3WordsBigEndian | static | 2344 (18) | byte-swapped | simple | |
| Pack3BytesAndSkip1 | static | 2363 (16) | RGB + 1 pad byte after (untouched) | simple | |
| Pack3BytesAndSkip1Optimized | static | 2380 (16) | same, `& 0xFF` | simple | |
| Pack3BytesAndSkip1SwapFirst | static | 2398 (16) | pad byte first, then RGB | simple | |
| Pack3BytesAndSkip1SwapFirstOptimized | static | 2415 (16) | same, `& 0xFF` | simple | |
| Pack3BytesAndSkip1Swap | static | 2432 (16) | pad first, then B,G,R | simple | |
| Pack3BytesAndSkip1SwapOptimized | static | 2449 (17) | same, `& 0xFF` | simple | |
| Pack3BytesAndSkip1SwapSwapFirst | static | 2467 (16) | B,G,R then pad | simple | |
| Pack3BytesAndSkip1SwapSwapFirstOptimized | static | 2484 (16) | same, `& 0xFF` | simple | |
| Pack3WordsAndSkip1 | static | 2501 (20) | RGB16 then 2-byte gap | simple | |
| Pack3WordsAndSkip1Swap | static | 2521 (21) | gap, then B,G,R | simple | |
| Pack3WordsAndSkip1SwapFirst | static | 2542 (21) | gap, then R,G,B | simple | |
| Pack3WordsAndSkip1SwapSwapFirst | static | 2563 (21) | B,G,R then gap | simple | |
| Pack1Byte | static | 2585 (15) | 1 u8 | simple | |
| Pack1ByteReversed | static | 2600 (15) | `FROM_16_TO_8(0xffff - w)` | simple | reverse applied in 16-bit domain (differs from Pack4BytesReverse which reverses in 8-bit domain!) |
| Pack1ByteSkip1 | static | 2615 (16) | u8 then skip 1 | simple | |
| Pack1ByteSkip1SwapFirst | static | 2631 (15) | skip 1 then u8 | simple | |
| Pack1Word | static | 2646 (15) | u16 | simple | |
| Pack1WordReversed | static | 2662 (15) | `0xffff - w` | simple | |
| Pack1WordBigEndian | static | 2677 (15) | byte swap | simple | |
| Pack1WordSkip1 | static | 2693 (15) | u16 then 2-byte gap | simple | |
| Pack1WordSkip1SwapFirst | static | 2708 (17) | 2-byte gap then u16 | simple | |

### 2.2 Float-output-from-16-bit packers (Lab/XYZ encoded -> float/double)

| name | static/exported | C lines | purpose | cmplx | porting notes |
|---|---|---|---|---|---|
| PackLabDoubleFrom16 | static | 2726 (28) | 16-bit v4 Lab -> 3 f64 (planar or chunky) | complex | calls `cmsLabEncoded2Float` (cmspcs.c, other unit); chunky casts output to `cmsCIELab*` (3 consecutive f64); stride in element units |
| PackLabFloatFrom16 | static | 2755 (31) | same -> f32 (computes f64 Lab, narrows each) | complex | f64->f32 `as` cast |
| PackXYZDoubleFrom16 | static | 2786 (28) | `cmsXYZEncoded2Float` -> 3 f64 | complex | |
| PackXYZFloatFrom16 | static | 2815 (34) | -> 3 f32 | complex | |
| PackDoubleFrom16 | static | 2850 (52) | generic N-channel 16-bit -> f64 w/ swap/reverse/extra/planar/ink scaling | complex | see sec 4 swap1/memmove quirk |
| PackFloatFrom16 | static | 2903 (55) | same -> f32 | complex | f64 math then narrow |

### 2.3 Float-to-X packers

| name | static/exported | C lines | purpose | cmplx | porting notes |
|---|---|---|---|---|---|
| PackBytesFromFloat | static | 2958 (50) | N-ch f32 -> u8 via `_cmsQuickSaturateWord(v*65535.0)` then FROM_16_TO_8 | complex | rounding chain; NOTE planar offset uses Stride unscaled (see sec 4) |
| PackWordsFromFloat | static | 3009 (50) | f32 -> u16 | complex | `Stride /= 2` (not PixelSize) |
| PackFloatsFromFloat | static | 3061 (50) | f32 -> f32 w/ ink scaling x100 | complex | multiply in f64, narrow |
| PackDoublesFromFloat | static | 3112 (50) | f32 -> f64 | complex | |
| PackLabFloatFromFloat | static | 3164 (29) | normalized f32 -> Lab f32 (`*100`, `*255-128`) | complex | f64 expression then narrow |
| PackLabDoubleFromFloat | static | 3194 (29) | -> Lab f64 | complex | |
| PackEncodedBytesLabV2FromFloat | static | 3224 (34) | f32 -> Lab f64 -> `cmsFloat2LabEncoded` (V4 u16) -> `>>8` | complex | depends on cmspcs rounding; note uses V4 encoder (not V2) then truncating `>>8` |
| PackEncodedWordsLabV2FromFloat | static | 3259 (36) | f32 -> `cmsFloat2LabEncodedV2` u16 | complex | |
| PackXYZFloatFromFloat | static | 3296 (30) | `* MAX_ENCODEABLE_XYZ` -> f32 | complex | constant = 1.0+32767.0/32768.0 in f64 |
| PackXYZDoubleFromFloat | static | 3326 (30) | -> f64 | complex | |

### 2.4 Half-float (guarded by `#ifndef CMS_NO_HALF_SUPPORT`, i.e. on by default)

| name | static/exported | C lines | purpose | cmplx | porting notes |
|---|---|---|---|---|---|
| UnrollHalfTo16 | static | 3362 (53) | f16 buffer -> u16 `wIn` | complex | f32 arithmetic then f64 multiply; depends on `_cmsHalf2Float` (cmshalf.c) |
| UnrollHalfToFloat | static | 3416 (50) | f16 -> f32 `wIn` | complex | f32 `v /= maximum`, `1 - v` |
| PackHalfFrom16 | static | 3468 (52) | u16 `wOut` -> f16 | complex | f32 division, `_cmsFloat2Half` rounding |
| PackHalfFromFloat | static | 3521 (46) | f32 -> f16 | complex | f32 multiply |

(UnrollHalf* are in this half by line position; they are "Unroll" and match the input tables.)

### 2.5 Tables, selection, registry, public helpers

| name | static/exported | C lines | purpose | cmplx | porting notes |
|---|---|---|---|---|---|
| InputFormatters16[] | static const table | 3570-3660 (~90) | (Type, Mask, fn) 16-bit input | simple (but ORDER-critical) | Lines belong to this half; refer to Unroll* in cmspack-a; port as `const` slice of struct, or better a `match`-free ordered slice w/ enum `Unroll16Kind` |
| InputFormattersFloat[] | static const table | 3662-3690 (~28) | same, float | simple | |
| _cmsGetStockInputFormatter | static | 3685 (~35) | linear search, rejects planar+swapfirst+no-extra | simple | returns Option; `dwFlags` is 0=16bit(`CMS_PACK_FLAGS_16BITS`), 1=float(`CMS_PACK_FLAGS_FLOAT`) -> enum |
| OutputFormatters16[] | static const table | ~3700-3800 (~100) | 16-bit output table | simple (ORDER-critical) | Optimized variants come first; Optimized bit masked off by getter before compare? NO: see sec 4 |
| OutputFormattersFloat[] | static const table | ~3800-3830 (~30) | float output table | simple | |
| _cmsGetStockOutputFormatter | static | 3856 (~45) | as input, plus `dwInput &= ~OPTIMIZED_SH(1)` before lookup | simple | |
| cmsFormattersFactoryList (struct) | static | 3910 | linked list node | simple | -> `Vec<Box<dyn FormatterFactory>>` |
| _cmsFormattersPluginChunk | global | 3915 | per-context chunk `{FactoryList}` | simple | context state, see sec 3 |
| DupFormatterFactoryList | static | 3919 (33) | clone list into new context, keeps order | simple | becomes `Clone` of Vec (C order = stored list order; note push-front on register) |
| _cmsAllocFormattersPluginChunk | exported (internal) | 3954 (18) | allocate/dup chunk | simple | removed; context struct field + Clone |
| _cmsRegisterFormattersPlugin | exported (internal) | 3973 (22) | push-front a factory; NULL resets | simple | `register_formatter(Box<dyn ..>)` inserts at index 0; `reset()` clears |
| _cmsGetFormatter | CMSEXPORT | 3997 (28) | T_CHANNELS==0 -> null; plugins first-hit; else stock | simple | |
| _cmsFormatterIsFloat | exported | 4025 (3) | `T_FLOAT(Type)` | simple | |
| _cmsFormatterIs8bit | exported | 4031 (5) | `T_BYTES==1` | simple | |
| cmsFormatterForColorspaceOfProfile | CMSEXPORT | 4039 (18) | build format = FLOAT|COLORSPACE|BYTES|CHANNELS from profile colorspace | simple | needs `cmsGetColorSpace`, `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`; `nBytes &= 7` |
| cmsFormatterForPCSOfProfile | CMSEXPORT | 4058 (18) | same with PCS | simple | |

## 3. Data structures and Rust mapping

C types
- `cmsFormatter` is a union `{ cmsFormatter16 Fmt16; cmsFormatterFloat FmtFloat; }` of function pointers; discriminated externally by `dwFlags`/Dir.
- `cmsFormatter16 = cmsUInt8Number* (*)(_cmsTRANSFORM*, cmsUInt16Number wOut[], cmsUInt8Number* out, cmsUInt32Number Stride)`; `cmsFormatterFloat` is the same with `cmsFloat32Number`.
- `cmsFormatters16 { u32 Type; u32 Mask; cmsFormatter16 Frm; }`, `cmsFormattersFloat` likewise.
- `cmsFormattersFactoryList { Factory; Next }` singly linked list in `_cmsFormattersPluginChunkType`.

Rust mapping
- Use a tagged enum, not a union:
  ```text
  enum Formatter { In16(In16Fn), InF32(InF32Fn), Out16(Out16Fn), OutF32(OutF32Fn) }   // or separate Option<fn> types
  type Out16Fn = fn(fmt: &PixelFormat, w: &[u16], out: &mut [u8], stride: u32) -> usize /*bytes advanced*/;
  type OutF32Fn = fn(fmt: &PixelFormat, w: &[f32], out: &mut [u8], stride: u32) -> usize;
  ```
  Stock tables hold plain `fn` pointers (no captures needed, wasm-friendly, `const`-constructible), so keep `static OUTPUT_FORMATTERS_16: &[Formatters16Entry]` with `{ty:u32, mask:u32, f: Out16Fn}`. Plugin extension: `trait FormatterFactory { fn make(&self, ty: u32, dir: Direction, flags: PackFlags) -> Option<Formatter>; }` stored as `Vec<Box<dyn FormatterFactory>>` (or `Arc`) in the context.
- The `info: &_cmsTRANSFORM` parameter is only used to read InputFormat/OutputFormat. Pass a `&PixelFormat`/`u32` (newtype `Format(u32)` with `t_planar()`, `t_extra()` etc. accessors) rather than the whole transform: breaks the cmsxform dependency. Cmspack-a should define `Format` and the T_* accessors; this unit consumes them.
- Pointer-returning API: C returns `output + n`. In Rust, return the new byte offset (`usize`) or the consumed byte count, operating on `&mut [u8]` (a cursor offset passed in). The transform loop then owns the slice and bounds. Do not use raw pointers (no_std, wasm); expect small cost of bounds checks (use `get_unchecked` only behind a feature if profiling demands, with a debug_assert).
- All "cast output to u16*/f32*/f64*" writes must become `out[o..o+N].copy_from_slice(&v.to_ne_bytes())`. Casting an unaligned `u8*` to `u16*` is UB-ish in C and impossible safely in Rust; byte-writes are equivalent and wasm32 is little-endian.
- Chunky Lab/XYZ double packers cast output to `cmsCIELab*`/`cmsCIEXYZ*` (three contiguous f64). Rust: write the three f64 explicitly; do not depend on struct layout. `cmsCIELab`/`cmsCIEXYZ` are plain `{L,a,b}: f64` structs (defined elsewhere).
- Planar vs chunky: planar writes `out[(i+start)*Stride]` in element units of the sample type; the byte offset is `(i+start)*Stride*sizeof(T)`. `Stride` arrives in bytes (plane stride) and is divided by `PixelSize` (bytes per sample; 8 for double because T_BYTES==0) inside each function.
- Alpha/extra channels: output formatters never write extras; they advance past them. Rust must NOT zero or touch them (differential tests should prefill output with a sentinel to confirm).
- Mutex/malloc: `_cmsSubAllocDup`, `_cmsPluginMalloc`, `_cmsContextGetClientChunk` vanish. Formatter plugin chunk -> field `formatters: Vec<Box<dyn FormatterFactory>>` on the context struct; `Clone` replaces Dup. NOTE order: registration pushes at head, lookup iterates head->tail, so the most recently registered factory is consulted first. `DupFormatterFactoryList` preserves that order. With a Vec use `insert(0, ..)` or store reversed and iterate in reverse.
- `CMS_NO_HALF_SUPPORT`: keep as a cargo feature `half` (default on) or drop the cfg entirely; table entries are conditionally present in C.
- `CMSREGISTER` is a no-op.
- Stock selectors return `Option<Formatter>`; "null formatter" = `None`.

Format constants (from lcms2.h, cmspack-a should own): `T_FLOAT/T_BYTES/T_CHANNELS/T_EXTRA/T_COLORSPACE/T_PLANAR/T_FLAVOR/T_SWAPFIRST/T_DOSWAP`, `ANYSPACE/ANYCHANNELS/ANYEXTRA/ANYPLANAR/ANYFLAVOR/ANYSWAP/ANYSWAPFIRST/ANYENDIAN/ANYPREMUL`, `*_SH` builders, `TYPE_*` constants. Mask semantic: bits SET in mask are ignored in comparison: `(fmt & !mask) == ty`.

## 4. Numeric fidelity notes (must be bit-exact)

### 4.1 8/16 conversion

```c
#define FROM_16_TO_8(rgb) (cmsUInt8Number) ((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)
```
Rust: `(((w as u32).wrapping_mul(65281).wrapping_add(8388608)) >> 24) as u8` (max 65535*65281+8388608 = 4_286_..., fits u32; keep wrapping ops anyway, mask no-op). Identical for all 65536 inputs (testable exhaustively).

```c
#define REVERSE_FLAVOR_8(x)  ((cmsUInt8Number) (0xff-(x)))
#define REVERSE_FLAVOR_16(x) ((cmsUInt16Number)(0xffff-(x)))
#define CHANGE_ENDIAN(w)     (cmsUInt16Number) ((cmsUInt16Number) ((w)<<8)|((w)>>8))   // swap_bytes
```
`Pack4BytesReverse`: `0xff - FROM_16_TO_8(w)` (8-bit domain). `Pack1ByteReversed`: `FROM_16_TO_8(0xffff - w)` (16-bit domain). These can differ by 1 LSB in rare cases; keep each as written.

### 4.2 Lab V2 down-conversion

```c
// * 0xf00 / 0xffff = * 256 / 257
cmsINLINE cmsUInt16Number FomLabV4ToLabV2(cmsUInt16Number x)
{   return (cmsUInt16Number) (((x << 8) + 0x80) / 257);   }
```
`x` promotes to int; `(x<<8)+0x80` max 0xFFFF80 fits 32-bit, integer division truncating. Rust: `(((x as u32) << 8) + 0x80) / 257` then `as u16` (max result 0xFF00, no truncation issue). Then `FROM_16_TO_8` for the 8-bit variant. (The inverse `FomLabV2ToLabV4` is in cmspack-a.)

### 4.3 Float -> 16/8 saturation (core of the *FromFloat packers)

```c
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{   d += 0.5;
    if (d <= 0) return 0;
    if (d >= 65535.0) return 0xffff;
    return _cmsQuickFloorWord(d); }
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
{   return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
```
`_cmsQuickFloor` (lcms2_internal.h) uses the magic-number double trick `d + 68719476736.0*1.5` (assumes round-to-nearest / little-endian IEEE) or `floor` if `CMS_DONT_USE_FAST_FLOOR`. Rust: for 0 < d+0.5 < 65535.0 the result equals `(d + 0.5).floor() as u16`; implement as `let d = d + 0.5; if d <= 0.0 {0} else if d >= 65535.0 {0xFFFF} else { d.floor() as u16 }`. NaN input: `d<=0` false, `d>=65535` false, -> floor(NaN); C result is implementation-defined from the magic trick (cmsfloor of NaN bits). Rust `NaN as u16` = 0. Document, and decide: test that NaN is not part of the differential corpus (or match C-on-wasm with an explicit check). The u16 cast in `_cmsQuickFloorWord`: `(u16)(floor(d-32767)) + 32767U` is computed in unsigned int, then truncated to u16 on return; for d in (0,65535) result is in range, so no wrap.
Verify `_cmsQuickFloor` definition in lcms2_internal.h (owned by another unit) to confirm identical to floor over the used range.

PackBytesFromFloat/PackWordsFromFloat:
```c
v = wOut[index] * 65535.0;          // f32 * f64 -> promoted to f64 (no f32 rounding)
if (Reverse) v = 65535.0 - v;
vv = FROM_16_TO_8(_cmsQuickSaturateWord(v));   // bytes variant
vv = _cmsQuickSaturateWord(v);                 // words variant
```
Rust: `let v = (w as f64) * 65535.0;` -- do NOT compute in f32. Reverse is done in f64 before saturation.

### 4.4 Generic N-channel packers: exact mixed precision

PackDoubleFrom16 / PackFloatFrom16:
```c
cmsFloat64Number maximum = IsInkSpace(fmt) ? 655.35 : 65535.0;
v = (cmsFloat64Number) wOut[index] / maximum;
if (Reverse) v = maximum - v;      // NOTE: maximum - v with maximum 655.35 / 65535.0, so Reverse yields "maximum - w/maximum"
out = (cmsFloat32Number)v           // float variant narrows at store
```
Careful: the Reverse expression `maximum - v` is mathematically `maximum - w/maximum` -- for 65535 it gives `65535 - w/65535`, which looks like a C bug (should be 1.0 - v) but must be reproduced as is. Same pattern in PackHalfFrom16 (f32 maximum). Differential test Reverse paths explicitly.

PackFloatsFromFloat / PackDoublesFromFloat:
```c
maximum = IsInkSpace ? 100.0 : 1.0;   // f64
v = wOut[index] * maximum;            // f32 promoted to f64
if (Reverse) v = maximum - v;
out = (cmsFloat32Number) v / v        // narrowing only at store in Floats variant
```
Here Reverse is correct (`maximum - v`).

PackHalfFrom16 (all f32):
```c
cmsFloat32Number maximum = IsInkSpace ? 655.35F : 65535.0F;
v = (cmsFloat32Number)wOut[index] / maximum;   // f32 division
if (Reverse) v = maximum - v;                  // f32
store _cmsFloat2Half(v)
```
PackHalfFromFloat (all f32): `v = wOut[index] * maximum` (maximum = 100.0F or 1.0F), `v = maximum - v`.
UnrollHalfTo16: `v = _cmsHalf2Float(h); if (Reverse) v = maximum - v; wIn = _cmsQuickSaturateWord((cmsFloat64Number) v * maximum)` -- note `maximum` (f32 655.35F = 655.349976...) promoted to f64 in the multiply, so use `655.35f32 as f64`, NOT the literal 655.35f64. Same: `655.35F` in PackHalfFrom16 is the f32 constant. In Rust write `655.35_f32`.
UnrollHalfToFloat: `v /= maximum; wIn = Reverse ? 1 - v : v;` all f32 (`1` is int promoted to f32).
Rust f32/f64 arithmetic is IEEE and strict on wasm32 and x86_64 SSE; none of the C FLT_EVAL_METHOD x87 hazards. Do not enable `-ffast-math`-like things; never use `mul_add`/FMA (C is compiled without contraction on most builds; GCC `-ffp-contract=fast` on non-x86 could fuse `v*max` then subtract: the reference C build must be built with `-ffp-contract=off` for bit-identity).

Half conversions: `_cmsHalf2Float` (table based, cmshalf.c) and `_cmsFloat2Half` (table-based: `Base[]`/`Shift[]`, truncation/round per table) are in cmshalf.c; port them bit-exactly there (different unit). Do NOT use `f16` or `half` crate rounding without verifying they match the lcms tables (lcms rounds-to-nearest only for some exponent ranges; large values saturate to inf, differing from IEEE RN in some cases).

### 4.5 The swap1 / memmove quirk (important)

```c
cmsFloat64Number* swap1 = (cmsFloat64Number*) output;
...loop writes out[i+start] = v; (v is LAST channel's value after loop)...
if (Extra == 0 && SwapFirst) {
     memmove(swap1 + 1, swap1, (nChan-1)* sizeof(cmsFloat64Number));
    *swap1 = v;
}
```
This rotates the written channels right by one and puts the *last computed* `v` (which includes Reverse, narrowing to the element type if float) at index 0. It is a rotate-right of the nChan elements; `v` equals the old element [nChan-1]. In Rust: `buf[..n].rotate_right(1)` on the typed value array, or write into a small local array then store. For PackBytesFromFloat/PackWordsFromFloat, `vv` is the final channel's converted value; for the f32 variants `(cmsFloat32Number)v` narrowed. For DoSwap & SwapFirst combos, `ExtraFirst = DoSwap ^ SwapFirst`, `start = ExtraFirst ? Extra : 0`. With Extra==0 start is 0 regardless. Planar + SwapFirst + Extra==0 is rejected by the stock getter so the memmove is chunky-only.
nChan can be 0? `_cmsGetFormatter` returns null when T_CHANNELS==0, so nChan>=1; but nChan up to 15 (CMSMAXCHANNELS=16 in the data path); no allocation needed, use stack arrays.

### 4.6 Strides

- Planar index: `((T*)output)[(i + start) * Stride]` where `Stride /= PixelSize(fmt)` (PackDouble/Float/XYZ/Lab, PackFloatsFromFloat, PackDoublesFromFloat, PackHalf*), `Stride /= 2` (PackWordsFromFloat; equal result because bytes==2), and **no division at all in PackBytesFromFloat** (element size 1, so equal). Also the Lab/XYZ-FromFloat packers divide by `PixelSize`. Integer division on u32 (truncating); if Stride isn't a multiple, result truncates -- reproduce (use u32 `/`).
- Return: planar returns `output + sizeof(T)` (one sample); chunky returns `output + (nChan+Extra)*sizeof(T)`.
- Lab/XYZ chunky: `output + sizeof(Lab or 3 doubles) + Extra*sizeof(T)`.
- For planar Lab/XYZ *From16 (double/float): Lab computed first in f64 then `(f32)`.

### 4.7 Lab/XYZ constants

```c
Out[0] = (cmsFloat32Number) (wOut[0] * 100.0);
Out[1] = (cmsFloat32Number) (wOut[1] * 255.0 - 128.0);
Out[2] = (cmsFloat32Number) (wOut[2] * 255.0 - 128.0);
```
f32 input promoted to f64, f64 mult/sub, narrow for float variant. No FMA. XYZ: `wOut[i] * MAX_ENCODEABLE_XYZ` with `#define MAX_ENCODEABLE_XYZ (1.0 + 32767.0/32768.0)` = 1.999969482421875 (exact in f64).
Encoded Lab: `Lab` (f64) built the same way, then `cmsFloat2LabEncoded` (V4: L*655.35, (a+128)*257, quick saturate; owned by cmspcs.c) and `>> 8` (truncating, NOT rounding via FROM_16_TO_8) for the 8-bit variant; the 16-bit variant uses `cmsFloat2LabEncodedV2` (L*652.80, (a+128)*256 style). Fidelity of these depends on the cmspcs port.

### 4.8 `cmsFormatterFor*OfProfile`

`nBytes &= 7;` (so 0 for double/8-bytes passes 8&7=0), returns `FLOAT_SH(Float) | COLORSPACE_SH(cs) | BYTES_SH(nBytes) | CHANNELS_SH(n)`; returns 0 if channels < 0. Bit positions: FLOAT bit 22, COLORSPACE 16..20, CHANNELS 3..6, BYTES 0..2 (from lcms2.h macros; use shared constants).

### 4.9 Table semantics and the OPTIMIZED bit

- A row matches when `(fmt & !mask) == type` (bits set in `mask` are ignored). First match in array order wins; keep the array order exactly (generic ANYxxx rows come last).
- Verified facts: `cmsopt.c:1686` sets `*OutputFormat |= OPTIMIZED_SH(1)` for 8-bit matrix-shaper optimizations; `cmsxform.c` (lines ~897/954) then calls `_cmsGetFormatter` with that format. `_cmsGetStockOutputFormatter` does `dwInput &= ~OPTIMIZED_SH(1)` ("Optimization is only a hint") BEFORE the table scan. The OutputFormatters16 rows that include `OPTIMIZED_SH(1)` in their Type (Pack3BytesOptimized, Pack3BytesAndSkip1Optimized, ...SwapFirstOptimized, ...SwapSwapFirstOptimized, ...SwapOptimized, Pack3BytesSwapOptimized) therefore can never match through the stock getter: they are dead rows in this C version (unless a plugin factory returns them). The non-optimized Pack3Bytes* rows get chosen instead.
- Port decision: keep the strip and keep the Optimized functions + rows (for parity and for the fast_float/plugin crates that may use them), but add a differential test proving selection results are identical to C for formats with and without OPTIMIZED. Do not "fix" the dead rows.
- The input getter does NOT strip OPTIMIZED (input formats never carry it).
- Both stock getters begin with: `if (T_PLANAR(fmt) && T_SWAPFIRST(fmt) && T_EXTRA(fmt) == 0) return NULL;` (reject; the swap1/memmove trick is chunky-only).
- Unknown `dwFlags` (not 0/1) -> NULL.

## 5. wasm32 / no_std concerns

- No file I/O, no threads, no SIMD, no time, no libc beyond `memmove` (replace with `rotate_right`/`copy_within`) in this unit. Fully `no_std + alloc` capable; `alloc` only needed for the plugin factory `Vec<Box<dyn ...>>`. Put in `lcms-core`.
- Floats: needs `f64::floor` (only in the quick-saturate reference path) -> in `core` on stable? `f64::floor` is std-only before Rust 1.85; use `libm` (or `core::f64::math` once stable) or implement saturate as `(d as i64)` trick: for d in (0, 65535) `d as u16` truncation == floor (positive). Prefer `d as u16` (truncating cast, saturating, no libm) since d>0 after the guards: this equals floor exactly for positive finite d. NaN guard: see 4.3.
- Endianness: wasm32 is little-endian; C stores native-endian u16/f32/f64; use `to_ne_bytes` to mirror C on the host (tests) and wasm. `CHANGE_ENDIAN` = `swap_bytes` regardless of host. Big-endian hosts are not a target.
- Unaligned stores: use byte-slice copies; wasm permits unaligned anyway but Rust references must be aligned.
- `CMS_NO_HALF_SUPPORT`: half handled by `_cmsHalf2Float`/`_cmsFloat2Half` table code in cmshalf.c (static tables 'Mantissa/Exponent/Offset/Base/Shift'; ~7KB; fine for wasm size; compute via const fn or include as const arrays).
- 64-bit pointer sizes: `sizeof(cmsCIELab)` = 24 etc. are fixed; no `usize` dependence in data layout. `output` offsets use `usize` (32-bit on wasm32): maximum image buffer 4 GiB: ensure stride*scanline arithmetic stays within usize (cmsxform unit concern; `Stride` is u32 here).
- Performance on wasm: per-pixel indirect call through fn pointers is OK (call_indirect). With simd128 later, formatters are not vectorized in C either; fast_float has its own 8-bit/float formatters (other unit).
- Bounds checks: each Pack does constant-size slice writes; slice the output once (`let o = &mut out[off..off+N]`) so LLVM merges the checks.

## 6. Proposed port units

Dependencies outside this analysis: cmspack-a (Format bit-field helpers/consts, `FomLabV2ToLabV4`, `PixelSize`, `IsInkSpace`, Unroll*, PackChunky/Planar, Pack6*), cmspcs (`cmsLabEncoded2Float`, `cmsXYZEncoded2Float`, `cmsFloat2LabEncoded`, `cmsFloat2LabEncodedV2`), cmshalf (`_cmsHalf2Float`, `_cmsFloat2Half`), cmsplugin/context (formatter chunk), cmsio0/cmspcs (`cmsGetColorSpace`, `cmsGetPCS`, `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`).

| unit | functions | complexity | reason | est C LOC |
|---|---|---|---|---|
| pack16_4ch_lab | Pack4BytesReverse, Pack4BytesSwapFirst, Pack4BytesSwap, Pack4BytesSwapSwapFirst, Pack4Words, Pack4WordsReverse, Pack4WordsSwap, Pack4WordsBigEndian, PackLabV2_8, PackALabV2_8, PackLabV2_16 | simple | straight-line, index permutation; only FomLabV4ToLabV2 arithmetic | 190 |
| pack16_3ch | Pack3Bytes, Pack3BytesOptimized, Pack3BytesSwap, Pack3BytesSwapOptimized, Pack3Words, Pack3WordsSwap, Pack3WordsBigEndian | simple | same | 120 |
| pack16_3ch_skip1 | Pack3BytesAndSkip1 (+Optimized, SwapFirst(+Opt), Swap(+Opt), SwapSwapFirst(+Opt)), Pack3WordsAndSkip1, ...Swap, ...SwapFirst, ...SwapSwapFirst | simple | 12 near-identical fns: suggest a generic/const-generic helper or macro; keep exact skip positions | 250 |
| pack16_1ch | Pack1Byte, Pack1ByteReversed, Pack1ByteSkip1, Pack1ByteSkip1SwapFirst, Pack1Word, Pack1WordReversed, Pack1WordBigEndian, Pack1WordSkip1, Pack1WordSkip1SwapFirst | simple | trivial (watch 8-bit vs 16-bit reverse domain) | 140 |
| pack_lab_xyz_from16 | PackLabDoubleFrom16, PackLabFloatFrom16, PackXYZDoubleFrom16, PackXYZFloatFrom16 | complex | planar/chunky stride arithmetic, struct punning, f64->f32 narrowing, external cmspcs dependency | 125 |
| pack_generic_from16 | PackDoubleFrom16, PackFloatFrom16 | complex | mixed-precision, swap1 rotate quirk, ExtraFirst/start, Reverse-with-maximum quirk, planar stride | 110 |
| pack_from_float_generic | PackBytesFromFloat, PackWordsFromFloat, PackFloatsFromFloat, PackDoublesFromFloat | complex | saturation chain, f64 promotion, rotate quirk, stride-division differences | 200 |
| pack_lab_xyz_from_float | PackLabFloatFromFloat, PackLabDoubleFromFloat, PackEncodedBytesLabV2FromFloat, PackEncodedWordsLabV2FromFloat, PackXYZFloatFromFloat, PackXYZDoubleFromFloat | complex | f64 expression order, encoded Lab via cmspcs, `>>8` truncation | 190 |
| half_formatters | UnrollHalfTo16, UnrollHalfToFloat, PackHalfFrom16, PackHalfFromFloat | complex | f32 arithmetic exactness, half rounding table, quirky `maximum - v` | 200 |
| formatter_tables_and_lookup | InputFormatters16, InputFormattersFloat, OutputFormatters16, OutputFormattersFloat, _cmsGetStockInputFormatter, _cmsGetStockOutputFormatter | simple | ordered const tables + linear search; high mistake risk by ordering but mechanical. Depends on all Pack/Unroll units (cmspack-a too). Treat as simple but reviewer must diff table order against C | 330 |
| formatter_registry | cmsFormattersFactoryList, DupFormatterFactoryList, _cmsAllocFormattersPluginChunk, _cmsRegisterFormattersPlugin, _cmsGetFormatter, _cmsFormatterIsFloat, _cmsFormatterIs8bit, cmsFormatterForColorspaceOfProfile, cmsFormatterForPCSOfProfile | simple | trait + Vec registry glue; format-descriptor builders | 150 |

Proposed Rust module: `lcms_core::pack` (this half as `pack/out16.rs`, `pack/float_out.rs`, `pack/half.rs`, `pack/tables.rs`, `pack/registry.rs`); the formatter registry types in `lcms_core::plugin`.

## 7. Suggested differential tests

Harness: build C lcms2 as a test-only static lib; since packers are `static`, expose them via a thin C shim (compile `cmspack.c` with `-Dstatic=` is unsafe; better: call through `_cmsGetFormatter` (exported) to obtain the fn pointer, then call it with a fake `_cmsTRANSFORM` whose only populated fields are InputFormat/OutputFormat). Pre-fill output buffers with a sentinel (0xA5) to verify untouched pad/extra bytes. Compare full buffers byte-for-byte plus returned offset. Compile C with `-ffp-contract=off`, `-O2`, no `-ffast-math`, and not `CMS_DONT_USE_FAST_FLOOR` mismatch (test both).

1. FROM_16_TO_8 / FomLabV4ToLabV2 / REVERSE / CHANGE_ENDIAN: exhaustive over all 65536 u16 inputs, compare to C macros.
2. Fixed 16-bit packers: for every Pack* in 2.1, input vectors: all-zero, all-0xFFFF, one-hot per channel, 1e5 random u16 4-tuples (seeded), plus values around rounding boundaries (k*257+/-1, 0x7F7F, 0x8000, 0x80FF). Check sentinel bytes for the Skip variants.
3. Selection: for ALL 2^N combinations of relevant format bits (FLOAT, BYTES in {0,1,2,4,8->0}, CHANNELS 1..8 (+15), COLORSPACE in a representative set including ink/non-ink, EXTRA 0..3, DOSWAP, SWAPFIRST, FLAVOR, PLANAR, ENDIAN16, PREMUL, OPTIMIZED) for both directions and both flag values: assert same function identity (compare by running both on a probe pixel, or by a stable id exposed in the test shim) and same None/NULL result. This covers table order, the planar+swapfirst+noextra rejection, and the OPTIMIZED strip.
4. OPTIMIZED: pixel-level check that `TYPE_RGB_8 | OPTIMIZED_SH(1)` selects the same packer as C (expected: non-Optimized Pack3Bytes) with input words where `w & 0xFF != FROM_16_TO_8(w)`.
5. Generic float/double from 16: PackDoubleFrom16 and PackFloatFrom16 across channels 1..15, Extra 0..2, DoSwap/SwapFirst/Flavor/Planar combos (excluding planar+swapfirst+extra0), ink and non-ink spaces, with Stride values = plane size in bytes and a deliberately non-multiple stride; compare raw bytes (bit patterns, including -0.0).
6. FromFloat packers: random f32 across [-0.5, 1.5], exact 0, 1, 0.5/65535 +/- 1ulp neighbours (saturation rounding), values hitting x.5 ties, huge (1e30), +-inf; exclude NaN unless C-on-target behaviour is decided. Bytes/Words/Floats/Doubles x all flag combos x ink spaces.
7. Lab/XYZ packers: grid over normalized [0,1] f32 and over 16-bit encoded Lab/XYZ words, planar and chunky, with Extra 0..2; compare to C bytes. The Encoded V2 variants verify `>>8` truncation and cmspcs rounding.
8. Half: all 65536 half bit patterns through UnrollHalfTo16/UnrollHalfToFloat (incl. NaN/inf/denormals, Reverse, ink/non-ink); PackHalfFrom16 for all 65536 w values; PackHalfFromFloat on 2e6 random f32 bit patterns (uniform over bits, so denormals/inf/NaN included) and edge values 65504/65520/1e-8 etc. Compare resulting u16 exactly.
9. Registry: register N fake factories (the most recent first-hit order), reset with NULL, clone context (Dup) and verify order preserved; `T_CHANNELS==0` returns null even with plugins.
10. `cmsFormatterFor{Colorspace,PCS}OfProfile`: for each colorspace signature (including invalid -> 0), nBytes in {0,1,2,4,8,9}, float on/off; compare returned u32 to C.
11. End-to-end: full transform comparison (sRGB<->Lab, CMYK->RGB, planar, 16-bit, float, half) between C and Rust using the formatters above; assert zero mismatches.

## 8. Open questions / risks

- `_cmsQuickFloor` magic-number trick vs `floor` on negative/NaN; confirm no value reaching the fast path is outside [0,65535).
- Table-driven dead rows (OPTIMIZED) - confirm with test 3/4 and keep.
- `Reverse` semantics in PackDoubleFrom16/PackFloatFrom16/PackHalfFrom16 (`maximum - v` with v already divided) look odd but must match C; verify against C once harness is built.
- The upstream C API ABI is not needed, but `cmsFormatter` factory plugin API should become a trait with the same `(Type, Dir, flags) -> Option<Formatter>` semantics so fast_float/threaded plugin crates can register formatters.
- `_cmsFormattersPluginChunk` is a global const-initialised chunk template; in Rust it becomes a field of the context state, no global.
