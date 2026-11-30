# Analysis: cmsio0 (src/cmsio0.c, 2318 lines)

## 1. Overview and role

`cmsio0.c` is the I/O + profile-container core of Little-CMS: (a) the `cmsIOHANDLER` abstraction with four backends (NULL/size-counting, memory, FILE*, stream), (b) the `_cmsICCPROFILE` struct (header fields + a fixed 100-slot tag directory), (c) ICC header read/write/validation, (d) the tag lifecycle (`cmsReadTag`, `cmsWriteTag`, raw read/write, link tags, delete), and (e) profile save (two-pass: NULL handler computes sizes/offsets, second pass writes) and close.

Everything else depends on it: `cmsio1.c` (profile-level helpers), `cmstypes.c` (tag type handlers get an `io`), `cmsvirt.c` (builds profiles via `cmsWriteTag`), `cmsplugin.c` (`_cmsRead*/_cmsWrite*` helpers use `io->Read/Write/Tell/Seek`). It calls into: `cmsplugin.c` (`_cmsReadUInt32Number`, `_cmsWriteUInt32Number`, `_cmsReadTypeBase`, `_cmsWriteTypeBase`, `_cmsWriteAlignment`, `_cmsAdjustEndianess32/64`, `_cmsDecode/EncodeDateTimeNumber`, `_cmsGetTime`, `_cmsDoubleTo15Fixed16`, `_cmsTagSignature2String`), `cmstypes.c` (`_cmsGetTagDescriptor`, `_cmsGetTagTypeHandler`, `_cmsAvoidTypeCheckOnTags`), `cmserr.c` (`_cmsMalloc*`, `cmsSignalError`, mutex), `cmswtpnt.c` (`cmsD50_XYZ`), `cmscnvrt/cmsplugin` (header plugin chunk, `_cmsContextGetClientChunk`).

Important structural fact: the tag list is a **slot array indexed by position**, with `TagPtrs[i]` being an opaque `void*` owned via a per-slot `cmsTagTypeHandler*` (FreePtr/DupPtr/ReadPtr/WritePtr). Deleted tags stay as slots with `TagNames[i]==0` (placeholder) so indices are stable.

## 2. Function inventory

Legend: S = static, E = exported (CMSEXPORT) or internal-linkage-extern (`_cms*`). "Simple"/"complex" per task rubric.

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| FILENULL, NULLRead | S | 8 | NULL IO read: advances Pointer by size*count, returns `count` | simple | u32 `size*count` can wrap in C (plain u32 multiply); use `wrapping_mul`. Returns count without touching Buffer |
| NULLSeek / NULLTell | S | 14 | set/get Pointer | simple | Seek never fails, no bounds |
| NULLWrite | S | 15 | overflow check, `Pointer+=size`, `UsedSpace=max(UsedSpace,Pointer)` | simple | Returns false if `size > u32::MAX - Pointer` |
| NULLClose | S | 8 | free | simple | Drop in Rust |
| cmsOpenIOhandlerFromNULL | E | 32 | ctor | simple | `NullIo::new()` |
| MemoryRead | S | 33 | bounds-checked read | simple | Checks: size==0\|\|count==0 -> return 0 *silently* (no error); `len/count != size` (overflow); Buffer NULL; `len > Size`; `Pointer > Size-len`. All errors -> signal error, return 0 |
| MemorySeek | S | 10 | `offset > Size` -> FALSE else set | simple | offset==Size allowed |
| MemoryTell | S | 7 | pointer | simple | |
| MemoryWrite | S | 28 | **truncating** write: if size > Size-Pointer, size is clamped (silent success); tracks UsedSpace | simple | Quirk: returns TRUE even if truncated (colord compat). Ptr==NULL -> error. Must replicate (affects `cmsSaveProfileToMem` w/ too-small buffer and `cmsReadRawTag` truncation) |
| MemoryClose | S | 17 | free block if owned | simple | |
| cmsOpenIOhandlerFromMem | E | 78 | 'r': copies buffer (ReportedSize=size); 'w': borrows buffer, ReportedSize=0 | simple | Rust: read mode -> `Vec<u8>`/Cow; write mode -> `&mut [u8]` or own `Vec` with fixed capacity (see sec. 3). Only first char of mode inspected |
| FileRead/Seek/Tell/Write/Close | S | 80 | stdio backends | simple | **lcms-std only** (not in lcms-core). FileRead: returns 0 + error if `fread != count`. FileWrite increments UsedSpace *before* fwrite |
| cmsOpenIOhandlerFromFile | E | 110 | mode parse ('r'/'w'/'e' flags), open, file length, 4GiB check (LARGE_FILE), PhysicalFile copy (cap 255) | simple | lcms-std. Error on dup mode char |
| cmsOpenIOhandlerFromStream | E | 40 | wraps FILE* | simple | lcms-std; map to `R: Read+Seek` / `W: Write` generic |
| cmsCloseIOhandler | E | 4 | calls Close | simple | |
| cmsGetProfileIOhandler | E | 7 | getter | simple | |
| cmsCreateProfilePlaceholder | E | 45 | zero-init profile; Version=0x02100000, CMM=CMS_lcms 'lcms', creator='lcms', platform=Macintosh ('APPL', Windows->Microsoft), DeviceClass=Display, Created=now (UTC), mutex | simple | Needs clock injection (no_std). Drop mutex. See sec. 5 |
| cmsGetProfileContextID | E | 6 | getter | simple | Context removed or becomes `&Context`/handle |
| cmsGetTagCount | E | 6 | count (-1 on NULL) | simple | |
| cmsGetTagSignature | E | 8 | name by index | simple | **Off-by-one in C**: `n > TagCount` (should be `>=`); n==TagCount returns TagNames[n] (a zero slot -> 0 since arrays zero-init, unless n==100 caught by MAX_TABLE_TAG check). Return 0 for n>=count is output-equivalent except stale slots after delete-then-shrink (never shrinks). Port as `>=` -> None |
| cmsGetTagOffsetAndSize | E | 11 | same off-by-one | simple | Same note; returns TRUE with zeros for n==TagCount |
| SearchOneTag | S | 12 | linear search over `TagNames[0..TagCount)` | simple | Matches deleted(0) slots if sig==0 -- callers never pass 0 |
| _cmsSearchTag | E(internal) | 27 | find, optionally follow `TagLinked` chain | simple | do/while; **no cycle protection** in C (link loop A->B->A is infinite). Port should add a depth bound (<= MAX_TABLE_TAG) returning -1 |
| _cmsDeleteTagByPos | S | 30 | free tag payload (raw: plain free; cooked: handler FreePtr) | simple | Rust: `Option<TagData>` set to None; Drop does the freeing. NOTE: does not clear TagTypeHandlers[i] |
| _cmsNewTag | S | 28 | find-or-append slot; errors if >= 100 tags | simple | Existing slot: deletes payload but does NOT reset `TagSaveAsRaw[i]`, `TagLinked`, sizes (callers handle) |
| cmsIsTag | E | 5 | exists (no links followed) | simple | |
| CompatibleTypes | S | 16 | descriptors equal in SupportedTypes list & ElemCount | simple | Takes `Option<&TagDescriptor>` |
| _validatedVersion | S | 17 | BCD clamp on raw big-endian bytes | **complex** (small but byte-order trap) | See sec. 4 |
| validDeviceClass | S | 22 | enum whitelist (0 allowed) | simple | |
| SupportedICCVersion | S | 8 | 0x04400000 or header-plugin value | simple | Plugin -> trait `HeaderPlugin { fn icc_version(&self) }` held in context |
| ReadHeaderPlugin / WriteHeaderPlugin | S | 36 | call optional plugin with Tell/Seek restore | simple | Trait object `dyn HeaderPlugin` |
| _cmsReadHeader | E(internal) | 135 | read 128-byte header, validate magic/version/class, clamp size, read tag dir w/ sanity, build links, dup check | **complex** | Sanity logic + link detection + silent-skip semantics (sec. 4) |
| _cmsWriteHeader | E(internal) | 80 | serialize 128-byte header + tag directory (skips zero-name slots, counts true count) | simple-ish (**complex** due to byte layout) | Fixed-size struct serialization; illuminant D50 fixed-point |
| ~25 header getters/setters (`cmsGetHeaderCMM`, `_cmsSetHeaderCMM`, RenderingIntent, Flags, Manufacturer, Creator, Model, Attributes, ProfileID, CreationDateTime, PCS, ColorSpace, DeviceClass, EncodedICCversion) | E | 140 | trivial accessors | simple | `cmsGetHeaderCreationDateTime` always TRUE. Attributes is u64 stored host-order |
| BaseToBase | S | 18 | digit-wise base re-interpretation (decimal<->hex BCD) | **complex** (numerically subtle) | see sec. 4 |
| cmsSetProfileVersion / cmsGetProfileVersion | E | 16 | f64 version <-> 0xMMmm0000 | **complex** | floor(V*100+0.5); /100.0 |
| cmsOpenProfileFromIOhandlerTHR / ...2THR | E | 45 | placeholder + attach IO + read header (or mark IsWrite) | simple | `IsWrite` set only in 2THR when write==TRUE |
| cmsOpenProfileFromFile(THR) | E | 35 | note: `'W'` or `'w'` (first char) -> write mode | simple | lcms-std. In write mode the profile is saved to `PhysicalFile` on close |
| cmsOpenProfileFromStream(THR) | E | 35 | note: only lowercase `'w'` | simple | lcms-std |
| cmsOpenProfileFromMem(THR) | E | 30 | copy mem, read header | simple | core. This is the main WASM entry |
| _cmsSetProfileUserData / _cmsGetProfileUserData | E | 25 | void* + free callback | simple | Becomes `Option<Box<dyn Any + Send>>` (Drop replaces FreeUsrData). Note: Set frees prior data via old callback |
| SaveTags | S | 120 | write each tag payload, record offset/size, 4-byte align; copy untouched tags from original IO | **complex** | See sec. 4 (state aliasing with Keep copy) |
| SetLinks | S | 20 | copy offset/size of link target into linking slot | simple | |
| cmsSaveProfileToIOhandler | E | 55 | two-pass save with struct snapshot/restore | **complex** | `Keep` memmove of whole struct (shallow) - ownership puzzle in Rust |
| cmsSaveProfileToFile | E | 15 | file save; `remove()` on failure | simple | lcms-std |
| cmsSaveProfileToStream | E | 12 | | simple | lcms-std |
| cmsSaveProfileToMem | E | 25 | NULL ptr -> size query; else write into fixed buffer | simple | Core: return `Vec<u8>` of size computed in pass 1; keep C-style `(buf,&mut needed)` only if API needs it |
| freeOneTag | S | 18 | free payload through handler, or raw free if no handler | simple | |
| cmsCloseProfile | E | 33 | if IsWrite save to PhysicalFile, free tags, close IO, free user data | simple | Rust: `Drop` + explicit `close() -> Result` for the write-mode save (std only) |
| IsTypeSupported | S | 14 | membership test limited to MAX_TYPES_IN_LCMS_PLUGIN (20) entries | simple | |
| cmsReadTag | E | 143 | cached/lazy tag decode through type handler with checks | **complex** | Returns borrowed pointer into profile; see sec. 3 |
| _cmsGetTagTrueType | E(internal) | 17 | handler signature for a tag | simple | |
| cmsWriteTag | E | 115 | deep-copy (DupPtr) a user tag into slot; picks type by version/DecideType; delete when data==NULL | **complex** | Order of side effects on failure paths matters |
| cmsReadRawTag | E | 122 | raw bytes: from file, from raw slot, or by serializing cooked tag to memory | **complex** | Several lock/unlock paths; return-value semantics |
| cmsWriteRawTag | E | 30 | store raw copy, mark SaveAsRaw | simple | |
| cmsLinkTag | E | 25 | new slot with TagLinked=dest | simple | Does not validate dest exists |
| cmsTagLinkedTo | E | 10 | getter | simple | |

Total: ~85 functions (about 45 file-scope exported entry points, ~20 statics, remainder trivial header accessors). `CMSEXPORT` count ~ 65.

## 3. Data structures and Rust mapping

### 3.1 `cmsIOHANDLER` (defined in lcms2.h, `struct _cms_io_handler`)
Fields: `void* stream; cmsContext ContextID; cmsUInt32Number UsedSpace; cmsUInt32Number ReportedSize; char PhysicalFile[256]; Read/Seek/Close/Tell/Write` function pointers.

Rust: a trait plus concrete types.
```rust
pub trait IoHandler {
    fn read(&mut self, buf: &mut [u8]) -> bool;          // exact read, C semantic: element count 1
    fn seek(&mut self, offset: u32) -> bool;
    fn tell(&self) -> u32;
    fn write(&mut self, data: &[u8]) -> bool;
    fn used_space(&self) -> u32;
    fn reported_size(&self) -> u32;
    fn physical_file(&self) -> Option<&str> { None }     // std only
}
```
- Concrete in lcms-core: `NullIo { pointer:u32, used:u32 }`, `MemReadIo { data: Vec<u8>, ptr }`, `MemWriteIo<'a> { buf: &'a mut [u8], ptr, used }` (or an owned `Vec<u8>` with fixed `capacity` that preserves truncating semantics).
- lcms-std: `FileIo` (std::fs::File or generic `R: Read+Seek`/`W: Write`), `PhysicalFile` path.
- Callers (cmsplugin helpers, type handlers) call `read(buf)` with count=1 mostly; the C `Read(io, buf, size, count)` signature with element count is only used with `count=1` in this file except `cmsReadRawTag` (`Read(io,data,1,TagSize)`) and `_cmsRead*` helpers elsewhere. Provide `read_exact`-style; keep `read_elems(size,count)` only if other units need it. NullIo read must "succeed" without writing.
- `ReadHeaderPlugin` hands the plugin `&mut dyn IoHandler`.
- Dynamic dispatch: the profile owns `Option<Box<dyn IoHandler>>`. `SaveTags` needs simultaneous access to the *original* IO (read) and the *target* IO (write): borrow-check friendly design = take original IO out of the profile (`Option::take`) during save and put it back, or pass `&mut dyn IoHandler` args explicitly.

### 3.2 `_cmsICCPROFILE`
Header scalars map 1:1 to a plain struct (`cmm, version, device_class, color_space, pcs, rendering_intent, platform, flags, manufacturer, model, attributes: u64, creator, profile_id: [u8;16], created: DateTime`). Use `#[repr(u32)]`-free newtypes or enums with an `Unknown(u32)` variant for signatures (header values read from file can be any u32; `validDeviceClass` only constrains DeviceClass; ColorSpace/PCS/platform are unchecked, so keep them as u32 newtypes).

Tag directory: C has 7 parallel arrays of length 100. Rust: `Vec<TagSlot>` with `len <= MAX_TABLE_TAG (100)`:
```rust
struct TagSlot {
    name: u32,                  // 0 == deleted placeholder
    linked: u32,                // 0 == not linked
    size: u32, offset: u32,
    save_as_raw: bool,
    data: Option<TagData>,
    handler: Option<TypeHandlerId>, // &'static / Arc<dyn TagTypeHandler>
}
enum TagData { Raw(Vec<u8>), Cooked(Box<dyn Any>) }   // replaces void* TagPtrs + SaveAsRaw
```
`TagData` enum replaces the dual interpretation of `TagPtrs[i]` governed by `TagSaveAsRaw[i]`. `Cooked` payload type: preferably an enum `TagValue` defined in the cmstypes unit (closed set of ICC types + `Plugin(Box<dyn Any>)`), so `cmsReadTag` can return `Result<&TagValue>`. Type handlers: `trait TagTypeHandler { fn signature(&self)->u32; fn read(&self, io, size)->Option<(TagValue, elem_count)>; fn write(&self, io, &TagValue, n)->bool; fn dup(...)->Option<TagValue>; }` (FreePtr/DupPtr -> Drop/Clone). Replace the "LocalTypeHandler copy with ContextID/ICCVersion" with passing `(ctx, icc_version)` as arguments.

`cmsReadTag` lifetime: C returns an interior pointer valid until the tag is overwritten/freed or profile closed. Rust: `fn read_tag(&mut self, sig) -> Option<&TagValue>` (needs `&mut self` for lazy decode + cache). That makes the **cmsReadRawTag -> cmsReadTag recursion** (which releases/re-takes the lock) require splitting into an internal `fn ensure_tag_loaded(&mut self, idx)` then reborrow immutably.

Mutex/`UsrMutex`: removed. `UsrData`/`FreeUsrData`: `Option<Box<dyn Any>>`.

Errors: `cmsSignalError(...)` -> `Result<_, LcmsError>` with the same codes (`cmsERROR_READ/WRITE/RANGE/FILE/BAD_SIGNATURE/UNKNOWN_EXTENSION/CORRUPTION_DETECTED/ALREADY_DEFINED/INTERNAL`). Important: several C functions signal an error but **continue / return success** (e.g. corruptedTagPos in `_cmsReadHeader`: logs `cmsERROR_CORRUPTION_DETECTED` and returns TRUE; truncating memory write). Port needs a non-fatal "warning/log" channel in addition to `Err`. Many "return NULL with no error signal" paths become `Ok(None)`/`None`.

C-compat return conventions (e.g. `cmsReadRawTag` returns 0 on error, `cmsSaveProfileToIOhandler` returns 0 on error) can become `Result<u32>` / `Option`, but differential tests should map `Err -> 0`.

## 4. Numeric fidelity / bit-exactness notes

No interpolation/float pipelines here; fidelity concerns are byte layouts, endianness, fixed-point constants, BCD arithmetic and size bookkeeping.

### 4.1 Header layout (cmsICCHeader, 128 bytes, big endian)
size, cmmId, version, deviceClass, colorSpace, pcs, date(12 bytes: 6 x u16), magic='acsp', platform, flags, manufacturer, model, attributes(u64), renderingIntent, illuminant (3 x s15.16), creator, profileID(16), reserved(28). Tag directory entry = 12 bytes (sig, offset, size). Rust should serialize explicitly with `to_be_bytes` (no `repr(C)` transmute). Reserved bytes are zeroed.

`attributes` is a u64 byte-swapped via `_cmsAdjustEndianess64`; on the wire it is the 8 big-endian bytes (high word first). Use `u64::from_be_bytes`.

### 4.2 `_validatedVersion` — operates on raw (not yet swapped) bytes
```c
cmsUInt8Number* pByte = (cmsUInt8Number*) &DWord;
if (*pByte > 0x09) *pByte = (cmsUInt8Number) 0x09;
temp1 = (cmsUInt8Number) (*(pByte+1) & 0xf0);
temp2 = (cmsUInt8Number) (*(pByte+1) & 0x0f);
if (temp1 > 0x90U) temp1 = 0x90U;
if (temp2 > 0x09U) temp2 = 0x09U;
*(pByte+1) = (cmsUInt8Number)(temp1 | temp2);
*(pByte+2) = 0; *(pByte+3) = 0;
```
Call site: `Icc->Version = _cmsAdjustEndianess32(_validatedVersion(Header.version));`. Byte 0 in memory = first file byte (major). Rust: take `[u8;4]` straight from the file, clamp bytes 0/1, zero 2/3, then `u32::from_be_bytes`. Do NOT do this on an already-swapped u32 (the C code is correct only because it works on in-memory file order on a *little-endian* host; on big-endian hosts C would be wrong - Rust follows the LE/file-order behavior). Result: e.g. file 0x04200000 -> 0x04200000; 0x0A 0xFF .. -> 0x09 0x9F... wait: byte1 0xFF -> temp1 0xF0->0x90, temp2 0x0F->0x09 -> 0x99.

### 4.3 Version gating
```c
if (Icc->Version > SupportedICCVersion(Icc->ContextID)) -> error   // default 0x04400000
```
Same check at `_cmsWriteHeader`. Note `cmsSetEncodedICCversion` writes any u32; the write check then fires.

### 4.4 BaseToBase / profile version (f64)
```c
for (len=0; in > 0 && len < 100; len++) { Buff[len] = (char)(in % BaseIn); in /= BaseIn; }
for (i=len-1, out=0; i >= 0; --i) out = out * BaseOut + Buff[i];
...
Icc->Version = BaseToBase((cmsUInt32Number) floor(Version * 100.0 + 0.5), 10, 16) << 16;
...
cmsUInt32Number n = Icc->Version >> 16;
return BaseToBase(n, 16, 10) / 100.0;
```
- Arithmetic is u32 with wraparound (`out*BaseOut+digit`): use `wrapping_mul/wrapping_add`. `<<16` wraps (discarding bits >= 32).
- `(cmsUInt32Number) floor(...)` of negative/NaN/huge is UB in C; Rust `as u32` saturates (0 for negative/NaN). Tests should avoid out-of-range input; document.
- `Buff` is `char` (signed on some platforms) but values < 16 so fine.
- Examples: 4.2 -> floor(420.5)=420 -> digits 4,2,0 -> 0x420 -> 0x04200000. 2.1 -> 0x02100000. Get: 0x04200000 -> n=0x420 -> digits 4,2,0 -> decimal 420 -> 4.2 (420/100.0 -> exact same double as C `420/100.0`).
- If hex nibble > 9 (n=0x0A00) the get path yields `10*100+...` "decimal" > 9 digit - replicate via same algorithm, not via BCD shortcuts.
- `SaveTags` / `cmsWriteTag` use `cmsGetProfileVersion` as `cmsFloat64Number` passed to `DecideType(Version, data)`; descriptors compare e.g. `Version < 4.0`. Keep f64.

### 4.5 D50 illuminant fixed point
```c
Header.illuminant.X = (cmsS15Fixed16Number) _cmsAdjustEndianess32((cmsUInt32Number) _cmsDoubleTo15Fixed16(cmsD50_XYZ()->X));
// _cmsDoubleTo15Fixed16(v) = (cmsS15Fixed16Number) floor((v)*65536.0 + 0.5)
// cmsD50X 0.9642  cmsD50Y 1.0  cmsD50Z 0.8249
```
Results: X = 0x0000F6D6, Y = 0x00010000, Z = 0x0000D32D. Port may hardcode via the same expression (`(v*65536.0+0.5).floor() as i32`) to stay in sync with the shared `_cmsDoubleTo15Fixed16` of cmsplugin; do not use `round()` (differs for halves).

### 4.6 Tag directory sanity (bit-exact decisions)
```c
if (Tag.size == 0 || Tag.offset == 0) continue;           // silently skipped, not flagged
if (Tag.offset + Tag.size > HeaderSize || Tag.offset + Tag.size < Tag.offset) { corruptedTagPos = TRUE; continue; }
...
HeaderSize = Header.size (BE);  if (HeaderSize >= ReportedSize) HeaderSize = ReportedSize;   // i.e. min()
```
u32 wraparound on `offset+size` is intentionally detected via the second clause; Rust must use `wrapping_add` (or `checked_add` -> treated as corrupt) and the `>` comparison against the *clamped* HeaderSize. TagCount > 100 -> hard error. Duplicate sig check -> hard error (O(n^2)). Link detection: for each earlier slot j with identical (offset,size) and `CompatibleTypes(desc(j), desc(new))`, `TagLinked[new] = TagNames[j]` — **last matching j wins**, and loop does not break. Skipped entries (`continue`) do not consume a slot, so on-disk directory index != in-memory index.

`Tag.offset` is also not alignment-checked; no check that tag data does not overlap header/directory.

### 4.7 Save: two-pass offset/size bookkeeping
```c
Icc->TagOffsets[i] = Begin = io->UsedSpace;      // UsedSpace of the *current* handler (NULL in pass 1 / target in pass 2)
...
Icc->TagSizes[i] = (io->UsedSpace - Begin);       // size EXCLUDES alignment padding
if (!_cmsWriteAlignment(io)) return FALSE;       // pad with zeros up to next 4-byte boundary (_cmsALIGNLONG)
```
- Header+tag directory write always precedes SaveTags; directory size = 128 + 4 + 12*Count, where Count counts non-zero-name slots **including linked slots and slots whose payload is missing/unsupported**. In pass 2 `_cmsWriteHeader` writes the directory with offsets/sizes left in `Icc` by pass 1 (then `SetLinks`) — so pass 1 and pass 2 must produce identical sizes (deterministic handlers, same version). Then SaveTags rewrites `TagOffsets/TagSizes` (identical values). Header `size` field = pass-1 `UsedSpace` (includes final alignment padding because alignment writes advance UsedSpace).
- `SetLinks` is only called before pass 2 header write; linked slot `i` takes offset/size from the *target* slot's pass-1 values (target found via `_cmsSearchTag(lnk, FALSE)`; if target missing, left as 0).
- Skipped tags (`TagDescriptor == NULL` or `TypeHandler == NULL` -> `continue`) leave a directory entry with stale offset/size (the offset was assigned = UsedSpace and TagSizes stays old). Replicate: offset set before the `continue`, size not updated.
- Copy-from-original path uses `FileOrig->TagOffsets[i]/TagSizes[i]` where `FileOrig` is `Keep`, the pre-save snapshot (so original file offsets), and gates on `Icc->TagOffsets[i]` which was **just overwritten with `Begin`** (nonzero except when Begin==0). It reads size bytes and writes them verbatim, sets `TagSizes[i] = io->UsedSpace - Begin`. If `Data==NULL` and `FileOrig==NULL`-ish conditions fail, nothing is written but the slot continues. `FileOrig->IOhandler` is the profile's original reader (the profile's `IOhandler` field is temporarily replaced during save).
- After save: `memmove(Icc,&Keep,sizeof)` restores *all* fields (TagOffsets/TagSizes revert to pre-save values! and TagPtrs etc.), so saving does not mutate the profile (except stuff the handlers cache). A Rust port should do a field-level save/restore of `{io, offsets, sizes}` only (the rest is not mutated) — beware that `Keep` is a *shallow* bit copy, so ownership of tag payloads remains with `Icc`.
- Failure return: 0 means error (UsedSpace never 0 for valid profile). `cmsCloseIOhandler(PrevIO)` failing sets `UsedSpace = 0`.

### 4.8 Memory IO truncation / overflow
`MemoryWrite` clamps `size` to remaining capacity and still returns TRUE; `UsedSpace` is updated with the clamped pointer. So `cmsSaveProfileToMem` into a too-small buffer returns TRUE with truncated bytes (header `size` field still pass-1 full size). Pass-1 (`NULL` IO) `Write` fails if `Pointer + size` would overflow u32.
`MemoryRead` overflow check `(len / count) != size` after u32 multiply. Rust: `size.checked_mul(count)`.

### 4.9 Tag reads: checks and order
Order in `cmsReadTag` determines which error is produced; keep it: search w/ link-follow -> cached? (handler non-null, BaseType != 0, descriptor + `IsTypeSupported` unless `avoidCheck`, reject raw) -> `TagSize < 8` fail -> io NULL (built-in profile, "Corrupted built-in profile") -> Seek -> descriptor (unless avoidCheck) -> `_cmsReadTypeBase` (8 bytes: sig + 4 reserved) -> type allowed -> handler -> `ReadPtr(io,&ElemCount,TagSize-8)` -> `ElemCount < TagDescriptor->ElemCount` check. On *any* failure the slot payload is freed (`freeOneTag`) and `TagPtrs[n]=NULL`, **but `TagTypeHandlers[n]` was already set** at that point (stays set).
Note TagSize is the size of the *link target* slot `n` since `_cmsSearchTag(...,TRUE)` returns the final index.

### 4.10 Misc semantics to preserve
- `cmsWriteTag(data==NULL)`: delete = free payload + `TagNames[i]=0` (slot stays); returns FALSE if absent. Deleted slots are not reused by `_cmsNewTag` (search never matches 0 as target... but a later `cmsWriteTag(sig)` appends a new slot, so TagCount can only grow, hitting limit 100).
- `cmsWriteTag` order: `_cmsNewTag` (may delete old payload) happens *before* validation; on subsequent failure the slot has old payload deleted but `TagNames[i]` may still hold the old sig with `TagPtrs[i]==NULL` (partial state). On the DupPtr failure path the slot has name set but `TagPtrs==NULL`. Replicate (or consciously normalize and document) since differential tests may compare tag counts.
- `cmsWriteTag` with `TagSaveAsRaw[i]` already true -> error `ALREADY_DEFINED`.
- `cmsReadRawTag(data!=NULL && BufferSize==0)` -> 0. For unread tags: reads `min(BufferSize,TagSize)` bytes straight from IO; return value = bytes. `data==NULL` -> returns full stored `TagSizes[i]`. For cooked tags: serializes type base + payload to a NULL IO (size) or memory IO (copy); returns `MemIO->Tell` (size incl. 8-byte base, excludes alignment; memory IO truncates silently).
- `cmsReadRawTag` raw path uses `Icc->TagPtrs[i]==NULL` check *after* link-follow index. `cmsWriteRawTag` follows no links; copies `Size` bytes (`_cmsDupMem`; size 0 -> NULL? `_cmsDupMem(...,0)` returns NULL in cmserr when size==0/ptr NULL -> returns FALSE and clears name. Check cmserr unit).
- `cmsCloseProfile` in write-mode: **saves to `IOhandler->PhysicalFile`**, so profiles opened with `cmsOpenProfileFromIOhandler2THR(...,write=TRUE)` have empty PhysicalFile and attempt save to "" (fails, returns FALSE); `cmsSaveProfileToFile` also deletes the file on failure.
- Default `platform`: `cmsSigMacintosh` ('APPL', 0x4150504C) on non-Windows (C reference build on mac/linux) - hardcode this on wasm.
- `cmsGetTagSignature`/`OffsetAndSize` off-by-one (sec. 2) is observable only when `n == TagCount`: C returns `0`/TRUE(0,0)... for `OffsetAndSize` TRUE vs a clean port returning FALSE. Differential-test or document as intentional deviation.

## 5. wasm32 / no_std concerns

- **Allocation**: all `_cmsMalloc/_cmsFree/_cmsDupMem` -> `Vec`/`Box`; failure paths for OOM vanish. `size*` allocs in `cmsOpenIOhandlerFromMem('r')` (`Vec::with_capacity` from untrusted `size` is fine since the caller already holds `&[u8]`).
- **File I/O** (`FILE*`, `fopen/fseeko/ftello/fread/fwrite/remove`, `CMS_LARGE_FILE_SUPPORT`, `cmsfilelength`, `PhysicalFile`, `cmsOpenProfileFromFile*`, `cmsOpenProfileFromStream*`, `cmsSaveProfileToFile/Stream`, write-mode close-time save): move all to **lcms-std**; lcms-core exposes the `IoHandler` trait and the memory/NULL handlers only. In lcms-core, `cmsOpenProfileFromIOhandler2THR(write=true)` keeps `IsWrite` but the close-time save requires a std hook (put under a trait method `IoHandler::physical_file()`/a `ProfileCloseHook` or drop implicit save-on-drop in core and expose explicit `save_to_*`).
- **Time**: `_cmsGetTime` (`time()`, `gmtime_r`) is unavailable on wasm32-unknown-unknown / no_std. Provide a `Clock` trait or a `Context::with_clock`; lcms-wasm injects `js_sys::Date`. A deterministic fallback (epoch or caller-provided `Created`) needed for tests; differential tests must set `Created` explicitly since the C value is wall-clock. `struct tm` -> own `DateTime { sec,min,hour,mday,mon(0-11),year(since 1900),.. }` to keep `_cmsEncode/DecodeDateTimeNumber` semantics (offsets: `tm_year` since 1900, `tm_mon` 0-based) from cmsplugin.
- **Threads/mutex**: `UsrMutex`, `_cmsLockMutex` calls removed. `cmsReadTag` lazy-caching mutates the profile, so concurrency becomes `&mut self` (or interior `OnceCell` per slot if shared `&Profile` readers are needed e.g. rayon in lcms-std: prefer `once_cell::sync::OnceCell<TagData>` for reads so `read_tag(&self)` works; not available in pure no_std w/o `once_cell`/`spin` - pick `core::cell::OnceCell` (single-thread) in core, and wrap in Mutex in lcms-std).
- **Context/plugin chunks**: `_cmsContextGetClientChunk(HeaderPlugin)`, `_cmsAvoidTypeCheckOnTags`, `_cmsGetTagDescriptor/_cmsGetTagTypeHandler` (tag plugin tables) -> methods on a `Context`/`Registry` object passed or stored (`Arc<Context>`); `cmsContext ContextID` (void*) is replaced by that.
- **Endianness/alignment**: wasm32 is little endian; C code uses struct overlay (`io->Read(io,&Header,sizeof)`) - in Rust parse from `[u8;128]`. `_cmsAdjustEndianess32/64` become `from_be_bytes`. `sizeof(cmsICCHeader)==128` and `sizeof(cmsTagEntry)==12` are assumed.
- **Libc**: `strncpy`, `memmove`, `memset`, `floor` (libm). `f64::floor` is **not** in `core` on stable no_std (needs `libm` crate or `core::f64::math`/`std`). Needed in `cmsSetProfileVersion` and the D50 constant (the latter can be a `const`). Use `libm::floor` (exact IEEE, bit-identical).
- **Variadic printf-style errors**: `cmsSignalError` formatting -> `core::fmt` in error enum payloads. `%x` of Icc->TagNames prints raw u32; fine.
- `usize` is 32 bits on wasm32: all offsets/sizes are u32 in the format already; use `usize::try_from` on tag sizes before slicing; reject sizes > isize::MAX.
- Pointer-size sensitive: `MemoryRead` `len > ResData->Size` uses u32; same arithmetic in Rust on u32/`usize` identical on wasm32 but **not** on 64-bit native tests - keep explicit u32 arithmetic with checked ops to behave identically on both.

## 6. Proposed port units

| Unit | Functions | Cx | est C LOC | Depends on |
|---|---|---|---|---|
| **cmsio0_a_iohandlers** | `IoHandler` trait, NULL handler (NULLRead/Seek/Tell/Write/Close, `cmsOpenIOhandlerFromNULL`), memory handler (MemoryRead/Seek/Tell/Write/Close, `cmsOpenIOhandlerFromMem`), `cmsCloseIOhandler` | simple | 260 | error type |
| **cmsio0_b_stdio (lcms-std)** | FileRead/Seek/Tell/Write/Close, `cmsOpenIOhandlerFromFile`, `cmsOpenIOhandlerFromStream`, std save/open file+stream wrappers, `cmsSaveProfileToFile/Stream`, write-mode close hook | simple | 280 | a, g |
| **cmsio0_c_profile_struct** | `_cmsICCPROFILE` -> `Profile` struct, `TagSlot`, `cmsCreateProfilePlaceholder` (with Clock), user data, all header getters/setters, `cmsGetProfileContextID`, `cmsGetTagCount/Signature/OffsetAndSize`, `cmsGetHeaderCreationDateTime`, `cmsGetProfileIOhandler` | simple | 300 | a, plugin types (cmstypes/cmsplugin units) |
| **cmsio0_d_version** | `BaseToBase`, `cmsSet/GetProfileVersion`, `_validatedVersion`, `validDeviceClass`, `SupportedICCVersion`, header-plugin trait + Read/WriteHeaderPlugin | complex | 140 | c |
| **cmsio0_e_header_rw** | `_cmsReadHeader` (header parse, tag dir sanity, link detection, dup check), `_cmsWriteHeader`, `CompatibleTypes`, 128-byte header & 12-byte dir (de)serialization, `cmsOpenProfileFromMem(THR)`, `cmsOpenProfileFromIOhandler(2)THR` | complex | 330 | a, c, d, tag descriptor lookup (cmstypes), cmsplugin read/write u32 helpers, date encode/decode |
| **cmsio0_f_tag_dir** | `SearchOneTag`, `_cmsSearchTag` (w/ cycle guard), `_cmsDeleteTagByPos`, `_cmsNewTag`, `cmsIsTag`, `freeOneTag`, `IsTypeSupported`, `cmsLinkTag`, `cmsTagLinkedTo`, `cmsWriteRawTag`, `_cmsGetTagTrueType` | simple | 230 | c |
| **cmsio0_g_save** | `SaveTags`, `SetLinks`, `cmsSaveProfileToIOhandler`, `cmsSaveProfileToMem`, `cmsCloseProfile` (core part) | complex | 360 | a, c, e (`_cmsWriteHeader`), f, type handlers, `_cmsWriteAlignment` |
| **cmsio0_h_tag_rw** | `cmsReadTag`, `cmsWriteTag`, `cmsReadRawTag` | complex | 380 | a, c, f, g (serialize via NullIo/MemIo), type handlers/descriptors |

Coding order: a -> c -> d -> f -> e -> g -> h, b (std) after a+g. The type-handler/descriptor registry (cmstypes.c) must exist (at least trait definitions) before e/g/h compile; stub it with the trait definitions agreed in the cmstypes analysis unit.

## 7. Suggested differential tests

Build harness: link the C lib and the Rust crate; compare outputs byte-for-byte. Fix `Created` (use `cmsSetHeaderCreationDateTime`-equivalent injection or overwrite bytes 24..36 of the output) because C reads wall-clock.

1. **NULL IO**: random sequences of `Write(size)`, `Seek(off)`, `Read(size,count)`, `Tell`; compare return values, `Tell`, `UsedSpace`; include `Pointer+size` near 0xFFFFFFFF.
2. **Memory IO read**: random (size,count) pairs including overflow products (`0x10000 x 0x10000`), exact-boundary reads, seek to Size and Size+1, zero-size.
3. **Memory IO write**: write beyond capacity -> verify truncated bytes, return TRUE, `UsedSpace`; zero-size writes; repeated seek-back overwrites.
4. **`_validatedVersion`/header version**: exhaustive over the 2 meaningful bytes (65536 combos x a few reserved-byte patterns), compare `cmsGetEncodedICCversion` after `cmsOpenProfileFromMem`.
5. **`cmsSetProfileVersion`/`cmsGetProfileVersion`**: sweep 0.00..99.99 step 0.01 plus values like 4.2, 2.1, 4.3, 2.4 and boundaries (0.005, 4.195, 9.999, 99.995); compare encoded u32 and returned f64 bit patterns; also round trips of arbitrary u32 `Version` through Get.
6. **Header parse fuzz**: corpus of real ICC profiles in `testbed/` + mutated headers (bad magic, version > 4.4, bad class, size field < real, size > real, tagcount 0/100/101/0xFFFFFFFF, duplicate sigs, offset+size overflow, offset=0/size=0 entries, zero length file, 127-byte file). Compare: open success/failure, `cmsGetTagCount`, each `cmsGetTagSignature/OffsetAndSize`, `cmsTagLinkedTo`, all header getters, ProfileID, and the list/order of emitted error codes (`cmsERROR_*`) via error log.
7. **Link detection**: handcrafted profiles with 2, 3 and 4 tags sharing (offset,size) with compatible / incompatible descriptors (e.g. rXYZ/gXYZ/bXYZ sharing; `cmsSigMediaWhitePointTag` vs `luminance`); confirm "last match wins" TagLinked.
8. **Save round-trip**: for every built-in virtual profile (sRGB, Lab2/4, XYZ, Gray, linearRGB, NULL, ink-limiting, bchsw, Lab abstract) and every testbed profile: `cmsSaveProfileToMem` size query, then data; compare full bytes (after normalizing date). Also open->save unmodified (raw-copy path), open->read tag->save, open->`cmsWriteTag` replace->save, delete tag (`cmsWriteTag(sig,NULL)`) -> save, `cmsLinkTag` -> save, `cmsWriteRawTag` -> save, mix v2/v4 via `cmsSetProfileVersion` to exercise `DecideType`.
9. **Save into short buffer**: `BytesNeeded` smaller than real; compare truncated output, TRUE return, and header size field.
10. **cmsReadTag semantics**: for each tag in each corpus profile, compare returned data (via a canonical dump by the tag type unit) and error codes; plus corrupted tags (TagSize<8, wrong type base, type not allowed for tag, ElemCount too low), repeated reads (cache), read after link, read raw-saved tag (must fail), `cmsReadTag` of unsupported sig.
11. **cmsReadRawTag**: data==NULL size query vs buffer read; BufferSize smaller than tag; BufferSize==0 with data; raw slot path; cooked slot (serialized size incl. type base); compare returned counts and bytes.
12. **Tag limit**: add 100 distinct tags (use plugin-supported or raw tags) then a 101st -> error; delete + re-add to show TagCount growth; `cmsGetTagSignature(n)` for n in {count-1,count,count+1,99,100}.
13. **Link loop robustness (Rust-only)**: `cmsLinkTag(A,B); cmsLinkTag(B,A)` then `cmsReadTag(A)` — C hangs; Rust must return None. Mark as expected-divergence test.
14. **Property**: for random profile mutations, `save(open(save(p))) == save(p)` in both implementations.
