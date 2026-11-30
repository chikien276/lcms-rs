//! Differential tests for the types-ps-misc unit: `tagtypes::misc` (UcrBg, CrdInfo, Screening,
//! ViewingConditions) against the C handlers `Type_UcrBg_*`, `Type_CrdInfo_*`, `Type_Screening_*` and
//! `Type_ViewingConditions_*` in src/cmstypes.c, reached through the shim TU `c/shim_cmstypes.c`.
//!
//! Kinds used by the shim: 0 = UcrBg, 1 = CrdInfo, 2 = Screening, 3 = ViewingConditions.
extern crate lcms_diff; // links the libm exports the C objects need
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::Mlu;
use lcms_core::tagtypes::misc::*;
use lcms_core::types::{CieXyz, Screening, ScreeningChannel, ViewingConditions};
use proptest::collection::vec;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_psm_read_rewrite(
        kind: u32,
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        pos_after: *mut u32,
        n_items: *mut u32,
    ) -> i32;
    fn ref_psm_dup_write(
        kind: u32,
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_psm_ucrbg_build_write(
        nu: u32,
        ucr: *const u16,
        nb: u32,
        bg: *const u16,
        text: *const i8,
        has_desc: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_psm_crdinfo_build_write(
        strs: *const i8,
        mask: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_psm_screening_build_write(
        flag: u32,
        n: u32,
        freq: *const f64,
        angle: *const f64,
        spot: *const u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_psm_viewing_build_write(
        xyz: *const f64,
        illum: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

/// Output buffer for the C writers. The largest UcrBg (two 32760-entry curves and a 32000-byte text) fits.
const OUT: usize = 1 << 18;

/// Runs the Rust writer into a fresh memory buffer and returns the bytes written.
fn write_bytes(f: impl FnOnce(&mut dyn IoHandler) -> lcms_core::error::Result<()>) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    f(&mut io).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

/// Rust side of `ref_psm_read_rewrite`: `None` when the read fails, otherwise the re-serialized bytes and the
/// position after the read.
fn rust_read(kind: u32, bytes: &[u8], size_of_tag: u32) -> Option<(Vec<u8>, u32)> {
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let out = match kind {
        0 => read_ucr_bg(&ctx, &mut io, size_of_tag).ok().map(|v| write_bytes(|io| write_ucr_bg(io, &v)))?,
        1 => read_crd_info(&mut io, size_of_tag).ok().map(|m| write_bytes(|io| write_crd_info(io, &m)))?,
        2 => read_screening(&mut io).ok().map(|s| write_bytes(|io| write_screening(io, &s)))?,
        _ => read_viewing_conditions(&mut io)
            .ok()
            .map(|v| write_bytes(|io| write_viewing_conditions(io, &v)))?,
    };
    Some((out, io.tell()))
}

fn check_read(kind: u32, bytes: &[u8], size_of_tag: u32) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(()); // the memory handler rejects empty blocks (covered by the io tests)
    }
    let mut out = vec![0u8; OUT];
    let (mut out_len, mut pos, mut n) = (0u32, 0u32, 0u32);
    let c = unsafe {
        ref_psm_read_rewrite(
            kind,
            bytes.as_ptr(),
            bytes.len() as u32,
            size_of_tag,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
            &mut pos,
            &mut n,
        )
    };
    match (c, rust_read(kind, bytes, size_of_tag)) {
        (0, None) => Ok(()),
        (1, Some((rb, rpos))) => {
            if n != 1 {
                return Err(format!("kind {kind}: n_items {n}"));
            }
            if rpos != pos {
                return Err(format!("kind {kind}: position after read rust {rpos} vs C {pos}"));
            }
            let co = &out[..out_len as usize];
            if rb != co {
                return Err(format!(
                    "kind {kind}: re-serialized bytes differ\n rust {rb:02x?}\n C    {co:02x?}"
                ));
            }
            Ok(())
        }
        (c, r) => Err(format!("kind {kind} size {size_of_tag}: C status {c}, Rust ok={}", r.is_some())),
    }
}

fn check_dup(kind: u32, bytes: &[u8], size_of_tag: u32) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_psm_dup_write(
            kind,
            bytes.as_ptr(),
            bytes.len() as u32,
            size_of_tag,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
        )
    };
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let rust = match kind {
        0 => read_ucr_bg(&ctx, &mut io, size_of_tag)
            .ok()
            .map(|v| write_bytes(|io| write_ucr_bg(io, &dup_ucr_bg(&v)))),
        1 => read_crd_info(&mut io, size_of_tag)
            .ok()
            .map(|m| dup_crd_info(&m).map(|d| write_bytes(|io| write_crd_info(io, &d))).unwrap()),
        2 => read_screening(&mut io).ok().map(|s| write_bytes(|io| write_screening(io, &s))),
        _ => {
            read_viewing_conditions(&mut io).ok().map(|v| write_bytes(|io| write_viewing_conditions(io, &v)))
        }
    };
    match (c, rust) {
        (0, None) => Ok(()),
        (1, Some(rb)) => {
            let co = &out[..out_len as usize];
            if rb != co {
                return Err(format!("dup kind {kind}: bytes differ rust {rb:02x?} C {co:02x?}"));
            }
            Ok(())
        }
        (c, r) => Err(format!("dup kind {kind}: C status {c}, Rust ok={}", r.is_some())),
    }
}

// ---- generators ----

/// A curve count and its data. Mostly consistent, sometimes truncated, with a few counts that hit the 32760 limit.
fn curve_part() -> impl Strategy<Value = (u32, Vec<u16>)> {
    prop_oneof![
        8 => (0u32..=40).prop_flat_map(|n| (Just(n), vec(any::<u16>(), n as usize))),
        1 => (0u32..=40).prop_flat_map(|n| (Just(n), vec(any::<u16>(), 0..=40))),
        1 => Just((0u32, Vec::new())),
        1 => prop_oneof![Just(32760u32), Just(32761), Just(u32::MAX), Just(0x8000_0000)].prop_map(|n| (n, Vec::new())),
    ]
}

/// Text bytes with NUL positions chosen at random (strlen semantics apply on both sides).
fn text_part() -> impl Strategy<Value = Vec<u8>> {
    vec(prop_oneof![9 => any::<u8>(), 1 => Just(0u8)], 0..=130)
}

fn ucr_blob(ucr: &(u32, Vec<u16>), bg: &(u32, Vec<u16>), text: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&ucr.0.to_be_bytes());
    for v in &ucr.1 {
        b.extend_from_slice(&v.to_be_bytes());
    }
    b.extend_from_slice(&bg.0.to_be_bytes());
    for v in &bg.1 {
        b.extend_from_slice(&v.to_be_bytes());
    }
    b.extend_from_slice(text);
    b
}

/// One CrdInfo string: declared count, and the bytes actually present.
fn crd_string() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        8 => vec(prop_oneof![9 => 1u8..=255, 1 => Just(0u8)], 0..=40),
        1 => Just(Vec::new()),
    ]
}

fn crd_blob(parts: &[Vec<u8>], counts: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    for (p, &c) in parts.iter().zip(counts) {
        b.extend_from_slice(&c.to_be_bytes());
        b.extend_from_slice(p);
    }
    b
}

fn crd_count() -> impl Strategy<Value = u32> {
    prop_oneof![
        8 => 0u32..=40,
        1 => prop_oneof![Just(0xffff_fffbu32), Just(0xffff_fffc), Just(0xffff_ffff), Just(0x7fff_ffff)],
    ]
}

// ---- fixed cases ----

#[test]
fn ucr_bg_fixed_cases() {
    let ok_ucr = (2u32, vec![0x1234u16, 0xffff]);
    let ok_bg = (3u32, vec![0u16, 0x8000, 0xffff]);
    let blob = ucr_blob(&ok_ucr, &ok_bg, b"ab\0cd");
    let n = blob.len() as u32;
    for size in [n, n - 1, n + 1, n - 4, 0x8000_0000, 0x7fff_ffff] {
        check_read(0, &blob, size).unwrap();
    }
    // a zero-entry curve and the 32760 limit
    check_read(0, &ucr_blob(&(0, vec![]), &ok_bg, b""), 100).unwrap();
    check_read(0, &ucr_blob(&(32761, vec![]), &ok_bg, b""), 1 << 20).unwrap();
    // description boundaries: 32000 accepted, 32001 rejected
    let text = vec![b'x'; 32001];
    let blob = ucr_blob(&(1, vec![5]), &(1, vec![6]), &text);
    check_read(0, &blob, blob.len() as u32).unwrap();
    check_read(0, &blob, (blob.len() - 1) as u32).unwrap();
    let blob = ucr_blob(&(1, vec![5]), &(1, vec![6]), &text[..32000]);
    check_read(0, &blob, blob.len() as u32).unwrap();
    // the largest curves with the largest description
    let big: Vec<u16> = (0..32760u32).map(|i| (i * 7) as u16).collect();
    let big_text = vec![b'q'; 32000];
    let blob = ucr_blob(&(32760, big.clone()), &(32760, big.clone()), &big_text);
    check_read(0, &blob, blob.len() as u32).unwrap();
    let blob = ucr_blob(&(32761, big.clone()), &(1, vec![1]), &[]);
    check_read(0, &blob, blob.len() as u32).unwrap();
}

#[test]
fn crd_info_fixed_cases() {
    let parts = vec![b"Product".to_vec(), Vec::new(), b"CRD0".to_vec(), b"x\0y".to_vec(), b"d".to_vec()];
    let counts: Vec<u32> = parts.iter().map(|p| p.len() as u32).collect();
    let blob = crd_blob(&parts, &counts);
    let n = blob.len() as u32;
    for size in [n, n - 1, n + 7, 0x8000_0001] {
        check_read(1, &blob, size).unwrap();
    }
    // count just above the tag size, count at UINT_MAX - 3 and UINT_MAX - 4
    let blob = crd_blob(&parts, &[0xffff_fffb, 0, 0, 0, 0]);
    check_read(1, &blob, 0xffff_fffb + 4).unwrap();
    let blob = crd_blob(&parts, &[0xffff_fffc, 0, 0, 0, 0]);
    check_read(1, &blob, 0xffff_ffff).unwrap();
    // count one more than the bytes available
    let blob = crd_blob(&parts, &[8, 0, 0, 0, 0]);
    check_read(1, &blob, 100).unwrap();
}

#[test]
fn screening_fixed_cases() {
    let mut b = 7u32.to_be_bytes().to_vec();
    b.extend(20u32.to_be_bytes());
    for i in 0..20u32 {
        b.extend((0x0001_0000 + i * 0x800).to_be_bytes());
        b.extend((0xffff_0000u32.wrapping_add(i * 0x100)).to_be_bytes());
        b.extend(i.to_be_bytes());
    }
    for len in [0usize, 4, 8, 19, 20, 27, 28, 8 + 15 * 12, 8 + 15 * 12 - 1, b.len()] {
        check_read(2, &b[..len.min(b.len())], 1000).unwrap();
    }
    // nChannels 16 is kept as is (no clamp)
    let mut b16 = 0u32.to_be_bytes().to_vec();
    b16.extend(16u32.to_be_bytes());
    b16.extend(vec![0u8; 16 * 12]);
    check_read(2, &b16, 0).unwrap();
}

#[test]
fn viewing_fixed_cases() {
    let mut b = vec![0u8; 28];
    b[..4].copy_from_slice(&0x0000_f6d6u32.to_be_bytes());
    b[27] = 9;
    for len in [0usize, 11, 12, 23, 24, 27, 28] {
        check_read(3, &b[..len], 28).unwrap();
    }
    check_read(3, &b, 28).unwrap();
}

#[test]
fn max_size_ucr_bg_writer_matches_c() {
    let big: Vec<u16> = (0..32760u32).map(|i| (i * 13 + 1) as u16).collect();
    let text = vec![b'z'; 32000];
    let mut text_c = text.clone();
    text_c.push(0);
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_psm_ucrbg_build_write(
            32760,
            big.as_ptr(),
            32760,
            big.as_ptr(),
            text_c.as_ptr() as *const i8,
            1,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
        )
    };
    assert_eq!(c, 1);
    let ctx = Context::new();
    let v = lcms_core::types::UcrBg {
        ucr: ToneCurve::build_tabulated16(&ctx, &big).unwrap(),
        bg: ToneCurve::build_tabulated16(&ctx, &big).unwrap(),
        desc: {
            let mut m = Mlu::alloc(1);
            assert!(m.set_ascii(b"", b"", &text));
            m
        },
    };
    let rb = write_bytes(|io| write_ucr_bg(io, &v));
    assert_eq!(rb, &out[..out_len as usize]);
}

// ---- proptest: read and re-serialize ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn ucr_bg_read(ucr in curve_part(), bg in curve_part(), text in text_part(), tail in vec(any::<u8>(), 0..=4),
                   size_seed in any::<u32>()) {
        let mut blob = ucr_blob(&ucr, &bg, &text);
        blob.extend_from_slice(&tail);
        let size = if size_seed % 10 == 0 { size_seed } else {
            (blob.len() as i64 + (size_seed % 17) as i64 - 8).clamp(0, u32::MAX as i64) as u32
        };
        prop_assert!(check_read(0, &blob, size).is_ok(), "{:?}", check_read(0, &blob, size));
    }

    #[test]
    fn crd_info_read(parts in vec(crd_string(), 5..=5), counts in vec(crd_count(), 5..=5),
                     delta in -8i64..=8, honest in any::<bool>()) {
        let real: Vec<u32> = parts.iter().map(|p| p.len() as u32).collect();
        let counts: Vec<u32> = if honest { real.clone() } else { counts };
        let blob = crd_blob(&parts, &counts);
        let total: i64 = parts.iter().map(|p| p.len() as i64 + 4).sum();
        let size = (total + delta).clamp(0, u32::MAX as i64) as u32;
        prop_assert!(check_read(1, &blob, size).is_ok(), "{:?}", check_read(1, &blob, size));
    }

    #[test]
    fn screening_read(flag in any::<u32>(), n in prop_oneof![0u32..=20, any::<u32>()],
                      data in vec(any::<u8>(), 0..=12 * 20)) {
        let mut b = flag.to_be_bytes().to_vec();
        b.extend(n.to_be_bytes());
        b.extend(data);
        prop_assert!(check_read(2, &b, 0).is_ok(), "{:?}", check_read(2, &b, 0));
    }

    #[test]
    fn viewing_read(data in vec(any::<u8>(), 0..=40), size in any::<u32>()) {
        prop_assert!(check_read(3, &data, size).is_ok(), "{:?}", check_read(3, &data, size));
    }

    #[test]
    fn dup_matches_c(kind in 0u32..4, text in text_part(), parts in vec(crd_string(), 5..=5)) {
        let counts: Vec<u32> = parts.iter().map(|p| p.len() as u32).collect();
        let (blob, size) = match kind {
            0 => {
                let b = ucr_blob(&(1, vec![9]), &(2, vec![3, 4]), &text);
                let n = b.len() as u32;
                (b, n)
            }
            1 => {
                let b = crd_blob(&parts, &counts);
                let total: u32 = parts.iter().map(|p| p.len() as u32 + 4).sum();
                (b, total)
            }
            2 => {
                let mut b = 1u32.to_be_bytes().to_vec();
                b.extend(1u32.to_be_bytes());
                b.extend(0x0001_8000u32.to_be_bytes());
                b.extend(0x0000_8000u32.to_be_bytes());
                b.extend(5u32.to_be_bytes());
                (b, 0)
            }
            _ => (vec![0x3f, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0),
        };
        prop_assert!(check_dup(kind, &blob, size).is_ok(), "{:?}", check_dup(kind, &blob, size));
    }
}

// ---- proptest: writers on objects built on the C side ----

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn ucr_bg_build_write(ucr in vec(any::<u16>(), 1..=300), bg in vec(any::<u16>(), 1..=300),
                          text in text_part(), has_desc in any::<bool>()) {
        let mut text_c = text.clone();
        text_c.push(0);
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe {
            ref_psm_ucrbg_build_write(
                ucr.len() as u32, ucr.as_ptr(), bg.len() as u32, bg.as_ptr(), text_c.as_ptr() as *const i8,
                has_desc as u32, out.as_mut_ptr(), OUT as u32, &mut out_len,
            )
        };
        // C fails the write when the description has no entries (NULL text buffer), otherwise it succeeds.
        let ctx = Context::new();
        let mut desc = Mlu::alloc(if has_desc { 1 } else { 0 });
        if has_desc {
            prop_assert!(desc.set_ascii(b"", b"", &text));
        }
        let v = lcms_core::types::UcrBg {
            ucr: ToneCurve::build_tabulated16(&ctx, &ucr).unwrap(),
            bg: ToneCurve::build_tabulated16(&ctx, &bg).unwrap(),
            desc,
        };
        let mut io = MemIo::open_write(OUT as u32).unwrap();
        let r = write_ucr_bg(&mut io, &v);
        match c {
            1 => {
                prop_assert!(r.is_ok(), "C wrote, Rust failed: {:?}", r);
                let n = io.tell() as usize;
                prop_assert_eq!(&io.data()[..n], &out[..out_len as usize]);
            }
            2 => prop_assert!(r.is_err() && !has_desc, "C failed (has_desc {}), Rust {:?}", has_desc, r),
            c => prop_assert!(false, "unexpected C status {}", c),
        }
    }

    #[test]
    fn crd_info_build_write(strs in vec(vec(1u8..=255, 0..=40), 5..=5), mask in 0u32..32) {
        // 5 NUL-terminated slots of 64 bytes, as the shim expects
        let mut slots = vec![0i8; 5 * 64];
        for (i, s) in strs.iter().enumerate() {
            for (j, &b) in s.iter().enumerate() {
                slots[i * 64 + j] = b as i8;
            }
        }
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe { ref_psm_crdinfo_build_write(slots.as_ptr(), mask, out.as_mut_ptr(), OUT as u32, &mut out_len) };
        let mut m = Mlu::alloc(5);
        for (i, sec) in CRD_INFO_SECTIONS.iter().enumerate() {
            if mask & (1 << i) != 0 {
                prop_assert!(m.set_ascii(b"PS", sec, &strs[i]));
            }
        }
        let rust = {
            let mut io = MemIo::open_write(OUT as u32).unwrap();
            match write_crd_info(&mut io, &m) {
                Ok(()) => {
                    let n = io.tell() as usize;
                    Some(io.data()[..n].to_vec())
                }
                Err(_) => None,
            }
        };
        match (c, rust) {
            (1, Some(rb)) => prop_assert_eq!(rb, &out[..out_len as usize]),
            (2, None) => {}
            (c, r) => prop_assert!(false, "C status {} Rust ok={}", c, r.is_some()),
        }
    }

    #[test]
    fn screening_build_write(flag in any::<u32>(), n in 0u32..=16,
                             freq in vec(-30000.0f64..30000.0, 16), angle in vec(-30000.0f64..30000.0, 16),
                             spot in vec(any::<u32>(), 16)) {
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe {
            ref_psm_screening_build_write(flag, n, freq.as_ptr(), angle.as_ptr(), spot.as_ptr(), out.as_mut_ptr(),
                OUT as u32, &mut out_len)
        };
        prop_assert_eq!(c, 1);
        let channels: Vec<ScreeningChannel> = (0..n as usize)
            .map(|i| ScreeningChannel { frequency: freq[i], screen_angle: angle[i], spot_shape: spot[i] })
            .collect();
        let sc = Screening { flag, channels };
        let rb = write_bytes(|io| write_screening(io, &sc));
        prop_assert_eq!(rb, &out[..out_len as usize]);
    }

    #[test]
    fn viewing_build_write(xyz in vec(-30000.0f64..30000.0, 6), illum in any::<u32>()) {
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe { ref_psm_viewing_build_write(xyz.as_ptr(), illum, out.as_mut_ptr(), OUT as u32, &mut out_len) };
        prop_assert_eq!(c, 1);
        let vc = ViewingConditions {
            illuminant_xyz: CieXyz { X: xyz[0], Y: xyz[1], Z: xyz[2] },
            surround_xyz: CieXyz { X: xyz[3], Y: xyz[4], Z: xyz[5] },
            illuminant_type: illum,
        };
        let rb = write_bytes(|io| write_viewing_conditions(io, &vc));
        prop_assert_eq!(rb, &out[..out_len as usize]);
    }
}
