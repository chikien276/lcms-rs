# types-lut8-lut16

Files: lcms-core/src/tagtypes/lut16.rs (new content, replaces STUB), tagtypes/registry.rs (rows 9 and 10 registered,
`Lut8Handler`/`Lut16Handler`), lcms-diff/c/shim_cmstypes.c (types-lut8-lut16 section appended),
lcms-diff/tests/types_lut8_lut16.rs (new), lcms-diff/tests/types_registry.rs (LUT8/LUT16 removed from PENDING_SIGS).

Ported: Type_LUT8_Read/Write/Dup (Free = Drop), Type_LUT16_Read/Write/Dup (Free = Drop) as
`type_lut8_read/write/dup`, `type_lut16_read/write/dup` plus the two `TagTypeHandler` impls (payload `TagValue::Lut`).

Tests: 1 unit test; 6 diff tests (20000-case proptests for structured reads and random writes, 3000 mutated/truncated
reads, edge cases, empty LUT write). Read compares acceptance, position (on success), shape, eval16 results and the
C-vs-Rust rewrite bytes. Write compares acceptance and bytes against a C-built pipeline. All pass in release; wasm32 build OK.

DIVERGENCE: float CLUT write returns Err(NotSuitable) (see DIVERGENCES.md). STUBs resolved: STUB(types-lut8-lut16),
registry rows [9], [10].

Open issues: `read_16bit_tables` (types-lut-common) reads a table before building the curve, so after an oversized
(>32760 entry) table fails, the stream position differs from C (C fails before reading). Only affects position after failure.
The pipeline evaluator on an empty pipeline with nin != nout has unspecified tail output in C; not compared.
The types_registry test count assertion now derives from PENDING_SIGS.

## Review
Line-by-line check against Type_LUT8/16_Read/Write/Dup/Free: branch order, error checks, matrix insert, table sizing and writer disassembly all match. Tests (6 diff tests, registry tests) pass in release; workspace and wasm32 builds OK. Only change: tagged the float-CLUT divergence comment as DIVERGENCE(types-lut8-lut16) (was FIDELITY). No STUB markers remain.
