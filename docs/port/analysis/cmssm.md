# cmssm.c porting spec (Gamut Boundary Descriptor)

## 1. Overview
`src/cmssm.c` (736 lines, ~480 live; the VRML dumper at the end is `#if 0` and must NOT be ported) implements a Gamut Boundary Descriptor (GBD) using Jan Morovic's "segment maxima" method. Lab points (centered at L*=50, a=b=0) are converted to spherical coords (r=C-ish radius, alpha=hue angle in degrees, theta=polar angle from L axis in degrees) and binned into a 16x16 sector grid, keeping the max-radius point per sector. `cmsGDBCompute` fills empty sectors ("modeled") by intersecting a ray with segments joining neighbouring specified sectors (softSurfer closest-line-to-line). `cmsGDBCheckPoint` tests whether a Lab is inside the hull.
Pipeline role: standalone, leaf utility (used by gamut-check/black-point-ish tooling, e.g. tificc/transicc-type apps). Not used in the transform pipeline. It depends only on: `cmsVEC3` helpers in cmsmtrx.c (`_cmsVEC3init/minus/dot`), `MATRIX_DET_TOLERANCE` (= 0.0001, lcms2_internal.h:142), `cmsCIELab`, libm (atan2, sqrt, sin, cos, floor, fabs), `cmsSignalError` (to become Result/Err).

Exported API: `cmsGBDAlloc`, `cmsGBDFree`, `cmsGDBAddPoint`, `cmsGDBCompute`, `cmsGDBCheckPoint` (note the GBD/GDB naming inconsistency in C).

## 2. Function inventory
| name | static/exported | C lines | purpose | complexity | notes |
|---|---|---|---|---|---|
| `_cmsAtan2` | static | 15 | atan2 in degrees, always in [0,360) via `while(a<0) a+=360`; (0,0)->0 | simple | `libm::atan2` needed in no_std; keep exact formula `(atan2(y,x)*180.0)/M_PI` |
| `ToSpherical` | static | 20 | Lab-vec (L,a,b) -> (r,alpha,theta) | simple | r==0 -> alpha=theta=0. alpha=atan2(a,b), theta=atan2(sqrt(a²+b²),L) |
| `ToCartesian` | static | 20 | spherical -> vec | simple | sin/cos of `(M_PI*deg)/180.0` (multiplication order matters) |
| `QuantizeToSector` | static | 10 | floor-based sector index, saturated to 15 | simple | cast of floor to i32 |
| `LineOf2Points` | static | 8 | line a + t*(b-a) | simple | |
| `GetPointOfLine` | static | 6 | evaluate line | simple | `a + t*u` per component (no FMA!) |
| `ClosestLineToLine` | static | 78 | closest point on line1 to segment-clamped line2 (softSurfer) | complex | many branches, float tolerance; always returns TRUE |
| `cmsGBDAlloc` | exported | 8 | zeroed alloc | simple | -> `Gbd::new()` |
| `cmsGBDFree` | exported | 5 | free | simple | -> Drop (nothing) |
| `GetPoint` | static | 30 | Lab -> sector index + spherical | simple | error paths effectively unreachable except NaN-ish; see §4 |
| `cmsGDBAddPoint` | exported | 30 | keep max-r per sector | simple | strict `>` compare |
| `cmsGDBCheckPoint` | exported | 17 | inside test: sector non-empty and r <= stored r | simple | |
| `FindNearSectors` | static | 30 | gather non-empty neighbours in spiral order (24 offsets, wrap-around) | simple | order must be preserved (affects tie-breaking in pair loop) |
| `InterpolateMissingSector` | static | 72 | model an empty sector | complex | float-compare chain, order dependent, mutates grid in place |
| `cmsGDBCompute` | exported | 32 | black row (theta 0), white row (theta 15), then theta 1..15 | simple | `dwFlags` unused; order matters since earlier modeled sectors become neighbours of later ones |
| `cmsGBDdumpVRML` | `#if 0` | 145 | debug VRML | n/a | do not port |

## 3. Data structures -> Rust
- `cmsSpherical {r, alpha, theta: f64}` -> `#[derive(Copy,Clone,Default)] struct Spherical`.
- `GDBPointType` enum {Empty, Specified, Modeled} -> Rust `enum PointType` (default Empty).
- `cmsGDBPoint {Type, p}` -> `struct GdbPoint { kind: PointType, p: Spherical }` (Default = Empty, zeros; matches calloc).
- `cmsGDB {ContextID, Gamut[16][16]}` -> `pub struct Gdb { gamut: [[GdbPoint; 16]; 16] }` (index `[theta][alpha]`). ContextID dropped. Public API: `Gdb::new()`, `add_point(&mut self,&CieLab)->Result<(),Error>` (or bool), `compute(&mut self, flags:u32)->Result<(),Error>`, `check_point(&self,&CieLab)->bool`. cmsHANDLE void* disappears.
- `cmsLine {a,u: Vec3}`; `cmsPlane` is declared but unused (skip). `cmsVEC3` -> shared `Vec3([f64;3])` from the cmsmtrx port (need init/minus/dot; dot must be `x*x'+y*y'+z*z'` left-to-right).
- `FindNearSectors` returns pointers (`cmsGDBPoint* Close[25]`); in Rust return a fixed array of `(theta,alpha)` indices (or copy `Spherical`s: the Close points are only read, and the target sector is empty so it is never in the list; copying is safe) plus a count (`[ (usize,usize); 24 ]`/ArrayVec). Spiral table is a `const [(i32,i32);24]` with (AdvX, AdvY) -> a += AdvX (alpha), t += AdvY (theta).
- `GetPoint` returns `Option<((usize theta,usize alpha), Spherical)>`; AddPoint/Check use index rather than pointer to avoid borrow issues.
- Errors: `cmsSignalError` -> `Err(GbdError::Range)`; the two checks are practically unreachable (r>=0 always from sqrt; alpha,theta >=0 from _cmsAtan2) EXCEPT for NaN: NaN comparisons are false, then `(int)floor(NaN)` is UB/INT_MIN in C. Rust `as i32` saturates NaN->0, so NaN input differs from C (UB in C; do not test).

## 4. Numeric fidelity notes (all f64; keep exact expression shapes)
No fixed-point, no f32. Only f64 with libm. Keys:
- No FMA contraction: Rust does not auto-fuse, good; but the C build must be compiled with `-ffp-contract=off` (clang on arm64 defaults to `on`, GCC to `fast`) for the reference, otherwise bit-exactness vs C can differ.
- libm: `atan2, sin, cos, sqrt, floor, fabs`. `sqrt/floor/fabs` are exact (IEEE). `atan2/sin/cos` are NOT correctly rounded; Rust `std` calls system libm (on wasm32 -> Rust's compiler-builtins/`libm` crate port of musl), core has none in no_std -> use the `libm` crate. glibc/macOS libm vs musl `libm` can differ by 1 ulp. Document that bit-exactness for those is "same libm" only; tests should compare with a small ulp tolerance (or compile the C reference with musl) and compare the discrete outputs (check_point bool, sector types) strictly.
- Atan2 wrapper:
```c
if (x == 0.0 && y == 0.0) return 0;
a = (atan2(y, x) * 180.0) / M_PI;
while (a < 0) { a += 360; }
```
  Note: multiply then divide (not `*(180/PI)`). `atan2(-0.0, -1)` = -pi -> -180 -> +360 = 180. `atan2(-0.0, +x)` = -0.0: `a<0` false, returns -0.0 (then compared as >=0, fine, but sign bit differs; r.alpha could be -0.0; keep as-is). Result may equal exactly 360.0 from tiny negatives (e.g. -1e-15+360 rounds to 360.0) -> QuantizeToSector saturates.
- ToSpherical: `sp.r = sqrt(L*L + a*a + b*b)` (left-to-right sum); `alpha=_cmsAtan2(a,b)` (note: y=a, x=b); `theta=_cmsAtan2(sqrt(a*a+b*b), L)`.
- ToCartesian: angles `(M_PI * deg) / 180.0` (different from ToSpherical's form); `a = r*sin_theta*sin_alpha; b = r*sin_theta*cos_alpha; L = r*cos_theta` evaluated left to right `(r*sin_theta)*sin_alpha`.
- Quantize: `(int)floor((alpha*16)/360.0)`, `(int)floor((theta*16)/180.0)`; then clamp to 15. Multiply first, then divide.
- GetPoint: L centered via `Lab->L - 50.0`; vector order (L, a, b) = (VX,VY,VZ).
- ClosestLineToLine: copy verbatim; `D = a*c - b*b`; parallel test `D < MATRIX_DET_TOLERANCE` (0.0001, absolute; note signed D, negative D also parallel); final `sc = (fabs(sN) < MATRIX_DET_TOLERANCE ? 0.0 : sN/sD)`. Subtle: in the t=1 edge branch `(-d + b)` is used and sN/sD reassigned; the branch structure with `else if (tN > tD)` must be preserved (tN<0 branch evaluated after the first if/else). `w0 = line1.a - line2.a`. The result only uses sc along **line1 (the ray)**; tc unused (dead code).
- GetPointOfLine: `a + t*u` per component.
- Ray construction (InterpolateMissingSector): `LineOf2Points(&ray, &Lab, &Centre)` so ray.a = sector-centre point (r=50 spherical), ray.u = Centre - Lab where Centre = (50,0,0) (NB: this is L=50 in the *centered* space, i.e. a point off-center by 50 along L axis, not the origin! Preserve exactly; do not "fix").
- Sector centre: `sp.alpha = ((alpha + 0.5) * 360.0) / 16; sp.theta = ((theta + 0.5) * 180.0) / 16; sp.r = 50.0` (cast of the int sum to double first: `(alpha + 0.5)`).
- Containment test uses doubles built from ints: `theta*180.0/SECTORS` (= (theta*180.0)/16), `(theta+1)*180.0/SECTORS`, `alpha*360.0/SECTORS`, `(alpha+1)*360.0/SECTORS`; inclusive `>=`/`<=`; plus `templ.r > closel.r` strict (closel initially zeros). Candidate replaced only if all hold; if none holds, sector gets `p = {0,0,0}` and type MODELED (r=0 -> CheckPoint then false for r>0, true only for r==0).
- Pair loop order: k outer, m=k+1.. inner over Close[] in spiral order; ties on `r` keep the first.
- AddPoint: replace only when `sp.r > ptr->p.r` strictly (stores full sp incl. alpha/theta). Note: if sector is MODELED (only after Compute) AddPoint overwrites only if larger r, and sets Specified.
- CheckPoint: `sp.r <= ptr->p.r`; EMPTY -> false; MODELED sectors count.
- FindNearSectors: wrap `a %= 16; t %= 16; if (a<0) a=16+a` -- C `%` truncates toward zero; Rust `%` on i32 has same semantics (use `%` not `rem_euclid`, though results equal here because of the follow-up fix; values only range -2..17). Theta wraps around poles (theta -1 -> 15) -- intended quirk.
- Compute order: theta=0 row (alpha 0..15), theta=15 row, then theta 1..15 x alpha 0..15 (theta 15 repeated, harmless since already non-empty). Neighbours in later passes include sectors modeled earlier (MODELED counts as non-empty in FindNearSectors).
- Always returns TRUE from compute; `dwFlags` unused.

## 5. wasm32 / no_std
- No file I/O, threads, time, SIMD, or platform ifdefs (VRML dump is disabled; skip it).
- Needs f64 transcendental functions (atan2, sin, cos): use `libm` crate in `lcms-core` (no_std) -- `sqrt`/`floor`/`fabs` are available via `libm` too (core `f64::sqrt` is std-only on stable older toolchains). Make a tiny `math` shim module shared with other units.
- Memory: `Gdb` is 16*16*(8+24 -> 32 bytes)= ~8 KB; put on heap via `Box` (or keep inline); no allocation otherwise. No `alloc` needed beyond optional Box.
- Behaviour of `libm` vs platform libm on wasm32 is deterministic (always compiler-builtins/libm), so wasm results will be self-consistent; cross-check vs C only within ulps for atan2/sin/cos.
- `M_PI` -> `core::f64::consts::PI` (same literal value as C's 3.14159265358979323846).
- `cmsSignalError` removed -> error enum; `cmsContext` parameter dropped.

## 6. Proposed port units
Single unit (small, ~330 live C lines). It is complex only because of ClosestLineToLine/InterpolateMissingSector, so rate as complex.
| unit | functions | complexity | depends on | est C LOC |
|---|---|---|---|---|
| `cmssm_gbd` (lcms_core::gamut_sm / `gbd`) | _cmsAtan2, ToSpherical, ToCartesian, QuantizeToSector, LineOf2Points, GetPointOfLine, ClosestLineToLine, GetPoint, FindNearSectors, InterpolateMissingSector, GBDAlloc/Free, GDBAddPoint, GDBCheckPoint, GDBCompute | complex | Vec3 helpers (from cmsmtrx unit: init/minus/dot), CieLab type, libm shim, error type, MATRIX_DET_TOLERANCE const | 330 |
Optionally split: (a) geometry helpers (simple except ClosestLineToLine) and (b) GBD API, but the total is small so one coder should do both.

## 7. Differential tests
Build a C harness (compile with `-ffp-contract=off`) linking liblcms2 and dumping results as hex f64 / ints; compare in Rust.
1. `atan2` wrapper: grid of (y,x) incl. (0,0), (+-0,+-0), axes, tiny negatives (-1e-17), large values; compare bits (or <=1 ulp) -- expose via test-only internal fn in both (C: copy static into harness).
2. ToSpherical/ToCartesian roundtrip across random vectors; compare bitwise (same libm) or <=2 ulp.
3. QuantizeToSector: alpha/theta at exact boundaries (0, 22.5, 360, 180, 359.9999999999999), expect saturation to 15.
4. ClosestLineToLine: random lines, parallel lines (D<1e-4), edge-clamp cases (sN<0, sN>sD, tN<0, tN>tD); compare returned point bits. (Needs test copy of the static C function, or test via Compute.)
5. AddPoint/CheckPoint: feed random Lab points (L 0..100, a,b -128..127), and sRGB/CMYK-gamut samples, then compare `check_point` booleans on a dense probe grid (strict equality), and with no Compute (EMPTY sectors -> false).
6. Compute: fill e.g. (a) full sRGB cube surface, (b) sparse points (few sectors), (c) only one point, (d) empty GBD; after Compute dump all 256 sectors (type, r, alpha, theta) -> compare types exactly and doubles bitwise/ulp; then CheckPoint on probe grid exactly.
7. Edge inputs: Lab = (50,0,0) (r==0), points on L axis (theta 0 / 180), a=b=0 with L=0/100, negative zero a/b, huge values; (avoid NaN: C UB).
8. Duplicate-radius ties (same r in same sector) and AddPoint after Compute (MODELED overwritten).
9. Spiral wrap: points only in sectors at alpha 0/15 and theta 0/15 to exercise wrap-around neighbours.
