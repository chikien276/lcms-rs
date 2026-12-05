//! Math shim: every transcendental used by the port goes through this module.
//!
//! Two modes (PLAN 4.1 rule 5):
//! * default: the pure-Rust `libm` crate on every target, so results are identical on native and wasm32.
//!   The shimmed C reference of `lcms-diff` is linked to the same functions (D1).
//! * feature `system-libm` (native only; `compile_error!` on wasm32): every function calls the platform C
//!   math library through `extern "C"` (see `sys`), so results are bit-identical to an unmodified C build of
//!   Little-CMS on the same host.
//!
//! C: `pow`, `exp`, `log`, `log10`, `sqrt`, `cbrt`, `floor`, `ceil`, `fabs`, `sin`, `cos`, `atan`, `atan2`,
//! `powf`, `floorf`, `ceilf` (libm calls used by the library); `fabsf`, `sqrtf`, `sinf`, `fmod` are extras.

#[cfg(all(feature = "system-libm", target_arch = "wasm32"))]
compile_error!("feature `system-libm` calls the platform C math library and is not available on wasm32");

/// The one audited `unsafe` module of lcms-core (PLAN 4.4 allowed exception): calls into the platform libm.
#[cfg(feature = "system-libm")]
#[allow(unsafe_code)]
mod sys {
    // Link libm explicitly where it is a separate library (glibc/musl); it is part of libSystem on Apple
    // and of the CRT on Windows.
    #[cfg_attr(all(unix, not(target_vendor = "apple")), link(name = "m"))]
    extern "C" {
        #[link_name = "pow"]
        fn c_pow(x: f64, y: f64) -> f64;
        #[link_name = "exp"]
        fn c_exp(x: f64) -> f64;
        #[link_name = "log"]
        fn c_log(x: f64) -> f64;
        #[link_name = "log10"]
        fn c_log10(x: f64) -> f64;
        #[link_name = "sqrt"]
        fn c_sqrt(x: f64) -> f64;
        #[link_name = "cbrt"]
        fn c_cbrt(x: f64) -> f64;
        #[link_name = "floor"]
        fn c_floor(x: f64) -> f64;
        #[link_name = "ceil"]
        fn c_ceil(x: f64) -> f64;
        #[link_name = "fabs"]
        fn c_fabs(x: f64) -> f64;
        #[link_name = "sin"]
        fn c_sin(x: f64) -> f64;
        #[link_name = "cos"]
        fn c_cos(x: f64) -> f64;
        #[link_name = "atan"]
        fn c_atan(x: f64) -> f64;
        #[link_name = "atan2"]
        fn c_atan2(y: f64, x: f64) -> f64;
        #[link_name = "fmod"]
        fn c_fmod(x: f64, y: f64) -> f64;
        #[link_name = "powf"]
        fn c_powf(x: f32, y: f32) -> f32;
        #[link_name = "floorf"]
        fn c_floorf(x: f32) -> f32;
        #[link_name = "ceilf"]
        fn c_ceilf(x: f32) -> f32;
        // MSVC's CRT has no `fabsf` symbol (it is an inline function in <math.h>); see `fabsf` below.
        #[cfg(not(target_env = "msvc"))]
        #[link_name = "fabsf"]
        fn c_fabsf(x: f32) -> f32;
        #[link_name = "sqrtf"]
        fn c_sqrtf(x: f32) -> f32;
        #[link_name = "sinf"]
        fn c_sinf(x: f32) -> f32;
    }

    // SAFETY (all wrappers): these are the C99 `<math.h>` functions. They take and return plain IEEE
    // floating-point values by value, dereference no pointers, touch no caller-visible memory and are
    // defined for every input (domain errors give NaN/inf and at most set errno, which is thread-local).
    // The declared signatures match the C prototypes exactly.
    //
    // Exactly-rounded functions (sqrt, floor, ceil, fabs and the f32 forms) may be inlined: any lowering
    // gives the same bits. The transcendental ones are `#[inline(never)]` on purpose: once LLVM sees
    // `pow(10.0, x)` with a constant it rewrites it to `exp10(x)` (and similar for other constant bases),
    // which is not bit-equal to libm `pow` and which unmodified C never does. Keeping the call opaque makes
    // Rust execute exactly the libm call that C executes.
    macro_rules! wrap {
        ($($attr:meta, $name:ident = $c:ident($($a:ident),+) -> $t:ty;)*) => {$(
            #[$attr]
            pub fn $name($($a: $t),+) -> $t {
                // SAFETY: see the module-level SAFETY note above.
                unsafe { $c($($a),+) }
            }
        )*};
    }
    wrap! {
        inline(never), pow = c_pow(x, y) -> f64;
        inline(never), exp = c_exp(x) -> f64;
        inline(never), log = c_log(x) -> f64;
        inline(never), log10 = c_log10(x) -> f64;
        inline, sqrt = c_sqrt(x) -> f64;
        inline(never), cbrt = c_cbrt(x) -> f64;
        inline, floor = c_floor(x) -> f64;
        inline, ceil = c_ceil(x) -> f64;
        inline, fabs = c_fabs(x) -> f64;
        inline(never), sin = c_sin(x) -> f64;
        inline(never), cos = c_cos(x) -> f64;
        inline(never), atan = c_atan(x) -> f64;
        inline(never), atan2 = c_atan2(x, y) -> f64;
        inline(never), fmod = c_fmod(x, y) -> f64;
        inline(never), powf = c_powf(x, y) -> f32;
        inline, floorf = c_floorf(x) -> f32;
        inline, ceilf = c_ceilf(x) -> f32;
        inline, sqrtf = c_sqrtf(x) -> f32;
        inline(never), sinf = c_sinf(x) -> f32;
    }
    #[cfg(not(target_env = "msvc"))]
    wrap! {
        inline, fabsf = c_fabsf(x) -> f32;
    }

    /// MSVC exports no `fabsf`; its <math.h> inline clears the sign bit, which is what this does. `fabsf` is
    /// exact, so every implementation gives these bits.
    #[cfg(target_env = "msvc")]
    #[inline]
    pub fn fabsf(x: f32) -> f32 {
        f32::from_bits(x.to_bits() & 0x7fff_ffff)
    }
}

#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::pow(x, y)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::pow(x, y)
    }
}

#[inline]
pub fn exp(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::exp(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::exp(x)
    }
}

#[inline]
pub fn log(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::log(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::log(x)
    }
}

#[inline]
pub fn log10(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::log10(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::log10(x)
    }
}

#[inline]
pub fn sqrt(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::sqrt(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::sqrt(x)
    }
}

#[inline]
pub fn cbrt(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::cbrt(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::cbrt(x)
    }
}

#[inline]
pub fn floor(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::floor(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::floor(x)
    }
}

#[inline]
pub fn ceil(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::ceil(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::ceil(x)
    }
}

#[inline]
pub fn fabs(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::fabs(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::fabs(x)
    }
}

#[inline]
pub fn sin(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::sin(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::sin(x)
    }
}

#[inline]
pub fn cos(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::cos(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::cos(x)
    }
}

#[inline]
pub fn atan(x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::atan(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::atan(x)
    }
}

#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::atan2(y, x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::atan2(y, x)
    }
}

#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::powf(x, y)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::powf(x, y)
    }
}

#[inline]
pub fn floorf(x: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::floorf(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::floorf(x)
    }
}

#[inline]
pub fn ceilf(x: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::ceilf(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::ceilf(x)
    }
}

#[inline]
pub fn fabsf(x: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::fabsf(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::fabsf(x)
    }
}

#[inline]
pub fn sqrtf(x: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::sqrtf(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::sqrtf(x)
    }
}

#[inline]
pub fn sinf(x: f32) -> f32 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::sinf(x)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::sinf(x)
    }
}

#[inline]
pub fn fmod(x: f64, y: f64) -> f64 {
    #[cfg(not(feature = "system-libm"))]
    {
        libm::fmod(x, y)
    }
    #[cfg(feature = "system-libm")]
    {
        sys::fmod(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        assert_eq!(pow(2.0, 10.0), 1024.0);
        assert_eq!(sqrt(9.0), 3.0);
        // glibc's cbrt is not correctly rounded (27 -> 3.0000000000000004); with system-libm we must match it.
        assert!((cbrt(27.0) - 3.0).abs() <= f64::EPSILON * 3.0);
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(ceil(-0.5).to_bits(), (-0.0f64).to_bits());
        assert_eq!(fabs(-2.5), 2.5);
        assert_eq!(log10(1000.0), 3.0);
        assert_eq!(exp(0.0), 1.0);
        assert_eq!(log(1.0), 0.0);
        assert_eq!(atan2(0.0, 1.0), 0.0);
        assert_eq!(sin(0.0), 0.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(atan(0.0), 0.0);
        assert_eq!(floorf(1.5), 1.0);
        assert_eq!(ceilf(1.5), 2.0);
        assert_eq!(powf(2.0, 3.0), 8.0);
    }
}
