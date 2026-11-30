# cmsintrp — porting spec (src/cmsintrp.c, 1330 lines)

Proposed Rust module: `lcms_core::intrp` (no_std + alloc).

## 1. Overview and role in the pipeline

`cmsintrp.c` holds every interpolator used by LittleCMS:

* 16-bit fixed-point and f32 variants for 1 to 15 input channels and up to 65535 outputs
  (4 or more inputs require `nOutputs < MAX_STAGE_CHANNELS`, i.e. < 128).
* The `cmsInterpParams` precompute (`Domain`, `opta` strides), the plug-in hook that can replace the factory, and the default factory.

Consumers (grep outside this file):

* `cmslut.c`: CLUT stages (16-bit and float). `_cmsComputeInterpParamsEx` is called on creation and on stage dup, `_cmsFreeInterpParams` on free, and `Params->Interpolation.Lerp16/LerpFloat` at eval time.
* `cmsgamma.c`: tone curves. A 1-in/1-out 16-bit table (`Table16`) is used for the whole curve.
  Each sampled segment gets a float 1->1 interpolator created with `Table = NULL`.
  The table is patched in at eval time with `g->SegInterp[i]->Table = Segments[i].SampledPoints`.
* `cmsopt.c`: grabs the `Lerp16` pointer directly, for the 16-bit pre-linearization and CLUT fast paths, and calls `Interpolation.Lerp16(In, Out, p)`.
* `cmsio1.c`: `_cmsSetInterpolationRoutine` is re-run after OR-ing `CMS_LERP_FLAGS_TRILINEAR` into `dwFlags` (`_cmsChangeInterpolationToTrilinear`).
* `cmsplugin.c`: `_cmsRegisterInterpPlugin` (NULL to reset).

Interpolation is the numeric hot loop of the whole library. Its output feeds everything, so bit-exactness here is the foundation of all differential testing.

## 2. Function inventory

| name | linkage | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| `_cmsInterpPluginChunk` (global) | exported data | 1 | default chunk `{NULL}` | simple | drop, replaced by an `Option<Arc<dyn InterpFactory>>` field in the Context |
| `_cmsAllocInterpPluginChunk` | exported | 18 | alloc/dup the per-context chunk | simple | drop. `Context::clone` copies the `Option<Arc<..>>` |
| `_cmsRegisterInterpPlugin` | exported | 15 | set or clear the user factory (NULL clears) | simple | `ctx.set_interp_factory(Option<Arc<dyn InterpFactory>>)` |
| `_cmsSetInterpolationRoutine` | exported | 22 | select an interpolator: user factory first, then default, fail if none | simple | returns `Result<Interpolator, Error>`. Runs again from `cmsio1.c` when the trilinear flag is OR-ed in |
| `_cmsComputeInterpParamsEx` | exported | 48 | validate `InputChan <= 15`, fill `nSamples`, `Domain`, `opta`, pick routine | simple (but see `opta`) | arrays become `[u32; 15]`. Errors: range (>15 inputs), unsupported extension |
| `_cmsComputeInterpParams` | CMSEXPORT | 13 | same, uniform node count | simple | `compute_interp_params_uniform` calls `_ex` with a splat array |
| `_cmsFreeInterpParams` | CMSEXPORT | 4 | free | simple | `Drop`, no function |
| `LinearInterp` | static inline | 6 | `u16` lerp with 16.16 fraction | complex | the core rounding primitive, see section 4 |
| `LinLerp1D` | static | 28 | 1 in, 1 out, 16-bit | complex | |
| `fclamp` | static inline | 4 | clamp to [0,1], NaN and `<1e-9` to 0 | simple, numeric | exact semantics matter |
| `LinLerp1Dfloat` | static | 32 | 1->1 float | complex | |
| `Eval1Input` | static | 40 | 1 in, N out, 16-bit | complex | |
| `Eval1InputFloat` | static | 43 | 1 in, N out, float | complex | |
| `BilinearInterpFloat` | static | 50 | 2 in, float | complex | |
| `BilinearInterp16` | static | 57 | 2 in, 16-bit | complex | |
| `TrilinearInterpFloat` | static | 70 | 3 in, float | complex | |
| `TrilinearInterp16` | static | 75 | 3 in, 16-bit | complex | |
| `TetrahedralInterpFloat` | static | 95 | 3 in, float, 6-way tetrahedron | complex | |
| `TetrahedralInterp16` | static | 130 | 3 in, 16-bit, pointer-walking, different tie order from `Eval4Inputs` | complex | |
| `Eval4Inputs` | static | 180 | 4 in, 16-bit: 2 inline tetrahedral passes plus a `LinearInterp` on K | complex | the tetrahedron code is duplicated twice and differs from `TetrahedralInterp16` |
| `Eval4InputsFloat` | static | 40 | 4 in, float, calls `TetrahedralInterpFloat` on a patched params copy | complex | |
| `Eval5..15Inputs` / `...Float` (macro `EVAL_FNS`) | static x22 | ~40 per macro expansion | recursive: pick K0/K1 on dim 0, evaluate the (N-1)-D interpolator twice, then lerp | complex | in Rust use generics or runtime recursion, see section 3 |
| `DefaultInterpolatorsFactory` | static | 150 | the dispatch `switch`, nIn 1..15 x {16, float} x {trilinear for nIn=3} | simple | `match`. Safety check `nIn >= 4 && nOut >= 128` returns "none" |

Total: about 22 distinct functions, 22 further macro instantiations, 1 global.

## 3. Data structures and Rust mapping

### `cmsInterpParams`
```
ContextID; dwFlags; nInputs; nOutputs;
nSamples[15]; Domain[15] (=nSamples-1); opta[15];
const void* Table; cmsInterpFunction Interpolation;   // union { Lerp16, LerpFloat }
```

Proposed Rust:
```rust
pub struct InterpParams {
    pub flags: u32,               // CMS_LERP_FLAGS_*; FLOAT=0x1, TRILINEAR=0x100
    pub n_inputs: u32,
    pub n_outputs: u32,
    pub n_samples: [u32; 15],
    pub domain: [u32; 15],
    pub opta: [u32; 15],
    pub interp: Interpolator,     // enum below
}
pub enum Interpolator {           // replaces the union of fn pointers
    L16(fn(&InterpParams, &[u16], &[u16], &mut [u16])),   // (params, table, in, out)
    F32(fn(&InterpParams, &[f32], &[f32], &mut [f32])),
}
```

* **Table ownership.** C stores a `const void* Table` that does not belong to the params. The table is owned by the stage or curve, and the params may be created with `NULL` and patched later (`cmsgamma.c`, sampled segments).
  In Rust do not store the table in `InterpParams`.
  Pass it to the eval function (`table: &[u16]` or `&[f32]`), so there is no self-referential struct and no raw pointer.
  Alternatively `InterpParams` holds `Arc<[T]>`, but that breaks the "patch later" pattern and the sub-slice trick below.
* **The recursive N-D functions (5..15).** In C they build a copy of `*p` and shift `Domain` and `Table`.
  Rust: pass `(table_slice, domain: &[u32], opta: &[u32], n_outputs)` to inner kernels instead of the full params, e.g.
  `fn eval_nd_16(n: usize, table: &[u16], domain: &[u32], opta: &[u32], nout: usize, input: &[u16], out: &mut [u16])`.
  The sub-call uses `domain[1..]`, the same `opta` (indices 0..n-2 are reused), `table[K0..]` and `input[1..]`.
  Float is the same with `f32`.
  A const generic `<const N: usize>` or runtime recursion are both fine. Runtime recursion is simplest and the results are identical.
* **Scratch.** The C code uses `Tmp1[128]`, `Tmp2[128]` on the stack, and 15-D recursion nests 11 levels. On wasm that is about 11 x 1 KB for u16 or 2 KB for f32, which is fine.
  Alternatively use a single `[T; 128]` pair per level, or a caller scratch arena. `nOutputs < 128` is guaranteed by the factory for `nIn >= 4`.
* **Plug-in system.**
  ```rust
  pub trait InterpFactory: Send + Sync {
      fn make(&self, n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator>;
  }
  ```
  The Context holds `Option<Arc<dyn InterpFactory>>`. User first, then default, else `Err(Unsupported)`.
  C checks `Lerp16 == NULL` on the union. In Rust `None` means unsupported, even for float flags.
  The trait object lets the user implement their own. `Interpolator` fn pointers (not closures) is fine for built-ins, but the user variant may need `Box<dyn Fn>`.
  Consider `enum Interpolator { L16(Box<dyn Interp16>), F32(Box<dyn InterpF32>), Builtin16(fn..), BuiltinF32(fn..) }` if dyn dispatch overhead matters for the built-ins.
* **Errors.** `cmsSignalError` becomes `Err(Error::Range)` (inputs > 15) or `Err(Error::UnknownExtension)`.
* **Indexing.** All table indexing is `usize` in Rust. The C code does `int`/`u32` arithmetic that wraps (see section 4). Compute offsets in the C-faithful integer type first, then convert to `usize`, so that a table too small gives a panic or a defined behaviour and not UB. See the OOB note in section 4.
* **`CMSREGISTER`, `CMS_NO_SANITIZE`.** Ignore. They mean signed overflow is *expected* (see below), so the port must use explicit `wrapping_*` ops.

## 4. Numeric fidelity notes (bit-exact requirements)

Macros (from `lcms2_internal.h`):
```c
#define FIXED_TO_INT(x)         ((x)>>16)
#define FIXED_REST_TO_INT(x)    ((x)&0xFFFFU)
#define ROUND_FIXED_TO_INT(x)   (((x)+0x8000)>>16)
cmsINLINE cmsS15Fixed16Number _cmsToFixedDomain(int a) { return a + ((a + 0x7fff) / 0xffff); }
```

Rust: `i32` throughout, `>>` on `i32` is arithmetic like gcc/clang, `/` truncates toward zero like C. Use `wrapping_add` and `wrapping_mul` everywhere C would signed-overflow.

1. **`_cmsToFixedDomain`.** `a` is `int`. Callers compute `(int)Input[i] * p->Domain[i]`. Here `Domain` is `u32`, so the product is a `u32` multiply (wraps mod 2^32) that is then converted to `int`.
   Rust: `((input as u32).wrapping_mul(domain)) as i32`, then `a.wrapping_add((a.wrapping_add(0x7fff)) / 0xffff)`.
   The result is `a + a/65535`. Divide before adding. For `a = 65535*D` it gives exactly `D<<16`.
   `Eval1Input` and `LinLerp1D` compute `v = Input[0]*Domain[0]` as `u32` and store it in `int`. A tone curve with more than 32768 entries overflows this, so wrap, do not saturate.
   Note `LinLerp1D`: `val3 = p->Domain[0] * Value[0]` (u32 x u16 promoted to u32), also stored into `int val3`.
2. **`LinearInterp` (central primitive, used by 1D, Eval1Input, N-D K-lerp).**
   ```c
   cmsUInt32Number dif = (cmsUInt32Number) (h - l) * a + 0x8000;
   dif = (dif >> 16) + l;
   return (cmsUInt16Number) (dif);
   ```
   `a, l, h` are `cmsS15Fixed16Number` (i32). `h - l` may be negative, so it is cast to `u32`, multiplied wrapping by `a` (as `u32`), `+0x8000`, **logical** `>>16`, `+ l` (as `u32` wrapping), truncated to `u16`.
   The negative-slope case works only through this mod 2^32 arithmetic, because the logical shift plus `+l` and the truncation to 16 bits combine to give the right answer. It is NOT an arithmetic round. Rust:
   ```rust
   fn linear_interp(a: i32, l: i32, h: i32) -> u16 {
       let dif = (h.wrapping_sub(l) as u32).wrapping_mul(a as u32).wrapping_add(0x8000);
       ((dif >> 16).wrapping_add(l as u32)) as u16
   }
   ```
   Do not "simplify" to i64 or float.
3. **`LinLerp1D` and `Eval1Input` edge case.** `Input == 0xFFFF || Domain == 0` returns `LutTable[Domain*opta]` (no interpolation; `opta[0]==nOutputs`). `Eval1Input` casts `rk = (cmsUInt16Number)FIXED_REST_TO_INT(fk)`, which is the same value since it is already masked. `k1 = k0 + 1` (the `!= 0xFFFF` test is always true in that branch). `K0 = opta[0]*k0`.
4. **Bilinear16/Trilinear16 `LERP` macro.**
   ```c
   #define LERP(a,l,h)  (cmsUInt16Number) (l + ROUND_FIXED_TO_INT(((h-l)*a)))
   ```
   All operands are `int`. `(h-l)*a` can reach ±65535 x 65535, about 4.29e9, which **overflows i32** in the extreme (hence `CMS_NO_SANITIZE`). In practice it wraps two's-complement, then `+0x8000`, **arithmetic** `>>16`, `+ l`, truncated to `u16`.
   Rust: `l.wrapping_add((h.wrapping_sub(l).wrapping_mul(a).wrapping_add(0x8000)) >> 16) as u16 as i32`. The intermediate (`dx0`, ...) values are `u16`-truncated *before* the next lerp, so keep that truncation.
   This is **different** from `LinearInterp` (arithmetic vs logical shift). Both are kept exactly as is.
   `X1 = X0 + (Input == 0xFFFF ? 0 : opta)`, so on the top edge the +1 neighbour is the same node. Fraction `rx = fx & 0xFFFF`.
5. **`TetrahedralInterp16` (the hot path; do not mix up with `Eval4Inputs`).**
   * `X1, Y1, Z1` are *relative* strides (0 or `opta[i]`). `LutTable += X0+Y0+Z0` advances a base pointer. Then, per branch, the 4 sample offsets are built by accumulating (`Y1 += X1; Z1 += Y1;` etc.), and each of the `TotalOut` channels does:
   ```c
   c1 = LutTable[X1]; c2 = LutTable[Y1]; c3 = LutTable[Z1]; c0 = *LutTable++;
   c3 -= c2; c2 -= c1; c1 -= c0;
   Rest = c1 * rx + c2 * ry + c3 * rz + 0x8001;
   *Output++ = (cmsUInt16Number) c0 + ((Rest + (Rest>>16))>>16);
   ```
   `c*`, `Rest`, `rx..rz` are `i32`. `Rest` may overflow in a contrived case, so use `wrapping_*`. `>>` is arithmetic. The result is truncated to `u16` on store (the `(u16)c0` cast and the sum is in `int`).
   The comment states the formula is approximate vs ideal rounding ("off by one at 7fff and 17ffe"). That is the *reference behaviour*, so reproduce it, not the ideal.
   * Branch selection order, with ties resolved by the first matching test:
     ```
     if rx>=ry { if ry>=rz {A} else if rz>=rx {B} else {C} }
     else      { if rx>=rz {D} else if ry>=rz {E} else {F} }
     ```
     Offsets and sub-orders for A..F, copy exactly from lines 761-849. Note that the `X1/Y1/Z1` are added to each other in a branch-specific way, and `c1/c2/c3` are subtracted in a branch-specific order.
   * Make sure the six branches stay exact copies. A generic helper taking offset order and permutation is fine if it can be differential-tested.
6. **`Eval4Inputs` and its inline tetrahedron.** Duplicated twice (K0 slab and K1 slab). It uses the 6-way `if / else if` chain **by rx, ry, rz in the order of the float version** (`rx>=ry&&ry>=rz`, `rx>=rz&&rz>=ry`, `rz>=rx&&rx>=ry`, `ry>=rx&&rx>=rz`, `ry>=rz&&rz>=rx`, `rz>=ry&&ry>=rx`), using absolute `DENS(X?,Y?,Z?)` indices (X1 = X0 + stride), **not** the pointer-walking form in `TetrahedralInterp16`.
   Rounding is the same `Rest = ... + 0x8001; c0 + ((Rest + (Rest>>16))>>16)` truncated to `u16`. At exact ties the two functions may pick different tetrahedra, but both are the reference, so port each separately.
   Inputs map as: `Input[0]` is K (dim 0), `Input[1..3]` are x,y,z. `K1 = K0 + (Input[0]==0xFFFF ? 0 : opta[3])`. The final combination is `LinearInterp(rk, Tmp1[i], Tmp2[i])`.
   The fall-through `else { c1=c2=c3=0 }` is unreachable for integers (the six conditions are exhaustive). Keep it as a defensive `else` or `unreachable`.
7. **`Eval5..15Inputs` (16-bit).**
   * `fk = ToFixedDomain((s32)Input[0] * Domain[0])`
   * `K0 = opta[NM]*k0`
   * `K1 = opta[NM] * (k0 + (Input[0] != 0xFFFF ? 1 : 0))`
   * Recurse into `Eval{NM}Inputs(Input+1, Tmp, p1)` where `p1.Domain[0..NM) = p.Domain[1..NM+1)` and `Table + K0` or `Table + K1`.
   * `Output[i] = LinearInterp(rk, Tmp1[i], Tmp2[i])`.
   * The `opta` array is NOT shifted: dimension d of the sub-problem uses `opta[d]`, as in the original.
   * Note `K0`, `K1` are `int`, `opta` is `u32`, so the product wraps in `u32`.
8. **Float helpers.**
   ```c
   fclamp(v) = ((v < 1.0e-9f) || isnan(v)) ? 0.0f : (v > 1.0f ? 1.0f : v);
   ```
   Rust: `if v < 1.0e-9 || v.is_nan() { 0.0 } else if v > 1.0 { 1.0 } else { v }`. Values in (0, 1e-9) become 0; negatives become 0; +inf becomes 1.
   * `px = fclamp(Input[0]) * p->Domain[0]` is `f32 * (u32 -> f32)`, a single-precision multiply. `Domain` converts to `f32` exactly if under 2^24.
   * `x0 = (int)floor(px)` (C `floor` on a promoted `double`; same result as `f32::floor`). `fx = px - (float)x0` in f32.
   * `X1 = X0 + (fclamp(Input[0]) >= 1.0 ? 0 : opta)`. Note this is "clamped input >= 1", not "x0 == Domain".
   * `LERP(a,l,h) = (float)((l) + (((h)-(l))*(a)))`: all f32, with no fused multiply-add.
   * `Eval1InputFloat`, `LinLerp1Dfloat`: `val2 == 1.0` (double compare of an `f32`) selects the last node; otherwise `cell0 = (int)floor(val2); cell1 = (int)ceil(val2); rest = val2 - cell0; out = y0 + (y1 - y0) * rest`.
   * `TetrahedralInterpFloat`: 6-way chain order `rx>=ry&&ry>=rz`, `rx>=rz&&rz>=ry`, `rz>=rx&&rx>=ry`, `ry>=rx&&rx>=rz`, `ry>=rz&&rz>=rx`, `rz>=ry&&ry>=rx`, else all c = 0. Final `Output = c0 + c1*rx + c2*ry + c3*rz`, evaluated left to right in f32. Keep that association: `((c0 + c1*rx) + c2*ry) + c3*rz`.
   * `Eval4InputsFloat`: `pk = fclamp(Input[0]) * Domain[0]; k0 = floor(pk); rest = pk - k0; K1 = K0 + (fclamp(Input[0]) >= 1.0 ? 0 : opta[3])`. Outputs: `y0 + (y1 - y0) * rest`.
   * Float recursion (5..15 inputs): the same pattern with `TetrahedralInterpFloat` as the leaf.
9. **FMA contraction hazard (important for differential testing).** The reference C build must be compiled with `-ffp-contract=off` (GCC defaults to `fast`, and clang on aarch64 may fuse within an expression). Rust never fuses `a*b+c`. Without that flag the C reference may differ by 1 ULP from the Rust port on the float paths. Also disable `-ffast-math`. On x86_64 SSE2 and aarch64 f32 arithmetic is IEEE single, so there is no x87 double-rounding issue. If the reference is built for 32-bit x87, results will differ.
10. **Out-of-bounds read quirk (float paths).** If `fclamp(Input) < 1.0` but `px = fclamp(Input)*Domain` rounds up to exactly `Domain` (e.g. input 0.99999994 and Domain 33), then `x0 = Domain` and `X1 = X0 + opta` indexes one node beyond the table (C UB or garbage read).
    Float paths only; the 16-bit paths cannot hit this for `Domain <= 32767`.
    Decision for the port: either (a) clamp `x0` to `Domain-1`, which is a defined deviation and probably more correct, or (b) bounds-check and treat the OOB node as equal to the edge node. Document the choice and do not include such inputs in strict bit-exact tests.
11. **Domain == 0 (single node).** `Domain = nSamples - 1` as `u32`. `nSamples = 0` would underflow to 0xFFFFFFFF. Validate and error in the Rust constructor; C does not check. (The C code with `nSamples = 1` works: the 1D routines have an explicit `Domain == 0` branch.) The N-D routines also work without special handling since `x0 = 0` and offsets are 0 or `opta`; be careful that Rust slice bounds do not panic when a single-node dimension adds `opta` to X1 (for `Domain==0` with `Input != 0xFFFF`, the 16-bit code adds `opta[i]` to X1 even though only one node exists, so it reads beyond the table). Add a guard or special-case to avoid panics in Rust. For Input == 0 and Domain==0, `x0 = 0`, `rx = 0`, and the value read from X1 is multiplied by 0, so the result is unaffected in the 16-bit code. The Rust port may therefore clamp the index and obtain identical results.
12. **`opta` computation.** `opta[0] = nOutputs; opta[i] = opta[i-1] * nSamples[InputChan-i]`. The last input dimension has the smallest stride (opta[0]), and the first input (dim 0) has the largest, `opta[InputChan-1]`. So for 3 inputs, X uses `opta[2]`, Y `opta[1]`, Z `opta[0]`. The multiplication is `u32` wrap.

## 5. wasm32 / no_std concerns

* No file I/O, threads, time, or libc beyond `floor`/`ceil`/`isnan`. In `no_std`, `f32::floor` and `ceil` are NOT available in `core` before recent Rust versions. Use `libm` (`libm::floorf`, `libm::ceilf`) or `core::f32::math` if available in the pinned toolchain. wasm32 has `f32.floor`/`f32.ceil` instructions, which are exact, so results match. `is_nan` is in core.
* `int`-typed arithmetic: C `int` is 32-bit, and `size_t`/`usize` is 32-bit on wasm32. Compute indices in `i32`/`u32` exactly as C does, then `as usize`. Don't use `usize` for intermediate wrap-sensitive math (differs between the wasm32 and native runs).
* Context pointer: drop `ContextID`. There is no mutex and no allocator plugin. The only runtime state is the optional `Arc<dyn InterpFactory>` (in `no_std + alloc`, `alloc::sync::Arc` is available; `Send + Sync` bounds are required only for the `lcms-std` threading).
* SIMD: this file contains no SSE. `fast_float` is a separate unit. Leave the scalar kernels simple so the later simd128 versions can be differential-tested against them. Do not auto-vectorize in a way that reorders float operations (Rust does not reorder floats, so this is safe by default).
* Stack: the 15-input recursion keeps 2 x 128-element temp arrays per level (11 levels): about 3 KB for u16, 6 KB for f32. Acceptable on wasm's default 1 MB stack, but prefer a bump scratch for extreme cases.
* Performance: use `get_unchecked` only after validating the table length in the constructor (`n_samples product * n_outputs`). Otherwise bounds checks will cost 10 to 30 percent in the hot loops.
* Sanitizer attributes (`CMS_NO_SANITIZE`) signal that signed overflow happens by design. In Rust debug builds overflow panics, so all such ops must use explicit `wrapping_*`.

## 6. Proposed port units

| unit | functions | complexity | est. C LOC | depends on |
|---|---|---|---|---|
| `intrp_params` | `InterpParams`, `Interpolator` enum, `InterpFactory` trait, `compute_interp_params(_ex)`, `set_interpolation_routine`, plug-in register/clear, flag constants, error mapping | simple | ~140 | context (factory slot), error types, `intrp_factory` |
| `intrp_fixed` | `to_fixed_domain`, `fixed_to_int`, `fixed_rest`, `round_fixed`, `linear_interp`, `fclamp`, floor/ceil helper (libm) | complex (small but critical) | ~30 | none |
| `intrp_1d_2d_3d_16` | `LinLerp1D`, `Eval1Input`, `BilinearInterp16`, `TrilinearInterp16`, `TetrahedralInterp16` | complex | ~330 | `intrp_fixed` |
| `intrp_float_1_3d` | `LinLerp1Dfloat`, `Eval1InputFloat`, `BilinearInterpFloat`, `TrilinearInterpFloat`, `TetrahedralInterpFloat` | complex | ~290 | `intrp_fixed` |
| `intrp_nd` | `Eval4Inputs`, `Eval4InputsFloat`, `Eval5..15Inputs` and `...Float` (the macro, as one generic or recursive function) | complex | ~300 | `intrp_fixed`, `intrp_float_1_3d` (tetra float leaf) |
| `intrp_factory` | `DefaultInterpolatorsFactory` | simple | ~150 | all kernels above |

Suggested coding order: `intrp_fixed` -> `intrp_1d_2d_3d_16` -> `intrp_float_1_3d` -> `intrp_nd` -> `intrp_factory` -> `intrp_params`.

## 7. Suggested differential tests

Build the C reference with `-ffp-contract=off -fno-fast-math -O2` and expose the static kernels via a small harness, e.g. through `_cmsComputeInterpParamsEx(...)->Interpolation.Lerp16/LerpFloat`, with identical random tables.

1. **Helper unit tests.**
   * `_cmsToFixedDomain` for all `a` in `0..=65535*255`, plus extremes: negative values, `i32::MAX`, `i32::MIN`.
   * `LinearInterp` on random and exhaustive-boundary `(a in 0..=0xFFFF, l, h in 0..=0xFFFF)`, including `h < l`.
   * `fclamp` for NaN, +-inf, -0, denormals, 1e-9, 1e-10, 1.0, 1.0000001.
2. **Exhaustive 1D.** For every `nSamples` in {1, 2, 3, 17, 256, 4096, 65535} and `nOutputs` in {1, 3}, evaluate all 65536 `u16` inputs through `LinLerp1D`/`Eval1Input` and compare bit-exactly (random tables plus monotonic and extreme tables: all 0, all 0xFFFF, alternating 0/0xFFFF to force the negative slope).
3. **Random + corner 2D/3D/4D 16-bit.** Grid sizes {2, 3, 5, 9, 17, 33, 255}, `nOutputs` {1, 3, 4, 7}. Inputs: all combinations of {0, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF} per axis, plus 1e6 random points. Tables: random, alternating max/min (stress the overflow wrap in `LERP`), ramps. Cover every tetrahedron branch and every tie (rx==ry, ry==rz, rx==rz, all equal), which are the places where `TetrahedralInterp16` and `Eval4Inputs` differ from each other.
4. **N-D 16-bit (5..15).** Small grids (2 or 3 nodes per axis, mixed non-uniform `nSamples` via `_cmsComputeInterpParamsEx`) so the table is small (15 inputs x 2 nodes is 32768 x nOut); `nOutputs` in {1, 3, 4}. Random inputs plus corners including 0xFFFF on each axis.
5. **Float 1D to 4D, 5..8D.** Inputs: random in [0,1], and the special values 0, 1, -1, 2, NaN, +-inf, 1e-10, 1-eps, 0.5, exact grid nodes `i/Domain`, and values within 1 ULP of nodes. Compare `f32::to_bits` (treat all-NaN outputs as equal only if the C produces NaN). Exclude, or test separately, inputs that trigger the OOB read of note 10 (document the Rust behaviour).
6. **Trilinear flag.** Same as tetra, with `CMS_LERP_FLAGS_TRILINEAR` set, both 16-bit and float. Also call the set-routine twice (default, then add trilinear) as `cmsio1.c` does.
7. **Params / factory.**
   * `opta`, `Domain`, `nSamples` equal to C for nonuniform node counts.
   * `InputChan = 16` returns an error.
   * `nIn >= 4 && nOut >= 128` returns an error/None, but `nIn = 3, nOut = 200` works.
   * Plug-in factory returning `None` falls back to the default; a user factory overriding all channels replaces the default; resetting restores it.
8. **Integration.** Run the same kernels via actual profiles: sRGB-to-Lab, a CMYK profile, and an 8-input device-link, comparing LUT outputs between C and Rust at 16-bit and float (this exercises `cmslut`/`cmsgamma` plumbing, including the late-patched `Table` for sampled segments).
9. **Fuzz.** Random `(nIn in 1..15, nOut, nSamples[], flags)` with random tables and inputs; assert C == Rust bitwise, and assert no panic in Rust (including `Domain==0` dimensions and extreme `nSamples`, see note 11).
