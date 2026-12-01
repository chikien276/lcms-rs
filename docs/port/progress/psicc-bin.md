# psicc-bin

Files: lcms-rs/lcms-std/src/cli/psicc.rs (new), lcms-rs/lcms-std/src/bin/psicc.rs (new), lcms-std/src/cli/mod.rs
(`pub mod psicc;`), lcms-rs/lcms-diff/c/shim_psicc.c (new), lcms-rs/lcms-diff/tests/psicc_bin.rs (new), port/DIVERGENCES.md.

Ported (psicc.c): Help, HandleSwitches, GenerateCSA, GenerateCRD, main -> `run(argv, clock, out, err) -> i32`.

Tests: 4 unit tests in psicc.rs; 5 differential tests (help/usage, option errors, CSA, CRD, CSA+CRD; stock and file
profiles, all -t/-b/-u/-c/-n variants, output file) comparing status, stdout, stderr and output-file bytes with the
unmodified C `main`. All pass. The C run sets TZ=UTC because C ctime() is local time (existing ps2 convention).

DIVERGENCE: see DIVERGENCES.md (stream interleaving; unwritable output file where C crashes).
STUBs: none created or found for psicc-bin.
Open issues: none.

## Review
Read psicc.rs line by line against utils/psicc/psicc.c: Help text, switch string, clamps, -c/-n checks, CSA/CRD
two-pass flow, fopen-before-generate order all match. No STUBs. Unit tests (4) and diff tests (5) pass. No changes
needed. Verdict: pass.
