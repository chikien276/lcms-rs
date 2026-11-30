//! Shared numeric helpers: fixed point, quick floor, 8/16 bit conversion, endianness, 15.16 / 8.8
//! conversions, `LinearInterp` and `fclamp`. The single home of these (PLAN 4.1): never re-implement locally.
//!
//! C: lcms2_internal.h inline helpers, cmsplugin.c (fixed point, endianness), cmslut.c (quantize),
//! cmsintrp.c (`LinearInterp`, `fclamp`).

use crate::math;

/// 15.16 fixed point (`cmsS15Fixed16Number`).
pub type S15Fixed16 = i32;

/// C: `MAX_ENCODEABLE_XYZ` (lcms2_internal.h)
pub const MAX_ENCODEABLE_XYZ: f64 = 1.0 + 32767.0 / 32768.0;
/// C: `MIN_ENCODEABLE_ab2`
pub const MIN_ENCODEABLE_AB2: f64 = -128.0;
/// C: `MAX_ENCODEABLE_ab2`
pub const MAX_ENCODEABLE_AB2: f64 = (65535.0 / 256.0) - 128.0;
/// C: `MIN_ENCODEABLE_ab4`
pub const MIN_ENCODEABLE_AB4: f64 = -128.0;
/// C: `MAX_ENCODEABLE_ab4`
pub const MAX_ENCODEABLE_AB4: f64 = 127.0;
/// C: `MATRIX_DET_TOLERANCE`
pub const MATRIX_DET_TOLERANCE: f64 = 0.0001;

/// C: `_cmsALIGNLONG` (lcms2_internal.h): round up to a multiple of 4.
#[inline]
pub fn align_long(x: usize) -> usize {
    x.wrapping_add(3) & !3usize
}

/// Pointer alignment (`CMS_PTR_ALIGNMENT` = `sizeof(void *)`): 4 on wasm32, 8 on 64-bit hosts.
pub const PTR_ALIGNMENT: usize = core::mem::size_of::<usize>();

/// C: `_cmsALIGNMEM` (lcms2_internal.h)
#[inline]
pub fn align_mem(x: usize) -> usize {
    x.wrapping_add(PTR_ALIGNMENT - 1) & !(PTR_ALIGNMENT - 1)
}

/// C: `FIXED_TO_INT` (arithmetic shift).
#[inline]
pub fn fixed_to_int(x: i32) -> i32 {
    x >> 16
}

/// C: `FIXED_REST_TO_INT`: `(x) & 0xFFFFU`.
#[inline]
pub fn fixed_rest_to_int(x: i32) -> i32 {
    ((x as u32) & 0xFFFF) as i32
}

/// C: `ROUND_FIXED_TO_INT`
#[inline]
pub fn round_fixed_to_int(x: i32) -> i32 {
    x.wrapping_add(0x8000) >> 16
}

/// C: `_cmsToFixedDomain` (lcms2_internal.h)
#[inline]
pub fn to_fixed_domain(a: i32) -> S15Fixed16 {
    a.wrapping_add(a.wrapping_add(0x7fff) / 0xffff)
}

/// C: `_cmsFromFixedDomain` (lcms2_internal.h)
#[inline]
pub fn from_fixed_domain(a: S15Fixed16) -> i32 {
    a.wrapping_sub(a.wrapping_add(0x7fff) >> 16)
}

/// C: `_cmsQuickFloor` (lcms2_internal.h), the 2^36 * 1.5 magic number floor (little-endian branch;
/// `CMS_DONT_USE_FAST_FLOOR` and `CMS_USE_BIG_ENDIAN` are undefined in the reference build).
/// Only valid in about -32767..+32767. Not `floor`: rounds up when the fraction is within 2^-17 of the
/// next integer.
#[inline]
pub fn quick_floor(val: f64) -> i32 {
    const MAGIC: f64 = 68719476736.0 * 1.5; // 2^36 * 1.5
    let bits = (val + MAGIC).to_bits();
    (bits as u32 as i32) >> 16
}

/// C: `_cmsQuickFloorWord`: fast floor restricted to 0..65535.0
#[inline]
pub fn quick_floor_word(d: f64) -> u16 {
    ((quick_floor(d - 32767.0) as u16 as u32).wrapping_add(32767u32)) as u16
}

/// C: `_cmsQuickSaturateWord`: floor to word, taking care of saturation. NaN falls through to
/// `quick_floor_word`, as in C (the comparisons are written the same way).
#[inline]
pub fn quick_saturate_word(d: f64) -> u16 {
    let d = d + 0.5;
    if d <= 0.0 {
        return 0;
    }
    if d >= 65535.0 {
        return 0xffff;
    }
    quick_floor_word(d)
}

/// C: `FROM_8_TO_16`
#[inline]
pub fn from_8_to_16(rgb: u8) -> u16 {
    ((rgb as u16) << 8) | (rgb as u16)
}

/// C: `FROM_16_TO_8`
#[inline]
pub fn from_16_to_8(rgb: u16) -> u8 {
    (((rgb as u32).wrapping_mul(65281).wrapping_add(8388608) >> 24) & 0xFF) as u8
}

/// C: `_cmsAdjustEndianess16` (cmsplugin.c): host (little endian, as in the C build) <-> ICC big endian.
/// Always swaps, independent of the Rust host (the C build without `CMS_USE_BIG_ENDIAN` always swaps).
#[inline]
pub fn adjust_endianess16(w: u16) -> u16 {
    w.swap_bytes()
}

/// C: `_cmsAdjustEndianess32` (cmsplugin.c)
#[inline]
pub fn adjust_endianess32(d: u32) -> u32 {
    d.swap_bytes()
}

/// C: `_cmsAdjustEndianess64` (cmsplugin.c); returns the swapped value instead of using an out pointer.
#[inline]
pub fn adjust_endianess64(q: u64) -> u64 {
    q.swap_bytes()
}

/// C: `_cms8Fixed8toDouble` (cmsplugin.c)
#[inline]
pub fn u8f8_to_double(fixed8: u16) -> f64 {
    fixed8 as f64 / 256.0
}

/// C: `_cmsDoubleTo8Fixed8` (cmsplugin.c)
#[inline]
pub fn double_to_u8f8(val: f64) -> u16 {
    let gamma_fixed32 = double_to_s15f16(val);
    ((gamma_fixed32 >> 8) & 0xFFFF) as u16
}

/// C: `_cms15Fixed16toDouble` (cmsplugin.c)
#[inline]
pub fn s15f16_to_double(fix32: S15Fixed16) -> f64 {
    fix32 as f64 / 65536.0
}

/// C: `_cmsDoubleTo15Fixed16` (cmsplugin.c). Out-of-range inputs are UB in C; Rust saturates (D9).
#[inline]
pub fn double_to_s15f16(v: f64) -> S15Fixed16 {
    math::floor(v * 65536.0 + 0.5) as i32
}

/// C: `FromFloatTo16` (cmslut.c, static)
pub fn from_float_to_16(input: &[f32], out: &mut [u16], n: usize) {
    for i in 0..n {
        out[i] = quick_saturate_word(input[i] as f64 * 65535.0);
    }
}

/// C: `From16ToFloat` (cmslut.c, static)
pub fn from_16_to_float(input: &[u16], out: &mut [f32], n: usize) {
    for i in 0..n {
        out[i] = input[i] as f32 / 65535.0f32;
    }
}

/// C: `_cmsQuantizeVal` (cmslut.c): quantize a value 0 <= i < max_samples to 0..0xffff
#[inline]
pub fn quantize_val(i: f64, max_samples: u32) -> u16 {
    let x = (i * 65535.0) / (max_samples.wrapping_sub(1) as f64);
    quick_saturate_word(x)
}

/// C: `LinearInterp` (cmsintrp.c): inline fixed point interpolation. Arguments are 15.16 / u16-range ints.
#[inline]
pub fn lerp_u16(a: S15Fixed16, l: S15Fixed16, h: S15Fixed16) -> u16 {
    let dif = (h.wrapping_sub(l) as u32).wrapping_mul(a as u32).wrapping_add(0x8000);
    let dif = (dif >> 16).wrapping_add(l as u32);
    dif as u16
}

/// C: `fclamp` (cmsintrp.c): clamp to 0..1, NaN and tiny values to 0. Written as the C ternary.
#[inline]
pub fn fclamp(v: f32) -> f32 {
    if (v < 1.0e-9f32) || v.is_nan() {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Golden hashes captured from the C build (cc -O2, lcms2_internal.h / cmsplugin.c / cmslut.c / cmsintrp.c).
    struct H(u64);
    impl H {
        fn new() -> Self {
            H(14695981039346656037)
        }
        fn mix(&mut self, v: u32) {
            self.0 = (self.0 ^ v as u64).wrapping_mul(1099511628211);
        }
    }

    #[test]
    fn quick_floor_golden() {
        let mut h = H::new();
        for i in 0..2_000_000i32 {
            let d = (i - 1_000_000) as f64 * 0.0316 + (i % 7) as f64 * 0.001;
            h.mix(quick_floor(d) as u32);
        }
        let e17 = 1.0 / 131072.0;
        let e20 = 1.0 / 1048576.0;
        for i in -30000i32..30000 {
            let d = i as f64 + 1.0 - e17;
            h.mix(quick_floor(d) as u32);
            h.mix(quick_floor(d - e20) as u32);
            h.mix(quick_floor(d + e20) as u32);
        }
        assert_eq!(h.0, 0xcb9a6402859f46d6);
    }

    #[test]
    fn quick_floor_semantics() {
        assert_eq!(quick_floor(1.5), 1);
        assert_eq!(quick_floor(-0.5), -1);
        assert_eq!(quick_floor(2.0 - 1.0 / 262144.0), 2); // rounds up near the next integer
    }

    #[test]
    fn saturate_golden() {
        let mut h = H::new();
        for i in 0..400_000i32 {
            let d = (i - 100_000) as f64 * 0.7 + 0.123;
            h.mix(quick_saturate_word(d) as u32);
            h.mix(quick_floor_word(math::fabs(math::fmod(d, 65535.0))) as u32);
        }
        for i in 0..=65535i32 {
            h.mix(quick_saturate_word(i as f64) as u32);
            h.mix(quick_saturate_word(i as f64 - 0.5) as u32);
            h.mix(quick_saturate_word(i as f64 + 0.4999999) as u32);
        }
        assert_eq!(h.0, 0x7b5fdbdd32ead742);
        assert_eq!(quick_saturate_word(-5.0), 0);
        assert_eq!(quick_saturate_word(1e9), 0xffff);
    }

    #[test]
    fn fixed_golden() {
        let mut h = H::new();
        for i in -70000i32..=2_000_000 {
            h.mix(to_fixed_domain(i) as u32);
            h.mix(from_fixed_domain(i.wrapping_mul(31)) as u32);
            h.mix(fixed_to_int(i.wrapping_mul(17)) as u32);
            h.mix(fixed_rest_to_int(i.wrapping_mul(17)) as u32);
            h.mix(round_fixed_to_int(i.wrapping_mul(17)) as u32);
        }
        assert_eq!(h.0, 0x9e411fa2182e5eb3);
    }

    #[test]
    fn conv8_golden() {
        let mut h = H::new();
        for i in 0..=65535u32 {
            h.mix(from_16_to_8(i as u16) as u32);
        }
        for i in 0..256u32 {
            h.mix(from_8_to_16(i as u8) as u32);
        }
        assert_eq!(h.0, 0xf0b3587f7a41cda5);
        for i in 0..=255u8 {
            assert_eq!(from_16_to_8(from_8_to_16(i)), i);
        }
    }

    #[test]
    fn s15_golden() {
        let mut h = H::new();
        for i in 0..1_000_000i32 {
            let d = (i - 500_000) as f64 * 0.013 + 0.00001;
            h.mix(double_to_s15f16(d) as u32);
            h.mix(double_to_u8f8(d / 4096.0) as u32);
            h.mix(((s15f16_to_double(i * 37 - 9_000_000) * 1000.0) as i32) as u32);
            h.mix(((u8f8_to_double((i & 0xffff) as u16) * 1000.0) as i32) as u32);
        }
        assert_eq!(h.0, 0x61fe4291b0181895);
    }

    #[test]
    fn lerp_golden() {
        let mut h = H::new();
        let mut s: u32 = 12345;
        let mut lcg = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s
        };
        for _ in 0..2_000_000 {
            let a = lcg() & 0xffff;
            let l = lcg() >> 16;
            let hh = lcg() >> 16;
            h.mix(lerp_u16(a as i32, l as i32, hh as i32) as u32);
        }
        assert_eq!(h.0, 0x53919c08e765b005);
    }

    #[test]
    fn quantize_golden() {
        let mut h = H::new();
        for n in 2u32..=33 {
            for i in 0..n {
                h.mix(quantize_val(i as f64, n) as u32);
            }
        }
        assert_eq!(h.0, 0xc80e2792bf2cd538);
    }

    #[test]
    fn floats_golden() {
        let mut h = H::new();
        let mut s: u32 = 777;
        let mut lcg = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s
        };
        for i in 0..1_000_000u32 {
            let f = (lcg() as i32) as f32 / 1.0e9f32;
            h.mix(quick_saturate_word(f as f64 * 65535.0) as u32);
            h.mix(((i & 0xffff) as f32 / 65535.0f32).to_bits());
            h.mix(fclamp(f).to_bits());
        }
        h.mix(fclamp(f32::NAN).to_bits());
        assert_eq!(h.0, 0xc3a5bb5fea9ab7a5);

        let mut o = [0u16; 3];
        from_float_to_16(&[0.0, 0.5, 1.0], &mut o, 3);
        assert_eq!(o, [0, 32768, 65535]);
        let mut f = [0f32; 2];
        from_16_to_float(&[0, 65535], &mut f, 2);
        assert_eq!(f, [0.0, 1.0]);
    }

    #[test]
    fn misc() {
        assert_eq!(align_long(5), 8);
        assert_eq!(align_long(8), 8);
        assert_eq!(align_mem(1), PTR_ALIGNMENT);
        assert_eq!(adjust_endianess16(0x1234), 0x3412);
        assert_eq!(adjust_endianess32(0x12345678), 0x78563412);
        assert_eq!(adjust_endianess64(0x0102030405060708), 0x0807060504030201);
        assert_eq!(double_to_s15f16(1.0), 65536);
        assert_eq!(double_to_u8f8(1.0), 256);
        assert_eq!(s15f16_to_double(32768), 0.5);
        assert_eq!(MAX_ENCODEABLE_XYZ, 1.0 + 32767.0 / 32768.0);
    }
}
