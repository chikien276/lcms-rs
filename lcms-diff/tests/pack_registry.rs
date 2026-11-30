//! Differential tests of `lcms_core::pack::registry` (src/cmspack.c, `_cmsGetFormatter`, `_cmsFormatterIsFloat`,
//! `_cmsFormatterIs8bit`, `cmsFormatterForColorspaceOfProfile`, `cmsFormatterForPCSOfProfile`). Unit: pack-registry.
//!
//! Plug-in lists are built on both sides with the same rules (c/shim_pack_registry.c and `rust_ctx` below):
//! none, one factory, two factories in both orders, a factory that always declines, a factory that answers
//! everything (including zero-channel formats, which C never sends to plug-ins), a reset, and a duplicated
//! context. Each factory writes a marker into the formatter's output, so a wrong answer shows up in the bits.
//!
//! 1. `_cmsGetFormatter`: for 9 variants and 180 000 random (format, direction, flags, stride) cases, the Rust
//!    and C calls return the same "no formatter" or position, and the working values and the whole buffer match
//!    bit for bit. The stock fallback is covered by the same run, since it is reached when no factory answers.
//! 2. `_cmsFormatterIsFloat` and `_cmsFormatterIs8bit`: 10^5 random words plus every float/bytes combination.
//! 3. `cmsFormatterForColorspaceOfProfile` and `cmsFormatterForPCSOfProfile`: every known colour-space signature
//!    and 2000 random ones, against several nBytes and float values, for both the colour space and the PCS.
use lcms_core::context::Context;
use lcms_core::format::{
    bytes_sh, channels_sh, colorspace_sh, float_sh, Direction, Formatter, FormatterFactory, PT_Lab,
    PixelFormat, TransformInfo, PT_CMYK, PT_GRAY, PT_MCH5, PT_RGB,
};
use lcms_core::pack::registry::{
    formatter_for_colorspace_of_profile, formatter_for_pcs_of_profile, formatter_is_8bit, formatter_is_float,
    get_formatter, register_formatters_plugin,
};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, CMS_PACK_FLAGS_FLOAT};
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use std::sync::{Arc, Once, OnceLock};

extern "C" {
    fn ref_registry_init();
    fn ref_registry_run(
        variant: u32,
        ty: u32,
        dir: u32,
        flags: u32,
        w: *mut core::ffi::c_void,
        buf: *mut u8,
        stride: u32,
    ) -> i64;
    fn _cmsFormatterIsFloat(ty: u32) -> i32;
    fn _cmsFormatterIs8bit(ty: u32) -> i32;
    fn cmsFormatterForColorspaceOfProfile(h: *mut core::ffi::c_void, n_bytes: u32, is_float: i32) -> u32;
    fn cmsFormatterForPCSOfProfile(h: *mut core::ffi::c_void, n_bytes: u32, is_float: i32) -> u32;
    fn cmsCreateProfilePlaceholder(ctx: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn cmsSetColorSpace(h: *mut core::ffi::c_void, sig: u32);
    fn cmsSetPCS(h: *mut core::ffi::c_void, sig: u32);
    fn cmsCloseProfile(h: *mut core::ffi::c_void) -> i32;
}

const VARIANTS: u32 = 9;
const CASES: u64 = 20_000;
/// Byte buffer for the runs. The largest access is about 15 planes of 64 bytes plus one 8-byte double.
const BUF: usize = 2048;

/// Deterministic xorshift generator, so that a failing case is reproducible from its seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

/// Edge values that matter for rounding and saturation.
const EDGES: [f64; 12] = [0.0, -0.0, 1.0, -1.0, 0.5, 1.5, -0.5, 128.0, 255.0, 655.35, 65535.0, 1.0 / 65535.0];

/// A finite value in `[lo, hi]`, with about one case in eight taken from `EDGES`.
fn finite(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    if rng.below(8) == 0 {
        EDGES[rng.below(EDGES.len() as u64) as usize]
    } else {
        lo + (hi - lo) * rng.unit()
    }
}

/// Random format word. Channels, bytes, float and colour space are drawn from the values the tables test, and
/// the other bits (planar, swap, extra, flavor, endian, premul, optimized) are random. Some cases are fully random.
fn random_fmt(rng: &mut Rng) -> u32 {
    if rng.below(4) == 0 {
        return rng.next_u64() as u32;
    }
    let mut f = rng.next_u64() as u32;
    f &= !(channels_sh(15) | bytes_sh(7) | float_sh(1) | colorspace_sh(31));
    let chans = rng.pick(&[0u32, 1, 1, 2, 3, 3, 3, 3, 4, 4, 5, 6, 7, 8, 15]);
    let is_float = rng.below(3) == 0;
    let bytes = if is_float { rng.pick(&[0u32, 2, 4]) } else { rng.pick(&[1u32, 2]) };
    let cs = rng.pick(&[PT_RGB, PT_Lab, PT_CMYK, PT_GRAY, PT_MCH5, 31, 0]);
    f | channels_sh(chans) | bytes_sh(bytes) | if is_float { float_sh(1) } else { 0 } | colorspace_sh(cs)
}

/// Stride for a run. Float formats use a multiple of the element size, so that every access stays on the grid.
fn stride_for(rng: &mut Rng, fmt: PixelFormat) -> u32 {
    if fmt.is_float() {
        fmt.bytes_per_sample() * (rng.below(8) as u32)
    } else {
        rng.below(65) as u32
    }
}

/// Fills an input buffer. Float formats get finite values on their element grid; half-float formats get
/// non-inf, non-NaN bit patterns; everything else gets random bytes.
fn fill_input(rng: &mut Rng, fmt: PixelFormat, buf: &mut [u8]) {
    if fmt.is_float() && fmt.bytes() == 0 {
        for c in buf.chunks_exact_mut(8) {
            c.copy_from_slice(&finite(rng, -1000.0, 1000.0).to_ne_bytes());
        }
    } else if fmt.is_float() && fmt.bytes() == 4 {
        for c in buf.chunks_exact_mut(4) {
            c.copy_from_slice(&(finite(rng, -1000.0, 1000.0) as f32).to_ne_bytes());
        }
    } else if fmt.is_float() && fmt.bytes() == 2 {
        for c in buf.chunks_exact_mut(2) {
            let mut h = rng.next_u64() as u16;
            if h & 0x7c00 == 0x7c00 {
                h &= !0x7c00;
            }
            c.copy_from_slice(&h.to_ne_bytes());
        }
    } else {
        for b in buf.iter_mut() {
            *b = rng.next_u64() as u8;
        }
    }
}

fn random_w16(rng: &mut Rng) -> [u16; MAX_CHANNELS] {
    let mut w = [0u16; MAX_CHANNELS];
    for v in w.iter_mut() {
        *v = rng.next_u64() as u16;
    }
    w
}

fn random_wf(rng: &mut Rng) -> [f32; MAX_CHANNELS] {
    // Normalised and percentage ranges, as the packers see them.
    let (lo, hi) = if rng.below(2) == 0 { (-0.5, 1.5) } else { (-50.0, 150.0) };
    let mut w = [0f32; MAX_CHANNELS];
    for v in w.iter_mut() {
        *v = finite(rng, lo, hi) as f32;
    }
    w
}

// ---------------------------------------------------------------------------------------------------------
// Rust side of the plug-in lists. Probe markers match c/shim_pack_registry.c.
// ---------------------------------------------------------------------------------------------------------

fn rp_a_in(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
    w[0] = 0xA1;
    pos + 1
}
fn rp_a_out(_: &TransformInfo, _: &[u16; MAX_CHANNELS], buf: &mut [u8], pos: usize, _: u32) -> usize {
    buf[pos] = 0xA1;
    pos + 1
}
fn rp_b_in(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
    w[0] = 0xB2;
    pos + 1
}
fn rp_b_out(_: &TransformInfo, _: &[u16; MAX_CHANNELS], buf: &mut [u8], pos: usize, _: u32) -> usize {
    buf[pos] = 0xB2;
    pos + 1
}
fn rp_any_in(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
    w[0] = 0xC3;
    pos + 1
}
fn rp_any_out(_: &TransformInfo, _: &[u16; MAX_CHANNELS], buf: &mut [u8], pos: usize, _: u32) -> usize {
    buf[pos] = 0xC3;
    pos + 1
}
fn rp_any_inf(_: &TransformInfo, w: &mut [f32; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
    w[0] = 212.0;
    pos + 1
}
fn rp_any_outf(_: &TransformInfo, _: &[f32; MAX_CHANNELS], buf: &mut [u8], pos: usize, _: u32) -> usize {
    buf[pos] = 0xD4;
    pos + 1
}
fn rp_f_inf(_: &TransformInfo, w: &mut [f32; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
    w[0] = 229.0;
    pos + 1
}
fn rp_f_outf(_: &TransformInfo, _: &[f32; MAX_CHANNELS], buf: &mut [u8], pos: usize, _: u32) -> usize {
    buf[pos] = 0xE5;
    pos + 1
}

/// A: 3-channel formats, 16-bit flags only.
struct FacA;
impl FormatterFactory for FacA {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        if flags != CMS_PACK_FLAGS_FLOAT && ty.channels() == 3 {
            Some(match dir {
                Direction::Input => Formatter::In16(rp_a_in),
                Direction::Output => Formatter::Out16(rp_a_out),
            })
        } else {
            None
        }
    }
}

/// B: 3-channel formats with 2-byte samples, 16-bit flags only.
struct FacB;
impl FormatterFactory for FacB {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        if flags != CMS_PACK_FLAGS_FLOAT && ty.channels() == 3 && ty.bytes() == 2 {
            Some(match dir {
                Direction::Input => Formatter::In16(rp_b_in),
                Direction::Output => Formatter::Out16(rp_b_out),
            })
        } else {
            None
        }
    }
}

/// ANY: every format, including zero channels when it is reached.
struct FacAny;
impl FormatterFactory for FacAny {
    fn get(&self, _: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        Some(if flags == CMS_PACK_FLAGS_FLOAT {
            match dir {
                Direction::Input => Formatter::InFloat(rp_any_inf),
                Direction::Output => Formatter::OutFloat(rp_any_outf),
            }
        } else {
            match dir {
                Direction::Input => Formatter::In16(rp_any_in),
                Direction::Output => Formatter::Out16(rp_any_out),
            }
        })
    }
}

/// F: one-channel formats, float flags only.
struct FacF;
impl FormatterFactory for FacF {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        if flags == CMS_PACK_FLAGS_FLOAT && ty.channels() == 1 {
            Some(match dir {
                Direction::Input => Formatter::InFloat(rp_f_inf),
                Direction::Output => Formatter::OutFloat(rp_f_outf),
            })
        } else {
            None
        }
    }
}

/// N: never answers.
struct FacNone;
impl FormatterFactory for FacNone {
    fn get(&self, _: PixelFormat, _: Direction, _: u32) -> Option<Formatter> {
        None
    }
}

/// Same variant numbers as c/shim_pack_registry.c.
fn rust_ctx(variant: u32) -> Context {
    let mut c = Context::new();
    let reg = |c: &mut Context, f: Arc<dyn FormatterFactory>| register_formatters_plugin(c, f).unwrap();
    match variant {
        0 => {}
        1 => reg(&mut c, Arc::new(FacA)),
        2 => {
            reg(&mut c, Arc::new(FacA));
            reg(&mut c, Arc::new(FacB));
        }
        3 => {
            reg(&mut c, Arc::new(FacB));
            reg(&mut c, Arc::new(FacA));
        }
        4 => {
            reg(&mut c, Arc::new(FacA));
            reg(&mut c, Arc::new(FacB));
            reg(&mut c, Arc::new(FacNone));
        }
        5 => reg(&mut c, Arc::new(FacAny)),
        6 => {
            reg(&mut c, Arc::new(FacA));
            reg(&mut c, Arc::new(FacB));
            c.unregister_plugins();
        }
        7 => {
            reg(&mut c, Arc::new(FacA));
            reg(&mut c, Arc::new(FacB));
            c = c.dup(None);
        }
        8 => {
            reg(&mut c, Arc::new(FacAny));
            reg(&mut c, Arc::new(FacF));
            reg(&mut c, Arc::new(FacA));
        }
        _ => unreachable!(),
    }
    c
}

/// Contexts for all variants, built once. The C side is initialised once too (the shim keeps static state).
fn ctxs() -> &'static [Context] {
    static CTXS: OnceLock<Vec<Context>> = OnceLock::new();
    CTXS.get_or_init(|| (0..VARIANTS).map(rust_ctx).collect())
}

fn c_init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| unsafe { ref_registry_init() });
}

/// Runs `_cmsGetFormatter` and the returned formatter on the Rust side. Returns the C-style result: the position
/// reached, or -1 for the null formatter.
fn rust_run(
    variant: u32,
    ty: u32,
    dir: u32,
    flags: u32,
    w16: &mut [u16; MAX_CHANNELS],
    wf: &mut [f32; MAX_CHANNELS],
    buf: &mut [u8],
    stride: u32,
) -> i64 {
    let ctx = &ctxs()[variant as usize];
    let fmt = PixelFormat(ty);
    let d = if dir == 0 { Direction::Input } else { Direction::Output };
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
    match get_formatter(ctx, fmt, d, flags) {
        None => -1,
        Some(Formatter::In16(f)) => f(&info, w16, buf, 0, stride) as i64,
        Some(Formatter::Out16(f)) => f(&info, w16, buf, 0, stride) as i64,
        Some(Formatter::InFloat(f)) => f(&info, wf, buf, 0, stride) as i64,
        Some(Formatter::OutFloat(f)) => f(&info, wf, buf, 0, stride) as i64,
        Some(_) => panic!("the registry returned a dynamic formatter for a fn-only factory"),
    }
}

/// C side of the same run. The float or 16-bit working array is chosen by the flags.
fn c_run(
    variant: u32,
    ty: u32,
    dir: u32,
    flags: u32,
    w16: &mut [u16; MAX_CHANNELS],
    wf: &mut [f32; MAX_CHANNELS],
    buf: &mut [u8],
    stride: u32,
) -> i64 {
    let w: *mut core::ffi::c_void =
        if flags == CMS_PACK_FLAGS_FLOAT { wf.as_mut_ptr().cast() } else { w16.as_mut_ptr().cast() };
    // SAFETY: the shim reads `variant` (bounds-checked), uses only the formats and the stride as integers, and
    // writes at most ~1 KiB into `buf` (BUF bytes) and the working array (16 entries of the chosen type).
    unsafe { ref_registry_run(variant, ty, dir, flags, w, buf.as_mut_ptr(), stride) }
}

// ---------------------------------------------------------------------------------------------------------
// 1. _cmsGetFormatter
// ---------------------------------------------------------------------------------------------------------

#[test]
fn get_formatter_matches_c_for_all_plugin_lists() {
    c_init();
    let mut rng = Rng::new(0x0FAC_70E5);
    for variant in 0..VARIANTS {
        for case in 0..CASES {
            let ty = random_fmt(&mut rng);
            let fmt = PixelFormat(ty);
            let dir = rng.below(2) as u32;
            let flags = rng.pick(&[0u32, 0, 1, 1, 2]);
            let stride = stride_for(&mut rng, fmt);

            let mut buf = vec![0u8; BUF];
            if dir == 0 {
                fill_input(&mut rng, fmt, &mut buf);
            } else {
                for b in buf.iter_mut() {
                    *b = rng.next_u64() as u8;
                }
            }
            let w16_0 = random_w16(&mut rng);
            let wf_0 = random_wf(&mut rng);

            let (mut w16_r, mut wf_r, mut buf_r) = (w16_0, wf_0, buf.clone());
            let (mut w16_c, mut wf_c, mut buf_c) = (w16_0, wf_0, buf.clone());
            let r = rust_run(variant, ty, dir, flags, &mut w16_r, &mut wf_r, &mut buf_r, stride);
            let c = c_run(variant, ty, dir, flags, &mut w16_c, &mut wf_c, &mut buf_c, stride);

            let tag = format!(
                "variant {variant} case {case} ty {ty:#010x} dir {dir} flags {flags} stride {stride}"
            );
            assert_eq!(r, c, "position / null result, {tag}");
            assert_bits_eq!(w16_r, w16_c);
            assert_bits_eq!(wf_r, wf_c);
            assert_bits_eq!(buf_r, buf_c);
        }
    }
}

#[test]
fn zero_channel_formats_never_reach_plugins() {
    c_init();
    // Variant 5 answers everything, so only the zero-channel rule can make these null on both sides.
    for flags in [0u32, 1, 2] {
        for dir in [0u32, 1] {
            let mut w16 = [0u16; MAX_CHANNELS];
            let mut wf = [0f32; MAX_CHANNELS];
            let mut buf = vec![0u8; BUF];
            let r = rust_run(5, 0, dir, flags, &mut w16, &mut wf, &mut buf, 0);
            let c = c_run(5, 0, dir, flags, &mut w16, &mut wf, &mut buf, 0);
            assert_eq!(r, -1);
            assert_eq!(
                c, -1,
                "C must return the null formatter for zero channels (flags {flags}, dir {dir})"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2. Format class predicates
// ---------------------------------------------------------------------------------------------------------

#[test]
fn float_and_8bit_predicates_match_c() {
    let mut rng = Rng::new(0x0F10_A7);
    let check = |ty: u32| {
        // SAFETY: plain getters that read the integer only.
        let (cf, c8) = unsafe { (_cmsFormatterIsFloat(ty) != 0, _cmsFormatterIs8bit(ty) != 0) };
        assert_eq!(formatter_is_float(PixelFormat(ty)), cf, "is_float of {ty:#010x}");
        assert_eq!(formatter_is_8bit(PixelFormat(ty)), c8, "is_8bit of {ty:#010x}");
    };
    // Every bytes field crossed with the float bit and the channel field, plus random words.
    for bytes in 0..8u32 {
        for float in [0u32, 1] {
            for chans in 0..16u32 {
                check(bytes_sh(bytes) | float_sh(float) | channels_sh(chans));
            }
        }
    }
    for _ in 0..100_000 {
        check(rng.next_u64() as u32);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 3. Profile format builders
// ---------------------------------------------------------------------------------------------------------

/// Colour-space and PCS signatures that the library knows, plus 0 and 31-style out-of-table values.
const KNOWN_SPACES: [u32; 35] = [
    ColorSpaceSig::GRAY.0,
    ColorSpaceSig::RGB.0,
    ColorSpaceSig::CMY.0,
    ColorSpaceSig::CMYK.0,
    ColorSpaceSig::YCBCR.0,
    ColorSpaceSig::LUV.0,
    ColorSpaceSig::XYZ.0,
    ColorSpaceSig::LAB.0,
    ColorSpaceSig::LUV_K.0,
    ColorSpaceSig::HSV.0,
    ColorSpaceSig::HLS.0,
    ColorSpaceSig::YXY.0,
    ColorSpaceSig::MCH1.0,
    ColorSpaceSig::MCH2.0,
    ColorSpaceSig::MCH3.0,
    ColorSpaceSig::MCH4.0,
    ColorSpaceSig::MCH5.0,
    ColorSpaceSig::MCH6.0,
    ColorSpaceSig::MCH7.0,
    ColorSpaceSig::MCH8.0,
    ColorSpaceSig::MCH9.0,
    ColorSpaceSig::MCHA.0,
    ColorSpaceSig::MCHB.0,
    ColorSpaceSig::MCHC.0,
    ColorSpaceSig::MCHD.0,
    ColorSpaceSig::MCHE.0,
    ColorSpaceSig::MCHF.0,
    ColorSpaceSig::COLOR_1.0,
    ColorSpaceSig::COLOR_2.0,
    ColorSpaceSig::COLOR_5.0,
    ColorSpaceSig::COLOR_10.0,
    ColorSpaceSig::COLOR_15.0,
    0,
    31,
    0xFFFF_FFFF,
];

#[test]
fn profile_format_builders_match_c() {
    let mut rng = Rng::new(0xB0_1DE);
    let mut spaces: Vec<u32> = KNOWN_SPACES.to_vec();
    for _ in 0..2000 {
        spaces.push(rng.next_u64() as u32);
    }
    let n_bytes_list = [0u32, 1, 2, 3, 4, 7, 8, 9, 15, 16, 255, u32::MAX];
    let ctx = Context::new();
    for &sig in &spaces {
        // The colour space and the PCS are set independently: the second value is another draw.
        let pcs_sig = if rng.below(2) == 0 { sig } else { rng.pick(&KNOWN_SPACES[..]) };
        // SAFETY: standard profile construction and teardown of the C library.
        let h = unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) };
        unsafe {
            cmsSetColorSpace(h, sig);
            cmsSetPCS(h, pcs_sig);
        }
        let mut p = Profile::placeholder(&ctx);
        p.set_color_space(ColorSpaceSig(sig));
        p.set_pcs(ColorSpaceSig(pcs_sig));
        for &n in &n_bytes_list {
            for is_float in [false, true] {
                // SAFETY: `h` is a valid profile until cmsCloseProfile below.
                let (c_cs, c_pcs) = unsafe {
                    (
                        cmsFormatterForColorspaceOfProfile(h, n, is_float as i32),
                        cmsFormatterForPCSOfProfile(h, n, is_float as i32),
                    )
                };
                let r_cs = formatter_for_colorspace_of_profile(&p, n, is_float).0;
                let r_pcs = formatter_for_pcs_of_profile(&p, n, is_float).0;
                assert_eq!(r_cs, c_cs, "colour space {sig:#010x}, nBytes {n}, float {is_float}");
                assert_eq!(r_pcs, c_pcs, "PCS {pcs_sig:#010x}, nBytes {n}, float {is_float}");
            }
        }
        // SAFETY: handle created above and not used afterwards.
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn plugin_order_and_markers_are_exercised() {
    // Pins which factory answers for a few formats, so that the random sweep above cannot pass vacuously.
    // The marker is the first working value (or the first output byte for output runs). Expected values:
    // 0xA1 = A, 0xB2 = B, 0xC3 = ANY, 212 = ANY float, 229 = F float. STOCK means no marker (stock formatter).
    const STOCK: u32 = u32::MAX;
    c_init();
    let rgb16 = channels_sh(3) | bytes_sh(2);
    let rgb8 = channels_sh(3) | bytes_sh(1);
    let gray_f = float_sh(1) | channels_sh(1) | bytes_sh(4);
    // (variant, format, flags, expected marker)
    let cases: [(u32, u32, u32, u32); 9] = [
        (1, rgb16, 0, 0xA1),  // [A]
        (2, rgb16, 0, 0xB2),  // [A, B]: B is newest
        (3, rgb16, 0, 0xA1),  // [B, A]: A is newest
        (4, rgb16, 0, 0xB2),  // [A, B, N]: N declines, B answers
        (2, rgb8, 0, 0xA1),   // B needs 2-byte samples, so A answers
        (5, rgb8, 0, 0xC3),   // [ANY]
        (6, rgb16, 0, STOCK), // unregistered: stock unroller
        (7, rgb16, 0, 0xB2),  // duplicated [A, B] keeps the order
        (8, gray_f, 1, 229),  // [ANY, F, A]: F answers one-channel float
    ];
    for (variant, ty, flags, expected) in cases {
        let mut w16 = [0u16; MAX_CHANNELS];
        let mut wf = [0f32; MAX_CHANNELS];
        let mut buf = vec![0u8; BUF];
        let r = rust_run(variant, ty, 0, flags, &mut w16, &mut wf, &mut buf, 0);
        let mut w16c = [0u16; MAX_CHANNELS];
        let mut wfc = [0f32; MAX_CHANNELS];
        let mut bufc = vec![0u8; BUF];
        let c = c_run(variant, ty, 0, flags, &mut w16c, &mut wfc, &mut bufc, 0);
        assert_eq!(r, c, "variant {variant} ty {ty:#010x} flags {flags}");
        assert!(r >= 0, "variant {variant} ty {ty:#010x} flags {flags} must have a formatter");
        let (rust_mark, c_mark) = if flags == CMS_PACK_FLAGS_FLOAT {
            (wf[0] as u32, wfc[0] as u32)
        } else {
            (w16[0] as u32, w16c[0] as u32)
        };
        assert_eq!(rust_mark, c_mark, "variant {variant}: Rust and C markers differ");
        if expected == STOCK {
            assert!(
                !matches!(c_mark, 0xA1 | 0xB2 | 0xC3 | 212 | 229),
                "variant {variant}: a plug-in answered where the stock formatter is expected"
            );
        } else {
            assert_eq!(
                c_mark, expected,
                "variant {variant} ty {ty:#010x}: C answered with the wrong factory"
            );
        }
    }
}
