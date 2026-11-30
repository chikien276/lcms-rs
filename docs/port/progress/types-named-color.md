# types-named-color

Files: lcms-core/src/tagtypes/named.rs, lcms-diff/tests/types_named_color.rs, lcms-diff/c/shim_cmstypes.c.
Ported: Type_ColorantTable_Read/Write/Dup/Free, Type_NamedColor_Read/Write/Dup/Free. No DIVERGENCE, no STUBs left.

## Review
Line-by-line check against src/cmstypes.c: all branches present (count>16 check, alloc order, 31-byte affixes, 32-byte name fields, vendor flag 0 on write, ColorantCount-based colorant write). Tests re-run: lib 7 passed, diff test 13 passed, wasm32 build OK. No fixes required. Verdict: pass.
