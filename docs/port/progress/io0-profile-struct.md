# io0-profile-struct report

## Files touched
- `lcms-rs/lcms-core/src/profile/mod.rs`: rewritten. Keeps the `Profile`, `TagSlot` and `HeaderHandler` declarations from PLAN 3.8. Adds `LCMS_SIGNATURE`, `TagSlot::new` (crate-private), `Profile::placeholder_with_clock`, the placeholder body, and unit tests. Adds `pub mod accessors;`. The `open_mem` and `open_io` bodies stay `todo!`, re-tagged `STUB(io0-header-rw)` (see Open issues).
- `lcms-rs/lcms-core/src/profile/accessors.rs` (new): context, IO handler, user data, tag-count getters, and all header getters and setters. Unit tests included.
- `lcms-rs/lcms-diff/tests/io0_profile_struct.rs` (new): differential tests against the C reference. The extern block is local to the file, so `ffi.rs` is untouched.
- `port/DIVERGENCES.md`: appended section `## io0-profile-struct` (2 items).
- `port/progress/io0-profile-struct.md` (this file).
- Not touched: the C sources, `profile/{header,tagdir,tagrw,save,version}.rs`, other units' files.

## C functions ported
| C | Rust | Notes |
|---|---|---|
| `cmsCreateProfilePlaceholder` | `Profile::placeholder(ctx)` (zero date), `Profile::placeholder_with_clock(ctx, clock)` | Version 0x02100000, CMM and creator `'lcms'`, platform Macintosh (non-Windows default, hardcoded), device class Display. `Created` from the clock (D13). |
| `cmsGetProfileContextID` | `Profile::context(&self) -> &Context` | |
| `cmsGetProfileIOhandler` | `Profile::io_handler(&self) -> Option<&(dyn IoHandler + Send)>` | |
| `cmsGetTagCount` | `tag_count(&self) -> u32` | |
| `cmsGetTagSignature` | `tag_signature(&self, n) -> Option<TagSig>` | DIVERGENCE (D22), see below. |
| `cmsGetTagOffsetAndSize` | `tag_offset_and_size(&self, n) -> Option<(u32, u32)>` | DIVERGENCE (D22). |
| `_cmsSetProfileUserData` | `set_user_data(&mut self, Option<Box<dyn Any + Send>>)` | Old value dropped (replaces `FreeUsrData`). |
| `_cmsGetProfileUserData` | `user_data(&self) -> Option<&(dyn Any + Send)>` | |
| `cmsGetHeaderCMM` / `_cmsSetHeaderCMM` | `header_cmm` / `set_header_cmm` | |
| `cmsGetHeaderRenderingIntent` / `cmsSetHeaderRenderingIntent` | `header_rendering_intent` / `set_header_rendering_intent` | |
| `cmsGetHeaderFlags` / `cmsSetHeaderFlags` | `header_flags` / `set_header_flags` | |
| `cmsGetHeaderManufacturer` / `cmsSetHeaderManufacturer` | `header_manufacturer` / `set_header_manufacturer` | |
| `cmsGetHeaderCreator` | `header_creator` | No setter in C. |
| `cmsGetHeaderModel` / `cmsSetHeaderModel` | `header_model` / `set_header_model` | |
| `cmsGetHeaderAttributes` / `cmsSetHeaderAttributes` | `header_attributes` / `set_header_attributes` (u64, host order) | |
| `cmsGetHeaderProfileID` / `cmsSetHeaderProfileID` | `header_profile_id` / `set_header_profile_id` (`ProfileId`) | |
| `cmsGetHeaderCreationDateTime` | `header_creation_date_time(&self) -> DateTime` | Always TRUE in C, so no `Result`. No setter in C. |
| `cmsGetPCS` / `cmsSetPCS` | `pcs` / `set_pcs` | |
| `cmsGetColorSpace` / `cmsSetColorSpace` | `color_space` / `set_color_space` | |
| `cmsGetDeviceClass` / `cmsSetDeviceClass` | `device_class` / `set_device_class` | |
| `cmsGetEncodedICCversion` / `cmsSetEncodedICCversion` | `encoded_icc_version` / `set_encoded_icc_version` | Raw word. The write check belongs to the header unit. |

`TagSlot` and `Profile` keep the PLAN 3.8 layout. `TagSlot::new(sig)` builds an empty slot.

## Tests and results
- Unit (`cargo test -p lcms-core --lib profile::`): 10 pass. They cover placeholder defaults, the clock-derived date, the zero date without a clock, the context, `TagSlot::new`, user-data replacement (old value dropped once), header setter round trips, tag getters on a hand-built directory (including index == count), the absent IO handler, and user-data round trip.
- Differential (`cargo test -p lcms-diff --test io0_profile_struct`): 5 pass.
  - `placeholder_defaults_match_c`: every header getter, plus the creation date, against C with the fixed `time()` shim (2023-11-14 22:13:20). Also checks TagCount 0 and `cmsCloseProfile`.
  - `setters_match_c` (proptest, 512 cases): all eleven setters with arbitrary u32/u64/16-byte values, then every getter compared on both sides.
  - `creator_has_no_setter_in_either_side`.
  - `tag_getters_match_c_except_index_equal_to_count`: index 0 differs (C TRUE (0,0), Rust None) as D22 says. Indices 1..4 match.
  - `context_io_and_user_data_match_c`: context pointer and user data, NULL IO handler, user-data pointer round trip.
- `cargo test -p lcms-core`: 293 pass, 3 ignored (all in other units, none for this unit).
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on the three files: clean. `cargo clippy -p lcms-core -p lcms-diff --all-targets`: no warnings in these files.

## FIDELITY / DIVERGENCE
- DIVERGENCE(io0-profile-struct) D22: `tag_signature(n)` and `tag_offset_and_size(n)` return `None` for `n == TagCount`. C returns 0 for the signature and TRUE with `(0, 0)` for offset and size. Listed in `port/DIVERGENCES.md`.
- DIVERGENCE(io0-profile-struct) D13: `Profile::placeholder(ctx)` sets the zero `DateTime`, since it has no clock. C uses wall-clock time. `placeholder_with_clock` is C-equivalent. Listed in `port/DIVERGENCES.md`.
- No float arithmetic here. No FIDELITY notes.

## STUBs
- Created: none.
- Re-tagged: `Profile::open_mem` and `Profile::open_io` were `todo!("STUB(io0-profile-struct)")`. They now say `STUB(io0-header-rw)`. Reason: `units.json` gives `cmsOpenProfileFromMem(THR)` and `cmsOpenProfileFromIOhandler(2)THR` to `io0-header-rw` (wave 6), and they need `_cmsReadHeader`.
- Resolved: `placeholder` (its `todo!` body).
- Un-ignored: none. No test carried `#[ignore = "STUB(io0-profile-struct)"]`.

## Open issues / notes for the orchestrator
1. `open_mem` and `open_io` are not implemented here. They need `_cmsReadHeader` from `io0-header-rw`. That unit must fill the header from the file into `Profile::header` and `Profile::created`.
2. Creation date: `Profile::created` is authoritative, as C's `Icc->Created`. `IccHeader.date` is not read by the accessors. The header unit should decode into `created` on read and encode from `created` on write, and should not use `header.date`.
3. Tag getters on a populated directory are only unit-tested with hand-built slots. Once `io0-header-rw` and `io0-tag-dir` land, add differential tests on opened profiles. They would compare `cmsGetTagSignature` and `cmsGetTagOffsetAndSize` for all `n` in `0..=count+1`.
4. PLAN 3.8 lists only `placeholder(ctx)`. `placeholder_with_clock(ctx, clock)` is an addition, following D13. Please fold it into the plan.
5. The setters take `&mut self`, and the getters take `&self`. This follows the existing `Profile` design.

## Review
Reviewer read mod.rs and accessors.rs against cmsio0.c (placeholder, context, tag getters, all header accessors). All functions present with `/// C:` lines; defaults (version 0x02100000, CMM/creator 'lcms', Macintosh, Display) match. D22 and D13 divergences are documented. No STUB(io0-profile-struct) markers remain; open_mem/open_io retag to io0-header-rw is correct per units.json. Re-ran workspace build, unit tests (10 pass), differential tests (5 pass) and the wasm32 no_std build: all green. No changes needed. Verdict: pass.
