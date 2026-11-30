//! Differential tests for the types-core unit: UTF-16 helpers and position tables of
//! `lcms_core::tagtypes::common` against the static C helpers in src/cmstypes.c, reached through the
//! shim TU `c/shim_cmstypes.c` (which replaces cmstypes.c in the build).
#![allow(non_snake_case)]
use lcms_core::io::codec::{read_u32, write_u32};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::codec::WChar;
use lcms_core::tagtypes::common::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_tc_wchar_size() -> u32;
    fn ref_tc_is_surrogate(u: u32) -> i32;
    fn ref_tc_is_high_surrogate(u: u32) -> i32;
    fn ref_tc_is_low_surrogate(u: u32) -> i32;
    fn ref_tc_surrogate_to_utf32(h: u32, l: u32) -> u32;
    fn ref_tc_read_wchar(buf: *const u8, size: u32, n: u32, out: *mut i32, pos: *mut u32) -> i32;
    fn ref_tc_write_wchar(arr: *const i32, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_tc_read_postable(
        buf: *const u8,
        size: u32,
        start: u32,
        count: u32,
        base: u32,
        fail_at: u32,
        log: *mut u32,
        maxlog: u32,
        nlog: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_tc_write_postable(
        out: *mut u8,
        outsize: u32,
        start_words: u32,
        size_of_tag: u32,
        count: u32,
        base: u32,
        fail_at: u32,
        log: *mut u32,
        maxlog: u32,
        nlog: *mut u32,
        pos: *mut u32,
    ) -> i32;
}

#[test]
fn wchar_is_32_bit() {
    assert_eq!(unsafe { ref_tc_wchar_size() }, 4);
}

#[test]
fn surrogate_predicates_exhaustive_u16_and_edges() {
    for u in (0..=0x1_0000u32).chain([0xffff_fc00, 0xffff_ffff, 0xd800 | 0x8000_0000]) {
        unsafe {
            assert_eq!(is_surrogate(u) as i32, ref_tc_is_surrogate(u), "{u:#x}");
            assert_eq!(is_high_surrogate(u) as i32, ref_tc_is_high_surrogate(u), "{u:#x}");
            assert_eq!(is_low_surrogate(u) as i32, ref_tc_is_low_surrogate(u), "{u:#x}");
        }
    }
    // every high/low pair of u16 units
    for h in (0xd800u32..0xe000).step_by(1) {
        for l in (0xd800u32..0xe000).step_by(7) {
            assert_eq!(surrogate_to_utf32(h, l), unsafe { ref_tc_surrogate_to_utf32(h, l) });
        }
    }
    for (h, l) in [(0, 0), (0xffff, 0xffff), (0xffff_ffff, 5)] {
        assert_eq!(surrogate_to_utf32(h, l), unsafe { ref_tc_surrogate_to_utf32(h, l) });
    }
}

fn units_to_bytes(u: &[u16]) -> Vec<u8> {
    u.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn check_read(bytes: &[u8], n: u32, with_array: bool) {
    if bytes.is_empty() {
        return;
    }
    let cap = (n.min(64) as usize) + 2;
    let mut c_out = vec![0x7777i32; cap];
    let mut c_pos = 0u32;
    let c_ok = unsafe {
        ref_tc_read_wchar(
            bytes.as_ptr(),
            bytes.len() as u32,
            n,
            if with_array { c_out.as_mut_ptr() } else { std::ptr::null_mut() },
            &mut c_pos,
        )
    };
    let mut io = MemIo::open_read(bytes).unwrap();
    let mut r_out: Vec<WChar> = vec![0x7777; cap];
    let r = read_wchar_array(&mut io, n, if with_array { Some(&mut r_out[..]) } else { None });
    assert_eq!(r.is_ok(), c_ok == 1, "ok mismatch n={n} bytes={bytes:?}");
    assert_eq!(io.tell(), c_pos, "position mismatch n={n} bytes={bytes:?}");
    if with_array {
        assert_eq!(r_out, c_out, "output mismatch n={n} bytes={bytes:?}");
    }
}

#[test]
fn read_wchar_cases() {
    let cases: Vec<Vec<u16>> = vec![
        vec![0x41, 0x42, 0x43],
        vec![0x41, 0xd83d, 0xde00, 0x42],
        vec![0xd83d, 0xde00],
        vec![0xde00, 0xd83d],
        vec![0xd83d, 0x41],
        vec![0xdc00],
        vec![0x0, 0xffff, 0xd7ff, 0xe000],
    ];
    for u in &cases {
        let b = units_to_bytes(u);
        for n in 0..=(u.len() as u32 + 2) {
            check_read(&b, n, true);
            check_read(&b, n, false);
        }
    }
    // huge n: cast to a negative cmsInt32Number reads nothing with an array, fails when skipping
    let b = units_to_bytes(&[1, 2, 3, 4]);
    for n in [0x8000_0000u32, 0x8000_0001, 0xffff_ffff] {
        check_read(&b, n, true);
        check_read(&b, n.min(0x20), false);
    }
    // odd byte count
    check_read(&[0, 0x41, 0], 2, true);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn read_wchar_random(units in proptest::collection::vec(prop_oneof![any::<u16>(), 0xd7f0u16..0xe010, 0u16..0x80], 1..24), n in 0u32..30) {
        let b = units_to_bytes(&units);
        check_read(&b, n, true);
        check_read(&b, n, false);
    }

    #[test]
    fn write_wchar_random(arr in proptest::collection::vec(prop_oneof![any::<i32>(), -3i32..0x10, 0xd7f0i32..0xe010, 0xfff0i32..0x10010], 0..20), extra in 0u32..3) {
        let n = arr.len();
        let outsize = (n as u32 * 2).saturating_sub(extra.min(n as u32 * 2)).max(1).min(n as u32 * 2 + 1);
        let mut c_out = vec![0u8; outsize as usize];
        let mut c_pos = 0u32;
        let c_ok = unsafe { ref_tc_write_wchar(arr.as_ptr(), n as u32, c_out.as_mut_ptr(), outsize, &mut c_pos) };
        let mut io = MemIo::open_write(outsize).unwrap();
        let r = write_wchar_array(&mut io, &arr);
        prop_assert_eq!(r.is_ok(), c_ok == 1);
        prop_assert_eq!(io.tell(), c_pos);
        prop_assert_eq!(io.data(), &c_out[..]);
    }
}

#[test]
fn write_wchar_edges() {
    let arr: Vec<i32> =
        vec![0, 0x41, 0xd7ff, 0xd800, 0xdfff, 0xe000, 0xffff, 0x10000, 0x10ffff, 0x7fff_ffff, -1, i32::MIN];
    let mut c_out = vec![0u8; 64];
    let mut c_pos = 0;
    let ok =
        unsafe { ref_tc_write_wchar(arr.as_ptr(), arr.len() as u32, c_out.as_mut_ptr(), 64, &mut c_pos) };
    let mut io = MemIo::open_write(64).unwrap();
    assert!(write_wchar_array(&mut io, &arr).is_ok() && ok == 1);
    assert_eq!(io.data(), &c_out[..]);
    assert_eq!(io.tell(), c_pos);
}

fn run_read_pt(bytes: &[u8], start: u32, count: u32, base: u32, fail_at: u32) {
    let mut log = vec![0u32; 4 * 16];
    let mut nlog = 0u32;
    let mut pos = 0u32;
    let c_ok = unsafe {
        ref_tc_read_postable(
            bytes.as_ptr(),
            bytes.len() as u32,
            start,
            count,
            base,
            fail_at,
            log.as_mut_ptr(),
            16,
            &mut nlog,
            &mut pos,
        )
    };
    let mut io = MemIo::open_read(bytes).unwrap();
    let _ = io.seek(start);
    let mut rlog: Vec<[u32; 4]> = Vec::new();
    let r = read_position_table(&mut io, count, base, |io, i, size| {
        let t = io.tell();
        let v = read_u32(io);
        rlog.push([i, size, t, v.as_ref().copied().unwrap_or(0)]);
        v?;
        if i == fail_at {
            return Err(lcms_core::error::Error::new(lcms_core::error::ErrorCode::Read, "cb"));
        }
        Ok(())
    });
    assert_eq!(r.is_ok(), c_ok == 1, "ok: count={count} base={base} fail_at={fail_at}");
    assert_eq!(io.tell(), pos, "pos: count={count} base={base} fail_at={fail_at}");
    assert_eq!(rlog.len() as u32, nlog);
    for (i, e) in rlog.iter().enumerate().take(16) {
        assert_eq!(&log[i * 4..i * 4 + 4], e, "log entry {i}");
    }
}

fn table_bytes(entries: &[(u32, u32)], tail: &[u32]) -> Vec<u8> {
    let mut v = Vec::new();
    for (o, s) in entries {
        v.extend(o.to_be_bytes());
        v.extend(s.to_be_bytes());
    }
    for t in tail {
        v.extend(t.to_be_bytes());
    }
    v
}

#[test]
fn read_position_table_cases() {
    // directory at 0 (3 entries = 24 bytes), data words from 24
    let b = table_bytes(&[(24, 4), (28, 4), (24, 4)], &[0xa1, 0xb2, 0xc3]);
    for count in 0..6 {
        for fail_at in [u32::MAX, 0, 1, 2] {
            run_read_pt(&b, 0, count, 0, fail_at);
        }
    }
    // base offset and start position
    let mut b2 = vec![0u8; 8];
    b2.extend(table_bytes(&[(8, 4), (12, 4)], &[7, 9]));
    for base in [0u32, 8, 0xffff_fff0, 100] {
        run_read_pt(&b2, 8, 2, base, u32::MAX);
    }
    // offsets outside the block (seek failure)
    let b3 = table_bytes(&[(1000, 4)], &[1]);
    run_read_pt(&b3, 0, 1, 0, u32::MAX);
    // offset overflow wraps with base
    let b4 = table_bytes(&[(0xffff_fff8, 4)], &[1, 2]);
    run_read_pt(&b4, 0, 1, 16, u32::MAX);
    // start beyond reported size (wrapping subtraction)
    run_read_pt(&b, 24, 1, 0, u32::MAX);
    run_read_pt(&b, 30, 1, 0, u32::MAX);
    run_read_pt(&b, 0, u32::MAX, 0, u32::MAX);
}

fn run_write_pt(outsize: u32, start_words: u32, size_of_tag: u32, count: u32, base: u32, fail_at: u32) {
    let mut c_out = vec![0u8; outsize as usize];
    let mut log = vec![0u32; 4 * 16];
    let mut nlog = 0u32;
    let mut pos = 0u32;
    let c_ok = unsafe {
        ref_tc_write_postable(
            c_out.as_mut_ptr(),
            outsize,
            start_words,
            size_of_tag,
            count,
            base,
            fail_at,
            log.as_mut_ptr(),
            16,
            &mut nlog,
            &mut pos,
        )
    };
    let mut io = MemIo::open_write(outsize).unwrap();
    for i in 0..start_words {
        write_u32(&mut io, 0xdead_0000 + i).unwrap();
    }
    let mut rlog: Vec<[u32; 4]> = Vec::new();
    let r = write_position_table(&mut io, size_of_tag, count, base, |io, n, sz| {
        rlog.push([n, sz, io.tell(), 0]);
        for _ in 0..(n % 3) + 1 {
            write_u32(io, 0x100 + n)?;
        }
        if n == fail_at {
            return Err(lcms_core::error::Error::new(lcms_core::error::ErrorCode::Write, "cb"));
        }
        Ok(())
    });
    let tag =
        format!("out={outsize} sw={start_words} sot={size_of_tag} count={count} base={base} fail={fail_at}");
    assert_eq!(r.is_ok(), c_ok == 1, "ok {tag}");
    assert_eq!(io.tell(), pos, "pos {tag}");
    assert_eq!(io.data(), &c_out[..], "bytes {tag}");
    assert_eq!(rlog.len() as u32, nlog, "nlog {tag}");
    for (i, e) in rlog.iter().enumerate().take(16) {
        assert_eq!(&log[i * 4..i * 4 + 4], e, "log {i} {tag}");
    }
}

#[test]
fn write_position_table_cases() {
    for count in 0..6u32 {
        for fail_at in [u32::MAX, 0, 2] {
            for base in [0u32, 4, 0xffff_fff0] {
                for start_words in [0u32, 1, 3] {
                    run_write_pt(512, start_words, 0x55, count, base, fail_at);
                }
            }
        }
    }
    // too-small output: write failures at different stages
    for outsize in 1..80 {
        run_write_pt(outsize, 1, 9, 3, 0, u32::MAX);
    }
}

#[test]
fn position_table_round_trip_via_c_reader() {
    let mut io = MemIo::open_write(256).unwrap();
    write_position_table(&mut io, 0, 4, 0, |io, n, _| {
        for _ in 0..(n % 3) + 1 {
            write_u32(io, 0x100 + n)?;
        }
        Ok(())
    })
    .unwrap();
    let data = io.into_data();
    run_read_pt(&data, 0, 4, 0, u32::MAX);
}
