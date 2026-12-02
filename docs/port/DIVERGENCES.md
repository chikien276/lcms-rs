# Divergences from the C library

Each entry names the unit that introduced it. Code carries a matching `DIVERGENCE(<unit>)` comment.
Policy: PLAN.md section 4.2 (D10). Only undefined behaviour and memory-safety fixes are listed here.

## lut-core-stages (lcms-core/src/lut/stage.rs)

1. **Channel cap on stage constructors.** `Stage::alloc_identity`, `alloc_tone_curves`,
   `alloc_identity_curves`, `alloc_matrix` (rows and cols) and `alloc_clip_negatives` return `Err(Range)`
   when a channel count exceeds `MAX_STAGE_CHANNELS` (128). C accepts these, but the stage evaluators and
   pipeline buffers are 128 entries, so C overflows them during evaluation.
2. **Short input slices.** `alloc_tone_curves` (curve list shorter than `n`) and `alloc_matrix` (matrix
   shorter than `rows*cols`, or offset shorter than `rows`) return `Err(Range)`. C reads past the array (UB).
3. **CubeSize with out-of-range `b`.** `cube_size(dims, b)` returns 0 when `b > dims.len()`. C reads past
   the array (UB).

## intrp-16-1d-3d (lcms-core/src/intrp/k16.rs)

1. **Bounds-clamped table reads.** All table reads go through `at()`, which clamps an out-of-range index to
   the last element (0 for an empty table). C reads out of bounds when a single-node (`Domain == 0`)
   dimension adds a stride to the upper-node offset, or when the caller supplies a too-small table (UB). In
   the `Domain == 0` case the extra neighbour is multiplied by a zero fraction, so results match C
   (verified bit-exact by the differential tests).
2. **Large 1D tables.** For a 1D table with more than 32768 entries C overflows `int` in the fixed-point
   index math and crashes (SIGBUS observed at 65535 nodes). Rust wraps the arithmetic like C but the
   clamped read keeps it memory safe, so it does not crash. Not covered by differential tests.

## intrp-float-1d-3d (lcms-core/src/intrp/kf32.rs)

1. **One-past-the-end upper node (D6).** When `fclamp(in) < 1.0` but `fclamp(in) * Domain` rounds up to
   exactly `Domain` (e.g. 0.99999994 with Domain 32 or 33), C adds `opta` for the upper node and reads one
   node past the table (UB). Rust drops the upper-node offset when the cell index is `>= Domain`
   (`upper_off`). The fractional weight is 0 there, so the result equals C when C happens to read a finite
   value. The same guard covers `Domain == 0` single-node dimensions. The differential tests skip these
   inputs (`hits_d6` in `lcms-diff/tests/intrp_kf32.rs`).

## mlu-store (lcms-core/src/named/mlu.rs)

1. **`add_block` 32-bit overflow guard.** C keeps pool offsets and lengths as `cmsUInt32Number` and wraps
   when the pool exceeds 4 GiB. Rust returns `false` if the offset or length (in bytes) does not fit in
   `u32` or `off + len > u32::MAX`. Unreachable in practice.
2. **`set_wide` without a NUL terminator.** C reads past the end of the buffer via `mywcslen`. Rust reads up
   to the first NUL or the end of the slice (see mlu-codec item 1).

## mlu-codec (lcms-core/src/named/codec.rs)

1. **`wcslen` without a NUL.** C `mywcslen` reads past the end of the buffer (UB). Rust returns the slice
   length when no NUL is present.
2. **`encode_utf8` output bound.** C writes while `size + n < max_chars` and trusts the caller's
   `max_chars` to match the buffer. Rust additionally bounds every write by `out.len()`, so a
   too-small buffer cannot be overrun. Output is identical when `max_chars <= out.len()`.

## Fidelity notes (not divergences from C-defined behaviour)

- core-error-log (`error.rs`, `truncate_message`): when truncating a log message to the maximum length, the
  cut moves back to a UTF-8 char boundary. C may split a multi-byte character. Identical for ASCII.
- core-cfmt (`cfmt.rs`): width and precision are capped at `MAX_FIELD` (C allows up to `INT_MAX`). Callers
  truncate to 4095 bytes anyway.

## mlu-get
- `Mlu::get_wide_best` bounds-checks the pool on the exact-match path too (C checks only on the fallback path); unreachable for MLUs built via the setters.
- `get_utf8` / `get_wide_bytes` bound writes by the Rust slice length; C would write the terminator past a buffer whose byte size is not a multiple of 4.

## intrp-nd
- Table reads in the 16-bit 4..15-input evaluators are bounds-clamped (last entry), like intrp-16-1d-3d; no result change for valid tables.
- Float evaluators drop the upper-node offset when `floor(fclamp(in)*Domain) >= Domain` (same guard as intrp-float-1d-3d); C would read past the table there, weight is 0. The diff test skips those inputs.

## namedcolor-list (lcms-core/src/named/ncl.rs)
1. **Refused append keeps the list.** C's `GrowNamedColorList` frees the color array when the 65537th color is appended, but leaves `nColors` at 65536, so every later call reads freed memory. Rust returns `false` and leaves the list unchanged. The C list cannot be read back after the refusal, so the differential test compares counts only at that point.
2. **Short colorant slice on append.** C reads `cmsMAXCHANNELS` (16) entries from the caller's `Colorant` array. Rust reads `colorant_count` entries from the slice, and uses 0 for any entry the slice does not have. Full-length input matches C exactly.

## alpha-convert (lcms-core/src/alpha/convert.rs)

1. **Short sample slices are a no-op.** Every converter takes `dst: &mut [u8]` and `src: &[u8]`. When a slice is
   shorter than the sample width, the converter leaves `dst` untouched. C reads or writes past the buffer there
   (undefined behaviour). Callers that pass full samples see no difference, and the differential tests always pass
   full samples.

## alpha-quantize-extra (lcms-core/src/alpha/extra.rs)

1. **Bounds-checked buffer access in `handle_extra_channels`.** C does raw pointer arithmetic and reads or writes out of bounds when the buffers are too small. Rust checks every offset and returns `Err(Range)` at the first access outside the slices (samples already copied stay copied). Valid input is unchanged.
2. **`in == out` becomes an `in_place: bool` argument.** `&[u8]` and `&mut [u8]` cannot alias, so the caller says whether the C pointer-equality test would hold.
3. **Errors are returned.** C returns void and silently skips (signalling `UnknownExtension` only for an unknown width). Rust returns `Result`; callers discard it to keep the C behaviour.

## unroll16-fixed (lcms-core/src/pack/unroll16.rs)

1. **Reads past the end of the buffer give 0.** The fixed 8-bit and 16-bit unrollers (`Unroll4Bytes*`,
   `Unroll3Bytes*`, `UnrollLabV2_*`, `Unroll1*`, `Unroll2*`, `Unroll4Words*`, `Unroll3Words*`, ...) read
   `buf[pos..pos+n]` without a bounds check in C. When the caller supplies fewer bytes than the pixel needs, C
   reads out of bounds (UB). Rust reads 0 for each missing byte, so it never panics. For in-range input the
   output is identical, and the differential tests always pass a full pixel.

## cmssm-gbd
- `cmsGDBCompute(hGBD, dwFlags)` -> `Gdb::compute()` (unused `dwFlags` dropped; always `Ok`). Not a numeric divergence; API shape only.
- NaN Lab input: C is UB (`(int)floor(NaN)`), Rust `as i32` saturates to 0. Untested by design.

## intrp-params-factory (lcms-core/src/intrp/mod.rs)
1. **Zero node count rejected.** `InterpParams::new` and `new_uniform` return `Err(Range)` when any `nSamples[i]` is 0. C accepts it, so `Domain = nSamples - 1` wraps to 0xFFFFFFFF and the evaluators index far out of bounds (UB). Rust does not compute the params. Not covered by the C differential tests (C has no defined output).
2. **Short `nSamples` slice rejected.** `InterpParams::new` returns `Err(Range)` when `n_samples` has fewer than `n_in` entries. C reads past the caller's array (UB). Full-length input matches C exactly.

## unroll-to-float (lcms-core/src/pack/unroll_float.rs)
1. **Zero channels with SwapFirst.** `Unroll8ToFloat`, `Unroll16ToFloat`, `UnrollFloatsToFloat` and `UnrollDoublesToFloat` run `memmove(&wIn[0], &wIn[1], (nChan-1)*sizeof(float))` and `wIn[nChan-1] = tmp` when `Extra == 0 && SwapFirst`. With `nChan == 0` that underflows (UB, crashes the C build). Rust skips the rotation. Unit-tested only; the C differential tests exclude this format.

## pack16-3ch-1ch (lcms-rs/lcms-core/src/pack/pack16_3ch_1ch.rs)
1. **Stores past the end of the buffer are dropped.** `Pack3Bytes*`, `Pack3Words*` and `Pack1*` write `buf[pos..pos+n]` without a bounds check in C. When the caller's buffer is shorter than the pixel, C writes out of bounds (UB). Rust writes each in-range byte and drops the rest, and still returns the full advanced position. For buffers that hold the whole pixel the output is identical. Same convention as `pack16-4ch-6ch-lab`.

## unroll16-generic
- `UnrollAnyWordsPremul` / `UnrollPlanarWordsPremul` with `T_EXTRA == 0` and not ExtraFirst (DoSwap^SwapFirst == 0; with ExtraFirst C reads word 0, which Rust matches): C reads the alpha word at `[nChan]` (one word past the pixel, undefined content / possible OOB). Rust takes alpha = 0xFFFF (alpha_factor 0x10000, un-premultiply is the identity) and never reads out of bounds. Marked `DIVERGENCE(unroll16-generic)`. Differential tests exclude this case. Byte unrollers (`Premul && Extra == 0`) keep C behaviour (alpha_factor = 1).

## pack16-3ch-skip1 (lcms-rs/lcms-core/src/pack/pack16_3ch_skip1.rs)
1. **Stores past the end of the buffer are dropped.** `Pack3BytesAndSkip1*` and `Pack3WordsAndSkip1*` write `buf[pos..pos+n]` (and skip the padding without writing it) without a bounds check in C. When the caller's buffer is shorter than the pixel, C writes out of bounds (UB). Rust writes each in-range byte and drops the rest, and still returns the full advanced position (`pos + 4` or `pos + 8`). For buffers that hold the whole pixel the output is identical, and the differential tests always pass a full pixel. Same convention as `pack16-4ch-6ch-lab` and `pack16-3ch-1ch`.

## pack-from-float-generic
- nChan == 0 with SwapFirst and Extra == 0: C underflows the memmove length (UB); Rust does nothing. Unreachable via the formatter lookup (T_CHANNELS == 0 yields no formatter).

## pack16-4ch-6ch-lab (lcms-rs/lcms-core/src/pack/pack16_fixed.rs)
1. **Out-of-range stores are dropped.** The 16 fixed packers (`Pack6*`, `Pack4*`, `PackLabV2_*`, `PackALabV2_8`) write
   their bytes with a bounds check. A byte past the end of the output slice is skipped, and the return value still
   advances by the pixel size, as in C. C writes past the buffer there (undefined behaviour). Output is identical when
   the slice holds the whole pixel, which the differential tests always provide.

## pack-half

- `unroll_half_to16`/`unroll_half_to_float`/`pack_half_from16`/`pack_half_from_float`: nChan == 0 with Extra == 0 and SwapFirst is UB in C (memmove of nChan-1); Rust treats it as a no-op.

## io0-profile-struct (lcms-core/src/profile/accessors.rs, lcms-core/src/profile/mod.rs)

1. **Tag-directory getters at index == TagCount (D22).** `cmsGetTagSignature` and `cmsGetTagOffsetAndSize` check
   `n > TagCount`, so index `TagCount` passes. C then returns the zeroed slot: signature 0, and for offset and
   size TRUE with `(0, 0)`. Rust returns `None` for every `n >= TagCount` (`tag_signature`, `tag_offset_and_size`).
   Indices past the end return 0 or FALSE in C, so they match in value. The only observable change is the
   TRUE `(0, 0)` at `n == TagCount`. The differential test `tag_getters_match_c_except_index_equal_to_count`
   pins this.
2. **Placeholder creation date without a clock (D13).** C `cmsCreateProfilePlaceholder` stamps `Created` with the
   wall clock (`_cmsGetTime`). `Profile::placeholder(ctx)` has no clock and sets the zero `DateTime`. Callers that
   need C's output use `Profile::placeholder_with_clock(ctx, clock)`, which is the one the differential tests use.

## cgats-charclass-strings (lcms-core/src/cgats/strings.rs)

1. **`BuildAbsolutePath` with MaxLen 0.** C writes `buffer[MaxLen - 1]` = `buffer[-1]` (undefined behaviour). Rust returns `None` (C `FALSE`) for both the absolute and the relative branch. The differential test does not compare MaxLen 0.
2. **Too-long result is cut to MaxLen - 1.** C's relative branch calls `strncpy(tail + 1, rel, MaxLen - len)`, which writes one byte past the buffer, and when `rel` is too long it leaves no terminator inside the buffer (undefined to read). Rust always terminates the result inside the buffer, at most `MaxLen - 1` bytes. Results that fit are identical; the differential test checks the cut form against C's first `MaxLen - 1` bytes.

## intents-registry (noted by reviewer)
- Plug-in intent description is cut at a UTF-8 char boundary <= 255 bytes (`Context::register`, context.rs, owned by core-context); C `strncpy` copies 255 raw bytes and may split a multibyte char. Result can be up to 3 bytes shorter than C for non-ASCII descriptions. ASCII is identical.

## cgats-keylist
- `KeyVal` gains `next_subkey: Option<usize>` (index of the C `NextSubkey` link). Representation only: C links a new subkey node to the list tail even when the tail has another keyword, and later lookups follow that link, so a `Vec` order model alone would not be bit-identical. Behaviour matches C (differential test, 20k random sequences).
- `add_to_list` returns `Err(DuplicateKey)` instead of calling `SynError`; the caller reports it. `add_available_property` / `add_available_sample_id` set `it8.sy = SynError` but emit no message.

## types-core
- `convert_utf16_to_utf32` (tagtypes/common.rs): DIVERGENCE(types-core) returns a `Range` error if the caller's output slice is too short for the decoded characters; C would write past the buffer. Never reachable with correctly sized buffers.

## lut-stage-clut (lcms-core/src/lut/clut.rs)

1. **Output channel cap and short tables.** `Stage::alloc_clut_*` reject `output_chan > 128` (MAX_STAGE_CHANNELS), where C overflows its 128-entry sampler/eval buffers, and a `table` slice shorter than the node count, where C reads past `Table`. Accepted inputs behave as C.
2. **Allocation cap.** Tables above 512 MiB (`MAX_MEMORY_FOR_ALLOC`) fail with `Err` as the C allocator would return NULL.
3. **CLUTElemDup.** `Clone for Stage` shares the `Arc` table and `sample_clut_*` copies on first write, so a clone is observably independent, as with the C deep copy.
4. **Sampling a CLUT of the other table type.** `sample_clut_16bit` on a float CLUT (and the reverse) returns false; C reads the wrong union member.
5. **SliceSpace samplers** receive an empty output slice where C passes `Out == NULL`.

## gamma-curve
- `AllocateToneCurveStruct` (`ToneCurve::allocate`): a parametric segment of unknown type returns `Err(UnknownExtension)` at build time; C leaves `Evals[i]` NULL and crashes at evaluation.
- `cmsBuildParametricToneCurve`: fewer parameters than the type needs returns `Err(Range)`; C reads past `Params`.
- `cmsBuildTabulatedToneCurveFloat`: empty input returns `Err(Range)` (C returns NULL).
- Replicated quirk: `EvalSegmentedFn` maps -Inf to `PLUS_INF` as well (C `isinf(Out)` is true for both signs).

## cgats-lexer
- `get_val`: C writes `Buffer[max] = 0`, one byte past the buffer (overflow). Not reproduced. `// DIVERGENCE(cgats-lexer)`.
- `get_val`: an invalid `DoubleFormatter` (UB in C) falls back to `%.10g`. `// DIVERGENCE(cgats-lexer)`.
- `SynError` text goes to the optional `It8::ctx` log sink and to `It8::last_error` instead of the context error handler. Truncation (254-byte message, 1022-byte total) is kept.

## ps2-writer-static (lcms-core/src/ps2/emit.rs)

1. **Quantity clamp in `build_colorant_list`.** C reads `Out[j]` for `j < min(nColorant, 16)` without checking
   the array length, so a caller that passes fewer values than `nColorant` reads past the array (UB). Rust
   stops at `out.len()`. The C callers always pass at least `nColorant` values, so the output is unchanged.

## gamma-reverse-analysis (lcms-core/src/gamma/reverse.rs)
- `ToneCurve::is_descending`: an empty table (UB in C, reads `Table16[-1]`) returns `false`. Unreachable via the public builders.

## types-text-desc
- `type_text_read` (tagtypes/text.rs): rejects `SizeOfTag > io.reported_size()` before allocating (C allocates `SizeOfTag+1` first and fails at the read). Same accept/reject outcome for memory handlers; only the failure point differs.

## types-scalars-1 (lcms-core/src/tagtypes/scalars.rs)

1. **Short colorant order values are refused.** C `Type_ColorantOrderType_Write` and `_Dup` always read 16 entries from the
   `cmsUInt8Number` buffer. `ColorantOrderHandler::write` and `dup` return `Err(Range)` when the `TagValue::ColorantOrder`
   holds fewer than 16 bytes, instead of reading past the array (UB). Values produced by `read` always have 16 entries, and
   a longer value uses its first 16 entries, as in C.
2. **Array item counts are bounds-checked.** C `Type_UInt8_Write`, `Type_UInt32_Write`, `Type_UInt64_Write` and the three
   `_Dup` functions read `Value[i]` for `i < nItems` without checking the array length. The Rust handlers return
   `Err(Range)` when `n_items` is larger than the vector (UB in C).

## types-mpe-matrix-clut (lcms-core/src/tagtypes/mpe_mc.rs)

1. **Malformed stage payloads are refused by the element writers.** `write_matrix` and `write_clut` return `Err`
   when the stage is not a matrix or CLUT, when a matrix's coefficient or offset array is shorter than its channel
   counts, or when a CLUT table is not `F32` or is shorter than `n_entries`. C reads past those arrays (undefined
   behaviour), or reads the wrong union member for a CLUT with 16-bit values. Valid stages write the same bytes as C.
   `// DIVERGENCE(types-mpe-matrix-clut)`.

## types-scalars-2 (lcms-core/src/tagtypes/scalars2.rs)
1. **u16Fixed16 write saturates.** `u16f16_encode` is `floor(v*65536+0.5) as u32`. C's double-to-u32 cast is UB for negative values and for values at or above 65536.0. x86-64 wraps, arm64 saturates, and Rust saturates (PLAN D9). The differential tests use in-range values only, and unit tests pin the saturating behaviour.
2. **s15Fixed16 write saturates.** Values outside `[-32768, 32768)` go through `double_to_s15f16`, which saturates (PLAN D9). C's double-to-i32 cast is UB there. Same test policy as item 1.
3. **Array write and dup count checks.** `write` of fixed arrays (`S15Fixed16Type`, `U16Fixed16Type`) and `dup` refuse `n_items` above the array length with `Err(Range)`. C reads `Value[i]` for `i < nItems` without a bounds check (UB).
4. **Signature dup count.** `SignatureType::dup` accepts only `n_items == 1`. C copies `n * 4` bytes from a single-signature allocation, so any other count reads past it (UB). C's zero count returns NULL, and so does Rust (`Err`).

## cgats-container-api (lcms-core/src/cgats/api.rs)
1. **`get_data_format` bounds.** C `GetDataFormat(it8, n)` returns `DataFormat[n]` with no bounds check, so an `n` outside `0..=nSamples` reads past the array (UB). Rust returns `None` for any `n` outside the array. `// DIVERGENCE(cgats-container-api)` at the function. The differential test (`lcms-diff/tests/cgats_api.rs`) compares only in-range indices with C.
2. **Getters do not log an out-of-range table.** C `GetTable` signals `Table n out of sequence` and returns `Tab[0]` when `nTable` is out of range. The `&self` getters (`get_sheet_type`, `get_property*`, `get_data_format`) fall back to `Tab[0]` without the log. `n_table` only moves through `set_table`, so this path is not reachable through the API. Setters still go through the lexer's `get_table`, which does log.
3. **Fidelity note, not a divergence: duplicate key text and NaN sign.** `set_property_*` and `set_comment` report a duplicate `NUMBER_OF_FIELDS` / `NUMBER_OF_SETS` with the C `SynError` text, `duplicate key <KEY>`. The `-nan` vs `nan` text of a NaN depends on the host libc (glibc vs macOS). The differential test compares both modulo that sign (see core-cfmt).

## types-curves (lcms-core/src/tagtypes/curves.rs)

1. **`para` write of a table-only curve.** `Type_ParametricCurve_Write` reads `Segments[0]` without checking the
   segment count. A curve with no segments (a `curv` table, or `cmsBuildTabulatedToneCurve16`) makes C
   dereference a NULL segment array, which crashes. Rust returns `Err(UnknownExtension)` with the same message
   as for a multi-segment or inverted curve, and writes nothing. The C writer is never called on such a curve in
   the differential tests. `DecideCurveType` never routes a table-only curve to `para`, so this is reachable only
   through an explicit `para` write.

## types-cicp-mhc2 (lcms-rs/lcms-core/src/tagtypes/video.rs)
- `type_mhc2_write`: DIVERGENCE(types-cicp-mhc2). C writes `CurveEntries` values from each curve array without checking its length (out-of-bounds read when a curve is shorter). Rust returns `Err(Range)` when any of the three curves holds fewer than `curve_entries` values. Callers that pass correctly sized curves get the same bytes.

## types-ps-misc (lcms-core/src/tagtypes/misc.rs)
1. **Screening write with more than 16 channels.** `write_screening` returns `Err(Range)` before writing anything. C writes `nChannels` entries from the 16-slot `cmsScreening.Channels` array, so a larger count reads past it (UB). The read path clamps to 15, so only a hand-built `Screening` can reach this.
2. **Stream check before the CrdInfo string allocation.** `read_count_and_string` returns `Err` when `Count` is larger than the bytes left in the stream, before it allocates `Count` bytes. C allocates `Count + 1` bytes first and then fails on the short read. The result is the same `Err`. Avoiding the allocation matters on wasm32, where a multi-gigabyte request aborts.

## io0-header-rw
- DIVERGENCE(io0-header-rw) `Profile::open_mem` / `open_io` use `Profile::placeholder` (zero creation date) because they take no clock (D13, same as io0-profile-struct). For a header that is read, `Created` is overwritten from the file, so open_mem matches C exactly. Only `open_io(.., write = true)` keeps the zero date where C has the wall clock.
- DIVERGENCE(io0-header-rw) `_cmsReadHeader` takes the I/O handler out of `Profile::io` while it runs (the header plugin hook gets it as a separate argument), so `p.io` is `None` inside `HeaderHandler::read`. Restored afterwards.

## types-dict-elems

- `write_one_mluc` with `mlu == None` and an unallocated column: C dereferences NULL, Rust does nothing. Unreachable from `Type_Dictionary_Write`.

## gamma-smooth
- `ToneCurve::smooth` does not log the C `cmsSignalError` messages (Non-Monotonic, Degenerated, Too many points, ...) because the curve has no context; return values and table contents are identical to C.

## ps2-gamma-clut

- `PsSampler::sample` (ps2/clut.rs): C writes `nOutputs` white end-point values of the fixup colour space into `Out` even when that exceeds the CLUT's own output count (stack buffer of 128 entries). Rust copies at most `out.len()` values. Not visible for CLUTs whose output count matches the space (the only C callers).

## io0-tag-dir (lcms-rs/lcms-core/src/profile/tagdir.rs)

1. **Cyclic tag-link chains terminate (`search_tag`).** C `_cmsSearchTag` loops forever when a chain of
   `TagLinked` entries returns to a signature it already visited (for example A -> B -> A, or a self link).
   Rust follows at most `MAX_TABLE_TAG` links and then returns `None` (not found), with a
   `CorruptionDetected` warning. An acyclic chain never has that many links, so valid profiles are unaffected.
   The same applies to `tag_true_type`, which follows links. The differential tests never call C on a cyclic chain.
2. **Decoded payload without a type handler is freed (`delete_tag_by_pos`).** C frees a decoded (cooked) payload
   only when the slot has a type handler. Without one, the payload pointer is kept and leaks. Rust drops the
   payload in every case. No API path produces a decoded payload without a handler.
3. **Out-of-range positions are ignored (`delete_tag_by_pos`, `free_one_tag`).** C indexes its fixed arrays
   directly, so an index at or past 100 reads out of bounds (undefined behaviour). Rust returns without change.
   Indices below `TagCount` behave as in C.

## cgats-dataset (lcms-rs/lcms-core/src/cgats/data.rs)
- `set_data_format` with a negative column: `cmsIT8SetDataFormat` asserts `n >= 0` (`_cmsAssert`, aborts the process in C). Here a negative column takes the `SetDataFormat` error path: `SynError "Invalid or more than NUMBER_OF_FIELDS fields."`, returns `false`. `// DIVERGENCE(cgats-dataset)`.
- `get_data_row_col`: C indexes `Data` with the current `nSamples`. When `NUMBER_OF_FIELDS` was added after the grid was allocated, the index can pass the array (C reads past it). Here the lookup returns `None`. `// DIVERGENCE(cgats-dataset)`.
- `set_data_row_col`: the same out-of-allocation case, where C writes past the array. Here it is a `SynError` (`Patch <n> sample <m> is outside the allocated data`) and returns `false`. `// DIVERGENCE(cgats-dataset)`.
- Formatters with no conversion (for example `abc`, `100%%`) print their literal text, as C does (well defined). `format_with_formatter` in data.rs does this. The lexer's `get_val` and `cgats-container-api`'s `format_double` still fall back to `%.10g` for these formatters, so they differ from C and from this unit. Open issue for those two units (not changed here).
- Formatters with a malformed conversion are UB in C. They fall back to `%.10g`, as in DIVERGENCE(cgats-lexer).
- `enum_property_multi` replicates the C bug D14 (every entry is the first node's subkey). Not a divergence, listed for reviewers.
- `cmsIT8SetData` on a table with no grid calls `cook_pointers`, which is `todo!("STUB(cgats-parser)")` until cgats-parser lands. Not a divergence.

## types-mpe-dispatch
- `MpeIgnoredHandler::write`/`dup` (the `bACS`/`eACS` rows): C calls a NULL `WritePtr`/`DupPtr` (crash if ever reached); Rust returns `Err`. `// DIVERGENCE(types-mpe-dispatch)`.
- Plug-in MPE handlers cannot express "ReadPtr == NULL" except by returning `TagValue::Custom(Box<MpeSkip>)`.

## opt-evaluators-basic (lcms-rs/lcms-core/src/opt/eval.rs)
- `Prelin16::alloc` returns `Err(Range)` where C reads past its arrays (undefined behaviour): more than 15 input channels or 16 output channels (C's fixed `MAX_INPUT_DIMENSIONS` / `cmsMAXCHANNELS` buffers), a `curves_in` or `curves_out` slice shorter than the channel count, or a CLUT whose input count differs from `n_in` or whose output count is below `n_out`. `// DIVERGENCE(opt-evaluators-basic)`.
- `Curves16Data::eval8` / `eval16` clamp the index to the last table entry. C reads past the table when the table is not the 256 or 65536 entries its evaluator expects, which only a hand-built `OptEval` can cause. `// DIVERGENCE(opt-evaluators-basic)`.
- `all_curves_are_linear` returns `false` for a curve set with fewer curves than its output channels. C reads past the array (undefined behaviour). `// DIVERGENCE(opt-evaluators-basic)`.
- Note for `lut-pipeline` (not a divergence of this unit): C `cmsPipelineDup` copies `Eval16Fn` and `Data` unconditionally, and only the `DupDataFn` is skipped when it is NULL. So a duplicated pipeline keeps its optimized evaluator, which points at the original's data. `lut/pipeline.rs` `dup()` drops the evaluator when `box_clone()` returns `None`, which differs from C. Every `OptEval` variant returns `Some`, so this unit is not affected.

## io0-tag-rw
- `Profile::io` is now `Option<RefCell<Box<dyn IoHandler + Send>>>` so `read_tag(&self)` can seek and read. `io_handler()` returns a `Ref` guard. `// DIVERGENCE(io0-tag-rw)`.
- C `cmsReadTag` frees the cached/raw payload on its error path. `&self` cannot, so a failed `read_tag` keeps the payload (C then segfaults on a later `cmsReadRawTag` of that tag when there is no IO handler). `TagSlot::read_handler` (new, `OnceCell`) records the handler a lazy read selects, as C sets `TagTypeHandlers[n]`; `tag_true_type` and the directory dump consult it.
- Error-vs-NULL: failures return `Err` with a code; a missing tag is `Ok(None)`. `read_raw_tag` returns the bytes (the C size query is `len()`), and a failing handler read reports `CorruptionDetected` as C does.
- `write_tag` with an empty `supported_types` list and no `decide_type` is an `Err` (C reads out of bounds).

## cgats-parser
- `ReadType` keeps at most `MAXSTR - 1` (1023) bytes of the first line. C can write a 1025th byte (the terminator) past `SheetType[MAXSTR]` when the line is 1024 or more bytes. `load_from_mem` never reaches it, because `IsMyBlock` rejects first lines over 132 bytes. `// DIVERGENCE(cgats-parser)` in `parse.rs`.
- `It8::load_from_mem` returns `Result<It8>` (C returns NULL): `Err` for an empty buffer (C asserts), for a block `IsMyBlock` rejects, and for a parse error (the last SynError text).
- A duplicate-key failure of `KEYWORD` / `DATA_FORMAT_IDENTIFIER` in `HeaderSection` raises the same `duplicate key <..>` SynError text that C's `AddToList` logs (`add_available_property` only sets `sy`).

## opt-simple (lcms-rs/lcms-core/src/opt/pre.rs)
- `multiply_matrix` treats a stage whose `implements` is MATRIX but whose payload is not a matrix (or whose 3x3 payload has fewer than nine coefficients) as a non-matrix stage and skips it. C reads `cmsStageData` as `_cmsStageMatrixData` in that case (UB). Reachable only by building a `Stage` with a hand-set `implements` field. `// DIVERGENCE(opt-simple)`.

## pcs-conversion

- `temp2chad` (C `Temp2CHAD`): C ignores the result of `cmsWhitePointFromTemp` and then reads an uninitialised `cmsCIExyY` when the temperature is outside 4000..25000 K. Rust returns `None`, so `compute_absolute_intent` fails (C FALSE) in that case. Only reachable with partial adaptation states (0 < state < 1). The differential test skips these undefined inputs.

## cgats-writer (lcms-rs/lcms-core/src/cgats/write.rs)
- `write_header` with a comment key (a keyword starting with `#`) whose value is NULL: C reads `*Pt` from the NULL value and crashes. Rust writes an empty comment block (`#`, `# `, `#`). `// DIVERGENCE(cgats-writer)`. Reachable through `cmsIT8SetPropertyUncooked(h, "#x", NULL)`.
- `save_to_mem`: C trusts `*BytesNeeded` and writes past a buffer that is shorter than it says. Rust caps the write limit at `mem.len() - 1`, so the stored bytes and the NUL stay in the buffer. The returned `BytesNeeded` is still the full size. An empty buffer gets no NUL (C would write one byte past it). `// DIVERGENCE(cgats-writer)`.
- Not a divergence, listed for reviewers: a `WRITE_PAIR` value with a NULL subkey (reachable through `cmsIT8SetPropertyMulti(h, k, NULL, v)`) prints `(null)`, as the libc `%s` of the reference build does. Kept on purpose (FIDELITY note in `write_header`).
- Not a divergence: the `CMS_STRICT_CGATS` output (`KEYWORD "name"` lines) is compiled out in the C reference build, so it is not ported.
- `save_to_vec` returns `Err` where C `cmsIT8SaveToFile` returns `FALSE`. C logs nothing there, and Rust logs nothing either. `save_to_vec_partial` returns the bytes C leaves in a failed file, so the lcms-std file writer can reproduce the partial file.

## cgats-format-fix
- A `DoubleFormatter` with no conversion (e.g. `abc`, `100%%`) now prints its literal text in `get_val`, `set_property_dbl` (`format_double`) and `set_data*_dbl`, as C `snprintf` does (fixes the earlier `%.10g` fallback). All three go through `data::format_with_formatter`.
- Still divergent on purpose (UB in C): a formatter with a non-floating conversion (`%d`, `%s`, `%n`, `%*f`, `%a`), several conversions, or a stray `%` falls back to `%.10g`. `// DIVERGENCE(cgats-lexer)` (get_val) remains valid for these only.

## opt-join-curves
- `optimize_by_joining_curves` returns `false` with the pipeline untouched on any allocation failure or a zero/over-range channel count (C `Error` path; the zero-channel case is UB-ish in C). `// DIVERGENCE(opt-join-curves)`.

## opt-prelin8
- `Prelin8::alloc` (lcms-core/src/opt/prelin8.rs): C assumes a 3-input CLUT and a 3-curve array (undefined behaviour otherwise). Rust returns `Err(Range)`. Output for valid inputs is bit-identical.

## cgats-cube
- `cgats/cube.rs`: the input is an in-memory source, so a NUL byte ends the input where a C `FILE*` would pass it on. `// DIVERGENCE(cgats-cube)`.
- `parse_cube` copies the title up to its NUL and cuts it to 1023 bytes. C does `memcpy(title, str, MAXSTR)`, which over-reads when the string buffer is smaller than 1024.
- A failed shaper/CLUT stage allocation is a failure (`None`); C does not check for NULL and would go on.
- `create_device_link_from_cube` takes the file contents; the file open (`fopen` failure returns NULL) is the lcms-std wrapper's job. The creation date comes from the injected clock (`..._with_clock`), zero date by default.
- Replicated quirk: `ParseCube` returns TRUE when the lexer itself stops on a syntax error (loop ends on `SSYNERROR`), so the profile is built from what was read so far.
- (review) C returns the half-built `hProfile` (non-NULL) when `cmsWriteTag` fails after the profile was created (`goto Done` does not clear it); Rust returns `Err`. Only reachable on allocation/tag-writer failures.

## io0-save
- `Profile::save_to_io`/`saved_size`/`save_to_vec` are `&self`. C snapshots the profile struct (`Keep`), overwrites `TagOffsets`/`TagSizes` and the handler during the two passes, then restores it. Rust works on scratch `(offset, size)` arrays and borrows the original handler only for the verbatim copy of untouched tags. Observable output is identical, because C restores everything. `write_header_dir` (header.rs) is `write_header` with the directory taken from the scratch array.
- `save_to_io` ignores its `clock` argument. C's save never reads the time.
- `cmsCloseProfile` is `Drop`; `Profile::close` just drops and returns true. C's write-mode close-time save to `PhysicalFile` belongs to lcms-std.
- `cmsSaveProfileToMem` is split into `saved_size()` (NULL buffer query), `save_to_mem_capped(capacity)` (C truncation quirk preserved) and `save_to_vec()`.

## opt-resample-support

- `patch_lut` (C `PatchLUT`): a computed node index outside the table, short `at`/`value` slices, or a float CLUT returns false. C reads or writes out of bounds (or reads the wrong union member). Tagged `DIVERGENCE(opt-resample-support)`. The table is un-shared (`Arc` copy-on-write) before the write.

## types-lut-v4-parts

- `write_set_of_curves` / `write_clut`: C dereferences the stage payload without checking its type, and `ReadSetOfCurves` has no way to report a short curve list. A stage that is not a curve set (or not a CLUT), or a curve set shorter than its output channel count, returns `Err` in Rust. Tagged in the module docs (no output-visible difference for valid input).

## types-lut8-lut16

- `type_lut8_write` / `type_lut16_write` return `NotSuitable` for a float CLUT. C reads the 16-bit union member of a float table and emits garbage. Tagged `FIDELITY`/note in `tagtypes/lut16.rs` (`clut_points`). The check happens before any byte is written.
- A matrix stage with fewer than 9 coefficients, or a curve-set stage without curves (LUT16 write), is an error. C reads out of bounds.

## xform-runners
- `Transform::apply_in_place` runs built-in kernels on a copy of the buffer instead of aliasing `in == out`. Same bytes for the valid case (equal pixel sizes); it asserts equal pixel sizes. Plug-in kernels use `run_in_place`.
- Buffers that are too small panic on a slice index (C is UB). The kernels return `()` as in C.
- `_cmsHandleExtraChannels` errors are ignored (C is void), with `in_place = false`.

## io1-info-whitepoint (lcms-core/src/iccio/info.rs)

1. **Non-matching decoded type (colorant, media white point, info MLU).** C casts the value returned by `cmsReadTag` to `cmsCIEXYZ*` or `cmsMLU*` whatever its type, which is UB for any other decoded value. Rust takes a fallback instead: `read_icc_matrix_rgb2xyz` returns `None`, `read_media_white_point` returns D50, and the info getters return 0. The tag reader's type check makes these arms unreachable unless a plug-in switches the check off (`_cmsAvoidTypeCheckOnTags`). The differential tests never reach them.
2. **Short CHAD array.** C copies a `cmsMAT3` (9 doubles) out of the decoded `sf32` array whatever its length, so a shorter array is read out of bounds. Rust treats the CHAD tag as absent and uses the identity or V2 display path. The tag reader enforces the descriptor element count of 9, so this needs the type check switched off.

## opt-linearize (lcms-core/src/opt/linearize.rs)

1. **Non-3-channel pipelines / allocation failure.** C hardcodes 3 channels in `PrelinOpt16alloc(.., 3, .., 3, NULL)` and `PrelinOpt8alloc` (UB otherwise). Rust returns false (pipeline untouched) when the input channel count is not 3, or when any allocation fails.
2. **Evaluator rebuilt after the white fixup.** C patches the CLUT in place under the installed evaluator. The Rust CLUT table is an `Arc<[u16]>` that un-shares on patch, so the evaluator is rebuilt from the patched CLUT after `fix_white_misalignment`. The fixup still evaluates white through the first evaluator, as C does. Observable results are identical.

## opt-matshaper

- `set_mat_shaper` returns false (nothing changed) when a curve set has fewer than 3 curves or the offset has fewer than 3 entries. C reads out of bounds. `matrix_of` requires 3x3 stages with at least 9 coefficients (C casts the stage payload unchecked).
- `double_to_1fixed14` casts with Rust's saturating `as i32` where C is undefined for out-of-range matrix entries (PLAN D9).

## opt-resample

- `optimize_by_resampling` (C `OptimizeByResampling`): C installs the optimized evaluator (sharing the CLUT table by pointer), then `FixWhiteMisalignment` patches the table in place and the evaluator sees the patch. With `Arc<[u16]>` tables (PLAN D5) the patch un-shares the table, so the evaluator is rebuilt from the patched CLUT stage after the fixup. The fixup itself evaluates through the first evaluator, as in C. Output is bit-identical (differential test). Tagged `DIVERGENCE(opt-resample)`.
- A `PrelinOpt16alloc` failure returns false with the source pipeline restored; C has already freed the source at that point (dangling `*Lut`).

## virt-common-simple (lcms-rs/lcms-core/src/virt/simple.rs)

- `create_linearization_device_link` (C `cmsCreateLinearizationDeviceLinkTHR`): C reads `nChannels` entries from the caller's curve array. A shorter array is an out-of-bounds read (UB), so the Rust port returns `Err(Range)` for `curves.len() < nChannels`. A longer array is accepted and only its first `nChannels` entries are used, as in C. Tagged `DIVERGENCE(virt-common-simple)`.

## xform-create-helpers
- No numeric or output divergence. Structural only (`// DIVERGENCE(xform-create-helpers)` in `lcms-core/src/xform/create_helpers.rs`): `Transform` has one formatter slot per side, so in the transform plug-in branch of `AllocEmptyTransform` (where C fills both the 16-bit and float pairs) the 16-bit formatter is stored when it exists, else the float one. `p->UserData` stays unset after a plug-in factory (the Rust factory trait cannot set it). `GetXFormColorSpaces` takes `&[&Profile]`, so the C NULL-profile `FALSE` cannot occur; only an empty slice gives `None`.

## std-file-io (lcms-rs/lcms-std/src/io.rs, cgats.rs)

- Long paths are kept whole. C copies each file name into a `cmsMAX_PATH` (256 byte) buffer and truncates it. That buffer is the `PhysicalFile` the write-mode close hook saves to, so C can write a different file for paths over 255 bytes. Tagged `DIVERGENCE(std-file-io)` in `io.rs` (`open_io_handler_from_file`) and `cgats.rs` (`load_file`).
- A write-mode profile on a non-UTF-8 path is not saved when it is closed. `IoHandler::physical_file` returns `&str`, so there is no name to save to, and `close_profile` returns false. C saves to such a path. Tagged `DIVERGENCE(std-file-io)` in `io.rs` (`close_profile`). Unix paths of any bytes still open and read normally.

## scheduler-cleanroom (lcms-core/src/xform/sched.rs, lcms-std/src/threaded.rs)

- `Scheduler::run` takes its kernel as `&(dyn Fn(&WorkSlice, &[u8], &mut [u8]) + Sync)` (PLAN 3.9 had no `Sync` bound), so a parallel scheduler can share the closure between threads. `Transform` is `Sync`, so every existing caller compiles unchanged. Structural only, no output change.
- The Rayon scheduler runs serially when output lines or planes overlap (a call that is a data race in C when threaded). Output stays identical to the serial path. Tagged `DIVERGENCE(scheduler-cleanroom)` in `threaded.rs`.

## virt-sampled-clut

- `create_bchsw_abstract_profile`: C ignores the result of `cmsWhitePointFromTemp` and reads an uninitialized white point when a temperature is outside 4000..=25000 (and TempSrc != TempDest). Rust returns `Err(Range)`. Tagged `DIVERGENCE(virt-sampled-clut)`.

## gmt-chain-ktone

- `build_k_tone_curve` (`_cmsBuildKToneCurve`): C reads `hProfiles[nProfiles-1]` (index -1, UB) when `nProfiles == 0`; Rust returns `None`. Tagged `DIVERGENCE(gmt-chain-ktone)` in `gmt/ktone.rs`.

## gmt-math-detect

- `estimate_tac`: C stores `In[i]` for `i < nOutputChans` although only 3 Lab inputs exist (reads uninitialised stack for CMYK); `MaxInput` is never read. Rust stores 0 for out-of-range entries. Tagged `DIVERGENCE(gmt-math-detect)`.

## utils-common-core (lcms-rs/lcms-std/src/cli/common.rs)

- `print_colorant_table` (C static `PrintColorantTable`, utils/common/vprf.c): C casts whatever `cmsReadTag` returns to `cmsNAMEDCOLORLIST*`, which is undefined when the colorant tag decodes to another type. Rust prints `(Unavailable)` for any value that is not a named color list. Tagged `DIVERGENCE(utils-common-core)` in `common.rs`.

## bp-detect (lcms-rs/lcms-core/src/samp/detect.rs)

- `detect_black_point`: the `CMS_USE_PROFILE_BLACK_POINT_TAG` branch (media black point tag), compiled out by default in C, is not ported. Tagged `DIVERGENCE(bp-detect)`.
- Failure paths return `(false, (0,0,0))`; C leaves the out-parameter untouched when the initial `cmsDetectBlackPoint` fails inside the destination variant. The boolean matches C, and the diff test compares the point only on success for the destination variant.

## transicc-core-print (lcms-rs/lcms-std/src/cli/transicc.rs)

- `print_float_results` and `print_encoded_results`: C reads `Value[i]` and `Encoded[i]` for every output channel, so a caller that passes fewer entries than channels reads past its array. Rust reads the missing entries as 0.0 or 0. The transicc main loop passes full 16-entry arrays, so this only matters for other callers. Tagged `DIVERGENCE(transicc-core-print)`.
- `channel_name`: a colorant table with fewer entries than channels leaves C's `ChannelName` unset, which is read from uninitialised memory. Rust uses an empty name. Tagged `DIVERGENCE(transicc-core-print)`.
- `Session::channels`: for an unknown color space `cmsChannelsOfColorSpace` returns -1, which C converts to a huge unsigned loop count. Rust prints no channels. Tagged `DIVERGENCE(transicc-core-print)`.
- `print_pcs_encoded`: C only calls it in 16-bit mode, but with float transforms it writes three doubles into a three-word array, which is undefined. Rust prints the first six 16-bit words of the double output. The differential tests compare this text only for 16-bit sessions. Tagged `DIVERGENCE(transicc-core-print)`.
- `read_colorant_names`: a colorant tag that does not decode to a named-color list is treated as C's NULL colorant (the `Channel #n` names with range 1). C casts the value. This is the same decision as `utils-common-core`. Tagged `DIVERGENCE(transicc-core-print)`.
- Fidelity note: `format_f4` spells NaN and infinity as glibc does (`-nan`, `-inf`). Darwin's printf prints `nan` for a negative NaN. The differential test normalises the Rust text on macOS only.

## samples-tools (lcms-rs/lcms-std/src/samples.rs, lcms-rs/lcms-std/examples/wtpt.rs)

- `wtpt` (C `main` and `ShowWhitePoint`, utils/samples/wtpt.c): when the profile has no MediaWhitePointTag, C passes the NULL result of `cmsReadTag` to `ShowWhitePoint`, which dereferences it (undefined behaviour). Rust reports the error through the log handler and exits with status 1. Tagged `DIVERGENCE(samples-tools)` in `samples.rs` (`read_white_point`).

## transicc-core-cgats (lcms-rs/lcms-std/src/cli/transicc/cgats.rs)

- `take_cgats_values`: for an unknown input color space `cmsChannelsOfColorSpace` returns -1. C's `TakeCGATSValues` stores that in an unsigned loop count and writes past `Float[16]`, which is undefined. Rust reads no channels and leaves the caller's array as it is. Tagged `DIVERGENCE(transicc-core-cgats)`. The put path and `SetOutputDataFormat` keep C's signed loops exactly, so an unknown output space gives `NUMBER_OF_FIELDS 0` as in C.
- Fidelity note (replicated, not a divergence): in named-color mode `TakeCGATSValues` stores the index as a double. The transform reads a `u16` from its first two bytes, which are zero for every index below 2^37 on little-endian, so the transform reads index 0 for every patch. This follows from the `TYPE_NAMED_COLOR_INDEX` unroll; the transform was not run end to end in this unit. The port keeps the double, and `transicc-bin` must pass it to the transform as doubles, not as a `u16` index. Whether to fix this is an open question for the orchestrator.

## linkicc-bin (lcms-rs/lcms-std/src/cli/linkicc.rs)

- Output ordering: C writes stdout and stderr as it goes, so their interleaving is the order of the calls. Rust collects stdout and the stderr lines (tool and library log lines alike, kept in order) and writes them to the caller's writers when `run` returns. Each stream is byte-identical to C. Only the order between the two streams can differ on a terminal. Tagged `DIVERGENCE(linkicc-bin)`.

## transicc-bin (lcms-rs/lcms-std/src/cli/transicc/run.rs)

- `get_index`: a negative named-color index is not checked by C. `cmsNamedColorInfo` then fails, and the prefix, name and suffix printed by `GetIndex` are read from uninitialised stack memory. Rust reports the same fatal text as an index above the range (`Named color -1 out of range!`). Tagged `DIVERGENCE(transicc-bin)`.
- `channels`: for an unknown input color space C converts the -1 of `cmsChannelsOfColorSpace` to an unsigned loop count in `TakeFloatValues` and writes past `InputFloat[16]`. Rust reads no channels. This matches the output-side decision in `transicc-core-print`. Tagged `DIVERGENCE(transicc-bin)`.
- `execute` (CGATS output with `-e`): C passes `OutputFloat` to `PutCGATSValues` even when the transform wrote 16-bit `Output`, so the written values are uninitialised. Rust writes the zeros the float array starts with. Tagged `DIVERGENCE(transicc-bin)`.
- Fidelity note: `take_float_values` writes the prompts and the `Done.` line only when stdin is a terminal (`xisatty(stdin)`). The differential runs use a non-terminal stdin on both sides.

## ps2-crd-api (lcms-core/src/ps2/mod.rs)

- `Created:` header line of a CRD: C reads `time()` and prints `ctime()` in local time. Rust takes an injected `Clock` (D13) and prints its UTC time, so output is deterministic and no_std-friendly. Tagged `DIVERGENCE(ps2-crd-api)`.

## psicc-bin

- `lcms_std::cli::psicc::run`: stdout is written and stderr flushed when the run ends, so only the interleaving
  between the two streams can differ from C. Each stream's bytes match.
- When the output file named on the command line cannot be created, C crashes in `fprintf(NULL, ...)` on the first
  output. Rust drops the output and exits 0 (the file is created before any profile is opened, as in C).

## core-cfmt (glibc printf difference, not a port divergence)

- `%#g` / `%#G` when rounding carries into a new exponent, e.g. `printf("%#g", 999999.5)`: glibc (verified 2.41 on
  x86-64) prints `1.e+06`; the C standard, macOS libc and lcms-core print `1.00000e+06`. lcms-core keeps
  the standard output. Little-CMS itself never formats with `#`; this only affects user-supplied CGATS double
  formats. `lcms-diff/tests/core_cfmt.rs` accepts exactly this glibc shape (`glibc_alt_g_carry_bug`).

## io0-version: out-of-range `cmsSetProfileVersion`

- C computes `(cmsUInt32Number) floor(Version * 100.0 + 0.5)`. For negative, NaN or very large versions that
  double-to-unsigned cast is undefined behaviour, and real platforms disagree: x86-64 (GCC) wraps to a garbage
  version (so `linkicc -r -1` then fails and exits 1), while arm64 saturates to 0 (and succeeds).
- lcms-core uses Rust's saturating `as u32` (0 for negative/NaN, `u32::MAX` for large), i.e. the arm64 result.
- Such inputs are excluded from the differential tests (PLAN D9), e.g. in `lcms-diff/tests/linkicc_bin.rs`.

## s15.16 overflow in `_cmsDoubleTo15Fixed16` (core-numeric; affects every s15.16 tag writer)

- C: `(cmsS15Fixed16Number) floor(v * 65536.0 + 0.5)`. For |v| beyond about 32768, or NaN, that double-to-int cast
  is undefined behaviour. x86-64 produces INT_MIN (0x80000000); arm64 saturates.
- lcms-core: Rust's saturating `as i32` (0x7fffffff / 0x80000000, 0 for NaN), the arm64 result.
- Seen on Linux x86-64 in XYZ, chrm, LUT matrix and vcgt formula (`Max = pow(...) + Min`) writers. The differential
  tests keep out-of-range inputs on arm64 only (`S15_LIMIT`), and the vcgt writer test accepts C's INT_MIN for exactly
  those words on x86-64 (`x86_s15_overflow_as_c`).

## lut-pipeline: uninitialised channels in pipeline evaluation

- C `_LUTeval16` / `_LUTevalFloat` evaluate through an uninitialised stack array `Storage[2][MAX_STAGE_CHANNELS]`.
  When the last stage writes fewer channels than the pipeline's `OutputChannels` (or, with no stages, when outputs
  exceed inputs), the remaining outputs are indeterminate (UB; differs between Linux x86-64 and macOS arm64).
- lcms-core zero-initialises the buffers, so those channels are 0.
- `lcms-diff/tests/lut_pipeline.rs` compares only the channels C actually defines.
