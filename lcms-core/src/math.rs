//! Math shim: every transcendental used by the port goes through the `libm` crate on every target, so
//! results are identical on native and wasm32 and match the C reference (linked to the same libm, D1).
//!
//! C: `pow`, `exp`, `log`, `log10`, `sqrt`, `cbrt`, `floor`, `ceil`, `fabs`, `sin`, `cos`, `atan`, `atan2`,
//! `powf`, `floorf`, `ceilf` (libm calls used by the library).

#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}
#[inline]
pub fn log(x: f64) -> f64 {
    libm::log(x)
}
#[inline]
pub fn log10(x: f64) -> f64 {
    libm::log10(x)
}
#[inline]
pub fn sqrt(x: f64) -> f64 {
    libm::sqrt(x)
}
#[inline]
pub fn cbrt(x: f64) -> f64 {
    libm::cbrt(x)
}
#[inline]
pub fn floor(x: f64) -> f64 {
    libm::floor(x)
}
#[inline]
pub fn ceil(x: f64) -> f64 {
    libm::ceil(x)
}
#[inline]
pub fn fabs(x: f64) -> f64 {
    libm::fabs(x)
}
#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}
#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}
#[inline]
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}
#[inline]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}
#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
#[inline]
pub fn floorf(x: f32) -> f32 {
    libm::floorf(x)
}
#[inline]
pub fn ceilf(x: f32) -> f32 {
    libm::ceilf(x)
}
#[inline]
pub fn fabsf(x: f32) -> f32 {
    libm::fabsf(x)
}
#[inline]
pub fn sqrtf(x: f32) -> f32 {
    libm::sqrtf(x)
}
#[inline]
pub fn sinf(x: f32) -> f32 {
    libm::sinf(x)
}
#[inline]
pub fn fmod(x: f64, y: f64) -> f64 {
    libm::fmod(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        assert_eq!(pow(2.0, 10.0), 1024.0);
        assert_eq!(sqrt(9.0), 3.0);
        assert_eq!(cbrt(27.0), 3.0);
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
