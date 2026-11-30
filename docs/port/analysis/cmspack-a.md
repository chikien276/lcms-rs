# Porting spec: cmspack-a (src/cmspack.c, lines 1-2047 of 4076)

Scope boundary: this unit ends after `Pack4BytesReverse` (line 2046). The next unit (cmspack-b) must start at
`Pack4BytesSwapFirst` (line 2049) and covers remaining packers, the formatter tables
(`InputFormatters16`, `OutputFormatters16`, ...), `_cmsGetStockInput/OutputFormatter`, the plugin registration and
`cmsFormatterFor*OfProfile`. No AGENTS.md exists in the repo.

## 1. Overview and role in the pipeline

cmspack.c converts between user pixel buffers (described by a 32-bit packed `cmsUInt32Number Format` bitfield) and the
transform's internal working representation: 16-bit words (`cmsUInt16Number wIn[]`, up to 16 channels) or 32-bit float
(`cmsFloat32Number wIn[]`, 0..1 normalised). "Unroll" functions read one pixel from the input buffer into the working
array and return the advanced input pointer. "Pack" functions write the working array to the output buffer and return
the advanced output pointer. They are invoked per pixel from the transform loops in cmsxform.c through
`_cmsTRANSFORM::FromInput` / `ToOutput` (16-bit) and `FromInputFloat` / `ToOutputFloat` (float). The selection happens
in cmsxform.c via `_cmsGetFormatter` (second half of the file) which matches the format against the stock tables.

This half contains:
- file-local helpers (endian swap, flavor reverse, Lab V2<->V4 word conversion, ink-space test, pixel size)
- all 16-bit **Unroll** routines for 8-bit, 16-bit, double, float, Lab, XYZ inputs (generic + hand-specialised fast paths)
- all float **Unroll** routines (`Unroll*ToFloat`)
- the generic 16-bit **Pack** routines (chunky/planar, 8/16-bit, with premultiplied alpha) and the first few specialised packers
  (6-channel, 4-byte).

Every function here is `static`; nothing is exported. Their only external visibility is the function pointers stored in
the formatter tables (cmspack-b). The Rust port should expose them as pub(crate) items plus a selector.

Calling convention (all of them): `fn(info:&_cmsTRANSFORM, w:&mut [u16 or f32], accum:*u8, Stride:u32) -> *u8`.
Only `info->InputFormat` / `info->OutputFormat` is read from `info`. `Stride` is in **bytes**, the distance between
planes of a planar format (for chunky formats it is ignored, though some float/double unrollers divide it).

Bit layout of Format (lcms2.h 713-738): PREMUL bit 23, FLOAT 22, OPTIMIZED 21, COLORSPACE bits 16-20, SWAPFIRST 14,
FLAVOR 13, PLANAR 12, ENDIAN16 11, DOSWAP 10, EXTRA bits 7-9, CHANNELS bits 3-6, BYTES bits 0-2 (0 means 8 bytes = f64).

## 2. Function inventory

Line numbers approximate. "fixed" = hand-specialised constant layout; "generic" = reads format bits.

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| CHANGE_ENDIAN (macro) | macro | 38 | u16 byteswap | simple | `u16::swap_bytes` |
| REVERSE_FLAVOR_8/16 (macros) | macro | 41-42 | 0xff-x / 0xffff-x | simple | `!x` / `u16::MAX - x`, never overflows |
| FomLabV2ToLabV4 | static inline | 45-50 | Lab V2 word -> V4 (x257/256) | simple | `((x<<8|x) as i32 >> 8)`, see sect 4 |
| FomLabV4ToLabV2 | static inline | 53-56 | inverse (+0x80)/257 | simple | defined here, used by cmspack-b packers; put in shared helper module |
| cmsFormatters16 / cmsFormattersFloat | typedef struct | 59-71 | table rows {Type, Mask, Frm} | simple | belongs to cmspack-b; define enum/struct together there |
| ANY* masks | macros | 74-82 | wildcard masks for table rows | simple | cmspack-b |
| UnrollChunkyBytes | static | 95-159 | generic 8-bit chunky -> u16, extra, swap, flavor, premul | complex | premul alpha division quirks (sect 4.3), SwapFirst rotation |
| UnrollPlanarBytes | static | 163-212 | generic 8-bit planar -> u16 | complex | premul, stride, returns Init+1 |
| Unroll4Bytes / 4BytesReverse / 4BytesSwapFirst / 4BytesSwap / 4BytesSwapSwapFirst | static | 216-300 | fixed CMYK 8-bit orders | simple | table of channel order; unify through one helper with permutation |
| Unroll3Bytes, 3BytesSkip1Swap, 3BytesSkip1SwapSwapFirst, 3BytesSkip1SwapFirst, 3BytesSwap | static | 302-385 | fixed RGB(A) 8-bit orders | simple | same |
| UnrollLabV2_8 / UnrollALabV2_8 / UnrollLabV2_16 | static | 387-434 | Lab V2 -> V4 words | simple | uses FomLabV2ToLabV4; 16 variant reads native-endian u16 |
| Unroll2Bytes | static | 437-450 | duplex 8-bit | simple | |
| Unroll1Byte / 1ByteSkip1 / 1ByteSkip2 / 1ByteReversed | static | 456-513 | gray 8-bit, replicated to 3 channels | simple | writes wIn[0..3] all same |
| UnrollAnyWords | static | 516-563 | generic 16-bit chunky | complex | SwapEndian, SwapFirst rotation, extra skipping |
| UnrollAnyWordsPremul | static | 566-614 | generic 16-bit chunky premul | complex | reads alpha even when Extra==0 (see 4.3); no SwapFirst rotation |
| UnrollPlanarWords | static | 618-649 | generic 16-bit planar | complex | extra skip keyed on DoSwap only (NOT ExtraFirst) |
| UnrollPlanarWordsPremul | static | 651-694 | planar 16-bit premul | complex | alpha index `[nChan*Stride/2]` as u16 index |
| Unroll4Words / 4WordsReverse / 4WordsSwapFirst / 4WordsSwap / 4WordsSwapSwapFirst | static | 696-780 | fixed 16-bit CMYK orders | simple | native-endian u16 reads |
| Unroll3Words / 3WordsSwap / 3WordsSkip1Swap / 3WordsSkip1SwapFirst | static | 782-846 | fixed 16-bit RGB orders | simple | |
| Unroll1Word / 1WordReversed / 1WordSkip3 | static | 848-890 | gray 16-bit, replicate; Skip3 advances 8 bytes | simple | |
| Unroll2Words | static | 892-905 | duplex 16-bit | simple | |
| UnrollLabDoubleTo16 | static | 909-939 | Lab f64 (planar or chunky) -> V4 words | complex | cmsFloat2LabEncoded (cmspcs) dependency, stride in bytes, struct cast `(cmsCIELab*) accum` |
| UnrollLabFloatTo16 | static | 943-978 | Lab f32 -> V4 words | complex | f32->f64 widening then cmsFloat2LabEncoded |
| UnrollXYZDoubleTo16 | static | 981-1014 | XYZ f64 -> 1.15 words | complex | cmsFloat2XYZEncoded |
| UnrollXYZFloatTo16 | static | 1017-1057 | XYZ f32 -> 1.15 words | complex | same |
| IsInkSpace | static inline | 1060-1080 | PT_CMY, CMYK, MCH5..MCH15 => true | simple | match on colorspace bits |
| PixelSize | static inline | 1083-1093 | bytes per sample, 0 => 8 | simple | |
| UnrollDoubleTo16 | static | 1096-1150 | generic f64 -> u16 | complex | f64 narrowed through f32 (quirk 4.4), `_cmsQuickSaturateWord`, stride divided by PixelSize |
| UnrollFloatTo16 | static | 1154-1207 | generic f32 -> u16 | complex | f32*f64 multiply in f64 |
| UnrollDouble1Chan | static | 1213-1227 | f64 gray -> replicated u16 | complex | `_cmsQuickSaturateWord(x*65535.0)` |
| Unroll8ToFloat | static | 1233-1280 | generic u8 -> f32 | complex | `v/255.0F` in f32; `1 - v` for Reverse |
| Unroll16ToFloat | static | 1285-1332 | generic u16 -> f32 | complex | `v/65535.0F` |
| UnrollFloatsToFloat | static | 1337-1399 | f32 -> f32 with ink scaling (/100), premul | complex | f32 division order |
| UnrollDoublesToFloat | static | 1404-1467 | f64 -> f32, ink scaling, premul | complex | f64 arithmetic, final cast to f32 |
| UnrollLabDoubleToFloat | static | 1473-1499 | Lab f64 -> normalised f32 | complex | mixed f64 math then cast |
| UnrollLabFloatToFloat | static | 1503-1529 | Lab f32 -> normalised f32 | complex | f32 Pt promoted to f64 by `/ 100.0` (a double literal) |
| UnrollXYZDoubleToFloat | static | 1533-1559 | XYZ f64 -> f32 /MAX_ENCODEABLE_XYZ | complex | |
| UnrollXYZFloatToFloat | static | 1562-1588 | XYZ f32 -> f32 | complex | f32 promoted to f64 for division |
| lab4toFloat | static inline | 1591-1601 | V4 Lab words -> normalised f32 | complex | all-f32 chain with `655.35F`, `257.0F`, `255.0F` |
| UnrollLabV2_8ToFloat / UnrollALabV2_8ToFloat / UnrollLabV2_16ToFloat | static | 1604-1662 | Lab V2 -> V4 -> float | complex | FomLabV2ToLabV4 then lab4toFloat |
| PackChunkyBytes | static | 1670-1732 | generic u16 -> 8-bit chunky w/ premul | complex | in-place alpha readback, SwapFirst via memmove |
| PackChunkyWords | static | 1735-1803 | generic u16 -> 16-bit chunky w/ premul | complex | endian swap before flavor/premul ordering |
| PackPlanarBytes | static | 1808-1860 | u16 -> 8-bit planar | complex | |
| PackPlanarWords | static | 1864-1917 | u16 -> 16-bit planar | complex | |
| Pack6Bytes / Pack6BytesSwap / Pack6Words / Pack6WordsSwap | static | 1922-2011 | CMYKcm fixed | simple | |
| Pack4Bytes / Pack4BytesReverse | static | 2015-2046 | CMYK 8-bit fixed | simple | Reverse is `0xff - FROM_16_TO_8(x)` (not 16-bit reverse then convert) |

Total: roughly 65 functions + 5 inlines/macros; zero exported (CMSEXPORT) functions in this scope.

## 3. Data structures and Rust mapping

External structures read (not defined in this range):
- `_cmsTRANSFORM* info`: only `InputFormat` / `OutputFormat` (u32) used. In Rust pass a `Format(u32)` newtype (or a
  pre-decoded `FormatInfo` struct) rather than the whole transform. Decode once at formatter-selection time into:
  ```
  struct FormatInfo { nchan:u8, extra:u8, bytes:u8 /*0=f64*/, colorspace:u8,
                      planar:bool, do_swap:bool, swap_first:bool, flavor:bool, endian16:bool, premul:bool, float:bool }
  ```
  `extra_first = do_swap ^ swap_first` can be a method. Keep the raw u32 too because the table matching masks it.
  Note `T_CHANNELS` is 4 bits so nChan <= 15 yet working arrays are 16 wide; `T_EXTRA` is 3 bits (<=7).
- Function pointer typedefs `cmsFormatter16` (u16 working), `cmsFormatterFloat`: replace by traits or `fn` pointer type aliases:
  ```
  type Unroll16 = fn(&FormatInfo, &mut [u16;16], &[u8] /*cursor*/, stride:u32) -> usize /*bytes consumed*/;
  ```
  The returned `cmsUInt8Number*` becomes either a new slice (`&[u8]` tail) or a consumed-byte count. Recommended:
  input functions take `&[u8]` (starting at the current pixel; planar variants need access to `offset + k*Stride`, so
  the slice must extend to the last plane) and return `usize` bytes advanced (for planar formats this is the sample size,
  not the pixel size; the caller keeps its own cursor and plane stride). Output functions take `&mut [u8]` likewise.
  Rust has no `void*`/unions here; the C casts `*(cmsUInt16Number*)accum` are unaligned native-endian reads ->
  `u16::from_ne_bytes([b[i], b[i+1]])`; `*(cmsCIELab*)accum` -> read three f64 with `f64::from_ne_bytes`.
  Chunky Lab/XYZ f64 formats assume `sizeof(cmsCIELab)==24` (3 packed doubles, no padding): hard-code 24.
- A `trait Unroller { fn unroll16(&self, ...); fn unroll_float(&self, ...) }` is possible for the plugin system in
  cmspack-b; for the stock functions in this unit plain `fn` items are fine because they hold no state. Plugin formatters
  (cmspack-b) will be `Box<dyn Formatter>`/trait objects; stock ones can be a zero-sized `enum StockUnroll { ... }` with a
  `match` dispatch, or `fn` pointers in a const table. Prefer an enum for the specialised fast paths so the compiler
  can inline them.
- Memory safety: the C code does unchecked pointer walks. The Rust port must bounds-check (slice indexing) or
  validate once per scanline that `(nChan+Extra)*bytes*width` plus planar stride fits. Differential tests must not feed
  Rust buffers that would make C read out-of-bounds.
- `wIn[]` with `nChan-1` memmove: use `copy_within` / `rotate_left(1)` on `&mut w[..nChan]` (careful nChan==0: C does
  memmove of `(0-1)` = huge u32 size; undefined/never happens because Extra==0&&SwapFirst needs nChan>=1. Guard for nChan==0).

## 4. Numeric fidelity notes (must be bit-exact)

### 4.1 Integer helpers (lcms2_internal.h:125-152)
```c
#define FROM_8_TO_16(rgb) (cmsUInt16Number) ((((cmsUInt16Number) (rgb)) << 8)|(rgb))      // = rgb*257
#define FROM_16_TO_8(rgb) (cmsUInt8Number) ((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)
cmsINLINE cmsS15Fixed16Number _cmsToFixedDomain(int a)  { return a + ((a + 0x7fff) / 0xffff); }
```
- `FROM_8_TO_16`: `(v as u16) << 8 | v as u16` in u16 (no overflow, `v<<8` fits).
- `FROM_16_TO_8`: u32 arithmetic, `x*65281 + 8388608` max 0xffff*65281+8388608 = 4_286_644_736 < 2^32, no overflow; use u32 (not i32).
- `_cmsToFixedDomain` takes `int`; the callers pass a u16-range value so non-negative; the division is C truncation (`/` on
  non-negative ints, same in Rust i32). Result in 0..=0x10000 (65535 -> 65535 + (0x16ffe/0xffff)=65535+1=65536). The
  result is stored in a `cmsUInt32Number alpha_factor`.
- `FomLabV2ToLabV4(x)`: `int a = (x << 8 | x) >> 8;` with x promoted to int: result = `(x*257)>>8`, always <= 0xffff so the
  `if (a > 0xffff)` saturation is dead but harmless; keep it.
- `FomLabV4ToLabV2(x)`: `((x << 8) + 0x80) / 257` in int arithmetic, truncated to u16 (max (0xffff*256+128)/257 = 0xff00 fits).

### 4.2 Flavor reverse and channel placement
- `REVERSE_FLAVOR_16(x) = (u16)(0xffff - x)`. In the float unrollers reverse is `1 - v` (f32 or f64 depending on routine,
  see below), NOT applied through integer math.
- In `Pack4BytesReverse` the reverse is applied AFTER 16->8 conversion on 8-bit: `REVERSE_FLAVOR_8(FROM_16_TO_8(w))`,
  = `0xff - FROM_16_TO_8(w)`. This is not the same as `FROM_16_TO_8(0xffff-w)` in general (rounding differs); the generic
  `PackChunkyBytes` does the opposite (reverse in 16 bits, then FROM_16_TO_8). Preserve each routine's order.
- `index = DoSwap ? (nChan - i - 1) : i` (u32 arithmetic; fine since i < nChan).
- SwapFirst rotation (only when `Extra == 0 && SwapFirst`): after the loop, `wIn[0..nChan]` rotates left by one
  (first element goes last) in unrollers. In packers the memmove goes the other way: bytes [0..nChan-1) shift right one
  and `*swap1 = v` where `v` is the LAST processed `v` (after endian, flavor and premul), i.e. the value written for
  channel i = nChan-1; this is a rotate-right on the already written output. Reproduce: `out[..nChan].rotate_right(1)`
  is equivalent ONLY because the last written element is v; true in all paths. For PackChunkyBytes `*swap1 =
  FROM_16_TO_8(v)` uses v after premul. For PackChunkyWords, `v` is after SwapEndian (the stored value), so rotate-right
  of stored elements is equivalent. Note when nChan==0 `v=0` remains; ignore.

### 4.3 Premultiplied alpha (integer path)
Unroll bytes (UnrollChunkyBytes, UnrollPlanarBytes), initial `alpha_factor = 1`:
```c
if (ExtraFirst) { if (Premul && Extra) alpha_factor = _cmsToFixedDomain(FROM_8_TO_16(accum[0])); accum += Extra; }
else            { if (Premul && Extra) alpha_factor = _cmsToFixedDomain(FROM_8_TO_16(accum[nChan])); }
...
v = FROM_8_TO_16(*accum);
v = Reverse ? REVERSE_FLAVOR_16(v) : v;
if (Premul && alpha_factor > 0) { v = ((cmsUInt32Number)((cmsUInt32Number)v << 16) / alpha_factor); if (v > 0xffff) v = 0xffff; }
```
Quirks to preserve exactly:
1. When `Premul` but `Extra == 0`, alpha_factor stays 1 so every nonzero v becomes 0xffff (`v<<16 / 1` clamped). Do not "fix".
2. Reverse is applied BEFORE un-premultiply in the byte unrollers, but AFTER un-premultiply in `UnrollAnyWordsPremul`/`UnrollPlanarWordsPremul`
   (`wIn[index] = Reverse ? REVERSE_FLAVOR_16(v) : v` after division).
3. alpha_factor == 0 (alpha = 0) leaves v undivided (not zero).
4. `v << 16` is on u32; max 0xffff<<16 < 2^32; no overflow.
5. The word premul unrollers have no `alpha_factor=1` default: they always read alpha (even if `Extra==0`; reading
   `((u16*)accum)[nChan]` is out of the pixel in that case, C UB-ish). In Rust, if Extra==0 treat as reading beyond slice
   -> either panic or define as alpha_factor = _cmsToFixedDomain(0)? Differential tests must avoid Premul with Extra==0 for words.
   Also UnrollAnyWordsPremul has no SwapFirst rotation; UnrollPlanarWordsPremul indexes alpha with `nChan*Stride/2` (Stride is bytes,
   `/2` is integer division on u32, then u16 index).
Pack side (all four generic packers), alpha_factor default 0:
```c
if (Premul) v = (cmsUInt16Number)((cmsUInt32Number)((cmsUInt32Number)v * alpha_factor + 0x8000) >> 16);
```
- alpha_factor is the *destination buffer's existing alpha* (the output pixel's alpha is read from the buffer BEFORE it
  is written by handle-extra-channels; cmsalpha.c copies alpha afterwards). With Extra==0 && Premul, alpha_factor=0 ->
  all channels become 0 (`(v*0+0x8000)>>16 = 0`). `v*alpha_factor` can reach 0xffff*0x10000 = 0xffff0000 < 2^32, +0x8000 still < 2^32;
  use u32 wrapping-safe arithmetic (use `u32` checked in debug: max 0xffff_8000 ok).
- For PackChunkyBytes premul alpha is read as `FROM_8_TO_16(output[0 or nChan])` from the output buffer: the Rust output
  slice must therefore be readable (it is `&mut [u8]`, fine) and the unwritten buffer content matters for tests.
- Order in PackChunkyWords: byteswap, then flavor reverse, then premul multiply (the multiply happens on the swapped value:
  quirk, endian-swapped v is multiplied by alpha; preserve for SwapEndian && Premul).
- PackPlanarBytes/Words: ExtraFirst alpha read at `output[0]`, else at `output[nChan*Stride]` regardless of byte/word (word read
  `*(u16*)&output[nChan*Stride]` unaligned native endian). PackPlanarWords reads alpha WITHOUT byte-swapping even if SwapEndian is set.
  PackPlanarBytes/Words `return Init + sample_size`.

### 4.4 Float / double -> 16-bit (UnrollDoubleTo16, UnrollFloatTo16, UnrollDouble1Chan, Lab/XYZ to 16)
```c
cmsFloat64Number maximum = IsInkSpace(fmt) ? 655.35 : 65535.0;
Stride /= PixelSize(fmt);
v = (cmsFloat32Number) ((cmsFloat64Number*) accum)[i + start];   // UnrollDoubleTo16: v is cmsFloat64Number but assigned via f32 cast!
vi = _cmsQuickSaturateWord(v * maximum);
```
- **UnrollDoubleTo16 truncates each double to f32 first** (`(cmsFloat32Number)` cast, round-to-nearest-even) and then widens
  back to f64 for `v * maximum`. Port as `(x as f32) as f64 * maximum`. UnrollDouble1Chan does NOT narrow (`Inks[0] * 65535.0`).
- UnrollFloatTo16: `v` is f32; `v * maximum` multiplies f32 promoted to f64 by the f64 `maximum` -> f64 product. Port as `(v as f64) * maximum`.
- `maximum`: 655.35 is the f64 literal (not exactly representable; use the same literal `655.35_f64`).
- Planar addressing: `Stride` (bytes) divided by `PixelSize` (u32 integer division) giving element stride; element index
  `(i + start) * Stride` (u32 arithmetic). `start = Extra` if ExtraFirst else 0 (so extra-first planar skips `Extra` planes).
- `_cmsQuickSaturateWord` (lcms2_internal.h:182-195) is bit-trick based and must be ported exactly:
```c
cmsINLINE int _cmsQuickFloor(cmsFloat64Number val) {
    const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5
    union { cmsFloat64Number val; int halves[2]; } temp;
    temp.val = val + _lcms_double2fixmagic;
    return temp.halves[0] >> 16;      // little endian
}
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d) { return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d) {
    d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d); }
```
  Rust: `let t = (val + 103079215104.0).to_bits() as u32 as i32 >> 16;` (low 32 bits of the double, arithmetic shift).
  This rounds `val` to the nearest 1/65536 (ties-to-even from the add) THEN floors, so values within 2^-17 below an
  integer round up. It is NOT `floor()`. The `(u16) _cmsQuickFloor(..) + 32767U` is: truncate int to u16, add 32767u as
  unsigned int, then narrowed to u16 on return. Porting this to a plain `floor()` will differ for ~1 in 130k fractions; use the bit trick
  (also correct on wasm32 LE; the `halves[0]` index is the low word on little endian; wasm is LE). NaN input: `d<=0` false, `d>=65535` false -> falls
  through to QuickFloor with NaN (result is implementation-defined garbage: `to_bits` low word of NaN+magic). Rust port: replicate
  with the same to_bits expression, which is deterministic and matches C on IEEE; tests with NaN are low priority.
- Ink spaces (CMY, CMYK, MCH5..15) are in 0..100%, so the 655.35 scale; gray/RGB/Lab etc use 65535.
- Lab encoders `cmsFloat2LabEncoded` / `cmsFloat2XYZEncoded` live in cmspcs.c (another unit): `UnrollLabFloatTo16` stores f32 into
  `cmsCIELab` (f64 fields) = exact widening. XYZ chunky-f32 path copies each f32 to f64 first.
- UnrollLabDoubleTo16 chunky: advance `sizeof(cmsCIELab) + Extra*8 = 24 + Extra*8`; planar: +8. UnrollXYZ same. Float variants 12 + Extra*4 / +4.
  The planar variants use Stride directly in bytes (no PixelSize division), the generic UnrollDoubleTo16 etc. divide.

### 4.5 u8/u16/f32/f64 -> f32 (float transform path)
```c
// Unroll8ToFloat / Unroll16ToFloat  (v is cmsFloat32Number)
v = (cmsFloat32Number) accum[i+start];  v /= 255.0F;   // or 65535.0F
wIn[index] = Reverse ? 1 - v : v;       // f32 subtraction: 1 is int promoted to float
// UnrollFloatsToFloat
cmsFloat32Number maximum = IsInkSpace(fmt) ? 100.0F : 1.0F;  cmsFloat32Number alpha_factor = 1.0f;
if (Premul && Extra) alpha_factor = (ExtraFirst ? ptr[0] : ptr[nChan(*Stride if planar)]) / maximum;
...
if (Premul && alpha_factor > 0) v /= alpha_factor;
v /= maximum;
wIn[index] = Reverse ? 1 - v : v;
// UnrollDoublesToFloat (f64 maths)
cmsFloat64Number maximum = IsInkSpace ? 100.0 : 1.0; cmsFloat64Number alpha_factor = 1.0;
... v /= alpha_factor; v /= maximum;  wIn[index] = (cmsFloat32Number)(Reverse ? 1.0 - v : v);
```
- Rust: write exactly the same sequence, using f32 ops in f32 routines (no fused ops, no f64 intermediates). Rust f32 `/` and `-`
  are IEEE and not fused/reassociated, so this is bit-exact. Do NOT use `mul_add` or `x * (1.0/255.0)`: division by 255.0F is
  required.
- Premul in the float path: note `Premul && Extra` guard; alpha_factor comes from the input buffer: ExtraFirst-> ptr[0], else
  `ptr[nChan]` (chunky) or `ptr[nChan*Stride]` (planar, Stride already divided by PixelSize). UnrollFloatsToFloat divides alpha by
  maximum (100 for inks) before use; then v is divided by alpha_factor then maximum: two divisions in sequence.
- UnrollLab*/XYZ*ToFloat (C double literals => f64 maths):
```c
wIn[0] = (cmsFloat32Number) (Pt[0] / 100.0);                // Pt is f64 or f32; f32 promoted to f64
wIn[1] = (cmsFloat32Number) ((Pt[1] + 128) / 255.0);
wIn[0] = (cmsFloat32Number) (Pt[0] / MAX_ENCODEABLE_XYZ);   // MAX_ENCODEABLE_XYZ = (1.0 + 32767.0/32768.0) = 1.999969482421875 (exact)
```
  all in f64 then narrowed to f32 once. For the *Float* source variants, `Pt[i]` (f32) is widened to f64 before arithmetic.
  Planar: `Stride /= PixelSize(fmt)` then `Pt[Stride]`, `Pt[Stride*2]`. Chunky advance `(3+Extra)*sizeof(sample)`.
- `lab4toFloat` is all-f32:
```c
cmsFloat32Number L = (cmsFloat32Number) lab4[0] / 655.35F;
cmsFloat32Number a = ((cmsFloat32Number) lab4[1] / 257.0F) - 128.0F;
cmsFloat32Number b = ((cmsFloat32Number) lab4[2] / 257.0F) - 128.0F;
wIn[0] = (L / 100.0F);  wIn[1] = ((a + 128.0F) / 255.0F);  wIn[2] = ((b + 128.0F) / 255.0F);
```
  `655.35F` must be the f32 literal (`655.35_f32`), not f64 narrowed at runtime (same value in Rust since literal parse is correctly rounded;
  note `655.35f32` is the correctly rounded f32 of the decimal, which equals the C compiler's). Keep a-128+128 round trip; do not simplify.
  C compilers with FLT_EVAL_METHOD != 0 (x87) are not the reference; assume SSE2 / ARM64 strict f32. Warn: if the reference C build is compiled with
  `-ffast-math` or `-ffp-contract=fast` (GCC default for non-ISO mode on FMA targets!) the C result could differ. Differential build should
  use `-ffp-contract=off`.

### 4.6 Endianness and alignment
- All `*(cmsUInt16Number*)` reads/writes are native-endian, unaligned (UB in C, fine on x86/wasm). `CHANGE_ENDIAN` is applied when ENDIAN16 flag set,
  i.e. the format is "non-native" 16-bit. Rust: `u16::from_ne_bytes`, then `swap_bytes()` if flag. wasm32 is little-endian, same as the reference.
- `CHANGE_ENDIAN(w)` macro in the Premul unroller operates on a `cmsUInt32Number v` (promoted): `(u16)((v<<8)|(v>>8))` - since v holds a
  u16 value the result is the u16 swap. Port as u16 swap.

## 5. wasm32 / no_std concerns

- Everything operates on in-memory byte buffers; no file I/O, no threads, no time, no allocation (stack arrays `[u16;16]` / `[f32;16]`).
  Fits `lcms-core` (no_std + alloc; this code does not even need alloc).
- No libm dependency: only `+ - * /` and casts. `_cmsQuickFloor` uses union type punning -> `f64::to_bits()` (core).
  Float casts `as f32` / `as u16` saturate in Rust (C UB for out-of-range) but all values here are pre-clamped by `_cmsQuickSaturateWord`
  or are plain widening/narrowing of finite values; narrowing f64->f32 is round-to-nearest-even in both.
- `cmsFloat2LabEncoded` / `cmsFloat2XYZEncoded` (cmspcs.c) are used and use `floor`? (L2Fix4 uses `_cmsQuickSaturateWord`); verify in the cmspcs
  spec whether they need libm; none needed here.
- Unaligned access: wasm32 allows it, but Rust references to u16 into a `&[u8]` would be UB; always go through `from_ne_bytes` on 2-byte subslices.
- 32-bit `usize`: strides and `(i+start)*Stride` are u32 products in C (can wrap for huge strides); in Rust use u32 arithmetic with `wrapping_mul`
  (or checked) then widen to usize for indexing, to match behavior for valid inputs.
- SIMD: this code is scalar; the autovectoriser is not relied on. No cfg(target) branches in this range except `_MSC_VER` pragma and `CMS_USE_BIG_ENDIAN`
  in `_cmsQuickFloor` (drop; Rust uses `to_bits` which is LE-independent when taking the low 32 bits arithmetically: `(bits as u32) as i32`).
- `CMSREGISTER` and `cmsUNUSED_PARAMETER` have no Rust meaning.

## 6. Proposed port units

Dependency order: P0 helpers -> P1 -> P2..P5. Each unit lists C functions.

1. **pack_helpers** (simple, ~120 C lines): CHANGE_ENDIAN, REVERSE_FLAVOR_8/16, FROM_8_TO_16/FROM_16_TO_8/_cmsToFixedDomain (if not already ported
   from lcms2_internal.h), FomLabV2ToLabV4, FomLabV4ToLabV2, IsInkSpace, PixelSize, `FormatInfo` decoder, `quick_floor`/`quick_saturate_word` (shared with other units;
   likely owned by an internal-helpers unit: coordinate). Depends: none. NOTE `_cmsQuickSaturateWord` is **complex** numerically; flag to whoever owns lcms2_internal.h.
2. **unroll16_fixed_bytes_words** (simple, ~330 C lines): Unroll4Bytes*, Unroll3Bytes*, Unroll2Bytes, Unroll1Byte*, UnrollLabV2_8, UnrollALabV2_8, UnrollLabV2_16,
   Unroll4Words*, Unroll3Words*, Unroll1Word*, Unroll2Words (~35 small functions). Mechanical channel-order permutations; a macro or const permutation table can generate them,
   but the symbol set (names) must remain individually addressable for the cmspack-b tables. Depends: pack_helpers.
3. **unroll16_generic_int** (complex, ~250 C lines): UnrollChunkyBytes, UnrollPlanarBytes, UnrollAnyWords, UnrollAnyWordsPremul, UnrollPlanarWords, UnrollPlanarWordsPremul.
   Premul quirks (4.3), stride and swap semantics, differing ExtraFirst rules. Depends: pack_helpers.
4. **unroll_float_to16_and_lab_xyz** (complex, ~330 C lines): UnrollLabDoubleTo16, UnrollLabFloatTo16, UnrollXYZDoubleTo16, UnrollXYZFloatTo16, UnrollDoubleTo16,
   UnrollFloatTo16, UnrollDouble1Chan. Depends: pack_helpers, quick_saturate_word, cmsFloat2LabEncoded/XYZEncoded port (cmspcs unit).
5. **unroll_to_float** (complex, ~430 C lines): Unroll8ToFloat, Unroll16ToFloat, UnrollFloatsToFloat, UnrollDoublesToFloat, UnrollLab{Double,Float}ToFloat, UnrollXYZ{Double,Float}ToFloat,
   lab4toFloat, UnrollLabV2_8ToFloat, UnrollALabV2_8ToFloat, UnrollLabV2_16ToFloat. f32/f64 mix must be replicated exactly. Depends: pack_helpers.
6. **pack16_generic_and_fixed** (complex, ~390 C lines): PackChunkyBytes, PackChunkyWords, PackPlanarBytes, PackPlanarWords (premul in-place alpha, swap-first memmove) +
   Pack6Bytes/6BytesSwap/6Words/6WordsSwap, Pack4Bytes, Pack4BytesReverse (simple tail). Could split the simple Pack6/Pack4 functions into unit 2 (simple, Haiku) if desired; the 4 generic packers stay complex.
   Depends: pack_helpers.

The cmspack-b unit owns the formatter tables and must reference all function names above; agree on one signature type alias in `lcms_core::pack`.

## 7. Suggested differential tests

Harness: build the C library with `-ffp-contract=off -O2` (and also `-O0`), expose a test shim that calls the static functions through
`cmsDoTransform` with identity-ish pipelines, or (better) compile a shim `cmspack_test.c` that `#include "cmspack.c"` and exports wrappers
`unroll16(fmt, input_bytes, stride) -> u16[16]` + `consumed` etc. so the static functions can be called directly with a fake `_cmsTRANSFORM` having
only InputFormat/OutputFormat set. Compare Rust outputs byte-for-byte / bit-for-bit (`f32::to_bits`).

1. **Exhaustive 8-bit helpers**: FROM_16_TO_8 for all 65536 inputs; FROM_8_TO_16 all 256; FomLabV2ToLabV4 all 65536; FomLabV4ToLabV2 all 65536;
   `_cmsToFixedDomain` for 0..=65535 (and FROM_8_TO_16 inputs).
2. **Quick-floor / saturate**: `_cmsQuickSaturateWord` on: all k/65536 offsets near each integer (n - 1/131072, n - 1/131073, n + tiny), -0.0, +-inf, huge values, denormals,
   0.5 +- ulp, 65534.5 +- ulp, 65535 +- ulp, plus 10^7 random doubles in [-10, 66000]. NaN as a smoke case (compare bits of the u16).
3. **Format sweep, 16-bit unrollers/packers**: enumerate the cartesian space of {COLORSPACE in a few incl. ink spaces, CHANNELS 1..8 (and 15), EXTRA 0..7, BYTES 1/2,
   PLANAR, DOSWAP, SWAPFIRST, FLAVOR, ENDIAN16, PREMUL}; for each, run the generic unroller on random buffers (mask out invalid combos that read OOB:
   word premul with Extra==0) and compare `wIn[0..16]` *and* returned pointer offset; for packers, prefill the output buffer with random bytes (alpha readback matters)
   and compare the entire output buffer, including bytes past the pixel (to catch overwrite/memmove mistakes). For planar use several Stride values (nChan..N, non multiples of 2).
   Include all 256 alpha values and all 256/65536-sampled colour values for premul rounding (alpha = 0, 1, 255, 65535 specifically).
4. **Fast-path vs generic equivalence**: assert each fixed function (Unroll4Bytes*, Unroll3Bytes*, Pack4Bytes*, Pack6*) equals C on all 2^8 gray ramp and random pixels; also check Rust fixed == Rust generic
   where C documents them as equivalent (they are NOT identical for Pack4BytesReverse vs PackChunkyBytes+Reverse: record the expected difference).
5. **Float unrollers**: random f32/f64 in [-0.5, 1.5] (and for inks [-50, 150]), special values (0, 1, 100, -0.0, denormals, +-inf, NaN) through UnrollDoubleTo16/UnrollFloatTo16/UnrollDouble1Chan
   (compare u16), and Unroll{8,16}ToFloat/UnrollFloatsToFloat/UnrollDoublesToFloat (compare f32 bits, all 256 and sampled 65536 integer inputs, premul with alpha 0, tiny, 1.0, >1.0, inks).
   Include Reverse and ExtraFirst on/off, planar with Stride.
6. **Lab/XYZ**: L in [-10,110], a/b in [-200,200], f64 and f32, planar and chunky, Extra 0..3 -> compare 16-bit words and advance; XYZ in [-0.5, 2.5]; ToFloat variants compare f32 bits;
   `lab4toFloat` for all 65536 values of each channel (L, a, b separately) and every V2 8-bit / 16-bit input (exhaustive 256 / 65536).
7. **Pointer-advance invariants**: for every function the returned offset equals expected (pixel size or sample size for planar), checked in the sweep above.
8. **End-to-end**: through cmsDoTransform for sRGB->Lab, with formats TYPE_RGB_8, TYPE_BGRA_8, TYPE_CMYK_16_REV, TYPE_GRAY_DBL, TYPE_Lab_DBL planar, premultiplied RGBA (`PREMUL_SH`), comparing whole image output
   once pack-b and the pipeline are ported.
