# utils-common-core

Files:
- `lcms-rs/lcms-std/src/cli/common.rs` (replaces `STUB(utils-*)`): the module of `lcms_std::cli::common`, with unit tests.
- `lcms-rs/lcms-diff/c/shim_utils_common.c`: new shim. Includes `utils/common/vprf.c`, `utils/common/xgetopt.c` and `utils/transicc/transicc.c` (for the static `ComponentNames` and `SetRange`). printf/fprintf/vfprintf are redirected to capture buffers, and `exit` longjmps back to the wrapper that armed it.
- `lcms-rs/lcms-diff/tests/utils_common_core.rs`: new differential test file (14 tests).
- `lcms-rs/lcms-diff/build.rs`: one added line, `.include(root.join("utils").join("common"))`, so transicc.c can find `utils.h`. Nothing else in build.rs changed. Note that rustfmt was run on the file, and its output was the same apart from that line.
- `port/DIVERGENCES.md`: new section `## utils-common-core`.

Functions ported (C names):
- `PixelTypeFromChanCount` -> `pixel_type_from_chan_count` (returns `Result<u32, FatalError>`).
- `ChanCountFromPixelType` -> `chan_count_from_pixel_type`. Replicates `PT_MCH13 -> 12`.
- `OpenStockProfile` (stock names only) -> `stock_profile(ctx, clock, Option<&[u8]>) -> Option<Result<Profile>>`. `None` means "not a built-in name", so the file fallback belongs to utils-std-support. `*Lin2222` builds with the default context, as C does with context 0.
- `ComponentNames` and `SetRange` -> `component_names(space, is_input, &mut Ranges) -> Vec<String>` and `Ranges::set`. `Ranges` replaces the `InputRange`/`OutputRange` globals.
- `PrintBuiltins` -> `write_builtins(&mut dyn Write)`.
- `PrintRenderingIntents` -> `write_rendering_intents(ctx, &mut dyn Write)`. Lists at most 200 intents, as `cmsGetSupportedIntents(200, ...)` does.
- `PrintInfo` -> `print_info(p, InfoType, &mut dyn Write)`.
- `PrintColorantTable` -> `print_colorant_table(p, sig, title, &mut dyn Write)`.
- `PrintProfileInformation` -> `print_profile_information(Option<&Profile>, verbose, out, err)`. `verbose` replaces the global `Verbose`.
- Also new: `FatalError` (a message value, no exit). The later utils-std-support unit builds `CliError` on it.

Module placement: units.json says `lcms_std::cli::common`, so everything is in lcms-std, including the pure parts that the analysis put in lcms-core. Moving the pure parts to lcms-core later would be a small change if wasm needs them.

Tests:
- Differential (`cargo test --release -p lcms-diff --test utils_common_core`): 14 pass.
  - Exhaustive `PixelTypeFromChanCount` over -2..=20 and `ChanCountFromPixelType` over -2..=40. C fatal paths are compared by status and by the exact `[ fatal error]: msg` text.
  - Stock profiles: 27 names (case variants, trailing space, empty, `sRGB`, `*foo`) plus NULL. The saved bytes match C, including `*oklab` and `*Lin2222`.
  - `PrintBuiltins` and `PrintRenderingIntents`: exact stderr text.
  - `PrintInfo` (4 info types), `PrintProfileInformation` (verbose -1..=4, plus the NULL profile) and `PrintColorantTable`. Fixtures: sRGB, Lab4, XYZ, a placeholder with no text, a profile with colorant tables, and a profile with a garbage colorant tag. The test also checks that each fixture exercises its branch.
  - `ComponentNames`: every named space, Lab, unknown, and 0 and 0xFFFFFFFF, for input and output, plus 2000 random signatures. The names and the stored range are compared bit for bit.
  - `SetRange` and random `ChanCountFromPixelType` (proptest, 2000 cases).
- Unit (`cargo test --release -p lcms-std --lib cli::common`): 6 pass.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.

FIDELITY notes: none. The output is bit-exact against C for all the tested inputs.

DIVERGENCE: `print_colorant_table`. C casts a non-named-color tag value to `cmsNAMEDCOLORLIST*` (undefined behaviour), and Rust prints `(Unavailable)` instead. The test covers this with a garbage tag.

Replicated quirks: `PT_MCH13 -> 12`. `PT_XYZ` and other pixel types that are not in the C switch are fatal, as in C.

STUBs: none created. The `STUB(utils-*)` marker in `cli/common.rs` is resolved. `cli/support.rs` and `cli/transicc.rs` still have their stubs (utils-std-support and transicc units).

Open issues:
- utils-std-support should build on `FatalError` from `cli::common` and on `stock_profile` for the file fallback.
- `print_rendering_intents` cannot be checked with plug-in intents from the C side, because the shim does not register any. The Rust side is covered by the unit test only with the default context.
- No `#[ignore = "STUB(utils-common-core)"]` tests existed, so none were un-ignored.

## Review
Reviewed common.rs against vprf.c and transicc.c (ComponentNames/SetRange) line by line. All 10 functions present with C doc lines, branches match (including the PT_MCH13 = 12 quirk and Lin2222 using context 0), no STUBs left, no unsafe, DIVERGENCE recorded. Ran diff tests (14 pass) and lcms-std unit tests (6 pass). No changes needed.
