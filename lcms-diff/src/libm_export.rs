//! `#[no_mangle]` exports called by the C reference build via `c/ref_libm.h`, plus the fixed clock.
use core::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};

macro_rules! counters {
    ($($name:ident),*) => {
        #[allow(non_upper_case_globals)]
        mod ctr { use super::*; $(pub static $name: AtomicU64 = AtomicU64::new(0);)* }
        /// Reset all libm call counters.
        pub fn reset_counters() { $(ctr::$name.store(0, Relaxed);)* }
        /// Number of calls routed to `lcmsref_<name>` since the last reset.
        pub fn call_count(name: &str) -> u64 {
            match name { $(stringify!($name) => ctr::$name.load(Relaxed),)* _ => panic!("unknown libm fn {name}") }
        }
    };
}
counters!(
    pow, exp, log, log10, sqrt, cbrt, sin, cos, atan, atan2, floor, ceil, fabs, powf, floorf, ceilf, time
);

#[no_mangle]
pub extern "C" fn lcmsref_pow(x: f64, y: f64) -> f64 {
    ctr::pow.fetch_add(1, Relaxed);
    libm::pow(x, y)
}
#[no_mangle]
pub extern "C" fn lcmsref_exp(x: f64) -> f64 {
    ctr::exp.fetch_add(1, Relaxed);
    libm::exp(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_log(x: f64) -> f64 {
    ctr::log.fetch_add(1, Relaxed);
    libm::log(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_log10(x: f64) -> f64 {
    ctr::log10.fetch_add(1, Relaxed);
    libm::log10(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_sqrt(x: f64) -> f64 {
    ctr::sqrt.fetch_add(1, Relaxed);
    libm::sqrt(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_cbrt(x: f64) -> f64 {
    ctr::cbrt.fetch_add(1, Relaxed);
    libm::cbrt(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_sin(x: f64) -> f64 {
    ctr::sin.fetch_add(1, Relaxed);
    libm::sin(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_cos(x: f64) -> f64 {
    ctr::cos.fetch_add(1, Relaxed);
    libm::cos(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_atan(x: f64) -> f64 {
    ctr::atan.fetch_add(1, Relaxed);
    libm::atan(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_atan2(y: f64, x: f64) -> f64 {
    ctr::atan2.fetch_add(1, Relaxed);
    libm::atan2(y, x)
}
#[no_mangle]
pub extern "C" fn lcmsref_floor(x: f64) -> f64 {
    ctr::floor.fetch_add(1, Relaxed);
    libm::floor(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_ceil(x: f64) -> f64 {
    ctr::ceil.fetch_add(1, Relaxed);
    libm::ceil(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_fabs(x: f64) -> f64 {
    ctr::fabs.fetch_add(1, Relaxed);
    libm::fabs(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_powf(x: f32, y: f32) -> f32 {
    ctr::powf.fetch_add(1, Relaxed);
    libm::powf(x, y)
}
#[no_mangle]
pub extern "C" fn lcmsref_floorf(x: f32) -> f32 {
    ctr::floorf.fetch_add(1, Relaxed);
    libm::floorf(x)
}
#[no_mangle]
pub extern "C" fn lcmsref_ceilf(x: f32) -> f32 {
    ctr::ceilf.fetch_add(1, Relaxed);
    libm::ceilf(x)
}

/// 2023-11-14 22:13:20 UTC.
pub const FIXED_TIME_DEFAULT: i64 = 1_700_000_000;
static FIXED_TIME: AtomicI64 = AtomicI64::new(FIXED_TIME_DEFAULT);

/// Change the value returned by the C side's `time()`.
pub fn set_fixed_time(t: i64) {
    FIXED_TIME.store(t, Relaxed);
}

/// Fixed clock: C `time()` is `-include`-redirected here, so profile dates are deterministic.
///
/// # Safety
/// `out` must be null or valid for a `time_t` (i64) write.
#[no_mangle]
pub unsafe extern "C" fn lcmsref_time(out: *mut i64) -> i64 {
    ctr::time.fetch_add(1, Relaxed);
    let t = FIXED_TIME.load(Relaxed);
    if !out.is_null() {
        // SAFETY: caller contract.
        unsafe { *out = t };
    }
    t
}
