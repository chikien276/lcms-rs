# cgats-numeric
Files: lcms-rs/lcms-core/src/cgats/numeric.rs
Ported: xpow10 -> xpow10; ReadReal -> read_real<C: CharCursor>; ParseFloatNumber -> parse_float_number(Option<&[u8]>) (+ parse_float_str).
CharCursor trait (ch() -> i32, next_ch()) abstracts it8->ch/NextCh; the lexer unit (cgats-lexer) must implement it for its state. ReadReal returns dnum instead of storing it8->dnum.
Tests: 5 unit tests, all pass. No C-captured goldens (lcms-diff not used); tests assert algebraic expectations of the C arithmetic order. Differential tests vs C still TODO.
Fidelity: same accumulation order, libm::pow via crate::math; exponent clamp preserved; "-0" -> -0.0; NULL -> None. Possible FMA fusion in C builds should be disabled (-ffp-contract=off) in lcms-diff.
wasm32 build: not run (target not installed).
STUBs: none. Open: none.

## Review
Line-by-line vs cmscgats.c 639-790: all three functions match (branch order, f64 accumulation, exponent clamp, sign*dnum, NUL/NULL handling, pow via crate::math). 5 tests pass. No changes needed. Notes: no C goldens (differential test pending); wasm32 not built; CharCursor must be implemented by cgats-lexer.

## Differential follow-up
lcms-diff/tests added (see port/progress/diff-followup-wave12.md); all bit-exact vs C, no mismatches, no Rust changes.
