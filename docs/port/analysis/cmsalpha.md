# Porting spec: cmsalpha (src/cmsalpha.c, 650 lines)

## 1. Overview and role
cmsalpha.c implements the `cmsFLAGS_COPY_ALPHA` feature: after a transform's colour pipeline has run on a
buffer, `_cmsHandleExtraChannels` copies the "extra" (non-colour, e.g. alpha) channels from the input buffer to
the output buffer, converting sample format (8 / 16 / 16-swapped-endian / half / float / double) on the way.
It is called at the end of every standard transform function in cmsxform.c (lines 271, 339, 377, 415, 478, 517,
572, 689) and by the fast_float plugin paths. It works purely on raw byte buffers using the packed format
descriptor (the 32-bit `cmsUInt32Number Format` bitfield) and `cmsStride`. Only one function is exported
(internal API, no CMSEXPORT). Everything else is a static 6x6 conversion table plus offset computations.

Dependencies outside the file: `_cmsTRANSFORM` (fields dwOriginalFlags, InputFormat, OutputFormat, ContextID),
`cmsStride`, `T_*` format macros, `FROM_8_TO_16`, `FROM_16_TO_8`, `_cmsQuickFloor/FloorWord/SaturateWord`
(lcms2_internal.h), `_cmsFloat2Half` / `_cmsHalf2Float` (cmshalf.c), `cmsSignalError`.
No AGENTS.md exists in the repo.

## 2. Function inventory
| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| CHANGE_ENDIAN (macro) | macro | 1 | byte swap u16 | simple | `u16::swap_bytes` |
| _cmsQuickSaturateByte | inline (file-local, non-static inline) | 8 | f64 -> u8 round+saturate | complex | uses `_cmsQuickFloorWord`; see section 4. Emulate exactly |
| trueBytesSize | static | 10 | bytes/channel; 0 (double) -> 8 | simple | |
| copy8/copy16/copy32/copy64 | static | 4x5 | memmove 1/2/4/8 bytes | simple | `copy_from_slice` on fixed-size arrays |
| from8to16, from8to16SE | static | 2x6 | u8 -> u16 (x257), optional byteswap | simple | |
| from8toFLT, from8toDBL | static | 2x5 | n/255 | simple | f32 division for FLT |
| from8toHLF | static | 10 | n/255.0f -> half | simple | calls half::float2half port |
| from16to8, from16SEto8 | static | 2x6 | FROM_16_TO_8 | simple | integer formula, quote below |
| from16to16 | static | 6 | byteswap u16 (16 <-> 16SE) | simple | |
| from16toFLT/DBL, from16SEtoFLT/DBL | static | 4x6 | /65535 | simple | |
| from16toHLF, from16SEtoHLF | static | 2x10 | /65535.0f -> half | simple | |
| fromFLTto8/16/16SE | static | 3x7 | f32*255.0(f64) -> saturate | complex | promoted to f64 multiply; QuickFloor trick |
| fromFLTtoDBL, fromFLTtoHLF | static | 2x7 | widen / to half | simple | |
| fromHLFto8/16/16SE/FLT/DBL | static | 5x10 | half -> ... | complex (8/16/16SE), simple (FLT/DBL) | depends on half2float exactness |
| fromDBLto8/16/16SE | static | 3x7 | f64 -> sat | complex | NOTE `65535.0f` literal (see section 4) |
| fromDBLtoFLT, fromDBLtoHLF | static | 2x7 | narrow | simple | `as f32` |
| FormatterPos | static | 23 | format -> table index 0..5 or -1 | simple | |
| _cmsGetFormatterAlpha | static | 22 | 6x6 dispatch table, error on unknown | simple | enum + match; return Result |
| ComputeIncrementsForChunky | static | 54 | per-extra byte start offset + pixel stride, chunky | complex | swap/doswap/swapfirst order logic |
| ComputeIncrementsForPlanar | static | 53 | same for planar | complex | slightly different guards than chunky |
| ComputeComponentIncrements | static | 14 | dispatch planar/chunky | simple | |
| _cmsHandleExtraChannels | exported (internal) | 110 | main loop, nExtra==1 fast path and general path | complex | raw pointer arithmetic -> slice offsets with bounds checks |

Total: about 45 C functions (counting each converter); 1 exported.

## 3. Data structures -> Rust
- Format descriptor: `u32` bitfield. Provide a `PixelFormat(u32)` newtype with accessors (`bytes()`, `is_float()`,
  `endian16()`, `do_swap()`, `swap_first()`, `planar()`, `extra()`, `channels()`) mirroring T_* masks:
  FLOAT bit 22, SWAPFIRST 14, PLANAR 12, ENDIAN16 11, DOSWAP 10, EXTRA (>>7)&7, CHANNELS (>>3)&15, BYTES &7.
  Likely already defined by the formatter unit; reuse, do not redefine.
- `cmsFormatterAlphaFn(void* dst, const void* src)` -> replace by
  `enum AlphaFmt { U8, U16, U16Se, Half, Flt, Dbl }` plus one function
  `fn convert_alpha(from: AlphaFmt, to: AlphaFmt, dst: &mut [u8], src: &[u8])`, or a `fn(&mut [u8], &[u8])`
  pointer table `[[AlphaFn; 6]; 6]` (static const table, no trait objects needed; plain fn pointers are fine
  and no_std friendly). Choose table-of-fn-pointers to keep one-to-one mapping for differential testing; resolve once
  per call to `handle_extra_channels`, not per sample.
- Unaligned access: C casts `void*` to `uint16_t*` etc. Rust should use `u16::from_ne_bytes([..])` on byte slices
  (native endian; 16SE means "opposite of native"? see below) rather than pointer casts.
- Endianness caveat: `CHANGE_ENDIAN` is an unconditional swap and "16SE" is simply "swapped relative to the
  host-native value", so it is host-endian-relative. wasm32 is little-endian, so identical to x86 C build. Use
  `from_ne_bytes`/`to_ne_bytes` plus `swap_bytes()` (NOT `to_be`) to retain semantic.
- `_cmsTRANSFORM* p`: only 4 fields are read. Port signature as
  `fn handle_extra_channels(flags: u32, in_fmt: PixelFormat, out_fmt: PixelFormat, input: &[u8], output: &mut [u8], pixels_per_line: u32, line_count: u32, stride: &Stride) -> Result<(), Error>`
  or take `&Transform`. The C `in == out` check (in-place) cannot occur with `&[u8]` + `&mut [u8]` simultaneously
  in safe Rust; the caller (in-place transform) must pass a flag `in_place: bool` (or a separate entry point). Document:
  early exit is `InputFormat == OutputFormat && in == out`. If the Rust transform API only permits distinct
  buffers, `in_place` is always false; if it permits in-place via a single `&mut [u8]`, pass `in_place=true`
  and return early.
- C silently returns on errors (no alpha copy) and, for unknown widths, calls `cmsSignalError`
  (cmsERROR_UNKNOWN_EXTENSION, "Unrecognized alpha channel width"). Rust: internal fn returns
  `Result<(), CmsError>`; the transform driver should keep the C behaviour (log/ignore, continue) to stay bit-compatible,
  i.e. errors do NOT abort the transform. Decide: return `Err` and the caller discards it, preserving output.
- Fixed arrays `[u32; cmsMAXCHANNELS]` (16) map to `[u32; 16]` stack arrays; no heap needed. The pointer arrays
  `SourcePtr[]`, `DestPtr[]` become `[usize; 16]` offsets into the slices.
- `cmsStride`: struct of `BytesPerLineIn/Out`, `BytesPerPlaneIn/Out` (u32). Maps to a plain `Copy` struct.

## 4. Numeric fidelity notes
All integer conversions are deterministic. Float paths require care.

1. 8 -> 16: `#define FROM_8_TO_16(rgb) (cmsUInt16Number) ((((cmsUInt16Number) (rgb)) << 8)|(rgb))`
   i.e. `(n as u16) << 8 | n as u16` (= n*257). The 16SE variant byte-swaps this value.
2. 16 -> 8: `#define FROM_16_TO_8(rgb) (cmsUInt8Number) ((((cmsUInt32Number)(rgb) * 65281U + 8388608U) >> 24) & 0xFFU)`
   Use u32 arithmetic with wrapping (max 65535*65281+8388608 < 2^32, no overflow; still use plain u32 ops).
   16SE -> 8 applies `CHANGE_ENDIAN` first then the formula.
3. 8 -> FLT: `*(cmsFloat32Number*)dst = (cmsFloat32Number)(*(cmsUInt8Number*)src) / 255.0f;` (f32 division).
   8 -> DBL: `(double)n / 255.0` (f64 division).
   8 -> HLF: `cmsFloat32Number n = (*(cmsUInt8Number*)src) / 255.0f;` then `_cmsFloat2Half(n)`; f32 division.
4. 16 -> FLT: `(*(cmsUInt16Number*)src) / 65535.0f` (u16 promoted to f32, f32 division). 16 -> DBL: `(double)n / 65535.0`.
   16 -> HLF: f32 `/65535.0f` then Float2Half. 16SE variants swap first.
5. Float -> integer (the subtle part):
   ```c
   cmsINLINE cmsUInt8Number _cmsQuickSaturateByte(cmsFloat64Number d)
   {   d += 0.5;
       if (d <= 0) return 0;
       if (d >= 255.0) return 255;
       return (cmsUInt8Number) _cmsQuickFloorWord(d); }
   cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
   {   d += 0.5;
       if (d <= 0) return 0;
       if (d >= 65535.0) return 0xffff;
       return _cmsQuickFloorWord(d); }
   cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
   { return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
   ```
   `_cmsQuickFloor` uses the 2^36*1.5 magic-number trick (`val + 68719476736.0*1.5`, read the high/low int half of the
   union depending on endianness, `>> 16`), unless `CMS_DONT_USE_FAST_FLOOR` (then `(int)floor(val)`). The magic trick
   computes floor with a 16-bit fractional resolution: `val` is rounded (round-to-nearest-even in the FP add) at 2^-16
   resolution, then truncated by the shift. So values within 2^-17 below an integer round UP to that integer
   (e.g. 3.99999 -> 4). A plain `.floor()` is NOT bit-identical for those near-integer values. The port must
   reimplement `quick_floor` with `f64::to_bits` on `val + 103079215104.0`, take the low 32 bits on little-endian
   (`halves[0]` index chosen by CMS_USE_BIG_ENDIAN: LE uses `halves[0]`, i.e. low word; check lcms2_internal.h
   lines 160-180 when coding) and arithmetic shift right 16 (signed). This helper belongs to a shared
   util module (also used by cmspack/cmsopt etc.); do not duplicate. `+32767U` wraps in u16 after the cast
   (the `(cmsUInt16Number)` cast applies to the floor result before adding; the add is done in unsigned int, then
   truncated on return to u16). Replicate: `((q as u16) as u32 + 32767) as u16`. Because saturated d+0.5 in (0,65535)
   the result is in range anyway.
   Compile-time choice: standard build uses the fast floor; the differential reference build must be checked for
   CMS_DONT_USE_FAST_FLOOR.
6. Multiplier promotion details (must be reproduced exactly):
   - `fromFLTto8`: `n` is f32, `n * 255.0` is f64 multiply (255.0 is a double literal) -> pass to f64 saturator.
   - `fromFLTto16` / `16SE`: `n * 65535.0` f64 multiply.
   - `fromDBLto16` / `16SE`: `n * 65535.0f` : float literal, but since `n` is double the float constant is exactly
     65535.0 (exactly representable), so result identical to `* 65535.0`. No behavioural difference; port as f64.
   - `fromHLFto8/16/16SE`: half -> f32 via `_cmsHalf2Float`, then `n * 255.0` / `65535.0` in f64.
   - NaN: `d += 0.5` -> NaN; `d <= 0` false; `d >= 255` false; falls to QuickFloor of NaN -> undefined/implementation-defined
     in C (on x86: magic add gives NaN bits; int halves garbage). Rust: result is implementation-specific; recommend
     explicit handling matching x86 observed behaviour only if tests show it; otherwise treat as 0 and document
     the deviation. Add a differential test to see what the C build yields.
   - Infinity saturates to 255/65535; -inf to 0.
7. FLT -> DBL: exact widening. DBL -> FLT: `(float)n` round-to-nearest-even (Rust `as f32` is same).
8. Half conversions: `_cmsFloat2Half` / `_cmsHalf2Float` live in cmshalf.c (table based, in lcms: lookup tables with
   mantissa/exponent/offset/base/shift tables). The port must call the bit-exact port of those; this spec's
   output depends on it. Do NOT use `half` crate rounding without verifying it equals lcms tables (lcms Float2Half uses
   truncation-style tables with specific rounding; verify). Under `CMS_NO_HALF_SUPPORT` the converters are no-ops and the HLF
   table slot is absent (FormatterPos skips 2-byte float -> returns -1 -> unrecognized). Port: always enable half
   (decision needed; default build has half support).
9. copy8/16/32/64: `memmove` byte-exact copies. Note copy16 is used for 16->16 same endianness AND for HLF->HLF;
   copy32 for FLT->FLT; copy64 for DBL->DBL. Note that 16 <-> 16SE uses `from16to16` (byte swap).
10. Offsets and strides (all `cmsUInt32Number` arithmetic, wraps mod 2^32 in C; accumulations into size_t):
    - Chunky: `pixelSize = channelSize * total_chans`; increments for each extra channel = pixelSize.
      channels[i] = DOSWAP ? total-i-1 : i; SWAPFIRST rotates left by one (only `total_chans > 1`); then
      multiplied by `channelSize` (only when channelSize > 1); start offset of extra i = `channels[i + nchannels]`.
      Note: with DOSWAP the extra channels (which are the highest index) get the lowest slots - this is intended
      ("ENDIAN swap"): e.g. BGRA from DOSWAP: channels = [3,2,1,0] and extras read channels[3] = 0. Replicate literally,
      do not "fix".
    - Planar: increments = `channelSize` (distance between successive pixels in the same plane); channels array same
      logic, but SWAPFIRST guard is `total_chans > 0` (vs `> 1` in chunky; no behavioural difference since with 1
      channel the rotation is a no-op) and offsets are multiplied by `BytesPerPlane` unconditionally.
    - Sanity: `total_chans <= 0 || total_chans >= cmsMAXCHANNELS` returns FALSE (16 or more total channels rejected; the
      u32 `<= 0` is `== 0`). nchannels (<=15) + extra (<=7) can reach 22.
    - Note `ComponentPointerIncrements` / `ComponentStartingOrder` are written only for i < extra; rest uninit
      (never read).
    - Per-line advance: `SourceStrideIncrement += BytesPerLineIn` as size_t (no 32-bit wrap); in Rust use `usize`
      (32-bit on wasm32!). Large images (>4 GiB) cannot exist on wasm32; but intermediate `u32` products in offsets
      (channels[i] * BytesPerPlane) must be computed in u32 wrapping to match C or in usize checked; choose checked
      and return Err on overflow (deviation only on pathological input).
11. Early-exit order matters for observable behaviour: (a) flag COPY_ALPHA not set; (b) `InputFormat == OutputFormat && in == out`;
    (c) nExtra mismatch; (d) nExtra == 0; (e) increments failure input then output; (f) unknown formatter (signals error).
    Note (f) signals the error after (e); in (a)-(e) no error is signalled.
12. Mixed formats: it uses T_EXTRA of both formats but the sample width of in/out formats comes from the whole
    Format (colour channel width), i.e. the alpha sample type == the pixel's channel type.
13. The converters process one sample at a time; no SIMD in this file. Keep scalar. Optionally add specialised loops
    later but they must remain bit-identical.

## 5. wasm32 / no_std concerns
- No I/O, no threads, no libc beyond memmove/memset: pure core. `f64::floor` is not in `core` on no_std (it is std-only
  until recently); this code does not need it because quick_floor uses the bit trick. If `CMS_DONT_USE_FAST_FLOOR`
  parity is desired, use `libm` or a manual floor.
- No allocation required.
- usize is 32 bits on wasm32: cast all offset math carefully (u32 -> usize lossless on wasm32, but on 64-bit hosts fine).
  Use `checked_add/mul` and slice bounds checks; out-of-range -> return Err (C would corrupt memory).
- Unaligned reads: use `from_ne_bytes`; wasm tolerates unaligned loads but Rust refs to u16/f32 at odd addresses are UB.
- Endianness: wasm32 is little-endian; the C union-based quick_floor picks `halves[1]` vs `halves[0]` by platform
  (check the macro `CMS_USE_BIG_ENDIAN`); on Rust use `#[cfg(target_endian)]`-independent `to_bits()` arithmetic
  (`(bits & 0xFFFF_FFFF) as i32` is the LE low word).
- Float semantics: wasm f32/f64 arithmetic is IEEE-754 strict, no x87 extended precision, so matches SSE2 C builds.
  The C build must not use `-ffast-math`/FMA contraction (a*b+c fused) on these paths; there are no a*b+c patterns here
  except `n*255.0 + 0.5` inside the saturate helpers (`d += 0.5` is a separate statement after the multiply passed as a
  parameter; a compiler could contract after inlining on FMA targets such as aarch64/macOS arm64!). The reference C build
  used for differential tests must be compiled with `-ffp-contract=off` or the Rust port will differ by 1 ULP on rare values.
  Rust never contracts automatically.
- Half support: port needs the cmshalf tables (const arrays, fine for no_std).

## 6. Proposed port units
Unit A: `lcms_core::alpha::convert` (simple, ~250 C LOC)
 - AlphaFmt enum / FormatterPos / table, all the from*/copy* converters except the float->int quantisers
   (from8*, from16*, from16SE*, fromFLTtoDBL, fromFLTtoHLF, fromHLFtoFLT/DBL, fromDBLtoFLT/HLF, copy*).
 - Depends on: half-float port (cmshalf), PixelFormat accessors.
 - Rating: simple (Haiku).

Unit B: `lcms_core::alpha::quantize` (complex, ~100 C LOC)
 - `_cmsQuickSaturateByte`, use of `_cmsQuickSaturateWord/_cmsQuickFloorWord/_cmsQuickFloor` (shared util, may already
   exist elsewhere), fromFLTto8/16/16SE, fromDBLto8/16/16SE, fromHLFto8/16/16SE.
 - Depends on: shared fast-floor util, half2float.
 - Rating: complex (Sonnet) - bit-exact floor trick and f64 promotion.
 - Units A and B share the dispatch table, so B must expose fns that A's table references (or merge table into B/C).

Unit C: `lcms_core::alpha::layout` (complex, ~130 C LOC)
 - trueBytesSize, ComputeIncrementsForChunky, ComputeIncrementsForPlanar, ComputeComponentIncrements.
 - Depends on: PixelFormat. Rating: complex (swap/rotate semantic, easy to get subtly wrong).

Unit D: `lcms_core::alpha::handle_extra_channels` (complex, ~110 C LOC)
 - `_cmsHandleExtraChannels` with nExtra==1 fast path and general path, early-outs, error signalling.
 - Depends on A, B, C, Stride, Transform flags. Rating: complex (pointer arithmetic -> safe indexing, in-place API design).

Order: C and (A+B) in parallel -> D. Pragmatically A and B can be one Sonnet unit if desired.

## 7. Suggested differential tests
Build a C harness (test-only FFI to the C static lib, or a C tool dumping vectors) since the converters are static;
easiest is to drive `_cmsHandleExtraChannels` indirectly via `cmsDoTransform`/`cmsDoTransformLineStride` with
`cmsFLAGS_COPY_ALPHA`, using an identity-like profile pair (e.g. sRGB->sRGB, Lab2/Gray) so colour output is
ignored and only alpha bytes are compared; or compile a harness that `#include "cmsalpha.c"` to expose statics.
1. Exhaustive: all 256 u8 values and all 65536 u16 values (native and swapped) through every one of the 6x6 pairs
   (when reachable), compare output bytes.
2. Float/double -> int quantisers: dense sweep including: exact k/255, k/65535, k+0.5 boundaries +/- 1 ULP, values just
   below integers (e.g. n*255 = 3.99999 to exercise the 2^-16 magic floor), negatives, > 1.0, -0.0, +/-inf, NaN,
   subnormals; 10^7 random f32 bit patterns and random f64 values.
3. Half: all 65536 half bit patterns -> 8/16/16SE/FLT/DBL; and f32 sweep -> half (all 2^32 feasible offline, or 10^8 random).
4. Layout: for every combination of {chunky, planar} x DOSWAP x SWAPFIRST x channel bytes (1,2,4,dbl) x nchannels (1..15)
   x extra (0..7) (skipping total >= 16) call ComputeIncrements and compare start offsets / increments (via harness
   including the .c file), and `total_chans` 0/15/16 boundary.
5. End-to-end: RGBA8 -> RGBA16, RGBA8 -> BGRA8 (DOSWAP), ARGB (SWAPFIRST), planar RGBA, CMYK+2 extra channels
   (general path), 1-pixel and multi-line images with padded strides (BytesPerLine > pixels*pixelSize,
   BytesPerPlane padding), LineCount = 0 / PixelsPerLine = 0.
6. Early-out cases: flag off, nExtra mismatch in/out (alpha must not be touched, buffer sentinel bytes preserved),
   in-place identical formats, unknown format combination (e.g. Float with 3 bytes) -> output unchanged and error signalled.
7. Guard that colour channel bytes are never written by alpha copy (use sentinel fill 0xAA in output and check).
8. Run the C reference under both fast-floor and `CMS_DONT_USE_FAST_FLOOR`, with `-ffp-contract=off`, and record which
   one the golden vectors correspond to.
