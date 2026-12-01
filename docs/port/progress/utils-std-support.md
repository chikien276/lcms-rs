# utils-std-support

Files: lcms-std/src/cli/support.rs, lcms-diff/c/shim_utils_support.c, lcms-diff/tests/utils_std_support.rs.
Ported: InitUtils/CliCtx, SaveMemoryBlock, OpenStockProfile file fallback, xgetopt, atoi/atof helpers.

## Review
- Workspace now builds; lcms-std cli:: unit tests 16/16 pass; lcms-diff utils_std_support 9/9 pass (xgetopt table+random, atoi/atof, SaveMemoryBlock, stock fallback vs C).
- Fixed: duplicate linker symbol ref_atoi (clashed with shim_cgats.c); renamed to ref_us_atoi.
- xgetopt state transitions checked against utils/common/xgetopt.c; faithful.
- No STUB(utils-std-support) markers; no DIVERGENCEs added.

## Review (independent)
- Compared support.rs line by line with utils/common/xgetopt.c and vprf.c (FatalError, InitUtils, MyErrorLogHandler, SaveMemoryBlock, OpenStockProfile fallback): state machine, messages and 255-byte name cap match.
- Re-ran: workspace build OK; lcms-diff utils_std_support 9/9 pass (release); lcms-std cli tests pass; wasm32 no_std lcms-core build OK.
- No STUBs, no DIVERGENCEs, no unsafe. No changes needed.
