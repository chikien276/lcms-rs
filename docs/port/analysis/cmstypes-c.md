# Porting spec: cmstypes-c (src/cmstypes.c, lines 4199-6296, second half)

Scope: from `Type_ViewingConditions_Dup` (line 4199) to end of file (6296). Earlier lines (type handlers for Chromaticity ... Screening/ViewingConditions Read/Write, `ReadPositionTable`, `WritePositionTable`, `GetHandler`, `RegisterTypesPlugin`, `Type_MLU_*`) are covered by other agents but are referenced here.

## 1. Overview and role in the pipeline

`cmstypes.c` is the ICC *tag type* layer. Each ICC tag payload (after the 8-byte `_cmsTagBase` header: 4-byte type signature + 4 reserved) is parsed/serialized by a "type handler" (Read / Write / Dup / Free). `cmsio0.c` (`cmsReadTag`/`cmsWriteTag`) looks up the tag descriptor (`_cmsGetTagDescriptor`) and the type handler (`_cmsGetTagTypeHandler`) from this file.

This half of the file contains:
- ViewingConditions Dup/Free (trivial POD copy).
- **MultiProcessElement (MPE, `mpet`) type**: the dispatcher `Type_MPE_Read/Write` plus the three built-in element handlers (curve set `cvst`, matrix `matf`, CLUT `clut`) and the segmented-curve (de)serializer. Produces/consumes `cmsPipeline`/`cmsStage` (cmslut.c) and `cmsToneCurve` (cmsgamma.c).
- **vcgt** (Apple video-card gamma table/formula) <-> triple of tone curves.
- **Dictionary (`dict`)** <-> `cmsHANDLE` dict (cmsnamed.c); wide strings + MLU display names, offset/size directory with back-patching.
- **cicp VideoSignal** (4 bytes) and **Microsoft MHC2** (s15Fixed16 curves + 3x4 matrix + luminances).
- **Registries**: `SupportedMPEtypes` (5), `SupportedTagTypes` (36), `SupportedTags` (66 tag descriptors), plug-in chunk alloc/dup/register, and lookup (`_cmsGetTagTypeHandler`, `_cmsGetTagDescriptor`, `_cmsAvoidTypeCheckOnTags`).

All Read handlers return an owned object (`void*`) plus `*nItems`; Write handlers take `(io, Ptr, nItems)`. The `io` is a `cmsIOHANDLER` with `Read/Seek/Tell/Write` (memory or file); several writers *seek back* to patch directories, so the Rust `IoHandler` abstraction must support `seek` on write.

## 2. Function inventory

Line numbers are approximate. "S" = static, "X" = non-static (exported symbol, not in public headers unless noted).

| name | S/X | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| Type_ViewingConditions_Dup | S | 4199-4205 | memcpy of `cmsICCViewingConditions` | simple | `#[derive(Clone)]` |
| Type_ViewingConditions_Free | S | 4208-4212 | free | simple | Drop; no code |
| GenericMPEdup / GenericMPEfree | S | 4220-4237 | `cmsStageDup` / `cmsStageFree` used by MPE handler macro | simple | `Stage::clone` / Drop |
| ReadSegmentedCurve | S | 4245-4366 | read embedded `parf`/`sngf`/`samf` curve into `cmsToneCurve` | complex | see section 4: stale Table16 quirk, f32 reads, Type+6 mapping, unbounded Count |
| ReadMPECurve | S | 4369-4381 | position-table callback: GammaTables[n]=ReadSegmentedCurve | simple | closure |
| Type_MPEcurve_Read | S | 4384-4423 | `cvst` element: channels, position table of curves, `cmsStageAllocToneCurves` (which dups the curves) | complex | BaseOffset = Tell-8; no 0-channel check |
| WriteSegmentedCurve | S | 4426-4488 | write a segmented curve (no validity check) | complex | f64->f32 narrowing of Params, sampled-point implicit first point |
| WriteMPECurve | S | 4491-4504 | callback writing curve n | simple | |
| Type_MPEcurve_Write | S | 4507-4533 | header + `WritePositionTable` of curves | simple | alignment handled by caller (Type_MPE_Write) |
| Type_MPEmatrix_Read | S | 4536-4600 | `matf`: PxQ f32 matrix + Q offsets -> f64 stage | simple | f32 read sanitizer, channels < 16 |
| Type_MPEmatrix_Write | S | 4603-4636 | write matrix as f32, offsets (0 if None) | simple | f64->f32 `as` cast |
| Type_MPEclut_Read | S | 4639-4685 | `clut`: 16-byte dims, float table | complex | Dim==1 rejected, >15 inputs path, per-float sanitizer |
| Type_MPEclut_Write | S | 4688-4723 | write float CLUT | simple | only `HasFloatValues`; dims truncated to u8 |
| SupportedMPEtypes[] | S | 4726-4734 | built-in MPE handlers (BAcs, EAcs ignored; cvst, matf, clut) | simple | static table; `ReadPtr==None` means "skip element" |
| _cmsMPETypePluginChunk | X (data) | 4736 | global chunk init | simple | folded into Context |
| ReadMPEElem | S | 4738-4785 | position-table callback: reads sig + reserved, dispatches to handler, appends stage | complex | trait dispatch; return of NULL stage -> FALSE |
| Type_MPE_Read | S | 4788-4830 | pipeline reader: channels, count<=50, position table | complex | |
| Type_MPE_Write | S | 4834-4925 | pipeline writer: manual directory, per-element alignment, back-patch | complex | |
| Type_MPE_Dup / Free | S | 4928-4944 | `cmsPipelineDup/Free` | simple | Clone / Drop |
| _cmsVCGTGAMMA (struct) | S | 4955 | {Gamma, Min, Max} doubles | simple | |
| Type_vcgt_Read | S | 4963-5098 | table (u8/u16) or formula form -> 3 tone curves | complex | `pow`, Adobe quirk, parametric type 5 mapping |
| Type_vcgt_Write | S | 5101-5150 | formula if all 3 curves param type 5, else 256-entry u16 table | complex | `pow`, `_cmsQuickSaturateWord`, f32 round trip |
| Type_vcgt_Dup / Free | S | 5153-5178 | dup 3 curves / free triple | simple | `[ToneCurve;3]` clone |
| _cmsDICelem/_cmsDICarray (structs) | S | 5183-5192 | column arrays of Offsets/Sizes (4 columns) | simple | see section 3 |
| AllocElem/FreeElem/FreeArray/AllocArray | S | 5197-5258 | alloc/free of those arrays; Display columns only if Length >16 / >24 | simple | Vec<u32>; `Option<Vec>` for absent columns |
| ReadOneElem / ReadOffsetArray | S | 5261-5312 | read offset/size pairs; offset>0 gets `+BaseOffset`; tracks remaining tag size | simple | size accounting must match (error conditions) |
| WriteOneElem / WriteOffsetArray | S | 5315-5345 | write directory pairs | simple | |
| ReadOneWChar | S | 5348-5378 | seek to offset, read Size/2 UTF-16 units into wchar_t, NUL terminated; Offset==0 -> NULL | simple | |
| mywcslen | S | 5381-5390 | wcslen | simple | |
| WriteOneWChar | S | 5393-5411 | write string, records Offset (rel. BaseOffset) and Size; NULL -> 0/0 | simple | |
| ReadOneMLUC / WriteOneMLUC | S | 5414-5454 | delegate to `Type_MLU_Read/Write` at an arbitrary offset | simple | phantom 8-byte header convention, see section 4.9 |
| Type_Dictionary_Read | S | 5457-5561 | `dict` reader | complex | bug-compat, size accounting, order reversal |
| Type_Dictionary_Write | S | 5564-5637 | `dict` writer with back-patched directory | complex | Length computation bug-compat |
| Type_Dictionary_Dup / Free | S | 5640-5656 | `cmsDictDup/Free` | simple | |
| Type_VideoSignal_Read/Write | S | 5659-5696 | 4 x u8 | simple | require SizeOfTag==4 |
| Type_VideoSignal_Dup | **X** (no `static`, no prototype) | 5699-5704 | memcpy | simple | internal only; Clone |
| Type_VideoSignal_Free | S | 5707-5711 | free | simple | |
| SetIdentity | S | 5718-5724 | fill 3x4 identity | simple | |
| CloseEnough | S | 5726-5729 | `fabs(b-a) < 1/65535` | simple | |
| IsIdentity | **X** (no `static`) | 5732-5743 | 3x4 near-identity test | simple | name collides nowhere in Rust; make private |
| Type_MHC2_Free | S | 5746-5756 | free 3 curves + struct | simple | Drop |
| Type_MHC2_Dup | **X** | 5758-5777 | deep copy | simple | derive Clone |
| WriteDoubles | S | 5780-5790 | n values as s15Fixed16 | simple | |
| Type_MHC2_Write | S | 5793-5853 | MHC2 writer with back-patched 4-offset table | simple | |
| ReadDoublesAt | S | 5856-5872 | seek+read n s15Fixed16, restore position | simple | |
| Type_MHC2_Read | S | 5875-5934 | MHC2 reader | simple | CurveEntries<=4096 |
| SupportedTagTypes[] | S | 5937-5980 | 36 built-in type handlers linked list | simple | static slice/match |
| _cmsTagTypePluginChunk | X (data) | 5983 | plug-in list head | simple | |
| DupTagTypeList | S | 5986-6015 | clone plug-in list for new context, preserving order | simple | Vec clone |
| _cmsAllocTagTypePluginChunk / _cmsAllocMPETypePluginChunk | X (lcms2_internal.h) | 6018-6046 | per-context chunk init/dup | simple | folded into Context::new / Clone |
| _cmsRegisterTagTypePlugin / _cmsRegisterMultiProcessElementPlugin | X | 6049-6057 | register handler (prepend), NULL data clears | simple | trait-object registry |
| _cmsGetTagTypeHandler | X (internal.h) | 6061-6066 | plug-ins first, then built-ins | simple | |
| _cmsTagLinkedList / SupportedTags[] | S | 6073-6165 | 66 tag descriptors {ElemCount, nSupportedTypes, SupportedTypes[], DecideType} | simple | big static table; fn pointers -> `Option<fn(f64,&TagData)->TagTypeSig>` |
| DupTagList / _cmsAllocTagPluginChunk | S / X | 6189-6233 | as above for tags | simple | |
| _cmsRegisterTagPlugin | X | 6236-6258 | prepend tag descriptor; NULL clears | simple | |
| _cmsGetTagDescriptor | X | 6261-6281 | plug-ins first, then built-ins | simple | |
| _cmsAvoidTypeCheckOnTags | X | 6283-6296 | TRUE if any plug-in tag has signature 0 (wildcard) | simple | |

Counts for the unit: about 70 functions, 12 externally visible (internal.h/plugin.h): `_cmsAlloc{TagType,MPEType,Tag}PluginChunk`, `_cmsRegister{TagType,MultiProcessElement,Tag}Plugin`, `_cmsGet{TagTypeHandler,TagDescriptor}`, `_cmsAvoidTypeCheckOnTags`, plus accidental exports `IsIdentity`, `Type_MHC2_Dup`, `Type_VideoSignal_Dup`. No `CMSEXPORT` public-API function lives in this range.

## 3. Data structures and Rust mapping

- **Type handler (`cmsTagTypeHandler`)**: `{Signature, ReadPtr, WritePtr, DupPtr, FreePtr, ContextID, ICCVersion}` of fn pointers operating on `void*`. Rust: the opaque payload becomes an enum `TagData` (or `Box<dyn Any>` only for plug-in types) and the handler a trait:
  ```
  trait TagTypeHandler { fn signature(&self)->u32; fn read(&self, ctx:&Context, io:&mut dyn Reader, size_of_tag:u32)->Result<(TagData,u32 /*nItems*/)>; fn write(&self, ctx, io:&mut dyn Writer, data:&TagData, n_items:u32)->Result<()>; /* dup=Clone, free=Drop */ }
  ```
  `nItems` is only meaningful for array-like types (not these); returning it for API parity is fine.
- **MPE handler**: same trait but payload is `Stage`; `ReadPtr==NULL` (BAcs/EAcs) => registry entry with `Option<Handler>=None`, meaning "recognized, skipped". `Type_MPE_Write` invokes `WritePtr` unconditionally (NULL deref in C if ever reached); Rust should return `Err`.
- **Registries**: `Vec<Arc<dyn TagTypeHandler>>` per Context with *prepend* semantics (newest plug-in wins). Built-ins are a `static` slice looked up second. The built-in "linked list" can become a `match` or `&'static [..]`. `_cmsRegister*Plugin(NULL)` -> `clear()`. Context duplication (`DupTagTypeList`) -> `Clone` of the Vec (order preserved).
- **Tag descriptor**: `{ElemCount:u32, nSupportedTypes:u32, SupportedTypes:[u32;20], DecideType: Option<fn>}` -> `struct TagDescriptor{ elem_count:u32, supported_types:&'static [u32] / Vec<u32>, decide_type: Option<DecideFn>}`. `DecideType` fn pointers (DecideXYZtype etc., defined earlier in file) become plain `fn(icc_version:f64, data:&TagData)->u32`. Plug-in descriptors may be closures (`Arc<dyn Fn>`); use `enum DecideFn { Builtin(fn..), Plugin(Arc<dyn Fn..>) }`.
- **`_cmsTagBase` offset**: `BaseOffset = io.Tell() - 8` everywhere. In Rust, handlers receive the reader positioned just after the 8-byte base; keep the arithmetic `tell().wrapping_sub(8)` (u32 wrap) to keep identical behaviour for hostile profiles (see ReadPositionTable adds with wrapping `+=`; in C it is unsigned wrap).
- **Segmented curve**: `cmsCurveSegment{x0:f32,x1:f32,Type:i32,Params:[f64;10],nGridPoints:u32,SampledPoints:*f32}` -> `struct CurveSegment{x0:f32,x1:f32,kind:SegKind,..}` where `SegKind::{Sampled(Vec<f32>), Parametric{ty:i32, params:[f64;10]}}`. Note C uses `Type==0` as "sampled" and `Type = icc_type+6` (6,7,8) for formula segments; the table-5 parametric types (1..) used by `cmsBuildParametricToneCurve` are different numbers. Preserve numeric `Type` when exposing to cmsgamma port.
- **vcgt payload**: `[ToneCurve;3]` (`Box<[ToneCurve;3]>`).
- **Dictionary payload**: C `cmsHANDLE` = `_cmsDICT` singly linked list of `{Name, Value: wchar_t*, DisplayName, DisplayValue: cmsMLU*}`. Rust: `struct Dict{entries: Vec<DictEntry>}` where `DictEntry{name:Vec<u16>, value:Vec<u16>, display_name:Option<Mlu>, display_value:Option<Mlu>}`. **Order**: `cmsDictAddEntry` *prepends* (`entry->Next = dict->head; dict->head = entry`), and `cmsDictGetEntryList` walks from head. So the Rust Dict must either store a Vec in reverse-insertion order (iterate from the back) or `insert(0,..)`; the *observable* iteration order must match: newest first. Therefore reading a file reverses entry order versus file; writing writes head-first. Differential tests must cover this.
- **Wide strings**: `wchar_t` is 32-bit on Linux/macOS/wasm32-emscripten, 16-bit on Windows. `ReadOneWChar` widens each u16 file unit to wchar_t with zero extension (no surrogate pairing), and `_cmsWriteWCharArray` narrows (with 4-byte wchar it emits a UTF-16 encoding path; see cmstypes.c ~line 130 and cmsplugin). Recommended Rust representation: `Vec<u16>` (UTF-16 units, without terminator), truncated at the first NUL as the C `DupWcs`/`wcslen` would. Convert to `String` lossily only at the wasm API boundary.
- **MHC2**: `struct Mhc2{ curve_entries:u32 (== red.len()), red:Vec<f64>, green:Vec<f64>, blue:Vec<f64>, min_luminance:f64, peak_luminance:f64, xyz2xyz:[[f64;4];3] }`. Drop the redundant `CurveEntries`, but guard `red.len()==green.len()==blue.len()` at write.
- **VideoSignal**: `#[derive(Clone,Copy)] struct VideoSignal{colour_primaries:u8, transfer:u8, matrix:u8, full_range:u8}`.
- **`_cmsDICelem/_cmsDICarray`**: internal-only to the dictionary routines: `struct DicElem{offsets:Vec<u32>, sizes:Vec<u32>}`, `struct DicArray{name:DicElem,value:DicElem,display_name:Option<DicElem>,display_value:Option<DicElem>}`. The NULL-able columns drive some bug-compat behaviour (section 4.7).
- **Plug-in memory chunks / context pool (`_cmsSubAllocDup`, `_cmsPluginMalloc`, chunks[]`)**: dropped. Static `_cmsTagTypePluginChunk`, `_cmsMPETypePluginChunk`, `_cmsTagPluginChunk` become fields of `Context` (`tag_types: Vec<..>`, `mpe_types: Vec<..>`, `tags: Vec<..>`).
- **Error signalling**: `cmsSignalError(ctx, code, ...)` + `return FALSE/NULL` -> `Err(Error{code, msg})`. Error codes used here: `cmsERROR_UNKNOWN_EXTENSION` (unknown curve element, MPE type, vcgt channel/bit-depth/tag type, dict record length), `cmsERROR_CORRUPTION_DETECTED` (bad dict name/value). Most failures return NULL *without* signalling; the Rust `Err` kind should carry enough to distinguish if tests care, but strict parity of messages is not required.
- Ownership of freed-in-error-paths objects disappears (RAII); the many `goto Error` cleanups collapse to `?`.

## 4. Numeric fidelity / behaviour-exactness notes

### 4.1 Float32 read sanitizer (used for every f32 here)
`_cmsReadFloat32Number` (cmsplugin.c) is called for all curve breakpoints, params, matrix, CLUT. It rejects (returns FALSE => whole read fails):
```c
if (*n > 1E+20 || *n < -1E+20) return FALSE;
return ((fpclassify(*n) == FP_ZERO) || (fpclassify(*n) == FP_NORMAL));
```
So NaN, +-Inf, **subnormals**, and |x|>1e20 all fail. Note `1E+20` is a double constant: compare as `f64::from(x) > 1e20`. Rust: `matches!(x.classify(), FpCategory::Zero|FpCategory::Normal) && (x as f64) <= 1e20 && >= -1e20`. This applies to the sampled-segment points and CLUT entries, so a CLUT containing a denormal makes `Type_MPEclut_Read` fail. Segment breakpoints `x1` are also sanitised, so `PLUS_INF=1e22f` never comes from file.

### 4.2 Segmented curve read (ReadSegmentedCurve)
```c
cmsFloat32Number PrevBreak = MINUS_INF;   // -1E22F
...
for (i=0; i < nSegments-1; i++) { Segments[i].x0 = PrevBreak; read x1; PrevBreak = x1; }
Segments[nSegments-1].x0 = PrevBreak; Segments[nSegments-1].x1 = PLUS_INF;   // +1E22F
```
- `MINUS_INF/PLUS_INF` are the f32 literals `-1e22f/1e22f` (not real infinities). Segment 0's x0 is -1e22.
- Formula segment: `Segments[i].Type = Type + 6;` assigned *before* `if (Type > 2) goto Error;` (harmless). `ParamsByType = {4,5,5}`; param count by Type 0/1/2, floats widened to f64 `Params[j] = f` (exact). Remaining Params entries are zero (calloc).
- Sampled segment: `Count` is a u32 from file, **unbounded** before `Count++` and `_cmsCalloc(Count, 4)`; `_cmsCalloc` fails above 512 MB (`MAX_MEMORY_FOR_ALLOC`), giving NULL -> error. Additionally Count==0xFFFFFFFF wraps `Count++` to 0 (calloc(0) then `Segments[i].nGridPoints = 0`). The Rust port should treat any `Count` for which `(Count+1)*4 > 512MiB` as an error and add a sanity cap against remaining reader size (any such file would fail on short read anyway, with the same Err outcome). Point 0 is initialised to 0.0 and points 1..Count are read.
- **Implicit first sample (stale Table16 quirk)**: after reading, `cmsBuildSegmentedToneCurve(ContextID, nSegments, Segments)` builds the 4096-entry `Table16` *using SampledPoints[0]==0*. Then the code patches:
  ```c
  if (Curve->Segments[i].Type == 0)
      Curve->Segments[i].SampledPoints[0] = cmsEvalToneCurveFloat(Curve, Curve->Segments[i].x0);
  ```
  The patch affects only later `cmsEvalToneCurveFloat` calls (segment float path); the already computed `Table16` is **not** rebuilt. To be bit-exact the Rust port must keep the same ordering (build, then patch point 0 for each sampled segment in index order, each evaluation seeing earlier patches). `cmsEvalToneCurveFloat(Curve, x0)` for segment i uses `x0` of seg i: for i=0 this is -1e22 (curve eval clamps/handles; see cmsgamma spec); for i>0 it is the boundary x1 of segment i-1 and is evaluated by the segment lookup rule in cmsgamma (`x0 < R <= x1`) - i.e. by the *previous* segment. Do not "fix" this.
- `cmsBuildSegmentedToneCurve` can return NULL (not checked in C; would segfault at `Curve->Segments`). Rust: propagate `Err`.
- Duplicated unknown-type error text: "Unknown curve element type '%s' found." (string from `_cmsTagSignature2String`).
- Segment reserved word reads: `_cmsReadUInt32Number(io, NULL)` consumes 4 bytes; `_cmsReadUInt16Number(io,NULL)` consumes 2.
- `nSegments` is u16; `nSegments < 1` rejected; no upper bound (<=65535 segments allocated at 64+ bytes each, fine).

### 4.3 Segmented curve write
```c
if (ActualSeg->Type == 0) { sig 'samf', 0, nGridPoints-1, then SampledPoints[1..] as f32 }
else { Type = ActualSeg->Type - 6; if (Type > 2 || Type < 0) goto Error; ... Params[j] cast (cmsFloat32Number) }
```
`(cmsFloat32Number) Params[j]` is IEEE round-to-nearest-even f64->f32 (Rust `as f32` identical). Breakpoints written are `Segments[i].x1` for i < nSegments-1. `nSegments` cast to u16. `nSegments - 1` for nSegments==0 would underflow in C (u32); Rust must use `saturating_sub`/`checked` (a curve always has >=1 segment so this is defensive only). A `Segments[i].Type` not in {0,6,7,8} (e.g. built with parametric types 1..5, or negative inverse types) fails the write: such curves (e.g. a `cmsBuildParametricToneCurve(…5…)` curve) have `Segments[0].Type==5`, so `Type=-1` -> error; the **same** error must be reproduced. Note that parametric curves from `cmsBuildParametricToneCurve` therefore cannot be written to MPE.
- No alignment after each curve segment (commented-out `_cmsWriteAlignment`). Type_MPE_Write aligns after the whole element.

### 4.4 MPE curve/matrix/CLUT
- `Type_MPEcurve_Read`: `InputChans != OutputChans` => fail. No 0-channel check and no `cmsMAXCHANNELS` limit (up to 65535 curves). `ReadPositionTable` first checks `(io->ReportedSize - Tell)/8 < Count` => FALSE (u32 arithmetic; `ReportedSize < Tell` wraps to a huge number making the check pass - replicate with wrapping_sub). `cmsStageAllocToneCurves` *duplicates* the curves; the temporary `GammaTables` are freed.
- `Type_MPEmatrix_Read`: `InputChans >= 16 || OutputChans >= 16` => fail (0 allowed). Matrix is `Out x In` stored row-major, 32-bit floats widened exactly to f64; then offsets `OutputChans` floats. `cmsStageAllocMatrix(Out, In, Matrix, Offsets)` always receives the offset array (non-NULL), so after a read-write round trip `Offset!=NULL`. *Does not* set `*nItems=0` on failure and sets `*nItems = 1` even if `cmsStageAllocMatrix` returned NULL (then `ReadMPEElem` passes NULL stage to `cmsPipelineInsertStage`, which returns FALSE for NULL (verify in cmslut spec)). Rust: `Result` makes this moot.
- `Type_MPEmatrix_Write`: `(cmsFloat32Number) Matrix->Double[i]`; if `Matrix->Offset == NULL`, writes `0.0f` for each output channel. Uses `mpe->InputChannels * mpe->OutputChannels` as u32 product.
- `Type_MPEclut_Read`: reads 16 bytes of grid dims (`Read(io, Dimensions8, 1, 16) != 16` => error). `nMaxGrids = min(InputChans, MAX_INPUT_DIMENSIONS=15)`. **A dimension byte of exactly 1 is rejected**; 0 is *accepted here* and rejected inside `cmsStageAllocCLutFloatGranular` (CubeSize returns 0 => alloc fails; port cmslut accordingly). If `InputChans == 15..`: InputChans in 1..=15 are valid (>= 16 rejected earlier), so `nMaxGrids==InputChans` always in practice; `GridPoints[]` beyond is uninitialised in C but never reachable. Float table is read as `nEntries` f32 with the 4.1 sanitizer. `clut->nEntries` is u32 computed by cmslut (with overflow checks) = product(grid)*OutputChans.
- `Type_MPEclut_Write`: fails if `InputChannels > MAX_INPUT_DIMENSIONS` or `!HasFloatValues`; dims stored as `(cmsUInt8Number) clut->Params->nSamples[i]` (truncation mod 256 - 256 would write 0; replicate with `as u8`); the remaining Dimensions8 bytes zero; table written as f32 verbatim (`Tab.TFloat[i]` is already f32).

### 4.5 Type_MPE_Read / Type_MPE_Write
- Read: `InputChans/OutputChans` each in 1..=15; `ElementCount > 50` => fail; then `ReadPositionTable(count, BaseOffset, NewLUT, ReadMPEElem)`; finally pipeline channel counts must still equal the header's (i.e. first stage input and last stage output chain matches; `cmsPipelineInsertStage` updates pipeline channel counts, check is on the result of the whole chain). An unknown element signature => error "Unknown MPE type '%s' found."; BAcs/EAcs elements are consumed by `ReadPositionTable`'s seek-to-offset only (nothing read) and are skipped; `*nItems` ignored in the element callback.
- Write: header `inputChan(u16) outputChan(u16) ElemCount (written via `_cmsWriteUInt32Number(io, (cmsUInt16Number) ElemCount)` - note the pointless truncation to u16 before widening to u32)`. Then a zero directory (8 bytes/element), then per element: `ElementOffsets[i] = Tell - BaseOffset` (Tell taken *before* the element signature), write `ElementSig = Elem->Type`, reserved 0, call the handler's `WritePtr(self, io, Elem, 1)`, `_cmsWriteAlignment(io)` (pad to 4 bytes with zeros), `ElementSizes[i] = Tell - Before`. Then `Seek(DirectoryPos)`, write real directory, `Seek(CurrentPos)`. The io `Seek` after the directory patch must restore the position - the memory IOHANDLER's Write bumps `UsedSpace`, with seek back the used-space may be re-clamped; port must match `cmsIOHANDLER` semantics in the cmsio0 spec (`MemoryWrite` uses `Pointer` and `UsedSpace = max`).
- Elements whose type is not CVST/MATF/CLUT (e.g. `cmsSigLabV2toV4`, `cmsSigXYZ2Lab`, LUT-type stages) have no handler => error (not silently dropped).
- `Type_MPE_Write` does not validate `nItems`.

### 4.6 vcgt (numerically the most delicate piece)
Read, table form: `nChannels` must be 3; `nElems`, `nBytes` u16. **Adobe quirk**: `if (nElems == 256 && nBytes == 1 && SizeOfTag == 1576) nBytes = 2;`. Each channel: `cmsBuildTabulatedToneCurve16(ctx, nElems, NULL)` (all-zero table of `nElems` entries; nElems==0 may be NULL/fail per cmsgamma) then `FROM_8_TO_16(v)` = `(v<<8)|v` for 1-byte, or `_cmsReadUInt16Array` for 2-byte; any other `nBytes` => error "Unsupported bit depth". Note channel 0 is fully read first, then channel 1, then 2 (planar).

Read, formula form (`TagType==1`): for each of 3 channels read Gamma, Min, Max as s15Fixed16 (`_cms15Fixed16toDouble(x) = x / 65536.0`, i32 cast from u32 after endianness swap; exact in f64):
```c
Params[0] = Colorant[n].Gamma;
Params[1] = pow((Colorant[n].Max - Colorant[n].Min), (1.0 / Colorant[n].Gamma));
Params[2] = 0; Params[3] = 0; Params[4] = 0;
Params[5] = Colorant[n].Min;
Params[6] = 0;
Curves[n] = cmsBuildParametricToneCurve(self->ContextID, 5, Params);
```
`Params[7..9]` are uninitialised in C (unused by type 5). `pow` is the libm `pow`: results (and `Gamma==0` -> `1.0/0.0=inf`, negative bases -> NaN) feed straight into the curve; the Rust port must use the same algorithm to be bit-exact: `f64::powf` in `no_std` needs the `libm` crate (the compiler-builtins/`libm` pow on wasm32 is the musl/ARM-optimised-routines implementation, which is the same family as glibc >= 2.28 but is not guaranteed bit-identical to macOS libm or older glibc). Mark: differential tests must tolerate 1 ULP in `Params[1]` unless the C reference is built against the same libm; or compare after s15.16 quantisation (write path). Use `1.0 / Gamma` computed in f64 exactly as written (do not rewrite as `powf(-gamma)`).
- `cmsBuildParametricToneCurve(ctx, 5, Params)` -> type 5 is `Y = (aX+b)^Gamma + e` for `X >= d`, `Y = cX + f` for X<d, with Params = [Gamma, a, b, c, d, e, f]; so `d=0` and `c=f=b=0` as set above. (Table16 is built by cmsgamma from this.)

Write: predicate `cmsGetToneCurveParametricType(Curves[i]) == 5` for all three (returns the *signed* type of the single segment; -5 = inverse is not matched).
```c
v.Gamma = Curves[i]->Segments[0].Params[0];
v.Min   = Curves[i]->Segments[0].Params[5];
v.Max   = pow(Curves[i]->Segments[0].Params[1], v.Gamma) + v.Min;
... _cmsWrite15Fixed16Number(io, v.Gamma/Min/Max)
```
`_cmsDoubleTo15Fixed16(v) = (cmsS15Fixed16Number) floor(v*65536.0 + 0.5)` stored as u32 big endian. The cast of an out-of-range/NaN double to i32 is UB in C (x86 gives `0x80000000`, ARM64/wasm-saturating give clamp/0). Rust `as i32` saturates (NaN -> 0). Document this divergence; keep differential tests in-range.
Else-branch (table of 256 u16): 
```c
cmsFloat32Number v = cmsEvalToneCurveFloat(Curves[i], (cmsFloat32Number) (j / 255.0));
cmsUInt16Number  n = _cmsQuickSaturateWord(v * 65535.0);
```
`j/255.0` is f64 division then narrowing to f32 (`(j as f64 / 255.0) as f32`); `v * 65535.0` multiplies *f32 promoted to f64* (`v as f64 * 65535.0`). Header words: type 0, channels 3, count 256, bytes 2.

`_cmsQuickSaturateWord` (lcms2_internal.h) - **must be reproduced exactly, including the magic-number floor**:
```c
cmsINLINE int _cmsQuickFloor(cmsFloat64Number val) {
    const cmsFloat64Number _lcms_double2fixmagic = 68719476736.0 * 1.5;  // 2^36 * 1.5
    union { cmsFloat64Number val; int halves[2]; } temp;
    temp.val = val + _lcms_double2fixmagic;
    return temp.halves[0] >> 16;        // little endian
}
cmsINLINE cmsUInt16Number _cmsQuickFloorWord(cmsFloat64Number d) { return (cmsUInt16Number) _cmsQuickFloor(d - 32767.0) + 32767U; }
cmsINLINE cmsUInt16Number _cmsQuickSaturateWord(cmsFloat64Number d) {
    d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d); }
```
Rust: `let bits = (val + MAGIC).to_bits(); let lo = bits as u32 as i32; lo >> 16` (arithmetic shift). This is "round to nearest 1/65536 (ties even per FP add), then truncate" - NOT `floor`. Do not replace with `.floor()` or `as u16`. (Unless `CMS_DONT_USE_FAST_FLOOR` is defined in the C reference build - confirm in the C build config; default is not defined.) Make sure the compiler does not use x87/extended precision (n/a on wasm32/x86-64 SSE2) and does not contract into FMA (`d+0.5` and `v*65535.0` separate; Rust never auto-fuses).

### 4.7 Dictionary
Read (`Type_Dictionary_Read`):
- Size accounting uses `cmsInt32Number SignedSizeOfTag`: subtract 4 for Count, 4 for Length (fail if <0), then per record: requires `>= 16` bytes left (`4*sizeof(u32)`) and subtracts 16; if `Length>16` requires/subtracts 8 more; if `Length>24` another 8. These checks prevent hostile `Count`. **Note**: `AllocArray(Count, ...)` happens *before* those checks with the unvalidated `Count`; with `_cmsCalloc` returning NULL beyond 512MB the read errors. Rust: reject early when `Count as u64 * record_len > remaining` (same Err outcome, avoids OOM on wasm32 where the max alloc is much smaller).
- `Length` must be 16, 24 or 32 else error "Unknown record length in dictionary".
- Two early `return NULL` paths on a read failure of Count/Length (no cleanup needed).
- `ReadOneElem`: `Offsets[i]` > 0 gets `+= BaseOffset` (u32 wrapping); 0 is preserved ("undefined string").
- `ReadOneWChar`: Offset==0 -> NULL string. Otherwise `Seek(Offsets[i])`, `nChars = Sizes[i] / 2` (integer division; odd sizes drop the last byte), `nChars > 0x7ffff` => FALSE, read `nChars` UTF-16 units; zero-extended into `wchar_t` (4 bytes on non-Windows), NUL appended. Because the string is later duplicated with `DupWcs` (wcslen semantics), **embedded NULs truncate the string**.
- Name or Value NULL => `cmsSignalError(CORRUPTION_DETECTED, "Bad dictionary Name/Value")`, fail whole read. DisplayName/DisplayValue: `ReadOneMLUC` returns NULL MLU when `Offsets[i]==0 || Sizes[i]==0`; else Seek + `Type_MLU_Read(self, io, &nItems, Sizes[i])`. `cmsDictAddEntry` duplicates MLUs (`cmsMLUdup`), the temporaries are freed.
- Entries get *prepended* (reverse of file order), see section 3.
Write (`Type_Dictionary_Write`):
- `Length = 16; if (AnyName) Length += 8; if (AnyValue) Length += 8;` -> 16, 24 (either), 32 (both). **Bug-compat**: if only some entries have DisplayValue and none DisplayName, Length==24, so `AllocArray` allocates `DisplayName` column but *not* `DisplayValue`; `WriteOneMLUC` for `DisplayValue` runs with `e->Offsets == NULL` / `e->Sizes == NULL` (guarded by `if (e->Offsets != NULL)`) so the MLU bytes **are written to the stream** but never recorded in the directory (reader sees the DisplayName column zeros then reinterprets the 24-byte record as Name/Value/DisplayName). Replicate by making `display_value: Option<DicElem>` and writing MLU bytes regardless. Conversely, when `AnyName` false but `AnyValue` true, the DisplayName *directory column* is written as all-zero pairs.
- Writes the directory twice: once as zeros (AllocArray zero-fills), then after elements, seeks to `DirectoryPos`, rewrites with real offsets, seeks back to `CurrentPos`.
- Element order: for each entry, Name wstring, Value wstring, then DisplayName MLU, DisplayValue MLU. `WriteOneWChar` writes `n` units (no terminator) via `_cmsWriteWCharArray`; Offsets are `Tell - BaseOffset`; `NULL` strings give offset 0 / size 0. For MLUs: `Offsets[i] = Tell - BaseOffset` (before), `Sizes[i] = Tell_after - Tell_before`. **No padding** between strings (not 4-aligned; only the caller aligns the end of the tag).
- Empty dictionary (Count==0): `_cmsCalloc(0, 4)` -> `DefaultCalloc` -> `_cmsMallocZero(0)` -> `malloc(0)`: platform dependent return (NULL on some) so C may *fail* on an empty dictionary write on such platforms; the Rust port should simply succeed (write Count=0, Length=16). Flag in tests as "platform-divergent, expect success".
- `hDict==NULL` returns FALSE.
- The MLU embedded encoding uses Type_MLU_Read/Write called **without** a preceding 8-byte type base (the dictionary offset points directly at the MLU record `count, recSize, entries...`). Since MLU handlers compute their own `BaseOffset = Tell - sizeof(_cmsTagBase)` (i.e. `Tell-8`) and the same on write, the string offsets inside the MLU are relative to (record start - 8) in both directions. The Rust MLU read/write must accept an arbitrary "virtual base" and keep this `Tell-8` convention - do not "fix" it, or Dictionary round-trips against C-written profiles will break.

### 4.8 MHC2
- Write: `CurveEntries` u32; MinLuminance/PeakLuminance as s15Fixed16; then 4 u32 placeholders (matrix, R, G, B offsets); matrix present only if `!IsIdentity` (tolerance `fabs(b-a) < 1.0/65535.0` per element: a non-identity matrix within tolerance is *dropped*, offset 0); matrix 12 values (row-major 3x4) as s15Fixed16; each curve preceded by sig `sf32` (`cmsSigS15Fixed16ArrayType`) and a reserved u32; offsets are `Tell - BaseOffset` (u32). Finally `Seek(TablesOffsetPos)` and write the 4 offsets. **The io position after the final offsets is TablesOffsetPos+16 - NOT restored to the end of data** (unlike dictionary/MPE which `Seek(CurrentPos)`). The caller (`cmsWriteTag`/SaveTags) uses `Tell` ... verify in cmsio0 spec (the tag writer measures size via a memory io whose `UsedSpace` is the max written, so size is correct but a subsequent `_cmsWriteAlignment` in the caller would operate at the wrong position!). The Rust port must preserve exactly the same final io position semantics, or add the explicit equivalent and test with cmsio0's behaviour; flag to cmsio0 owner.
- Read: `CurveEntries > 4096` fail; 3 curves of f64; Min/Peak via s15Fixed16; offsets u32; `MatrixOffset==0` => identity matrix; else `ReadDoublesAt(BaseOffset+MatrixOffset, 12)`. Curves at `BaseOffset + Offset + 8` (skips `sf32` + reserved). `BaseOffset + offset` are u32 wrapping additions. `ReadDoublesAt` seeks to `At`, reads, and **restores** the previous position. `SizeOfTag` is ignored (no bounds check beyond io). `CurveEntries==0` -> `_cmsCalloc(0,8)` may give NULL on some platforms and trigger the `Error` path - Rust should accept 0 entries? To be bit-compatible with typical glibc (non-NULL malloc(0)) accept 0.
- s15Fixed16 conversion both ways as in 4.6; read value `i32 as f64 / 65536.0`, write `(v*65536.0+0.5).floor() as i32 as u32`.

### 4.9 Registry / non-numeric but exact
- Lookup order: plug-ins (most recently registered first) then built-ins in table order; first signature match wins. Duplicate signatures in the built-in tables: `cmsSigXYZType`/`cmsCorbisBrokenXYZtype` both map to `XYZ` handlers; `cmsSigCurveType`/`cmsMonacoBrokenCurveType` both map to `Curve`. When the Rust port writes a tag, the handler's *registered* signature (not the type found in file) is what the tag writer emits - see cmsio0.
- Tag table `SupportedTags`: each entry `{ElemCount, nSupportedTypes, {types...}, DecideType}`. Chromatic adaptation tag and ArgyllArts tag have ElemCount 9; all others 1. Full list is in the C source (66 entries); port it verbatim, preserving order of `SupportedTypes` (first = default write type) and the DecideType assignment per tag: A2B (`DecideLUTtypeA2B`) for AToB0-2; B2A (`DecideLUTtypeB2A`) for BToA0-2, Gamut, Preview0-2; `DecideXYZtype` for R/G/B colorant tags (NOT for media white/black: NULL); `DecideCurveType` for R/G/B TRC and GrayTRC (GrayTRC supports only 2 types, no Monaco); `DecideTextType` for Copyright; `DecideTextDescType` for DeviceMfgDesc/DeviceModelDesc/ProfileDescription/ViewingCondDesc. `cmsSigMHC2Tag` is the last entry with `Next=NULL`.
- `_cmsAvoidTypeCheckOnTags`: iterates plug-in tag list only; returns TRUE if any plug-in registered with Signature 0.
- Plug-in registration with `Data==NULL` clears the respective list (used by `cmsUnregisterPlugins`).
- `_cmsRegisterTagPlugin` copies `Plugin->Descriptor` by value; in Rust `Arc`/`Clone`.

## 5. wasm32 / no_std concerns

- **libm**: `pow` (vcgt) is not in `core`. Use the `libm` crate (no_std) or std's `powf`; also `floor` (s15Fixed16, MHC2 and `_cmsQuickFloor` fallback) and `fabs` (`f64::abs` is in core in recent Rust; `floor` requires std/libm before Rust 1.85?). Confirm the MSRV; otherwise add `libm::floor`.
- **No float-to-int UB**: Rust `as` saturates (NaN=0); C UB/x86 differences noted (4.6). Wasm `trunc_sat` ops are fine on wasm32.
- **Allocation caps**: wasm32 has a 4GiB address space and linear memory growth failures abort. Replace the C "calloc fails > 512MB" implicit check with explicit limits (e.g. sampled-curve Count, dictionary Count, MPE CLUT nEntries) and fallible reservation (`Vec::try_reserve_exact`) so hostile profiles produce `Err` not abort. Preserve semantic equivalence: C fails => Rust fails.
- **wchar_t**: avoid `wchar_t` entirely (Vec<u16>); remove `mywcslen`.
- **I/O**: `cmsIOHANDLER` (Read/Seek/Tell/Write) must be an `no_std` trait over a `&[u8]` / `Vec<u8>` cursor. Seeking backward for patching (MPE, dict, MHC2, position tables) requires a writable seekable memory writer: use `Vec<u8>` with explicit pos and "used" length. `ReportedSize` (used by `ReadPositionTable`) must exist on the reader trait.
- **Endianness**: use `u32::from_be_bytes`; no `_cmsAdjustEndianess32` needed. `_cmsQuickFloor` uses `halves[0]` little-endian low word; in Rust derive from `to_bits()` so it is endian-independent (equals the C little-endian build).
- **Threads/globals**: the statics (`_cmsTagTypePluginChunk`, etc.) disappear; the built-in tables are `const`/`static` immutable data; context-dependent state goes in `Context`. `lcms-core` has no `Mutex` need.
- No file I/O, time, threads or SIMD in this unit. `cmsSignalError` varargs formatting -> `alloc::format!`.
- Large static table `SupportedTags` is just rodata (about 66 entries x ~100 B).

## 6. Proposed port units

All in Rust module `lcms_core::types::mpe_vcgt_dict_registry` or split as below (proposed Rust module: `lcms_core::cmstypes` second half: files `types_mpe.rs`, `types_vcgt.rs`, `types_dict.rs`, `types_misc.rs`, `types_registry.rs`).

| unit | functions | complexity | est C loc | depends on |
|---|---|---|---|---|
| U1 `mpe_curves` | ReadSegmentedCurve, WriteSegmentedCurve, ReadMPECurve, WriteMPECurve, Type_MPEcurve_Read/Write, (ViewingConditions Dup/Free, GenericMPEdup/free trivial) | complex | 330 | cmsgamma port (`ToneCurve`, `cmsBuildSegmentedToneCurve`, `eval_float`), `read_f32` sanitizer, position-table helper (earlier unit), cmslut `Stage::alloc_tone_curves` |
| U2 `mpe_matrix_clut` | Type_MPEmatrix_Read/Write, Type_MPEclut_Read/Write | simple (but sanitizer + dim rules documented) | 190 | cmslut (`Stage::alloc_matrix`, `alloc_clut_float_granular`), U0 io helpers |
| U3 `mpe_dispatch` | SupportedMPEtypes, ReadMPEElem, Type_MPE_Read, Type_MPE_Write, Type_MPE_Dup/Free | complex | 200 | U1, U2, cmslut `Pipeline`, registry (U7) for plug-in MPE handlers, `write_alignment` |
| U4 `vcgt` | Type_vcgt_Read/Write/Dup/Free, `_cmsVCGTGAMMA` | complex | 220 | cmsgamma (`build_tabulated_16`, `build_parametric(5,..)`, `get_parametric_type`, `eval_float`), `quick_saturate_word` (cmsintrp/internal), `libm::pow`, s15Fixed16 io helpers |
| U5 `dictionary` | AllocElem..AllocArray, ReadOneElem/ReadOffsetArray, WriteOneElem/WriteOffsetArray, ReadOneWChar, mywcslen, WriteOneWChar, ReadOneMLUC, WriteOneMLUC, Type_Dictionary_Read/Write/Dup/Free | complex | 450 | cmsnamed `Dict` (prepend order, MLU dup), `Type_MLU_Read/Write` (earlier unit, phantom base convention), UTF-16 read/write helpers |
| U6 `cicp_mhc2` | Type_VideoSignal_*, SetIdentity, CloseEnough, IsIdentity, Type_MHC2_Free/Dup/Write/Read, WriteDoubles, ReadDoublesAt | simple | 220 | io helpers (s15Fixed16, u8, u32), `Mhc2`/`VideoSignal` structs from lcms2.h |
| U7 `type_registry` | SupportedTagTypes (36), `_cmsTagTypePluginChunk`, DupTagTypeList, `_cmsAlloc*Chunk`, `_cmsRegisterTagTypePlugin`, `_cmsRegisterMultiProcessElementPlugin`, `_cmsGetTagTypeHandler`, `GetHandler` use | simple | 150 | all `Type_*` handlers from both halves of the file, Context |
| U8 `tag_registry` | SupportedTags (66), `_cmsTagPluginChunk`, DupTagList, `_cmsAllocTagPluginChunk`, `_cmsRegisterTagPlugin`, `_cmsGetTagDescriptor`, `_cmsAvoidTypeCheckOnTags` | simple | 170 | Decide* functions (first-half unit), Context |

Dependency order: U0 (earlier-half helpers: io primitives, ReadPositionTable/WritePositionTable, Type_MLU) -> U1 -> U2 -> U3; U4, U5, U6 independent; U7 after U1-U6 and first-half handlers; U8 after Decide* functions.
Seeding hints for coders: U1/U3/U4/U5 to a Sonnet coder (quirks listed above are the main risk), U2/U6/U7/U8 to Haiku. U2 is technically mechanical but ought to be reviewed against 4.1/4.4.

## 7. Suggested differential tests

Harness: build C lcms2 (`cmsOpenProfileFromMem`, `cmsReadTag`, `cmsWriteTag`, `cmsSaveProfileToMem`) and Rust port; compare serialised bytes and in-memory structures.

1. **Round-trip byte equality**: build profiles in C with each of: `cvst` MPE (1..15 channels; segmented curves of types 6/7/8 plus sampled with 2..1000 points, multiple segments with breakpoints), `matf` (identity, random, with/without offsets), `clut` float (1..15 inputs, grids 2..17), full `dtob0..3/btod0..3` pipelines (curves->matrix->CLUT->curves), vcgt (table 256 x u16, formula, 1-byte table, Adobe 1576-byte quirk, nElems=1024), dictionary (0, 1, many entries; entries with Display names only, values only, both; null values; non-BMP / unpaired surrogate / embedded NUL strings), cicp, MHC2 (identity, near-identity within 1/65535, arbitrary matrix, 0/1/4096 entries). Read with Rust -> write with Rust -> compare bytes against C's write of the same tag (and C read -> Rust write, Rust read -> C write).
2. **Pipeline numeric equality**: for MPE profiles, evaluate (`cmsPipelineEvalFloat`) on a grid of 10^5 random + edge inputs in Rust and C, compare `f32` bit patterns. Specifically: sampled-curve segment whose implicit first point matters (check both `Table16` entries and float eval results; confirms the stale-Table16 quirk).
3. **Float sanitizer**: craft MPE/CLUT/curve tags containing NaN, +-Inf, subnormal (e.g. 0x00000001), -0.0, 1e20, 1.0000001e20, 1e22 and assert both implementations accept/reject identically.
4. **vcgt**: random (Gamma, Min, Max) s15Fixed16 triples incl. Gamma=0, Min>Max, negative; compare curve params and `Table16`, `cmsEvalToneCurveFloat` on 4097 samples; write path: compare the 256x3 table bytes for arbitrary curves and for parametric type 5 formula output; test values near `x.99999` and exactly `.5` boundaries on `_cmsQuickSaturateWord` (unit-test the function against C over ~10^7 random doubles and a sweep of exact k+0.5 +-1ulp, which exercises the magic-number floor).
5. **Fuzz / hostile input**: mutate valid tags (bit flips, truncation, huge Count in dict/sampled seg/position table, offsets beyond end/wrapping u32, dictionary Length not in {16,24,32}, odd string sizes, MPE ElementCount 51, input channels 0/16, CLUT dims byte 1/0/255, MHC2 CurveEntries 4097) and require Rust to return Err exactly when C returns NULL/FALSE (no panics, no OOM). Run under wasm32 as well to test allocation caps.
6. **Registry**: for every tag signature in `SupportedTags` (and random others) compare `_cmsGetTagDescriptor` fields (ElemCount, nSupportedTypes, SupportedTypes, which DecideType is non-NULL); for every type signature compare handler presence; plug-in shadowing (register a plug-in handler/descriptor for an existing signature -> newest wins; register NULL clears; context dup preserves order); `_cmsAvoidTypeCheckOnTags` with signature-0 plug-in.
7. **MHC2 io-position**: after `Type_MHC2_Write`, compare final `Tell()` and the resulting profile bytes of a tag that is followed by another tag (checks the position-not-restored behaviour/alignment in the caller).
8. **Dictionary order**: read a C-written dict with entries A,B,C; assert Rust enumeration order equals C's `cmsDictGetEntryList` walk, and write order matches after a read-write cycle (entries reversed per cycle).
