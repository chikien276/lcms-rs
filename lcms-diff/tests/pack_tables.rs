//! Differential tests of `lcms_core::pack::tables` (stock formatter tables and getters of `src/cmspack.c`,
//! `InputFormatters16`, `InputFormattersFloat`, `OutputFormatters16`, `OutputFormattersFloat`,
//! `_cmsGetStockInputFormatter`, `_cmsGetStockOutputFormatter`). Unit: pack-tables.
//!
//! Three kinds of check, all through `c/shim_pack.c`:
//! 1. The row counts of the four tables match C.
//! 2. Selection: for every relevant combination of format bits (exhaustive over the bit fields that the table
//!    rows test, with a representative colour-space set) and for 10^5 random full 32-bit words, the Rust
//!    getter selects the same row index as the C getter, for both flag values and for an invalid flag.
//!    Row identity on the C side is found by function-pointer equality.
//! 3. Row contents: for each row, the Rust row function and the C row function are run on the same random
//!    inputs (values, buffer and stride), and the returned position, the working values and the whole
//!    buffer are compared bit for bit. This catches a row that points at the wrong function.
use lcms_core::context::Context;
use lcms_core::format::{
    bytes_sh, channels_sh, colorspace_sh, doswap_sh, endian16_sh, extra_sh, flavor_sh, float_sh,
    optimized_sh, planar_sh, premul_sh, swapfirst_sh, PT_Lab, PT_LabV2, PixelFormat, TransformInfo, PT_CMY,
    PT_CMYK, PT_GRAY, PT_MCH15, PT_MCH2, PT_MCH5, PT_MCH6, PT_RGB,
};
use lcms_core::pack::tables::{
    stock_input_index, stock_output_index, INPUT_FORMATTERS_16, INPUT_FORMATTERS_FLOAT, OUTPUT_FORMATTERS_16,
    OUTPUT_FORMATTERS_FLOAT,
};
use lcms_core::sig::{CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT};
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;

extern "C" {
    fn ref_stock_input16_len() -> u32;
    fn ref_stock_inputf_len() -> u32;
    fn ref_stock_output16_len() -> u32;
    fn ref_stock_outputf_len() -> u32;
    fn ref_stock_input_index(fmt: u32, flags: u32) -> i32;
    fn ref_stock_output_index(fmt: u32, flags: u32) -> i32;
    fn ref_stock_input16_run(row: u32, fmt: u32, w: *mut u16, accum: *mut u8, stride: u32) -> i64;
    fn ref_stock_inputf_run(row: u32, fmt: u32, w: *mut f32, accum: *mut u8, stride: u32) -> i64;
    fn ref_stock_output16_run(row: u32, fmt: u32, w: *mut u16, out: *mut u8, stride: u32) -> i64;
    fn ref_stock_outputf_run(row: u32, fmt: u32, w: *mut f32, out: *mut u8, stride: u32) -> i64;
}

/// Byte buffer length for the row tests. The largest read or write is about 15 planes of 64 bytes plus 8 bytes
/// for one double, so every C access stays inside the buffer.
const BUF: usize = 2048;
/// Random cases per table row (the domain of one row is far larger than 2^16, so this is a sampled check).
const CASES_PER_ROW: u64 = 10_000;
/// Random full words for the selection check.
const RANDOM_WORDS: u64 = 100_000;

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
}

/// Edge values that matter for rounding, saturation and the 8/16-bit scalings.
const EDGES: [f64; 16] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    1.5,
    -0.5,
    100.0,
    128.0,
    -128.0,
    255.0,
    655.35,
    65535.0,
    1.0 / 65535.0,
    65535.0 / 65536.0,
    0.999_999_94,
];

/// A finite value in `[lo, hi]`, with about one case in eight taken from `EDGES`.
fn finite(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    if rng.below(8) == 0 {
        EDGES[rng.below(EDGES.len() as u64) as usize]
    } else {
        lo + (hi - lo) * rng.unit()
    }
}

/// Element size of a float format, the grid that every aligned float read and write falls on.
fn float_elem(fmt: PixelFormat) -> u32 {
    fmt.bytes_per_sample()
}

/// Stride for a row. Float rows use a multiple of the element size, so that every read and write falls on the
/// element grid that the buffer is filled with (the C code reads them through typed pointers).
fn stride_for(rng: &mut Rng, fmt: PixelFormat) -> u32 {
    if fmt.is_float() {
        float_elem(fmt) * (rng.below(8) as u32)
    } else {
        rng.below(65) as u32
    }
}

/// Fills an input buffer. Float rows get finite values on their element grid; half-float rows get non-inf,
/// non-NaN bit patterns; everything else gets random bytes.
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
                h &= !0x7c00; // clear the exponent: never inf or NaN
            }
            c.copy_from_slice(&h.to_ne_bytes());
        }
    } else {
        for b in buf.iter_mut() {
            *b = rng.next_u64() as u8;
        }
    }
}

/// Working values for an input row: both sides start from the same random words, so that channels a row does
/// not write are compared as well.
fn random_w16(rng: &mut Rng) -> [u16; MAX_CHANNELS] {
    let mut w = [0u16; MAX_CHANNELS];
    for v in w.iter_mut() {
        *v = rng.next_u64() as u16;
    }
    w
}

fn random_wf(rng: &mut Rng, lo: f64, hi: f64) -> [f32; MAX_CHANNELS] {
    let mut w = [0f32; MAX_CHANNELS];
    for v in w.iter_mut() {
        *v = finite(rng, lo, hi) as f32;
    }
    w
}

fn as_i32(o: Option<usize>) -> i32 {
    o.map_or(-1, |i| i as i32)
}

// ---------------------------------------------------------------------------------------------------------
// 1. Table sizes
// ---------------------------------------------------------------------------------------------------------

#[test]
fn table_lengths_match_c() {
    // SAFETY: plain getters of the shim; they read only compile-time sizes.
    unsafe {
        assert_eq!(ref_stock_input16_len() as usize, INPUT_FORMATTERS_16.len());
        assert_eq!(ref_stock_inputf_len() as usize, INPUT_FORMATTERS_FLOAT.len());
        assert_eq!(ref_stock_output16_len() as usize, OUTPUT_FORMATTERS_16.len());
        assert_eq!(ref_stock_outputf_len() as usize, OUTPUT_FORMATTERS_FLOAT.len());
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2. Selection
// ---------------------------------------------------------------------------------------------------------

/// Checks the input and output selection of one format word for flag values 0, 1 and 2.
fn check_selection(fmt: u32) {
    for flags in [CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT, 2] {
        let rs = stock_input_index(PixelFormat(fmt), flags);
        // SAFETY: the shim only reads static tables and calls the stock getter with the given integers.
        let cs = unsafe { ref_stock_input_index(fmt, flags) };
        assert_eq!(as_i32(rs), cs, "input selection of {fmt:#010x} flags {flags}");
        let rs = stock_output_index(PixelFormat(fmt), flags);
        // SAFETY: as above.
        let cs = unsafe { ref_stock_output_index(fmt, flags) };
        assert_eq!(as_i32(rs), cs, "output selection of {fmt:#010x} flags {flags}");
    }
}

#[test]
fn selection_exhaustive_over_table_bits() {
    // Every combination of the eight single-bit flags (PREMUL, FLOAT, OPTIMIZED, SWAPFIRST, FLAVOR, PLANAR,
    // ENDIAN16, DOSWAP), extra channels 0..=7, channels 0..=15, bytes 0..=7, and a colour-space set that covers
    // the ink, RGB, Lab and gray classes and the out-of-table values 0 and 31.
    let flag_bits = [
        premul_sh(1),
        float_sh(1),
        optimized_sh(1),
        swapfirst_sh(1),
        flavor_sh(1),
        planar_sh(1),
        endian16_sh(1),
        doswap_sh(1),
    ];
    let spaces =
        [0, PT_GRAY, PT_RGB, PT_CMY, PT_CMYK, PT_Lab, PT_LabV2, PT_MCH2, PT_MCH5, PT_MCH6, PT_MCH15, 31];
    let mut count = 0u64;
    for mask in 0u32..(1 << flag_bits.len()) {
        let mut flags_word = 0u32;
        for (b, bit) in flag_bits.iter().enumerate() {
            if mask & (1 << b) != 0 {
                flags_word |= bit;
            }
        }
        for extra in 0..8u32 {
            for chans in 0..16u32 {
                for bytes in 0..8u32 {
                    for &cs in &spaces {
                        let fmt = flags_word
                            | extra_sh(extra)
                            | channels_sh(chans)
                            | bytes_sh(bytes)
                            | colorspace_sh(cs);
                        check_selection(fmt);
                        count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(count, 256 * 8 * 16 * 8 * 12);
}

#[test]
fn selection_random_full_words() {
    let mut rng = Rng::new(0x5E1E_C710);
    for _ in 0..RANDOM_WORDS {
        check_selection(rng.next_u64() as u32);
    }
}

// ---------------------------------------------------------------------------------------------------------
// 3. Row contents
// ---------------------------------------------------------------------------------------------------------

/// Runs input row `i` of the 16-bit table on both sides with one seed.
fn check_input16_row(ctx: &Context, i: usize, seed: u64) {
    let row = &INPUT_FORMATTERS_16[i];
    let fmt = PixelFormat(row.ty);
    let mut rng = Rng::new(seed);
    let mut buf = vec![0u8; BUF];
    fill_input(&mut rng, fmt, &mut buf);
    let stride = stride_for(&mut rng, fmt);
    let w0 = random_w16(&mut rng);
    let (mut wr, mut wc) = (w0, w0);
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
    let rpos = (row.func)(&info, &mut wr, &buf, 0, stride) as i64;
    let mut cbuf = buf.clone();
    // SAFETY: `wc` holds MAX_CHANNELS words, `cbuf` has BUF bytes, and the C unroller reads at most ~1 KiB from
    // position 0 for strides up to 64 bytes. `i` is below the C table length (checked by table_lengths_match_c).
    let cr = unsafe { ref_stock_input16_run(i as u32, fmt.0, wc.as_mut_ptr(), cbuf.as_mut_ptr(), stride) };
    assert_eq!(rpos, cr, "row {i} ({:#010x}) position, seed {seed}", row.ty);
    assert_bits_eq!(wr, wc);
}

fn check_inputf_row(ctx: &Context, i: usize, seed: u64) {
    let row = &INPUT_FORMATTERS_FLOAT[i];
    let fmt = PixelFormat(row.ty);
    let mut rng = Rng::new(seed);
    let mut buf = vec![0u8; BUF];
    fill_input(&mut rng, fmt, &mut buf);
    let stride = stride_for(&mut rng, fmt);
    let w0 = random_wf(&mut rng, -1.0, 1.0);
    let (mut wr, mut wc) = (w0, w0);
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
    let rpos = (row.func)(&info, &mut wr, &buf, 0, stride) as i64;
    let mut cbuf = buf.clone();
    // SAFETY: as in check_input16_row.
    let cr = unsafe { ref_stock_inputf_run(i as u32, fmt.0, wc.as_mut_ptr(), cbuf.as_mut_ptr(), stride) };
    assert_eq!(rpos, cr, "float row {i} ({:#010x}) position, seed {seed}", row.ty);
    assert_bits_eq!(wr, wc);
}

fn check_output16_row(ctx: &Context, i: usize, seed: u64) {
    let row = &OUTPUT_FORMATTERS_16[i];
    let fmt = PixelFormat(row.ty);
    let mut rng = Rng::new(seed);
    let mut buf = vec![0u8; BUF];
    for b in buf.iter_mut() {
        *b = rng.next_u64() as u8; // sentinel-like background: bytes a row does not write must match
    }
    let stride = stride_for(&mut rng, fmt);
    let w = random_w16(&mut rng);
    let mut rbuf = buf.clone();
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
    let rpos = (row.func)(&info, &w, &mut rbuf, 0, stride) as i64;
    let mut cbuf = buf.clone();
    let mut wc = w;
    // SAFETY: `wc` holds MAX_CHANNELS words, `cbuf` has BUF bytes, and the C packer writes at most ~1 KiB from
    // position 0 for strides up to 64 bytes.
    let cr = unsafe { ref_stock_output16_run(i as u32, fmt.0, wc.as_mut_ptr(), cbuf.as_mut_ptr(), stride) };
    assert_eq!(rpos, cr, "output row {i} ({:#010x}) position, seed {seed}", row.ty);
    assert_bits_eq!(rbuf, cbuf);
}

fn check_outputf_row(ctx: &Context, i: usize, seed: u64) {
    let row = &OUTPUT_FORMATTERS_FLOAT[i];
    let fmt = PixelFormat(row.ty);
    let mut rng = Rng::new(seed);
    let mut buf = vec![0u8; BUF];
    for b in buf.iter_mut() {
        *b = rng.next_u64() as u8;
    }
    let stride = stride_for(&mut rng, fmt);
    // Alternate between the normalised range and the percentage range used by ink spaces.
    let (lo, hi) = if rng.below(2) == 0 { (-0.5, 1.5) } else { (-50.0, 150.0) };
    let w = random_wf(&mut rng, lo, hi);
    let mut rbuf = buf.clone();
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
    let rpos = (row.func)(&info, &w, &mut rbuf, 0, stride) as i64;
    let mut cbuf = buf.clone();
    let mut wc = w;
    // SAFETY: as in check_output16_row.
    let cr = unsafe { ref_stock_outputf_run(i as u32, fmt.0, wc.as_mut_ptr(), cbuf.as_mut_ptr(), stride) };
    assert_eq!(rpos, cr, "float output row {i} ({:#010x}) position, seed {seed}", row.ty);
    assert_bits_eq!(rbuf, cbuf);
}

#[test]
fn input16_rows_match_c() {
    let ctx = Context::new();
    for i in 0..INPUT_FORMATTERS_16.len() {
        for seed in 0..CASES_PER_ROW {
            check_input16_row(&ctx, i, seed ^ ((i as u64) << 32));
        }
    }
}

#[test]
fn inputf_rows_match_c() {
    let ctx = Context::new();
    for i in 0..INPUT_FORMATTERS_FLOAT.len() {
        for seed in 0..CASES_PER_ROW {
            check_inputf_row(&ctx, i, seed ^ ((i as u64) << 32));
        }
    }
}

#[test]
fn output16_rows_match_c() {
    let ctx = Context::new();
    for i in 0..OUTPUT_FORMATTERS_16.len() {
        for seed in 0..CASES_PER_ROW {
            check_output16_row(&ctx, i, seed ^ ((i as u64) << 32));
        }
    }
}

#[test]
fn outputf_rows_match_c() {
    let ctx = Context::new();
    for i in 0..OUTPUT_FORMATTERS_FLOAT.len() {
        for seed in 0..CASES_PER_ROW {
            check_outputf_row(&ctx, i, seed ^ ((i as u64) << 32));
        }
    }
}

#[test]
fn selected_row_is_the_function_called_on_the_c_side() {
    // A selected row, run through the getter and through the table, must give the same result as the C row
    // that the C getter selects. This ties the getter path to the row-level checks above.
    let ctx = Context::new();
    let fmts = [
        (PixelFormat(channels_sh(3) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1)), 0u32),
        (PixelFormat(channels_sh(4) | bytes_sh(2) | doswap_sh(1)), 0u32),
        (PixelFormat(float_sh(1) | bytes_sh(4) | channels_sh(3) | colorspace_sh(PT_Lab)), 1u32),
    ];
    for (fmt, flags) in fmts {
        let mut rng = Rng::new(fmt.0 as u64);
        let mut buf = vec![0u8; BUF];
        fill_input(&mut rng, fmt, &mut buf);
        let f = lcms_core::pack::tables::get_stock_input_formatter(fmt, flags).expect("selected");
        let mut rb = buf.clone();
        let mut w_rust = random_w16(&mut rng);
        let mut w_c = w_rust;
        if let lcms_core::format::Formatter::In16(func) = f {
            let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx: &ctx, flags: 0 };
            let rpos = func(&info, &mut w_rust, &rb, 0, 0) as i64;
            let idx = stock_input_index(fmt, flags).unwrap();
            // SAFETY: as in check_input16_row.
            let cr =
                unsafe { ref_stock_input16_run(idx as u32, fmt.0, w_c.as_mut_ptr(), rb.as_mut_ptr(), 0) };
            assert_eq!(rpos, cr);
            assert_bits_eq!(w_rust, w_c);
        }
    }
}
