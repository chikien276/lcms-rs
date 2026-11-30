# Analysis: utils-image (jpgicc, tificc, tifdiff)

## Decision (summary)
**Drop the CLI tools as ports. Native-only, optional, low priority.** Keep only a few small pieces of *logic* (ITU-Fax Lab profile, TIFF Lab V2<->V4 helpers, tifdiff statistics) as helpers in `lcms-std` examples/tests or the differential-test harness. Do not put any of this in `lcms-core` or `lcms-wasm`. In wasm the JS host decodes images (canvas, createImageBitmap) and passes raw pixel buffers to `lcms-wasm`; transforms are already covered by the core pixel formatters.

Rationale: ~3600 C lines, almost all libjpeg/libtiff glue, CLI parsing, `printf`/`exit`, `FILE*`. Little of it is color math. The C tools can remain the reference build used by the differential tests.

## 1. Overview and role
- `jpgicc`: reads a JPEG (libjpeg), applies an ICC transform per scanline, writes a JPEG. Embeds or reads APP2 ICC chunks (`iccjpeg.c`), handles Adobe/Photoshop APP13 resolution, EXIF (resolution only), and the ITU-T T.42 "G3FAX" Lab JPEG convention via a virtual device-link-like profile built from `cmsStageAllocCLut16bit` + `cmsStageSampleCLut16bit`.
- `tificc`: same for TIFF (libtiff). Strip/tile loops, photometric detection, ICC embed (TIFFTAG_ICCPROFILE), and a custom formatter factory for TIFF's Lab encoding (`cmsPlugin(TypeFormatters)`).
- `tifdiff`: compares two TIFFs by running each through its embedded profile to Lab and gathering deltaE statistics; optionally writes an 8-bit diff image and CGATS output.
- Role in pipeline: leaf consumers of the public API; nothing in lcms-core depends on them.

## 2. Function inventory
| name | scope | C lines | purpose | cx | notes |
|---|---|---|---|---|---|
| iccjpeg.c write_icc_profile | exported | 55 | split profile into APP2 "ICC_PROFILE" chunks (<=65519 B) | simple | drop; byte-level logic trivial if wanted (`jpeg-encoder`/`img-parts` crate) |
| setup_read_icc_profile / marker_is_icc / read_icc_profile | exported/static | 100 | collect, order, concatenate APP2 chunks with seq check | simple | drop, or ~40 lines of Rust over marker bytes |
| jpgicc my_error_exit, craftedFile | static | 25 | setjmp error exit | simple | drop (Result) |
| IsITUFax / SetITUFax | static | 40 | detect/write G3FAX APP1 marker | simple | drop |
| ITU2Lab / Lab2ITU | static | 20 | ITU fax <-> CIELab double math | **complex** (float floor) | keep as test helper, see section 4 |
| PCS2ITU / ITU2PCS | static | 25 | CLut samplers | simple | keep with above; calls `cmsDesaturateLab`, `cmsLabEncoded2Float`, `cmsFloat2LabEncoded` |
| CreateITU2PCS_ICC / CreatePCS2ITU_ICC | static | 70 | build 33^3 CLUT Lab devicelink profile | simple | keep only as example; needs core CLUT stage API |
| ProcessPhotoshopAPP13 / HandlePhotoshopAPP13 | static | 90 | parse 8BIM resolution | simple | drop |
| read16 / read32 / read_tag / HandleEXIF | static | 150 | bounds-checked TIFF/EXIF parse for resolution | simple | drop (use `kamadak-exif` if ever needed) |
| OpenInput/OpenOutput/Done | static | 50 | FILE*/jpeg init | simple | drop |
| GetInputPixelType / ComputeOutputFormatDescriptor (jpg and tif versions) | static | 60+120 | map color space/bps to TYPE_* via macros | simple | keep as format-descriptor helpers if tool kept; relies on core `COLORSPACE_SH`, `CHANNELS_SH`, `BYTES_SH`, `EXTRA_SH`, `PLANAR_SH`, `FLAVOR_SH` |
| jcopy_markers_execute, WriteOutputFields, DoEmbedProfile | static | 130 | libjpeg marker copy/header | simple | drop |
| DoTransform (jpg) | static | 45 | scanline loop calling `cmsDoTransform` | simple | trivial with core transform API |
| TransformImage (jpg, tif), HandleSwitches, Help, main (x3) | static/exported | ~900 | CLI, intent/flags, profile open/created, proofing, black-point comp | simple | drop; behaviour to reuse = argument-to-flags mapping, already in core API |
| tificc FromLabV2ToLabV4 / FromLabV4ToLabV2 | static | 15 | 8.8 fixed-point Lab V2/V4 rescale | **complex** (integer rounding) | keep, section 4 |
| UnrollTIFFLab8/16, PackTIFFLab8/A8/16/A16 | static | 100 | custom formatters for TIFF Lab | **complex** | keep as trait impl of core `Formatter` trait; test helper |
| TiffFormatterFactory | static | 30 | plugin factory keyed by `LABTIFF_SH` bit | simple | becomes trait impl `FormatterFactory` registered on a context |
| TileBasedXform / StripBasedXform | static | 130 | libtiff IO loops, planar handling | simple | drop (or `tiff` crate in lcms-std example) |
| WriteOutputTags, CopyOtherTags, DoEmbedProfile, GetTIFFProfile | static | 200 | libtiff tag plumbing | simple | drop |
| fillArray, OutOfMem, Warning, Console*Handler | static | 60 | misc/log | simple | drop |
| tifdiff ClearStatistics, AddOnePixel, Std, Mean | static | 35 | running sum stats | **complex** (float order) | keep in test harness, section 4 |
| tifdiff OpenEmbedded, GetInputPixelType, PixelSize | static | 130 | embedded profile -> Lab transform | simple | drop |
| tifdiff CmpImages, HandleSwitches, Help, main | static | 250+ | compare loop, CGATS output | simple | drop |

## 3. Data structures
- `struct my_error_mgr` + `jmp_buf`: replaced by `Result`.
- Globals (`Decompressor`, `Compressor`, `InputProfile`, flags, `ObserverAdaptationState`, `ColorantStat[]`, `EuclideanStat`, `Channels`): in any kept helper, become fields of a `struct Options`/`struct Stat` passed explicitly; no statics.
- `STAT {double n,x,x2,Peak,Min}` -> `#[derive(Default)] struct Stat {n,x,x2,peak,min: f64}` with `new()` setting `min=1e10`.
- `cmsFormatter` union (Fmt16/FmtFloat) -> Rust enum `Formatter { Fmt16(fn(...)), FmtFloat(fn(...)) }` or trait object; owned by core. TIFF Lab formatters implement the core formatter trait; selection by a user bit (`LABTIFF_SH = 1<<30`) in the format descriptor, which must remain unused by core (check core reserves it).
- Formatters walk raw `u8*` with `(cmsUInt16Number*)` casts: in Rust use `&[u8]` plus `u16::from_ne_bytes` (native endian, matching C on little-endian); no unsafe needed. Return value = remaining slice / advanced offset.

## 4. Numeric fidelity notes
All Lab/TIFF helpers are integer and must replicate C `int` semantics (32-bit, truncating division toward zero, arithmetic shift). Use `i32` with explicit ops; inputs are small, no overflow.
```c
int FromLabV2ToLabV4(int x) { int a = ((x << 8) | x) >> 8; if (a > 0xffff) return 0xffff; return a; }
int FromLabV4ToLabV2(int x) { return ((x << 8) + 0x80) / 257; }
```
(`(x<<8)|x` is an OR, not an add; x up to 0xffff so no overflow.)
Pack/unpack with Lab sign flips (note asymmetric thresholds 127/128, 0x7f00/0x8000, and the 8-bit pack's extra `+0x0080` before the shift for L and `FromLabV4ToLabV2(..) + 0x80 >> 8` for a,b):
```c
wIn[1] = FromLabV2ToLabV4(((accum[1] > 127) ? (accum[1] - 128) : (accum[1] + 128)) << 8);
*output++ = (cmsUInt8Number)(FromLabV4ToLabV2(wOut[0] + 0x0080) >> 8);
a = (FromLabV4ToLabV2(wOut[1]) + 0x0080) >> 8;
*output++ = (cmsUInt8Number)((a < 128) ? (a + 128) : (a - 128));
*output16++ = (cmsUInt16Number)((a < 0x7f00) ? (a + 0x8000) : (a - 0x8000));
```
Final casts to u8/u16 truncate (`as`); keep `as u8`/`as u16` rather than saturating.
ITU fax (doubles; must be IEEE f64 with no fused multiply-add, and `floor` before `as u16` cast; C cast of out-of-range double is UB so clamp is acceptable only if core already guarantees range):
```c
Lab->L = (double)In[0] / 655.35;
Lab->a = (double)170.*(In[1]-32768.)/65535.;
Lab->b = (double)200.*(In[2]-24576.)/65535.;
Out[0] = (cmsUInt16Number)floor((double)(Lab->L/100.)*65535.);
Out[1] = (cmsUInt16Number)floor((double)(Lab->a/170.)*65535.+32768.);
```
Evaluation order (left-to-right multiply/divide) matters; Rust won't fuse unless `mul_add` is used.
tifdiff stats: accumulate in `f64` in the exact same pixel order; `Std = sqrt((n*x2 - x*x)/(n*(n-1)))`; RGB `dE = sqrt(dR*dR+dG*dG+dB*dB)/sqrt(3.)`; `dR = fabs(buf2[i]-buf1[i])` is int subtraction (promoted from u8) then fabs. Rust: `(b as i32 - a as i32).abs() as f64`.
Libjpeg/libtiff compression output (DCT, DEFLATE/LZW) is NOT reproducible bit-for-bit across implementations; compare decoded pixels, never file bytes. libjpeg IDCT/upsampling differs between libjpeg-turbo and `zune-jpeg`/`jpeg-decoder`, so differential tests must feed identical raw pixels, not JPEG files.

## 5. wasm32 / no_std
- Everything here requires `std` (files, `exit`, `printf`, `getopt`-like `xgetopt`, `setjmp`, `malloc`, `FILE*`). Entire code is `lcms-std`/native only; none of it belongs in `lcms-core`.
- libjpeg/libtiff are C libs; for any Rust port use `jpeg-decoder`/`zune-jpeg`, `jpeg-encoder`, `tiff` (all pure Rust, wasm-compatible if ever needed), but there is no requirement.
- Formatter helpers are pure integer math, `no_std`-clean and could live in `lcms-core` tests or `lcms-std`.
- The TIFF Lab formatter plugin depends on the plugin-to-trait redesign (formatter factory trait) decided elsewhere; only needed if tificc is kept.

## 6. Proposed port units
Recommended: ship **one small optional unit**, rest dropped.
- `utils-image-labhelpers` (simple coder is insufficient due to integer rounding -> **complex**, ~150 C lines): `FromLabV2ToLabV4`, `FromLabV4ToLabV2`, `UnrollTIFFLab8/16`, `PackTIFFLab8/A8/16/A16`, `TiffFormatterFactory`, `ITU2Lab`, `Lab2ITU`, `PCS2ITU`, `ITU2PCS`, `CreateITU2PCS_ICC`, `CreatePCS2ITU_ICC` (the last two simple, may be split). Module `lcms_std::examples::image_helpers` (or `lcms-std/tests/support`). Depends on core: formatter trait, CLUT stage + `sample_3d_grid`/`stage_sample_clut16`, `desaturate_lab`, `lab_encoded_to_float`, `float_to_lab_encoded`, `create_profile_placeholder`, `Stage`, `Pipeline`, `ColorSpaceSignature`.
- `utils-image-stats` (simple, ~60 lines): `Stat` + `add_one_pixel`, `mean`, `std`, and the pixel-compare loop operating on raw `&[u8]` buffers (no TIFF I/O). Test-harness only.
- Everything else (jpgicc.c, iccjpeg.*, tificc.c I/O, tifdiff.c CLI): **dropped**, not ported. If a CLI is later desired, build `lcms-std/src/bin/transicc`-style tools using `image`/`tiff` crates; estimated separate effort, out of scope.

## 7. Differential tests
1. Lab V2/V4: exhaustively for x in 0..=0xffff compare `FromLabV2ToLabV4`/`FromLabV4ToLabV2` between a small C shim (copy of the two functions) and Rust. 65536 cases each.
2. TIFF Lab unroll/pack: for all 256 byte values per channel (8-bit) and a dense/stratified u16 sweep (all 65536 for each of a,b with a fixed L, plus random triples), compare output bytes of C `Unroll/Pack*` against Rust, including the A variants advancing the pointer by the right stride.
3. ITU fax: sweep In[0..2] over a grid (e.g. 33^3 plus random 1M) comparing `ITU2Lab`/`Lab2ITU` outputs (f64 bit pattern and u16), then build the 33^3 CLUT profile in both C and Rust and compare the serialized profile bytes and transform of random Lab/ITU samples.
4. Stats: feed identical random u8 buffers (Gray/RGB/CMYK/Lab layouts) to C `CmpImages` logic (shim fed from memory) and Rust; compare mean/std/peak/min `f64::to_bits` equality.
5. End-to-end sanity (optional, native only): decode a fixed JPEG/TIFF to raw pixels with a reference decoder, run `cmsDoTransform` in C and in Rust with the same profile and compare raw output buffers byte for byte; never compare encoded files.
