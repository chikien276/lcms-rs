//! Differential-test harness (dev-only, std). Unit: diff-harness.
//!
//! * `build.rs` compiles `littlecms/src/*.c` from the vendored upstream sources (never `plugins/`) unmodified, with `c/ref_libm.h` force-included.
//! * `libm_export` provides the `lcmsref_*` symbols the C build calls (same `libm` crate as lcms-core, PLAN D1),
//!   call counters, and the fixed clock.
//! * `ffi` has hand-written extern decls (no bindgen).
//! * `cmp` has the comparison helpers/macros, `strat` the proptest strategies.
//!
//! Shim convention: a `c/shim_<x>.c` that `#include "../../littlecms/src/cmsX.c"` REPLACES that file in the build and
//! may export `ref_*` wrappers around its static functions. Later units add exports there and decls in `ffi`.
pub mod cmp;
pub mod ffi;
pub mod libm_export;
pub mod strat;

pub use libm_export::{reset_counters, set_fixed_time, FIXED_TIME_DEFAULT};
