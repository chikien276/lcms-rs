# cgats-lexer
Files: lcms-core/src/cgats/lexer.rs (new), cgats/types.rs (added It8 fields `ctx`, `last_error`, `resolver`), lcms-diff/c/shim_cgats.c (appended ref_lex_trace, ref_GetVal, ref_GetTable), lcms-diff/tests/cgats_lexer.rs, docs/port/DIVERGENCES.md.
Ported (methods of It8): NextCh -> next_ch, InStringSymbol -> in_string_symbol, InSymbol -> in_symbol (incl. $INCLUDE), SynError -> syn_error, Check -> check, CheckEOLN -> check_eoln, Skip -> skip, SkipEOLN -> skip_eoln, GetVal -> get_val (Option<Vec<u8>>), GetTable -> get_table (usize), IncludeResolver trait; CharCursor implemented for It8 (read_real driven by the lexer).
Tests: 4 unit tests; 9 differential tests (token traces with bit-exact dnum, lineno, include depth, ch, error text; fixed, include files on disk, 4 proptests of 50000 cases, GetVal grid, GetTable). All pass in release, no mismatches.
Fidelity: memory source reads bytes as signed char (0xFF -> -1 -> EOF symbol); hex/binary ignore sign as in C; number-then-letters becomes an identifier without the sign; include popped at EOF with ch=' '. A file ending right after the include filename recurses forever in C too (the include is closed before it opens); same here.
Divergences: see docs/port/DIVERGENCES.md (cgats-lexer).
Notes: It8 gained fields in types.rs (owned by cgats-types-tables); It8::Default sets them to None. SynError returns false and sets sy=SynError; callers test sy. File names longer than 255 bytes cannot occur in C (FileName buffer).
STUBs: none created; the STUB(cgats-lexer) header of lexer.rs resolved. Open: none. wasm32 no_std build passes.

## Review
Reviewed lexer.rs line by line against cmscgats.c (NextCh, InStringSymbol, InSymbol incl. $INCLUDE, SynError, Check, CheckEOLN, Skip, SkipEOLN, GetVal, GetTable). All branches, truncations (254/1022), signed-char memory reads, hex/binary overflow checks and wrapping match. DIVERGENCES recorded and justified. No STUBs left, no unsafe, no_std ok. Diff tests (9) and unit tests (4) pass in release; workspace and wasm32 builds pass. No changes needed. Verdict: pass.
