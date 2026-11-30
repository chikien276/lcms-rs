# Porting spec: cmsnamed (src/cmsnamed.c, 1211 lines)

Proposed Rust module: `lcms_core::named` (submodules `mlu`, `mlu_codec`, `namedcolor`, `pseq`, `dict`).

## 1. Overview and role

cmsnamed.c holds four small "container" objects used mainly by the ICC tag layer (cmstypes/cmsio1), the MPE/stage layer (cmslut) and the transform layer (cmsxform):

1. **MLU** (multi-localized unicode): a list of (language, country) -> wide string, backed by a byte pool. Used by every text tag (desc, cprt, dmnd, dmdd, ...), by profile sequence descriptors and dictionary display names.
2. **Named color list** (`cmsNAMEDCOLORLIST`): array of (Name[256], PCS[3], DeviceColorant[16]) plus Prefix/Suffix. Used by `ncl2` tag, named-color profiles, and by the pipeline as a special first stage (`cmsSigNamedColorElemType`) that maps an index (float 0..1) to PCS or device colorant values.
3. **Profile sequence description** (`cmsSEQ`): fixed-size array of descriptors (mfg, model, attributes, technology, ProfileID, 3 MLUs). Used by `pseq`/`psid` tags and by cmsio1/cmscnvrt when building device links.
4. **Dictionary** (`cmsHANDLE` -> `_cmsDICT`): singly linked list of (Name, Value, DisplayName MLU, DisplayValue MLU). Used by `meta` (dictType) tag.

No numerics beyond two tiny float conversions (section 4). The hard parts are *behavioural quirks* (UTF-8 codec, buffer-clipping return values, list prepend order, 64K cap) that must be reproduced for differential equality.

Everything allocates through `_cmsMalloc*`/`_cmsRealloc`; in Rust this vanishes (Vec). All "return NULL / FALSE on alloc failure" paths vanish, except the *logical* limits listed below.

## 2. Function inventory (46 functions: 30 exported, 16 static)

| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| cmsMLUalloc | exported | 26 | new empty MLU, `nItems<=0 -> 2` | simple | `Mlu::new(n)`; capacity hint only, no observable effect |
| GrowMLUpool | static | 25 | double pool (start 256) | simple | drop (Vec) |
| GrowMLUtable | static | 25 | double entry table, overflow checks | simple | drop (Vec) |
| SearchMLUEntry | static | 17 | find entry by exact (lang,country) | simple | linear scan, `Option<usize>` |
| AddMLUBlock | static | 40 | append block; reject duplicate (lang,country) | simple | returns bool; order: table-grow, dup-check, copy. Dup -> `Err`/false |
| strTo16 | static | 12 | 2 chars -> u16 big-endian; NULL -> 0; 3rd char ignored | simple | `fn lang_code(Option<&[u8]>)`; accept `[u8;3]`/`&[u8]` len>=2 |
| strFrom16 | static | 6 | u16 -> 3-char NUL-terminated | simple | returns `[u8;3]` |
| decodeUTF8 | static | 60 | lenient UTF-8 -> wchar (not validating) | complex | state machine with quirks, see 4.2; must be replicated exactly |
| encodeUTF8 | static | 62 | wchar -> UTF-8 with surrogate join and output clipping | complex | see 4.3; size/clip semantics subtle |
| cmsMLUsetASCII | exported | 29 | add ASCII entry (byte -> wchar, sign-extended) | simple | empty string -> one NUL wchar; see 4.1 |
| cmsMLUsetUTF8 | exported | 30 | add UTF8 entry via decodeUTF8 | simple | empty -> one NUL wchar; zero-length decode edge, see 4.2 |
| mywcslen | static | 10 | wcslen | simple | `position(|c| c==0)` |
| cmsMLUsetWide | exported | 15 | add wide entry (NUL-terminated input) | simple | None -> false; empty -> one NUL wchar |
| cmsMLUdup | exported | 44 | deep copy | simple (quirk) | **returns NULL for an MLU whose pool is empty**, see 4.4 |
| cmsMLUfree | exported | 10 | free | simple | Drop |
| _cmsMLUgetWide | static | 48 | best-match lookup: exact (lang,country) > first same-language > entry 0 | simple (quirk) | also yields used codes; see 4.5 |
| cmsMLUgetASCII | exported | 45 | wide -> ASCII w/ '?' substitution, size query + clipping | complex | return value / clipping semantics, 4.6 |
| cmsMLUgetUTF8 | exported | 37 | wide -> UTF-8, size query + clipping | complex | depends on encodeUTF8 clipping, 4.3 |
| cmsMLUgetWide | exported | 31 | copy wide string, byte-based sizes | complex | sizes are in BYTES; partial-wchar clip quirk, 4.7 |
| cmsMLUgetTranslation | exported | 22 | find best match, return language/country actually used | simple | returns `Option<([u8;3],[u8;3])>` |
| cmsMLUtranslationsCount | exported | 5 | UsedEntries | simple | `len()` |
| cmsMLUtranslationsCodes | exported | 18 | codes at index | simple | `Option<([u8;3],[u8;3])>`, None if idx>=len |
| GrowNamedColorList | static | 27 | grow list 64,128,..; hard cap | simple (quirk) | **cap makes max 65536 colors**, 4.8 |
| cmsAllocNamedColorList | exported | 29 | new list, preallocate n; ColorantCount<=16; prefix/suffix truncate to 32 | simple | `Option`/`Result` |
| cmsFreeNamedColorList | exported | 6 | free | simple | Drop |
| cmsDupNamedColorList | exported | 25 | copy list | simple | derive Clone-like; keep cap behaviour |
| cmsAppendNamedColor | exported | 31 | append (name truncated to 255, NULL PCS/Colorant -> zeros) | simple | only first ColorantCount colorants written, rest keep prior content (see 4.8) |
| cmsNamedColorCount | exported | 5 | nColors | simple | `len()` |
| cmsNamedColorInfo | exported | 25 | fetch name/prefix/suffix/PCS/colorant for index | simple | out-params -> struct / Option fields |
| cmsNamedColorIndex | exported | 14 | case-insensitive name search | simple | ASCII case-fold; return i32, -1 if none |
| FreeNamedColorList | static | 5 | stage free callback | simple | disappears (Drop on stage data) |
| DupNamedColorList | static | 5 | stage dup callback | simple | `Stage` trait `dup()` |
| EvalNamedColorPCS | static | 17 | stage eval -> PCS Lab-encoded floats | complex (numeric) | see 4.9 |
| EvalNamedColor | static | 17 | stage eval -> device colorants floats | complex (numeric) | see 4.9 |
| _cmsStageAllocNamedColor | exported | 11 | make 1-in / (3 or ColorantCount)-out stage holding a **dup** of the list | simple | glue to cmslut `Stage` trait |
| cmsGetNamedColorList | exported | 14 | get list from transform's first LUT element | simple | needs transform/pipeline types; `Option<&NamedColorList>` |
| cmsAllocProfileSequenceDescription | exported | 30 | n in 1..=255, zeroed descriptors | simple | `Option<Seq>`; n==0 or >255 -> None |
| cmsFreeProfileSequenceDescription | exported | 19 | free incl. MLUs | simple | Drop |
| cmsDupProfileSequenceDescription | exported | 40 | deep copy | simple (quirk) | uses cmsMLUdup so empty MLUs become NULL (4.4) |
| cmsDictAlloc | exported | 9 | new dict | simple | `Dict::new()` |
| cmsDictFree | exported | 24 | free | simple | Drop |
| DupWcs | static | 6 | dup NUL-terminated wide string (NULL -> NULL) | simple | `Option<Vec<WChar>>` |
| cmsDictAddEntry | exported | 20 | **prepend** entry | simple (quirk) | order, 4.10 |
| cmsDictDup | exported | 25 | copy by re-adding in list order => **reverses order** | simple (quirk) | 4.10 |
| cmsDictGetEntryList | exported | 6 | head | simple | iterator |
| cmsDictNextEntry | exported | 5 | e->Next | simple | iterator `next()`; no separate fn needed |

## 3. Data structures and Rust mapping

### 3.1 wchar_t width decision
C uses `wchar_t` everywhere and encodes sizes in **bytes** (`Len`, return values of cmsMLUgetWide). The reference C build for differential testing (Linux/macOS/emscripten) has `sizeof(wchar_t)==4` and signed 32-bit. Windows (2) is out of scope. Decision: `pub type WChar = i32` (or `u32` with signed compare helpers); the 2-byte branches in decodeUTF8 are dropped. Byte sizes reported by the API are `n_chars * 4`. The tag serializer (cmstypes, other unit) narrows each wchar to u16 when writing; that stays the serializer's responsibility. A convenience layer for wasm may expose `&str`/`String`.

### 3.2 MLU
```
struct _cmsMLUentry { u16 Language; u16 Country; u32 StrW /*byte offset*/; u32 Len /*bytes*/ }
struct cmsMLU { ContextID; AllocatedEntries; UsedEntries; Entries*; PoolSize; PoolUsed; void* MemPool }
```
Rust:
```
pub struct Mlu { entries: Vec<MluEntry>, pool: Vec<WChar> }
struct MluEntry { language: u16, country: u16, start: u32 /*in wchars*/, len: u32 /*in wchars*/ }
```
Drop ContextID, Allocated*/PoolSize (Vec capacity). Keep the append-only pool (offsets stable) so entries are `Range`s. Public getters return `len*4` where C returns bytes. `Mlu` must be `Clone`-like but note the `dup` quirk (4.4): implement `fn dup(&self) -> Option<Mlu>` that returns `None` when pool is empty, and let `Clone` be a plain derive for internal use only where C semantic is not needed (decide in code review; spec recommends using `dup()` anywhere C calls cmsMLUdup).
Language/country are passed as optional 2-byte codes: `type Code = Option<[u8;2]>` or `&[u8]` (first two bytes used; NULL -> 0). 0 is the "no language" code.

### 3.3 Named color list
```
struct _cmsNAMEDCOLOR { char Name[256]; u16 PCS[3]; u16 DeviceColorant[16]; }
struct cmsNAMEDCOLORLIST { u32 nColors, Allocated, ColorantCount; char Prefix[33], Suffix[33]; List*; ContextID }
```
Rust:
```
pub struct NamedColor { name: [u8;256] /*or heapless NUL-terminated*/, pcs: [u16;3], colorant: [u16;16] }
pub struct NamedColorList { colors: Vec<NamedColor>, colorant_count: u32, prefix: [u8;33], suffix: [u8;33] }
```
Names are byte strings (not necessarily UTF-8); keep `[u8;256]` or `Vec<u8>` truncated to 255 bytes. Prefix/Suffix: max 32 bytes. Do not keep `Allocated` as an independent field, but emulate the cap logic (4.8) via a counter or constant check.

### 3.4 Stage glue
C stores the list in `mpe->Data` as `void*` with 3 callbacks (eval, dup, free). Rust: `struct NamedColorStage { list: NamedColorList, use_pcs: bool }` implementing the cmslut `StageImpl` trait (`eval(&self,&[f32],&mut [f32])`, `dup()`, `stage_type()=NamedColorElem`, in/out channels 1 / (3 or ColorantCount)). `cmsGetNamedColorList(xform)` becomes a method on the transform/pipeline that downcasts the first stage (`as_any()`/enum variant). Prefer an enum variant `StageData::NamedColor(NamedColorList)` if cmslut uses an enum rather than trait objects; coordinate with the cmslut analysis. `cmsSignalError` becomes a returned/recorded error (`Error::Range(index)`), outputs still zeroed.

### 3.5 Profile sequence
```
struct cmsPSEQDESC { deviceMfg, deviceModel: u32; attributes: u64; technology: u32; ProfileID: [u8;16]; Manufacturer, Model, Description: cmsMLU* }
struct cmsSEQ { n; ContextID; seq* }
```
Rust: `struct ProfileSeqDesc { device_mfg: u32, device_model: u32, attributes: u64, technology: u32, profile_id: [u8;16], manufacturer: Option<Mlu>, model: Option<Mlu>, description: Option<Mlu> }`, `struct ProfileSeq { seq: Vec<ProfileSeqDesc> }`. `cmsProfileID` is a union (u8[16]/u16[8]/u32[4]); store as `[u8;16]` (raw bytes; the endian-dependent u16/u32 views belong to the code that uses them, likely cmsio0 for MD5; flag in cross-unit notes). `n` is `seq.len()`.

### 3.6 Dictionary
C: singly linked list, public struct `cmsDICTentry` with `Next`. Rust: `struct Dict { entries: Vec<DictEntry> }` with `DictEntry { name: Vec<WChar> /*no NUL*/, value: Option<Vec<WChar>>, display_name: Option<Mlu>, display_value: Option<Mlu> }`. To get the list-order semantic cheaply: store in *list order* and implement `add_entry` as `insert(0, e)` (or store reversed and iterate `.rev()`). `iter()` replaces GetEntryList/NextEntry. Name must be non-null (assert in C -> required argument in Rust); Value may be None.

## 4. Numeric fidelity / exact-behaviour notes

### 4.1 ASCII <-> wide
```c
for (i = 0; i < len; i++) WStr[i] = (wchar_t)ASCIIString[i];   // char is SIGNED on x86/arm-linux-mac & wasm
```
Bytes >= 0x80 sign-extend to negative wchar (0xFFFFFFxx). Rust: `(b as i8) as i32`. Empty string stores a single `0` wchar (size = sizeof(wchar_t)), NOT zero length. (A string containing only NULs can't occur; input is a C string, so Rust API should take `&[u8]` and stop at first NUL, or take `&str`.)

Reverse (getASCII):
```c
wchar_t wc = Wide[i];
if (wc < 0xff) Buffer[i] = (char)wc; else Buffer[i] = '?';
```
Note `< 0xff` (0xFF itself becomes '?'), and with signed wchar_t every negative value passes and truncates to low byte (this is what makes setASCII/getASCII round-trip for high bytes). Replicate with i32 compare.

### 4.2 decodeUTF8 (lenient; sizeof(wchar_t)>2 branch only)
```c
while (*in) {
    cmsUInt8Number ch = (cmsUInt8Number) *in;
    if (ch <= 0x7f)       codepoint = ch;
    else if (ch <= 0xbf)  codepoint = (codepoint << 6) | (ch & 0x3f);   // continuation: accumulates, even if no lead byte
    else if (ch <= 0xdf)  codepoint = ch & 0x1f;
    else if (ch <= 0xef)  codepoint = ch & 0x0f;
    else                  codepoint = ch & 0x07;
    in++;
    if (((*in & 0xc0) != 0x80) && (codepoint <= 0x10ffff)) {   // next byte is not a continuation (NUL counts as not)
        if (out) *out++ = (wchar_t) codepoint;
        size++;
    }
}
```
Quirks to reproduce: no validation of overlongs, surrogates (0xD800-DFFF are emitted as-is), or lead/continuation counts; a stray continuation byte at start emits `ch&0x3f`; if codepoint exceeds 0x10ffff the char is silently dropped; `codepoint` is a u32 and `<< 6` wraps (use `wrapping_shl`/u32 shifts, no overflow panic). `(*in & 0xc0)` reads `char` (signed) then masks: semantics equal to testing the byte's top two bits == 10. Two-pass usage (size query with `out==NULL`, then fill) can be one pass into a Vec in Rust. Decoded output may have length 0 for non-empty input (e.g. long run of continuation bytes exceeding 0x10ffff) -> `_cmsCalloc(0)`; behaviour in C then depends on allocator (AddMLUBlock called with size 0; works if calloc(0) returns non-NULL). Port: treat as a zero-length entry (succeeds). Flagged in open questions.

### 4.3 encodeUTF8 (clipping semantics)
```c
while (len_w < max_wchars && *in) {
    if (*in >= 0xd800 && *in <= 0xdbff) codepoint = ((*in - 0xd800) << 10) + 0x10000;   // high surrogate: no output yet
    else {
        if (*in >= 0xdc00 && *in <= 0xdfff) codepoint |= *in - 0xdc00;                // low surrogate ORs into pending
        else codepoint = *in;
        if (codepoint <= 0x7f)        { if (out && (size + 1 < max_chars)) *out++ = (char)codepoint; size++; }
        else if (codepoint <= 0x7ff)  { if (out && (max_chars > 0) && (size + 2 < max_chars)) {...2 bytes} size += 2; }
        else if (codepoint <= 0xffff) { if (out && (max_chars > 0) && (size + 3 < max_chars)) {...3 bytes} size += 3; }
        else                          { if (out && (max_chars > 0) && (size + 4 < max_chars)) {...4 bytes} size += 4; }
        codepoint = 0;
    }
    in++; len_w++;
}
return size;
```
- `size` always counts the full encoded length regardless of clipping; bytes are written only when `size_before + n < max_chars` (strict, reserving room for the NUL). A multi-byte char that does not fit is skipped (not partially written) but later single-byte chars *can* still be written if they fit -> output may have holes. Replicate exactly (including that holes leave caller's buffer bytes untouched; in Rust the output slice is `&mut [u8]` and untouched bytes stay as-is).
- `*in` is signed 32-bit wchar_t: negative values fail the surrogate range tests, `codepoint = *in` becomes a huge u32 -> 4-byte branch with masks. Lone low surrogate with no pending high: `0 | (c - 0xdc00)` yields a small codepoint (0..0x3ff) encoded as 1-2 bytes. Lone high surrogate emits nothing (and the pending codepoint is overwritten by the next char, except a following low surrogate ORs into it). Use u32 wrapping arithmetic.
- Input stops at the first NUL wchar even before `max_wchars`.

### 4.4 cmsMLUdup quirk
```c
if (mlu->PoolUsed == 0) NewMlu->MemPool = NULL; else NewMlu->MemPool = _cmsMalloc(...);
NewMlu->PoolSize = mlu->PoolUsed;
if (NewMlu->MemPool == NULL || mlu->MemPool == NULL) goto Error;   // => returns NULL
```
Duplicating an MLU that has no pool content (freshly allocated, no entries) returns NULL. Same for each of the three MLUs in `cmsDupProfileSequenceDescription` and the two display MLUs in `cmsDictAddEntry`/`cmsDictDup` (NULL in -> NULL out, empty in -> NULL out). Rust: `Mlu::dup() -> Option<Mlu>` with `None` if `pool.is_empty()`. Dup'd MLU: entries copied verbatim (including offsets), `UsedEntries` same, pool trimmed to `PoolUsed`.

### 4.5 Best-match lookup (_cmsMLUgetWide)
1. If `AllocatedEntries <= 0` -> NULL (never for valid MLU).
2. Scan entries in order: first entry with matching Language sets Best (if unset); if that entry also matches Country, return it immediately (this check happens for every language-matching entry, so exact match beats earlier language-only match).
3. Else if Best == -1 -> Best = 0 (first entry, regardless of language).
4. For empty MLU (UsedEntries == 0): reads zeroed Entries[0]; Len=0; returns `MemPool+0` which is NULL -> caller returns 0/FALSE. Rust: return None when `entries.is_empty()`.
5. Fallback path checks `StrW + Len > PoolSize` -> NULL; exact-match path does not. Rust: always bounds-check, return None.
`UsedLanguageCode/UsedCountryCode` out values come from the chosen entry; for empty MLU they stay untouched (function returns before reaching that). Language lookup compares only the u16 codes; code 0 (no language) is just another value.

### 4.6 cmsMLUgetASCII sizes
- Returns 0 if mlu NULL / no match. `ASCIIlen = StrLen / sizeof(wchar_t)` (chars).
- `Buffer == NULL` -> return `ASCIIlen + 1`.
- `BufferSize <= 0` (== 0, unsigned) with Buffer -> return 0.
- Clip: `if (BufferSize < ASCIIlen+1) ASCIIlen = BufferSize-1;` write `ASCIIlen` converted chars, then NUL at `[ASCIIlen]`, return `ASCIIlen + 1`.
- Embedded NULs in stored wide string are copied as-is (length is from the entry, not from NUL scan). Note: strings stored by tags (cmstypes) may or may not contain terminal NUL; the MLU itself never appends one (except the empty-string case).

### 4.7 cmsMLUgetUTF8 / cmsMLUgetWide sizes
UTF8:
```c
UTF8len = encodeUTF8(NULL, Wide, StrLen / sizeof(wchar_t), BufferSize);   // full size, out==NULL so no clipping effect
if (Buffer == NULL) return UTF8len + 1;
if (BufferSize <= 0) return 0;
if (BufferSize < UTF8len + 1) UTF8len = BufferSize - 1;
encodeUTF8(Buffer, Wide, StrLen / sizeof(wchar_t), BufferSize);
Buffer[UTF8len] = 0;  return UTF8len + 1;
```
Because of the "holes" behaviour in 4.3, in the clipped case the returned length may include unwritten bytes (buffer content there is whatever the caller had). For deterministic differential tests, pre-fill the C buffer with a sentinel (e.g. 0xAA) and the Rust buffer likewise, then compare full buffers. Rust signature: `fn get_utf8(&self, lang, country, buf: Option<&mut [u8]>) -> u32` where `buf.len()` is BufferSize.

Wide (sizes in BYTES):
```c
if (Buffer == NULL) return StrLen + sizeof(wchar_t);
if (BufferSize < sizeof(wchar_t)) return 0;
if (BufferSize < StrLen + sizeof(wchar_t)) StrLen = BufferSize - sizeof(wchar_t);   // may be non-multiple of 4
memmove(Buffer, Wide, StrLen);
Buffer[StrLen / sizeof(wchar_t)] = 0;
return StrLen + sizeof(wchar_t);                                                  // returns unrounded value
```
Rust: output is `&mut [WChar]` but BufferSize is declared in bytes; keep a `buffer_size_bytes` param (or `buf.len()*4`). Copy `StrLen/4` whole chars; the partial trailing bytes copied by memmove are immediately overwritten by the NUL write at index `StrLen/4`, so only whole chars + NUL matter; the *returned value must still be the unrounded `StrLen + 4`*. Memory-safety note: C writes `StrLen%4` bytes possibly beyond `StrLen/4*4` but inside the NUL slot; with a `&mut [WChar]` of `BufferSize/4` elements the NUL index `StrLen/4` is in range (BufferSize>=StrLen+4 after clipping -> `StrLen/4 < BufferSize/4`); verify with a test when BufferSize%4 != 0.

### 4.8 Named color list limits and copying
```c
if (v->Allocated == 0) size = 64; else size = v->Allocated * 2;
if (size > 1024 * 100) { _cmsFree(v->List); v->List = NULL; return FALSE; }
```
Allocated therefore takes values 64,128,...,65536; the next doubling (131072) exceeds 102400 and fails. **Effective maximum list size is 65536 colors** (not 102400). `cmsAllocNamedColorList(n>65536)` fails (NULL); `cmsAppendNamedColor` for the 65537th color fails. In C the failure path also frees `v->List` leaving `nColors` stale (use-after-free hazard); Rust should just return false/Err and leave the list intact (this is a harmless divergence; callers do not rely on it). `cmsAllocNamedColorList(n=0)` leaves Allocated 0 and `List` NULL; the first append grows to 64. Constants: `MAX_NAMED_COLORS = 65536` enforced as `nColors+1 > 65536 -> fail` (equivalent). Dup: `Alloc(nColors)` then grow until `Allocated >= v->Allocated` – only matters for the cap, which cannot trigger for a valid source list; `Allocated` is not observable otherwise.

Strings:
```c
strncpy(v->Prefix, Prefix, sizeof(v->Prefix)-1);   // 32 bytes max, zero-padded
strncpy(v->Suffix, Suffix, sizeof(v->Suffix)-1);
v->Prefix[32] = v->Suffix[32] = 0;
strncpy(List[n].Name, Name, cmsMAX_PATH-1); List[n].Name[cmsMAX_PATH-1] = 0;   // 255 bytes max
```
NULL Prefix/Suffix crash in C; Rust takes `&[u8]` (or empty). Name NULL -> empty name. Truncation is by BYTES (may cut a multi-byte sequence), stop at NUL. `cmsAllocNamedColorList` rejects `ColorantCount > cmsMAXCHANNELS (16)`.

Append: only `ColorantCount` colorant entries are written from `Colorant[]` (or zeros when NULL); remaining slots keep previous contents (realloc'd memory is uninitialised in C, so unspecified; Rust zero-fills, harmless because `Info` copies only ColorantCount). PCS: 3 values or zeros.

`cmsNamedColorInfo`: `nColor >= count -> FALSE`; copies name/prefix/suffix with `strcpy` (NUL-terminated, up to 255/32 bytes); PCS 3 u16; Colorant `ColorantCount` u16.

`cmsNamedColorIndex`: `cmsstrcasecmp` compares `toupper` of each byte (unsigned char) – ASCII-only in C locale. Rust: `eq_ignore_ascii_case` on the NUL-trimmed bytes; return first match index, `-1` otherwise. Name NULL crashes in C.

### 4.9 Stage evaluation (float rounding)
```c
cmsUInt16Number index = (cmsUInt16Number) _cmsQuickSaturateWord(In[0] * 65535.0);   // In[0] is f32; promoted to f64, times 65535.0 (f64)
...
Out[0] = (cmsFloat32Number) (NamedColorList->List[index].PCS[0] / 65535.0);          // u16 -> f64 division, then narrowed to f32
Out[j] = (cmsFloat32Number) (NamedColorList->List[index].DeviceColorant[j] / 65535.0);
```
`_cmsQuickSaturateWord(d)`: `d += 0.5; if (d <= 0) return 0; if (d >= 65535.0) return 0xffff; return _cmsQuickFloorWord(d);` i.e. round-half-up with saturation (floor of d+0.5). NaN: `d<=0` and `d>=65535` are both false, so it falls to `_cmsQuickFloorWord(NaN)` which is a magic-number/`floor` trick producing an unspecified value; document and test NaN separately (expected: match whatever the shared `_cmsQuickSaturateWord` port in lcms_core::pipeline math produces; reuse that function, do NOT reimplement here). All arithmetic in f64; the final division must be `f64 / 65535.0` then `as f32` (do NOT compute in f32, do NOT multiply by reciprocal). Out-of-range index (`index >= nColors`): `cmsSignalError(cmsERROR_RANGE, "Color %d out of range")` and outputs zeroed: 3 outputs for PCS version, `ColorantCount` outputs for the colorant version. Stage creation: `_cmsStageAllocNamedColor` creates stage with 1 input, `UsePCS ? 3 : ColorantCount` outputs, and stores a **copy** of the list (`cmsDupNamedColorList`) so the stage owns its data.

### 4.10 Dictionary ordering
```c
entry->Next = dict->head; dict->head = entry;           // AddEntry prepends
...
// cmsDictDup walks old list head->tail calling cmsDictAddEntry on the new dict
```
=> Newly added entries are at the head; `cmsDictDup` **reverses** the list order each time. Tag serialization writes entries in list order, so this must be replicated (a write->read->write cycle of a `meta` tag flips order). Display MLUs are copied through `cmsMLUdup` (quirk 4.4: empty MLU -> NULL). Name/Value deep-copied including terminating NUL (`mywcslen+1`); Value may be NULL.

### 4.11 Misc
- `cmsMLUsetWide(...)` takes NUL-terminated string; `len==0 -> sizeof(wchar_t)` (one NUL wchar stored, copied from the source whose first element is the NUL).
- `AddMLUBlock` refuses a second entry for the same (lang,country) pair (returns FALSE) – checked *after* growing the table, no observable effect.
- Language arguments: `LanguageCode[3]` / `CountryCode[3]`, only [0],[1] used. `strFrom16` always writes a trailing NUL.
- `cmsAllocProfileSequenceDescription(n)`: `n==0 || n>255 -> NULL`. Descriptor fields zero; MLUs NULL.
- `cmsDupProfileSequenceDescription`: copies attributes, deviceMfg, deviceModel, ProfileID (16 bytes), technology and `cmsMLUdup` x3. A `Dup` for a source with n==0 is not reachable via alloc but may be via tag reader (check cmstypes unit); Rust `Vec` handles it (`_cmsCalloc(0)` could return NULL in C -> FALSE). Treat as success with empty vec.

## 5. wasm32 / no_std concerns

- **No I/O, threads, SIMD, time, libc** in this file. Uses `strlen`, `strncpy`, `strcpy`, `memmove`, `toupper` only; all trivially replaced by slice ops / ASCII case folding (toupper depends on locale in C; the library runs in "C" locale in tests, so ASCII fold is correct).
- `wchar_t`: size/sign platform-defined in C; Rust uses a fixed 32-bit `WChar` (see 3.1). On wasm32-unknown-unknown there is no wchar_t at all, so this decision is required, not optional.
- `alloc` crate needed (`Vec`, `Option`); no `std`. Use `alloc::vec::Vec`, `core::` for everything else.
- No global state, no context-chunk plugins, no mutexes. `ContextID` fields are dropped from MLU/named-color/seq/dict (they existed for allocator and error routing). Error signaling in the eval functions (`cmsSignalError`) must go through whatever the lcms-core error design provides (e.g. returning `Result`/recording last error); eval functions are infallible in signature (`&self, &[f32], &mut [f32]`), so out-of-range indices record an `Error::Range` into an error sink or are silently zeroed; coordinate with cmserr unit.
- All 32-bit size arithmetic (`u32`) is retained for returned lengths (wasm32 `usize` is 32-bit anyway). Beware `StrLen + sizeof(wchar_t)` etc. cannot overflow for realistic sizes; use `wrapping`/`checked` only where C could wrap (decodeUTF8 shifts).
- Memory limit consideration: 64K * (256+6+32 bytes) = ~19 MB maximum named list, fine for wasm but worth keeping the cap.

## 6. Proposed port units

| unit | functions | complexity | depends on | est. C LOC |
|---|---|---|---|---|
| U1 `mlu_codec` | strTo16, strFrom16, decodeUTF8, encodeUTF8, mywcslen (+ WChar type, ASCII<->wide helpers) | complex (lenient UTF-8 state machine, surrogate/clipping quirks, signed wchar) | none | ~170 |
| U2 `mlu_store` | cmsMLUalloc, SearchMLUEntry, AddMLUBlock, cmsMLUsetASCII, cmsMLUsetUTF8, cmsMLUsetWide, cmsMLUdup, cmsMLUfree, cmsMLUtranslationsCount, cmsMLUtranslationsCodes (Grow* dropped) | simple | U1 | ~230 |
| U3 `mlu_get` | _cmsMLUgetWide, cmsMLUgetASCII, cmsMLUgetUTF8, cmsMLUgetWide, cmsMLUgetTranslation | complex (best-match rules, byte-size/clipping return values, sentinel-buffer fidelity) | U1, U2 | ~190 |
| U4 `namedcolor_list` | GrowNamedColorList (as cap logic), cmsAllocNamedColorList, cmsFreeNamedColorList, cmsDupNamedColorList, cmsAppendNamedColor, cmsNamedColorCount, cmsNamedColorInfo, cmsNamedColorIndex | simple (with 64K cap and truncation rules in notes) | none | ~220 |
| U5 `namedcolor_stage` | EvalNamedColorPCS, EvalNamedColor, DupNamedColorList, FreeNamedColorList, _cmsStageAllocNamedColor, cmsGetNamedColorList | complex (f64->f32 conversions, `_cmsQuickSaturateWord` reuse, stage trait + transform downcast glue, error sink) | U4, lcms_core cmslut Stage trait / `_cmsQuickSaturateWord` (pipeline math), transform type (cmsxform), cmserr | ~110 |
| U6 `pseq_dict` | cmsAllocProfileSequenceDescription, cmsFreeProfileSequenceDescription, cmsDupProfileSequenceDescription, cmsDictAlloc, cmsDictFree, DupWcs, cmsDictAddEntry, cmsDictDup, cmsDictGetEntryList, cmsDictNextEntry | simple (prepend/reverse order and MLU-dup NULL quirks to preserve) | U2 (Mlu::dup) | ~230 |

Cross-file dependencies (outside this unit): `lcms2_internal.h` types (`_cmsStageAllocPlaceholder`, `cmsStage`, `_cmsTRANSFORM`, `cmsSigNamedColorElemType`), `_cmsQuickSaturateWord`/`_cmsQuickFloorWord`, `cmsSignalError`, `cmsstrcasecmp` (cmserr.c), constants `cmsMAXCHANNELS`=16 and `cmsMAX_PATH`=256, `cmsProfileID`. Consumers: cmstypes.c (all MLU users, NamedColor tag, ProfileSequence, Dictionary), cmsio1.c, cmsio0.c, cmscnvrt.c, cmsxform.c, cmsvirt.c, cmsps2.c.

## 7. Suggested differential tests

Harness: build the C library and the Rust crate, drive both through a thin FFI/test shim with identical inputs; compare return values and output buffers byte for byte (pre-fill output buffers with a sentinel such as 0xAA on both sides).

1. **UTF-8 decode**: randomized byte strings (no interior NUL) including all of: valid 1-4 byte sequences, stray continuation bytes, overlongs, 0xC0/0xC1/0xF5-0xFF lead bytes, surrogate encodings (ED A0 80..ED BF BF), >0x10FFFF sequences, truncated sequences at end, long runs of continuation bytes. Compare `cmsMLUsetUTF8` followed by `cmsMLUgetWide` (size and content) for lang/country "en"/"US".
2. **UTF-8 encode and clipping**: MLU with random wide strings (BMP, astral, surrogate pairs, lone high/low surrogates, negative wchar values, 0xFF/0x100 boundaries); call `cmsMLUgetUTF8` with Buffer NULL, then BufferSize in {0,1,2,3,4,5,...,len+2}; compare return value and the entire sentinel-filled buffer (shows holes behaviour).
3. **ASCII**: bytes 0x00-0xFF strings via `cmsMLUsetASCII`; `cmsMLUgetASCII` with all BufferSize from 0..len+2 and NULL; also wide strings containing 0xFE,0xFF,0x100,0x10000 and negative wchars via `cmsMLUsetWide`.
4. **Wide getter byte clipping**: `cmsMLUgetWide` with BufferSize in 0..(4*len+8) including non-multiples of 4; compare return values and buffers.
5. **Translation selection**: build MLUs with several (lang,country) entries in varying orders (including code "\0\0", duplicates rejected by 2nd add returning FALSE); query all combos of exact / language-only / absent; compare `cmsMLUgetTranslation` codes, `getWide` result, `translationsCount`, `translationsCodes` (including idx out of range). Include NULL language pointer (code 0).
6. **MLU dup**: dup of empty MLU (expect NULL), dup of populated MLU then get everything; dup of MLU after multiple adds (pool growth past 256 bytes / entry table past 2 entries, e.g. 100 languages of 300 chars).
7. **Named color list**: random appends (names of length 0, 255, 256, 300 bytes, mixed case, high bytes; NULL name; NULL PCS / Colorant), prefix/suffix of 0, 32, 33, 40 bytes; check `cmsNamedColorInfo` for every index and out-of-range, `cmsNamedColorIndex` with case variations and non-matching, `cmsDupNamedColorList` equality. Cap test: append 65536 colors OK and 65537th FALSE; alloc with n=65536 vs 65537; ColorantCount 16 vs 17.
8. **Named color stage eval**: for stage with PCS and colorant variants, sweep `In[0]` over: 0, 1, 0.5, -1, 2, k/65535 for all k in 0..65535 and the midpoints (k+0.5)/65535 (rounding ties), tiny perturbations by 1 ulp in f32, NaN, +/-Inf; compare output floats as raw bit patterns. Include index >= nColors (zero outputs).
9. **Profile sequence**: alloc n in {0,1,255,256}; fill descriptors with random fields including empty and non-empty MLUs; dup and compare all fields (empty MLU -> NULL after dup).
10. **Dictionary**: add K entries (with/without Value, with/without display MLUs, empty display MLUs), iterate via GetEntryList/NextEntry; `cmsDictDup` once and twice, compare iteration order, contents and which MLUs are NULL.
11. **Round trip through tags** (integration, after cmstypes is ported): write/read `desc`, `ncl2`, `pseq`, `meta` tags in a profile and compare the produced bytes with the C library.

## 8. Open questions

- Confirm the Rust `WChar` choice (i32 vs u32) with the cmstypes unit, which narrows to u16 on write and widens on read (C does `(wchar_t)` from u16, zero-extended).
- Should `Mlu::dup` faithfully return `None` for empty MLUs (recommended for bit-exactness of pseq/dict round trips) or be fixed to return `Some(empty)`? Behavioural difference observable only when an empty MLU is duplicated.
- Zero-length UTF-8 decode result (non-empty input, all code points dropped): C stores a zero-length entry or fails depending on `calloc(0)`; spec says store zero-length entry.
- How `cmsSignalError` from stage `eval` maps in the Rust error design (no handler plugin). Needs cmserr/cmslut agreement.
- `cmsProfileID` union representation (bytes vs u32/u16 views) belongs to another unit.
