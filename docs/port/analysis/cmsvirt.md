# cmsvirt analysis: virtual (built-in) profiles and devicelink creation

Source: `src/cmsvirt.c` (1368 lines, 1 file). Target module: `lcms_core::virt`.

## 1. Overview and role

cmsvirt builds in-memory ICC profiles programmatically. It sits at the top of the stack: it only *composes* lower-level services and contains almost no numeric kernels of its own.

Producers: sRGB, generic RGB (white point + primaries + TRC), Gray, Lab2, Lab4, XYZ, NULL (gamut-check trick), linearization devicelink, ink-limiting CMYK devicelink, BCHSW abstract profile (brightness/contrast/hue/saturation/white point shift), OkLab (experimental, not serializable), and `cmsTransform2DeviceLink` (transform -> devicelink profile, incl. named-color devicelink).

Lower layers used: profile object + tag writing (cmsio0), MLU/named colors/profile sequence (cmsnamed), pipelines/stages/CLUT sampling (cmslut), tone curves (cmsgamma), PCS/white point/matrix helpers (cmspcs, cmswtpnt, cmsmtrx), optimizer (cmsopt `_cmsOptimizePipeline`), transform internals (`_cmsTRANSFORM` from cmsxform).

Key semantic: `cmsWriteTag` on a virtual profile *duplicates* the object (pipeline, curve, MLU...). Rust: `write_tag` takes `&T` or an owned value; the caller's copy is dropped afterwards (the C "Pipeline is already on virtual profile; free it" comments disappear into RAII).

## 2. Function inventory

| name | static/exported | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| SetTextTags | static | 27 | Writes en/US Description MLU + Copyright "No copyright, use freely" | simple | `Mlu::set_wide`; wchar_t -> `&str`/UTF-16. Tag write order: Description then Copyright (affects tag table order/offsets in saved file) |
| SetSeqDescTag | static | 32 | 1-entry ProfileSequenceDesc: mfg/model/tech/attrs 0, Manufacturer "Little CMS", Model=arg, no lang/country | simple | CMS_DONT_USE_INT64 branch dropped: attributes is `u64` |
| cmsCreateRGBProfileTHR (+ non-THR) | exported | 115 | Display RGB profile v4.4: desc/copyright, wtpt=D50, chad, r/g/b XYZ colorants, r/g/bTRC (link tags if same curve ptr), chrm | complex | Matrix math (`_cmsAdaptationMatrix`, `_cmsBuildRGB2XYZtransferMatrix`) lives elsewhere, but pointer-identity test `TransferFunction[1]==[0]` must become `Rc/Arc::ptr_eq` or explicit "link" request. Tag write order matters: Red, Blue, Green colorants (note order!) |
| cmsCreateGrayProfileTHR (+ non-THR) | exported | 50 | Gray display profile: desc, wtpt (xyY->XYZ), kTRC | simple | |
| cmsCreateLinearizationDeviceLinkTHR (+ non-THR) | exported | 55 | Link-class profile, AToB0 = pipeline with one curve-set stage; SeqDesc "Linearization built-in" | simple | nChannels from colorspace; curves slice length must be == nChannels (C trusts caller; Rust should validate -> Err) |
| InkLimitingSampler | static | 25 | 16-bit CLUT sampler implementing ink limit | complex | float64 arithmetic + `_cmsQuickSaturateWord`; see section 4 |
| cmsCreateInkLimitingDeviceLinkTHR (+ non-THR) | exported | 75 | CMYK-only link; 17^4 CLUT sampled + identity curves before/after | complex | Sampler callback -> closure; Limit clamp to [1,400] after signalling error (still continues!) |
| cmsCreateLab2ProfileTHR (+ non-THR) | exported | 50 | Abstract Lab v2.1, AToB0 = identity CLUT(3) | simple | Built on RGB profile with all-None args (so it ALSO gets desc/copyright from RGB placeholder and then SetTextTags again overwrites) |
| cmsCreateLab4ProfileTHR (+ non-THR) | exported | 50 | Abstract Lab v4.4, AToB0 = identity curves | simple | same trick |
| cmsCreateXYZProfileTHR (+ non-THR) | exported | 45 | Abstract XYZ v4.4, identity curves; created from RGB profile with D50 xyY white (so writes wtpt + chad) | simple | |
| Build_sRGBGamma | static | 12 | Parametric curve type 4, params {2.4, 1/1.055, 0.055/1.055, 1/12.92, 0.04045} | simple | Params must be bit-identical doubles (compile-time const expressions IEEE) |
| cmsCreate_sRGBProfileTHR (+ non-THR) | exported | 30 | RGB profile with D65 {0.3127,0.3290,1}, Rec709 primaries, sRGB gamma; then re-sets text tags "sRGB built-in" | simple | Double SetTextTags (RGB "RGB built-in" then overwritten) |
| cmsCreate_OkLabProfile | exported | 118 | Experimental OkLab: v4.4, ColorSpaceClass, 3-color, PCS XYZ; BToA0 = NormToXYZ float, D50->D65, D65->LMS, cuberoot, LMS'->OkLab; AToB0 inverse | complex | float pipeline, gamma curves 1/3 and 3, big constant matrices. Not saveable. Error path in C leaks / double-frees on partial failure; Rust RAII fixes |
| BCHSWADJUSTS | static struct | 9 | Sampler cargo | simple | -> private struct captured by closure |
| bchswSampler | static | 33 | Lab-encoded in -> Lab float -> LCh adjust -> (optional WP shift via XYZ) -> Lab encoded | complex | float64 chain through cmspcs functions; see section 4 |
| cmsCreateBCHSWabstractProfileTHR (+ non-THR) | exported | 85 | Abstract Lab link, CLUT nLUTPoints^3 (granular alloc) filled by bchswSampler; wtpt D50 | complex | Version NOT set (stays placeholder default 4.4? see notes) ; `cmsWhitePointFromTemp` ret ignored |
| cmsCreateNULLProfileTHR (+ non-THR) | exported | 65 | Output-class gray/Lab v4.4 profile; BToA0: 3 curves (2-entry zero table), 1x3 matrix {1,0,0}, 1 curve (zero table); wtpt D50 | simple | Subtle: tabulated 16 curve of 2 zeros. C leaks on error paths |
| IsPCS | static | 5 | XYZ or Lab | simple | |
| FixColorSpaces | static | 35 | Chooses class/colorspace/PCS for devicelink (GUESSDEVICECLASS) | simple | Note swapped ColorSpace/PCS assignment in Output case |
| CreateNamedColorDevicelink | static | 48 | Named-color transform -> NamedColor2 profile: dup list, set ColorantCount, change xform buffer format, run xform per index | complex | Mutates the transform (cmsChangeBuffersFormat) and requires `&mut Transform` + named color index input format `TYPE_NAMED_COLOR_INDEX`. Leaks nc2 on error |
| cmsAllowedLUT / AllowedLUTTypes | static table | 25 | Table of (v4?, required tag, lut type, MPE sequence) | simple | `const` array of struct with `&'static [StageSig]` |
| CheckOne | static | 13 | Pipeline stage-type sequence equals table entry | simple | iterate stages |
| FindCombination | static | 17 | First table match honoring IsV4 and RequiredTag | simple | returns `Option<&'static AllowedLut>` |
| cmsTransform2DeviceLink | exported | 170 | Dup transform pipeline, add V2/V4 Lab curves, set classes, optimize, find allowed LUT, force CLUT fallback, write tags (LUT, colorants, sequence, wtpt, intent) | complex | Depends on optimizer in-out params (`&mut pipeline, &mut formats, &mut flags`); many conditional tag writes. C calls `cmsCloseProfile(NULL)` if placeholder alloc failed. |

Total: 14 exported creators (7 THR + non-THR wrappers: RGB, Gray, Linearization, InkLimiting, Lab2, Lab4, XYZ, sRGB, BCHSW, NULL; OkLab and Transform2DeviceLink have no wrapper). Exported count: 10 THR + 9 non-THR wrappers + OkLab + Transform2DeviceLink = 21 (non-THR wrappers become `Context::default()` call sites or thin fns; consider dropping them in Rust since ContextID is gone).

Function count (definitions incl. static, wrappers): ~32.

## 3. Data structures and Rust mapping

- `cmsHPROFILE` (opaque `_cmsICCPROFILE*`) -> owned `Profile` (from cmsio0 port). Constructors return `Result<Profile, Error>`; on Err the partially built Profile is just dropped (replaces the `goto Error` + `cmsCloseProfile`).
- `cmsContext` ContextID -> removed (no plugin/memory contexts). THR vs non-THR variants collapse; keep one fn (optionally a `_thr` alias only if wasm API wants it; recommended: not).
- `cmsToneCurve* const TransferFunction[3]` -> `&[Rc<ToneCurve>; 3]` / `[Arc<ToneCurve>;3]`. C uses pointer identity (`TransferFunction[1] == TransferFunction[0]`) to emit `cmsLinkTag`; in Rust use `Arc::ptr_eq`. Gray takes `Option<&ToneCurve>`.
- `cmsCIExyY*`, `cmsCIExyYTRIPLE*` nullable -> `Option<&CIExyY>`, `Option<&CIExyYTRIPLE>`.
- `cmsMAT3` -> `Mat3 { v: [Vec3;3] }` from cmsmtrx.
- Sampler callbacks (`InkLimitingSampler`, `bchswSampler` with `void* Cargo`) -> closures `FnMut(&[u16], &mut [u16]) -> bool` passed to `Stage::sample_clut16(&mut self, f, flags)`; Cargo structs become captured locals (`BchswAdjusts` private struct; note the sampler **mutates** `bchsw->WPsrc/WPdest`? No: it takes `&bchsw->WPsrc` as const; pass by value).
- `cmsAllowedLUT` -> `struct AllowedLut { is_v4: bool, required_tag: Option<TagSig>, lut_type: TagTypeSig, mpe_types: &'static [StageSig] }` in a `const ALLOWED_LUT_TYPES: [AllowedLut; 11]`. `nTypes` = slice length. Stage type signatures from cmslut should be a Rust enum `StageType`; use the enum directly.
- `_cmsTRANSFORM*` -> `&Transform` / `&mut Transform` (needs fields: `lut`, `entry_color_space`, `exit_color_space`, `rendering_intent`, `input_colorant`, `output_colorant`, `sequence`, `entry_white_point`, `exit_white_point`, and ability to change buffer formats and run `do_transform` with named-color-index input). Define a small trait or expose `pub(crate)` fields in the xform module.
- `cmsFLAGS_*`: `bitflags`-like `TransformFlags(u32)`; `dwFlags` is an in/out param to the optimizer -> `&mut TransformFlags`.
- Profile version `cmsFloat64Number Version` (4.4, 2.1) -> keep f64 (cmsSetProfileVersion encodes BCD into the header; port that exactly in cmsio0 unit).
- `wchar_t*` descriptions -> `&str`; MLU stores UTF-16 big-endian on disk; static strings are all ASCII so no encoding risk.
- Error signalling: `cmsSignalError` -> `Err(Error::ColorspaceCheck(...))`. NOTE: InkLimiting range error is signalled but then *clamped and execution continues* (non-fatal). Rust: either return Err (behavior change) or log and clamp. To stay faithful: clamp and continue; the error handler is gone, so optionally collect a warning. Decision to flag for architect (see open questions).

## 4. Numeric fidelity notes

The file does no fixed-point maths itself but defines these precise float computations; all must be IEEE double, same operation order, no FMA contraction (Rust does not contract by default; on wasm32 there is no fused FMA, fine).

### 4.1 Ink limiting sampler
```c
cmsFloat64Number InkLimit = *(cmsFloat64Number *) Cargo;
InkLimit = (InkLimit * 655.35);
SumCMY   = (cmsFloat64Number) In[0]  + In[1] + In[2];
SumCMYK  = SumCMY + In[3];
if (SumCMYK > InkLimit && SumCMY > 0) {
    Ratio = 1 - ((SumCMYK - InkLimit) / SumCMY);
    if (Ratio < 0) Ratio = 0;
}
else Ratio = 1;
Out[0] = _cmsQuickSaturateWord(In[0] * Ratio);
...
Out[3] = In[3];
```
- Summation order: `(f64(In0)+In1)+In2` (left-assoc, integer promoted to double), then `+In3`.
- `InkLimit*655.35` computed inside the sampler for every grid node (cheap; may hoist but result identical).
- `_cmsQuickSaturateWord(d)`: `d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xFFFF; return _cmsQuickFloorWord(d);` where `_cmsQuickFloorWord(d) = _cmsQuickFloor(d - 32767.) + 32767` with the 2^36*1.5 magic-number trick (`_cmsQuickFloor`). Must reuse the exact helper from cmsplugin/cmspcs unit, NOT `as u16` / `round()`. (Check whether the helper's magic double trick is used with `CMS_USE_BIG_ENDIAN` selection - in Rust use `f64::to_bits` low 32 bits.)
- Limit clamping: `if (Limit < 1) Limit = 1; if (Limit > 400) Limit = 400;`.
- CLUT: `cmsStageAllocCLut16bit(ctx, 17, 4, 4, NULL)` -> 17 points per dim, 4 dims, 4 outputs = 17^4*4 u16 = 334,084 entries; `cmsStageSampleCLut16bit(CLUT, sampler, &Limit, 0)` iterates with the first input dim varying slowest, grid-point value = `_cmsQuantizeVal(i, nSamples)` = `(cmsUInt16Number) _cmsQuickSaturateWord(i * 65535.0 / (nSamples-1))`. Those live in cmslut; the virt port just needs to call them identically.
- Pipeline: identity curves (begin), CLUT, identity curves (end) - 3 stages.

### 4.2 BCHSW sampler
```c
cmsLabEncoded2Float(&LabIn, In);
cmsLab2LCh(&LChIn, &LabIn);
LChOut.L = LChIn.L * bchsw->Contrast + bchsw->Brightness;
LChOut.C = LChIn.C + bchsw->Saturation;
LChOut.h = LChIn.h + bchsw->Hue;
cmsLCh2Lab(&LabOut, &LChOut);
if (bchsw->lAdjustWP) {
    cmsLab2XYZ(&bchsw->WPsrc, &XYZ, &LabOut);
    cmsXYZ2Lab(&bchsw->WPdest, &LabOut, &XYZ);
}
cmsFloat2LabEncoded(Out, &LabOut);
```
- Uses V4-encoded Lab (`cmsLabEncoded2Float` 0..0xFFFF, L = In*100/65280, a/b = In/257 - 128 variants; port is in cmspcs and has its own saturating rounding via `_cmsQuickSaturateWord`; `cmsFloat2LabEncoded` clamps L to [0,100], a/b to [-128,127.9961]).
- Hue is added to degrees; `cmsLCh2Lab` normalizes via `cmsDeg2Rad` and `cos/sin` (libm) - transcendental functions must match C libm bit-for-bit where feasible. Rust `f64::sin/cos` in no_std needs `libm` crate (see section 5); results can differ by 1 ULP from glibc/macOS libm. Differential tests must use tolerance 1 on the final u16 (or pin both to the same libm).
- White-point temperatures: `cmsWhitePointFromTemp` (cmswtpnt) is a polynomial in double with a range check; return value ignored in C (invalid temps leave `WhitePnt` uninitialised-but-written? It returns FALSE and doesn't write for out of [4000,25000]); in C `WhitePnt` is then used uninitialised -> UB. Rust: initialise to a default and replicate "use previous value" semantic (for the first call: zeroed) or return Err. Flag as open question.
- `if (TempSrc == TempDest) lAdjustWP = FALSE`; comparison is on integers.
- The CLUT is `cmsStageAllocCLut16bitGranular` with `Dimensions[i] = nLUTPoints` for ALL MAX_INPUT_DIMENSIONS (=15) entries; only the first 3 are used (inputs=3). Rust: pass `&[nLUTPoints; 3]` (or slice of 15 for API parity).
- Profile version is NOT set in this function (no `cmsSetProfileVersion`), unlike the others: default placeholder version (cmsio0 `cmsCreateProfilePlaceholder` sets 4.4 via `_cmsSetProfileVersion`? Placeholder sets `Version = 0x04400000`). Keep as-is: do not call set_version.

### 4.3 sRGB parametric curve
```c
Parameters[0] = 2.4;
Parameters[1] = 1. / 1.055;
Parameters[2] = 0.055 / 1.055;
Parameters[3] = 1. / 12.92;
Parameters[4] = 0.04045;
cmsBuildParametricToneCurve(ContextID, 4, Parameters);
```
Type 4 with these doubles; curve is stored as parametric (not sampled) so on save it becomes `para` type with s15Fixed16 params (rounded in the tag-type serializer; owned by another unit). The resulting segmented curve also builds an internal 4096-entry table (`Table16`) via cmsgamma (`EntriesByGamma`), computed with `pow()`; `pow` from `libm` must match C libm closely. Parameters1/2/3 in Rust: `1.0/1.055`, `0.055/1.055`, `1.0/12.92` - same const-folded IEEE results.

D65 / primaries: `{0.3127, 0.3290, 1.0}`, R `{0.64, 0.33, 1}`, G `{0.30, 0.60, 1}`, B `{0.15, 0.06, 1}`.

### 4.4 RGB profile
- `MaxWhite = {WhitePoint.x, WhitePoint.y, Y=1.0}`.
- `_cmsBuildRGB2XYZtransferMatrix(&MColorants, &MaxWhite, Primaries)`: 3x3 matrix inversion (`_cmsMAT3inverse`, determinant check `fabs(det) < MATRIX_DET_TOLERANCE (0.0001)` returns FALSE) - in cmsmtrx unit.
- Colorant extraction: `Red = (m[0][0], m[1][0], m[2][0])` etc. (column-wise). Tags are written Red, **Blue**, Green (order affects tag directory order in serialized profile; keep).
- `_cmsAdaptationMatrix(&CHAD, NULL, &WhitePointXYZ, D50)` Bradford with matrix inversion; written as `cmsSigChromaticAdaptationTag` (s15Fixed16 array rounding on serialization via `_cmsDoubleTo15Fixed16`: `(cmsS15Fixed16Number) floor(v*65536.0 + 0.5)`, owned by cmstypes).
- D50 constants (`cmsD50_XYZ`: 0.9642, 1.0, 0.8249) from cmswtpnt.

### 4.5 OkLab matrices
All constants listed verbatim in C (M_D65_D50, M_D50_D65, M_D65_LMS, M_LMS_D65, M_LMSprime_OkLab, M_OkLab_LMSprime); copy with full digits as `f64` literals. Gamma curves: `cmsBuildGamma(ctx, 1.0/3.0)` and `cmsBuildGamma(ctx, 3.0)` -> parametric type 1. Pipeline stages are evaluated in float domain (`_cmsStageNormalizeFromXyzFloat` / `ToXyzFloat` scale by `MAX_ENCODEABLE_XYZ = 1+32767/32768`). Pipeline stage order:
- BToA0: PCSXYZ (normalize to XYZ), D50->D65, D65->LMS, cuberoot, LMS'->OkLab.
- AToB0: OkLab->LMS', cube, LMS->D65, D65->D50, XYZPCS.
Note variable naming: `PCSXYZ = NormalizeToXyz`, `XYZPCS = NormalizeFromXyz` are used as stage objects with names swapped relative to meaning; keep call-to-stage mapping exactly. The stage-eval matrix multiply is `Mat.n[i][j]` double accumulation in `EvaluateMatrix` (cmslut unit): `Tmp = sum_j In[j]*Double[i*Cols + j]` in float32 -> double -> float32 casts; reproduce there.

### 4.6 NULL profile
`cmsBuildTabulatedToneCurve16(ctx, 2, {0,0})` (two-entry zero table), PickLstarMatrix `{1,0,0}` (1 row x 3 cols) so output = first input (L*). Pipeline 3->1.

### 4.7 FORMAT bits in Transform2DeviceLink
```c
FrmIn  = COLORSPACE_SH(ColorSpaceBitsIn) | CHANNELS_SH(ChansIn)|BYTES_SH(2);
FrmOut = COLORSPACE_SH(ColorSpaceBitsOut) | CHANNELS_SH(ChansOut)|BYTES_SH(2);
```
These feed the optimizer, which decides on 16-bit prelinearization/CLUT behaviour; the result CLUT contents depend on them. Reproduce the macro bit layout exactly (or the Rust `PixelFormat` newtype must serialize to the same u32).

Named-color path:
```c
cmsChangeBuffersFormat(xform, TYPE_NAMED_COLOR_INDEX,
   FLOAT_SH(0) | COLORSPACE_SH(_cmsLCMScolorSpace(v->ExitColorSpace))
   | BYTES_SH(2) | CHANNELS_SH(cmsChannelsOfColorSpace(v->ExitColorSpace)));
for (i=0; i < nColors; i++) cmsDoTransform(xform, &i, nc2->List[i].DeviceColorant, 1);
```
Index buffer is a `u32` read via the named-color pack path; output 16-bit device colorant. Note the loop var is `cmsUInt32Number`.

### 4.8 Version/flag logic (must be exact)
- `Version < 4.0` with Lab entry: insert `_cmsStageAllocLabV2ToV4curves` at BEGIN; Lab exit: set `cmsFLAGS_NOWHITEONWHITEFIXUP` and insert `_cmsStageAllocLabV4ToV2` at END.
- `FindCombination(LUT, Version >= 4.0, DestinationTag)`; DestinationTag = BToA0 iff deviceClass == Output, else AToB0 (class from `FixColorSpaces`).
- Flow: if !FORCE_CLUT: first try as-is; else/if none: `_cmsOptimizePipeline`, retry; if still none: `flags |= FORCE_CLUT`, optimize, add identity curves at ends when first/last stage not curve-set, retry; none => error.
- `cmsFLAGS_8BITS_DEVICELINK` => `SaveAs8bitsFlag`.
- Colorant tag rules: Input colorant written only for Link/Input class; output colorant -> `ColorantTableOutTag` for Link else `ColorantTableTag`; sequence only for Link; wtpt = EntryWhitePoint for Input class else ExitWhitePoint; header intent = transform RenderingIntent (written last).

## 5. wasm32 / no_std concerns

- No file I/O, threads, SIMD, time, or platform ifdefs in this file. `wchar_t` is the only portability issue (wchar_t is 4 bytes on Linux/macOS, 2 on Windows/wasm32-emscripten): Rust uses `&str`.
- `CMS_DONT_USE_INT64` branch irrelevant: use `u64` attributes.
- Floating point: `sin/cos/pow` (via cmspcs LCh, cmsgamma gamma curves, white point from temp has only polynomials/`pow`? `cmsWhitePointFromTemp` is polynomial only) -> in no_std need `libm` crate. Differences vs C libm (glibc/macOS) possible by 1 ulp; set up the differential harness to either link the same libm or allow <=1 LSB on u16 CLUT entries. `core::f64` has no `powf/sin/cos/floor/fabs` in no_std (floor and abs need libm or `core::intrinsics`; recent Rust has `f64::abs` in core but `floor` only in std/libm until 1.85+ `core::f64::math` unstable).
- `alloc` only: `Vec`, `Rc/Arc` (`alloc::rc::Rc` fine; use `Arc` if profiles must be `Send`. wasm32 without atomics: `Arc` still works as single-thread; recommend `Rc` unless rayon in lcms-std needs `Send`. Decision: a type alias `Shared<T>` so lcms-std can switch).
- Big transient: ink limiting CLUT is 17^4*4*2B = ~668 KB; BCHSW default (nLUTPoints often 17..33) 33^3*3*2 = ~216KB; both fine for wasm linear memory.
- Sampler closures are called from the CLUT iteration; with the rayon feature (lcms-std) CLUT sampling could be parallelised, so keep closures `Fn + Sync` where possible. BCHSW closure is pure (do not mutate the cargo; C code passes `&bchsw->WPsrc` const) so `Fn + Sync` works; ink limiting too.
- `cmsTransform2DeviceLink` requires the transform struct (cmsxform) - ensure no raw pointers and that `change_buffers_format` is available in core (it is, no I/O).

## 6. Proposed port units

All in `lcms_core::virt`. Dependencies on other crates' units are listed by name; unit-to-unit deps listed by id.

| unit | functions | complexity | est C LOC | depends on |
|---|---|---|---|---|
| virt_a: text/seq helpers + simple profiles | SetTextTags, SetSeqDescTag, cmsCreateGrayProfile(THR), cmsCreateLinearizationDeviceLink(THR), cmsCreateLab2Profile, cmsCreateLab4Profile, cmsCreateXYZProfile, cmsCreateNULLProfile, IsPCS | simple | 330 | virt_b (Lab2/Lab4/XYZ call create_rgb_profile) |
| virt_b: RGB and sRGB | cmsCreateRGBProfile(THR), Build_sRGBGamma, cmsCreate_sRGBProfile(THR) | complex | 175 | SetTextTags (virt_a). To break the cycle, put SetTextTags/SetSeqDescTag in a `virt::common` module first |
| virt_c: sampled CLUT profiles | InkLimitingSampler, cmsCreateInkLimitingDeviceLink(THR), bchswSampler, BCHSWADJUSTS, cmsCreateBCHSWabstractProfile(THR) | complex | 230 | virt::common, cmslut sampling API, cmspcs (Lab/LCh), cmswtpnt |
| virt_d: OkLab | cmsCreate_OkLabProfile | complex | 120 | virt::common, stage alloc (matrix/curves/float normalize) |
| virt_e: devicelink from transform | FixColorSpaces, CreateNamedColorDevicelink, cmsAllowedLUT table, CheckOne, FindCombination, cmsTransform2DeviceLink | complex | 330 | virt::common, cmsopt, cmsxform internals, cmsnamed |

Suggested ordering: `common` (SetTextTags, SetSeqDescTag; simple) -> virt_b -> virt_a -> virt_c -> virt_d -> virt_e. Alternatively: Haiku gets virt_a (after virt_b and common exist as signatures); Sonnet gets b, c, d, e.

## 7. Suggested differential tests

All against the C build (shared build via FFI harness), comparing (a) serialized profile bytes via `cmsSaveProfileToMem` and (b) transform output on a sweep of inputs.

1. **Byte-exact profile dump** for each creator: sRGB, RGB (D65/D50/D55/custom primaries, gamma 1.0, 2.2, 1.8, parametric types 1-5, tabulated; with distinct and with identical curves for link-tag path), Gray (with/without white/TRC), Lab2, Lab4, XYZ, NULL, linearization (Gray, RGB, CMYK; 1..4 channel colorspaces), ink limit (1, 50, 200, 280, 400, out-of-range 0.5 and 500 -> clamped), BCHSW (nLUTPoints 5/17/33; (0,1,0,0,T,T), brightness/contrast/hue/saturation extremes; TempSrc != TempDest e.g. 5000 -> 6500; temps out of 4000..25000). Header created-date timestamps must be fixed/masked (cmsio0 stamps `time()`; patch the date bytes before diffing, and also profile ID/MD5 which is date-dependent: compute with date zeroed).
2. **Ink limiting exhaustive-ish sampler test**: for random and edge inputs (all-zero, SumCMY==0 with K large, exactly equal to limit, 65535s) compare `Out[0..4]` of the sampler; also compare full 17^4 CLUT contents after build. Check `_cmsQuickSaturateWord` boundary rounding (x.5 cases).
3. **BCHSW sampler**: all grid nodes of 17^3 and 33^3 for several parameter sets; tolerance: bit-exact when same libm, otherwise <=1 LSB. Include hue = 0 (should still run sin/cos), hue = 360, negative contrast, and lAdjustWP on/off.
4. **Transform round trip**: build a transform with the virtual profile (sRGB -> Lab, sRGB -> XYZ, OkLab -> sRGB, RGB -> NULL for gamut tricks) on 16-bit and float formats; compare to C bit-for-bit on a 17^3 grid + random 10k pixels. OkLab tested in FLOAT formats (not saveable; ensure `save_to_mem` returns an error/false similarly).
5. **cmsTransform2DeviceLink**: matrix-shaper (sRGB -> AdobeRGB), sRGB -> Lab, CMYK -> Lab via a CLUT profile, Lab -> Lab, gray, named color profile transform; Version in {2.1, 3.4, 4.2, 4.3, 4.4}, flags in {0, FORCE_CLUT, 8BITS_DEVICELINK, GUESSDEVICECLASS, NOWHITEONWHITEFIXUP, combination}; compare serialized bytes and the lookup result of the resulting link profile.
6. **FixColorSpaces matrix**: (ColorSpace, PCS) in {XYZ, Lab, RGB, CMYK, Gray} x GUESSDEVICECLASS on/off: compare header class/colorspace/pcs. 
7. **AllowedLUT table**: unit test FindCombination over hand-built pipelines (every row, plus near-misses with extra/missing stage; IsV4 mismatch; RequiredTag mismatch with Output/Input class).
8. **Error behavior**: ink limiting with non-CMYK colorspace returns error/None; CreateRGBProfile with singular primaries (det < tolerance) returns Err and no leak; Transform with null Lut.
9. **Named colors**: profile with N named colors -> devicelink: compare `NamedColor2` tag bytes.

## 8. Quirks worth noting for porters (C behaviours, some are bugs)

- `cmsCreateInkLimitingDeviceLinkTHR`: range error is signalled but not fatal (clamps and continues).
- `cmsCreateBCHSWabstractProfileTHR`: version never set; `cmsWhitePointFromTemp` return ignored (uninitialised `WhitePnt` if temp invalid); Dimensions initialised for 15 dims.
- `cmsCreateNULLProfileTHR`: leaks `EmptyTab[0]`, `PostLin`, `OutLin` and the matrix stage on error paths; `cmsPipelineInsertStage` failing the first time leaves stages unowned. RAII resolves.
- `CreateNamedColorDevicelink`: `nc2` leaked on error; mutates caller's transform formats (visible side-effect). Rust: take `&mut Transform` (or clone formats back).
- `cmsTransform2DeviceLink` error path calls `cmsCloseProfile(hProfile)` with possibly NULL hProfile.
- `cmsCreateLab2ProfileTHR/Lab4/XYZ` build on an RGB profile placeholder with null args so they carry two text tag writes (RGB's "RGB built-in" then replaced), and Lab2/Lab4 call `cmsWriteTag(wtpt)` once more -> replaced tag; the Rust `write_tag` must support overwriting an existing tag (same position in tag table, not appended) to get byte-identical output.
- `cmsCreate_sRGBProfileTHR`: SetTextTags called twice (RGB then sRGB); same overwrite semantic.
- XYZ profile: `cmsCreateRGBProfileTHR(ContextID, cmsD50_xyY(), NULL, NULL)` writes wtpt (D50) and a chad tag (identity-ish adaptation from D50 to D50 computed through Bradford; must be bit-exact as it passes through matrix inverse).
- Both Lab-based creators ignore `LUT` creation failures only via the `goto Error`.

## 9. Open questions

1. InkLimiting out-of-range Limit: keep clamp-and-continue (faithful) or return Err?
2. `cmsWhitePointFromTemp` failure in BCHSW: define Rust behaviour (propagate Err vs replicate stale/zero value).
3. Non-THR wrapper functions: keep as aliases or drop (no ContextID)? Recommend drop, and keep a single function without a `_thr` suffix.
4. `Rc` vs `Arc` for `ToneCurve` sharing (affects the pointer-identity link-tag logic and rayon Send bounds).
5. Date/ID nondeterminism in profile header: need a deterministic clock injection in cmsio0 for byte-exact differential tests (core has no `time()`).
6. libm choice for sin/cos/pow bit-parity with the C reference build.
