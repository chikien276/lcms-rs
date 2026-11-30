# Analysis: utils-cli (utils/common, transicc, linkicc, psicc)

Files: `utils/common/utils.h` (101 lines), `utils/common/vprf.c` (338), `utils/common/xgetopt.c` (100), `utils/transicc/transicc.c` (1332), `utils/linkicc/linkicc.c` (378), `utils/psicc/psicc.c` (248).

## 1. Overview and role in the pipeline

These are the demo command-line tools shipped with LittleCMS. They are pure *clients* of the public lcms2 API (`lcms2.h`) and contain no color math of their own except a few scaling/rounding expressions.

- `utils/common` is shared glue: global `Verbose`, error log handler, `FatalError`, a POSIX-like `xgetopt`, "stock profile" opener (`*sRGB`, `*Lab4`, ...), profile info printers, a file writer, and two pixel-type helpers.
- `transicc`: interactive/batch color calculator. Reads numbers from stdin or a CGATS (IT8) file, runs a (proofing) transform in double or 16-bit, prints text or writes CGATS.
- `linkicc`: links N profiles into one device-link ICC file (`cmsCreateMultiprofileTransform` -> `cmsTransform2DeviceLink` -> `cmsSaveProfileToFile`).
- `psicc`: generates PostScript CSA/CRD text (`cmsGetPostScriptCSA/CRD`).

Role for the Rust port: these are NOT part of the library. They are the integration-test drivers. They define what the top-level public API must offer (stock profile factory by name, transform creation with flags, CGATS read/write, device-link save, PS generation) and are the natural end-to-end differential harness (Rust CLI vs C CLI, byte-compare of stdout and of produced files). Recommended placement:

- `lcms-std` (binary targets or `examples/`): `transicc`, `linkicc`, `psicc`, file I/O, stdin/stdout, `isatty`, process exit codes.
- `lcms-core` (no_std+alloc): only the *pure* helpers worth exposing as library API: `open_stock_profile(name) -> Option<Profile>`, `pixel_type_from_chan_count`, `chan_count_from_pixel_type`, `component_names(space)`, formatting of result lines (returns `String`), intent listing text. All of these take/return memory buffers.
- `lcms-wasm`: optionally wrap the pure helpers (stock profiles, transicc-style "convert one color / one CGATS buffer") for JS; no argv/stdin.

## 2. Function inventory

Complexity is "simple" unless noted. No function here is numerically subtle; the only quirks are text-format and scaling fidelity.

| name | static/exported | C lines | purpose | cx | porting notes |
|---|---|---|---|---|---|
| `FatalError` (vprf.c) | exported | 12 | print `[prog fatal error]: msg\n` to stderr, `exit(1)` | simple | Rust: return `Err(CliError)`; `main` prints same prefix and exits 1. Do not `process::exit` in library. |
| `MyErrorLogHandler` | static | 7 | cms error log -> stderr `[prog]: text` if `Verbose >= 0` | simple | Error handler plugin is removed; map `Result` errors to this message at the CLI boundary. Verbose>=0 is always true except never set <0 (option range 0..3), so effectively always prints. |
| `InitUtils` | exported | 6 | copy prog name (<=255), install log handler | simple | Becomes a `CliCtx { prog_name, verbose }` struct constructor. |
| `OpenStockProfile` | exported | 65 | name -> built-in profile, else open file `"r"` | simple | Case-insensitive match (`cmsstrcasecmp`) -> use `eq_ignore_ascii_case`. NULL name = sRGB. See section 4 for gotchas. File fallback in lcms-std; in core accept `&[u8]`. Split into `stock_profile(name) -> Option<Profile>` (core) + file fallback (std). |
| `PrintBuiltins` | exported | 13 | help text to stderr | simple | Verbatim string. Note `*Lab2`, `*oklab`, `*LabD65`, `*srgb` are accepted but not listed. |
| `PrintInfo` | static | 18 | `cmsGetProfileInfoASCII(h, info, "en","US")` and print line if non-empty | simple | Two-call size/fill idiom disappears; `Option<String>`. |
| `PrintColorantTable` | static | 28 | print names in a colorant table tag | simple | `cmsReadTag` -> typed `NamedColorList`. Prints `Title:\n`, `\tname\n` each, blank line. "(Unavailable)" if read fails. |
| `PrintProfileInformation` | exported | 20 | print 4 info strings; colorant tables if Verbose>2; trailing blank line | simple | NULL profile prints `*Wrong or corrupted profile*` to stderr. Writes to stdout (printf) - use a `&mut impl Write` param. |
| `PrintRenderingIntents` | exported | 15 | list `cmsGetSupportedIntents(200,...)` to stderr as `\t%u - %s` | simple | Depends on the intents registry (cmscnvrt). Output includes plugin intents only if registered; with plugins as traits the registry must still enumerate built-ins in the same order. |
| `SaveMemoryBlock` | exported | 20 | write buffer to file, fatal on failure | simple | `std::fs::write`; lcms-std only. Not called by any of the three tools in this unit (utility for others). |
| `PixelTypeFromChanCount` | exported | 28 | n channels -> `PT_*` | simple | Table. 1->GRAY,2->MCH2,3->MCH3 (not RGB),4->CMYK,5..15->MCHn; else fatal. |
| `ChanCountFromPixelType` | exported | 32 | `PT_*` -> n channels | simple | **Latent bug: `PT_MCH13` returns 12.** Decide: replicate (bit-compat) or fix and document. Recommend replicate behind a comment, since differential tests compare to C; real code path is unlikely to hit it. |
| `xgetopt` | exported | 58 | System-V style getopt with globals `xoptind`, `xoptarg`, static `nextArg` | simple (tricky state) | Port as a struct `XGetOpt<'a> { argv: &'a [String], optind: usize, optarg: Option<&'a str>, next: Option<&'a str> }` with `next_opt(&mut self, spec:&str) -> Option<char>` (`'?'` on error). Must keep exact semantics, see section 4. Could use `getopts` crate but behavior differs (e.g. `-o` attached/detached arg, `--help` through `-:`); hand port. |
| `Help` (transicc) | static | 45 | usage text | simple | Verbatim text; calls PrintBuiltins and PrintRenderingIntents. Version banner is `5.1`. |
| `HandleSwitches` (transicc) | static | 150 | parse options into globals | simple | Optionstring `"bBC:c:d:D:eEgGI:i:L:l:m:M:nNO:o:p:P:QqSsT:t:V:v:WwxX!:-:"`. Convert globals to `Options` struct. `-d` calls `cmsSetAdaptationState` (global in C) -> must become a field of the transform context/flags in Rust. `-n` sets Verbose=0 and, since Verbose is initialised to 1 in main before parsing, order matters (`-v2 -n` -> 0, `-n -v2` -> 2). Trailing rule: if positional args > 2 then `lIsFloat = TRUE` (dead-ish condition since >2 errors later). |
| `SetRange` | static | 7 | store input/output range | simple | Fold into a `Ranges { input, output }`. |
| `ComponentNames` | static | 105 | build named-color list of channel names by color space; sets range | simple | Return `(Vec<String>, f64 range)`. Table-driven. Range: XYZ 100, Lab 1, Luv 1, YCbCr 255, Yxy 1, RGB 255, Gray 255, HSV 255, HLS 255, CMYK 1, CMY 1, default 1 with `"Channel #%d"` (1-based). Uses `cmsAllocNamedColorList(0,12,cmsMAXCHANNELS,"","")` only as a string container - replace by `Vec<String>`. |
| `OpenTransforms` | static | 195 | open profiles, determine spaces, colorants, formats, flags, create 1 main + optional XYZ/Lab PCS transforms | complex-ish (see note) | Mostly mechanical but long and stateful via globals. The numeric content is just flag selection and format selection. Rated **simple** for numerics, but the coder must be careful with the control flow (see section 6). |
| `CloseTransforms` | static | 10 | free resources | simple | Drop. |
| `GetLine` | static | 28 | prompt (if tty) and `scanf("%4095s")` token; quits on EOF or token starting with q/Q | simple | Token reader over `BufRead` splitting on whitespace; `toupper(Buffer[0])=='Q'` -> exit(0) (also quits for any token starting with q, e.g. "quit", "qq"). On quit prints `Done.` to stderr only if tty. |
| `PrintFloatResults` | static | 40 | print doubles `*OutputRange`, quantize/clamp, `%.4f` | simple | Numeric formatting; see section 4. |
| `GetIndex` | static | 22 | prompt for named color index | simple | Note out-of-range negative index not checked; `index>max` fatal. Prints `\n%s %s %s\n` prefix name suffix. |
| `TakeFloatValues` | static | 38 | read n values / named-color index | simple (type pun) | Contains `memcpy(Float,&index,2)`: punning a u16 into a double buffer. In Rust: input pixel is an enum `InputPixel::Floats([f64;16]) | NamedIndex(u16)`; but to feed the transform in the same way as C, the transform input must be a byte slice with the u16 in the first 2 bytes. |
| `PrintPCSFloat` | static | 14 | `[PCS] Lab=(..) XYZ=(..)` if Verbose>1 | simple | `XYZ*100.0`, `%.4f`. |
| `PrintEncodedResults` | static | 42 | print u16 channels as 8/16-bit decimal/hex | simple | see section 4. |
| `PrintPCSEncoded` | static | 14 | `[PCS] Lab=(0x%04X..) XYZ=(0x%04X..)` | simple | Raw u16 PCS encodings. |
| `GetIT8Val` | static | 10 | read string field, `atof/Max` | simple | `atof` semantic (leading-prefix parse, 0 on garbage) - need a `c_atof` helper; not `str::parse`. |
| `TakeCGATSValues` | static | 118 | fetch patch name + input values by colorspace from CGATS | simple | Field naming table; XYZ /100; Lab raw; RGB/Gray /255; CMYK/CMY /1; nCLR /100 with name `"%uCLR_%u"`; default `CHAN_%u` /1. Named color: lookup name -> index. |
| `SetCGATSfld` | static | 9 | quantize + `cmsIT8SetDataDbl` | simple | |
| `PutCGATSValues` | static | 95 | write output patch values | simple | **Bug to preserve or fix:** for nCLR and default cases, loop uses `InputColorSpace` channel count, not `OutputColorSpace`. Also `SAMPLE_ID` set via `cmsIT8SetData`. |
| `SetOutputDataFormat` | static | 112 | define IT8 output header/fields | simple | Double format `"%.4g"`, ORIGINATOR `icctrans`, optional `.INCLUDE`, comment `Data follows`, NUMBER_OF_SETS=nMaxPatches, NUMBER_OF_FIELDS and field names. Depends on cmscgats API. |
| `OpenCGATSFiles` | static | 25 | load input CGATS, alloc output | simple | File load -> std; core takes `&[u8]`. Output file name is only used at end. >2 positional -> fatal. |
| `main` (transicc) | exported | 80 | banner, parse, open, main loop, cleanup | simple | Banner to stderr uses `cmsGetEncodedCMMversion()/1000.0` with `%2.2f`. Loop: CGATS mode until `nPatch>=nMaxPatches`; stdin mode until `feof(stdin)` (check happens before the read so trailing EOF behavior: a final newline after the last token does not set EOF until the next scanf -> GetLine's res<0 path exits 0 inside GetLine). Exit status 0 normally, 1 if OpenTransforms fails. |
| `Help` (linkicc) | static | 58 | usage, `exit(0)`; returns int | simple | Verbatim text; banner `v3.3`. Used as `return Help(0)` when no profiles (exit code 0). |
| `HandleSwitches` (linkicc) | static | 125 | options `"a:A:BbC:c:D:d:h:H:k:K:lLn:N:O:o:r:R:T:t:V:v:xX8y:Y:-:"` | simple | Note `-h<arg>` takes an argument. `-r` version out of 2.0..4.3 only warns. `-n` after `-c` !=1 is fatal; `-c0 -n` conflict check depends on order. |
| `SetTextTags` | static | 28 | write Description + Copyright MLU (en/US) | simple | `cmsMLUsetASCII` -> `Mlu::set_ascii("en","US",..)`. Return value ignored by main. |
| `main` (linkicc) | exported | 110 | link profiles, ink limit, flags, make devicelink, set text, header intent, save | simple/medium | See section 4/6. Max 255 profiles; ink limiting appended as an extra profile. `Profiles[257]`. |
| `Help` (psicc) | static | 28 | usage, exit(0) | simple | Banner `v2.1`. |
| `HandleSwitches` (psicc) | static | 70 | options `"uUbBI:i:O:o:T:t:c:C:n:N:-:"` | simple | Intent clamped to 0..3 (unlike transicc/linkicc). |
| `GenerateCSA` | static | 25 | two-call size query then fill `cmsGetPostScriptCSA` and print | simple | Rust: `Result<String>`. Note: on `n==0` or NULL profile returns without closing; harmless. |
| `GenerateCRD` | static | 36 | same for CRD with flags | simple | Flags: BPC, NODEFAULTRESOURCEDEF (-u), LOW/HIGH res, `GRIDPOINTS(n)`. |
| `main` (psicc) | exported | 33 | parse, open out (`"wt"`), generate, close | simple | Writes via text mode (Unix: no translation). |

Total: ~1,000 lines of functional C (excluding banner/license), ~40 functions, 0 library-exported (CMSEXPORT) functions.

## 3. Data structures and Rust mapping

All state in the C tools is file-level `static` globals. In Rust, replace with explicit structs.

| C | Rust |
|---|---|
| `int Verbose`, `ProgramName[256]` | `struct Cli { prog: &'static str, verbose: i32 }` passed by `&`. Prog name truncation at 255 bytes is irrelevant. |
| `FatalError(...)` + `exit(1)` | `enum CliError { Fatal(String), Cms(LcmsError) }`; `fn main() -> ExitCode` prints `[prog fatal error]: msg` and returns 1. All `goto Cleanup` become RAII drop. |
| `xoptind`, `xoptarg`, `nextArg` | fields of `XGetOpt` iterator struct (lifetimes tied to argv). |
| transicc option globals (`InHexa`, `GamutCheck`, `Width16`, `BlackPointCompensation`, `lIsDeviceLink`, `lQuantize`, `lUnbounded`, `lIsFloat`, `Intent`, `ProofingIntent`, `PrecalcMode`, `cInProf`, ...) | `struct TransiccOptions` with `bool`s, `u32` intents, `enum PrecalcMode {Off,Normal,HiRes,LoRes}`, `Option<&str>` names. Defaults: `lUnbounded=true`, `lIsFloat=true`. |
| `hIT8in/hIT8out` (`cmsHANDLE`) | `Option<It8>` (typed CGATS object from cmscgats port). |
| `hTrans, hTransXYZ, hTransLab` | `Transform` handles; the format arguments become typed enums/`PixelFormat` (u32 bit-packed `TYPE_*` remains a newtype). |
| `InputColorant/OutputColorant` (`cmsNAMEDCOLORLIST*` reused as string list) | `Vec<String>` (names) + `f64` ranges. The "range stored in first colorant channel" comment is stale; actual range is in separate globals `InputRange/OutputRange`. |
| `cmsFloat64Number InputFloat[cmsMAXCHANNELS]` | `[f64; MAX_CHANNELS]` (16) |
| `cmsUInt16Number Output[]` and `cmsFloat64Number OutputFloat[]` separate arrays passed as `void*` to `cmsDoTransform` | Typed enum: the transform API must accept raw bytes (`&[u8]` / `bytemuck`) since format is run-time. In the CLI use `bytemuck::cast_slice`. Do not union. |
| `cmsHPROFILE Profiles[257]` + NULL-terminated cleanup | `Vec<Profile>` (owns, drops). |
| `cmsMLU*` | `Mlu` owned. |
| `char*` result buffers via two-call idiom | `String` / `Vec<u8>` returns. |
| `FILE* OutFile` | `Box<dyn Write>` (stdout or `File`), lcms-std only. |
| Named color input hack (`TYPE_NAMED_COLOR_INDEX`, u16 in a double slot) | `enum InputPixel`. See section 4. |

No function pointers and no void* user data are present in this unit (aside from `cmsDoTransform` buffers). No trait objects needed.

## 4. Numeric fidelity notes

Core rule: the numeric engine is elsewhere; this unit must reproduce *scaling, rounding and printf formatting* exactly.

1. **Float output printing** (`PrintFloatResults`):
```c
v = (cmsFloat64Number) Value[i]* OutputRange;
if (lQuantize) v = floor(v + 0.5);
if (!lUnbounded) { if (v < 0) v = 0; if (v > OutputRange) v = OutputRange; }
if (Verbose <= 0) printf("%.4f ", v); else printf("%s=%.4f ", ChannelName, v);
```
Order: scale -> quantize -> clamp (clamp upper bound is `OutputRange`, even after quantization). `%.4f` of a double: Rust `format!("{:.4}", v)` rounds-half-to-even on the exact binary value, same as glibc, so it is equal for finite values. **Differences**: negative zero (`-0.0000` printed by both, ok), NaN/Inf (`nan`/`inf` in C vs `NaN`/`inf` in Rust) -> write a small formatter wrapper for non-finite values. `floor(v+0.5)` must be done in f64 (`(v + 0.5).floor()`), not `round()` (which rounds half away from zero: differs for negative halves, e.g. -0.5: floor(0)=0 vs round=-1... -0.5+0.5=0 -> 0, whereas round(-0.5) = -1).

2. **Encoded output** (`PrintEncodedResults`):
```c
v = Encoded[i];   // cmsUInt32Number from u16
if (InHexa) { if (Width16) printf("0x%04X ", (int) floor(v + .5));
              else         printf("0x%02X ", (int) floor(v / 257. + .5)); }
else        { if (Width16) printf("%d ", (int) floor(v + .5));
              else         printf("%d ", (int) floor(v / 257. + .5)); }
```
`v/257.` is double division; the 8-bit conversion is `floor(v/257.0 + 0.5)` in f64 (not integer `(v*255+32767)/65535`, which can differ at ties). Cast to `i32` then `{:04X}`/`{:02X}` of a (non-negative) value. Channel name prefix `Name=` only when `Verbose > 0`. In encoded mode the unit uses `dwOut = cmsFormatterForColorspaceOfProfile(hOutput, 2, FALSE)` (16-bit), and `lQuantize/lUnbounded/OutputRange` are ignored.

3. **Input scaling**: `Float[i] = atof(Buffer) / InputRange;` (division, not multiplication by reciprocal). CGATS: `atof(Val)/Max` with Max in {255.0, 1.0, 100.0}; XYZ `cmsIT8GetDataDbl(...) / 100.0`. Output CGATS: `Float*100.0` (XYZ, nCLR), `Float*255.0` (RGB/Gray), raw otherwise; `SetCGATSfld` quantizes `floor(Val+0.5)` if `-q`. Table is in section 2.

   `atof`: implement `c_atof` that parses the longest valid decimal-float prefix (optional ws, sign, digits, '.', exponent, also hex floats / "inf"/"nan" in glibc) and returns 0.0 if none. Rust's `str::parse::<f64>` is stricter. Likewise `atoi` (prefix, 0 on failure, wrapping on overflow is UB in C; use saturating/i32 prefix parse).

4. **PCS dump**: `XYZ.X * 100.0` with `%.4f`; Lab printed raw; encoded variant prints raw u16 `0x%04X` of transform output formats `TYPE_XYZ_16`, `TYPE_Lab_16`. These depend on the transform engine's rounding (`_cmsQuickSaturateWord`, Lab/XYZ 16-bit encoding in cmspack/cmspcs). Differential test targets these.

5. **Flags/formats selection** (must be exactly replicated, as they change the optimizer path and thus numeric output):
   - `dwFlags = cmsFLAGS_NOCACHE`; precalc 0 -> `NOOPTIMIZE`; 2 -> `HIGHRESPRECALC`; 3 -> `LOWRESPRECALC`; 1 -> none.
   - `BPC` -> `BLACKPOINTCOMPENSATION`; proofing profile -> `SOFTPROOFING`; `-g` -> `GAMUTCHECK` plus `cmsSetAlarmCodes` all 0xFFFF (16 channels) (global alarm codes in C; must become part of transform creation or context).
   - Input format: `cmsFormatterForColorspaceOfProfile(hInput, 0, TRUE)` (double, 0 = bytes-per-sample 0 -> DBL). Output: float -> `(…, 0, TRUE)`; else `(…, 2, FALSE)`. Device-link: output uses `cmsFormatterForPCSOfProfile(hInput, lIsFloat?0:2, lIsFloat)` and swaps colorspaces for named-color class (`OutputColorSpace = cmsGetColorSpace`, `InputColorSpace = cmsGetPCS`).
   - Named-color input format `TYPE_NAMED_COLOR_INDEX`.
   - Verbose>1 secondary transforms use XYZ profile / Lab4 (NULL white point = D50) with `TYPE_XYZ_DBL`/`TYPE_Lab_DBL` or `TYPE_XYZ_16`/`TYPE_Lab_16`, intent = `Intent`, `cmsFLAGS_NOCACHE` only (note: no BPC, no optimize flags).
   - Default `Intent = PERCEPTUAL`, proofing intent validated `<=3` only (`atoi` into unsigned; negative -> huge -> fatal).
   - Observer adaptation state is a **process global** `cmsSetAdaptationState(d)`; `linkicc` default 1.0 and always calls it; `transicc` only when `-d` given (otherwise lcms default 1.0 at startup). In Rust, make it a parameter of the transform build (cmscnvrt port should expose it); do not use a mutable global.

6. **Devicelink creation (linkicc)**:
```c
dwFlags = cmsFLAGS_KEEP_SEQUENCE; /* | LOW/HIGH/GRIDPOINTS(n) | BPC | GUESSDEVICECLASS | CLUT_PRE|POST_LINEARIZATION | 8BITS_DEVICELINK */
hTransform = cmsCreateMultiprofileTransform(Profiles, nargs, 0, 0, Intent, dwFlags|cmsFLAGS_NOOPTIMIZE);
hProfile   = cmsTransform2DeviceLink(hTransform, Version, dwFlags);   // Version is double, e.g. 4.3
```
   Note the transform is created with `NOOPTIMIZE` but the device-link call uses `dwFlags` without it (the optimizer runs inside `cmsTransform2DeviceLink`). Format 0/0 must be accepted. `cmsCreateInkLimitingDeviceLink(EndingColorSpace, InkLimit)` is appended when `InkLimit != 400.0` (exact float compare). `cmsSetHeaderRenderingIntent(hProfile, Intent)` after text tags. `-k` range 0..400, `-a` 0..1, `-c` 0..2. Saved profile bytes (including header date/ID MD5 -> profile ID computed over the data; creation date is `time()` -> nondeterministic) so file diffs must mask header bytes 24..36 (date) and 84..100 (Profile ID, which is computed with date zeroed per spec, so ID should match) - verify.

7. **Stock profiles** (`OpenStockProfile`): `*LabD65` uses `cmsWhitePointFromTemp(&xyY, 6504)` -> Lab4 profile with that white point (depends on the CCT -> xyY polynomial in cmswtpnt; double arithmetic must match). `*Gray22`/`*Gray30`: `cmsBuildGamma(ctx, 2.2/3.0)` + `cmsD50_xyY()`. `*Lin2222`: gamma 2.2 x4 -> `cmsCreateLinearizationDeviceLink(cmsSigCmykData, Gamma4)`; note it builds with context `0` regardless of `ContextID`. `*null` -> `cmsCreateNULLProfileTHR`; `*oklab` -> `cmsCreate_OkLabProfile` (new in this version). Matching is case-insensitive. A name starting with `*` but unknown (e.g. `*foo`) falls through to opening a file named `*foo`.

8. **xgetopt exact semantics** (quoted above). Key behaviours to reproduce:
   - Stops (EOF) at the first argv element not starting with `-`, or at a bare `-` (`*nextArg==0` after `-`: `xoptind++` and EOF, so a lone `-` is *consumed*, advancing optind).
   - Option letter `:` or not in spec -> `'?'` (and optind is NOT advanced for the failing char; `nextArg` retained, but the callers all `FatalError` so no loop).
   - Option with `:` takes rest of the same argv word, or the next word; if there is no next word -> `'?'`. `xoptind` is incremented *before* the check, so on error optind is past the option.
   - Flag cluster `-bv2`: after the flag letter, if the rest is empty, advance; else continue within the word.
   - `--help` parses as option `-` with arg `help` (spec has `-:`), anything else -> fatal.
   - `ch` is `unsigned char`; `strchr(optionS, ch)` also matches the terminating NUL? No: `ch==0` handled earlier. Return `EOF` (-1) vs `'?'`.
   - The `argv[xoptind]` is not mutated; a negative number as positional (e.g. `-5`) is treated as an option.

9. **linkicc `-r`**: `Version = atof(arg)`; passed to `cmsTransform2DeviceLink` as double (internally `(cmsUInt32Number) floor(Version*...)` - see cmsvirt analysis).

10. **ChanCountFromPixelType quirk** `case PT_MCH13: return 12;` and `PixelTypeFromChanCount(3) == PT_MCH3` (not RGB). Keep unless you decide otherwise; document.

## 5. wasm32 / no_std concerns

- Whole unit is `std`-only as written: argv, stdin/stdout/stderr, `exit`, `fopen/fwrite`, `isatty`/`fileno` (`unistd.h`/`io.h`), `scanf`. Keep CLIs in `lcms-std` (native targets only). For wasm32-unknown-unknown there is no process/argv/stdin; `lcms-wasm` should expose the *functionality* via JS APIs (profile bytes in, bytes/strings out), not the binaries.
- Pure helpers that can live in `lcms-core` (no_std+alloc): `open_stock_profile`, `PixelType`/channel-count tables, `component_names`, number formatters (need `alloc::format!` - OK; `{:.4}` is available in core; `floor` on f64 is NOT in `core` on no_std before recent Rust (it's std or `libm`): use the project's `libm`/`num-traits` dependency for `floor`, matching the rest of lcms-core).
- `printf("%.4g")` is used by the CGATS *library* (`cmsIT8DefineDblFormat "%.4g"`); implementing `%g` formatting in no_std requires a custom routine (core::fmt lacks `%g`). Flag for the cmscgats owner: the format string is user-selectable but only `%.4g` is used here.
- `atof`/`atoi`: write small no_std parsers (careful float-parse accuracy: use `core::str::parse::<f64>` on the extracted valid prefix, which is correctly rounded like glibc).
- Locale: C `printf/atof` are locale-dependent; assume "C" locale. Rust is always '.'.
- Timestamps: device-link/profile creation date in headers uses `time()`/`gmtime` in C (`cmsio0`). In wasm, need an injected clock (not covered by this unit but affects linkicc output determinism).
- Rayon/threads: not used here. A sensible place for parallelism is bulk transform of CGATS patches (lcms-std optional), but must preserve output order.
- `isatty`: use `std::io::IsTerminal` (std only). In wasm treat as false.
- Output stream interleaving: C writes banner/help/errors to stderr and results to stdout; keep the same split because differential harness compares stdout separately.
- Banner uses `cmsGetEncodedCMMversion()/1000.0` `%2.2f` -> need a constant for the version the Rust port claims (should equal C's, e.g. 2.18 -> "2.18" style; check `lcms2.h` LCMS_VERSION in the api-headers analysis).

## 6. Proposed port units

Dependencies on other analysis units (library): stock profiles/virtual (cmsvirt), transform creation + flags (cmsxform/cmsopt/cmscnvrt), profile IO (cmsio0/cmsio1: tags, `cmsGetProfileInfoASCII`, `cmsFormatterFor*`), named colors (cmsnamed), MLU (cmsnamed), CGATS (cmscgats), PostScript (cmsps2), wtpnt (cmsmd5-mtrx-wtpnt), gamma (cmsgamma).

| unit | functions | complexity | depends on | est C LOC |
|---|---|---|---|---|
| `utils_common_core` (`lcms_core::utils`) | `PixelTypeFromChanCount`, `ChanCountFromPixelType`, `OpenStockProfile` (stock-name part), `ComponentNames`/`SetRange`, `PrintBuiltins` text, intent listing text, `PrintInfo`, `PrintColorantTable`, `PrintProfileInformation` (writing to `fmt::Write`) | simple | cmsvirt, cmsio1, cmsnamed, cmsgamma, cmswtpnt | ~300 |
| `utils_std_support` (`lcms_std::cli_support`) | `FatalError`/`CliError`, `InitUtils`, `MyErrorLogHandler` mapping, `SaveMemoryBlock`, file fallback of `OpenStockProfile`, `xgetopt` (port as `XGetOpt`), c_atof/c_atoi helpers | simple (xgetopt has subtle state, but small) | utils_common_core | ~250 |
| `psicc_bin` | psicc `Help`, `HandleSwitches`, `GenerateCSA`, `GenerateCRD`, `main` | simple | utils_std_support, cmsps2 | ~230 |
| `linkicc_bin` | linkicc `Help`, `HandleSwitches`, `SetTextTags`, `main` | simple | utils_std_support, cmsvirt (devicelink, ink limiting), cmsxform, cmsnamed (MLU), cmsio0 save | ~350 |
| `transicc_core` (`lcms_core::transicc`, no I/O) | `HandleSwitches` -> `Options`, `OpenTransforms` (as `Session::new(opts, profiles)`), `PrintFloatResults`, `PrintEncodedResults`, `PrintPCSFloat`, `PrintPCSEncoded` (as `String` formatters), `GetIT8Val`, `TakeCGATSValues`, `SetCGATSfld`, `PutCGATSValues`, `SetOutputDataFormat` | simple (long) | utils_common_core, cmscgats, cmsxform | ~700 |
| `transicc_bin` | `Help`, `GetLine`, `GetIndex`, `TakeFloatValues`, `OpenCGATSFiles`, `main` loop | simple | transicc_core, utils_std_support | ~300 |

All units are SIMPLE (mechanical). The one with the subtle behaviors is `transicc_core` formatting and flag selection, which is guarded by the differential tests below; a Haiku coder suffices if the numeric snippets in section 4 are given verbatim in the prompt.

## 7. Suggested differential tests

Build the C tools (`utils/transicc`, `linkicc`, `psicc`) as references; run Rust binaries with identical argv/stdin; compare stdout and stderr byte-for-byte (except banner version line if differing), and produced files.

1. **xgetopt unit tests**: table of argv vectors (`-i a -o b`, `-ia -ob`, `-bv2`, `-v`, trailing option missing arg, bare `-`, `--help`, `--foo`, positional first, `-5`) -> compare sequence of (return, optarg, optind) against a tiny C harness linking `xgetopt.c`.
2. **Stock profile matrix**: for each of `*Lab2 *Lab4 *Lab *LabD65 *XYZ *Gray22 *Gray30 *srgb *sRGB(case) *null *oklab *Lin2222`, plus NULL, save profile via `cmsSaveProfileToMem` equivalent and compare bytes (mask date/ID if non-deterministic), and compare `PrintProfileInformation` output.
3. **transicc float**: grid of inputs (RGB 0,64,128,255, plus out-of-range -10, 300, 0.5 ties, NaN/Inf text) with `-i*sRGB -o*Lab`, `-o*XYZ`, `-o*Gray22`, CMYK profile; vary `-q`, `-s`, `-v0..3`, `-t0..3`, `-b`, `-c0..3`, `-d0.5 -t3`, `-p proof -m1 -g`. Confirm `%.4f` text identical including ties and negative zero.
4. **transicc encoded**: `-e`, `-e -w`, `-e -x`, `-e -w -x` over the full 8-bit ramp and 16-bit tie values (v = 128, 129, 385 where `v/257+0.5` is near .5) to validate `floor(v/257.+.5)`.
5. **PCS dump** `-v2` / `-v3` with `-e`: `[PCS] Lab=(0x...) XYZ=(0x...)` lines.
6. **CGATS round trip**: feed IT8 files for RGB, CMYK, Lab, XYZ, Gray, 5CLR; output CGATS with `-q` and without; diff output files. Include a case where input and output spaces differ in channel count with nCLR output to exercise the `InputColorSpace` bug at `PutCGATSValues` (decide parity).
7. **Named color**: profile with named color class, stdin index and CGATS name lookup (note the double-vs-u16 slot behavior: CGATS path writes `Float[0] = index` as a double but the transform reads a u16 from the same memory - on little-endian that reads the low 16 bits of the double's mantissa (0 for small integers). Verify what C actually produces and match or fix intentionally).
8. **Device-link `-l`**: sRGB->CMYK devicelink created by linkicc, then transicc -l with float and `-e`.
9. **linkicc**: matrix `{*sRGB cmyk.icc, -x *sRGB *Lab, -x *XYZ *sRGB, -t1 -x *Lab cmyk cmyk *Lab, -k 250 cmyk *Lab, -8, -l, -c0/1/2, -n 33, -r2.1/4.2/4.3/5.0, -b, -a0.5 -t3, -d/-y text}`; compare output `.icc` byte-for-byte with bytes 24..36 (creation date) masked; also compare tag-level (parse both with the Rust reader).
10. **psicc**: `-i` CSA and `-o` CRD for sRGB, Lab, XYZ, gray, CMYK, `-t0..3`, `-b`, `-u`, `-c0..2`, `-n17`; compare text byte-for-byte (watch the date line in PS header, if any, from cmsps2 `time()`).
11. **Error paths**: unknown option, `-v9`, `-c9`, `-m9`, missing profile file, `-l` with `-i`, linkicc with 0 args (exit 0, help), >255 profiles, `-g` without `-p`, device link given without `-l`; compare exit code and stderr message text.
12. **Interactive-ish**: stdin tokens containing `q`, `Q`, `quit`, EOF mid-pixel, token longer than 4095, non-numeric token (atof -> 0).

## Open questions / risks

- Decide replicate-vs-fix for the three latent bugs (MCH13 -> 12; `PutCGATSValues` using InputColorSpace; named color index passed as double in CGATS path).
- `cmsSetAdaptationState` and `cmsSetAlarmCodes` are process-global in C; the Rust API shape for these must be settled by the cmscnvrt/cmsgmt owners before `transicc_core` is ported.
- `%.4g` support for CGATS double format in no_std.
- Creation timestamp source for profiles on wasm.
