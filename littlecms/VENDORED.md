# Vendored Little-CMS

A trimmed copy of upstream Little-CMS (https://github.com/mm2/Little-CMS), commit
`261092a3f0026a0f7b3075c5369fe2c647df3ebb`, MIT licensed (see `LICENSE`).

Only what this repository uses is kept: `src/`, `include/`, `testbed/`, `utils/{common,linkicc,psicc,transicc,samples}`
and `fuzzers/corpus/alltags.icc`. The GPL `plugins/` tree and build-system files are not included.
Files are unmodified; `lcms-diff` compiles them as the C reference and the tests read the `.icc` fixtures.

To update: export the same paths from a new upstream commit over this directory and update the commit above.
