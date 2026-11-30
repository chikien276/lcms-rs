//! Differential tests for the types-cicp-mhc2 unit: the `cicp` (VideoSignalType) and `MHC2` tag types of
//! `lcms_core::tagtypes::video` against `Type_VideoSignal_*`, `Type_MHC2_*`, `IsIdentity` and `CloseEnough` in
//! src/cmstypes.c, reached through the shim TU `c/shim_cmstypes.c`.
//!
//! Bit-exact everywhere. The MHC2 and cicp domains are far larger than 2^16, so these are proptest runs.
#![allow(non_snake_case)]
use lcms_core::io::codec::write_type_base;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::sig::TagTypeSig;
use lcms_core::tagtypes::video::*;
use lcms_core::types::{Mhc2, VideoSignalType};
use lcms_diff::cmp::bits_eq;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_cm_cicp_read(buf: *const u8, size: u32, sot: u32, out4: *mut u8, pos_after: *mut u32) -> i32;
    fn ref_cm_cicp_write(in4: *const u8, out: *mut u8, outsize: u32, pos_after: *mut u32) -> i32;
    fn ref_cm_cicp_dup(in4: *const u8, out4: *mut u8) -> i32;
    fn ref_cm_mhc2_read(
        buf: *const u8,
        size: u32,
        n_out: *mut u32,
        d_out: *mut f64,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_cm_mhc2_write(n: u32, d_in: *const f64, out: *mut u8, outsize: u32, pos_after: *mut u32) -> i32;
    fn ref_cm_mhc2_dup(n: u32, d_in: *const f64, n_out: *mut u32, d_out: *mut f64) -> i32;
    fn ref_cm_is_identity(m12: *const f64) -> i32;
    fn ref_cm_close_enough(a: f64, b: f64) -> i32;
}

/// C `MHC2` capacity used by the shim: curves are copied in slots of this size.
const CAP: usize = 4096;
/// Flat layout length: min, peak, 12 matrix values, and three curve slots.
const D_LEN: usize = 14 + 3 * CAP;
const SF32: u32 = 0x7366_3332;

/// Flat layout shared with the shim: `[min, peak, matrix 3x4 row-major, red[CAP], green[CAP], blue[CAP]]`.
/// Entries past `curve_entries` are zero.
fn pack(m: &Mhc2) -> Vec<f64> {
    let mut d = vec![0.0f64; D_LEN];
    d[0] = m.min_luminance;
    d[1] = m.peak_luminance;
    for i in 0..3 {
        for j in 0..4 {
            d[2 + i * 4 + j] = m.xyz2xyz_matrix[i][j];
        }
    }
    let n = m.curve_entries as usize;
    d[14..14 + n].copy_from_slice(&m.red_curve[..n]);
    d[14 + CAP..14 + CAP + n].copy_from_slice(&m.green_curve[..n]);
    d[14 + 2 * CAP..14 + 2 * CAP + n].copy_from_slice(&m.blue_curve[..n]);
    d
}

/// Inverse of [`pack`], reading `n` curve entries per curve.
fn unpack(n: u32, d: &[f64]) -> Mhc2 {
    let n = n as usize;
    let mut m = Mhc2 { curve_entries: n as u32, ..Default::default() };
    m.min_luminance = d[0];
    m.peak_luminance = d[1];
    for i in 0..3 {
        for j in 0..4 {
            m.xyz2xyz_matrix[i][j] = d[2 + i * 4 + j];
        }
    }
    m.red_curve = d[14..14 + n].to_vec();
    m.green_curve = d[14 + CAP..14 + CAP + n].to_vec();
    m.blue_curve = d[14 + 2 * CAP..14 + 2 * CAP + n].to_vec();
    m
}

fn identity() -> [[f64; 4]; 3] {
    let mut m = [[0.0f64; 4]; 3];
    set_identity(&mut m);
    m
}

/// Compares every field the C reader or writer produced, bit for bit.
fn assert_mhc2_bits(rust: &Mhc2, flat_c: &[f64], n_c: u32) {
    assert_eq!(rust.curve_entries, n_c, "CurveEntries");
    let flat_r = pack(rust);
    if let Err(e) = bits_eq(&flat_r, flat_c) {
        panic!("MHC2 values differ: {e}");
    }
}

// ---- cicp ------------------------------------------------------------------------------------------

fn check_cicp_read(bytes: &[u8], sot: u32) {
    let mut out = [0u8; 4];
    let mut pos_c = 0u32;
    let c =
        unsafe { ref_cm_cicp_read(bytes.as_ptr(), bytes.len() as u32, sot, out.as_mut_ptr(), &mut pos_c) };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = type_video_signal_read(&mut io, sot);
    assert_eq!(r.is_ok(), c == 1, "read ok mismatch sot={sot} bytes={bytes:?}");
    assert_eq!(io.tell(), pos_c, "position after cicp read sot={sot} bytes={bytes:?}");
    if let Ok(v) = r {
        assert_eq!(
            [v.colour_primaries, v.transfer_characteristics, v.matrix_coefficients, v.video_full_range_flag],
            out,
            "fields sot={sot} bytes={bytes:?}"
        );
    }
}

fn check_cicp_write(in4: [u8; 4], outsize: u32) {
    let v = VideoSignalType {
        colour_primaries: in4[0],
        transfer_characteristics: in4[1],
        matrix_coefficients: in4[2],
        video_full_range_flag: in4[3],
    };
    let mut out = vec![0u8; outsize as usize];
    let mut pos_c = 0u32;
    let c = unsafe { ref_cm_cicp_write(in4.as_ptr(), out.as_mut_ptr(), outsize, &mut pos_c) };
    let mut io = MemIo::open_write(outsize).unwrap();
    let r = type_video_signal_write(&mut io, &v);
    assert_eq!(r.is_ok(), c == 1, "write ok mismatch in={in4:?} outsize={outsize}");
    assert_eq!(io.tell(), pos_c, "position after cicp write in={in4:?} outsize={outsize}");
    assert_eq!(io.data(), &out[..], "bytes in={in4:?} outsize={outsize}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50_000))]

    #[test]
    fn cicp_read_matches_c(
        bytes in prop::collection::vec(any::<u8>(), 1..8),
        sot in prop_oneof![Just(4u32), Just(3u32), Just(5u32), 0u32..9],
    ) {
        check_cicp_read(&bytes, sot);
    }

    #[test]
    fn cicp_write_matches_c(in4 in any::<[u8; 4]>(), outsize in prop_oneof![Just(4u32), 1u32..8]) {
        check_cicp_write(in4, outsize);
    }

    #[test]
    fn cicp_dup_matches_c(in4 in any::<[u8; 4]>()) {
        let v = VideoSignalType {
            colour_primaries: in4[0],
            transfer_characteristics: in4[1],
            matrix_coefficients: in4[2],
            video_full_range_flag: in4[3],
        };
        let mut out = [0u8; 4];
        let c = unsafe { ref_cm_cicp_dup(in4.as_ptr(), out.as_mut_ptr()) };
        assert_eq!(c, 1);
        let d = type_video_signal_dup(&v);
        assert_eq!([d.colour_primaries, d.transfer_characteristics, d.matrix_coefficients, d.video_full_range_flag], out);
    }
}

#[test]
fn cicp_fixed_cases() {
    // SizeOfTag must be exactly 4; both sides fail without reading.
    for sot in [0u32, 1, 3, 5, u32::MAX] {
        check_cicp_read(&[1, 2, 3, 4, 5], sot);
    }
    // Short streams fail after consuming what they had.
    for len in 1..4 {
        check_cicp_read(&[7, 8, 9][..len], 4);
    }
    check_cicp_read(&[9, 16, 9, 1], 4);
    check_cicp_write([0, 0, 0, 0], 4);
    check_cicp_write([255, 255, 255, 255], 2); // truncated write still succeeds
}

// ---- IsIdentity / CloseEnough ----------------------------------------------------------------------

fn nudge(x: f64, k: i64) -> f64 {
    f64::from_bits(x.to_bits().wrapping_add(k as u64))
}

/// Deltas around the identity tolerance `1/65535` and the usual special values.
fn mdelta() -> impl Strategy<Value = f64> {
    let tol = 1.0 / 65535.0;
    prop_oneof![
        4 => Just(0.0),
        1 => Just(tol),
        1 => Just(-tol),
        1 => Just(0.5 * tol),
        1 => Just(-0.9 * tol),
        1 => Just(2.0 * tol),
        1 => Just(-2.0 * tol),
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
        1 => (-1.0f64..1.0),
        2 => (-4i64..=4).prop_map(move |k| nudge(tol, k)),
    ]
}

/// Matrices built from the identity plus per-element deltas, so that IsIdentity sits on its boundary.
fn near_identity() -> impl Strategy<Value = [[f64; 4]; 3]> {
    prop::array::uniform12(mdelta()).prop_map(|d| {
        let mut m = identity();
        for k in 0..12 {
            m[k / 4][k % 4] += d[k];
        }
        m
    })
}

fn check_is_identity(m: &[[f64; 4]; 3]) {
    let mut flat = [0.0f64; 12];
    for i in 0..3 {
        for j in 0..4 {
            flat[i * 4 + j] = m[i][j];
        }
    }
    let c = unsafe { ref_cm_is_identity(flat.as_ptr()) };
    assert_eq!(is_identity(m), c == 1, "IsIdentity mismatch {m:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50_000))]

    #[test]
    fn is_identity_matches_c(m in near_identity()) {
        check_is_identity(&m);
    }

    #[test]
    fn close_enough_matches_c(
        a in prop_oneof![
            (-2.0f64..2.0),
            Just(0.0), Just(1.0), Just(-0.0),
            Just(1.0 / 65535.0), Just(f64::NAN), Just(f64::INFINITY),
            (-4i64..=4).prop_map(|k| nudge(1.0 / 65535.0, k)),
        ],
        b in prop_oneof![
            (-2.0f64..2.0),
            Just(0.0), Just(1.0),
            Just(f64::NAN),
            (-4i64..=4).prop_map(|k| nudge(1.0 / 65535.0, k)),
        ],
    ) {
        let c = unsafe { ref_cm_close_enough(a, b) };
        prop_assert_eq!(close_enough(a, b), c == 1, "a={} b={}", a, b);
    }
}

#[test]
fn identity_matrix_matches_c() {
    let m = identity();
    check_is_identity(&m);
    let mut z = [[0.0f64; 4]; 3];
    check_is_identity(&z);
    z[0][0] = 1.0;
    check_is_identity(&z);
}

// ---- MHC2 ------------------------------------------------------------------------------------------

/// Builds a tag blob with the layout the reader expects, with random payload words. Offsets are valid unless
/// `use_offsets` is false, in which case the `offsets` override is used. The blob may be truncated.
fn build_mhc2(
    n: u32,
    vals: &[u32],
    with_matrix: bool,
    use_offsets: bool,
    offsets: [u32; 4],
    trunc: Option<usize>,
) -> Vec<u8> {
    let mut b = vec![0u8; 8];
    b[..4].copy_from_slice(b"MHC2");
    b.extend_from_slice(&n.to_be_bytes());
    let mut idx = 0usize;
    let mut next = || {
        let v = vals[idx % vals.len()];
        idx += 1;
        v
    };
    b.extend_from_slice(&next().to_be_bytes()); // min luminance
    b.extend_from_slice(&next().to_be_bytes()); // peak luminance
    let tbl = b.len();
    b.extend_from_slice(&[0u8; 16]);
    let mut offs = [0u32; 4];
    if with_matrix {
        offs[0] = b.len() as u32;
        for _ in 0..12 {
            b.extend_from_slice(&next().to_be_bytes());
        }
    }
    let count = n.min(CAP as u32);
    for k in 0..3 {
        offs[k + 1] = b.len() as u32;
        b.extend_from_slice(&SF32.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        for _ in 0..count {
            b.extend_from_slice(&next().to_be_bytes());
        }
    }
    if !use_offsets {
        offs = offsets;
    }
    for (k, o) in offs.iter().enumerate() {
        b[tbl + 4 * k..tbl + 4 * k + 4].copy_from_slice(&o.to_be_bytes());
    }
    if let Some(t) = trunc {
        b.truncate(t.min(b.len()));
    }
    b
}

fn mhc2_blob() -> impl Strategy<Value = Vec<u8>> {
    (
        prop_oneof![
            6 => 0u32..=12,
            2 => 13u32..=64,
            1 => Just(0u32),
            1 => Just(CAP as u32),
            1 => Just(CAP as u32 + 1),
            1 => any::<u32>(),
        ],
        prop::collection::vec(any::<u32>(), 4..24),
        any::<bool>(),
        prop::bool::weighted(0.8),
        any::<[u32; 4]>(),
        prop::option::weighted(0.2, 0usize..400),
    )
        .prop_map(|(n, vals, with_matrix, use_offsets, offsets, trunc)| {
            build_mhc2(n, &vals, with_matrix, use_offsets, offsets, trunc)
        })
}

fn check_mhc2_read(bytes: &[u8]) {
    // An empty stream cannot be opened by either side (C `_cmsMalloc(0)`), so there is nothing to compare.
    if bytes.is_empty() {
        return;
    }
    let mut n_c = 0u32;
    let mut d_c = vec![0.0f64; D_LEN];
    let mut pos_c = 0u32;
    let c = unsafe {
        ref_cm_mhc2_read(bytes.as_ptr(), bytes.len() as u32, &mut n_c, d_c.as_mut_ptr(), &mut pos_c)
    };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = io.seek(8).ok().and_then(|()| type_mhc2_read(&mut io).ok());
    assert_eq!(r.is_some(), c == 1, "MHC2 read ok mismatch bytes={bytes:?}");
    if let Some(m) = r {
        assert_eq!(io.tell(), pos_c, "position after MHC2 read bytes={bytes:?}");
        assert_mhc2_bits(&m, &d_c, n_c);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn mhc2_read_matches_c(bytes in mhc2_blob()) {
        check_mhc2_read(&bytes);
    }

    #[test]
    fn mhc2_read_random_bytes_match_c(bytes in prop::collection::vec(any::<u8>(), 1..200)) {
        check_mhc2_read(&bytes);
    }
}

/// Finite s15Fixed16-range values, including exact grid ties (k + 0.5) / 65536.
fn sval() -> impl Strategy<Value = f64> {
    prop_oneof![
        2 => Just(0.0),
        1 => Just(1.0),
        1 => Just(-1.0),
        1 => Just(1.0 / 65536.0),
        1 => Just(-1.0 / 65536.0),
        2 => (-100_000i64..100_000).prop_map(|k| (k as f64 + 0.5) / 65536.0),
        2 => (-32_000.0f64..32_000.0),
        1 => (-2.0f64..2.0),
    ]
}

/// Matrices: identity, identity plus boundary deltas, or arbitrary values (no NaN, as D9 excludes).
fn matrix_strategy() -> impl Strategy<Value = [[f64; 4]; 3]> {
    let finite_delta = mdelta().prop_filter("finite", |d| d.is_finite());
    prop_oneof![
        1 => Just(identity()),
        2 => prop::array::uniform12(finite_delta).prop_map(|d| {
            let mut m = identity();
            for k in 0..12 {
                m[k / 4][k % 4] += d[k];
            }
            m
        }),
        1 => prop::array::uniform12(sval()).prop_map(|v| {
            let mut m = [[0.0f64; 4]; 3];
            for k in 0..12 {
                m[k / 4][k % 4] = v[k];
            }
            m
        }),
    ]
}

fn mhc2_strategy() -> impl Strategy<Value = Mhc2> {
    prop_oneof![8 => 0u32..=40, 1 => Just(CAP as u32)]
        .prop_flat_map(|n| {
            let len = n as usize;
            (
                Just(n),
                prop::collection::vec(sval(), len),
                prop::collection::vec(sval(), len),
                prop::collection::vec(sval(), len),
                sval(),
                sval(),
                matrix_strategy(),
            )
        })
        .prop_map(|(n, red, green, blue, min, peak, matrix)| Mhc2 {
            curve_entries: n,
            red_curve: red,
            green_curve: green,
            blue_curve: blue,
            min_luminance: min,
            peak_luminance: peak,
            xyz2xyz_matrix: matrix,
        })
}

fn check_mhc2_write(m: &Mhc2, outsize: u32) {
    let d = pack(m);
    let mut out = vec![0u8; outsize as usize];
    let mut pos_c = 0u32;
    let c = unsafe { ref_cm_mhc2_write(m.curve_entries, d.as_ptr(), out.as_mut_ptr(), outsize, &mut pos_c) };
    let mut io = MemIo::open_write(outsize).unwrap();
    let base = write_type_base(&mut io, TagTypeSig::MHC2).is_ok();
    let r = type_mhc2_write(&mut io, m).is_ok();
    assert_eq!(base && r, c == 1, "MHC2 write ok mismatch n={} outsize={outsize}", m.curve_entries);
    assert_eq!(io.tell(), pos_c, "final position after MHC2 write n={} outsize={outsize}", m.curve_entries);
    assert_eq!(io.data(), &out[..], "MHC2 bytes n={} outsize={outsize}", m.curve_entries);
}

fn check_mhc2_dup(m: &Mhc2) {
    let d = pack(m);
    let mut n_c = 0u32;
    let mut d_c = vec![0.0f64; D_LEN];
    let c = unsafe { ref_cm_mhc2_dup(m.curve_entries, d.as_ptr(), &mut n_c, d_c.as_mut_ptr()) };
    let r = type_mhc2_dup(m);
    assert_eq!(r.is_ok(), c == 1, "MHC2 dup ok mismatch n={}", m.curve_entries);
    if let Ok(copy) = r {
        assert_eq!(&copy, m);
        assert_mhc2_bits(&copy, &d_c, n_c);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn mhc2_write_matches_c(
        m in mhc2_strategy(),
        outsize in prop_oneof![Just(65_536u32), 1u32..700],
    ) {
        check_mhc2_write(&m, outsize);
    }

    #[test]
    fn mhc2_dup_matches_c(m in mhc2_strategy()) {
        check_mhc2_dup(&m);
    }
}

#[test]
fn mhc2_fixed_cases() {
    // Identity matrix is not stored (offset 0). A matrix with a 1/65535 error is stored.
    let mut m = Mhc2 {
        curve_entries: 2,
        red_curve: vec![0.0, 1.0],
        green_curve: vec![0.5, 0.25],
        blue_curve: vec![2.0, -1.0],
        min_luminance: 0.5,
        peak_luminance: 1000.0,
        xyz2xyz_matrix: identity(),
    };
    check_mhc2_write(&m, 65_536);
    m.xyz2xyz_matrix[2][3] = 1.0 / 65535.0;
    check_mhc2_write(&m, 65_536);
    m.xyz2xyz_matrix[2][3] = 0.5 / 65535.0;
    check_mhc2_write(&m, 65_536);
    // Zero entries: the write succeeds (no curves), the read and the dup fail.
    let z = Mhc2 { curve_entries: 0, ..Default::default() };
    check_mhc2_write(&z, 65_536);
    check_mhc2_dup(&z);
    check_mhc2_read(&build_mhc2(0, &[1, 2, 3, 4], false, true, [0; 4], None));
    // CurveEntries at and above the 4096 limit.
    check_mhc2_read(&build_mhc2(4096, &[7, 8, 9], false, true, [0; 4], None));
    check_mhc2_read(&build_mhc2(4097, &[7, 8, 9], false, true, [0; 4], None));
    // Valid tag with a matrix, and with wrapped offsets that land back inside the blob.
    check_mhc2_read(&build_mhc2(3, &[0x0001_0000, 0x8000, 0xffff_0000], true, true, [0; 4], None));
    check_mhc2_read(&build_mhc2(3, &[0x0001_0000], true, false, [0xffff_fff8, 0, 0, 0], None));
    // Writing into a buffer that is too short truncates silently in both.
    check_mhc2_write(&m, 9);
    check_mhc2_write(&m, 40);
}
