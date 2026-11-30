# Port spec: cmsmd5-mtrx-wtpnt (src/cmsmd5.c, src/cmsmtrx.c, src/cmswtpnt.c)

## 1. Overview and role in the pipeline

Three small, mostly self-contained leaf modules (~840 C lines total):

- **cmsmd5.c** - RFC 1321 MD5 (Colin Plumb public-domain derivative) used only to compute the ICC v4 Profile ID (header bytes 84..99). `cmsMD5computeID` serializes the whole profile to memory with flags/intent/ID zeroed, hashes it, restores the header and stores the 16-byte digest in `Icc->ProfileID`. Called from `cmsMD5computeID` public API (e.g. after profile creation in cmsvirt.c, and by user code). Pipeline position: profile-save side only, never in the transform hot path.
- **cmsmtrx.c** - `cmsVEC3` / `cmsMAT3` double-precision 3-vector / 3x3 matrix helpers (init, minus, cross, dot, length, distance, identity, isIdentity, per (multiply), inverse (cofactor), solve, eval). Used by: chromatic adaptation (cmswtpnt.c), RGB matrix-shaper profile building (cmsvirt.c, cmsio1.c), optimization of matrix-shaper pipelines (cmsopt.c, converts to 1.15 fixed point there), cmsgmt/cmscnvrt (intent/ BPC `ComputeConversion`), cmsstage matrix stages and cmsxform adaptation of absolute colorimetric. Hot-ish: used at pipeline build time, not per pixel.
- **cmswtpnt.c** - White point utilities: D50 constants, `cmsWhitePointFromTemp` (CIE daylight locus polynomial), `cmsTempFromWhitePoint` (Robertson's isotemperature method, 31-row table), Bradford chromatic adaptation matrix (`_cmsAdaptationMatrix`), `_cmsBuildRGB2XYZtransferMatrix` (primaries + white -> D50-adapted RGB->XYZ), `cmsAdaptToIlluminant`.

Dependencies outside the unit: `cmsXYZ2xyY`, `cmsxyY2XYZ` (cmspcs.c), `cmsSignalError` (cmserr.c), `cmsSaveProfileToMem`, `_cmsICCPROFILE` struct (cmsio0.c / lcms2_internal.h), `_cmsMalloc/_cmsFree` (to be removed), `cmsGetProfileContextID`, constants `cmsD50X/Y/Z` (0.9642, 1.0, 0.8249), `MATRIX_DET_TOLERANCE` (0.0001), `VX/VY/VZ`.

Note: AGENTS.md does not exist in this repo (nothing to read).

## 2. Function inventory

### cmsmd5.c
| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `byteReverse` (only under `CMS_USE_BIG_ENDIAN`; else empty macro) | static/macro | 12 | Convert 32-bit words to LE on big-endian hosts | simple | Drop; use `u32::from_le_bytes` / `to_le_bytes` explicitly (endian-independent). |
| `F1..F4`, `STEP` macros | macros | 8 | MD5 round functions / step | simple | Rust `#[inline(always)]` fns; `rotate_left`. |
| `cmsMD5_Transform` | static | 90 | 64-step MD5 compression on 16 LE words | simple (mechanical, but constant-table-sensitive) | Straight transcription; all adds `wrapping_add`. Prefer table-driven loop with K[64], S[64], idx schedule, or keep unrolled; verify against std test vectors AND C. |
| `cmsMD5alloc` | exported | 14 | alloc + init state (A..D magic, bits=0) | simple | `Md5::new()`; no allocator/context. |
| `cmsMD5add` | exported | 40 | incremental update, 64-byte buffering | simple | `Md5::update(&mut self, &[u8])`. Uses `memmove` on in-place buffers; Rust uses `copy_from_slice`. |
| `cmsMD5finish` | exported | 30 | pad, length, final transform, write 16 bytes, free ctx | simple | `Md5::finalize(self) -> [u8;16]`; consuming self replaces `_cmsFree`. |
| `cmsMD5computeID` | exported | 55 | zero hdr fields, save profile to mem, MD5, restore, store ID | simple (glue) but touches profile struct | See section 3. Depends on profile serializer (`cmsSaveProfileToMem` equivalent) from another unit. |

### cmsmtrx.c
| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsVEC3init` | exported | 5 | set vec | simple | `Vec3::new` |
| `_cmsVEC3minus` | exported | 5 | r=a-b | simple | `Sub` impl / method |
| `_cmsVEC3cross` | exported | 5 | cross product | simple | Keep exact expression order (see sec. 4) |
| `_cmsVEC3dot` | exported | 4 | dot | simple | Left-to-right sum order |
| `_cmsVEC3length` | exported | 6 | sqrt(dot self) | simple | `libm`/`f64::sqrt` (sqrt is correctly rounded; core has `f64::sqrt` only with std - in no_std use `libm::sqrt` or `core::intrinsics`; on wasm32 it lowers to `f64.sqrt`) |
| `_cmsVEC3distance` | exported | 8 | euclidean distance | simple | same |
| `_cmsMAT3identity` | exported | 5 | identity | simple | `Mat3::IDENTITY` const |
| `CloseEnough` | static | 4 | `fabs(b-a) < 1/65535` | simple | Note strict `<`, constant computed as `1.0/65535.0` |
| `_cmsMAT3isIdentity` | exported | 12 | all 9 elems close to identity | simple | |
| `_cmsMAT3per` | exported | 12 | r = a*b via ROWCOL macro | complex (numeric-order sensitive) | **Aliasing**: C callers pass r aliasing a or b? See sec. 3; macro evaluates all 3 init args before any writes only per-row - row-wise aliasing hazard. |
| `_cmsMAT3inverse` | exported | 25 | cofactor inverse with det tolerance | complex | Exact formula order, `fabs(det) < 0.0001` -> fail; divisions by det (not multiply by 1/det). |
| `_cmsMAT3solve` | exported | 10 | x = A^-1 b | simple | copies a, inverts, evals |
| `_cmsMAT3eval` | exported | 6 | r = M*v | simple | left-to-right sum order |

### cmswtpnt.c
| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `cmsD50_XYZ` | exported | 5 | static D50 XYZ | simple | `const D50_XYZ: CIEXYZ` |
| `cmsD50_xyY` | exported | 6 | D50 as xyY (computed via `cmsXYZ2xyY` on each call, writes static) | simple | Compute once (const fn or lazy); result must equal `cmsXYZ2xyY(D50_XYZ)` bit-exact (1.0/(X+Y+Z) then multiply). Drop the non-thread-safe static write. |
| `cmsWhitePointFromTemp` | exported | 45 | CIE daylight locus x(T), y(x) | complex (float poly, exact op order) | Returns `Result<CIExyY, Error>`; invalid temp -> `cmsSignalError(0, cmsERROR_RANGE,...)` becomes `Err(Range)`. |
| `isotempdata[]`, `NISO` | static const | 40 | 31-row Robertson table (mirek, ut, vt, tt) | simple | Copy numerics literally as f64. Note `NISO` is `sizeof(..)/sizeof(..)` => size_t (unsigned) compared to `cmsUInt32Number j`; = 31. |
| `cmsTempFromWhitePoint` | exported | 40 | Robertson CCT | complex (float, sign test on ratio) | `di/dj < 0.0` evaluated with division (can be +/-inf/NaN when dj==0); preserve. |
| `ComputeChromaticAdaptation` | static | 40 | Von Kries scaling in cone space, M^-1 * diag * M | complex | Failure conditions order; see sec. 4. |
| `_cmsAdaptationMatrix` | exported (internal, non-CMSEXPORT) | 14 | Bradford default or given cone matrix | simple | `Option<&Mat3>` cone arg; Bradford const. |
| `_cmsAdaptMatrixToD50` | static | 15 | r = Bradford(src white->D50) * r | complex (in-place `Tmp=*r`) | Takes xyY white; r is in/out. |
| `_cmsBuildRGB2XYZtransferMatrix` | exported (internal) | 45 | Primaries+white -> RGB->XYZ D50 matrix | complex | Exact formula order; `(1-xr-yr)` evaluated left to right; writes r before adapting. |
| `cmsAdaptToIlluminant` | exported | 25 | adapt single XYZ with Bradford | simple | `Result<CIEXYZ,_>`/`Option`. |

## 3. Data structures and Rust mapping

- `cmsVEC3 { cmsFloat64Number n[3]; }` -> `#[derive(Copy, Clone, PartialEq, Debug)] #[repr(transparent)?] struct Vec3(pub [f64;3])`. Use `VX/VY/VZ` as consts 0/1/2 (or named accessors).
- `cmsMAT3 { cmsVEC3 v[3]; }` -> `struct Mat3(pub [Vec3;3])` (row-major, `m.0[i].0[j]` == C `a->v[i].n[j]`). Must stay row-major; consumers (cmsstage matrix stage flattening, cmsvirt `Mat3` -> `cmsStage` doubles, ICC `rXYZ/gXYZ/bXYZ` columns) index it as `v[row].n[col]`.
- Out-params (`cmsMAT3* r`, `cmsVEC3* r`) -> return by value (`fn per(a:&Mat3,b:&Mat3)->Mat3`), plus bool-returning ones become `Option<Mat3>` / `Result<Mat3, ColorError>`. This also eliminates aliasing hazards (the C `_cmsMAT3per(r,a,b)` with `r==a` would be wrong because the macro writes row0 before reading a's row0 for row1; callers in C avoid it by using a `Tmp` copy, e.g. `Tmp=*r; per(r,&Bradford,&Tmp)`). Rust by-value return is always the "no aliasing" semantic; do NOT try to reproduce aliasing quirks. Verify no C caller elsewhere relies on `r` aliasing an input (grep `_cmsMAT3per(` in cmsopt.c/cmsvirt.c/cmscnvrt.c during later stage; the call sites seen in this unit are alias-free).
- `cmsCIEXYZ`, `cmsCIExyY`, `cmsCIExyYTRIPLE`: defined elsewhere (cmspcs / types); these files only read/write fields. Rust: `struct CieXyz{x,y,z}`-style with f64; `CieXyyTriple{red,green,blue}: CieXyY`.
- `_cmsMD5 { u32 buf[4]; u32 bits[2]; u8 in[64]; cmsContext }` -> `pub struct Md5 { state:[u32;4], bits:[u32;2], buf:[u8;64] }` (ContextID dropped). Note the 64-bit bit count is kept as two u32 words (lo, hi); Rust can use a single u64 `len_bits` **but** must emulate the C behaviors in sec. 4 (the C count wraps mod 2^64 of bits; len is u32 so single-call lengths < 2^32 bytes anyway). `cmsHANDLE` opaque handle -> owned struct, no void*.
- `cmsProfileID` (union of ID8[16]/ID16[8]/ID32[4]) -> `[u8;16]` newtype `ProfileId`; MD5 writes 16 raw bytes via `memmove(ProfileID->ID8, ctx->buf, 16)` after (on BE hosts) byte-reversing; on LE the bytes are `state[i].to_le_bytes()` concatenated. Always emit LE bytes regardless of host (this is the MD5 standard digest byte order, so output equals RFC 1321 digest).
- `cmsMD5computeID(cmsHPROFILE)`: `_cmsICCPROFILE` is shallow-copied (`Keep`) and fields `flags`, `RenderingIntent`, `ProfileID` are zeroed, then the profile is saved, then the header is restored. In Rust: `fn compute_id(profile:&mut Profile)->Result<(),Error>`: store `(flags, intent, id)` in locals, zero them, call `profile.save_to_vec()` (which returns `Vec<u8>`; replaces the two-pass NULL-size query + alloc pattern), **restore the three fields on every path (including error; use a guard or explicit restore)**, then `profile.id = Md5::digest(&bytes)`. Only those 3 fields are visible to the saver for the header; but the C `Keep` restore also rolls back ANY other header-field change the saving did (e.g. `cmsSaveProfileToMem` -> `_cmsWriteHeader`/`SaveTags` may set `Icc->Version`? and updates tag directory offsets/`TagSizes`/`TagOffsets` which are NOT restored by the C code since they're in the same struct: `memmove(Icc,&Keep,sizeof)` **does** roll those back too, because the whole struct is restored). Port decision needed: either snapshot the complete mutable header state of the profile struct (clone) or ensure the Rust save routine is `&self` (non-mutating); the latter is preferred. Flag to the profile-io unit owner. (Note: dangling-pointer risk in C - Keep contains pointers to tag data that may be reallocated during save - is N/A in Rust.)
- Plugin/function pointers: none in these files. Context (`cmsContext`) is only used for alloc and error signaling -> removed.
- Global state: function-local `static cmsCIEXYZ D50XYZ` (const) and `static cmsCIExyY D50xyY` (mutable write-on-call; benign race in C). `static const ISOTEMPERATURE isotempdata[31]` -> `const ISOTEMP: [IsoTemp;31]`. No context-chunk plugin state.
- Errors: `cmsSignalError(0, cmsERROR_RANGE, "cmsWhitePointFromTemp: invalid temp")` uses ContextID 0 (the global); in Rust return `Err(Error::Range("cmsWhitePointFromTemp: invalid temp"))`; no handler callback. All other FALSE returns -> `None`/`Err(Singular)`.

## 4. Numeric fidelity notes (must match C bit-for-bit)

General: all arithmetic is IEEE-754 binary64 with plain `+ - * /` and `sqrt`/`fabs`. Rust does not contract to FMA and wasm32 has no fused ops in baseline, so scalar Rust == C **provided the reference C build is compiled with `-ffp-contract=off`** (Apple clang/arm64 and GCC default may fuse `a*b+c*d` into FMA, which changes low bits; x86-64 baseline GCC without `-mfma` does not). **Differential harness must build the C library with `-ffp-contract=off -O2` (and no `-ffast-math`)**. Keep all expressions in the exact association order as C (C evaluates `a+b+c` left-to-right; Rust same). Do not "simplify", reorder, use `mul_add`, or replace `x/det` by `x*inv_det`. Also on x87 (32-bit x86 C) extended precision would differ; reference is x86-64/arm64 SSE.

### 4.1 MD5 (integer; exact by construction)
```c
#define STEP(f, w, x, y, z, data, s) \
    ( w += f(x, y, z) + data,  w = w<<s | w>>(32-s),  w += x )
...
STEP(F1, a, b, c, d, in[0] + 0xd76aa478, 7);
```
- All ops are u32 modular. Rust: `w = w.wrapping_add(f(x,y,z)).wrapping_add(data); w = w.rotate_left(s); w = w.wrapping_add(x)`. `in[k] + constant` also wraps. F-functions: `F1 = z ^ (x & (y ^ z))`, `F2(x,y,z)=F1(z,x,y)`, `F3 = x^y^z`, `F4 = y ^ (x | !z)`.
- Words are read as native-endian `u32` from the 64-byte buffer after (BE only) byteReverse => equals little-endian load; in Rust always `u32::from_le_bytes`.
- Length counter:
```c
t = ctx->bits[0];
if ((ctx->bits[0] = t + (len << 3)) < t)
    ctx->bits[1]++;
ctx->bits[1] += len >> 29;
t = (t >> 3) & 0x3f;     /* bytes already buffered, from OLD bits[0] */
```
  `len` is `cmsUInt32Number`, so `len << 3` is mod 2^32 and `len>>29` supplies the high bits; net effect equals a u64 bit counter `+= (len as u64)*8` (mod 2^64). A single u64 is equivalent; buffered-bytes index = `(bits_lo >> 3) & 0x3f` computed from the value BEFORE the add. Final padding uses `bits[0]`, `bits[1]` as little-endian words 14 and 15 (low first).
- Finish padding:
```c
count = (ctx->bits[0] >> 3) & 0x3F;
p = ctx->in + count;  *p++ = 0x80;
count = 64 - 1 - count;
if (count < 8) { memset(p, 0, count); transform; memset(ctx->in, 0, 56); }
else            { memset(p, 0, count - 8); }
... in[14]=bits[0]; in[15]=bits[1]; transform;
```
  Standard MD5 padding; the result digest = A,B,C,D each as LE u32. `cmsMD5add` with `len==0`, and exactly-64 multiples, must work (the `if (t)` partial-buffer branch uses `len < t` check to return early).
- Digest must equal RFC 1321 / any standard MD5 (test vs `md5` crate or known vectors, and vs C build).
- Streaming: result must be independent of chunking.

### 4.2 `cmsMD5computeID`
Hashes the serialized profile **with** header flags (offset 44), rendering intent (offset 64) and Profile ID (84..99) zeroed. The serialized bytes must equal C's byte-for-byte, so ID parity depends on the profile writer's parity (date fields from `Icc->Created`, tag order, padding to 4 bytes, header `size` field, etc.). Restoring header afterwards, then `ProfileID` set to digest (profile object keeps original flags/intent).

### 4.3 Vec/Mat ops (double; order-sensitive)
```c
// cross
r->n[VX] = u->n[VY] * v->n[VZ] - v->n[VY] * u->n[VZ];
r->n[VY] = u->n[VZ] * v->n[VX] - v->n[VZ] * u->n[VX];
r->n[VZ] = u->n[VX] * v->n[VY] - v->n[VX] * u->n[VY];
// dot, eval:  ((a0*b0 + a1*b1) + a2*b2)
// length: sqrt(x*x + y*y + z*z);  distance: d1=a-b ...; sqrt(d1*d1 + d2*d2 + d3*d3)
// per: ROWCOL(i,j) = a[i][0]*b[0][j] + a[i][1]*b[1][j] + a[i][2]*b[2][j]
```
- Note `cross` writes into `r` after reading u,v; C result is wrong if `r` aliases an input, Rust by-value is fine (no C caller aliases - verify).
- `CloseEnough`: `fabs(b - a) < (1.0 / 65535.0)` strict less-than. NaN -> false (so `isIdentity` false for NaN).
- `_cmsMAT3inverse`:
```c
c0 =  a->v[1].n[1]*a->v[2].n[2] - a->v[1].n[2]*a->v[2].n[1];
c1 = -a->v[1].n[0]*a->v[2].n[2] + a->v[1].n[2]*a->v[2].n[0];
c2 =  a->v[1].n[0]*a->v[2].n[1] - a->v[1].n[1]*a->v[2].n[0];
det = a->v[0].n[0]*c0 + a->v[0].n[1]*c1 + a->v[0].n[2]*c2;
if (fabs(det) < MATRIX_DET_TOLERANCE) return FALSE;   // 0.0001
b->v[0].n[0] = c0/det;
b->v[0].n[1] = (a->v[0].n[2]*a->v[2].n[1] - a->v[0].n[1]*a->v[2].n[2])/det;
... (each element: cofactor expression / det)
```
  Notes: `c1` is `(-x)*y + z*w` (unary minus applied to the first factor before multiply - bit-identical to `-(x*y)` since negation is exact, but keep it). NaN det: `fabs(NaN) < tol` is false => C proceeds and returns TRUE with NaN output; Rust must not use `!(det.abs() >= tol)`; use `det.abs() < TOL` to preserve this. The tolerance is an absolute 1e-4 on det (so tiny but valid matrices are "singular").
  The output `b` is only fully written on success; on failure C leaves b untouched (Rust: return None).
- `_cmsMAT3solve`: copies `a`, inverts, `eval(x, a_1, b)`; returns FALSE if singular. (`a` param is non-const but not modified.)

### 4.4 White point
```c
T2 = T*T;  T3 = T2*T;
if (T >= 4000. && T <= 7000.)
    x = -4.6070*(1E9/T3) + 2.9678*(1E6/T2) + 0.09911*(1E3/T) + 0.244063;
else if (T > 7000.0 && T <= 25000.0)
    x = -2.0064*(1E9/T3) + 1.9018*(1E6/T2) + 0.24748*(1E3/T) + 0.237040;
else { cmsSignalError(...); return FALSE; }
y = -3.000*(x*x) + 2.870*x - 0.275;
WhitePoint->x = x; ->y = y; ->Y = 1.0;
```
- Division happens first (`1E9/T3`), then multiply by negative constant; sum is left-assoc (`((a+b)+c)+d`); `-4.6070*(...)` is `(-4.6070)*(..)`. NaN input -> both range checks false -> error. Boundary: 4000 and 7000 belong to the first branch; 25000 to second.
- `cmsTempFromWhitePoint`:
```c
us = (2*xs) / (-xs + 6*ys + 1.5);
vs = (3*ys) / (-xs + 6*ys + 1.5);
for (j=0; j < NISO; j++) {
    ...
    dj = ((vs - vj) - tj * (us - uj)) / sqrt(1.0 + tj * tj);
    if ((j != 0) && (di/dj < 0.0)) {
        *TempK = 1000000.0 / (mi + (di / (di - dj)) * (mj - mi));
        return TRUE;
    }
    di = dj; mi = mj;
}
return FALSE;
```
  `-xs + 6*ys + 1.5` = `((-xs) + (6*ys)) + 1.5` (integer literals promoted to double). `di/dj < 0.0` with dj==0 gives +-inf or NaN (0/0, false); do not rewrite as `di*dj<0`. `*TempK` is untouched when not found (Rust: `Option<f64>`). Table values must be exact decimal literals (Rust parses them identically to C strtod; both correctly rounded).
- `cmsD50_xyY`: `ISum = 1./(X+Y+Z); x = X*ISum; y = Y*ISum; Y = Y` (cmspcs.c) with `X+Y+Z = (0.9642+1.0)+0.8249`.
- `ComputeChromaticAdaptation`:
  1. invert Chad (det tolerance as above) -> fail returns FALSE before anything else.
  2. `ConeSourceRGB = eval(Chad, SourceXYZ)`, `ConeDestRGB = eval(Chad, DestXYZ)`.
  3. If any `fabs(ConeSourceRGB[i]) < MATRIX_DET_TOLERANCE` -> FALSE.
  4. `Cone = diag(Dest[i]/Source[i])` with explicit 0.0 off-diagonals (zeros participate in products: `0.0*x` keeps `-0`/NaN/inf semantics - keep full 3x3 multiplies; do not specialize to diagonal scaling, since `0.0*inf` etc. and signed zeros could differ in the sums; and the generic ROWCOL sums add `+0.0` terms which could alter -0.0 results).
  5. `Tmp = Cone * Chad`; `Conversion = Chad_Inv * Tmp` (order: Chad_Inv first operand).
- Bradford constants: `{0.8951,0.2664,-0.1614},{-0.7502,1.7135,0.0367},{0.0389,-0.0685,1.0296}`.
- `_cmsBuildRGB2XYZtransferMatrix`: primaries matrix rows `[xr,xg,xb]`, `[yr,yg,yb]`, `[(1-xr-yr),(1-xg-yg),(1-xb-yb)]` (`(1-xr)-yr` left assoc); `Result = inverse` (FALSE if singular); `WhitePoint = (xn/yn, 1.0, (1.0-xn-yn)/yn)`; `Coef = eval(Result, WhitePoint)`; `r.v[0]=(Coef0*xr, Coef1*xg, Coef2*xb)` etc; third row uses `Coef.n[k]*(1.0-xk-yk)`; then `_cmsAdaptMatrixToD50(r, WhitePt)` which does `cmsxyY2XYZ(&Dn,W)` (`X=(x/y)*Y`, `Z=((1-x-y)/y)*Y`), `Bradford = adaptation(Dn -> D50)`, `Tmp=*r; *r = Bradford * Tmp`. Note: on FALSE from the adaptation, `r` has already been overwritten with the unadapted matrix in C (partial output). Result<> in Rust: callers treat FALSE as failure and discard, but differential tests should only compare on success.
- `cmsAdaptToIlluminant`: `Out = Bradford(src->ill) * (X,Y,Z)`; Result untouched on failure.

No fixed-point conversions in these three files (those are in the callers, e.g. `_cmsDoubleTo15Fixed16`, cmsopt.c).

## 5. wasm32 / no_std concerns

- No file I/O, threads, SIMD, time, or platform ifdefs. Only `CMS_USE_BIG_ENDIAN` (drop; use explicit LE).
- `cmsMD5computeID` allocates a `Vec<u8>` of the full profile size (profiles can be MBs; fine under `alloc`). Streaming alternative: serialize in chunks - not needed.
- Math functions: `sqrt` and `fabs` only (`fabs` = `f64::abs`, available in core since 1.85 for no_std? `f64::abs` was `std`-only historically; stabilized in `core` recently - to be safe use `libm::fabs`/`libm::sqrt` or a bit-mask abs; `f64::sqrt` in no_std needs `libm` crate). `sqrt` is correctly rounded everywhere (wasm `f64.sqrt`, libm), so bit-exact. No `pow`/`exp`/`log` here (unlike cmsgamma.c).
- No `static mut`: `cmsD50_xyY` should become a `const`/`lazy` value (computed with const-fn arithmetic: f64 arithmetic in const fn is stable in recent Rust; else compute at call time).
- `NISO` uses `sizeof` arithmetic -> `ISOTEMP.len()`.
- Error signalling with context 0 and a message string: use an `Error` enum in lcms-core with static str payload (no allocation).
- wasm32 f64 is strict IEEE; no x87 pitfalls. Make sure `cargo` profile does not enable `-C target-feature=+relaxed-simd` fma contraction (Rust never auto-fuses anyway).

## 6. Proposed port units

1. **`mtrx_vec_mat`** (`lcms_core::mtrx`) - SIMPLE-leaning but numeric; complexity rating: **complex** because inverse/per must be bit-exact with careful expression ordering (the coder must not reorder). Functions: Vec3 init/minus/cross/dot/length/distance, Mat3 identity/isIdentity/CloseEnough/per/inverse/solve/eval. ~176 C lines. Deps: none (needs `libm` sqrt/abs).
2. **`md5`** (`lcms_core::md5`) - **simple**. `Md5::{new, update, finalize}` + transform. ~250 C lines of which 90 are mechanical step lines. Deps: none. Test vs RFC 1321 vectors.
3. **`md5_profile_id`** (`lcms_core::md5::compute_profile_id`) - **simple** glue (but cross-unit dependency on profile struct + serializer; coordinate with cmsio0 unit). ~55 C lines. Deps: unit 2, profile-io (`_cmsICCPROFILE`, save-to-mem).
4. **`wtpnt`** (`lcms_core::wtpnt`) - **complex** (float formulae must be reproduced in exact order; Robertson iteration w/ division sign test; Bradford / primaries matrices; partial-output-on-failure semantic). Functions: D50 consts, WhitePointFromTemp, isotempdata, TempFromWhitePoint, ComputeChromaticAdaptation, AdaptationMatrix, AdaptMatrixToD50, BuildRGB2XYZtransferMatrix, AdaptToIlluminant. ~353 C lines. Deps: unit 1, `cmsXYZ2xyY`/`cmsxyY2XYZ` (cmspcs), error type.

Dependency order: 1 -> 4; 2 -> 3; (3 and 4 also depend on external units: profile-io, cmspcs).
Alternatively merge 1 and 4 into one coder task if a single "complex" assignment is preferable (~530 C lines total).

## 7. Suggested differential tests

(C reference built with `-ffp-contract=off`; compare f64 results via `to_bits()` equality; NaN compare by "both NaN".)

MD5:
- RFC 1321 vectors ("", "a", "abc", "message digest", a-z, A-Za-z0-9, 80 digits) vs C `cmsMD5alloc/add/finish` and a reference md5 crate.
- Random buffers of every length 0..=300 plus sizes around 55,56,57,63,64,65,119,120,128 (padding branch `count < 8`), and 1 MiB.
- Chunking: random split into 1..64 byte writes vs single write must match C and itself (exercises the `t` partial-buffer path incl. exactly-fills-block and `len < t`).
- Bit-length counter carry: can't feed 512 MiB cheaply; unit-test the counter logic with synthetic state near `bits[0] = 0xFFFFFFF8` by adding small chunk (compare C struct internals if exposed, or hash a 512 MiB zero stream once in CI-nightly).
- `compute_id`: for a corpus of ICC profiles (testbed/*.icc, built-in virtual profiles sRGB/Lab/XYZ/Gray/Lab4, v2 and v4) load in both implementations, call `cmsMD5computeID`, compare ProfileID bytes and verify flags/intent/ID restored and re-saved bytes unchanged; also error path (profile with failing tag write) restores header.

Matrix/vector:
- Random fuzz (e.g. 1e6 cases) of all VEC3/MAT3 ops with doubles from several distributions: uniform [-1,1], large magnitudes 1e+-150, denormals, +-0.0, inf, NaN; compare bit patterns. Include `cross` sign-of-zero cases.
- Inverse: near-singular determinants straddling 1e-4 (det = 9.99999e-5, 1.0e-4, 1.00001e-4), exactly singular, NaN det (C returns TRUE with NaN; Rust must too), identity, sRGB primaries matrices, Bradford matrix, random.
- `isIdentity`: perturbations at 1/65535 boundary (just below/above/equal), NaN entries.
- `solve` with random A,b; singular A.
- Property checks (secondary): `A*A^-1 ~= I` within 1e-12 for well-conditioned matrices.

White point:
- `WhitePointFromTemp`: sweep T = 3999.999..25000.001 densely (1 K steps plus the boundaries 4000, 7000, 7000.0000001, 25000, 25000.0000001), NaN, +-inf, negative, 0; compare success flag and bit-exact x,y,Y.
- `TempFromWhitePoint`: round-trip over T in 4000..25000, plus xyY samples across the full table range, points outside (return FALSE), points exactly on isotemperature lines (dj==0 -> division by zero/NaN path), NaN inputs; compare flag and bits of TempK.
- `cmsD50_xyY`, `cmsD50_XYZ` bit-exact vs C.
- `_cmsAdaptationMatrix`/`cmsAdaptToIlluminant`: pairs of illuminants (D50, D65 (0.9505,1,1.089), A, C, E, F11, zeros, tiny cone responses < 1e-4 to trigger FALSE), with Bradford and custom cone matrices (Von Kries, CAT02, singular Chad); compare flag + 9/3 doubles bitwise.
- `_cmsBuildRGB2XYZtransferMatrix`: standard primaries (sRGB, AdobeRGB, ProPhoto, Rec2020, DCI-P3), degenerate (collinear primaries -> singular), random valid triangles, white points xn/yn with yn=0; compare success and matrix bits. Since `_cmsAdaptationMatrix`/`_cmsBuildRGB2XYZtransferMatrix` are not CMSEXPORT/`lcms2_internal`-only, the C harness must link the static lib (or use `-DCMS_INTERNAL_ACCESS` style access / call via a tiny C shim in the test crate).
- End-to-end: create sRGB/Gray/RGB-from-primaries profiles via cmsvirt in both implementations and compare `rXYZ/gXYZ/bXYZ`, `chad` tag s15Fixed16 bytes, and white-point tag bytes (these consume this unit's output).

## Open questions
- Whether `cmsMD5computeID` Rust port can make profile save `&self` (non-mutating) to avoid full-header snapshot/restore (see sec. 3).
- Confirm no C caller of `_cmsMAT3per`/`_cmsVEC3cross` passes an output aliasing an input (grep other units).
- Reference-C build FP flags (`-ffp-contract=off`) must be fixed for the differential harness, especially on arm64.
- `cmsD50_xyY` currently thread-unsafe static in C; Rust yields a const - identical values.
