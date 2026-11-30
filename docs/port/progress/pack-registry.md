# pack-registry report

## Files
- `lcms-rs/lcms-core/src/pack/registry.rs`: replaced the STUB marker with the implementation and unit tests.
- `lcms-rs/lcms-diff/c/shim_pack_registry.c` (new): C plug-in formatter factories (A, B, ANY, F, N), the nine plug-in
  lists (variants 0 to 8, including unregister and dup), and `ref_registry_run`, which calls `_cmsGetFormatter` and
  the returned formatter. It does not include a src file, so `src/cmspack.c` is still compiled unmodified.
- `lcms-rs/lcms-diff/tests/pack_registry.rs` (new): differential tests.
- `port/progress/pack-registry.md`: this report.
- Not touched: `context.rs` (the formatter list and `Plugin::Formatters` were already there), `pack/mod.rs`,
  `pack/tables.rs`, the C sources, `units.json`, `PLAN.md`, `DIVERGENCES.md`.

## C items ported (src/cmspack.c, lines 3910-4068)
- `cmsFormattersFactoryList` (linked list node) → `Context::formatter_plugins()`, a `Vec<Arc<dyn FormatterFactory>>`,
  newest first. No separate type is needed.
- `DupFormatterFactoryList`, `_cmsAllocFormattersPluginChunk` → no code. `Context` clone and `Context::new` copy and
  create the list. The duplicate test (variant 7) checks the order.
- `_cmsRegisterFormattersPlugin` (factory) → `register_formatters_plugin(&mut Context, Arc<dyn FormatterFactory>)`,
  which calls `Context::register(Plugin::Formatters)`.
- `_cmsRegisterFormattersPlugin(ctx, NULL)` → `reset_formatters_plugins(&mut Context)`. Drops only the factories.
- `_cmsGetFormatter` → `get_formatter(&Context, PixelFormat, Direction, flags) -> Option<Formatter>`. Zero channels
  return `None` before any factory is asked. Factories are asked newest first, and the first `Some` wins. Otherwise
  the stock input or output getter is used. `None` is the C null formatter.
- `_cmsFormatterIsFloat` → `formatter_is_float`. `_cmsFormatterIs8bit` → `formatter_is_8bit`.
- `cmsFormatterForColorspaceOfProfile` → `formatter_for_colorspace_of_profile(&Profile, n_bytes, is_float) -> PixelFormat`.
- `cmsFormatterForPCSOfProfile` → `formatter_for_pcs_of_profile(&Profile, n_bytes, is_float) -> PixelFormat`.
  Both share `format_for_space`. `PixelFormat(0)` is the C result 0 for an unsupported space. `nBytes &= 7`.

## Tests
- Unit tests, `cargo test --release -p lcms-core --lib pack::registry`: 9 pass. They cover zero-channel rule, newest
  first, fall-through to stock, reset, clone order, the predicates, profile builders (RGB, nBytes masking, PCS), and
  the unsupported-space zero.
- Diff tests, `cargo test --release -p lcms-diff --test pack_registry`: 5 pass in about 0.7 s.
  - `get_formatter_matches_c_for_all_plugin_lists`: 9 variants times 20 000 random cases (format, direction, flags
    0/1/2, stride, random buffers). Compares the position or null result, the 16-bit and float working arrays, and the
    whole buffer, bit for bit. Random formats are drawn from channels, bytes, float and colour-space values plus
    fully random words.
  - `plugin_order_and_markers_are_exercised`: pins which factory answers for nine specific cases (for example B is
    newest in [A, B] so B answers; N declines; unregistered falls to the stock unroller; ANY float and F float markers).
    This keeps the random sweep from passing vacuously.
  - `zero_channel_formats_never_reach_plugins`: the ANY factory is never consulted for zero channels (C returns null).
  - `float_and_8bit_predicates_match_c`: every bytes field times float times channels, plus 10^5 random words.
  - `profile_format_builders_match_c`: 2035 colour-space and PCS pairs (known signatures, 0, 31, all ones, random),
    12 nBytes values, float on and off, for both the colour-space and the PCS builders. Profiles are built with
    `cmsCreateProfilePlaceholder`, `cmsSetColorSpace`, `cmsSetPCS` on the C side and `Profile::placeholder` on the
    Rust side.
- Markers in the C factories are compared with the Rust probes (0xA1 A, 0xB2 B, 0xC3 ANY, 212.0 ANY float, 0xD4 and
  0xE5 output bytes and float). The stock path is compared by running the real stock formatter on both sides.
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check --edition 2021` on both Rust files: clean.
- No `#[ignore = "STUB(pack-registry)"]` tests existed, so none were un-ignored. `grep STUB(pack-registry)` is empty.

## FIDELITY / DIVERGENCE
- None. Every comparison is bit-exact. No `DIVERGENCE(pack-registry)` entry was needed and `DIVERGENCES.md` is unchanged.
- Note (not a divergence): C's `cmsFormatter` is a union, so a factory that returns a float formatter when 16-bit
  flags are asked is accepted by C (the test is `Fmt16 != NULL`). Rust keeps the variant in `Formatter`, so the same
  factory result is returned, and the caller must match the variant. `_cmsGetFormatter`'s callers in cmsxform.c read
  `.Fmt16` or `.FmtFloat` by flags, so a mismatched factory would reinterpret the pointer in C. The Rust caller
  matches the variant, which is the defined behaviour.

## STUBs
- Created: none.
- Resolved: `lcms-core/src/pack/registry.rs` (the marker line is gone).

## Open issues
- The C reset path `cmsPluginTHR(ctx, NULL)` is `cmsUnregisterPluginsTHR` in C. It is not part of this unit. Here the
  equivalent is `Context::unregister_plugins` in `context.rs` (core-context), which the variant-6 test covers.
- Exports other units can use: `pack::registry::{get_formatter, register_formatters_plugin, reset_formatters_plugins,
  formatter_is_float, formatter_is_8bit, formatter_for_colorspace_of_profile, formatter_for_pcs_of_profile}`.
  `xform` (cmsxform.c `_cmsGetFormatter` callers) and `samp`/`ps2`/`gmt` (profile-colour-space formatter users) will
  call them.
- One transient build failure in `lcms-core/src/tagtypes/mpe_mc.rs` (duplicate `use alloc::vec`) appeared during the
  run. It belongs to another unit, was not touched by this unit, and was gone on the next build.

## Review
Self-review against src/cmspack.c 3910-4068: rule order of `_cmsGetFormatter` (channel-0 check, plug-ins newest
first, then the stock getter by direction), `nBytes &= 7`, the -1 channel check, and the `FLOAT_SH`, `COLORSPACE_SH`,
`BYTES_SH`, `CHANNELS_SH` composition all match. No open defects found.

## Independent review
Reviewed registry.rs against src/cmspack.c 3910-4068 line by line: all functions covered with C doc lines, no STUB markers left, no unsafe, no_std OK (wasm32 build passes), numeric composition matches the C macros. Re-ran unit tests (9) and diff tests (5): all pass. No defects found; no changes made.
