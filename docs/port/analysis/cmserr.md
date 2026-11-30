# Porting spec: cmserr (src/cmserr.c, 791 lines)

## 1. Overview and role
cmserr.c is infrastructure, not color math. It holds: version query, portable `strcasecmp` and file-length helpers, the pluggable memory manager (malloc/realloc/free/calloc/dup with a 512MB/2GB safety cap), the per-context sub-allocator (arena of linked chunks freed at once), the error-log dispatcher (`cmsSignalError` with printf-style formatting into a 1024-byte buffer), `_cmsTagSignature2String`, and the registration/chunk-alloc glue for the Mutex, Parallelization and Header plugins. Every other file calls `_cmsMalloc*/_cmsFree/_cmsDupMem/_cmsSubAlloc*/cmsSignalError` (about 130 `cmsSignalError` call sites). No numeric/color computation lives here.

In the Rust port most of this file disappears: the Rust allocator replaces memory plugin + sub-allocator, `Result<T, CmsError>` replaces most error logging, traits replace mutex/parallel/header plugin function pointers. What remains: version constant, `strcasecmp`-equivalent, `tag_signature_to_string`, an optional diagnostic log sink, a size-limit policy, and plugin traits (Parallelization, Header).

## 2. Function inventory
| name | static/exported | C lines | purpose | complexity | porting notes |
|---|---|---|---|---|---|
| cmsGetEncodedCMMversion | exported | 4 | returns LCMS_VERSION (2200) | simple | `pub const LCMS_VERSION: u32 = 2200;` plus fn |
| cmsstrcasecmp | exported | 10 | ASCII-ish case-insensitive compare using toupper, returns difference of uppercased bytes | simple | Reimplement on `&[u8]` with ASCII uppercase (C locale). Return i32 sign/diff matches C. Must stop at NUL in C; Rust slices: treat end as 0 terminator. Used by cmscgats, cmsnamed, cmstypes |
| cmsfilelength (large-file) | exported | 32 | ftello/fseeko length, restores position | simple | Belongs in lcms-std (File::metadata().len() or seek). Not in lcms-core |
| cmsfilelength (small) | exported | 18 | ftell/fseek variant | simple | Same; drop the #ifdef pair |
| _cmsMallocDefaultFn | static | 6 | malloc; NULL if size==0 or > MAX | simple | Replace with `Vec`/`Box` alloc; keep limit check as `check_alloc_size(n)` returning Err (see 4) |
| _cmsMallocZeroDefaultFn | static | 7 | malloc+memset | simple | `vec![0; n]` |
| _cmsFreeDefaultFn | static | 6 | free if non-null | simple | Drop; removed |
| _cmsReallocDefaultFn | static | 6 | realloc with cap | simple | `Vec::resize`/`try_reserve` with cap |
| _cmsCallocDefaultFn | static | 18 | calloc with overflow checks, returns NULL if total==0 | simple | Note quirks in 4 (num*size u32 overflow, division by zero if size==0) |
| _cmsDupDefaultFn | static | 12 | malloc+memmove | simple | `slice.to_vec()` |
| _cmsMemPluginChunk (global) | exported global | 3 | default allocator table for Context0 | simple | Removed |
| _cmsAllocMemPluginChunk | exported (internal) | 14 | per-context chunk init/dup | simple | Removed |
| _cmsInstallAllocFunctions | exported (internal) | 22 | fills allocator table from plugin | simple | Removed |
| _cmsRegisterMemHandlerPlugin | exported (internal) | 32 | register/reset memory plugin | simple | Removed (decision: memory plugin gone) |
| _cmsMalloc / _cmsMallocZero / _cmsCalloc / _cmsRealloc / _cmsFree / _cmsDupMem | exported | ~6 each | dispatch to plugin table | simple | Removed; call sites use Vec/Box |
| _cmsCreateSubAllocChunk | static | 28 | create linked chunk, default 20KB | simple | Removed or arena (see 3) |
| _cmsCreateSubAlloc | exported | 17 | create arena | simple | Removed |
| _cmsSubAllocDestroy | exported | 14 | free arena | simple | Removed (Drop) |
| _cmsSubAlloc | exported | 30 | bump allocate, align, double chunk size | complex (only if emulated) | Do NOT port; ownership by Rust types. Sole behavioral effect: lifetime of context-owned plugin data |
| _cmsSubAllocDup | exported | 16 | arena dup; NULL in -> NULL out | simple | Removed; `Clone` |
| _cmsAllocLogErrorChunk | exported (internal) | 14 | init/dup logger chunk per context | simple | Becomes field init/Clone in Context |
| DefaultLogErrorHandlerFunction | static | 9 | no-op | simple | Default `ErrorLogger` impl that ignores |
| cmsSetLogErrorHandlerTHR | exported | 12 | set handler; NULL -> default | simple | `Context::set_log_handler(Option<Box<dyn LogHandler>>)` |
| cmsSetLogErrorHandler | exported | 4 | same on global (NULL) context | simple | Global default context handler; in no_std prefer no global (see 5) |
| cmsSignalError | exported variadic | 17 | vsnprintf to 1024 buf, call handler | simple | Rust `format_args!`/`alloc::format!`; truncate to 1023 bytes to mirror |
| _cmsTagSignature2String | exported | 13 | 4-byte BE signature -> 5-char string | simple | `fn sig_to_string(sig: u32) -> [u8;4]` / `String`; use `sig.to_be_bytes()` |
| defMtxCreate/Destroy/Lock/Unlock | static | ~25 | default mutex using platform primitives | simple | Removed (mutex plugin removed). lcms-std may use `std::sync::Mutex` internally |
| _cmsMutexPluginChunk, _cmsAllocMutexPluginChunk, _cmsRegisterMutexPlugin | exported | ~50 | mutex plugin glue | simple | Removed |
| _cmsCreateMutex/_cmsDestroyMutex/_cmsLockMutex/_cmsUnlockMutex | exported | ~30 | dispatch; no-op if NULL | simple | Removed. Note NULL-handler semantics = no locking, returns TRUE |
| _cmsParallelizationPluginChunk, _cmsAllocParallelizationPluginChunk | exported | ~15 | chunk init/dup | simple | Becomes `Option<Box<dyn Scheduler>>` + `max_workers`, `worker_flags` in Context |
| _cmsRegisterParallelizationPlugin | exported | 24 | register scheduler, requires SchedulerFn | simple | Trait `Scheduler` (in lcms-core, impl in lcms-std via rayon). NULL resets to 0/0/None |
| _cmsAllocHeaderPluginChunk | exported | 10 | init/dup header plugin chunk (NULL default) | simple | `Option<Arc<dyn HeaderPlugin>>` in Context |
| _cmsRegisterHeaderPlugin | exported | 29 | register ICC header read/write hooks; requires both | simple | Trait `HeaderPlugin { fn icc_version; fn read; fn write }` |

## 3. Data structures and Rust mapping
- `_cmsMemPluginChunkType` (6 fn pointers), `_cmsSubAllocator`/`_cmsSubAllocator_chunk` (linked list of byte blocks): remove. Context-owned data uses ordinary owned Rust values (`Vec`, `Box`, `Arc`). No arena needed; if an arena is ever wanted use `Vec<Vec<u8>>`, but pointers into it are never required in safe Rust.
- `_cmsLogErrorChunkType { LogErrorHandler }` -> `Context.logger: Box<dyn Fn(&Context/ContextId, u32 code, &str) + Send + Sync>` or trait `LogHandler`. Context duplication clones it, so store as `Arc<dyn LogHandler>`. Default = no-op.
- `_cmsMutexPluginChunkType`: removed. Thread safety via `Arc`/`Mutex` in lcms-std; core is `Send+Sync` by construction.
- `_cmsParallelizationPluginChunkType { MaxWorkers, WorkerFlags, SchedulerFn }` -> `struct ParallelConfig { max_workers: u32, worker_flags: u32, scheduler: Option<Arc<dyn Scheduler>> }`. The scheduler callback in C takes a `_cmsTRANSFORM*` plus input/output pointers and a stride/count description (see lcms2_plugin.h); trait must be defined jointly with the transform unit (cmsxform).
- `_cmsHeaderPluginChunkType { ICCVersion, ReadPtr, WritePtr }` -> `Arc<dyn HeaderPlugin>`. Read/Write take the profile header struct; this couples to cmsio0 (header types).
- `cmsContext` (void*) -> `&Context` / `ContextId` newtype; NULL context (global Context0) becomes `Context::default()` or an `Option<&Context>`. Decide once for the whole port.
- Error codes: `cmsSignalError` ErrorCode u32 (cmsERROR_* constants) -> `#[repr(u32)] enum ErrorCode` with `from_u32`. Functions return `Result<T, CmsError{code, msg}>`; also optionally call the log sink for parity.

## 4. Numeric fidelity notes
No float/fixed-point. Behaviors to preserve:
- Allocation caps (affect which malformed profiles are rejected, so differential tests on fuzz inputs depend on them):
```c
#ifdef CMS_LARGE_FILE_SUPPORT
#   define MAX_MEMORY_FOR_ALLOC  ((cmsUInt32Number)(1024U*1024U*2048U))   // 2 GiB
#else
#   define MAX_MEMORY_FOR_ALLOC  ((cmsUInt32Number)(1024U*1024U*512U))    // 512 MiB
#endif
```
  Default build = large-file support is usually undefined -> 512 MiB. Pick a single constant (`MAX_MEMORY_FOR_ALLOC = 512<<20`) and apply to every size-driven allocation that was previously `_cmsMalloc(ctx, size)` with a size taken from file data (tag sizes, CLUT sizes, table entries). Malloc rejects `size==0` (returns NULL) AND `size > MAX`; realloc and dup reject only `> MAX` (dup of 0 -> malloc(0) -> NULL!). Calloc returns NULL when `num*size == 0`. Rust ports must keep "zero-size allocation fails" where callers treat NULL as an error (e.g. a 0-byte tag read fails); verify per call site.
- Calloc overflow logic (quirks):
```c
cmsUInt32Number Total = num * size;   // u32 wrapping
if (Total == 0) return NULL;
if (num >= UINT_MAX / size) return NULL;   // note: stricter than needed
if (Total < num || Total < size) return NULL;
if (Total > MAX_MEMORY_FOR_ALLOC) return NULL;
```
  `num >= UINT_MAX/size` also rejects some valid sizes (e.g. size=1, num=0xFFFFFFFF), irrelevant due to the 512MiB cap. Rust: use `u32::checked_mul` then cap; result equivalent for all cases except size==0 (C: division by zero is avoided because Total==0 returns first).
- `cmsstrcasecmp` exact semantics:
```c
while (toupper(*us1) == toupper(*us2++))
    if (*us1++ == '\0') return 0;
return (toupper(*us1) - toupper(*--us2));
```
  Returns difference of uppercased unsigned bytes (can be any int, not just -1/0/1). Callers only test `== 0` or sign. toupper is locale-dependent in C; fix to ASCII (C locale) in Rust. Bytes >= 0x80 compared unchanged.
- `cmsSignalError`: `vsnprintf(Buffer, 1024-1, ...)` -> message truncated at 1023 bytes. Handler receives the truncated text. Keep truncation (char-boundary safe) if logs are compared.
- `_cmsTagSignature2String`: `_cmsAdjustEndianess32(sig)` then memmove 4 bytes. On little-endian this yields the characters in the order of the big-endian value, i.e. `sig.to_be_bytes()`. Must be endian-independent in Rust (wasm32 is LE). Non-printable bytes are copied as-is; terminator at [4].
- Sub-allocator alignment: `_cmsALIGNMEM(x) = (x + (ALIGN-1)) & ~(ALIGN-1)` with ALIGN=sizeof(void*) (4 on wasm32, 8 on x64). Only relevant to memory layout, not output. Drop.
- `cmsGetEncodedCMMversion` returns 2200 for this tree (LCMS_VERSION in include/lcms2.h).

## 5. wasm32 / no_std concerns
- `std::fs`/`FILE*`: `cmsfilelength` goes only in lcms-std; lcms-core has no file I/O. lcms-wasm uses memory buffers.
- `u32` size parameters: on wasm32 `usize` is 32-bit; the 512 MiB cap is below the 4 GiB address space but wasm memory growth may fail earlier. Use `Vec::try_reserve_exact` and map failure to an `Err(OutOfMemory)` instead of abort, to mimic NULL return.
- Global state: C has `_cmsMemPluginChunk`, `_cmsLogErrorChunk`, `_cmsMutexPluginChunk`, `_cmsParallelizationPluginChunk`, plus function-local statics (`LogErrorChunk`, `MutexChunk`) = Context0 defaults. In no_std avoid mutable globals; put everything into `Context` (with a `Context::default()` playing Context0). `cmsSetLogErrorHandler(fn)` (legacy, global) either dropped or implemented in lcms-std with `static RwLock`/`OnceLock`; in lcms-wasm, forward to `console.error` via a JS closure in the logger trait.
- Threads/mutex: removed from core; rayon scheduler only in lcms-std, absent on wasm32-unknown-unknown (no threads unless atomics+SharedArrayBuffer). `Scheduler` trait must be optional, default `None` = serial.
- Variadic printf: replaced by `core::fmt::Arguments` -> `alloc::string::String`. `%s`, `%d` formatting only used in messages; message texts need not match byte-for-byte except where tests compare logs.
- `toupper`/`ctype`: use `u8::to_ascii_uppercase` (core).
- `va_list`, `FILE`, `ftello`, `_ftelli64`, `off_t`: no equivalents needed.
- No SIMD, no time, no platform ifdefs besides CMS_IS_WINDOWS_ in filelength.

## 6. Proposed port units
Most of the file is deleted by design; effective work is small.
1. **cmserr_core** (simple, ~80 C LOC kept): `cmsGetEncodedCMMversion`, `cmsstrcasecmp`, `_cmsTagSignature2String`, `MAX_MEMORY_FOR_ALLOC` + helper `check_alloc_size`/`try_alloc_zeroed`/`try_dup` (encoding malloc/calloc/dup quirks), `ErrorCode` enum + `CmsError`. Module `lcms_core::err`. No dependencies except `_cmsAdjustEndianess32` (cmsplugin; trivial).
2. **cmserr_logging** (simple, ~80 C LOC): `cmsSetLogErrorHandler[THR]`, `cmsSignalError`, default handler, `LogHandler` trait, truncation to 1023 bytes. Depends on Context type (cmscontext unit).
3. **cmserr_plugins** (simple, ~120 C LOC): Parallelization (`Scheduler` trait, `ParallelConfig`, register/reset semantic) and Header plugin (`HeaderPlugin` trait, register requires both read & write). Depends on Context, and on cmsxform (transform types for Scheduler signature) and cmsio0 (header struct).
4. **cmserr_std** (simple, ~50 C LOC, lcms-std): `cmsfilelength` equivalent, Mutex-based helpers if needed. 
Removed without port: all memory plugin code, all sub-allocator code (~330 C LOC), mutex plugin code (~110 C LOC).
All units simple; there is no numerically subtle code.

## 7. Suggested differential tests
- `cmsstrcasecmp`: random ASCII/UTF-8 byte pairs (including bytes >=0x80, embedded different lengths, empty strings) compare sign and exact integer value against the C build via a thin harness.
- `_cmsTagSignature2String`: all 4 bytes patterns from a sample of ~1e6 random u32 plus all printable ASCII signatures; compare 5-byte output.
- `cmsGetEncodedCMMversion`: equals 2200.
- Allocation policy: table test of (size) in {0, 1, 512MiB, 512MiB+1, u32::MAX} against C `_cmsMalloc`/`_cmsRealloc`/`_cmsDupMem`, and (num,size) pairs for `_cmsCalloc` including (0,x), (x,0), overflow pairs, (65536,65536), (1<<16, 1<<13); compare null/non-null decision with the Rust `Result`.
- `cmsSignalError`: install handler in both implementations, emit messages of length 0, 1022, 1023, 1024, 5000 and with `%d/%s/%08X` formats; compare received (code, text), including truncation.
- Error-path integration: fuzz corpus of malformed ICC profiles (tag size huge, CLUT dims huge) verifying C and Rust agree on accept/reject, since the 512MiB cap drives rejection.
- Plugin registration semantics: register scheduler/header plugin with a missing callback -> false; NULL -> reset; double registration replaces values (header: keeps same chunk, overwrites fields).
