# core-cfmt

Files: `lcms-rs/lcms-core/src/cfmt.rs`, `lcms-rs/lcms-core/tests/golden/cfmt_printf.txt` (C-captured, 6400 lines).

API (no C function names; replaces vsnprintf): `Spec`, `DblFormat::{parse, default_format, format(v, n)}` (user DoubleFormatter
validation: exactly one e/E/f/F/g/G conversion, `%%` allowed, prefix/suffix text kept; `%s %n %d %a *` etc. rejected ->
None, caller falls back to `%.10g`), `format_f64`, `fmt_g(v, prec)`, `format_i32/u32/char` (%d %i %u %x %X %o %c),
`truncate_snprintf`, `DEFAULT_DBL_FORMAT`.

Digit generation via core::fmt `{:.*e}` / `{:.*}` (exact), C layout rules re-implemented (%g exponent after rounding, zero
stripping, `#`, flags `-+ #0`, width, 2-digit exponents).

Tests: 7 unit tests + C-golden test. lcms-diff harness not built yet, so golden values were captured by compiling a C
generator (snprintf, 16 formats incl. %g %.10g %.17g %f %e %#g %+12.4g) and 4.8M random lines (random bit patterns, decimals,
dyadics, scaled ints) were checked with `CFMT_GOLDEN=<file> cargo test --release -p lcms-core --lib cfmt`: all matched.
wasm32 target not installed (E0463), build skipped; code uses only core/alloc.

FIDELITY/DIVERGENCE: width/precision capped at 1000 (MAX_FIELD). NaN/inf layout follows glibc (`-nan`, `+nan` with + flag);
macOS libc differs and non-finite lines are skipped in golden check. macOS libc also keeps a trailing zero on exact %g ties
(`2.370e+04`); glibc strips; golden check tolerates that via normalization. No STUBs. Float conversions with `a/A` unsupported.
Open: add proptest differential in lcms-diff once harness exists; `_cmsIOPrintf` (io unit) should use these helpers.

## Review

Reviewed cfmt.rs line by line (layout rules for %e/%f/%g, flags, width, int conversions, DblFormat validation). 7 tests re-run and pass. No unsafe, alloc/core only. No defects found; no changes made. Notes: wasm32 not checked (target missing); non-finite output follows glibc, not macOS libc (acceptable, documented).

## Differential follow-up
lcms-diff/tests added (see port/progress/diff-followup-wave12.md); all bit-exact vs C, no mismatches, no Rust changes.
