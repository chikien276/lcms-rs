# Porting spec: cmsps2 (src/cmsps2.c, 1635 lines)

## 1. Overview and role

`cmsps2.c` generates PostScript Level 2 colour-management resources from an ICC profile:

* **CSA** (Color Space Array): `/CIEBasedA` (gray), `/CIEBasedABC` (RGB matrix-shaper), `/CIEBasedDEF` / `/CIEBasedDEFG` (3/4-channel CLUT, Lab-based), or a named-colour list (`<< (colorlistcomment) ... >>`).
* **CRD** (Color Rendering Dictionary): always a CLUT in Lab to device (`/ColorRenderingType 1`, `/RenderTable`), or an HP spot table for named-colour profiles.

It is a pure text *sink* at the end of the pipeline. It consumes: profile reading (`cmsReadTag`, `_cmsReadInputLUT`, `cmsDetectBlackPoint`, `_cmsReadMediaWhitePoint`), transform creation (`cmsCreateMultiprofileTransform*`, `cmsDoTransform`), pipeline optimisation (`_cmsOptimizePipeline` with `cmsFLAGS_FORCE_CLUT`), CLUT sampling (`cmsStageSampleCLut16bit` in `SAMPLER_INSPECT` mode), tone-curve inspection (`cmsEstimateGamma`, `cmsIsToneCurveLinear`, `Table16`), and the IO handler (`cmsIOHANDLER`, `_cmsIOPrintf`, NULL and memory IO handlers). Nothing feeds back into colour processing.

Public API (3 exported): `cmsGetPostScriptColorResource`, `cmsGetPostScriptCRD`, `cmsGetPostScriptCSA`. Output is ASCII text. The accuracy-critical part is the quantisation of the CLUT to 8-bit hex and the number formatting; everything else is fixed text.

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `Word2Byte` | static | 4 | u16 to u8 via `floor(w/257.0+0.5)` | simple | See section 4. Use f64 math exactly. Could be integer `(w+128)/257` and is provably equal for all u16, but add an exhaustive test over 65536 values. |
| `WriteByte` | static | 10 | write `%02x`, track global column, wrap at >60 | simple | Global `_cmsPSActualColumn` becomes writer state (section 3). |
| `RemoveCR` | static | 12 | copy to static 2048 buf, replace `\n`/`\r` with space | simple | Return `String`. Truncate to 2047 bytes. Static buffer disappears. Callers pass 255-byte ASCII (<=255 chars). |
| `EmitPSEscaped` | static | 20 | PS string escaping: `\\ ( )` get backslash, `<0x20` or `>=0x7F` get `\%03o` | simple | Byte-wise on `&[u8]`, not `char`. |
| `EmitHeader` | static | 27 | `%!PS-Adobe-3.0` header, description/copyright, `ctime` timestamp | simple | **Non-deterministic (time)**. no_std has no clock: take an injectable `Timestamp`/string (see section 5). Truncate desc/copyright to 255 ASCII chars via `cmsMLUgetASCII` equivalent (non-ASCII becomes '?'). |
| `EmitWhiteBlackD50` | static | 10 | `/BlackPoint [%f %f %f]`, `/WhitePoint` (D50) | simple | `%f` is 6 decimals. Must match C `printf` rounding (round-half-even on the exact binary value). |
| `EmitRangeCheck` | static | 5 | fixed string | simple | Constant. |
| `EmitIntent` | static | 15 | intent number to name | simple | `enum Intent`, unknown gives "Undefined". Take `u32` from callers since intent can be arbitrary. |
| `EmitLab2XYZ` | static | 17 | fixed Lab to XYZ PS block | simple | Constants. |
| `Emit1Gamma` | static | 70 | one curve: `{ 1 } bind` / `{ %g exp } bind` / 16-bit table interpolation code | complex | Needs `%g` formatting of f64 and `cmsEstimateGamma(Table,0.001)` bit-exact (lives in cmsgamma.c, a dependency). Table path is reached only if estimate returns <= 0 (the -1 failure value). 10 values per row. |
| `GammaTableEquals` | static | 5 | compare Table16 arrays | simple | slice `==`. |
| `EmitNGamma` | static | 20 | emit n curves, `dup` for equal consecutive | simple | Stops silently (no error) at a NULL curve. Compares against previous curve `g[i-1]` (not first). |
| `OutputValueSampler` | static | 75 | CLUT-inspect callback; writes row/major/minor brackets and bytes, FixWhite fixup | complex | Stateful; format-string-as-data; white fixup uses `_cmsEndPointsBySpace`. See section 4. |
| `WriteCLUT` | static | 40 | writes `[ n n n [` header, drives sampler, closes | complex | Depends on `cmsStageSampleCLut16bit` iteration order and clut `nSamples`. `PostMin`, `PostMaj` are printed *as format strings* (contain no `%`). |
| `EmitCIEBasedA` | static | 25 | gray CSA | simple | |
| `EmitCIEBasedABC` | static | 35 | RGB matrix-shaper CSA | simple | Matrix printed **transposed**: for i in 0..3 prints `M[i], M[i+3], M[i+6]` at `%.6f`. |
| `EmitCIEBasedDEF` | static | 60 | DEF (3ch) / DEFG (4ch) CSA from pipeline | complex | Walks stage list, `mpe->Next`. Output order depends on stages present. Note "]" is written after `/Table` even if WriteCLUT wrote nothing. |
| `ExtractGray2Y` | static | 25 | builds a 256-entry curve by transforming gray8 to XYZ double | complex | Needs full transform engine with `cmsFLAGS_NOOPTIMIZE`, `_cmsQuickSaturateWord`. |
| `WriteInputLUT` | static | 80 | Profile to Lab4 transform; 1ch gray, 3/4ch DEF | complex | Clones transform's `Lut`, forces CLUT, calls `_cmsOptimizePipeline` (opt pipeline output must be bit-exact). Error paths leak-free in Rust automatically. |
| `GetPtrToMatrix` | static | 5 | stage `Data` as matrix doubles | simple | Becomes an accessor on a `Stage` enum. |
| `WriteInputMatrixShaper` | static | 40 | gray or RGB matrix-shaper CSA; scales matrix by `MAX_ENCODEABLE_XYZ` | complex (small) | Numeric: multiply by `1.0 + 32767.0/32768.0`. |
| `WriteNamedColorCSA` | static | 50 | named colour list in Lab (`%.3f`) | simple | Uses transform with `TYPE_NAMED_COLOR_INDEX` to Lab dbl. |
| `GenerateCSA` | static | 55 | CSA dispatcher | simple | Returns `UsedSpace` or 0. Error becomes `Result`. |
| `EmitPQRStage` | static | 70 | Bradford / BPC / absolute PQR strings | simple | Only dynamic part: `%g` of white point X/Y/Z. Strings must be byte-identical (note `%%` in format strings become single `%` in output). |
| `EmitXYZ2Lab` | static | 20 | fixed XYZ to Lab PS block | simple | Note it uses `256 div` (not 255) in EncodeABC: preserve. |
| `WriteOutputLUT` | static | 120 | CRD generation (Lab to Profile, forced CLUT, optimise, emit) | complex | See sections 4 and 6. |
| `BuildColorantList` | static | 20 | join up to cmsMAXCHANNELS (16) values `%.3f` of `Out[j]/65535.0` | simple | Buffers 31 chars each, fine. |
| `WriteNamedColorCRD` | static | 55 | HP spot table for named colours | simple | Transform to device with `NULL` output profile (named-colour to device). |
| `GenerateCRD` | static | 45 | CRD dispatcher plus header/footer | simple | |
| `cmsGetPostScriptColorResource` | exported | 25 | switch on Type; anything not CSA is CRD | simple | `Type` enum; default is CRD. |
| `cmsGetPostScriptCRD` | exported | 22 | allocates NULL/mem IO handler, calls above | simple | Buffer None means size-only (NULL IO handler). |
| `cmsGetPostScriptCSA` | exported | 25 | same for CSA | simple | |

Totals: 29 functions (3 exported, 26 static). Plus one typedef struct and one static global.

## 3. Data structures and Rust mapping

* `cmsPsSamplerCargo` (Pipeline `_cmsStageCLutData*`, `cmsIOHANDLER* m`, FirstComponent/SecondComponent `int`, PreMaj/PostMaj/PreMin/PostMin `const char*`, FixWhite, ColorSpace). Map to a private struct `PsSampler<'a, W: PsWrite>` borrowing `&'a CLutData`, `&'a mut PsWriter<W>`, `&'static str` for the four delimiters, `first: i32` / `second: i32` (-1 sentinel; keep as `i32`/`Option<u16>`, comparison is `In[0] != (int)First`), `fix_white: bool`, `color_space: ColorSpaceSignature`. The sampler is a closure `FnMut(&[u16], &mut [u16]) -> bool` passed to the CLUT sampling function (that function is owned by the stage/pipeline unit).
* `static int _cmsPSActualColumn`: process-global in C (not thread safe, not reset between resources; only reset to 0 at the start of each major block in the sampler). In Rust make it a field `column: u32` of `PsWriter`. Behaviour difference: C leaks the value across calls. Initial value at the start of a CRD is whatever the previous call left; since WriteCLUT's first major block resets it to 0 before any `WriteByte`, no visible difference. Document this in the code.
* `cmsIOHANDLER*`: replace by `PsWriter` wrapping a `Vec<u8>` / `&mut [u8]` / counting sink. Behaviours to keep: (a) NULL handler counts bytes (u32 overflow returns FALSE; ignore); (b) memory handler **truncates** silently when the buffer is full, and `UsedSpace` is the number of bytes actually written (`Pointer` max), so return value is min(total, buf_len) in effect; (c) `_cmsIOPrintf` fails (returns FALSE, writes nothing) if a single formatted chunk is >= 2047 bytes. Return values of `_cmsIOPrintf` are ignored by this file, so a failing write is silently dropped. With the chunks in this file only `EmitPQRStage` BPC strings (<2047) and gamma `[` lines (short) occur; no chunk exceeds the limit, so a plain `write_str` is faithful. Also note `_cmsIOPrintf` replaces `,` by `.` post-formatting (locale); Rust formatting is locale-free, but remember ColorName strings pass through `EmitPSEscaped` -> `%c`, and a literal `,` in a colour *name* is converted to `.` in C! Replicate that (apply `,`->`.` for every emitted chunk, including names and the description/copyright header lines).
* `cmsHPROFILE`, `cmsHTRANSFORM`, `cmsPipeline`, `cmsStage`: owned types from other units. `Stage.Data` void* becomes `enum StageData { Matrix(..), CurveSet(Vec<ToneCurve>), CLut(CLutData), ... }`. The code reaches into `Pipeline->Elements`, `mpe->Next`, `mpe->Type`, `mpe->Data`, `_cmsTRANSFORM->Lut`. Rust: `Pipeline::stages() -> &[Stage]` iteration and `Transform::pipeline() -> &Pipeline` (needs `pub(crate)` access).
* `cmsPipelineDup` result freed by hand: becomes a `Pipeline` value (clone), dropped automatically. `_cmsOptimizePipeline(ctx, &mut Lut, Intent, &mut InFormat, &mut OutFormat, &mut Flags)` takes in/out params: Rust `&mut Pipeline, &mut u32, &mut u32, &mut u32` returning `bool`/`Result`. Note `dwFlags` is modified by `|= FORCE_CLUT` and later `dwFlags & NODEFAULTRESOURCEDEF` is read; harmless but copy semantic must be local.
* `OutputFormat`/`InputFormat` `u32` pixel format words stay `u32` newtype/bitfield helpers (`T_CHANNELS`).
* Error handling: `cmsSignalError` + return 0 becomes `Result<u32, PsError>` internally. Public API: the C API returns 0 on any failure, so keep `fn get_postscript_crd(...) -> Result<u32, Error>` with `Err` mapping to the C's 0 (differential harness maps Err to 0).
* ContextID: `cmsContext` threading goes away (or a `&Context` in the signature if lcms-core retains contexts for per-thread plugin state; this file only passes it down).

## 4. Numeric fidelity notes

1. **Word2Byte**
```c
return (cmsUInt8Number) floor((cmsFloat64Number) w / 257.0 + 0.5);
```
   Use `((w as f64) / 257.0 + 0.5).floor() as u8`. Do not use f32 or `round()` (round() is half-away; value 0.5 exactly cannot occur but keep floor). Test exhaustively all 65536.

2. **Number formatting** (biggest risk). Output uses C `printf`: `%f` (6 decimals) for black/white points (BlackPoint is a cmsCIEXYZ double); `%.6f` matrix; `%.3f` Lab and colorants; `%g` for gamma and white X/Y/Z in absolute PQR; `%d` for u16 table values, and nSamples; `%02x`; `%03o`; `%s`; `%c`. Rust `format!("{:.6}")` produces correctly rounded exact-decimal output, same as glibc/musl/macOS (all correctly round the exact binary value, ties-to-even on exact ties), so `{:.N}` is acceptable; verify negative zero (`-0.000000` printed by C for tiny negatives, Rust prints `-0.000000` too since 1.53? Test explicitly; `-0.0` in Rust `{:.6}` prints `-0.000000` on current stable). `%g` is not in Rust: implement `fmt_g(f64, precision=6)` (strip trailing zeros, choose exponent vs fixed by exponent X with `P > X >= -4`, exponent at least two digits `e-05`, `e+10`). inf/nan: `inf`/`nan`/`-nan`; gamma is finite positive here, white point could be anything from a profile, so handle non-finite as C does (`inf`, `-inf`, `nan`; sign of nan platform-specific, ignore). Put `fmt_g` in a shared util; used by `Emit1Gamma` and `EmitPQRStage` only.

3. **Gamma estimation** (`Emit1Gamma`): `gamma = cmsEstimateGamma(Table, 0.001)`; `if (gamma > 0)` emit `{ %g exp } bind `. This is a least-squares/regression on the curve in cmsgamma.c; bit-exactness of `%g` with 6 significant digits will hide small errors but a 1-ulp difference can flip the 6th digit rarely. Port `cmsEstimateGamma` verbatim with the same operation order. Linear check `cmsIsToneCurveLinear` is also from cmsgamma.c. The table branch (`gamma <= 0`, meaning estimate returned -1) uses `Table->Table16` raw u16 values; format `"%d "` and newline-plus-two-spaces before every index divisible by 10.

4. **Sampler** (`OutputValueSampler`), inputs are u16 grid node coordinates:
```c
if (sc->FixWhite) {
    if (In[0] == 0xFFFF) {
        if ((In[1] >= 0x7800 && In[1] <= 0x8800) && (In[2] >= 0x7800 && In[2] <= 0x8800)) {
            ... _cmsEndPointsBySpace(sc->ColorSpace, &White, &Black, &nOutputs) ... Out[i] = White[i];
```
   If `_cmsEndPointsBySpace` fails (unsupported colour space) the sampler **returns 0 immediately**, which terminates the sampling loop (and nothing more is emitted for that and later nodes; WriteCLUT still writes the closers). Keep. The grid node coordinates fed to the sampler come from `cmsStageSampleCLut16bit`: `In[t] = _cmsQuantizeVal(Colorant, nSamples[t])`, and `Out` is the table value *as is* (INSPECT mode, no write-back). The sampler modifies `Out` only for the fixup, which is not written back (mode INSPECT). Row detection compares `In[0] != sc->FirstComponent` with an `int` sentinel -1; `In[0]` u16 promotes to int so never equals -1.

   For 3ch inputs: the major block is `<...>\n` (PreMaj `<`, PostMaj `>\n`, PreMin/PostMin empty strings); for 4ch (DEFG) majors are `[...]\n` and minors `<...>\n`. In the CRD case PreMaj `<`, PostMaj `>\n`, minors empty, with `FixWhite` per flags. Because `WriteByte` wraps at column > 60 (after 2 more chars), the wrapped line length is 62 hex chars max ("> MAXPSCOLS" check happens after adding 2, so lines break when column becomes 62). Reproduce `column += 2; if column > 60 { "\n"; column = 0 }` exactly. Note the wrap newline is emitted *after* the byte even at the last byte, so the output may contain `\n` immediately before the closing `>`.

   The number of values emitted per node is `Pipeline->Params->nOutputs` (not `Out` length). `Out` holds `MAX_STAGE_CHANNELS` (128) u16s in C; in Rust ensure the buffer passed is at least nOutputs.

5. **Matrix scaling** (`WriteInputMatrixShaper`):
```c
for (i..3) for (j..3) Mat.v[i].n[j] *= MAX_ENCODEABLE_XYZ;   // (1.0 + 32767.0/32768.0)
```
   Plain f64 multiplication in row-major order of the stage's `Double` array. Then printed in transposed order with `%.6f`.

6. **ExtractGray2Y**: for i in 0..256 `cmsDoTransform` gray8 to XYZ double with NOOPTIMIZE, then `Table16[i] = _cmsQuickSaturateWord(XYZ.Y * 65535.0)`. `_cmsQuickSaturateWord(d)`: `d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d);` where QuickFloorWord is `_cmsQuickFloor(d - 32767.0) + 32767` (magic number rounding, bit hack with 68719476736.0*1.5). Port the exact helper from lcms_core (not `as u16`, though results agree for finite values; the hack floors via the double-magic trick; test it). Result depends on whole transform engine (gray TRC + XYZ profile, unoptimised pipeline, float path or 16-bit path?). TYPE_GRAY_8 to TYPE_XYZ_DBL with NOOPTIMIZE uses the generic float pipeline evaluation; match the C library's chosen formatter (`_cmsFormatter16`/Float) exactly.

7. **Black point**: `cmsDetectBlackPoint(&BP, hProfile, Intent, 0)` returns an XYZ; CSA matrix-shaper path uses `INTENT_RELATIVE_COLORIMETRIC` always, CLUT path uses the actual `Intent`, CRD uses `Intent`. Black point detection has heavy numerics (transform eval + Lab clamping) but lives in cmssamp.c, a dependency.

8. **Absolute colorimetric CRD**: the Lab to profile transform is built with `RelativeEncodingIntent` (absolute becomes relative); `lFixWhite` forced FALSE for absolute; `_cmsReadMediaWhitePoint` white printed `%g`.

9. **Optimisation**: `_cmsOptimizePipeline(.., &InFrm=TYPE_Lab_16, &OutputFormat, &dwFlags |= FORCE_CLUT)` must choose the CLUT resampling optimiser (`OptimizeByResampling`) and produce the same grid size (`_cmsReasonableGridpointsByColorspace(ColorSpace, dwFlags)`: 33 for RGB/Lab, 17/23 for CMYK, etc. depending on flags and `cmsFLAGS_HIGHRESPRECALC`/`LOWRESPRECALC`) and same table values; the post-linearisation/prelinearisation curve stages that the optimiser may add (`first->Type != cmsSigCLutElemType` -> error "Cannot create CLUT, revise your flags!") — note for CRD, `first` is checked and if NOT a CLUT the function **returns FALSE after writing a partial CRD** ("<<", "/ColorRenderingType 1", ... "/RenderTable ") to the io; the buffered partial output remains but the return is 0. For CSA DEF, the stage list may be CurveSet + CLUT (+ maybe more); only the *first* CurveSet and following CLUT are emitted; trailing stages are ignored. For CSA 3/4ch `_cmsOptimizePipeline`'s return value is ignored, and `Pipeline->Elements` could be NULL after... `cmsStageInputChannels(mpe)` on NULL would crash in C (undefined); in Rust return Err.

10. **BuildColorantList**: `snprintf("%.3f", Out[j] / 65535.0)` (f64 division) joined with a single space; nColorant clamped to 16.

11. **ctime**: `"%% Created: %s"` + `ctime()` output like `Thu Nov 30 12:34:56 2026\n` local time (TZ dependent). Differential tests must mask or inject this line.

## 5. wasm32 / no_std concerns

* **Time**: `time()`/`ctime()` unavailable in no_std (and wasm32-unknown-unknown has no clock; `Date.now()` via JS). Design: the core function takes a `created: &str` (already formatted `ctime`-style, without trailing newline) or an optional provider trait `trait Clock { fn ctime(&self) -> String; }`. lcms-std supplies a `chrono`/libc-based one (`ctime` format `%a %b %e %H:%M:%S %Y`, day-of-month padded with a space, to match C), lcms-wasm supplies `Date`. Provide a `NoClock` that prints a fixed string for tests.
* **Static mutable buffers**: `RemoveCR`'s `static char Buffer[2048]` and `_cmsPSActualColumn` global are non-reentrant. Eliminate (return `String`, state in writer). No unsafe globals in the port.
* **Formatting**: `core::fmt` handles `{:.6}`, `{:02x}`, `{:03o}`; `%g` must be implemented by hand (no_std, no libm needed for formatting, but `f64::floor` etc. in no_std require `libm`; `Word2Byte` uses floor: either integer equivalent `((w as u32 * 2 + 257) / 514)`—verify equal by exhaustive test—or `libm::floor`). Same concern applies to gamma/`cmsEstimateGamma` (pow/log/exp in other units).
* **Allocation**: uses `alloc::{String, Vec}` only. Fixed C stack buffers (`char DescASCII[256]`, `ColorName[cmsMAX_PATH]` = 256, `Colorant[512]`) become `String`/`Vec`; honour the truncation limits to preserve output (ColorName is capped at 255 chars by `cmsNamedColorInfo`; description at 255).
* **IO**: only memory buffers or counting sink — fits lcms-core. No file IO, no threads. `rayon`/threads are not used here (but the CLUT optimiser it calls could be).
* **Buffer API**: C API takes `(void* Buffer, u32 len)`; Rust: `fn get_postscript_crd(.., out: Option<&mut [u8]>) -> Result<u32>` or two functions (`*_size`, `*_into`, plus a convenience `Vec<u8>` variant for wasm-bindgen returning `String`/`Uint8Array`). Preserve truncation semantics for fixed buffers (returns the truncated used size; remaining writes that fit are still written because MemoryWrite clamps `size`—actually it clamps *each* write to remaining space, so once full nothing more is added; `UsedSpace` == buffer length).
* No `setlocale` concerns, but replicate the `,`->`.` replacement (section 3) only if an input string contains a comma.
* No `SIMD`, no `unsafe` needed. `cmsMAX_PATH` = 256, `cmsMAXCHANNELS` = 16.

## 6. Proposed port units

Module: `lcms_core::ps2` (file `ps2.rs`, possibly split into `ps2/{fmt,emit,crd,csa}.rs`).

| unit | functions | complexity | est. C LOC | depends on |
|---|---|---|---|---|
| **ps2_writer_fmt** | `Word2Byte`, `WriteByte` (+ column state), `RemoveCR`, `EmitPSEscaped`, `fmt_g` helper, `PsWriter` (NULL/mem sink with truncation, `,`->`.`), `EmitHeader` (+Clock trait), `EmitIntent`, `BuildColorantList` | simple | ~170 | IO handler (cmsio0), MLU ASCII getter (cmsnamed), tag reading |
| **ps2_static_emit** | `EmitWhiteBlackD50`, `EmitRangeCheck`, `EmitLab2XYZ`, `EmitPQRStage`, `EmitXYZ2Lab`, `EmitCIEBasedA`, `EmitCIEBasedABC` | simple | ~200 | ps2_writer_fmt, D50 constants, media white point reader |
| **ps2_gamma_clut** | `Emit1Gamma`, `GammaTableEquals`, `EmitNGamma`, `OutputValueSampler` (+`PsSampler`), `WriteCLUT`, `EmitCIEBasedDEF` | complex | ~270 | ps2_writer_fmt, ps2_static_emit, tone curves (`cmsEstimateGamma`, `cmsIsToneCurveLinear`), CLUT sampler `cmsStageSampleCLut16bit` + `_cmsEndPointsBySpace`, pipeline stage accessors |
| **ps2_csa** | `ExtractGray2Y`, `WriteInputLUT`, `GetPtrToMatrix`, `WriteInputMatrixShaper`, `WriteNamedColorCSA`, `GenerateCSA` | complex | ~270 | ps2_gamma_clut, ps2_static_emit, transforms, `_cmsOptimizePipeline`, `_cmsReadInputLUT`, `cmsPipelineCheckAndRetreiveStages`, `cmsDetectBlackPoint`, Lab4/XYZ profile creators, named-colour list |
| **ps2_crd_api** | `WriteOutputLUT`, `WriteNamedColorCRD`, `GenerateCRD`, `cmsGetPostScriptColorResource`, `cmsGetPostScriptCRD`, `cmsGetPostScriptCSA` | complex (WriteOutputLUT) | ~300 | all above |

Order: writer_fmt -> static_emit -> gamma_clut -> csa -> crd_api. The two simple units are Haiku candidates; the other three are Sonnet. (Units 1 and 2 can be given together.) The sampler/CLUT unit is the one most likely to cause byte diffs, so give it a dedicated differential test before the rest.

## 7. Suggested differential tests

Harness: build the C lib and a Rust build, run same inputs, compare output **bytes** (mask or inject the single `% Created:` line; with `cmsFLAGS_NODEFAULTRESOURCEDEF` the header/footer is skipped, and no timestamp is emitted, giving fully deterministic output; use that flag as the primary mode, plus one test with injected clock string against `ctime` in `TZ=UTC`).

1. `Word2Byte` exhaustively over 0..=65535 vs C.
2. `fmt_g` vs C `printf("%g")` for: 1.0, 2.2, 1/2.4, 0.4545454545, 1e-5, 123456.7, 1e6, 0.0001, 0.00001234, negative values, 0, subnormal, +-inf, NaN; and random f64 (e.g. 1e6 random values in [0.01, 10] and random bit patterns). Same for `%f`, `%.6f`, `%.3f` on random values, including -0.0 and values that round to zero from negatives.
3. `EmitPSEscaped`/`RemoveCR`: all 256 byte values, strings with `\`, `(`, `)`, newline, CR, high-bit bytes, comma, a 3000-char description.
4. CSA, per test profile: sRGB built-in (matrix-shaper RGB; exercises ABC and transposed matrix), `cmsCreateGrayProfile` with gamma 2.2 and with a tabulated non-power curve (forces the table path of `Emit1Gamma` when `cmsEstimateGamma` fails, and the `dup` repeated-curve path with RGB curves equal/unequal), Lab4/XYZ profiles, an RGB LUT-based profile (DEF), a CMYK profile (DEFG, 4 channels), a device-link profile, a named-colour profile (with names containing `( ) \ ,` and non-ASCII), a profile with PCS other than XYZ/Lab (error returns 0), a 2-channel and 5-channel profile (the "Only 3, 4 channels" error). For every profile x all 4 intents x flag sets {0, BPC, NOWHITEONWHITEFIXUP, HIGHRESPRECALC, LOWRESPRECALC, NODEFAULTRESOURCEDEF, MATRIXINPUT}.
5. CRD, same profile set, same intent/flag cross product; sRGB, AdobeRGB-like matrix profile, CMYK (check FixWhite fixup nodes at L=100 and `0x7800..0x8800` window), a gray profile (1 channel, `dup` loop), absolute colorimetric (relative encoding + `%g` whitepoint), BPC on/off.
6. Buffer semantics: `Buffer == NULL` (size query) must equal the length from the full run; buffers of size 0, 1, 100, `size-1`, `size`, `size+1` (truncation yields a prefix of the full output and the return value equals the buffer length); compare `get_postscript_csa` / `crd` return values.
7. Sampler unit test: feed synthetic `CLutData` with 3 and 4 inputs and sizes (2,2,2), (3,5,2), (33,33,33), 1 output through `WriteCLUT`, verify the 60/62-column wrap boundaries and the `>` / `]` placement, incl. `PostMin`/`PostMaj` combos for DEF vs DEFG vs CRD. Also the FixWhite path for ColorSpace in {RGB, CMYK, Gray, Lab (white endpoints defined?), unsupported (e.g. 0 or Named) which must stop output}.
8. `ExtractGray2Y`: compare 256 `Table16` values against C for several gray profiles (via a debug hook or by decoding the emitted `/DecodeA` table when gamma estimation fails).
9. Failure modes: corrupted profile without description/copyright tag (header empty), named-colour profile with zero colours, pipeline whose optimised first stage is not a CLUT (partial CRD output + return 0), mismatched colour space transform creation failing.
10. Fuzz: random generated matrix-shaper profiles (random TRC gamma, random primaries) compare CSA text; random tabulated curves (1..4096 entries) for `Emit1Gamma`.

## Open issues / quirks to preserve or decide

* Comment says EncodeABC `255 div`, code says `256 div` for a/b: keep code behaviour.
* `EmitCIEBasedDEF` can return 1 with empty `/Table` when the first stages are neither CurveSet nor CLUT; keep.
* In `WriteOutputLUT`, `cmsDetectBlackPoint` is called after the CLUT optimisation and header; failure not checked.
* `GenerateCSA` returns `UsedSpace` which includes everything written (not only the current resource); with the same io handler reused across calls this accumulates; Rust API always uses a fresh sink so no issue.
* `cmsPS_RESOURCE_*` default branch maps unknown to CRD: use `match` with `_ =>` CRD, or keep enum `repr(u32)` and accept `From<u32>`.
