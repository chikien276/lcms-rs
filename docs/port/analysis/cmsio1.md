# Porting spec: cmsio1 (src/cmsio1.c, 1045 lines)

## 1. Overview and role in the pipeline

cmsio1.c is the glue between the ICC profile object (cmsio0: tag directory, `cmsReadTag`, `cmsIsTag`) and the pipeline/transform builders (cmsxform, cmscnvrt/cmsintent, cmsopt). It does NOT parse bytes. Given a profile handle it:

- Builds a fresh `cmsPipeline` (MPE LUT) for a profile used as input (device->PCS), output (PCS->device) or devicelink, choosing tag by intent (AToB/BToA 16-bit, DToB/BToD float), duplicating the profile-owned LUT, and adding normalisation / Lab V2<->V4 stages as required.
- Synthesises matrix-shaper pipelines (RGB 3x3 + TRCs, Gray TRC) when no LUT tag exists.
- Reads media white point and CHAD with legacy fixes (`_cmsReadMediaWhitePoint`, `_cmsReadCHAD`).
- Answers capability queries (`cmsIsMatrixShaper`, `cmsIsCLUT`, `cmsIsIntentSupported`).
- Reads/writes/compiles profile sequence descriptions (psid/pseq).
- Profile info strings (`cmsGetProfileInfo*`).

Callers: cmscnvrt.c (DefaultICCintents, BlackPreservingKOnly*, ComputeConversion), cmsxform.c, cmsgmt.c, cmssamp.c, cmsvirt.c, cmscgats/transicc tools. Callees: cmsio0 (tag API), cmslut (pipeline/stage alloc), cmsgamma (tone curves, reverse), cmsmtrx (MAT3), cmsnamed (MLU, SEQ, named color), cmspcs (Lab/XYZ stages), cmsintrp (`_cmsSetInterpolationRoutine`).

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| Device2PCS16 / Device2PCSFloat / PCS2Device16 / PCS2DeviceFloat | static const tables | 32-50 | intent(0..3)->tag signature. Note abs-colorimetric (idx 3) maps to AToB1/BToA1 for 16-bit but DToB3/BToD3 for float | simple | `const [TagSig;4]`; keep exact asymmetry |
| InpAdj/OutpAdj, GrayInputMatrix, OneToThreeInputMatrix, PickYMatrix, PickLstarMatrix | macros/static const | 54-61 | constants for 1.15 XYZ scaling and gray matrices | simple | compute with same f64 expression order (see sec 4) |
| _cmsReadMediaWhitePoint | exported (internal) | 27 | wtpt tag, default D50; V2 display class -> D50 | simple | return `CieXyz` (Result/Option); no failure path |
| _cmsReadCHAD | exported (internal) | 35 | chad tag else identity; V2 display w/ wtpt -> Bradford adaptation to D50 via `_cmsAdaptationMatrix(Dest,NULL,White,D50)`; no wtpt -> identity | simple (calls complex fn) | returns bool from `_cmsAdaptationMatrix` (can fail on singular); map to Result<Mat3> |
| ReadICCMatrixRGB2XYZ | static | 20 | reads rXYZ/gXYZ/bXYZ; builds matrix with colorants as COLUMNS | simple | row i = (R_i,G_i,B_i) |
| BuildGrayInputMatrixPipeline | static | 50 | Gray->XYZ/Lab pipeline | complex | stage order differs by PCS; EmptyTab ref/free semantics (see 3) |
| BuildRGBInputMatrixShaper | static | 50 | TRC x3 -> matrix(*InpAdj) [-> XYZ2Lab if PCS Lab] | complex | scaling matrix in place |
| _cmsReadFloatInputTag | static | 40 | dup DToB, prepend normalise-to for Lab/XYZ colourspace, append normalise-from for PCS | simple | stage ordering matters |
| _cmsReadInputLUT | exported | 93 | main input LUT builder, Intent<=3 else matrix-shaper only (0xffffffff trick) | complex | many branches; see sec 4 |
| BuildGrayOutputPipeline | static | 40 | Matrix 1x3 (PickLstar or PickY) -> reversed GrayTRC | complex | cmsReverseToneCurve numerics (cmsgamma) |
| BuildRGBOutputMatrixShaper | static | 60 | [Lab2XYZ] -> inv(Mat)*OutpAdj -> reversed TRCs | complex | `_cmsMAT3inverse` numerics; leak on early return in C |
| ChangeInterpolationToTrilinear | static | 17 | for each CLUT stage set TRILINEAR flag and re-select interp routine | complex | mutates stage internals; needs access to CLUT params in cmslut port |
| _cmsReadFloatOutputTag | static | 40 | dup BToD, prepend normalise-to for PCS, append normalise-from for data space | simple | NOTE the swapped roles vs input version |
| _cmsReadOutputLUT | exported | 77 | main output LUT builder | complex | see sec 4 |
| _cmsReadFloatDevicelinkTag | static | 40 | like input float but for devicelink | simple | identical logic to _cmsReadFloatInputTag (can share) |
| _cmsReadDevicelinkLUT | exported | 98 | devicelink/abstract LUT; named color; float fallbacks | complex | quirk: intent>3 -> NULL; falls back to DToB0 un-normalised; Lut16 adjustments differ from input path |
| cmsIsMatrixShaper | exported (public) | 22 | Gray: GrayTRC; RGB: 3 colorants + 3 TRC; else false | simple | |
| cmsIsCLUT | exported (public) | 30 | devicelink: header intent == Intent; else tag existence; PROOF recursion; extended intents false; bad direction -> error + FALSE | simple | cmsSignalError -> Err variant / false |
| cmsIsIntentSupported | exported (public) | 12 | IsCLUT or IsMatrixShaper | simple | |
| _cmsReadProfileSequence | exported (internal) | 33 | merge pseq + psid (ProfileID from psid, Description from psid) | simple | memmove 16 bytes; Description REPLACED w/ dup (C leaks old) |
| _cmsWriteProfileSequence | exported (internal) | 11 | write pseq; write psid if version >= 4.0 | simple | |
| GetMLUFromProfile | static | 7 | read + dup MLU | simple | clone |
| _cmsCompileProfileSequence | exported (internal) | 32 | builds SEQ from profile headers/tags | simple | |
| GetInfo | static | 33 | InfoType -> MLU tag (Description prefers `dscm` MLTag) | simple | |
| cmsGetProfileInfo (wchar_t) | exported | 9 | MLU->wide string | simple | wchar_t is 4 bytes native / 2 on Windows: in Rust return `String`/`Vec<u16>`; drop buffer API |
| cmsGetProfileInfoASCII | exported | 9 | MLU->ASCII | simple | cmsnamed port decides truncation semantics |
| cmsGetProfileInfoUTF8 | exported | 9 | MLU->UTF-8 | simple | |

Total: 26 items (counting 4 tables as one group: 21 functions + tables/constants). Public CMSEXPORT: _cmsReadInputLUT, _cmsReadOutputLUT, _cmsReadDevicelinkLUT, cmsIsMatrixShaper, cmsIsCLUT, cmsIsIntentSupported, cmsGetProfileInfo, cmsGetProfileInfoASCII, cmsGetProfileInfoUTF8 (9).

## 3. Data structures and Rust mapping

cmsio1 defines no types; it uses:

- `cmsHPROFILE` (void*) -> `&Profile` / `&mut Profile` (cmsReadTag may lazily parse and cache, so the tag read needs `&mut self` or interior mutability via `RefCell`/`OnceCell` per tag slot). Recommended: `Profile::read_tag(&mut self, sig) -> Option<&TagData>` where `TagData` is an enum (Xyz, Mat3, Pipeline, ToneCurve, Mlu, Seq, NamedColorList, Technology...). The C `(cmsCIEXYZ*)cmsReadTag` void* casts become `match`/typed accessors (`read_xyz_tag`, `read_curve_tag`, `read_pipeline_tag`). Borrow problem: several functions read multiple tags at once (3 colorants, 3 TRCs). Solve by cloning (curves are `Rc/Arc<ToneCurve>`; XYZ is Copy) so no overlapping borrows.
- ContextID: drop (no plugin contexts); `cmsGetProfileContextID` calls vanish.
- `cmsPipeline*`: owned `Pipeline` (Vec<Stage>). `cmsPipelineDup` -> `Clone`. Return `Option<Pipeline>`/`Result<Pipeline, CmsError>`. All `goto Error` + `cmsPipelineFree` become automatic Drop.
- `cmsToneCurve*`: shared `Arc<ToneCurve>` (or Rc in no_std+alloc; Arc is in alloc). C stage alloc copies curves (`cmsStageAllocToneCurves` dups), so the `cmsFreeToneCurve(EmptyTab)` after insertion is just ownership transfer; in Rust, either clone-per-stage or share Arc. Result is the same numerically.
- `cmsMAT3` -> `Mat3([Vec3;3])` f64.
- Intent: `u32` kept (values > 3 incl. 0xffffffff trick and extended intents are meaningful). Direction: `enum UsedAs { Input, Output, Proof }` (invalid value case can disappear or stay in a `from_u32` Err).
- `cmsInfoType` -> enum `InfoType { Description, Manufacturer, Model, Copyright }`; default branch (return NULL) disappears for a closed enum.
- Tag signature tables -> `const [TagSig; 4]`.
- `cmsSEQ`/`cmsPSEQDESC` -> `Vec<ProfileSeqDesc>`; `ProfileID` 16-byte array; `cmsMLU*` -> `Option<Mlu>` cloned.
- ChangeInterpolationToTrilinear accesses `Stage->Data` as `_cmsStageCLutData*` and mutates `Params->dwFlags`: in Rust, `Stage` is an enum/trait object; use a method `Stage::as_clut_mut() -> Option<&mut CLutData>` and `CLutData::set_trilinear()` which sets flag and re-selects the interpolator (in C `_cmsSetInterpolationRoutine`). The interp routine is a fn pointer in C: Rust should store an enum/fn selected by flags+dimensions (cmsintrp port owns this).
- Pipeline stage constructors needed (from other units): `Stage::matrix(rows, cols, &[f64])`, `Stage::tone_curves`, `Stage::named_color(nc, use_pcs)`, `Stage::lab_v2_to_v4`, `lab_v4_to_v2`, `xyz2lab`, `lab2xyz`, `normalize_{to,from}_{lab,xyz}_float`.

Behavioural caveat on C aliasing: BuildGrayInputMatrixPipeline reads GrayTRC pointer straight out of the profile's tag cache and passes it to a stage that dups it; no sharing survives. OK to clone.

## 4. Numeric fidelity notes

cmsio1 itself has very little arithmetic; fidelity depends on exact constants and stage composition. Items that must match bit-for-bit:

1. Scaling constants (f64):
```c
#define InpAdj   (1.0/MAX_ENCODEABLE_XYZ)     // MAX_ENCODEABLE_XYZ = (1.0 + 32767.0/32768.0)
#define OutpAdj  (MAX_ENCODEABLE_XYZ)
GrayInputMatrix  = { InpAdj*cmsD50X, InpAdj*cmsD50Y, InpAdj*cmsD50Z }  // D50 = 0.9642, 1.0, 0.8249
PickYMatrix      = { 0, OutpAdj*cmsD50Y, 0 }
```
Rust: `const MAX_ENCODEABLE_XYZ: f64 = 1.0 + 32767.0/32768.0;` `const INP_ADJ: f64 = 1.0/MAX_ENCODEABLE_XYZ;` Rust const eval is IEEE f64 and equals the C double evaluation (C uses compile-time double, no FMA concerns on constants). Note 1.0/MAX is NOT the same as a literal decimal; do not hand-round.

2. RGB input matrix: each element multiplied individually by InpAdj (not by pre-multiplying with another matrix):
```c
for (i=0;i<3;i++) for (j=0;j<3;j++) Mat.v[i].n[j] *= InpAdj;
```
Output: `Inv.v[i].n[j] *= OutpAdj` applied AFTER `_cmsMAT3inverse(&Mat,&Inv)` of the UNSCALED colorant matrix. Do not invert the scaled matrix. Colorant matrix layout: row0 = (Rx,Gx,Bx), row1 = (Ry,Gy,By), row2 = (Rz,Gz,Bz). Colorants are already s15Fixed16 decoded to f64 by the tag reader.

3. `_cmsMAT3inverse` (cmsmtrx.c) uses a determinant test `fabs(det) < MATRIX_DET_TOLERANCE (0.0001)` -> failure -> output LUT = NULL. Must be ported identically (separate unit); cmsio1 just propagates failure.

4. Gray-Lab input: `Zero[2] = {0x8080, 0x8080}` 16-bit table, 2 entries, built with `cmsBuildTabulatedToneCurve16(…,2,Zero)`; matrix `{1,1,1}` 3x1 (OneToThreeInputMatrix) feeds 3 curves {GrayTRC, EmptyTab, EmptyTab}. 0x8080 = Lab a/b = 0 in V2 16-bit encoding. Gray non-Lab: curve THEN matrix 3x1 (GrayInputMatrix); stage order differs between the two branches.

5. Gray output: Matrix 1x3 then reverse curve; `PickLstarMatrix={1,0,0}`, `PickYMatrix={0,OutpAdj*D50Y,0}`; `cmsReverseToneCurve` (cmsgamma, uses parametric inverse when possible, else sampled inversion with 4096 samples `cmsReverseToneCurveEx`) must be bit-exact; it is in another unit but is the dominant numeric dependence of this file.

6. Stage order, exactly:
   - RGB input: [Curves(3)] -> [Matrix 3x3] -> ([XYZ2Lab] if PCS==Lab)
   - RGB output: ([Lab2XYZ] if PCS==Lab) -> [Matrix(Inv*OutpAdj)] -> [Curves(inv 3)]
   - Gray in (PCS Lab): [Matrix 3x1 ones] -> [Curves {TRC,Empty,Empty}]; else [Curves(1)] -> [Matrix 3x1]
   - Gray out: [Matrix 1x3] -> [Curve(rev)]
   - Lut16 input w/ Lab PCS: prepend LabV4toV2 if colour space Lab, append LabV2toV4. Applies only if OriginalType == Lut16 AND PCS == Lab.
   - Lut16 output w/ Lab PCS: prepend LabV4toV2 always, append LabV2toV4 if colour space Lab. Also ChangeInterpolationToTrilinear whenever PCS==Lab (regardless of Lut type, applied BEFORE V2/V4 stages are added, and only to CLUT stages in the dup).
   - Devicelink: trilinear if PCS Lab (note: even if intent only; PCS of a devicelink header), then if Lut16: prepend V4toV2 if colourspace Lab, append V2toV4 if PCS Lab. (Different condition from the Input/Output builders: no "PCS==Lab" precondition for the Lut16 check.)
   - Float input: prepend NormalizeToLab/Xyz for COLOUR SPACE, append NormalizeFromLab/Xyz for PCS. Float output: prepend normalise-To for PCS, append normalise-From for COLOUR SPACE. Devicelink float: same as input.

7. Intent handling quirks to reproduce:
   - Absolute colorimetric (3) uses AToB1/BToA1 for 16-bit, but DToB3/BToD3 for float.
   - If requested 16-bit tag absent, fall back to index 0 tag (perceptual); the float tag is NOT fallbacked in Input/Output (only exact tag check) but in Devicelink it falls back to Device2PCSFloat[0].
   - In devicelink fallback float path (`Device2PCSFloat[0]`) result is `cmsPipelineDup` with NO normalisation stages (inconsistent with the first float path); reproduce as-is.
   - Intent > 3 in Input/Output skips LUT lookup and goes to matrix-shaper (0xffffffff means "force matrix shaper"). In Devicelink returns NULL.
   - Named color class: only checked in Input (always) and Devicelink (after intent range check), not Output.
   - Input: `cmsReadTag` returns NULL -> return NULL even though cmsIsTag said yes (corrupt tag).
   - `_cmsReadInputLUT`: for Lut16 in the "Lab PCS" check it returns the Lut after dup without null-check on dup; Output checks. Rust: Option/Result makes this moot.

8. Profile version tests are against encoded version `< 0x4000000` / `>= 0x4000000` (BCD-ish encoded u32).

9. `_cmsReadCHAD` fallback for V2 display: `_cmsAdaptationMatrix(Dest, NULL, White, cmsD50_XYZ())` -> Bradford cone matrix inversion in cmsmtrx/cmscnvrt; numerically subtle but lives elsewhere.

10. Pipeline numerics (16-bit tetrahedral/trilinear interpolation, Lab V2/V4 matrix with 0xFFFF/0xFF00 factors) live in other units; cmsio1 tests must run end-to-end through them.

## 5. wasm32 / no_std concerns

- No file I/O, threads, time, libc here. Only `wchar_t` in cmsGetProfileInfo: drop; expose `String` / `Vec<u16>`; keep the ASCII/UTF-8 variants as `String` (alloc). `LanguageCode[3]`/`CountryCode[3]` -> `[u8;2]` or `&str` (cmsnamed's MLU lookup defines matching and fallback). Truncation to BufferSize semantics (return needed bytes incl NUL) can be preserved by a helper in the C-compat test shim only.
- Uses libm-ish ops only indirectly (fabs in inverse); in no_std, f64 math (`abs`, `powf`, `log`) needs `libm` crate - not needed directly in this file.
- `memmove` of ProfileID -> `copy_from_slice`/array assignment.
- cmsSignalError in cmsIsCLUT -> `Err(CmsError::Range)`, or return false with an error side channel; no global error handler.
- Memory: `cmsPipelineDup` of big CLUTs is a heap copy; fine on wasm32 but be mindful of 4 GB address space - no special handling.
- Thread safety: profiles hold lazily-cached tags; `read_tag(&mut self)` precludes sharing across rayon threads. lcms-core just needs `Profile: Send` if tag cache is not interior-mutable.

## 6. Proposed port units

| unit | functions | complexity | est C LOC | depends on |
|---|---|---|---|---|
| cmsio1_a_consts_whitepoint_info | tag tables, InpAdj/OutpAdj constants, `_cmsReadMediaWhitePoint`, `_cmsReadCHAD`, `ReadICCMatrixRGB2XYZ`, `cmsIsMatrixShaper`, `cmsIsCLUT`, `cmsIsIntentSupported`, `GetInfo`, `cmsGetProfileInfo`/ASCII/UTF8 | simple | 260 | profile tag API, cmsmtrx (`_cmsAdaptationMatrix`), cmsnamed MLU |
| cmsio1_b_profile_sequence | `_cmsReadProfileSequence`, `_cmsWriteProfileSequence`, `GetMLUFromProfile`, `_cmsCompileProfileSequence` | simple | 110 | cmsnamed (SEQ, MLU), profile header getters |
| cmsio1_c_matrix_shaper_builders | `BuildGrayInputMatrixPipeline`, `BuildRGBInputMatrixShaper`, `BuildGrayOutputPipeline`, `BuildRGBOutputMatrixShaper` | complex | 200 | cmslut stages, cmsgamma (reverse curve, tabulated16), cmsmtrx inverse, unit a |
| cmsio1_d_lut_readers | `_cmsReadFloatInputTag`, `_cmsReadFloatOutputTag`, `_cmsReadFloatDevicelinkTag`, `ChangeInterpolationToTrilinear`, `_cmsReadInputLUT`, `_cmsReadOutputLUT`, `_cmsReadDevicelinkLUT` | complex | 400 | unit a (tables), unit c, cmslut/cmsintrp, cmspcs stages, named color stage |

Suggestion: share one `read_float_lut(profile, tag, pre_space, post_space)` helper for the three float readers, parameterised by which space gets the "to" and "from" stage.

## 7. Suggested differential tests

Build a C harness exposing these functions and compare with Rust over a corpus of profiles (sRGB built-in via cmsCreate_sRGBProfile, Lab4/Lab2/XYZ profiles, gray profiles with gamma and with parametric/tabulated curves, V2 and V4 display profiles, CMYK Lut8/Lut16/LutAToB (testbed/*.icc), devicelink, abstract, named-color, float DToB profiles (cmsCreateProfilePlaceholder + write float tags), profiles missing wtpt/chad, V2 display with/without wtpt):

1. `_cmsReadMediaWhitePoint` / `_cmsReadCHAD`: exact f64 bit equality on all corpus profiles incl. synthetic V2 display with unusual wtpt and singular wtpt.
2. For each profile x intent in {0,1,2,3,4(extended),0xffffffff}: `_cmsReadInputLUT`, `_cmsReadOutputLUT`, `_cmsReadDevicelinkLUT` -> compare: NULL-ness, stage count, per-stage type signature, input/output channels, matrix coefficients (bit equality), curve table entries (u16 equality and f64 params), CLUT params flags (trilinear) and dimensions.
3. Evaluate resulting pipelines with `cmsPipelineEval16` on a dense grid (e.g. all 0/0x8080/0xFFFF corner combos + 100k PRNG points) and `cmsPipelineEvalFloat` -> bit equality of u16 outputs and of f32 outputs (compare via `to_bits`).
4. Matrix-shaper edge: profiles with singular colorant matrix (det < 1e-4) -> output builder returns NULL; non-invertible TRCs (flat curves) for gray output.
5. Trilinear switch: Lab PCS CLUT output; compare eval at random Lab points, tetrahedral vs trilinear differ so test must detect mismatch.
6. `cmsIsMatrixShaper`, `cmsIsCLUT` (all three directions + invalid direction + devicelink header intent), `cmsIsIntentSupported` over every profile x intent 0..15 x direction.
7. `_cmsReadProfileSequence`: profiles with pseq only, psid only, both with equal n, both with different n; compare ProfileID bytes, descriptions per entry. Round-trip `_cmsWriteProfileSequence` for V2 and V4 profile (psid only written at V4) by comparing saved bytes (`cmsSaveProfileToMem`).
8. `_cmsCompileProfileSequence` over 1..4 profiles: attributes, ProfileID, mfg/model, technology (absent tag -> 0), MLUs.
9. `cmsGetProfileInfo{,ASCII,UTF8}`: all 4 info types x language/country codes (exact, wildcard "en"/"US", missing) x buffer sizes (NULL, short, exact), including profile with `dscm` MLTag present. Compare returned lengths and bytes.
10. End-to-end sanity: cmsCreateTransform sRGB->Lab/CMYK with each intent and flags, compare output bytes for a 17^3 grid (covers all builders in integration).
