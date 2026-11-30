# Analysis: utils-samples (utils/samples/*.c, utils/matlab/icctrans.c)

## 1. Overview and role
Demo/utility programs, not part of the library. None belongs in lcms-core. At most they become `examples/` (or tests) in lcms-std. Recommendation:

| File | Lines | API generation | Port as Rust example? |
|---|---|---|---|
| itufax.c | 138 | **lcms1** (LPLUT, cmsAlloc3DGrid, cmsSample3DGrid, WORD) | Yes, rewrite against v2 API (`Pipeline` + CLUT stage + sampler closure). Useful test of sampled CLUT and Lab encoding. |
| mkcmy.c | 170 | lcms1 | Yes (low priority), same sampler pattern with transform "cargo" captured in a closure. |
| mkgrayer.c | 93 | lcms1 | Yes. Builds an 8-bit CLUT profile ("w8" mode, v2 lut8), good for lut8 writer testing. |
| mktiff8.c | 150 | lcms2 | Yes. Small, produces a v4.2 Lab device-link with tone-curve-only pipeline. |
| roundtrip.c | 98 | lcms2 | Yes, best candidate. Doubles as differential regression driver (256^3 RGB8 roundtrip stats). |
| vericc.c | 65 | lcms2 | Yes (trivial) - set profile version and rewrite. Needs std (file rename). |
| wtpt.c | 146 | lcms2 + utils.h | Yes, trivial. Print white point as XYZ/Lab/LCh plus "Sens". |
| icctrans.c | 724 | lcms2 + MATLAB mex | **No.** MATLAB MEX glue (mxArray, mexFunction). Replaced by lcms-wasm JS API. Only the transform-setup logic (switches, precalc flags) is of mild interest and is already covered by transicc in utils/transicc. |

Note: itufax/mkcmy/mkgrayer will not compile against this repo's lcms2 headers (they `#include "lcms.h"`, use `LPLUT`, `WORD`, `LPVOID` Cargo, `cmsOpenProfileFromFile(...,"w")`). They are legacy; port the intent, not the code.

## 2. Function inventory
| name | static/exported | C lines | purpose | complexity | notes |
|---|---|---|---|---|---|
| itufax.c ITU2Lab | static | 6 | ITU T.42 encoded u16 -> Lab double | simple (but float-exact) | formula below |
| itufax.c Lab2ITU | static | 6 | Lab -> T.42 u16 with floor(x+0.5) | simple (float-exact) | |
| itufax.c InputDirection | static (sampler) | 10 | cmsLabEncoded2Float, cmsClampLab(85,-85,125,-75), Lab2ITU | simple | depends on core Lab v2 decode & clamp |
| itufax.c OutputDirection | static (sampler) | 8 | ITU2Lab, cmsFloat2LabEncoded | simple | |
| itufax.c main | exported | 45 | builds 33^3 AToB0/BToA0 CLUTs, Lab/Lab ColorSpace class profile, text tags | simple | v1 API; write file |
| mkcmy.c Forward / Reverse | static (samplers) | 15 / 12 | Lab->sRGB via transform, then 0xFFFF-x (CMY = inverse RGB); prints Lab | simple | closure capturing 2 transforms; Forward printf is debug noise |
| mkcmy.c InitCargo/FreeCargo | static | 15/8 | create Lab<->sRGB 16-bit transforms with NOTPRECALC | simple | Rust: struct with Drop; flag NOTPRECALC must exist in port |
| mkcmy.c main | exported | 45 | 25^3 CLUTs, CMY output profile | simple | |
| mkgrayer.c Forward | static (sampler) | 18 | gray if |a|,|b|<3 else red; K = floor(L/100*65535+0.5) | simple (float-exact) | |
| mkgrayer.c main | exported | 40 | 17^3 BToA0, "w8" 8-bit LUT | simple | needs lut8 writer path |
| mktiff8.c DecodeAbTIFF | static | 8 | a<=128 -> +127 else -127 | simple | |
| mktiff8.c CreateStep | static | 22 | 4096-entry 16-bit tabulated curve | simple | floor(a*257+0.5) |
| mktiff8.c CreateLinear | static | 4 | 2-entry {0,0xffff} curve | simple | |
| mktiff8.c SetTextTags | static | 22 | MLU description/copyright en-US | simple | |
| mktiff8.c main | exported | 40 | pipeline with one 3-ch tone-curve stage, LinkClass, v4.2 | simple | |
| roundtrip.c VecDist | static | 8 | Euclidean distance of RGB8 triples | simple | |
| roundtrip.c main | exported | 55 | 16.7M-pixel 8-bit roundtrip, avg/max/std | simple | statistic accumulation order matters (see 4) |
| vericc.c PrintUsage/main | static/exported | 8/40 | parse `--rX.Y`, setversion, save to temp, replace | simple | std only |
| wtpt.c HandleSwitches/Help | static | 25/30 | getopt `-l -c -x` | simple | use plain arg parsing |
| wtpt.c ShowWhitePoint | static | 20 | XYZ -> Lab (D50 default WP), LCh, xyY, print | simple | printf formats %3.1f/%3.3f |
| wtpt.c main | exported | 15 | read MediaWhitePointTag | simple | NULL tag deref in C when tag missing; Rust should error |
| icctrans.c (mexFunction + ~15 helpers) | mixed | 724 | MATLAB wrapper around cmsCreateTransform (multi-profile, proofing, intent, BPC, precalc flags) | simple but out of scope | skip |

## 3. Data structures -> Rust
- `CARGO` (void* user data passed to sampler): becomes a closure `FnMut(&[u16;3], &mut [u16;3]) -> bool` (or `Result`) capturing the two `Transform` values; no `LPVOID`.
- `LPLUT` (lcms1) -> v2 `Pipeline` containing a `Stage::CLut` (sampled 3->3 grid with `n` points). Sampler iteration order must match `cmsStageSampleCLut16bit` (first input channel varies slowest).
- Globals in wtpt/icctrans (lShowXYZ, Verbose, hProfiles[255], ...) -> local config struct.
- `cmsMLU` -> core MLU type, `cmsToneCurve` -> `ToneCurve` (owned, Drop frees).
- File ops (remove, rename, fopen) -> lcms-std only.

## 4. Numeric fidelity
The programs themselves contain float rounding that must be mirrored exactly so generated profiles are byte-identical to C output:
```c
Lab->L = (double) In[0] / 655.35;
Lab->a = (double) 170.* (In[1] - 32768.) / 65535.;
Lab->b = (double) 200.* (In[2] - 24576.) / 65535.;
Out[0] = (WORD) floor((double)(Lab->L/100.)*65535. + 0.5);
Out[1] = (WORD) floor((double)(Lab->a/170.)*65535. + 32768. + 0.5);
```
Keep operation order (f64, no FMA contraction; Rust does not fuse by default, fine). Cast `(WORD)` of a double is truncation toward zero with UB on out-of-range in C; Rust `as u16` saturates - differs only for out-of-range inputs (clamp from cmsClampLab bounds them).
```c
a = (double) i * 255. / 4095.;  if (ab <= 128.) ab += 127.; else ab -= 127.;
Table[i] = (cmsUInt16Number) floor(a * 257. + 0.5);
```
mkgrayer: `K = (WORD) floor(L_01*65535.0 + 0.5)` with `L_01` clamped at 1; condition `fabs(a)<3 && fabs(b)<3`.
roundtrip stats: accumulate `SumX += err; SumX2 += err*err; n += 1.0` in r,g,b nested order, std = `sqrt((n*SumX2 - SumX*SumX)/(n*(n-1)))`; same f64 order gives identical printed `%g` values (use matching %g formatting if comparing text; otherwise compare bit patterns).
wtpt: `Ssens = (LCh.C*100.0)/sqrt(C*C + L*L)`; XYZ->Lab uses cmsXYZ2Lab(NULL,...) i.e. D50 white point.
vericc: `atof` of version string -> f64; `cmsSetProfileVersion` BCD encoding `(int)floor(v*100+0.5)` style in core (not in this unit).
All real numeric subtlety (Lab encoding v2/v4, CLUT sampling, tone curve tabulated build, lut8/lut16 write) lives in other units; these samples mostly serve as consumers.

## 5. wasm32 / no_std
- File I/O (open/save/remove/rename/getopt, stdout/stderr printing) -> not in lcms-core; examples go in lcms-std (or as cargo examples/bins), not wasm.
- roundtrip (16.7M transforms) is CPU-heavy: fine natively, can optionally run in wasm via lcms-wasm test harness with `Vec` input buffer. rayon optional.
- No threads, SIMD, time or platform ifdefs used in these samples. MEX code excluded.
- In wasm the sample generators become in-memory functions returning `Vec<u8>` (profile bytes) - useful as test fixtures.

## 6. Proposed port units
Single small unit (all simple), living in `lcms-std/examples/` (or `lcms-core/tests/support` for the generators):
1. `samples_profiles` : `itufax`, `mkcmy`, `mkgrayer`, `mktiff8` generators rewritten against the v2 API, returning `Vec<u8>`. (~350 C LOC; depends on core: Pipeline/CLut stage sampling, ToneCurve tabulated16, MLU, Lab encode/clamp, profile write/version setters, lut8 writer.)
2. `samples_tools` : `roundtrip`, `vericc`, `wtpt` CLIs (~300 C LOC; depends on lcms-std profile open/save, transform creation, XYZ/Lab/LCh/xyY conversions).
3. icctrans.c: skip entirely.
All are SIMPLE (Haiku). Port after core transform/profile-io units exist; not on the critical path.

## 7. Differential tests
- Build each generator (after fixing lcms1 ones to v2 API or using their existing outputs) in C and Rust; require byte-identical profile output for mktiff8 (lcmstiff8.icm), mkgrayer (interpol2.icc), itufax, mkcmy (modulo header creation date/ID: compare after zeroing date and MD5 profile ID).
- Compare sampler outputs exhaustively for ITU2Lab/Lab2ITU across all u16 triples on a coarse grid (and full 33^3 grid) against C double results bit-for-bit.
- roundtrip: run Rust vs C on sRGB built-in and a few test profiles in testbed/; compare Average/Max/Std doubles bit-exactly (identical transform pipeline required).
- wtpt: compare printed output on testbed profiles (D50 and non-D50 white points); vericc: round-trip version 2.1/4.3 and compare resulting header bytes (offset 8) and profile ID handling.
