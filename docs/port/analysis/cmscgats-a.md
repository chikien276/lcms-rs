# cmscgats-a: IT8 / CGATS.17 parser core (src/cmscgats.c lines 1-1674)

Scope: file header through `GetDataFormat` (ends line 1674, the whole-function boundary after the ~1670 cut).
Part B starts at `SetDataFormat` (line 1676).

## 1. Overview and role

This is the first half of the IT8.7 / CGATS.17 text-format handler (also used for CCMX files and, via `IsCUBE`,
a Cube-LUT keyword set). It holds:

- type and constant definitions (symbols, `KEYVALUE`, `TABLE`, `cmsIT8`);
- the predefined keyword / property / sample-ID tables;
- a tokenizer (`NextCh`, `InSymbol`, `InStringSymbol`, `ReadReal`, `ParseFloatNumber`);
- `.include` handling with a file stack;
- an arena suballocator;
- keyword-list management (`AddToList`, `IsAvailableOnList`);
- the table container and public property getters/setters.

Part B (not covered here) contains the grammar-level parsing (`HeaderSection`, `DataSection`, `ParseIT8`,
`ParseCube`), data-set access, load from file/mem, and `cmsIT8SaveTo*`.

It is not used by the color pipeline itself. It is used by the user-level API and by tools such as `cmsIT8LoadFromMem`
and CCMX/profile-from-target workflows. The code is self-contained but depends on the context for errors
(`cmsSignalError`) and allocation (`_cmsMallocZero`), both removed in the Rust port.

Public (exported) functions in this half: `cmsIT8Free`, `cmsIT8SetTable`, `cmsIT8Alloc`, `cmsIT8GetSheetType`,
`cmsIT8SetSheetType`, `cmsIT8SetComment`, `cmsIT8SetPropertyStr`, `cmsIT8SetPropertyDbl`, `cmsIT8SetPropertyHex`,
`cmsIT8SetPropertyUncooked`, `cmsIT8SetPropertyMulti`, `cmsIT8GetProperty`, `cmsIT8GetPropertyDbl`,
`cmsIT8GetPropertyMulti` (14). Also `cmsIT8SetDataFormat` is in part B.

## 2. Function inventory

| name | static/exported | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| StringAlloc | static | 400-412 | alloc growable `string` in arena | simple | becomes `String`/`Vec<u8>`; drop |
| StringClear | static | 414-419 | len=0 | simple | `clear()` |
| StringAppend | static | 421-445 | append char; grows x10 (arena, old buffer leaked) | simple | `push`. No OOM failure path. Bytes not chars |
| StringPtr | static | 447-451 | get C string | simple | `as_str`/bytes |
| StringCat | static | 453-463 | append C str | simple | `extend` |
| isseparator | static | 466-471 | ' ' or '\t' | simple | |
| ismiddle | static | 473-478 | ASCII 33..126 minus `#`,`"`,`'` | simple | |
| isidchar | static | 480-485 | `isalnum(c) \|\| ismiddle(c)` | simple | `isalnum` is C-locale; ASCII only. c may be -1 (EOF) or >127 |
| isfirstidchar | static | 487-492 | not '-' , not digit, ismiddle | simple | |
| isabsolutepath | static | 494-516 | path absolute check | simple | cfg-gated (lcms-std); Windows drive-letter variant |
| BuildAbsolutePath | static | 521-549 | join include path with dir of current file | simple | quirky truncation (see 4.7); lcms-std only |
| NoMeta | static | 553-560 | reject `%` in format string | simple | drop (no printf in Rust); keep message only if matching error text is wanted |
| SynError | static | 563-579 | format error, set `sy=SSYNERROR`, signal error | simple | returns `Err`/records error; message `"{file}: Line {n}, {msg}"`; Buffer truncated to 255, total 1023 |
| Check | static | 582-588 | assert current symbol | simple | |
| NextCh | static | 591-613 | next char from file or memory | complex | tricky EOF/include pop semantic (4.6); `ch` int with -1 |
| BinSrchKey | static | 617-634 | case-insensitive binary search in keyword table | simple | tables must stay sorted by `cmsstrcasecmp` order |
| xpow10 | static | 638-642 | `pow(10,n)` | complex | bit-exactness depends on libm `pow` (4.1) |
| ReadReal | static | 646-707 | parse real continuing from int | complex | float accumulation order (4.1) |
| ParseFloatNumber | static | 713-788 | locale-free string to double | complex | same algorithm; NOT strtod (4.1) |
| InStringSymbol | static | 792-827 | read quoted string | simple | newline/NUL terminates unterminated string silently |
| InSymbol | static | 830-1092 | main tokenizer incl. hex/bin/int/real/ident/comment/include | complex | overflow detect via f64, number-followed-by-letters re-format, recursion for include (4.2-4.5) |
| CheckEOLN | static | 1095-1103 | require EOLN then skip all | simple | |
| Skip | static | 1107-1112 | consume symbol if matches | simple | |
| SkipEOLN | static | 1116-1122 | skip EOLN tokens | simple | |
| GetVal | static | 1126-1150 | current token to string buffer | simple | `max` truncation; `Buffer[max]=0` writes one past (4.8) |
| GetTable | static | 1154-1164 | current table; error if out of range | simple | returns Tab[0] on error but sets SSYNERROR |
| cmsIT8Free | exported | 1170-1194 | free arena | simple | becomes `Drop`; no-op |
| AllocBigBlock | static | 1198-1220 | alloc zeroed block, link in sink | simple | drop |
| AllocChunk | static | 1225-1268 | bump allocator (20KB first block, doubling, 8/16-byte aligned) | simple | replace by owned `String`/`Vec`; NOT observable; do not port |
| AllocString | static | 1273-1286 | copy string into arena | simple | `String` |
| IsAvailableOnList | static | 1290-1323 | find key (case-insens.) and optional subkey | complex | `LastPtr` semantics subtle (4.9) |
| AddToList | static | 1329-1399 | insert or update key/value | complex | linked-list + subkey chain; duplicate rules (4.9) |
| AddAvailableProperty | static | 1402-1405 | register valid keyword | simple | |
| AddAvailableSampleID | static | 1408-1412 | register valid sample ID | simple | |
| AllocTable | static | 1415-1431 | append table (max 254) | simple | `Vec<Table>`, limit check kept |
| cmsIT8SetTable | exported | 1434-1456 | select / create-next table | simple | returns -1 on error |
| cmsIT8Alloc | exported | 1461-1512 | construct, populate predefined | simple | |
| cmsIT8GetSheetType | exported | 1515-1518 | getter | simple | |
| cmsIT8SetSheetType | exported | 1520-1527 | setter, truncates to 1023 bytes | simple | |
| cmsIT8SetComment | exported | 1529-1537 | add `"# "` entry | simple | key "# " always appended, never dedup'd (IsAvailable skips `#` keys) |
| cmsIT8SetPropertyStr | exported | 1540-1548 | WRITE_STRINGIFY | simple | rejects NULL/empty |
| cmsIT8SetPropertyDbl | exported | 1550-1558 | format double with `%.10g` | complex | needs C `%g` emulation (4.10) |
| cmsIT8SetPropertyHex | exported | 1560-1568 | `%u` WRITE_HEXADECIMAL | simple | |
| cmsIT8SetPropertyUncooked | exported | 1570-1575 | WRITE_UNCOOKED | simple | Buffer may be NULL -> Value None |
| cmsIT8SetPropertyMulti | exported | 1577-1582 | key+subkey WRITE_PAIR | simple | |
| cmsIT8GetProperty | exported | 1585-1595 | lookup | simple | |
| cmsIT8GetPropertyDbl | exported | 1598-1605 | lookup + ParseFloatNumber | simple | calls complex helper |
| cmsIT8GetPropertyMulti | exported | 1607-1616 | lookup with subkey | simple | |
| satoi | static | 1621-1633 | safe atoi, clamp to +-0x7ffffff0 | simple | `atoi` semantics (4.8) |
| AllocateDataFormat | static | 1636-1663 | alloc data-format array from NUMBER_OF_FIELDS | simple | validate 1..0x7ffe |
| GetDataFormat | static | 1665-1674 | return label n or NULL | simple | C has no bounds check on n (OOB read); Rust must bounds-check (return None) |

Total ~48 functions; 14 exported (listed above).

## 3. Data structures and Rust mapping

- `SYMBOL` enum: plain Rust `enum Symbol` (`#[derive(Copy, Clone, PartialEq)]`). Keep Cube symbols in the same enum.
- `WRITEMODE`: `enum WriteMode { Uncooked, Stringify, Hexadecimal, Binary, Pair }` (Binary is used in part B).
- `KEYVALUE` (singly linked `Next` + `NextSubkey` chain, arena-allocated strings): replace with an index-based
  ordered store: `struct KeyVal { keyword: String, subkey: Option<String>, value: Option<String>, write_as: WriteMode }`
  held in `Vec<KeyVal>` (insertion order matters for output order in part B). Subkey chains are logically "entries with
  the same keyword, in insertion order", so a flat Vec with a case-insensitive scan reproduces `NextSubkey` traversal
  (see 4.9 for the quirks that must be preserved). Avoid Rc/raw pointers.
- `OWNEDMEM`, `SUBALLOCATOR`, `AllocChunk`, `AllocBigBlock`, `AllocString`, `string` (arena strings): all removed. Rust
  owns `String`/`Vec`. The arena has no observable behaviour except OOM -> "Allocation error" (not reproducible, drop).
- `TABLE`: `struct Table { sheet_type: String (max 1023 bytes), n_samples: i32, n_patches: i32, sample_id: i32,
  header: Vec<KeyVal>, data_format: Option<Vec<Option<String>>> (len nSamples+1), data: Option<Vec<Option<String>>>
  (len (nS+1)*(nP+1)) }`. `Tab[MAXTABLES]` fixed array becomes `Vec<Table>` with limit 254 (`TablesCount >= MAXTABLES-1`
  fails).
- `FILECTX` / `FileStack[MAXINCLUDE]` / `MemoryBlock` / `Source`: model the input as a trait/enum:
  `enum InputSource { Mem { buf: Vec<u8>/&[u8], pos: usize }, File(Box<dyn ByteReader>) }` with a stack
  `Vec<IncludeFrame { name: String, src: InputSource }>`. In `lcms-core` only `Mem` exists; includes require a
  `trait IncludeResolver { fn open(&self, path:&str)->Option<Box<dyn Read>> }` supplied by `lcms-std` (default: none ->
  "File %s not found"). Note stack depth limit 20 (`IncludeSP >= MAXINCLUDE-1` is error).
- `cmsIT8` struct: `pub struct It8 { tables: Vec<Table>, n_table: u32, is_cube: bool, sy: Symbol, ch: i32, inum: i32,
  dnum: f64, id: Vec<u8>/String, str_: ..., valid_keywords: Vec<KeyVal>, valid_sample_id: Vec<KeyVal>, lineno: i32,
  include_stack, double_formatter: String, ... }`. `ContextID` removed. `cmsHANDLE` becomes owned `It8`.
- `TabKeysIT8` / `TabKeysCUBE` / `PredefinedProperties` / `PredefinedSampleID`: `static` const arrays. Keep exact order
  (property insertion order affects `cmsIT8EnumProperties`-like output and list traversal). Keyword tables must remain
  sorted case-insensitively for the binary search; a `match` on uppercase would also be equivalent but keep bsearch or
  assert sortedness in a test. NB: "$INCLUDE" < ".INCLUDE"? In ASCII '$'(0x24) < '.'(0x2e), so the table order given
  is actually $INCLUDE, .INCLUDE, B... which is sorted. Preserve.
- Errors: `SynError` returns FALSE and sets `sy = SSYNERROR` AND signals via context error handler. Port as
  `fn syn_error(&mut self, msg) -> bool` (or `Result<(), Cgats Error>`) that sets `sy` and stores/returns the message
  with `ErrorCode::CorruptionDetected`. Callers test `sy == SSYNERROR`/FALSE return; keep this pattern for part B
  compatibility, or convert to `Result` consistently across both halves (coordinate with cmscgats-b).
- `GetTable` returns `Tab[0]` on out-of-sequence index (after flagging error). Port as returning index 0 to preserve.

## 4. Numeric fidelity notes

### 4.1 Real-number parsing (ReadReal, ParseFloatNumber, xpow10)
The C does NOT use strtod; it accumulates digits in f64:
```c
it8->dnum = (cmsFloat64Number)it8->dnum * 10.0 + (cmsFloat64Number)(it8->ch - '0');   // integer part
frac = frac * 10.0 + (cmsFloat64Number)(it8->ch - '0'); prec++;                       // fraction digits
it8->dnum = it8->dnum + (frac / xpow10(prec));
...
it8->dnum = it8->dnum * xpow10(e);   // exponent, e clamped so e*10+digit < 2147483647.0
static cmsFloat64Number xpow10(int n) { return pow(10, (cmsFloat64Number) n); }
```
The port must reproduce exactly this arithmetic (sum of integer part, plus frac/10^prec, then times 10^e), never
`str::parse::<f64>`, which differs in the last ulp. For `xpow10`, `f64::powi`/`powf` in Rust on wasm32 resolves to
compiler-builtins/libm; C `pow(10.0, n)` from glibc/musl/MSVC is correctly rounded in most cases for integer n up to 22
(exact), but for larger |n| results can differ by 1 ulp between libms. Recommendation: use `libm::pow` (musl-derived) and
differential-test against the C build's libm on the target platform; for |n|<=22 powers of ten are exactly representable
so any impl agrees. Note `prec` can be large (long fractions) so 10^prec >22 is realistic; test it.
Rust `f64` ops are IEEE; no fused-multiply-add contraction by default, but C compilers (x86-64 gcc with -ffp-contract=fast
on FMA targets, aarch64 clang) may fuse `dnum*10.0 + digit`; the differential harness should build C with
`-ffp-contract=off`.
- Exponent digit loop: `(double)e*10.0 + digit < 2147483647.0` then `e = e*10+digit`; digits beyond the clamp are consumed
  and ignored (e saturates at the last value that fit, not at INT_MAX). Preserve.
- `ParseFloatNumber` sign: returns `sign * dnum` (int * double). For "-0" yields `-0.0`. For `Buffer==NULL` returns 0.0.
  Unlike ReadReal, in `InSymbol` the sign is applied after: `it8->dnum *= sign` (so -0.0 possible too).
- `ParseFloatNumber` accepts leading '+'/'-', then digits, '.', fraction, 'E'; trailing garbage is ignored; ".5" works,
  "." gives 0.0, "1e" gives 1.0.

### 4.2 Integer parsing and overflow detection (InSymbol)
Overflow is detected by evaluating in f64 BEFORE the int multiply:
```c
if ((cmsFloat64Number) it8->inum * 10.0 + (cmsFloat64Number) digit > (cmsFloat64Number) +2147483647.0) {
    ReadReal(it8, it8->inum);  it8->sy = SDNUM;  it8->dnum *= sign;  return; }
it8->inum = it8->inum * 10 + digit;
```
So integers up to and including 2147483647 stay SINUM; the next digit switches to real, seeded by the digits so far
(digit that overflowed is not yet consumed; ReadReal consumes it as the first loop digit). Hex (`0x`) and binary (`0b`)
overflow produce "Invalid hexadecimal number" / "Invalid binary number" syntax errors with the same f64 check against
2147483647. `inum` is `cmsInt32Number`, so after `inum *= sign` with inum=2147483647 and sign=-1 there is no overflow.
Hex/binary literals ignore the parsed `sign` (the early `return` skips `inum *= sign`): "-0x10" yields +16. Preserve.
Also `0x` with no digits returns inum=0, sy=SINUM; "0b" likewise; "0" followed by other char falls to the decimal loop
(inum=0 since '0' consumed? NO: after `NextCh` past '0' and a non-X/B char, flow falls through to `while(isdigit)`,
and the leading 0 is dropped, which is harmless for value) -- but note for the "number followed by letters" rule below,
the identifier text is rebuilt from the VALUE, not the source text (so "007abc" -> "7abc", "0abc" -> "0abc" since inum=0
prints "0").

### 4.3 Number followed by letters => identifier
```c
if (isidchar(it8->ch)) {
    char buffer[127];
    if (it8->sy == SINUM) snprintf(buffer, sizeof(buffer), "%d", it8->inum);
    else                  snprintf(buffer, sizeof(buffer), it8->DoubleFormatter, it8->dnum);
```
Only reachable for SINUM in practice (SDNUM returns earlier), so rebuild uses `%d` of the SIGNED value (a leading '-'
is kept). The DoubleFormatter branch is dead code. Note `.`/`+`/`-` alone: ch=='.' goes into number branch with
inum=0 then `it8->ch == '.'` -> ReadReal -> SDNUM 0.0 (so a lone "." is real 0). A lone "-" followed by a non-digit:
inum=0, sign applied, falls out and returns SINUM 0 (or identifier if isidchar follows, e.g. "-abc" -> ident "0abc"! since
`%d` of 0 prints "0"... actually inum*=sign gives 0 so ident becomes "0abc"). Reproduce literally.

### 4.4 Double formatting `%.10g`
`DEFAULT_DBL_FORMAT "%.10g"`, stored in `DoubleFormatter[MAXID]` (modifiable by part B via `cmsIT8DefineDblFormat`).
Used in `GetVal` (SDNUM tokens) and `cmsIT8SetPropertyDbl`. Rust has no `%g`: implement a C-compatible `%g` formatter
(precision P=10: use exponent X of the %e conversion; if P > X >= -4 use fixed with precision P-1-X else exponential
with P-1; strip trailing zeros and a trailing decimal point; exponent has at least two digits and an explicit sign,
e.g. `1e+20`, `1.5e-05`). Must round correctly (round-half-even on exact decimal expansion), as glibc does; implement
using exact decimal expansion or a vetted algorithm, not `format!("{:.9e}")` post-processing alone unless verified
(Rust's `{:e}` precision rounding is correct but the %g selection logic uses the exponent AFTER rounding). Handle
inf/nan ("inf", "nan", "-inf", "-nan" glibc style) and -0 ("-0"). The user may also set an arbitrary formatter string
in part B; the port should accept only a restricted printf subset (`%[flags][width][.prec](g|f|e)` ...) or a closure/
enum, coordinate with cmscgats-b. Output buffer size limits: `GetVal` truncates to `max-1` chars.

### 4.5 Misc tokenizer behaviours that affect output
- `ch` is `int`; EOF from `fgetc` is -1, mem-end is 0; both give `SEOF` (also 0x1a). Bytes >=128 read from a file
  via `fgetc` are 0..255 (unsigned char promoted), but from memory `*it8->Source` is `char` (signed on x86, so negative
  for >=128 and sign-extended; on ARM char is unsigned). Port: treat memory bytes as u8 -> i32 (0..255) and check the
  C behaviour on x86 for >=128: `ch` becomes negative, `case -1` matches only exactly 0xFF as SEOF!, others hit
  default "Unrecognized character: 0x%x" with a sign-extended hex like 0xffffff80. Decide and document the chosen
  behaviour; for bit-exact error text mimic x86 (signed char).
- `isalnum/isdigit/isxdigit/toupper` called with int `ch` possibly negative (UB in C for non-EOF negatives): in Rust
  use ASCII-only predicates; for ch>127 return false.
- `ismiddle` upper bound `< 127` and `> 32`; so chars 128+ never identifiers.
- `StringAppend` casts `(char)it8->ch`.
- Error text `"Unrecognized character: 0x%x"` prints `it8->ch` as hex int.
- Line counting: `\r\n` counts one, lone `\r` counts one, `\n` one. Comments (`#`) run to EOL not consuming it; the
  loop `while (it8->sy == SCOMMENT)` re-lexes after a comment. Note `lineno` is NOT incremented by newlines inside
  strings (strings stop at newline anyway).
- Strings: `InStringSymbol` stops silently at newline/CR/NUL (unterminated) yet sets SSTRING and calls NextCh (which
  consumes the newline char!, thereby swallowing the EOLN and not bumping `lineno`). Reproduce exactly.
- `InSymbol` hitting a `SynError` returns without further tokens; `sy==SSYNERROR`.

### 4.6 NextCh / include / EOF subtleties
```c
it8->ch = fgetc(stream);
if (feof(stream)) {
    if (it8->IncludeSP > 0) { fclose(it8->FileStack[it8->IncludeSP--]->Stream); it8->ch = ' '; }
    else it8->ch = 0;
}
```
`feof` is tested after fgetc, so the last real char is read normally and EOF is only noticed on the read that fails.
But note: a file whose last byte is read does not set feof until the NEXT fgetc, consistent. Error or empty file: ch=0.
After popping an include, the parent's stream continues; `ch=' '` forces a separator. Hence include end acts as
whitespace, not as EOLN. `lineno` is NOT per-file (single counter spanning includes, not reset/restored). The error
message uses `FileStack[IncludeSP]->FileName`. For memory input, `Source` is the single cursor; `Stream==NULL`.
Includes can only appear when the root is... any: `FileStack[0]` for memory has empty `FileName` (zeroed alloc), so
`BuildAbsolutePath` with an empty base fails (no DIR_CHAR) unless the include path is absolute -> "File path too long".
Preserve this (message text is misleading but is what C prints).

### 4.7 Path building quirks (lcms-std only)
`BuildAbsolutePath` uses `memcpy(buffer, relPath, MaxLen)` which reads MaxLen bytes from the source even if shorter
(C over-read; Rust: copy up to NUL, zero-fill). `strncpy(tail+1, relPath, MaxLen-len)` may leave unterminated text only
in pathological lengths. Max length `cmsMAX_PATH-1` = 255 (verify in lcms2_internal.h/lcms2.h: cmsMAX_PATH 256).
DIR_CHAR is '\\' on Windows, '/' otherwise; on wasm32 use '/'.
The include file is opened with mode "rt"; on Windows text mode converts CRLF; irrelevant on wasm/Unix.

### 4.8 Integer helpers
- `satoi`: `atoi(b)`; clamp to +-0x7ffffff0. `atoi` has UB on overflow but glibc returns wrapped/ saturated via strtol
  then casts to int (truncation of long). On 64-bit glibc `atoi("4294967297")` = (int)strtol = 1 (truncation). Emulate:
  parse like `strtol` (skip leading whitespace, optional sign, decimal digits, saturate at i64), then cast to i32 with
  wraparound (`as i32`), then clamp. On wasm32 (musl, 32-bit long) strtol saturates to INT_MAX instead. The C reference
  (native 64-bit) differs from a wasm32 C build; choose the 64-bit-long behaviour and document (or saturate -- flag as
  open question).
- `GetVal`: `strncpy(Buffer, id, max); Buffer[max-1]=0; ... Buffer[max]=0;` final write is one past the intended size
  (existing bug; callers pass buffers of size max+1? check part B). Port: truncate to `max-1` bytes.
  `SINUM` uses `%d` on `inum`.
- `cmsIT8SetSheetType`: truncate to `MAXSTR-1` = 1023 bytes (byte truncation; may split UTF-8; use `Vec<u8>`/lossy or
  `String` with char-boundary-safe truncation -- decide; use bytes to match C).
- `cmsIT8SetPropertyDbl`/`Hex` use `%.10g` and `%u` into 1023-char buffer.

### 4.9 Keyword list semantics (IsAvailableOnList / AddToList)
Preserve exactly:
1. Keys are compared case-insensitively (`cmsstrcasecmp`, ASCII fold; table is in the other half or lcms2_internal).
2. Keys beginning with `#` never match anything (comments always appended).
3. `*LastPtr` after a failed lookup is the last visited node of the `Next` list (or the matched keyword node, or the last
   subkey node visited). `AddToList` uses it: for Subkey!=NULL new node is linked as `last->NextSubkey` and also appended at
   the tail of the main `Next` list; so every subkey node is ALSO on the main `Next` chain (and `Next` traversal in
   IsAvailableOnList sees subkey nodes by keyword name match; first match is the first inserted).
4. When key exists and Subkey==NULL: node is reused and Value/WriteAs overwritten (editing). Exception: keys
   `NUMBER_OF_FIELDS` and `NUMBER_OF_SETS` duplicate -> `SynError("duplicate key <%s>")`, return NULL.
5. When key exists, Subkey!=NULL and the subkey is found: overwritten in place. When key exists but subkey absent:
   `IsAvailableOnList` returns FALSE and `p` (LastPtr) is the last node in the NextSubkey chain; new node chained
   there. A subtlety: a "plain" node (Subkey==NULL) at the head of the chain is skipped by `continue` (without updating
   LastPtr), so `last` may be that plain node and the first subkey gets chained off it.
6. Value NULL allowed (xValue==NULL => Value NULL); then `cmsIT8GetProperty` returns NULL for it.
7. `Head==NULL` case: `*Head = p` and (even for subkey) no linking; `p->Next=NULL`.
Recommended Rust model: `Vec<KeyVal>` in main-list order; "subkey chain of key K" = entries in order whose keyword
equals K case-insensitively. Verify that this reproduces C results with differential tests (esp. multi-subkey and
mixed plain/subkey inserts, e.g. `SetPropertyStr(K)` then `SetPropertyMulti(K,"a")`).
`cmsIT8GetProperty` with key that is in list returns `p->Value` even if Value==NULL; GetPropertyMulti likewise.
The part B enumerators (`cmsIT8EnumProperties`, `cmsIT8EnumPropertyMulti`) and writer depend on `Next` order.

### 4.10 Keyword table lookups
`BinSrchKey` uses 1-based l/r with `x=(l+r)/2` and case-insensitive compare; with sorted tables identical to any
case-insensitive lookup. IT8 table lists `$INCLUDE`, `.INCLUDE` first; the table is only "sorted" for bsearch if
`cmsstrcasecmp` orders them `$` < `.` < `B..`. ASCII: yes. For CUBE: DOMAIN_MAX < DOMAIN_MIN < LUT_1D_SIZE <
LUT_1D_INPUT_RANGE ? Compare "LUT_1D_SIZE" vs "LUT_1D_INPUT_RANGE": 'S'(0x53) > 'I'(0x49), so LUT_1D_SIZE > LUT_1D_INPUT_RANGE
but the table lists SIZE first: the CUBE table is NOT sorted! (Same for LUT_3D pair.) The binary search may therefore
miss `LUT_1D_INPUT_RANGE` / `LUT_3D_INPUT_RANGE` or find them depending on the probe path. This is existing C behaviour
that a bit-exact port must replicate: keep the identical bsearch over the identical array order rather than a
HashMap/`match` (and add a test with all 9 cube keywords to capture which are found). Likewise verify for the IT8 table:
"BEGIN_DATA" < "BEGIN_DATA_FORMAT" < "DATA_FORMAT_IDENTIFIER" < "END_DATA" < "END_DATA_FORMAT" < "KEYWORD": sorted.
`cmsstrcasecmp` folds via toupper (see cmsplugin/cmsio?), compare chars after upcasing; note '_' (0x5f) vs letters
ordering is affected by upper vs lower folding: after toupper '_' (0x5f) > 'Z'(0x5a), whereas after tolower it is < 'a'.
Use the same fold as the C (`toupper`), check in part owning `cmsstrcasecmp` (src/cmsplugin.c or cmsio?).

## 5. wasm32 / no_std concerns

- File I/O (`FILE*`, `fgetc`, `fopen`, `fclose`, `feof`) -> only in lcms-std. In lcms-core, only memory input
  (`cmsIT8LoadFromMem` in part B). `$INCLUDE` must be gated or routed through a resolver trait; without it return the
  existing "File %s not found" syntax error.
- `printf` family (`snprintf`/`vsnprintf`) -> need own formatting: `%d`, `%u`, `%x`, `%.10g` (4.4). In `no_std`
  `core::fmt` handles `%d/%u/%x`; `%g` must be hand-written (no_std + alloc). Do not pull in `std`.
- `pow` -> `libm` crate (no_std). `powi` is also available in core intrinsics but accuracy differs.
- `isalnum/isdigit/isxdigit/toupper/isalpha` -> ASCII-only helpers (`u8::is_ascii_*`); locale not supported (C locale).
- `atoi` -> custom parse (see 4.8).
- `strrchr/strncpy/memcpy` path ops -> slice operations, only needed with includes.
- `cmsSignalError`/context -> an error type; message strings preserved for tests.
- `static char buf[33]` in `satob` (part B) is non-reentrant global state; in Rust return a `String`.
- Static `PredefinedProperties` tables are plain consts, no wasm issue.
- Large `cmsIT8` struct (Tab[255] each with 1KB SheetType, about 260KB) is a 255-table inline array; in Rust use `Vec`
  to avoid big stack frames on wasm (default 1MB stack).
- `MAXTABLES` 255, `MAXINCLUDE` 20, data limit `nPatches*nSamples <= 200000` bound memory (check part B for
  `AllocateDataSet`).
- No threads/time/SIMD.

## 6. Proposed port units

1. **cgats_a_types_tables** (simple, ~250 C lines): `Symbol`, `WriteMode`, `KeyVal`, `Table`, `It8` structs, keyword
   tables (`TabKeysIT8`, `TabKeysCUBE`), `PredefinedProperties`, `PredefinedSampleID`, constants, `BinSrchKey`
   (keep bsearch). Functions: `BinSrchKey`. No deps.
2. **cgats_a_charclass_strings** (simple, ~150 C lines): `isseparator`, `ismiddle`, `isidchar`, `isfirstidchar`,
   `StringAlloc/Clear/Append/Ptr/Cat` (replaced by `String`), `isabsolutepath`, `BuildAbsolutePath`, `NoMeta`, `satoi`,
   `GetVal` helpers. Deps: unit 1. Path functions behind `lcms-std` cfg or the resolver trait.
3. **cgats_a_numeric** (complex, ~230 C lines): `xpow10`, `ReadReal`, `ParseFloatNumber`, C-compatible `%.10g` / `%d`
   / `%u` formatting helper, `satoi` `atoi` emulation. Deps: libm. Needs strict bit-exact differential testing.
4. **cgats_a_lexer** (complex, ~330 C lines): `NextCh`, `InStringSymbol`, `InSymbol` (including include handling and
   hex/binary/int/real/ident logic), `SynError`, `Check`, `CheckEOLN`, `Skip`, `SkipEOLN`, `GetVal`, `GetTable`.
   Deps: units 1-3. Includes the `InputSource` stack abstraction.
5. **cgats_a_keylist** (complex, ~170 C lines): `IsAvailableOnList`, `AddToList`, `AddAvailableProperty`,
   `AddAvailableSampleID`. Deps: unit 1. Subtle chain semantics (4.9).
6. **cgats_a_container_api** (simple, ~250 C lines): `cmsIT8Alloc`, `cmsIT8Free` (Drop), `AllocTable`, `cmsIT8SetTable`,
   `Get/SetSheetType`, `SetComment`, `SetProperty{Str,Dbl,Hex,Uncooked,Multi}`, `GetProperty{,Dbl,Multi}`,
   `AllocateDataFormat`, `GetDataFormat`, and removal of the allocator (`AllocChunk` etc.). Deps: units 1, 3, 5.
   (`SetPropertyDbl` depends on the `%g` helper from unit 3.)

Part B depends on all of the above (symbols, `It8` struct, `SynError`, `GetTable`, `AddToList`, `InSymbol`).
Coordinate the shared struct definitions with the cmscgats-b agent (this spec owns the `It8`/`Table`/`KeyVal` layout).

## 7. Suggested differential tests

Build the C library and a harness exposing a driver; for each case compare Rust and C outputs byte-for-byte.

1. Tokenizer: feed inputs via `cmsIT8LoadFromMem` (part B), and dump property/data results. Corpus: real IT8.7/1, IT8.7/2,
   CCMX, ICC-profile test targets; plus generated cases for each lexer path.
2. Numbers: for N random + edge cases, a CGATS snippet `KEYWORD X\nX 12345.6789e-3` and compare `cmsIT8GetPropertyDbl` bits
   (`f64::to_bits`). Edge: 0, -0, "+.5", ".", "1e", "1E+", "1e999999999999", "1e-400", 2147483647, 2147483648, -2147483648,
   "4294967296", 17-digit mantissas, 30-digit fractions (xpow10 with prec>22), denormals. Also property-based random decimals
   with up to 25 digits.
3. Hex/binary: "0x7fffffff", "0x80000000" (error), "-0x10", "0b101", "0b2", "0x", "0xZ", "0b".
4. Numbers followed by letters: "12abc", "007abc", "-5x", "-abc", "0abc", "1.5abc" (SDNUM then ident).
5. `%.10g`: random doubles incl. exact halves, 1e-5, 1e10, 1e15, 123456789012, 0.0001, 9999999999.5, inf/nan, -0 vs
   `cmsIT8SetPropertyDbl` + `cmsIT8GetProperty`; plus `GetVal` of SDNUM tokens in a data table.
6. Strings: unterminated string at EOL (line count and swallowed newline), single vs double quotes, embedded `#`, 1MB string
   (> MAXSTR growth path, x10 growth), `\r`, `\r\n`, lone `\r` line numbering via error messages
   ("Line N" in SynError text).
7. Non-ASCII bytes (0x80-0xFF, 0x1a, 0x00 mid-buffer, 0xFF) in memory input - capture x86 signed-char behaviour.
8. Keyword search: all IT8 and all 9 Cube keywords with random case; compare found/not found (the unsorted CUBE table!).
9. Keylist: sequences of SetPropertyStr/Uncooked/Multi/SetComment with duplicates, case-different keys, subkeys interleaved
   with plain keys, NUMBER_OF_FIELDS duplicate, then enumerate with part-B enumerators and save to memory; compare the
   entire saved text.
10. Tables: SetTable up to 254 tables, 255th fails (-1), out-of-sequence index; GetTable out-of-sequence error text.
11. Limits: NUMBER_OF_FIELDS 0, 32767, 32768, negative, "abc", "4294967297" (atoi truncation); NUMBER_OF_SETS*FIELDS
    > 200000 (part B).
12. Include: include depth 19/20, missing file, relative/absolute paths, include with memory root (expect error text), included
    file lacking trailing newline (whitespace substitution), nested includes lineno continuity (lcms-std tests only).
13. Sheet type: length 1023/1024/2000 truncation.
14. Fuzzers: reuse `fuzzers/` corpus (if any for IT8) and run Rust vs C: both must agree on success/failure and on any
    produced property values; no panics.

## 8. Open questions

- `cmsstrcasecmp` implementation (case fold direction) lives elsewhere; verify before porting `BinSrchKey` and key compare.
- Signed-char vs unsigned-char for memory input bytes >= 0x80 (x86 vs ARM C builds differ); pick one reference build.
- `atoi` overflow behaviour is platform-dependent (4.8).
- Whether to model errors as `Result` or the C bool+`sy=SSYNERROR` flag across both halves; coordinate with cmscgats-b.
- The `GetVal` `Buffer[max]=0` off-by-one: check callers in part B for buffer sizes.
- `%g` formatter: whether user-defined formatter strings (`cmsIT8DefineDblFormat`) need full printf support.
- Existing C bug candidates the Rust port should not copy: `GetDataFormat` unchecked index; `memcpy(buffer, relPath, MaxLen)` over-read.
