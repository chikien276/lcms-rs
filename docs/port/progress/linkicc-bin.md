# linkicc-bin

Ports Help, HandleSwitches, SetTextTags and main of utils/linkicc/linkicc.c into lcms-std/src/cli/linkicc.rs, plus bin/linkicc.rs. Diff tests in lcms-diff/tests/linkicc_bin.rs (8) via shim_linkicc.c. Open issues: see coder notes (link.rs intent print of -1, io.rs short-read byte count, ink-limit range signal in library).

## Review
- Compared line by line with linkicc.c: all switches, defaults, error texts, flag construction, ink-limit append, cleanup paths match.
- Fixed a garbled DIVERGENCE doc comment on `run`.
- Release tests: lcms-std cli::linkicc 8/8, lcms-diff linkicc_bin 8/8; workspace and wasm32 core builds OK.
- DIVERGENCE(linkicc-bin) recorded in DIVERGENCES.md. No unsafe, no STUBs.
