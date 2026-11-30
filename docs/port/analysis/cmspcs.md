# Porting spec: cmspcs (src/cmspcs.c, 949 lines)

Proposed Rust module: `lcms_core::pcs` (no_std + alloc; in practice needs only `core` plus a libm).

## 1. Overview and role

`cmspcs.c` holds the PCS (Profile Connection Space) math and the colour-space-signature utilities:

- XYZ <-> xyY, XYZ <-> CIE Lab (f / f^-1 with the CIE 15:2004 linear toe), Lab <-> LCh.
- ICC encodings of Lab (v2 16-bit "0xFF00" and v4 16-bit "0xFFFF") and XYZ (u1Fixed15) into `u16[3]` and back.
- Colour difference metrics: dE76, CIE94, BFD, CMC, CIEDE2000.
- Colour-space helpers: signature <-> LCMS PT_* notation, channel counts, default CLUT grid sizes, white/black endpoints per space.

Pipeline role: leaf utility module. Used by cmsio1/cmsgmt (gamut check, black point), cmsopt/cmscnvrt (Lab<->XYZ stages via cmsxform/cmslut), cmspack (Lab encodings), cmsgamma/cmssamp (`cmsDeltaE`, endpoints), cmsvirt, cmsps2 and others. Depends only on `cmsD50_XYZ()` (cmswtpnt.c), `_cms15Fixed16toDouble` (cmsplugin.c), and inline helpers from lcms2_internal.h. There is no state and no allocation.

## 2. Function inventory

"static" = file-local. Lines are approximate.

| name | vis | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| cmsXYZ2xyY | exported | 10 | XYZ -> xyY. `ISum=1/(X+Y+Z)`, x=X*ISum, y=Y*ISum, Y=Y | simple | Keep reciprocal-multiply (NOT X/sum) for bit match. Sum=0 gives inf/NaN; do not guard. |
| cmsxyY2XYZ | exported | 6 | xyY -> XYZ | simple | Keep exact operation order (see sec 4). y=0 gives inf/NaN. |
| f | static | 9 | Lab forward companding | simple | Needs `cbrt`? NO: C uses `pow(t,1.0/3.0)`; must use powf64 not cbrt (differs in ulp). |
| f_1 | static | 8 | Lab inverse companding | simple | Note the inverse limit is 24/116 on the *encoded* value. |
| cmsXYZ2Lab | exported | 15 | XYZ->Lab with white point (NULL = D50) | simple | `Option<&CIEXYZ>` -> D50 constant. Division by white components. |
| cmsLab2XYZ | exported | 15 | Lab->XYZ | simple | Uses `0.002*a`, `0.005*b` (not /500, /200). |
| L2float2 / ab2float2 | static | 8 | v2 decode: v/652.8, v/256-128 | simple | |
| L2Fix2 / ab2Fix2 | static | 8 | v2 encode via `_cmsQuickSaturateWord(L*652.8)`, `((ab+128)*256)` | simple | |
| L2float4 / ab2float4 | static | 8 | v4 decode: v/655.35, v/257-128 | simple | |
| cmsLabEncoded2FloatV2 | exported | 6 | decode v2 | simple | `[u16;3] -> CIELab` |
| cmsLabEncoded2Float | exported | 6 | decode v4 | simple | |
| Clamp_L_doubleV2 / Clamp_ab_doubleV2 | static | 20 | clamp L to [0, 0xFFFF*100/0xFF00], ab to [-128, 65535/256-128] | simple | L_max const expr: `(0xFFFF*100.0)/0xFF00` evaluated in double. |
| cmsFloat2LabEncodedV2 | exported | 12 | encode v2 | simple | Clamp then saturate-round. |
| Clamp_L_doubleV4 / Clamp_ab_doubleV4 | static | 18 | L [0,100], ab [-128,127] | simple | |
| L2Fix4 / ab2Fix4 | static | 10 | `L*655.35`, `(ab+128)*257` | simple | |
| cmsFloat2LabEncoded | exported | 12 | encode v4 | simple | |
| RADIANS | static | 4 | `(deg*M_PI)/180.` | simple | Multiply then divide; do NOT use `to_radians()` (it multiplies by pi/180 constant) |
| atan2deg | static | 20 | atan2(a,b) in degrees in [0,360], returns 0 if a==b==0 | complex | Uses libm atan2; `h *= (180./M_PI)` then while-loops; NaN input makes loops exit (comparisons false). |
| Sqr | static | 4 | v*v | simple | inline fn |
| cmsLab2LCh | exported | 6 | Lab->LCh: C=pow(a^2+b^2,0.5), h=atan2deg(b,a) | simple | Note arg order (b, a). |
| cmsLCh2Lab | exported | 8 | LCh->Lab: h=(h*PI)/180; a=C*cos h, b=C*sin h | simple | libm cos/sin. |
| XYZ2Fix | static | 4 | `_cmsQuickSaturateWord(d*32768.0)` | simple | |
| cmsFloat2XYZEncoded | exported | 40 | clamp XYZ and encode u1Fixed15 | simple | Clamp order matters (sec 4). |
| XYZ2float | static | 8 | `(v<<1)` as s15Fixed16 then /65536.0 | simple | v promoted to int; use i32. |
| cmsXYZEncoded2Float | exported | 6 | decode XYZ | simple | |
| cmsDeltaE | exported | 10 | dE76 with fabs then pow(...,0.5) | simple | fabs is irrelevant after squaring but keep. |
| cmsCIE94DeltaE | exported | 27 | CIE94 | simple | Straight formula; relies on `sqrt` vs `pow(,0.5)` distinction. |
| ComputeLBFD | static | 12 | BFD lightness | simple | Uses `log` and `M_LOG10E` multiply (not log10). |
| cmsBFDdeltaE | exported | 48 | BFD(1:1) | complex | Long float expression with many trig terms; match operator order exactly, `(180/M_PI)` int/float constant folding: `180/M_PI` is double division. |
| cmsCMCdeltaE | exported | 38 | CMC(l:c) | complex | Same reasons; early return 0 if both L==0. |
| cmsCIE2000DeltaE | exported | 65 | CIEDE2000 | complex | Many libm calls (pow 7.0, exp, sin, cos, sqrt), tolerance consts 180.000001; evaluation order matters. |
| _cmsReasonableGridpointsByColorspace | exported(internal API) | 45 | default CLUT grid points by channels/flags | simple | Pure table logic. |
| _cmsEndPointsBySpace | exported(internal) | 50 | white/black u16 endpoints for Gray/RGB/Lab/CMYK/CMY | simple | Returns pointers to static arrays and channel count; see sec 3. |
| _cmsICCcolorSpace | exported | 45 | PT_* (and magic 1,2) -> ICC signature | simple | Big match. |
| _cmsLCMScolorSpace | exported | 65 | ICC sig -> PT_* | simple | Big match; default returns 0. |
| cmsChannelsOfColorSpace | exported | 65 | channel count or -1 | simple | match -> `Option<u32>`/i32. |
| cmsChannelsOf | exported (deprecated) | 6 | count, 3 on unknown | simple | Wrapper: `unwrap_or(3)`. |

Totals: 44 functions: 23 exported (incl. `_cms*` internal-API ones) and 21 static helpers.

## 3. Data structures and Rust mapping

External types (defined in lcms2.h, owned by another unit's spec, listed here for the mapping only):

- `cmsCIEXYZ {X,Y,Z: f64}`, `cmsCIExyY {x,y,Y}`, `cmsCIELab {L,a,b}`, `cmsCIELCh {L,C,h}` -> `#[derive(Copy,Clone,Debug,Default,PartialEq)] struct` with f64 fields. Functions become methods or free fns returning the value instead of out-params, e.g. `fn xyz_to_lab(white: Option<&CieXyz>, xyz: &CieXyz) -> CieLab`.
- Encoded arrays `cmsUInt16Number[3]` -> `[u16; 3]` in and out.
- `cmsColorSpaceSignature` -> a `#[repr(u32)]` newtype/enum `ColorSpaceSig`. IMPORTANT: ICC signatures read from a file can be arbitrary u32, and the C code handles unknown values (`default:` branches). Prefer `struct ColorSpaceSig(pub u32)` with associated consts (or an enum plus `Unknown(u32)`), so that parse-then-roundtrip is lossless. Do not use a closed enum with transmute.
- `PT_*` notation (ints defined in lcms2.h as `COLORSPACE_SH(x)` values, e.g. PT_GRAY=3, PT_RGB=4 ...) -> `u32`/`i32` consts. Keep magic cases `1` -> Gray and `2` -> RGB in `_cmsICCcolorSpace` (legacy). `_cmsLCMScolorSpace` returns `int` and its default returns 0 (cast from sig type) so PT_ value 0 = unknown.
- `_cmsEndPointsBySpace(Space, **White, **Black, *nOutputs)`: out-pointers to function-local `static cmsUInt16Number[4]` tables (arrays are size 4, only the first n entries are meaningful; remaining zero). Rust: `fn end_points_by_space(space) -> Option<EndPoints>` where `struct EndPoints { white: &'static [u16; 4], black: &'static [u16; 4], n_outputs: u32 }` using `const` arrays (no mutation ever occurs, `static` pointers are not written by callers). The optional out-params (`if (White)`) disappear. Tables: RGB b=(0,0,0) w=(ffff x3); CMYK b=(ffff x4) w=(0 x4); Lab b=(0,8080,8080) w=(ffff,8080,8080) (v4 encoding); CMY b=ffff x3, w=0; Gray b=0 w=ffff. Only Gray, RGB, Lab, CMYK, CMY return true.
- NULL white point in XYZ2Lab/Lab2XYZ -> `Option<&CieXyz>` defaulting to `D50` (0.9642, 1.0, 0.8249; consts `cmsD50X/Y/Z`); do not recompute D50 via xyY.
- No void*, unions, function pointers, plugins, or context chunks in this file. Nothing needs trait objects. The only union is inside `_cmsQuickFloor` (lcms2_internal.h) - see sec 4.

## 4. Numeric fidelity notes (bit-for-bit)

All math is f64. Rust f64 arithmetic is IEEE-754 binary64 with no fused multiply-add and no extended precision, so plain expressions in the same order reproduce C, provided the C reference is built with `-ffp-contract=off` (clang on arm64/macOS defaults to contracting `a*b+c` into FMA within a statement; GCC defaults to `-ffp-contract=fast`!). Differential build for C must set that flag (and no `-ffast-math`), otherwise mismatches in e.g. `(841.0/108.0)*t + (16.0/116.0)`, `Sqr(dL)+Sqr(da)+Sqr(db)` and the dE2000 formulas appear spuriously. Do not use `mul_add` in Rust.

### 4.1 Libm dependency (largest fidelity risk)
Transcendentals used: `pow` (f: `pow(t,1.0/3.0)`; `pow(x,0.5)` in Lab2LCh/DeltaE/CIE94; `pow(...,7.0)` in dE2000), `atan2`, `cos`, `sin`, `exp`, `log`, `sqrt`, `fabs`. `sqrt` and `fabs` are exact. Others are not guaranteed correctly rounded and differ between glibc, macOS libm, musl, and the Rust `libm` crate by up to 1 ulp. Consequences for the port:
- Use `pow`-equivalent (`libm::pow`) and NOT `cbrt` or `sqrt` as substitutes. `pow(x,0.5)` is correctly rounded by most implementations and equals `sqrt(x)` in practice, but is not guaranteed; port faithfully as `libm::pow(x, 0.5)`, and add a differential test to prove equality with `sqrt` before any optimization.
- no_std core has no f64 transcendental functions: depend on the `libm` crate (feature-gated under `no_std`; lcms-std may use `std` f64 methods, but the two must agree - on wasm32, `std` f64::pow compiles to the same compiler-builtins/libm code anyway).
- Expect results to be bit-identical to C only when C uses the same libm algorithm (musl-derived `libm` crate matches musl, nearly always matches glibc for pow/sin/cos/exp/log which are <1 ulp "correctly rounded in nearly all cases"). Differential tests should therefore compare with a tolerance of 0 ulp for exact functions (encode/decode, f, f_1 linear part) and <=1 ulp for trig/pow-based metrics, with the strict-0-ulp result tracked as a goal; decide policy in the harness.

### 4.2 Saturating word rounding (from lcms2_internal.h, used by every encoder)
```c
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d)
{
    d += 0.5;
    if (d <= 0) return 0;
    if (d >= 65535.0) return 0xffff;
    return _cmsQuickFloorWord(d);
}
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d)
{   return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U;  }
// _cmsQuickFloor (default build): temp.val = val + 2^36*1.5; return temp.halves[0] >> 16;
```
Semantics to reproduce: `v = d + 0.5` (double add, rounding of that add matters: e.g. d=0.49999999999999994 gives 1.0 after the add), then `<=0 -> 0`, `>=65535.0 -> 65535`, else floor. The magic-number floor is exact floor for |x|<32768 (the argument is d-32767 in [-32767, 32768)), so in Rust implement as `((d + 0.5)` clamped`).floor() as u16`. A NaN input: `d<=0` and `d>=65535` are both false, so C falls through to the magic-number floor with NaN bits (implementation-defined garbage: low 32 bits of the NaN mantissa >>16 + 32767). Rust `NaN as u16` gives 0 - differs. Decision for the port: define NaN behavior explicitly (suggest mimic C: low-half bits of `(NaN + magic)` -> NaN payload is typically 0x7FF8_0000_0000_0000 + magic -> still NaN with halves[0]=0 -> `(0>>16) + 32767`... and then `(u16)(int)(0) + 32767` = 32767). So C on typical x86/arm returns 32767 for NaN; confirm with a differential test, then reproduce explicitly or document divergence. NaN reachable from `cmsFloat2LabEncoded` etc. since the Clamp helpers use `<`/`>` comparisons which pass NaN through.
Put this helper in a shared `fixed`/`util` module (it is part of lcms2_internal.h, another unit), but this unit needs it first - flag the dependency.

### 4.3 Encodings (constants must be identical)
```c
L2float2(v)  = (double)v / 652.800;          ab2float2(v) = ((double)v / 256.0) - 128.0;
L2Fix2(L)    = QuickSaturateWord(L * 652.8);  ab2Fix2(ab) = QuickSaturateWord((ab + 128.0) * 256.0);
L2float4(v)  = (double)v / 655.35;           ab2float4(v) = ((double)v / 257.0) - 128.0;
L2Fix4(L)    = QuickSaturateWord(L * 655.35); ab2Fix4(ab) = QuickSaturateWord((ab + 128.0) * 257.0);
XYZ2Fix(d)   = QuickSaturateWord(d * 32768.0);
XYZ2float(v) = _cms15Fixed16toDouble((cmsS15Fixed16Number)(v << 1));  // fix32 / 65536.0
```
Division (not multiply by reciprocal) in decoders. `652.800` vs `652.8` are the same double literal.

Clamps:
```c
L_max(V2) = (cmsFloat64Number)(0xFFFF * 100.0) / 0xFF00;   // 6553500.0/65280.0 evaluated in f64 (= 100.39215686...)
ab V2: [-128.0, (65535.0/256.0) - 128.0]     ab V4: [-128.0, 127.0]     L V4: [0.0, 100.0]
```
Clamp comparisons are `if (L < 0) L = 0; if (L > max) L = max;` (NaN passes through, see 4.2). `MAX_ENCODEABLE_XYZ = 1.0 + 32767.0/32768.0`.

### 4.4 XYZ encoder clamp order
```c
if (xyz.Y <= 0) { xyz.X = 0; xyz.Y = 0; xyz.Z = 0; }   // black out all if Y<=0
if (xyz.X > MAX) xyz.X = MAX;  if (xyz.X < 0) xyz.X = 0;   // same for Y, Z
```
Y<=0 zeroes X and Z even when they are positive. Port in the same order. Max encodes 1.99997 -> `0xFFFF`.

### 4.5 Lab companding and xyY
```c
Limit = (24.0/116.0)^3 computed as (24.0/116.0)*(24.0/116.0)*(24.0/116.0)   // two multiplies, left to right
f(t)   = t <= Limit ? (841.0/108.0)*t + (16.0/116.0) : pow(t, 1.0/3.0);
f_1(t) = t <= 24.0/116.0 ? (108.0/841.0)*(t - (16.0/116.0)) : t*t*t;        // (t*t)*t
Lab->L = 116.0*fy - 16.0;  a = 500.0*(fx - fy);  b = 200.0*(fy - fz);
Lab2XYZ: y=(L+16.0)/116.0; x = y + 0.002*a; z = y - 0.005*b; X = f_1(x)*Xn ...
xyY: ISum = 1./(X+Y+Z); x = X*ISum; y = Y*ISum; Y = Y.
xyY2XYZ: X = (x/y)*Y;  Z = ((1 - x - y)/y)*Y;
```
Constants such as `841.0/108.0` must be folded by the compiler identically (IEEE division of two exactly representable doubles; Rust const-eval gives the same). `1.0/3.0` is the double nearest 1/3, not exact 1/3 - pass exactly this to pow.
Note the `t <= Limit` test makes negative t take the linear branch (documented "can handle negative XYZ"); NaN goes to pow -> NaN.

### 4.6 Angles
```c
atan2deg(a,b): h = (a==0 && b==0) ? 0 : atan2(a,b); h *= (180./M_PI);
               while (h > 360.) h -= 360.;  while (h < 0) h += 360.;   // loops, not fmod; result can equal exactly 360.0 never above
RADIANS(d) = (d*M_PI)/180.
LCh2Lab: h = (h*M_PI)/180.0
```
`M_PI` = 3.14159265358979323846 (the f64 nearest; `core::f64::consts::PI` is identical). `180./M_PI` is computed once as a double division then multiplied. `h==360` can survive (e.g. when atan2 returns -0.0 -> h=-0.0, `h<0` false -> stays -0.0; keep sign-of-zero behavior, which affects later `cos` only trivially but affects `to_bits` comparisons). Calls: `cmsLab2LCh` -> `atan2deg(b, a)`; dE2000 -> `atan2deg(b_p, a_p)`.
BFD/CMC use `(Aveh-254)/(180/M_PI)`: here `180/M_PI` is int/double -> `180.0/M_PI` and the angle is *divided* by that (not multiplied by a precomputed factor, not RADIANS()). Preserve this distinct form in those two functions; dE2000 uses RADIANS().

### 4.7 DeltaE formula quirks to preserve
- `cmsDeltaE`: `pow(Sqr(dL)+Sqr(da)+Sqr(db), 0.5)` evaluated left-to-right.
- `cmsCIE94DeltaE`: `dhsq = Sqr(dE)-Sqr(dL)-Sqr(dC)` (uses the sqrt'ed dE re-squared, NOT the direct sum), `dh = dhsq<0 ? 0 : pow(dhsq,0.5)`; `c12 = sqrt(C1*C2)`; `sc = 1.0+0.048*c12`, `sh = 1.0+0.014*c12`; return `sqrt(Sqr(dL) + Sqr(dC)/Sqr(sc) + Sqr(dh)/Sqr(sh))`. dL and dC use fabs.
- `ComputeLBFD`: threshold `7.996969`; `yt = (Sqr((L+16)/116)*((L+16)/116))*100` else `100*(L/903.3)`; return `54.6*(M_LOG10E*(log(yt+1.5))) - 9.6`. Note `L+16` is double+int.
- `cmsBFDdeltaE`: deltah test `Sqr(dE) > (Sqr(L2-L1)+Sqr(deltaC))`; `AveC*AveC*AveC*AveC*AveC*AveC` is explicit left-to-right product chain (not powi); `g = sqrt(Sqr(Sqr(AveC))/(Sqr(Sqr(AveC))+14000))`; Aveh = (h1+h2)/2 with no wraparound handling (intentional). `rc = sqrt(AveC^6/(AveC^6+70000000))`.
- `cmsCMCdeltaE`: early `return 0` if both L==0; hue branch `h>164 && h<345` selects `0.56+fabs(0.2*cos((h+168)/(180/M_PI)))` else `0.36+fabs(0.4*cos((h+35)/(180/M_PI)))`; `sl` computed then overridden to 0.511 if L1<16; `f = sqrt(C^4/(C^4+1900))` with explicit 4-product chain.
- `cmsCIE2000DeltaE`: `G = 0.5*(1 - sqrt(pow((C+Cs)/2,7.0)/(pow((C+Cs)/2,7.0)+pow(25.0,7.0))))`; `pow(25.0,7.0)` should be computed with libm pow (exactly representable 6103515625 anyway); mean hue branch tolerance `fabs(d) <= 180.000001`, delta_h branch `<= -180.000001` and `> 180` (asymmetric - keep); `delta_H = 2*sqrt(C_ps*C_p)*sin(RADIANS(delta_h)/2)`; T uses RADIANS(meanh_p-30), RADIANS(2*meanh_p), RADIANS(3*meanh_p+6), RADIANS(4*meanh_p-63) with signs `1 - 0.17cos + 0.24cos + 0.32cos - 0.2cos`; `Sl = 1 + (0.015*Sqr((Ls+L1)/2-50))/sqrt(20+Sqr((Ls+L1)/2-50))`; `Sc = 1+0.045*(C_p+C_ps)/2`; `Sh = 1+0.015*((C_ps+C_p)/2)*T`; `delta_ro = 30*exp(-Sqr((meanh_p-275)/25))`; `Rc = 2*sqrt(pow(meanC_p,7.0)/(pow(meanC_p,7.0)+pow(25.0,7.0)))`; `Rt = -sin(2*RADIANS(delta_ro))*Rc`; final `sqrt(Sqr(dL/(Sl*Kl)) + Sqr(dC/(Sc*Kc)) + Sqr(dH/(Sh*Kh)) + Rt*(dC/(Sc*Kc))*(dH/(Sh*Kh)))`. Mind C evaluation: `a*b*c` is `(a*b)*c`, and `x/y*z` is `(x/y)*z`. NOTE `C` here is computed from a1,b1 and Cs from as,bs, and the `C_p`, `C_ps` use G computed from the *average* C (standard).
Port by transliterating line by line and keeping every sub-expression's parenthesization. Do not factor out common subexpressions (the C compiler without fast-math also does not change results, but a human refactor can).

### 4.8 Integer/table logic
```c
if (dwFlags & 0x00FF0000) return (dwFlags >> 16) & 0xFF;   // explicit grid points override
// HIGHRES(0x0400): n>4 ->7 ; n==4 ->23 ; else 49
// LOWRES (0x0800): n>4 ->6 ; n==1 ->33 ; else 17
// default:         n>4 ->7 ; n==4 ->17 ; else 33
```
`nChannels = cmsChannelsOf(cs)` (3 for unknown). HIGHRES is tested first when both flags set. `_cmsLCMScolorSpace` unknown -> 0; `cmsChannelsOfColorSpace` unknown -> -1.

## 5. wasm32 / no_std concerns

- No file I/O, threads, SIMD, time, or allocation. Pure functions on stack data; trivially `no_std` and `Send + Sync`.
- Math functions: `core` lacks `f64::{powf, atan2, sin, cos, exp, ln}` (only available in std; `sqrt`/`floor`/`abs` are in `core` for recent Rust only with std, otherwise via libm). Use `libm` crate in lcms-core (add as a dependency; or an internal `math` shim module with `#[cfg]` to std). On wasm32-unknown-unknown, std's f64 math also lowers to compiler-builtins libm, so results should match `libm` crate results; native tests against glibc/macOS libm are where mismatches can arise (see 4.1).
- Rust does not use x87 / extended precision on x86_64 or wasm32; no excess-precision problem (C reference must also be built for SSE2/arm64 doubles, `-ffp-contract=off`).
- `_cmsQuickFloor` magic-number trick relies on endianness (`CMS_USE_BIG_ENDIAN`) and union type punning: drop it, use `floor`. wasm32 and all targets are little-endian anyway.
- Static tables for endpoints become `const` arrays; no `static mut`.
- Avoid `as u16` on f64 for NaN/out-of-range reliance; saturation is explicit in the helper.
- `i32` for PT_/channels return (`cmsInt32Number`); signatures are `u32` (4 ASCII chars). wasm32 `usize` is 32-bit: not relevant here.

## 6. Proposed port units

| unit | functions | complexity | depends on | est C LOC |
|---|---|---|---|---|
| pcs_colorspace_tables | `_cmsICCcolorSpace`, `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`, `cmsChannelsOf`, `_cmsReasonableGridpointsByColorspace`, `_cmsEndPointsBySpace` | simple | `ColorSpaceSig` consts and PT_* consts (lcms2.h types unit), `cmsFLAGS_*` | 260 |
| pcs_xyz_lab_encoding | `cmsXYZ2xyY`, `cmsxyY2XYZ`, `f`, `f_1`, `cmsXYZ2Lab`, `cmsLab2XYZ`, all L/ab encode/decode + clamps (V2, V4), `cmsLabEncoded2Float(V2)`, `cmsFloat2LabEncoded(V2)`, `XYZ2Fix`, `cmsFloat2XYZEncoded`, `XYZ2float`, `cmsXYZEncoded2Float` | complex | `_cmsQuickSaturateWord` (internal util), `_cms15Fixed16toDouble`, `D50` consts, libm `pow` | 280 |
| pcs_lch_deltae | `RADIANS`, `atan2deg`, `Sqr`, `cmsLab2LCh`, `cmsLCh2Lab`, `cmsDeltaE`, `cmsCIE94DeltaE`, `ComputeLBFD`, `cmsBFDdeltaE`, `cmsCMCdeltaE`, `cmsCIE2000DeltaE` | complex | libm (`pow, atan2, sin, cos, exp, log, sqrt`), pcs_xyz_lab_encoding not required | 330 |

Rationale for "complex" on the second unit: bit-exact saturating rounding, NaN behavior, and fixed-point encodings with constants that must be bit-equal; third: long float expressions and libm fidelity. The first unit is purely mechanical, ideal for the Haiku coder. Units 2 and 3 are independent of each other (3 only needs `Lab`/`LCh` types). Suggest the shared helpers `quick_saturate_word`, `s15f16_to_f64`, `D50` and the colour structs be placed in a shared `types`/`fixed` module owned by another unit; if not yet available, unit 2 should stub them.

## 7. Suggested differential tests

Harness: build the C library with `-ffp-contract=off -O2` (no fast-math) and a small C shim exporting each function over flat buffers; run the same inputs through Rust and compare `to_bits()` for f64 and raw u16s.

1. Encoders (exhaustive/near-exhaustive): for all u16 values 0..=65535 compare `cmsLabEncoded2Float(V2)` and `Float` on each channel (65536 each) and `cmsXYZEncoded2Float`; round-trip: encode(decode(v)) == v for all v (verifies both implementations agree, and for V2/V4 documents any asymmetry).
2. Float->encoded: sweep L in [-5, 110] and a,b in [-140, 140] with fine steps, plus exact boundaries: 0, 100, `100.39215686274509`, -128, 127, 127.99609375, 127.00390625 (65535/256-128), half-way points `(k+0.5)/652.8`, `(k+0.5)/655.35`, `(k+0.5)/257-128`, nextafter of these, 0.49999999999999994 cases in the saturate helper; random 10^7 triples. Include +/-inf, NaN, -0.0, subnormals. For NaN decide/verify C result (expected 32767 per 4.2).
3. XYZ encoding: values around 0, 1.0, 1.99997, 2.0 (`MAX_ENCODEABLE_XYZ` = 1.999969482421875), negative X/Z with positive Y, Y<=0 with positive X/Z (all zero output), NaN.
4. Lab<->XYZ: random XYZ in [-0.2, 2.0], with D50 default (None) and a custom white (D65: 0.9505, 1.0, 1.089); points straddling the break `(24/116)^3 = 0.008856...` and `24/116` using nextafter neighbors; negative values; check `cmsXYZ2Lab(cmsLab2XYZ(x))` equal bits in both implementations. Expect pow() to be the only source of potential ulp deviation - report ulp histogram.
5. xyY: random XYZ including zero sum (inf/NaN) and y=0 inputs; compare bits (NaN payload compare by is_nan only).
6. LCh: random Lab, plus axis cases (a=b=0 -> h=0, a=0/b>0 -> 90, a<0 b=0 -> 180, b<0 -> 270+, -0.0 inputs, `a==0, b==-0.0`), tiny b values near atan2 branch cuts, checking the `while` loop wrap results (including h exactly 360). Round-trip LCh2Lab.
7. Delta E: random pairs over L in [0,100], a,b in [-128,128], plus pathological sets: identical Labs (0), both L==0 (CMC early exit), L1<16 (CMC sl override), hue straddling 164/345 (CMC), L at 7.996969 +/- ulp (BFD), C near 0, hue differences near 180 +/- 1e-6 and sums near 360 (dE2000 branches), Sharma's 34 published CIEDE2000 test pairs (reference values at 4 decimals) as sanity, and cmsCIE2000DeltaE with non-unit Kl, Kc, Kh (e.g., 2,1,1 and 0.5,2,3). Compare bits; tolerate/record ulp differences (<=1 ulp for libm-driven) and failing that, escalate to checking libm equivalence of `pow/atan2/sin/cos/exp/log` alone on the used argument ranges.
8. libm unit test: 10^6 random args for pow(x,1/3), pow(x,0.5) vs sqrt, pow(x,7.0), atan2(b,a), sin/cos in [-4pi,4pi], exp(-x^2), log(1.5..101.5) against the C libm to establish ulp error of the Rust libm choice.
9. Tables: for all u32 values 0x00000000..0x0000FFFF and all four-char ICC signatures in the ICC registry plus random u32: compare `_cmsICCcolorSpace` for PT_* ints 0..=40 (including the 1 and 2 aliases), `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`, `cmsChannelsOf` (unknown -> 3, channels -> -1), for every `cmsSig*` constant (including `cmsSig1colorData..cmsSig15colorData` and MCH1..MCHF aliases, noting MCHA..MCHF map to 10..15).
10. `_cmsReasonableGridpointsByColorspace`: cross product of colour spaces (Gray, RGB, CMYK, 5..15-channel MCH, unknown) with flag combos {0, HIGHRES, LOWRES, HIGHRES|LOWRES, explicit grid bytes 0..255 `<<16`, grid byte + HIGHRES}; verify the explicit-grid override wins and masks `& 0xFF`.
11. `_cmsEndPointsBySpace`: all spaces; confirm TRUE only for Gray, RGB, Lab, CMYK, CMY; verify arrays and nOutputs; check with NULL out-params in C (Rust has none).
12. Whole-pipeline smoke test: a sRGB->Lab transform via the C library vs the port once other units exist, to confirm these primitives feed identical stage outputs.
