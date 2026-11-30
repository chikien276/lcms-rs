# Porting spec: cmscgats-b (src/cmscgats.c, lines ~1607-3339)

Scope: from `cmsIT8GetPropertyMulti` (1607) to EOF (3339). Counterpart `cmscgats-a` covers the lexer (`InSymbol`, `NextCh`, `GetVal`, `Check*`, `Skip*`), allocator (`AllocChunk`/`AllocString`), key/value list (`AddToList`, `IsAvailableOnList`, `AddAvailableProperty`, `AddAvailableSampleID`), `cmsIT8Alloc/Free`, `cmsIT8SetTable`, `cmsIT8SetSheetType`, property get/set, `ParseFloatNumber`, `SynError`, and the `cmsIT8`/`TABLE`/`KEYVALUE` struct definitions. This half depends on all of those.

## 1. Overview and role

This half implements:
- the "dataset" layer of a CGATS.17 / IT8.7 file: DATA_FORMAT (column names) and DATA (patch x sample string matrix) storage, accessors by row/col or by patch-name/sample-name;
- the serializer (`cmsIT8SaveToFile`, `cmsIT8SaveToMem` with the two-pass "count, then write" protocol);
- the grammar-level parser (`HeaderSection`, `DataFormatSection`, `DataSection`, `ParseIT8`), "cooking" of LABEL cross-table references, file sniffing (`IsMyBlock`/`IsMyFile`), and the load entry points;
- enumeration helpers, `cmsIT8SetTableByLabel`, `cmsIT8SetIndexColumn`, `cmsIT8DefineDblFormat`;
- a .cube (Adobe/Resolve 3D LUT) reader that reuses the IT8 lexer (`ParseCube`) and builds a device-link `cmsHPROFILE` with a shaper stage and CLUT stage (`cmsCreateDeviceLinkFromCubeFile[THR]`).

Pipeline role: pure auxiliary I/O for measurement data (CGATS/IT8 targets, e.g. for profiling tools) and for importing .cube LUTs as device-link profiles. Not on the transform hot path. The only numerically relevant parts are: double -> string formatting (`%.10g` default), string -> double (`ParseFloatNumber`, in part A), and .cube normalisation to f32 plus CLUT/curve construction (delegated to cmslut/cmsgamma ports).

## 2. Function inventory

Line numbers approximate. "S" = static, "E" = exported (CMSEXPORT).

| name | S/E | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| cmsIT8GetPropertyMulti | E | 1607-1618 | lookup (Key, SubKey) in current table header list | simple | `Option<&str>`; uses part-A `IsAvailableOnList` |
| satoi | S | 1622-1633 | atoi clamped to +-0x7ffffff0, NULL -> 0 | simple | see 4.1: atoi semantics (leading ws, sign, digits, saturating). Must NOT panic on overflow; C atoi overflow is UB but glibc/musl/clang saturate-or-wrap; clamp wins for anything bigger than int range reasonably |
| AllocateDataFormat | S | 1637-1662 | allocate DataFormat[nSamples+1] from NUMBER_OF_FIELDS; validates 1..0x7ffe | simple | becomes `Vec<Option<String>>` of len nSamples(+1) |
| GetDataFormat | S | 1666-1674 | DataFormat[n] or NULL | simple | NOTE: no bounds check in C (callers bound by nSamples); Rust must use `.get(n)` |
| SetDataFormat | S | 1677-1698 | set column label with bounds check | simple | error via SynError -> Result |
| cmsIT8SetDataFormat | E | 1701-1708 | public wrapper, asserts n>=0 | simple | take `usize` or return Err on negative |
| satob | S | 1711-1726 | decimal string -> binary text, static 33-byte buf | simple | static buffer -> return `String`. See 4.2 (atoi to uint32 of negative values) |
| AllocateDataSet | S | 1729-1755 | allocate Data[(nS+1)*(nP+1)]; limit nP*nS <= 200000 | simple | `Vec<Option<String>>` sized nS*nP (+1 slack irrelevant); keep limits exactly |
| GetData | S | 1758-1769 | cell lookup with bounds check | simple | `Option<&str>` |
| SetData | S | 1772-1806 | set cell, auto-alloc dataset, range errors | simple | lazy allocation semantic must be preserved |
| WriteStr | S | 1809-1846 | write to FILE / count / memcpy into buffer; tracks Used | complex (sink state) | replace SAVESTREAM by a `Sink` enum/trait; see 3 and 4.4 |
| Writef | S | 1850-1861 | vsnprintf into 4096-byte buffer then WriteStr | simple | replaced by `write!`/push_str; truncation at 4095 bytes must be reproduced only if values can exceed (see 4.4) |
| WriteHeader | S | 1865-1942 | emits sheet type, then key/values with per-key WriteAs mode; '#' comment keys | simple/mod | has side effect: AddAvailableProperty on unknown keys (mutates ValidKeywords while saving); see 4.3 |
| WriteDataFormat | S | 1945-1966 | BEGIN_DATA_FORMAT block | simple | NULL entry written as " " (WriteStr NULL rule) |
| WriteData | S | 1971-2013 | BEGIN_DATA block; quoting of values with spaces; NULL -> `""` | simple | |
| cmsIT8SaveToFile | E | 2016-2053 | write all tables to file, "wt" mode | simple | belongs to lcms-std (file I/O); core exposes `save_to_vec`; see 5 |
| cmsIT8SaveToMem | E | 2056-2093 | save to caller buffer / count bytes needed | simple | Rust: `save_to_vec() -> Vec<u8>` plus optional compat `save_to_mem(&mut [u8]) -> usize needed` |
| DataFormatSection | S | 2099-2137 | parse BEGIN_DATA_FORMAT..END_DATA_FORMAT | simple | |
| DataSection | S | 2140-2207 | parse BEGIN_DATA..END_DATA into cells | complex-ish (state) | quirky iField/iSet wrap logic, must be mirrored exactly (see 4.5) |
| HeaderSection | S | 2210-2316 | KEYWORD / DATA_FORMAT_ID / ident=value / WRITE_PAIR "subkey,value;..." splitting | complex | in-place C-string mutation with strchr/strrchr/strspn; port as byte-slice logic. Exact trim rules matter (see 4.6) |
| ReadType | S | 2319-2337 | read first-line sheet type from raw char stream | simple | MAXSTR truncation (cnt++ < MAXSTR copies up to 1024 chars, buffer is MAXSTR+... see 4.7) |
| ParseIT8 | S | 2340-2421 | top-level parse loop; multi-table splitting | complex | state machine with lexer lookahead hack (peeks `it8->ch` after SIDENT); depends on lexer internals |
| CookPointers | S | 2424-2498 | find SAMPLE_ID column; rewrite LABEL cells to "Label tableIdx Type" | complex | mutates cells while iterating; calls SetData which can set error; uses it8->nTable temporarily (GetTable depends on it). snprintf into 256-byte buffer |
| IsMyBlock | S | 2501-2537 | heuristic: is first line a plausible CGATS sheet type; returns word count | simple | pure fn on `&[u8]`; port verbatim |
| IsMyFile | S | 2540-2562 | read 132 bytes of file and call IsMyBlock | simple | file I/O: lcms-std only; core keeps `is_my_block` |
| cmsIT8LoadFromMem | E | 2565-2614 | load from memory | simple | copies input to NUL-terminated block; see 5 re: embedded NULs |
| cmsIT8LoadFromFile | E | 2617-2664 | load from path | simple | lcms-std; wraps `load_from_mem` semantics but via FileStack (INCLUDE support) |
| cmsIT8EnumDataFormat | E | 2668-2680 | returns DataFormat array + nSamples | simple | return `&[Option<String>]` |
| cmsIT8EnumProperties | E | 2683-2715 | list of header keywords (all, incl. duplicates/subkeys) | simple | `Vec<&str>` |
| cmsIT8EnumPropertyMulti | E | 2718-2758 | list of subkeys for a property | simple | C BUG: fills `Props[n++] = p->Subkey` (not `tmp->Subkey`), so every entry is the first subkey. See 4.8 |
| LocatePatch | S | 2761-2776 | case-insensitive search of patch id in SampleID column | simple | `cmsstrcasecmp` (ASCII-only fold, in cmscgats-a / cmsplugin?) |
| LocateEmptyPatch | S | 2784-2797 | first patch with NULL SampleID cell | simple | |
| LocateSample | S | 2803-2819 | case-insens. column search | simple | |
| cmsIT8FindDataFormat | E | 2823-2830 | wrapper | simple | |
| cmsIT8GetDataRowCol | E | 2834-2841 | wrapper of GetData | simple | |
| cmsIT8GetDataRowColDbl | E | 2844-2853 | + ParseFloatNumber | simple | NULL -> 0.0 |
| cmsIT8SetDataRowCol | E | 2856-2863 | wrapper SetData | simple | |
| cmsIT8SetDataRowColDbl | E | 2866-2876 | snprintf(DoubleFormatter) then SetData | complex (printf) | requires C `%g`-family emulation, see 4.9 |
| cmsIT8GetData | E | 2880-2898 | by patch name + sample name | simple | |
| cmsIT8GetDataDbl | E | 2901-2909 | + ParseFloatNumber | simple | NOTE: here NULL goes into ParseFloatNumber directly (part A must handle NULL -> 0.0; check) |
| cmsIT8SetData | E | 2912-2955 | set by names; auto-alloc on empty table; SAMPLE_ID special case | simple/mod | side effect CookPointers when nPatches==0 |
| cmsIT8SetDataDbl | E | 2958-2970 | printf double then SetData | complex (printf) | see 4.9 |
| cmsIT8GetPatchName | E | 2973-2989 | patch name, optionally copied to caller buffer (MAXSTR-1) | simple | Rust: return `Option<&str>`; copy-variant truncation only for compat API |
| cmsIT8GetPatchByName | E | 2992-2997 | wrapper LocatePatch | simple | |
| cmsIT8TableCount | E | 2999-3006 | TablesCount | simple | |
| cmsIT8SetTableByLabel | E | 3011-3040 | resolves "Label n Type" cell via sscanf then SetTable | simple/mod | sscanf `%255s %u %255s` semantic (whitespace-split, 3 tokens, u32 parse) |
| cmsIT8SetIndexColumn | E | 3043-3056 | sets SampleID column | simple | |
| cmsIT8DefineDblFormat | E | 3059-3069 | set formatter, NULL -> default; truncated to 127 chars | simple | formatter is a printf format string in C; Rust must define a restricted formatter type (see 4.9) |
| ReadNumbers | S | 3075-3092 | read n SINUM/SDNUM numbers + CheckEOLN | simple | SINUM -> exact int->f64; SDNUM -> f64 |
| ParseCube | S | 3096-3245 | .cube grammar; builds shaper tonecurves + CLUT stage | complex | numeric normalisation to f32, layout (BGR swap in CLUT), error-path ownership; see 4.10 |
| cmsCreateDeviceLinkFromCubeFileTHR | E | 3248-3333 | builds RGB->RGB devicelink profile v4.4 w/ AToB0 | complex (ownership) | uses profile/pipeline/MLU APIs from other units; goto-Done cleanup -> RAII |
| cmsCreateDeviceLinkFromCubeFile | E | 3336-3339 | NULL-context wrapper | simple | drop contexts in Rust (or keep as thin alias) |

Total: 52 functions in scope (incl. cmsIT8SetDataDbl); ~27 exported.

## 3. Data structures and Rust mapping

Defined in part A, used here:

- `cmsIT8` (huge struct, `TABLE Tab[255]` inline, lexer state, file stack, allocator). Rust: `struct It8 { tables: Vec<Table>, cur_table: usize, is_cube: bool, valid_keywords: Vec<Key>, valid_sample_ids: Vec<Key>, lexer: Lexer, double_fmt: DblFormat, ... }`. Drop `MemorySink`/`SUBALLOCATOR`: every `AllocChunk`/`AllocString` becomes ordinary `Vec`/`String`. Keep the limit MAXTABLES=255 and MAXINCLUDE=20 as checks (`AllocTable` is part A).
- `TABLE`: `{ sample_id: usize, n_samples: usize, n_patches: usize, header: Vec<KeyValue> (ordered; was singly linked list, insertion order matters for output), data_format: Option<Vec<Option<String>>>, data: Option<Vec<Option<String>>>, sheet_type: String }`. `Option` on `data_format`/`data` preserves "already allocated" / "not yet allocated" state which drives behavior (AllocateDataFormat early return, `cmsIT8SaveToFile` error when NULL, WriteData early return).
  - The C arrays have an extra "+1" slot. Not needed in Rust; indexing is always `< nSamples` / `< nPatches` guarded.
  - Cells are `Option<String>` (NULL vs empty string differ: WriteData emits `""` for NULL; LocateEmptyPatch looks for NULL).
- `KEYVALUE` linked list with `Next` and `NextSubkey` (subkeys chained from the first node of a keyword). Rust: flat `Vec<KeyValue{keyword, subkey: Option<String>, value: Option<String>, write_as: WriteMode}>` or index-linked. `enum WriteMode { Uncooked, Stringify, Hexadecimal, Binary, Pair }`. `WriteHeader`'s `default:` (unknown write mode) disappears with the enum.
- `SAVESTREAM {FILE* stream; Base; Ptr; Used; Max}` -> `trait`/enum `Sink`: `Counting{used}`, `Mem{buf:&mut [u8], pos, used, max}`, plus `Vec<u8>` for save-to-vec. lcms-std supplies a `File`/`io::Write` adapter. Recommended: core writes everything into a `Vec<u8>` and the "memory" and "file" APIs are thin layers (bytes identical). Keep the `Used` counter semantics only in the compat `save_to_mem`.
- `SYMBOL` enum (lexer token) incl. `STITLE, SDOMAIN_MIN, SDOMAIN_MAX, S_LUT1D_SIZE, S_LUT3D_SIZE, S_LUT1D_INPUT_RANGE, S_LUT3D_INPUT_RANGE, S_LUT_IN_VIDEO_RANGE, S_LUT_OUT_VIDEO_RANGE, SINUM, SDNUM, SSTRING, SIDENT, SEOLN, SEOF, SSYNERROR, SKEYWORD, SDATA_FORMAT_ID, SBEGIN_DATA(_FORMAT), SEND_DATA(_FORMAT)` -> Rust `enum Sym`. `inum: i32`, `dnum: f64`, `id`/`str`: `String` (C: dynamic `string*` with `StringPtr()`).
- Errors: `SynError(...)` records message through `cmsSignalError` and sets `sy = SSYNERROR`, returns FALSE. Rust: `Result<(), Cgats Error>` with line number + message; but CAUTION that C code in several places continues after SynError (e.g. `DataFormatSection` count mismatch: `SynError(...)` then `return TRUE`, and CookPointers `return`s void). Since SynError sets `sy=SSYNERROR`, `ParseIT8` ends with `return (sy != SSYNERROR)` => failure. So "continue after error flagged" must be modelled by a sticky error state (`it8.sy == Error`) rather than only via `?`. Recommended: keep `sy` as a field and let `parse` return `Err` when `sy == SSYNERROR` at end exactly as C does.
- `FILECTX` / `FileStack` / `IncludeSP`: INCLUDE directive support needs file reads; belongs to lcms-std (core lexer should read from an abstract `Source` trait: memory slice, or `IncludeResolver` trait `fn open(&self, name:&str)->Option<Vec<u8>>` supplied by lcms-std; core default resolver returns None).
- `cmsHANDLE` -> `It8` owned value; `Drop` replaces `cmsIT8Free`. `cmsIT8Free` cleanup loops of `fclose` on error disappear.
- Enumeration APIs returning `char***` into allocator memory -> return borrowed slices / `Vec<&str>` tied to `&It8` lifetime.
- `cmsStage*`, `cmsToneCurve*`, `cmsHPROFILE`, `cmsPipeline`, `cmsMLU` (ParseCube / CreateDeviceLink): owned Rust types from the cmslut/cmsgamma/cmsio0/cmsnamed ports; "ownership transferred" comments (`Shaper = NULL`) become `Option::take` or plain moves. Parse failure paths free automatically via Drop.

## 4. Numeric fidelity notes

### 4.1 satoi / atoi
```c
n = atoi(b);
if (n > 0x7ffffff0L) return 0x7ffffff0L;
if (n < -0x7ffffff0L) return -0x7ffffff0L;
```
`atoi` semantics: skip leading whitespace (isspace), optional +/-, decimal digits until first non-digit, otherwise 0. No hex, no `0x`. Rust must implement manually (do not use `str::parse`, which rejects trailing garbage and whitespace). For overflow beyond i32 (UB in C; glibc `strtol` truncated to long then cast to int -> wraps on 64-bit): choose saturating to clamp (differences only for absurd inputs; document and fuzz-exclude or match glibc: parse as i64 saturating, then cast `as i32`, then clamp). Differential test machine: record which libc.

### 4.2 satob
```c
cmsUInt32Number x; static char buf[33]; char *s = buf + 33;
if (v == NULL) return "0";
x = atoi(v);            // int -> unsigned: negative becomes 2^32 + n
*--s = 0;
if (!x) *--s = '0';
for (; x; x /= 2) *--s = '0' + x%2;
```
Output is binary of `(atoi(v) as u32)`, 1..32 digits, no leading zeros ("0" for 0). Negative -> 32-digit two's complement. NOTE: here raw `atoi`, not `satoi` (no clamp). Likewise `WRITE_HEXADECIMAL` uses `satoi` (clamped) then `%X` with a *signed int* argument -> prints as unsigned 32-bit hex uppercase, no leading zeros (negative -> 8 digits, e.g. -1 -> `FFFFFFF1`... clamped -> `0x-7ffffff0` as u32 = `80000010`). Port: `format!("0x{:X}", satoi(v) as u32)`.

### 4.3 WriteHeader formatting
```c
case WRITE_UNCOOKED:    Writef(fp, "\t%s", p->Value);
case WRITE_STRINGIFY:   Writef(fp, "\t\"%s\"", p->Value);
case WRITE_HEXADECIMAL: Writef(fp, "\t0x%X", satoi(p->Value));
case WRITE_BINARY:      Writef(fp, "\t0b%s", satob(p->Value));
case WRITE_PAIR:        Writef(fp, "\t\"%s,%s\"", p->Subkey, p->Value);
```
- Comment keys (`Keyword[0]=='#'`): writes `"#\n# "`, then value char by char, after every `\n` emits `"# "`, then `"\n#\n"`.
- NUL-terminated semantics: a Value containing an embedded NUL cannot exist in C; Rust `String` could. Reject/truncate at NUL on input.
- Side effect: for any keyword not in `ValidKeywords`, `AddAvailableProperty(it8, Keyword, WRITE_UNCOOKED)` is called during *writing* (so `WriteHeader` needs `&mut It8`; observable via subsequent saves only through ValidKeywords, not output). The call does not alter the already-chosen `p->WriteAs`. With `CMS_STRICT_CGATS` defined also emits `KEYWORD\t"name"\n` lines; default build: off (make it a cargo feature `strict-cgats`, default off).
- WRITE_PAIR with Value but `Subkey==NULL` would print "(null)" in glibc; cannot happen via public API paths (pairs always have subkey). Rust: treat as empty.
- Value NULL => writes only keyword and "\n".
- Property order = list order. `AddToList` appends (part A); keep ordering.

### 4.4 Writef truncation / WriteStr NULL / Mem sink
- `Writef` uses a 4096-byte buffer with `vsnprintf(Buffer, 4095, ...)`: output is **truncated to 4094 chars** (n-1 = 4094 chars + NUL when n=4095) for any single formatted piece. Header values in `"\t%s"` longer than ~4093 bytes get truncated; sheet type/keywords go through WriteStr (no truncation). `%c` per-char writes for '#' comments are unaffected. For bit-exactness with huge property values, reproduce: `let s = format!(...); truncate to 4094 bytes` (bytes, may split UTF-8; use `Vec<u8>` output, not `String`). Values read from files are capped by MAXSTR (1024) in `HeaderSection`, but API-set properties (`cmsIT8SetPropertyStr`) are unbounded.
- `WriteStr(NULL)` writes a single space `" "` (used for NULL DataFormat entries).
- Memory sink semantic: `Used` always increments by len; bytes are written only when `Base!=NULL` and `Used <= Max`; once `Used > Max`, an error is signalled **for every subsequent write** and nothing written (buffer content is then a prefix; `*BytesNeeded` returns total including terminating NUL, return value is TRUE always). `Max = BytesNeeded-1` (reserve NUL). Quirk: the write that crosses Max is dropped entirely (not partially written). `cmsIT8SaveToMem` ignores `cmsIT8SetTable` errors, `SaveToFile` does not. `SaveToMem` does not check `Data==NULL`/`DataFormat==NULL` (WriteDataFormat/WriteData early-return silently), while `SaveToFile` aborts (returns FALSE, leaving a partial file). Port with these differences kept (or expose a unified function but keep per-API behavior).
- `fopen(..., "wt")`: on Windows text mode converts `\n` -> `\r\n`; on wasm/Linux no. Core output always uses `\n`.

### 4.5 DataSection state machine
```c
while (it8->sy != SEND_DATA && it8->sy != SEOF && it8->sy != SSYNERROR) {
    if (iField >= t->nSamples) { iField = 0; iSet++; }
    ...
    case SIDENT:  SetData(it8, iSet, iField, StringPtr(it8->id));
    case SSTRING: SetData(it8, iSet, iField, StringPtr(it8->str));
    default:      GetVal(it8, Buffer, 255, "Sample data expected"); SetData(it8, iSet, iField, Buffer)
    iField++; InSymbol(it8); SkipEOLN(it8);
}
...
if ((iSet+1) != t->nPatches) return SynError(... "Count mismatch...");
```
Note `iSet` starts at 0 and `+1` is compared, so an empty DATA block with NUMBER_OF_SETS=1 passes. `SetData` errors out when `iSet >= nPatches` (set count exceeded). `Buffer` is 256 bytes: `GetVal(..., 255, ...)` truncation behaviour is in part A (`GetVal` formats numbers via `snprintf`/`"%.10g"`-like for SINUM/SDNUM; the string form of numeric samples is thus produced by part A formatting; **numeric cells are stored as strings re-rendered from parsed numbers**, so the Rust lexer/GetVal fidelity is what matters for round trip).

### 4.6 HeaderSection WRITE_PAIR splitting (in-place C string ops)
Per `Subkey` token (split on first `;`), then:
1. `Value = strrchr(Subkey, ',')` (LAST comma); none -> `break` out of the loop (rest ignored silently).
2. `temp = Value++; do *temp-- = '\0'; while (temp >= Subkey && *temp == ' ');` -> NUL out the comma and all spaces immediately before it.
3. Trim trailing spaces of Value: `temp = Value+strlen(Value)-1; while (*temp == ' ') *temp-- = '\0';` NOTE: no lower-bound check; if Value is empty (comma was last char) `temp` points to the comma position (already NUL) ... `*temp == ' '` false, fine; if Value is all spaces the loop walks down into the NULed comma and stops there. Safe in practice; Rust slice version: `value.trim_end_matches(' ')`.
4. Left trim: `strspn(x, " ")` -> only ASCII space (0x20), not tab. Use `trim_start_matches(' ')`.
5. If either empty -> `break` (stops processing remaining pairs, note: break not continue).
6. `AddToList(..., VarName, Subkey, Value, WRITE_PAIR)` (return value ignored => out-of-memory ignored).
Because splitting is on the *last* comma of each `;` segment, subkeys may contain commas. Because of step 2 the comma's preceding spaces are removed from the subkey. Note: leading-space trim of Subkey happens after the NUL-ing, so a subkey of only spaces -> empty -> break.
`VarName` is limited to MAXID-1 = 127 bytes (strncpy), `Buffer` to MAXSTR-1=1023 (GetVal). Property for non-pair keys: `WriteAs` of stored entry = `STRINGIFY` if the token was an SSTRING else `UNCOOKED`, regardless of the keyword's declared mode (declared mode only chooses PAIR vs other).
`CMS_STRICT_CGATS` ifdef: strict mode errors on undefined keyword (feature flag).

### 4.7 ReadType / MAXSTR
`cnt++ < MAXSTR` copies up to 1024 chars into `SheetType` which is `char SheetType[MAXSTR]` (1024) then writes terminator at `*SheetTypePtr = 0` -> potential 1-byte overflow at index 1024 in C when first line >=1024 chars. But `IsMyBlock` rejects first lines longer than 132 for load, so unreachable via Load*; for the Rust port clamp at 1023 and ignore. Separator test `isseparator` from part A (space/tab). First-line terminates at '\r','\n','\t', or NUL.

### 4.8 cmsIT8EnumPropertyMulti bug
`Props[n++] = p->Subkey;` inside loop over `tmp` -> all entries equal the first node's subkey. "Bit-for-bit" differential tests against the C build would capture this; decision needed: replicate (compat) or fix. Recommendation: replicate behind default, add TODO; the upstream test (`testbed`) does not test multi subkeys beyond first. Also first node `p` is returned by `IsAvailableOnList` for (Key, NULL subkey) and chain is via `NextSubkey`; entries with `Subkey==NULL` are skipped in counting but the allocation `sizeof(char*)*n` with n==0 -> AllocChunk(0) (check part A; Rust: empty Vec).
Also: `cmsIT8EnumProperties` returns **every header node**, including multiple subkey entries of the same keyword (duplicates).

### 4.9 Double formatting (the main float-fidelity item here)
```c
snprintf(Buff, 255, it8->DoubleFormatter, Val);     // default "%.10g"
```
`DoubleFormatter` is a user-supplied printf format (up to 127 chars) applied to a double: may be `%.10g`, `%f`, `%.4f`, `%e`, `%10.3lf`, even text around it. Rust has no printf. Requirements:
- Implement a small C-printf-compatible formatter for a single floating conversion: flags `-+ #0`, width, `.precision`, optional length (`l`, `L`), conversions `e E f F g G a A`(a/A optional). `%g` rule: precision P (default 6, 0->1); exponent X from `%e` conversion; if P > X >= -4 use `%f` with precision P-1-X else `%e` with P-1; then strip trailing zeros (unless `#`). Exponent at least 2 digits (`e+05`).
- Correct rounding must be exact (round-half-even on the exact binary value, as glibc does). Do not format via `{:.N}` of Rust floats and call it a day for `%g` with big precision; Rust's `{:.N}` / `{:.Ne}` are exact (Grisu/Dragon with exact fallback) and may be used as the digit generator: use `format!("{:.*e}", P-1, v)` to get correctly-rounded digits and exponent, then re-layout per the printf rules. Handle `inf`/`nan` -> C prints `inf`/`-inf`/`nan` (`-nan` on glibc for sign-bit NaN) - restrict.
- Truncation to 254 bytes by `snprintf(Buff, 255)`.
- A hostile format (e.g. `%s`, `%n`, multiple conversions) is UB in C; Rust formatter must validate in `cmsIT8DefineDblFormat` (or at use) and fall back to the default; decide that invalid formatter -> default `%.10g`. Also, note `strncpy(it8->DoubleFormatter, Formatter, sizeof(...))` copies at most 128 bytes then forces NUL at [127].
- Representation: `struct DblFormat { flags, width: Option<usize>, prec: Option<usize>, conv: char, prefix: String, suffix: String }`.
- The same `%.10g` formatting is presumably used by the lexer (`GetVal`, `cmsIT8SetPropertyDbl`) in part A; share the implementation (module `lcms_core::cgats::cfmt`).
- Reverse direction `ParseFloatNumber` (part A; custom hand-rolled parser, not strtod) must be bit-identical to C: do not replace with `str::parse::<f64>`.

### 4.10 ParseCube numeric details
```c
shapers[i + 0]               = (cmsFloat32Number) ((nums[0] - domain_min[0]) / (domain_max[0] - domain_min[0]));
shapers[i + 1 * shaper_size] = ... nums[1] ... domain_min[1] / domain_max[1]
shapers[i + 2 * shaper_size] = ... nums[2] ...
...
lut_table[i * 3 + 2] = (cmsFloat32Number) ((nums[0] - domain_min[0]) / (domain_max[0] - domain_min[0]));
lut_table[i * 3 + 1] = (cmsFloat32Number) ((nums[1] - domain_min[1]) / (domain_max[1] - domain_min[1]));
lut_table[i * 3 + 0] = (cmsFloat32Number) ((nums[2] - domain_min[2]) / (domain_max[2] - domain_min[2]));
```
- All arithmetic is in f64 (nums, domain arrays are `cmsFloat64Number`), subtract then divide, then **single narrowing cast to f32** (round-to-nearest-even). Port exactly as `((n - dmin) / (dmax - dmin)) as f32`; do NOT precompute reciprocal or use f32 math (changes bits). Division by zero when `domain_max == domain_min` yields inf/NaN in C (no check); Rust f64 division behaves the same (no panic). Preserve.
- SINUM -> f64: `cube->inum` is `cmsInt32Number` converted exactly to f64.
- Shaper layout: 3 channels, each channel's table contiguous (`shapers[c*shaper_size + i]`), passed to `cmsBuildTabulatedToneCurveFloat(ctx, shaper_size, &shapers[c*shaper_size])` (cmsgamma unit; builds a 16-bit-segmented/ sampled-curve with f32 table - fidelity belongs there).
- CLUT layout: CLUT node order in the .cube file is R fastest (R varies fastest, then G, then B). lcms CLUT has the *first* input channel as the slowest varying index, so the code stores the 3 file values as (B,G,R)?? Precisely: file triple read i-th is `nums[0..2]`; stored at `lut_table[i*3 + 2 - k]` i.e. output triple reversed (out0 = nums[2] normalised with domain index 2, out2 = nums[0] normalised with domain index 0). Note the **domain-min/max index follows `nums` index, not destination slot** - keep (it is not the same as swapping then normalising). Then `cmsStageAllocCLutFloat(ctx, lut_size, 3, 3, lut_table)`: nGridPoints = lut_size on every axis, 3 in, 3 out, table = f32 node values in channel-interleaved order. Port the argument order to the new cmslut API.
- Bugs/quirks to replicate: (a) shaper/CLUT built only when first number token (`SINUM`/`SDNUM`) is seen; the code then reads `shaper_size` triples, then `lut_size^3` triples, then `Check(SEOF)` requires nothing else follows (the `case SINUM/SDNUM` body ends with Check(SEOF) and falls out of the switch; loop ends as sy==SEOF). (b) If `shaper_size>0` and `lut_size>0` both, shaper data are read first then CLUT - standard. (c) `LUT_3D_SIZE` bound (2..65) is checked only when data is reached, `LUT_1D_SIZE` bound (2..65536) when declared. (d) If neither size is given and numbers appear: no tables created, `Check(SEOF)` fails -> "Extra symbols found". (e) `*Shaper = cmsStageAllocToneCurves(...)` result not NULL-checked in C (Rust: propagate failure). (f) on `curves[i]==NULL` failure the earlier curves leak in C; Rust RAII. (g) `lut_size*lut_size*lut_size*3*sizeof(f32)` max 65^3*3*4 = 3.3 MB, no overflow in int (274625). (h) 1D shaper reading uses `ReadNumbers` which calls `CheckEOLN` after each triple: a line must end each triple. (i) `INPUT_RANGE` checks `check_0_1` reused for 1D and 3D (exact f64 compare `!= 0`, `!= 1.0`). (j) `DOMAIN_MIN/MAX` accept any numbers, applied only to values (not to range). (k) `title` buffer copy: `memcpy(title, StringPtr(cube->str), MAXSTR)` copies 1024 bytes from the string buffer irrespective of its actual length (reads past the NUL, potential over-read if the string buffer is smaller than 1024). Rust: copy up to NUL, truncate to 1023 bytes. (l) `default:` label placed before `S_LUT_IN_VIDEO_RANGE`/`S_LUT_OUT_VIDEO_RANGE` cases: all unsupported -> SynError.
- Profile creation: version `4.4` (`cmsSetProfileVersion(hProfile, 4.4)`: encoded via `(cmsUInt32Number)floor(Version*0x1000000 ...)`, see cmsio0 port notes), device class Link, ColorSpace RGB, PCS RGB, rendering intent PERCEPTUAL, pipeline 3->3 (shaper at BEGIN, CLUT at END), tags `ProfileDescriptionTag` (MLU, UTF-8 title, no language/country, no copyright) and `AToB0Tag` (pipeline). Tag-write order is observable in the serialised profile (tag directory order); keep order desc then AToB0. `cmsMLUalloc` return not NULL-checked.
- Empty title: `title` zero-initialised => empty description MLU.

### 4.11 IsMyBlock
Pure, integer. Key detail: loop starts at `i = 1` (skips first byte, not examined at all), cap n at 132, `n < 10` -> 0. Returns `words` (>=1) when it hits `\n`/`\r` with quote balanced and `words <= 2`; `0` when it reaches the end of the n-byte window without a newline (so a first line of >=131 chars fails) or sees byte <32 (other than \t,\n,\r handled) or >127 (so any non-ASCII byte fails). Tab/space only toggle `space` when `!quot`. `type - 1` is passed as `nosheet`: 1 word => nosheet=0 (read sheet type), 2 words => nosheet=1.
Note `IsMyBlock` is called on the full `len` buffer in memory-load, but with `Size`<=132 bytes + a NUL in the file path.

### 4.12 CookPointers LABEL rewriting
```c
snprintf(Buffer, 255, "%s %d %s", Label, nTable, Type);
SetData(it8, i, idField, Buffer);
```
For each table's column named `LABEL` (case-insens.) or starting with `$`, every cell whose text matches a *keyword name* in some table's header list is replaced by `"<label> <tableIdx> <value of that header property>"`; loop continues over all tables k (later matches overwrite earlier; note `Label` pointer is the old cell memory still valid in C because AllocString never frees; in Rust copy before overwriting). Buffer truncation at 254 bytes. `it8->nTable = j` is set so `GetTable()` (and thus `GetData`/`SetData`) act on table j; restore at end (not restored on the early `return` on missing DataFormat, which leaves `nTable` = j: quirk). `t->SampleID = 0` reset for each table then set to the *last* matching `SAMPLE_ID` column. `idField < t->nSamples` loop executes `SynError("Undefined DATA_FORMAT")` only if nSamples>0 and DataFormat==NULL. `cmsstrcasecmp`: ASCII case-insensitive compare (part A, defined near top via `toupper`/ `cmsstrcasecmp`; note it uses `toupper`, locale dependent in C; assume "C" locale).

### 4.13 LoadFromMem details
`strncpy(MemoryBlock, Ptr, len)` stops at first NUL in Ptr but the block was only `len+1` bytes and NUL-terminated at [len]; if input has embedded NUL, the parser sees EOF at that NUL. Rust: either truncate at first NUL or allow lexer to treat `0` byte as EOF (equivalent). `type = IsMyBlock(Ptr, len)` runs on the raw buffer (before strncpy). `ParseIT8` failure cleans up file stack (fclose loop), frees. After parse: `CookPointers`, `nTable = 0`, free memory block.
`cmsIT8LoadFromMem` has `_cmsAssert(len != 0)` => in Rust return `Err`/None.

## 5. wasm32 / no_std concerns

- File I/O (`fopen`/`fread`/`fwrite`/`fclose`, `FILE*` in SAVESTREAM, FILECTX, include stack): move to **lcms-std**. Core provides `It8::load_from_mem(&[u8])`, `It8::save_to_vec() -> Vec<u8>` / `save_to_mem`, and an `IncludeResolver` trait (INCLUDE directive handled by lexer in part A). Affected here: `cmsIT8SaveToFile`, `IsMyFile`, `cmsIT8LoadFromFile`, `cmsCreateDeviceLinkFromCubeFile[THR]` (opens file -> in core accept `&[u8]` : `create_devicelink_from_cube(&[u8]) -> Result<Profile>`; std wrapper reads file; wasm-bindgen exposes bytes-based JS API).
- `snprintf`/`vsnprintf`/`sscanf`/`atoi`/`strchr`/`strrchr`/`strspn`/`strncpy`/`isspace`: all need `core`-only reimplementation (see 4.1, 4.9); no libm needed except `%e/%g` digit generation, which can lean on `core::fmt` (`{:e}`, `{:.*e}`) - available in `core`, no `std` required. `alloc::format!` ok.
- `static char buf[33]` in `satob` (not thread safe in C) -> return `String`.
- Global/static state: none other than `satob` buffer. Error reporting through `cmsSignalError(0, ...)` (context NULL) in `WriteStr`, `IsMyFile`, plus `SynError`: Rust = `Result<_, CgatsError>`; log hooks optional.
- `cmsContext` threading: drop `ContextID`/`_cmsMalloc`; `THR` variant is redundant.
- No threads, SIMD or time. `cmsstrcasecmp` uses C `toupper` (locale) -> use ASCII-only `to_ascii_uppercase`.
- Memory cap: `AllocateDataSet` limits cells to 200000 (≈1.6 MB of pointers in C; in Rust 200000 * 24 B (Option<String>) = 4.8 MB plus strings): acceptable on wasm32; consider `Option<Box<str>>`/interned arena if needed. `.cube` max 65^3*3 f32 = 3.3 MB temp.
- Recursion: none (parser is iterative).
- `int` is 32-bit and `char` signedness: `Buffer[i] > 127` in IsMyBlock works on `cmsUInt8Number`; `it8->ch` is `int`. `isseparator` etc. are part A.

## 6. Proposed port units

All in module `lcms_core::cgats` (second file, e.g. `cgats/data.rs`, `cgats/write.rs`, `cgats/parse.rs`, `cgats/cube.rs`).

1. **cgats_b_dataset** (simple, ~220 C LOC): `satoi`, `satob`, `AllocateDataFormat`, `GetDataFormat`, `SetDataFormat`, `cmsIT8SetDataFormat`, `AllocateDataSet`, `GetData`, `SetData`, `LocatePatch`, `LocateEmptyPatch`, `LocateSample`, `cmsIT8FindDataFormat`, `cmsIT8GetDataRowCol`, `cmsIT8SetDataRowCol`, `cmsIT8GetData`, `cmsIT8SetData`, `cmsIT8GetPatchName`, `cmsIT8GetPatchByName`, `cmsIT8TableCount`, `cmsIT8SetTableByLabel`, `cmsIT8SetIndexColumn`, `cmsIT8EnumDataFormat`, `cmsIT8EnumProperties`, `cmsIT8EnumPropertyMulti`, `cmsIT8GetPropertyMulti`. Depends on part A structs (Table, It8, KeyValue), `cmsstrcasecmp`, `SynError`, and `cgats_b_cookptr` (called by `SetData(auto)`: `cmsIT8SetData` -> `CookPointers`). Dependency cycle only through `CookPointers`; put `CookPointers` into this unit to avoid cycle (then it is "simple/mod").
   - Actually split: **1a** (simple) accessors above w/o CookPointers; **1b** CookPointers (complex-ish) moved to unit 3.
2. **cgats_b_dblfmt** (complex, ~120 C LOC equivalent but ~300 Rust): C-printf-compatible `%g/%e/%f` single-double formatter, `DblFormat` parse/validate, `cmsIT8DefineDblFormat`, `cmsIT8SetDataRowColDbl`, `cmsIT8SetDataDbl`, `cmsIT8GetDataRowColDbl`, `cmsIT8GetDataDbl` (these last two just call `ParseFloatNumber`). Shared with part A (`cmsIT8SetPropertyDbl`, `GetVal`). Reason complex: exact printf semantics.
3. **cgats_b_writer** (simple/moderate, ~230 C LOC): `WriteStr`, `Writef`, `WriteHeader`, `WriteDataFormat`, `WriteData`, `cmsIT8SaveToMem`, `cmsIT8SaveToFile` (core part only: produce bytes; file open/write in lcms-std). Depends on unit 1, 2 (satob / satoi), part A `AddAvailableProperty`. Rated *simple* but with the explicit sink/truncation quirks listed in 4.4 (these should be given to the coder as a checklist).
4. **cgats_b_parser** (complex, ~420 C LOC): `DataFormatSection`, `DataSection`, `HeaderSection`, `ReadType`, `ParseIT8`, `CookPointers`, `IsMyBlock`, `IsMyFile`(std), `cmsIT8LoadFromMem`, `cmsIT8LoadFromFile`(std). Depends on part A lexer (`InSymbol`, `GetVal`, `Check`, `CheckEOLN`, `Skip`, `SkipEOLN`, `NextCh`, `isseparator`), `AddToList`, `AllocTable`, `cmsIT8SetSheetType`, unit 1. Complex because: sticky-error state machine, lexer lookahead hack on `it8->ch`, in-place string splitting for WRITE_PAIR, CookPointers mutation order.
5. **cgats_b_cube** (complex, ~270 C LOC): `ReadNumbers`, `ParseCube`, `cmsCreateDeviceLinkFromCubeFile[THR]`. Depends on lexer (part A, cube keywords `STITLE...` are tokens only recognised when `IsCUBE`), cmslut (`cmsStageAllocCLutFloat`, `cmsStageAllocToneCurves`, `cmsPipelineAlloc/InsertStage`), cmsgamma (`cmsBuildTabulatedToneCurveFloat`), cmsio0 (profile placeholder, set header fields, `cmsWriteTag`), cmsnamed (MLU `cmsMLUsetUTF8`). Complex: f32/f64 conversions and ownership/tag semantics.

Suggested order: 2 -> 1 -> 3 -> 4 -> 5 (5 can be done in parallel after the lexer from part A and cmslut/cmsgamma units exist).

## 7. Suggested differential tests

Harness: build C lib, expose shim (or run C testbed) that dumps results as JSON/bytes; compare with Rust for each case. Use the repo's `testbed/*.it8`, `testbed/*.cube` (if present) plus generated inputs.

1. **Round-trip save** (`SaveToMem`): load every sample IT8 (testbed `*.it8`, CGATS.17 examples with multiple tables, LABEL tables, WRITE_PAIR properties like `PRINT_CONDITIONS`/"subkey,value;..." and `#` comments), re-save in C and Rust, compare bytes exactly. Include `HEXADECIMAL` / `BINARY` keywords (e.g. set `cmsIT8SetPropertyHex`, `cmsIT8SetPropertyUncooked`) with negative / huge / non-numeric values to test `satoi`/`satob`/`%X`.
2. **SaveToMem two-pass protocol**: `BytesNeeded` from count pass; also buffer sizes 0, 1, n-1, n, n+1, to compare partial content and returned size; NULL pointer.
3. **Double format**: `cmsIT8SetDataDbl`/`RowColDbl` and `cmsIT8SetPropertyDbl` with formatters `%.10g` (default), `%g`, `%.3f`, `%e`, `%10.4lf`, `%+.0f`, `%#g`, `%08.2f`, and values: 0, -0.0, 1e-5, 1e-4, 9.9999999995, 0.1, 1/3, 1e21, 1e300, subnormals, DBL_MAX, 123456789012345, 0.5/1.5/2.5 with `%.0f` (half-even on exact binary), inf, NaN. Fuzz 1e6 random bit-pattern doubles with `%.10g`, `%.17g`, `%.3f`.
4. **atoi/satoi**: strings: "", " 12", "+5", "-0", "0x10", "12abc", "2147483647", "99999999999", "-99999999999", "  \t-7".
5. **Parser conformance and error paths** (compare success flag + dump of tables, headers, data_format, SampleID per table): malformed files - count mismatch (NUMBER_OF_FIELDS / NUMBER_OF_SETS), too many fields, missing DATA_FORMAT, NUMBER_OF_FIELDS = 0 / 0x7fff, sets*fields > 200000, oversize identifiers/strings (MAXID, MAXSTR boundaries 127/128, 1023/1024), WRITE_PAIR edge cases (`"a,b;c , d ; ,x;y,"`, spaces/tabs, multiple commas, empty subkey/value, no comma), duplicate keywords, unknown keywords, sheet type on following tables (ident+EOLN vs prop), quoted sheet types, first line variants for `IsMyBlock` (1 vs 2 words, 3 words, unbalanced quote, non-ASCII, <10 bytes, ≥132 bytes without newline, CR-only line ends, tabs).
6. **IsMyBlock unit differential**: exhaustive on short buffers generated from alphabet {a, ' ', '\t', '"', '\n', '\r', 0x01, 0x80} length 10..14; random fuzz up to 140 bytes.
7. **Lookups**: `GetData`/`GetDataDbl`/`SetData` with mixed-case patch/sample names, absent names, SAMPLE_ID special path (empty patch allocation, "Couldn't add more patches"), SetData on an empty table (triggers AllocateDataFormat/DataSet/CookPointers), negative/out-of-range row/col, `SetTableByLabel` with extra whitespace/long tokens/non-numeric table index/ExpectedType mismatch (sscanf semantics: `%u` accepts leading `-`? (wraps) and `+`; `%255s` truncation).
8. **LABEL cooking**: multi-table files where LABEL / `$`-prefixed columns refer to header keywords in later tables; check the rewritten cell strings and `nTable` after load.
9. **Enumeration**: `EnumProperties` order incl. duplicates; `EnumPropertyMulti` with 0, 1, 3 subkeys (document the first-subkey-repeated bug).
10. **.cube**: valid files with (a) 1D only, (b) 3D only, (c) both, sizes 2, 17, 33, 65; DOMAIN_MIN/MAX non-default (including max==min, negative min), integer vs decimal tokens, exponents, TITLE with long/UTF-8 text; CRLF endings; comment lines (`#`, lexer handles); error cases (size 1, 66, LUT_1D_SIZE 65537, VIDEO_RANGE, INPUT_RANGE not 0..1, truncated data, extra data, missing EOLN, unknown keyword). Compare (i) pass/fail, (ii) resulting profile bytes after `cmsSaveProfileToMem` (exact byte equality: header, tag order, MLU, pipeline serialization), (iii) f32 table contents bit-by-bit (`to_bits`), (iv) transform output of a few thousand RGB points via cmsCreateTransform on the device link (float and 16-bit formats) bit-exact.
11. **Fuzz**: coverage-guided mutation of valid IT8/CUBE seed files; both libs must agree on accept/reject and on re-saved bytes (exclude known intended divergences: UB buffer over-reads such as `memcpy(title, ..., MAXSTR)`).
