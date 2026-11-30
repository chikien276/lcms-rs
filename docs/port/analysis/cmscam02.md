# Porting spec: cmscam02 (CIECAM02 appearance model)

Source: `src/cmscam02.c` (490 lines). Public header decls: `include/lcms2.h` lines ~1200-1226 (`cmsViewingConditions`, `cmsJCh`, surround constants, `D_CALCULATE`).

## 1. Overview and role

Self-contained CIECAM02 forward (XYZ -> JCh) and reverse (JCh -> XYZ) model. It is a leaf module: it uses only libm (`pow`, `exp`, `atan`, `cos`, `sin`, `fabs`), `_cmsMallocZero`/`_cmsFree`, and the public structs `cmsCIEXYZ`, `cmsJCh`, `cmsViewingConditions`. Nothing in the rest of the library (pipeline, transform, optimization) calls it; it is used only by user code (and the testbed). In the Rust port it is a standalone `lcms_core` module with no dependency on pipelines, tags, or contexts.

The handle is built once by `Init` (precomputes the viewing-condition constants and the adapted/compressed white point `adoptedWhite`) and then `Forward`/`Reverse` are pure functions of (model, input).

## 2. Function inventory

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| compute_n | static | 4 | n = Yb / Yw | simple | f64 division |
| compute_z | static | 4 | z = 1.48 + pow(n, 0.5) | complex | uses `pow`, not `sqrt`; see section 4 |
| computeNbb | static | 4 | Nbb = 0.725 * pow(1/n, 0.2) | complex | `pow` |
| computeFL | static | 10 | luminance adaptation factor FL | complex | several `pow` with exponents 4.0, 2.0, 1/3 |
| computeD | static | 7 | D = F * (1 - (1/3.6) * exp((-LA-42)/92)) | complex | `exp` |
| XYZtoCAT02 | static | 8 | XYZ -> CAT02 RGB (3x3 matrix) | simple | evaluation order fixed |
| ChromaticAdaptation | static | 12 | RGB -> RGBc with D and white | simple | operation order matters |
| CAT02toHPE | static | 20 | RGBc -> HPE RGBp, matrix M computed at runtime from products | complex | M entries are sums of products evaluated in f64; keep expression form |
| NonlinearCompression | static | 22 | RGBp -> RGBpa (sign-split, pow 0.42), computes A | complex | `pow`, sign handling, +0.1 |
| ComputeCorrelates | static | 66 | a,b,h,e,H,J,Q,t,C,M,s | complex | atan quadrant logic, piecewise hue-quadrature, many `pow` |
| InverseCorrelates | static | 56 | from J,C,h compute A, a, b, RGBpa | complex | sin/cos branch selection, t<=0 special case |
| InverseNonlinearity | static | 16 | RGBpa -> RGBp | complex | `pow(x, 1/0.42)` |
| HPEtoCAT02 | static | 20 | RGBp -> RGBc via runtime-computed matrix | complex | same as CAT02toHPE |
| InverseChromaticAdaptation | static | 8 | RGBc -> RGB | simple | operation order matters |
| CAT02toXYZ | static | 8 | RGB -> XYZ | simple | |
| cmsCIECAM02Init | exported | 68 | alloc model, surround switch, precompute constants, adopted white | simple (glue) but depends on complex helpers | becomes `Cam02::new(&ViewingConditions) -> Cam02`; no failure path (allocation removed) |
| cmsCIECAM02Done | exported | 5 | free | simple | removed; Rust `Drop` |
| cmsCIECAM02Forward | exported | 25 | pipeline of helpers | simple | `forward(&self, XYZ) -> JCh` |
| cmsCIECAM02Reverse | exported | 25 | pipeline of helpers | simple | `reverse(&self, JCh) -> XYZ` |

Total: 15 static + 4 exported = 19 functions (the 4 CMSEXPORT ones: Init, Done, Forward, Reverse).

## 3. Data structures and Rust mapping

C structs:
- `CAM02COLOR` (all f64): `XYZ[3], RGB[3], RGBc[3], RGBp[3], RGBpa[3], a, b, h, e, H, A, J, Q, s, t, C, M, abC[2], abs[2], abM[2]`. Passed and returned **by value** through every helper (the helpers mutate a copy and return it). Only some fields are written/read: `e`, `t`, `abC`, `abs`, `abM` are never used (locals shadow `e`,`t`). Rust: `#[derive(Clone, Copy, Default)] struct Cam02Color { xyz: [f64;3], rgb: [f64;3], rgbc: [f64;3], rgbp: [f64;3], rgbpa: [f64;3], a, b, h, big_h, big_a, j, q, s, c, m: f64 }`. Drop the unused fields. Helpers can take `mut clr: Cam02Color` by value and return it (matches C), or `&mut`; either is fine as there is no aliasing. Note `memset(&clr,0)` => `Default`.
- `cmsCIECAM02` (model): `adoptedWhite: CAM02COLOR, LA, Yb, F, c, Nc, surround: u32, n, Nbb, Ncb, z, FL, D, ContextID`. Rust: `pub struct Cam02 { adopted_white: Cam02Color, la, yb, f, c, nc, surround: Surround, n, nbb, ncb, z, fl, d: f64 }`. Drop `ContextID`. Opaque `cmsHANDLE` becomes an owned struct (no `void*`, no Box needed).
- `cmsViewingConditions`: `{ whitePoint: CIEXYZ, Yb: f64, La: f64, surround: u32, D_value: f64 }` -> Rust struct `ViewingConditions` with `surround: Surround` and `d_value: Option<f64>`/`enum DValue { Calculate, Fixed(f64) }`. Caution: C compares `D == D_CALCULATE` (i.e. `== -1.0` exactly); to remain bit-compatible with C callers passing -1.0, the wasm/JS-facing constructor should map -1.0 to Calculate. Any other value (including other negatives) is used as D verbatim.
- Surround: C `#define`s AVG=1, DIM=2, DARK=3, CUTSHEET=4 with `default:` (any other u32, including 0 and AVG) = average. Rust `enum Surround { Average, Dim, Dark, CutSheet }` with a `from_u32` that maps unknown values to `Average`, preserving the default branch.
- Parameter table per surround: CutSheet F=0.8,c=0.41,Nc=0.8; Dark F=0.8,c=0.525,Nc=0.8; Dim F=0.9,c=0.59,Nc=0.95; default F=1.0,c=0.69,Nc=1.0.
- `cmsCIEXYZ`, `cmsJCh` come from other units (`lcms_core` types); reuse them.
- No function pointers, no void* user data, no unions; no trait objects needed. The model is immutable after construction, hence `Send + Sync` and trivially shareable between threads.

Error handling: none in C except NULL on alloc failure; Rust `new` is infallible. `_cmsAssert` on null pointers disappears.

## 4. Numeric fidelity notes (bit-for-bit)

All arithmetic is IEEE-754 binary64. There is no fixed point, no float32, no rounding to integer. Fidelity depends on three things:

1. **Expression evaluation order and no FMA contraction.** Rust does not contract `a*b + c` into FMA by default (LLVM only fuses with explicit `mul_add`; wasm32 has no FMA anyway outside relaxed-simd). C builds with GCC on x86-64 without `-ffast-math` also normally do not fuse (GCC defaults to `-ffp-contract=fast` only when the target has FMA, e.g. `-march=native`). The differential-test C build must be compiled with `-ffp-contract=off` (and on aarch64 macOS, clang defaults to `-ffp-contract=on`, which DOES fuse within an expression; pass `-ffp-contract=off`). Keep every expression in the same left-to-right association as C. Do not rewrite `x/100.0` as `x*0.01`, do not reassociate sums, do not factor constants.

2. **Runtime-computed matrices.** `CAT02toHPE` and `HPEtoCAT02` rebuild M each call from products of literals, e.g.
```c
M[0] =(( 0.38971 *  1.096124) + (0.68898 * 0.454369) + (-0.07868 * -0.009628));
M[2] =(( 0.7328 *  0.201908) + (0.4296 * 0.000008) - 0.1624);
M[6] =(-0.009628);
```
   Rust constant-folds f64 identically (IEEE, const evaluation is exact binary64 round-to-nearest per op), so these can be `const` or computed inline, but each product and sum must be done in the same order with the same grouping, evaluated as f64 (not computed at higher precision). Note in `HPEtoCAT02` M[2], M[5], M[8] the third term is a standalone `- 0.1624` / `+ 0.0061` / `+ 0.9834` added after the two products; `M[0]` has only two products (no third term). Reproduce literally. Note the signs in the C text: `(-0.07868 * -0.009628)` is positive product.

3. **libm functions.** `pow`, `exp`, `atan`, `cos`, `sin` are used. They are not required by IEEE to be correctly rounded, so bit-exactness against the C build depends on the libm. Rust `std` `f64::powf` etc. call the platform libm (glibc/ macOS libm); in `no_std` there is no `f64::powf`, so `lcms-core` needs the `libm` crate (pure-Rust port of musl), whose results may differ in the last ulp from glibc/Apple libm for `pow`/`exp`/`cos`/`sin`/`atan`. Decision for the plan: define a small internal `math` shim (`pow, exp, atan, sin, cos, fabs`) with a feature choosing `libm` (default for no_std/wasm) vs `std`. For the differential test, either (a) link the C reference against musl-compatible libm or (b) accept a tolerance of a few ulp (e.g. <= 2-4 ulp) for functions with these transcendentals, and demand exact equality only for the matrix/linear stages. State this tolerance explicitly in the tests. Also `pow(x, 0.5)` is `pow`, NOT `sqrt` (they are both correctly rounded in glibc/musl for 0.5 in practice, but keep `pow(.,0.5)` through the shim for fidelity; may substitute `sqrt` only if the differential test proves identical). `pow(k, 4.0)`, `pow(x, 2.0)` likewise must remain `pow` (not `x*x`), since pow(x,2) is exact in glibc but not guaranteed elsewhere.

4. **Specific snippets to preserve.**
   - Constants of pi are truncated: `3.141592654`, NOT `core::f64::consts::PI`. Both `r2d = (180.0 / 3.141592654)` and `d2r = (3.141592654 / 180.0)` (the latter is a division of literals, constant-folded identically). Using real PI would change results around 1e-10 relative. This is the most likely source of mismatch.
   - Forward `e` and hue angle: `e = ((12500.0 / 13.0) * pMod->Nc * pMod->Ncb) * (cos((clr.h * d2r + 2.0)) + 3.8);` note the `+ 2.0` radians inside cos (spec's eccentricity uses h in radians + 2).
   - Hue atan logic (exact branches, comparisons against exact 0):
```c
if (a == 0) { if (b == 0) h = 0; else if (b > 0) h = 90; else h = 270; }
else if (a > 0) { temp = b / a;
    if (b > 0) h = r2d*atan(temp); else if (b == 0) h = 0; else h = r2d*atan(temp) + 360; }
else { temp = b / a; h = r2d*atan(temp) + 180; }
```
     Uses `atan(b/a)` (not `atan2`). NaN inputs fall to the last `else`.
   - Hue quadrature boundaries are `<` comparisons at 20.14, 90.0, 164.25, 237.53, with five piecewise formulas; the last branch uses `(360 - clr.h + 20.14)/0.8` where `360` is an int literal promoted to double. `clr.H` is computed but never output (Forward only returns J, C, h) -- still port it (harmless) or drop it; dropping is safe because it has no influence on J/C/h. Recommend keeping for completeness behind a struct field only if a future API exposes H; otherwise skip. (Decision for coder: keep, cost is trivial.)
   - J: `100.0 * pow((A / adoptedWhite.A), (c * z))`.
   - Q: `(4.0 / c) * pow((J/100.0), 0.5) * (adoptedWhite.A + 4.0) * pow(FL, 0.25)`; left-to-right multiplication.
   - t: `(e * pow(((a*a)+(b*b)), 0.5)) / (RGBpa[0] + RGBpa[1] + ((21.0/20.0) * RGBpa[2]))`.
   - C: `pow(t, 0.9) * pow((J/100.0), 0.5) * pow((1.64 - pow(0.29, n)), 0.73)`.
   - M, s: `M = C * pow(FL,0.25); s = 100.0 * pow((M / Q), 0.5)` (s unused in output).
   - Division by zero/NaN: no guards in Forward. If J=0 -> Q=0 -> s=NaN (unused). If denominator in `t` is 0 -> inf/NaN propagating into C. Rust f64 follows same IEEE semantics (no panics on float div by zero); do not add checks. Do not use `debug_assert` on these.
   - InverseCorrelates special case: `if (t <= 0.0) { a = b = 0.0; }` — NaN t goes to the `else` branch (comparison false); preserve with `if t <= 0.0`, not `if !(t > 0.0)`. Branch selection `fabs(sin(hr)) >= fabs(cos(hr))`, with the exact expression forms for b and a, including `cos(hr)/sin(hr)` and `sin(hr)/cos(hr)` (not tan/cot). `3.141592654 / 180.0` for d2r. Note the `else` branch term: `(p5 + (2.0 + p3) * (220.0/1403.0) - ((27.0/1403.0) - p3 * (6300.0/1403.0)) * (sin(hr)/cos(hr)))`. The `if` branch: `(p4 + (2.0+p3) * (220.0/1403.0) * (cos(hr)/sin(hr)) - (27.0/1403.0) + p3 * (6300.0/1403.0))`. Copy verbatim (they are not algebraically identical forms; do not "simplify").
   - InverseNonlinearity: `c1 = -1 if (RGBpa[i]-0.1) < 0 else 1;` `RGBp[i] = c1 * (100.0/FL) * pow((27.13*fabs(RGBpa[i]-0.1)) / (400.0 - fabs(RGBpa[i]-0.1)), 1.0/0.42)`. `1.0/0.42` is a literal division (constant folded to the same f64). Left-to-right: `(c1 * (100.0/FL)) * pow(...)`.
   - NonlinearCompression: negative branch `temp = pow((-1.0 * FL * RGBp[i] / 100.0), 0.42)`, i.e. `((-1.0*FL)*RGBp)/100.0`; result `(-1.0*400.0*temp)/(temp+27.13) + 0.1`. Positive branch `(FL*RGBp/100.0)`. Condition `RGBp[i] < 0` (so -0.0 and NaN go to positive branch). `A = (((2.0*RGBpa[0]) + RGBpa[1] + (RGBpa[2]/20.0)) - 0.305) * Nbb`.
   - computeFL: `k = 1/((5*LA)+1); FL = 0.2*pow(k,4.0)*(5*LA) + 0.1*(pow((1.0-pow(k,4.0)),2.0))*(pow((5.0*LA),(1.0/3.0)))`. Order: `((0.2*pow(k,4))*(5LA)) + ((0.1*pow(..,2))*pow(..,1/3))`.
   - computeD: `temp = 1.0 - ((1.0/3.6) * exp((-LA - 42) / 92.0)); D = F * temp;` (`-pMod->LA - 42` is `(-LA) - 42`).
   - ChromaticAdaptation: `RGBc[i] = ((Yw * (D / Wrgb[i])) + (1.0 - D)) * RGB[i]`. InverseChromaticAdaptation: `RGB[i] = RGBc[i] / (((Yw * D) / Wrgb[i]) + 1.0 - D)`: note here it is `(Yw*D)/Wrgb`, a DIFFERENT association than the forward `Yw*(D/Wrgb)`, and `+ 1.0 - D` is `((x + 1.0) - D)`. Preserve both exactly.
   - In `Init`, order of computation: n, z, Nbb, FL are computed BEFORE D; `D` is computed after FL only if `D == -1`; `Ncb = Nbb`. The adopted-white pipeline is XYZtoCAT02 -> ChromaticAdaptation (which uses `adoptedWhite.RGB[i]` as both the white and as input, since `clr` is `adoptedWhite` itself; RGBc[i] therefore = ((Yw*(D/RGBw[i])) + (1-D)) * RGBw[i]) -> CAT02toHPE -> NonlinearCompression (writes `adoptedWhite.A` and `RGBpa`). Because `clr` is passed by value, the helper sees `pMod->adoptedWhite` (old) and writes into the copy; Rust must read the white's RGB from a copy/ before assignment (borrow checker will force this: take `let w = self.adopted_white;`). The final adoptedWhite must hold XYZ, RGB, RGBc, RGBp, RGBpa, A.
   - `Forward` zero-initialises clr; `Reverse` too, with `a`,`b`,`h`,`C`,`J` set only; `InverseCorrelates` reads only J,C,h from clr, `adoptedWhite.A`, n, Nc, Ncb, c, z, Nbb.
   - `Reverse` ignores `XYZ` of white except through `adoptedWhite.XYZ[1]` and `.RGB[i]` in the inverse adaptation. `e` in `InverseCorrelates` is computed with `clr.h` (must be the input h).
   - `t` in the inverse can be NaN/inf for J=0 (`pow(0/..)`): `pow(clr.C / (sqrt(0)*...), 1/0.9)` = pow(inf or NaN,...). Same IEEE behaviour; no special handling.

5. **Struct-by-value copies**: copying `CAM02COLOR` has no numeric effect. Fine.

## 5. wasm32 / no_std concerns

- No file I/O, threads, time, or global state. Pure f64 math, so ideal for `lcms-core` no_std.
- Only dependency is transcendental math: in `no_std` use the `libm` crate (or `core::f64` intrinsics are unavailable for pow/exp/sin/cos/atan before `std`). On wasm32-unknown-unknown with `std`, `f64::powf` etc. link to Rust's compiler-builtins/`libm` implementation, so results equal the `libm` crate, not glibc. Therefore bit-exact match to the C build holds only if the C reference is also built against a musl-like libm; otherwise expect up-to-1-ulp differences in `pow`/`exp`/`cos`/`sin`/`atan`, which can compound through `pow` chains (J, Q, C). Plan the differential test with an ulp tolerance and also a "same-libm" mode (link the C reference with a build of musl/`libm` or compile the C module to wasm via wasi-sdk (wasi-libc uses musl math) and compare wasm-vs-wasm; that gives true bit-exactness).
- `fabs` -> `f64::abs` is available in core (via `core::f64` intrinsic since 1.85 for `abs`; `abs` is in core). OK either way.
- No SIMD, no FMA; ensure no `mul_add` is used. Do not enable `relaxed-simd`.
- f64 only; JS interop is natural (wasm-bindgen f64). Provide `Cam02::new(vc)`, `forward`, `reverse` as plain `Copy` struct APIs; the JS API can wrap them. No allocation required at all (the model struct is POD), so even `alloc` is not needed for this module.
- Constants: `D_CALCULATE = -1` compare must be exact `==`.

## 6. Proposed port units

The module is small (~490 C lines, ~19 functions). One coding unit is appropriate; splitting would create more coordination than value. Two units are proposed to separate the mechanical shell from the numerically subtle kernel, if the orchestrator wants a Haiku/Sonnet split:

1. `cam02_types_and_api` (SIMPLE): `CAM02COLOR`/`Cam02`/`ViewingConditions`/`Surround`/`DValue` types, `Cam02::new` (surround table, order of precompute calls), `forward`/`reverse` pipelines, removal of `Done`. ~120 C lines. Depends on unit 2 (calls helpers) and `lcms_core` types `CIEXYZ`, `JCh`, plus math shim.
2. `cam02_kernel` (COMPLEX): `compute_n, compute_z, computeNbb, computeFL, computeD, XYZtoCAT02, ChromaticAdaptation, CAT02toHPE, NonlinearCompression, ComputeCorrelates, InverseCorrelates, InverseNonlinearity, HPEtoCAT02, InverseChromaticAdaptation, CAT02toXYZ`. ~370 C lines. Depends only on the math shim (`pow, exp, atan, sin, cos, abs`). Complex due to exact expression order, truncated pi, libm fidelity.

Both could also be handed to one Sonnet coder as a single unit (recommended alternative: single COMPLEX unit `cam02`, ~490 LOC) given the strong coupling and the small size.

Proposed Rust module: `lcms_core::cam02` (file `cam02.rs`), with `math` shim in `lcms_core::math` shared with other units.

## 7. Suggested differential tests

Build the C reference with `-ffp-contract=off` and without `-ffast-math`, and expose via a small harness (C shim calling `cmsCIECAM02Init/Forward/Reverse`, linked into the Rust test harness through `cc`/FFI in a dev-only crate, native only).

1. **Init constants**: for a grid of viewing conditions (white points D50 {0.9642,1.0,0.8249}, D65 {0.9505,1,1.089}, A; Yb in {5, 20, 50}; La in {1, 20, 63.66, 318, 1000}; all 5 surround values including 0 and 99 for default branch; D in {D_CALCULATE, 0, 0.5, 1.0, -2.0}), compare `n, z, Nbb, Ncb, FL, D, F, c, Nc`, and adoptedWhite `A`, `RGB*` (need a debug accessor on the Rust side / `cfg(test)`; in C read via a copy of the struct layout in the test harness or by patching a test-only getter). Expect exact equality for non-libm-dependent values (F, c, Nc) and tolerance/exact for the rest depending on libm mode.
2. **Forward grid**: XYZ sampled on a 17^3 grid in [0, 1.2] plus edge cases (0,0,0), white, tiny values 1e-12, values yielding negative RGBp (e.g. XYZ with large Z, negative XYZ components like (-0.1,0.2,0.3)), a == 0 / b == 0 hue cases (neutrals: XYZ = white * k for k in {0, 0.01, 0.18, 1, 2}), hue quadrant boundaries (search for inputs giving h just around 20.14, 90, 164.25, 237.53, 0, 90, 180, 270). Compare J, C, h (compare as u64 bits where the same libm; else <= 4 ulp, ignoring both-NaN equal).
3. **Reverse grid**: J in {0, 1e-9, 10, 50, 100, 120}, C in {0, 0.1, 10, 50, 100, 200}, h in {0, 1, 20.13, 20.14, 45, 90, 135, 164.25, 180, 225, 237.53, 270, 315, 359.999, 360, -10, 400} (covers the sin/cos branch selection |sin|>=|cos| at 45/135/225/315 exactly, plus t<=0 for C=0). Include J=0 and NaN inputs (expect NaN-compatible behaviour: compare bit patterns after canonicalising NaN).
4. **Round trip**: Forward then Reverse over random XYZ (seeded), compare Rust round trip output against C round trip output bit-wise (and sanity check |XYZ - roundtrip| < 1e-6 for in-gamut values).
5. **Pi constant sentinel**: a test that fails if `core::f64::consts::PI` is used (e.g. a hue test where results differ at 1e-10 level), or simply rely on the bit-exact grid.
6. **Reproduce the testbed**: `testbed/testcms2.c` CIECAM02 checks (see `Check` functions referencing cmsCIECAM02) as Rust unit tests with the same tolerances.
7. **ulp report mode**: test that prints max ulp difference per output for the libm-backed run, to decide the tolerance policy for the libm choice (glibc vs `libm` crate vs wasm).
