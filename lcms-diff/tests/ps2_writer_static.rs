//! Differential tests: `lcms_core::ps2::emit` (unit ps2-writer-static) against the static emitters of
//! `src/cmsps2.c`, reached through `c/shim_ps2.c`. Output bytes and used-space counts are compared through
//! write-mode memory blocks of several sizes, so truncation is covered too (PLAN 4.7).
//!
//! C keeps global state (the column, the `RemoveCR` buffer, the `ctime` buffer, the fixed clock), so every
//! test that calls C takes `C_LOCK`. `Word2Byte` is checked exhaustively over all 65536 inputs.
use lcms_core::io::{IoHandler, MemIo, NullIo};
use lcms_core::named::Mlu;
use lcms_core::ps2::emit::*;
use lcms_core::types::{CieXyz, DateTime};
use lcms_diff::set_fixed_time;
use proptest::prelude::*;
use std::ffi::{c_char, c_void, CStr};
use std::sync::{Mutex, MutexGuard, Once};

extern "C" {
    fn ref_io_mem_open(buf: *mut u8, n: u32) -> *mut c_void;
    fn ref_io_null_open() -> *mut c_void;
    fn ref_io_used(io: *mut c_void) -> u32;
    fn ref_io_close(io: *mut c_void);
    fn ref_ps_reset_column();
    fn ref_ps_column() -> i32;
    fn ref_Word2Byte(w: u16) -> u8;
    fn ref_WriteByte(io: *mut c_void, b: u8);
    fn ref_RemoveCR(t: *const c_char) -> *const c_char;
    fn ref_EmitPSEscaped(io: *mut c_void, t: *const c_char);
    fn ref_EmitHeader(io: *mut c_void, title: *const c_char, h: *mut c_void);
    fn ref_EmitWhiteBlackD50(io: *mut c_void, x: f64, y: f64, z: f64);
    fn ref_EmitRangeCheck(io: *mut c_void);
    fn ref_EmitIntent(io: *mut c_void, intent: u32);
    fn ref_EmitLab2XYZ(io: *mut c_void);
    fn ref_EmitXYZ2Lab(io: *mut c_void);
    fn ref_EmitPQRStage(io: *mut c_void, do_bpc: i32);
    fn ref_EmitPQRStage_abs(io: *mut c_void, h: *mut c_void);
    fn ref_BuildColorantList(out: *mut c_char, n: u32, arr: *const u16);
    fn ref_Emit1Gamma(io: *mut c_void, curve: *mut c_void);
    fn ref_EmitNGamma3(io: *mut c_void, c0: *mut c_void, c1: *mut c_void, c2: *mut c_void);
    fn ref_EmitCIEBasedA(io: *mut c_void, curve: *mut c_void, x: f64, y: f64, z: f64);
    fn ref_EmitCIEBasedABC(
        io: *mut c_void,
        m: *const f64,
        c0: *mut c_void,
        c1: *mut c_void,
        c2: *mut c_void,
        x: f64,
        y: f64,
        z: f64,
    );
    fn ref_set_utc();
    fn ref_ctime(t: i64) -> *const c_char;
    fn ref_profile_text(desc: *const c_char, copy: *const c_char) -> *mut c_void;
    fn ref_profile_white(x: f64, y: f64, z: f64) -> *mut c_void;
    fn ref_profile_close(h: *mut c_void);
    fn cmsBuildGamma(ctx: *mut c_void, gamma: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
}

/// Serialises every test that calls into C. `RemoveCR`, `ctime` and `EmitHeader` use static buffers, the
/// column is the process-global `_cmsPSActualColumn`, and the fixed clock is shared.
static C_LOCK: Mutex<()> = Mutex::new(());
static UTC: Once = Once::new();

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn utc() {
    UTC.call_once(|| unsafe { ref_set_utc() });
}

/// Runs a C emitter on a write-mode memory block of `cap` bytes. Returns (block, used space, closure result).
fn c_mem<T>(cap: usize, f: impl FnOnce(*mut c_void) -> T) -> (Vec<u8>, u32, T) {
    let mut buf = vec![0u8; cap];
    let io = unsafe { ref_io_mem_open(buf.as_mut_ptr(), cap as u32) };
    let res = f(io);
    let used = unsafe { ref_io_used(io) };
    unsafe { ref_io_close(io) };
    (buf, used, res)
}

/// Runs a Rust emitter on a `MemIo` write block of `cap` bytes, with the same return shape as [`c_mem`].
fn r_mem<T>(cap: usize, f: impl FnOnce(&mut PsWriter<'_>) -> T) -> (Vec<u8>, u32, T) {
    let mut io = MemIo::open_write(cap as u32).unwrap();
    let res = {
        let mut w = PsWriter::new(&mut io);
        f(&mut w)
    };
    let used = io.used_space();
    (io.into_data(), used, res)
}

/// Asserts that the Rust and C runs wrote the same bytes and counted the same used space.
fn same_mem(r: (Vec<u8>, u32, ()), c: (Vec<u8>, u32, ())) -> Result<(), TestCaseError> {
    prop_assert_eq!(r.1, c.1, "used space");
    prop_assert!(
        r.0 == c.0,
        "block mismatch: rust {:?}\nc {:?}",
        String::from_utf8_lossy(&r.0),
        String::from_utf8_lossy(&c.0)
    );
    Ok(())
}

/// Checks one emitter at several block sizes around its full output length: 1, 7, 100, full-1, full, full+1.
fn check_all_caps(
    full: usize,
    c: impl Fn(*mut c_void),
    r: impl Fn(&mut PsWriter<'_>),
) -> Result<(), TestCaseError> {
    let mut caps = vec![1usize, 7, 100];
    if full > 1 {
        caps.push(full - 1);
    }
    caps.push(full);
    caps.push(full + 1);
    for cap in caps {
        let cr = c_mem(cap, |io| c(io));
        let rr = r_mem(cap, |w| r(w));
        same_mem((rr.0, rr.1, ()), (cr.0, cr.1, ()))?;
    }
    Ok(())
}

fn cstring_z(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.push(0);
    v
}

fn c_str_bytes(p: *const c_char) -> Vec<u8> {
    unsafe { CStr::from_ptr(p) }.to_bytes().to_vec()
}

/// Length of the full output of a Rust emitter (used space with an unbounded block).
fn full_len(f: impl Fn(&mut PsWriter<'_>)) -> usize {
    let mut io = NullIo::new();
    {
        let mut w = PsWriter::new(&mut io);
        f(&mut w);
    }
    io.used_space() as usize
}

/// Gregorian date and time of an epoch value (UTC), via Howard Hinnant's civil-from-days.
fn datetime_from_epoch(t: i64) -> DateTime {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    DateTime {
        year: y as u16,
        month: m as u16,
        day: d as u16,
        hours: (secs / 3600) as u16,
        minutes: ((secs % 3600) / 60) as u16,
        seconds: (secs % 60) as u16,
    }
}

fn finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits).prop_filter("finite", |v| v.is_finite()),
        -1.0e4f64..1.0e4,
        -1.0f64..2.0,
        prop::sample::select(vec![
            0.0,
            -0.0,
            0.5,
            0.0078125,
            1.0,
            0.964200,
            0.824900,
            1e-9,
            -1e-9,
            1e12,
            f64::MIN_POSITIVE
        ]),
    ]
}

/// Printable ASCII plus the line breaks that `RemoveCR` must replace, and the comma that `_cmsIOPrintf`
/// rewrites.
fn text_strategy(max: usize) -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(
        prop_oneof![
            8 => 0x20u8..0x7F,
            1 => Just(b'\n'),
            1 => Just(b'\r'),
            1 => Just(b','),
        ],
        0..max,
    )
}

// ---- Word2Byte ----

#[test]
fn word2byte_exhaustive() {
    let _g = lock();
    for w in 0..=u16::MAX {
        assert_eq!(word2byte(w), unsafe { ref_Word2Byte(w) }, "w = {w:#x}");
    }
}

// ---- WriteByte and the column ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn write_byte_matches_c(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let _g = lock();
        let cap = bytes.len() * 3 + 16;
        let (cb, cu, ccol) = c_mem(cap, |io| unsafe {
            ref_ps_reset_column();
            for &b in &bytes {
                ref_WriteByte(io, b);
            }
            ref_ps_column()
        });
        let (rb, ru, rcol) = r_mem(cap, |w| {
            for &b in &bytes {
                w.write_byte(b);
            }
            w.column()
        });
        same_mem((rb, ru, ()), (cb, cu, ()))?;
        prop_assert_eq!(rcol, ccol);
    }
}

// ---- EmitPSEscaped and RemoveCR ----

#[test]
fn escape_every_byte_value() {
    let _g = lock();
    for b in 0..=u8::MAX {
        let z = cstring_z(&[b]);
        let full = full_len(|w| emit_ps_escaped(w, &[b]));
        check_all_caps(
            full,
            |io| unsafe { ref_EmitPSEscaped(io, z.as_ptr() as *const c_char) },
            |w| emit_ps_escaped(w, &[b]),
        )
        .unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn escape_matches_c(txt in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _g = lock();
        let z = cstring_z(&txt);
        let (cb, cu, ()) = c_mem(4096, |io| unsafe { ref_EmitPSEscaped(io, z.as_ptr() as *const c_char) });
        let (rb, ru, ()) = r_mem(4096, |w| emit_ps_escaped(w, &txt));
        same_mem((rb, ru, ()), (cb, cu, ()))?;
    }

    #[test]
    fn remove_cr_matches_c(txt in proptest::collection::vec(any::<u8>(), 0..3000)) {
        let _g = lock();
        let z = cstring_z(&txt);
        let c = c_str_bytes(unsafe { ref_RemoveCR(z.as_ptr() as *const c_char) });
        prop_assert_eq!(remove_cr(&txt), c);
    }

    #[test]
    fn remove_cr_text_matches_c(txt in text_strategy(400)) {
        let _g = lock();
        let z = cstring_z(&txt);
        let c = c_str_bytes(unsafe { ref_RemoveCR(z.as_ptr() as *const c_char) });
        prop_assert_eq!(remove_cr(&txt), c);
    }
}

// ---- Header (EmitHeader with C-side profile texts and a fixed clock) ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn ctime_matches_c(t in 0i64..4_102_444_800) {
        let _g = lock();
        utc();
        let c = unsafe { CStr::from_ptr(ref_ctime(t)) }.to_str().unwrap().to_string();
        let c = c.trim_end_matches('\n');
        prop_assert_eq!(ctime_text(&datetime_from_epoch(t)), c);
    }

    #[test]
    fn header_matches_c(
        title in "[ -~]{0,40}",
        desc in text_strategy(330),
        copy in text_strategy(330),
        t in 0i64..4_000_000_000,
    ) {
        let _g = lock();
        utc();
        set_fixed_time(t);

        let dz = cstring_z(&desc);
        let cz = cstring_z(&copy);
        let tz = cstring_z(title.as_bytes());
        let prof = unsafe { ref_profile_text(dz.as_ptr() as *const c_char, cz.as_ptr() as *const c_char) };
        let (cb, cu, ()) = c_mem(4096, |io| unsafe { ref_EmitHeader(io, tz.as_ptr() as *const c_char, prof) });
        unsafe { ref_profile_close(prof) };

        // Rust side: MLUs built through the Rust API, then the same ASCII truncation as EmitHeader.
        let mut md = Mlu::alloc(1);
        assert!(md.set_ascii(&[], &[], &desc));
        let mut mc = Mlu::alloc(1);
        assert!(mc.set_ascii(&[], &[], &copy));
        let created = datetime_from_epoch(t);
        let (rb, ru, ()) = r_mem(4096, |w| {
            emit_header(w, &title, &header_ascii(Some(&md)), &header_ascii(Some(&mc)), &created)
        });
        same_mem((rb, ru, ()), (cb, cu, ()))?;
    }
}

#[test]
fn header_long_and_empty_texts() {
    let _g = lock();
    utc();
    set_fixed_time(1_700_000_000);
    let long: Vec<u8> = (0..600).map(|i| b'a' + (i % 26) as u8).collect();
    for (desc, copy) in [(Vec::new(), Vec::new()), (long.clone(), b"x\ny".to_vec())] {
        let dz = cstring_z(&desc);
        let cz = cstring_z(&copy);
        let tz = cstring_z(b"Title");
        let prof = unsafe { ref_profile_text(dz.as_ptr() as *const c_char, cz.as_ptr() as *const c_char) };
        let (cb, cu, ()) =
            c_mem(4096, |io| unsafe { ref_EmitHeader(io, tz.as_ptr() as *const c_char, prof) });
        unsafe { ref_profile_close(prof) };
        let mut md = Mlu::alloc(1);
        assert!(md.set_ascii(&[], &[], &desc));
        let mut mc = Mlu::alloc(1);
        assert!(mc.set_ascii(&[], &[], &copy));
        let created = datetime_from_epoch(1_700_000_000);
        let (rb, ru, ()) = r_mem(4096, |w| {
            emit_header(w, "Title", &header_ascii(Some(&md)), &header_ascii(Some(&mc)), &created)
        });
        same_mem((rb, ru, ()), (cb, cu, ())).unwrap();
    }
}

// ---- Fixed-text and numeric emitters ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn white_black_matches_c(
        x in finite_f64(), y in finite_f64(), z in finite_f64(),
    ) {
        let _g = lock();
        let bp = CieXyz { X: x, Y: y, Z: z };
        let full = full_len(|w| emit_white_black_d50(w, &bp));
        let cfull = c_mem(full + 64, |io| unsafe { ref_EmitWhiteBlackD50(io, x, y, z) });
        let rfull = r_mem(full + 64, |w| emit_white_black_d50(w, &bp));
        same_mem((rfull.0, rfull.1, ()), (cfull.0, cfull.1, ()))?;
    }

    #[test]
    fn intent_matches_c(intent in prop_oneof![0u32..14, any::<u32>()]) {
        let _g = lock();
        let full = full_len(|w| emit_intent(w, intent));
        check_all_caps(
            full,
            |io| unsafe { ref_EmitIntent(io, intent) },
            |w| emit_intent(w, intent),
        )?;
    }

    #[test]
    fn colorant_list_matches_c(
        arr in proptest::collection::vec(any::<u16>(), 0..24),
        n in 0u32..24,
    ) {
        let _g = lock();
        // C writes into a 512-byte buffer and needs `arr` to hold at least `n` values.
        let n_eff = n.min(arr.len() as u32);
        let mut out = vec![0 as c_char; 512];
        unsafe { ref_BuildColorantList(out.as_mut_ptr(), n_eff, arr.as_ptr()) };
        let c = c_str_bytes(out.as_ptr());
        prop_assert_eq!(build_colorant_list(&arr, n_eff).into_bytes(), c);
    }
}

#[test]
fn fixed_blocks_match_c() {
    let _g = lock();
    let full = full_len(emit_range_check);
    check_all_caps(full, |io| unsafe { ref_EmitRangeCheck(io) }, emit_range_check).unwrap();

    let full = full_len(emit_lab2xyz);
    check_all_caps(full, |io| unsafe { ref_EmitLab2XYZ(io) }, emit_lab2xyz).unwrap();

    let full = full_len(emit_xyz2lab);
    check_all_caps(full, |io| unsafe { ref_EmitXYZ2Lab(io) }, emit_xyz2lab).unwrap();
}

#[test]
fn pqr_bradford_matches_c() {
    let _g = lock();
    for do_bpc in [false, true] {
        let full = full_len(|w| emit_pqr_stage(w, do_bpc, None));
        check_all_caps(
            full,
            |io| unsafe { ref_EmitPQRStage(io, do_bpc as i32) },
            |w| emit_pqr_stage(w, do_bpc, None),
        )
        .unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn pqr_absolute_matches_c(x in -1.0e3f64..1.0e3, y in 0.0f64..2.0, z in -2.0f64..2.0) {
        let _g = lock();
        let white = CieXyz { X: x, Y: y, Z: z };
        let h = unsafe { ref_profile_white(x, y, z) };
        let (cb, cu, ()) = c_mem(4096, |io| unsafe { ref_EmitPQRStage_abs(io, h) });
        unsafe { ref_profile_close(h) };
        let (rb, ru, ()) = r_mem(4096, |w| emit_pqr_stage(w, false, Some(&white)));
        same_mem((rb, ru, ()), (cb, cu, ()))?;
    }
}

// ---- CSA emitters with gamma text captured from C ----

/// Gamma text that C writes for one curve (`Emit1Gamma`), captured from a memory block.
fn c_gamma_text(curve: *mut c_void) -> Vec<u8> {
    let (buf, used, ()) = c_mem(1 << 16, |io| unsafe { ref_Emit1Gamma(io, curve) });
    buf[..used as usize].to_vec()
}

/// Gamma text that C writes for three curves (`EmitNGamma`, n = 3), captured from a memory block.
fn c_ngamma_text(c0: *mut c_void, c1: *mut c_void, c2: *mut c_void) -> Vec<u8> {
    let (buf, used, ()) = c_mem(1 << 16, |io| unsafe { ref_EmitNGamma3(io, c0, c1, c2) });
    buf[..used as usize].to_vec()
}

#[test]
fn cie_based_a_matches_c() {
    let _g = lock();
    let bp = CieXyz { X: 0.0123, Y: 0.0, Z: 0.9 };
    for g in [1.0f64, 2.2, 1.0 / 2.4, 1.8, 0.5] {
        let curve = unsafe { cmsBuildGamma(std::ptr::null_mut(), g) };
        let gtext = c_gamma_text(curve);
        let (cb, cu, ()) = c_mem(1 << 14, |io| unsafe { ref_EmitCIEBasedA(io, curve, bp.X, bp.Y, bp.Z) });
        let (rb, ru, ()) = r_mem(1 << 14, |w| {
            emit_cie_based_a(
                w,
                |w| {
                    w.printf(&gtext);
                },
                &bp,
            )
        });
        same_mem((rb, ru, ()), (cb, cu, ())).unwrap();
        unsafe { cmsFreeToneCurve(curve) };
    }
}

#[test]
fn cie_based_abc_matches_c() {
    let _g = lock();
    let bp = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };
    let m = [0.4361, 0.3851, 0.1431, 0.2225, 0.7169, 0.0606, 0.0139, 0.0971, 0.7141];
    let triples = [(2.2, 2.2, 2.2), (2.2, 1.0, 1.8), (1.0, 1.0, 1.0)];
    for (g0, g1, g2) in triples {
        let c0 = unsafe { cmsBuildGamma(std::ptr::null_mut(), g0) };
        let c1 = unsafe { cmsBuildGamma(std::ptr::null_mut(), g1) };
        let c2 = unsafe { cmsBuildGamma(std::ptr::null_mut(), g2) };
        let ntext = c_ngamma_text(c0, c1, c2);
        let (cb, cu, ()) =
            c_mem(1 << 14, |io| unsafe { ref_EmitCIEBasedABC(io, m.as_ptr(), c0, c1, c2, bp.X, bp.Y, bp.Z) });
        let (rb, ru, ()) = r_mem(1 << 14, |w| {
            emit_cie_based_abc(
                w,
                &m,
                |w| {
                    w.printf(&ntext);
                },
                &bp,
            )
        });
        same_mem((rb, ru, ()), (cb, cu, ())).unwrap();
        unsafe {
            cmsFreeToneCurve(c0);
            cmsFreeToneCurve(c1);
            cmsFreeToneCurve(c2);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn cie_based_abc_matrix_matches_c(m in proptest::array::uniform9(-3.0f64..3.0)) {
        let _g = lock();
        let bp = CieXyz { X: 0.5, Y: 0.25, Z: 0.125 };
        let c0 = unsafe { cmsBuildGamma(std::ptr::null_mut(), 2.2) };
        let ntext = c_ngamma_text(c0, c0, c0);
        let (cb, cu, ()) = c_mem(1 << 14, |io| unsafe {
            ref_EmitCIEBasedABC(io, m.as_ptr(), c0, c0, c0, bp.X, bp.Y, bp.Z)
        });
        let (rb, ru, ()) = r_mem(1 << 14, |w| {
            emit_cie_based_abc(w, &m, |w| {
                w.printf(&ntext);
            }, &bp)
        });
        unsafe { cmsFreeToneCurve(c0) };
        same_mem((rb, ru, ()), (cb, cu, ()))?;
    }
}

// ---- IO handler: NULL counting ----

#[test]
fn null_handler_counts_match_c() {
    let _g = lock();
    let bp = CieXyz { X: 0.9642, Y: 1.0, Z: 0.8249 };
    let c_count = {
        let io = unsafe { ref_io_null_open() };
        unsafe { ref_EmitWhiteBlackD50(io, bp.X, bp.Y, bp.Z) };
        unsafe { ref_EmitPQRStage(io, 1) };
        unsafe { ref_EmitXYZ2Lab(io) };
        let n = unsafe { ref_io_used(io) };
        unsafe { ref_io_close(io) };
        n
    };
    let mut io = NullIo::new();
    {
        let mut w = PsWriter::new(&mut io);
        emit_white_black_d50(&mut w, &bp);
        emit_pqr_stage(&mut w, true, None);
        emit_xyz2lab(&mut w);
    }
    assert_eq!(io.used_space(), c_count);
}
