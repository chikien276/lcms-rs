# types-text-desc
Files: lcms-rs/lcms-core/src/tagtypes/text.rs (rewritten from stub), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section), lcms-rs/lcms-diff/tests/types_text_desc.rs (new), port/DIVERGENCES.md (appended).
Ported: Type_Text_Read/Write/Dup/Free, DecideTextType, Type_Text_Description_Read/Write/Dup/Free, DecideTextDescType (Free = Drop; Dup = Mlu::dup). Handlers `TextHandler`, `TextDescriptionHandler` implement TagTypeHandler; free fns `type_text_*`, `type_text_description_*`, `decide_text_type`, `decide_text_desc_type`.
Tests: 4 unit tests in text.rs, 9 diff tests (4 proptests x 20000 cases, exhaustive truncation/edge cases, decide). All pass in release; stream position after read, MLU contents and re-serialized bytes compared with C.
Divergence: size pre-check in text read (see DIVERGENCES.md).
Stubs: resolved STUB(types-text-desc) in text.rs; none created. No handler registration done here (registry unit owns it).

## Review
Reviewed text.rs line by line against Type_Text_* / Type_Text_Description_* / Decide* in src/cmstypes.c: all branches match (tolerant Done paths, 0x7ffff limits, script-skip Error path, strlen-based len_text, alignment pad). No STUB markers remain. Diff tests (9) and unit tests pass in release; workspace and wasm32 no_std builds OK. No changes needed. Handler registration is left to the registry unit.
