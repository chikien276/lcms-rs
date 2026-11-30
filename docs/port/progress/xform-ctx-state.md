# xform-ctx-state

## Review
Reviewed lcms-core/src/xform/state.rs against src/cmsxform.c. All accessors map to C (PixelSize, getters, user data, flags, worker fields); alarm/adaptation/plugin chain/delete covered by core-context and Drop. No STUBs. Build, wasm32 build, 7 lib tests and 6 diff tests pass. No fixes needed.
Open (deferred to xform-create): accessor diff tests need Transform::new; alarm-code COW fidelity in Context; single formatter slot per side.
