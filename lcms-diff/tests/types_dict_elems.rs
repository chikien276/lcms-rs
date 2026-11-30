//! Differential tests for the types-dict-elems unit: `tagtypes::dict_elems` against the static dictionary
//! helpers of src/cmstypes.c (AllocArray, ReadOffsetArray, WriteOffsetArray, ReadOneWChar, WriteOneWChar,
//! ReadOneMLUC, WriteOneMLUC, mywcslen) through the shim TU `c/shim_cmstypes.c`.
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::Mlu;
use lcms_core::tagtypes::dict_elems::*;
use lcms_core::tagtypes::mluc::write_mlu;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_de_alloc(count: u32, length: u32) -> i32;
    fn ref_de_read_dir(
        buf: *const u8,
        size: u32,
        count: u32,
        length: u32,
        base: u32,
        sot_in: i32,
        out: *mut u32,
        sot_out: *mut i32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_de_write_dir(
        inp: *const u32,
        count: u32,
        length: u32,
        out: *mut u8,
        outsize: u32,
        len: *mut u32,
    ) -> i32;
    fn ref_de_read_wchar(
        buf: *const u8,
        size: u32,
        off: u32,
        sz: u32,
        out: *mut i32,
        cap: u32,
        n: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_de_write_wchar(
        w: *const i32,
        nw: u32,
        wnull: i32,
        pre: u32,
        base: u32,
        out: *mut u8,
        outsize: u32,
        len: *mut u32,
        off: *mut u32,
        sz: *mut u32,
    ) -> i32;
    fn ref_de_read_mluc(
        buf: *const u8,
        size: u32,
        off: u32,
        sz: u32,
        out: *mut u8,
        outsize: u32,
        len: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_de_write_mluc(
        ascii: *const u8,
        mode: i32,
        pre: u32,
        base: u32,
        out: *mut u8,
        outsize: u32,
        len: *mut u32,
        off: *mut u32,
        sz: *mut u32,
    ) -> i32;
}

const OUT: usize = 1 << 16;

fn cols(a: &DicArray) -> [&Option<DicElem>; 4] {
    [&a.name, &a.value, &a.display_name, &a.display_value]
}

#[test]
fn alloc_array_matches_c() {
    for &count in &[0u32, 1, 2, 7, 1000, 0x2000_0000, 0xFFFF_FFFF] {
        for &length in &[0u32, 16, 17, 24, 25, 32, 100] {
            let c = unsafe { ref_de_alloc(count, length) };
            let r = alloc_array(count, length);
            match r {
                Err(_) => assert_eq!(c, 0, "count {count} length {length}"),
                Ok(a) => {
                    let mut m = 0;
                    for (i, col) in cols(&a).iter().enumerate() {
                        if let Some(e) = col {
                            assert_eq!(e.offsets.len(), count as usize);
                            assert_eq!(e.sizes.len(), count as usize);
                            assert!(e.offsets.iter().chain(e.sizes.iter()).all(|&v| v == 0));
                            m |= 1 << i;
                        }
                    }
                    assert_eq!(c, m, "count {count} length {length}");
                }
            }
        }
    }
}

#[test]
fn mywcslen_basic() {
    assert_eq!(mywcslen(&[]), 0);
    assert_eq!(mywcslen(&[0]), 0);
    assert_eq!(mywcslen(&[1, 2, 0, 3]), 2);
    assert_eq!(mywcslen(&[1, 2, 3]), 3);
}

fn check_read_dir(bytes: &[u8], count: u32, length: u32, base: u32, sot: i32) {
    let n = count as usize;
    let mut cout = vec![0u32; 8 * n];
    let (mut sot_c, mut pos_c) = (0i32, 0u32);
    let c = unsafe {
        ref_de_read_dir(
            bytes.as_ptr(),
            bytes.len() as u32,
            count,
            length,
            base,
            sot,
            cout.as_mut_ptr(),
            &mut sot_c,
            &mut pos_c,
        )
    };
    let mut a = alloc_array(count, length).unwrap();
    let mut io = MemIo::open_read(bytes).unwrap();
    let mut s = sot;
    let r = read_offset_array(&mut io, &mut a, count, length, base, &mut s);
    assert_eq!(r.is_ok(), c == 1, "ok mismatch");
    assert_eq!(io.tell(), pos_c, "position");
    if c == 1 {
        assert_eq!(s, sot_c, "sot");
        for (ci, col) in cols(&a).iter().enumerate() {
            if let Some(e) = col {
                assert_eq!(&cout[2 * ci * n..(2 * ci + 1) * n], &e.offsets[..]);
                assert_eq!(&cout[(2 * ci + 1) * n..(2 * ci + 2) * n], &e.sizes[..]);
            }
        }
        // write it back
        let mut wout = vec![0u8; OUT];
        let mut wlen = 0u32;
        let wc = unsafe {
            ref_de_write_dir(cout.as_ptr(), count, length, wout.as_mut_ptr(), OUT as u32, &mut wlen)
        };
        let mut wio = MemIo::open_write(OUT as u32).unwrap();
        write_offset_array(&mut wio, &a, count, length).unwrap();
        assert_eq!(wc, 1);
        assert_eq!(wio.tell(), wlen);
        assert_eq!(&wio.data()[..wlen as usize], &wout[..wlen as usize]);
    } else {
        assert_eq!(s, sot, "sot must be untouched on failure");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn read_dir_random(bytes in proptest::collection::vec(any::<u8>(), 1..200),
                       count in 1u32..6,
                       length in prop::sample::select(vec![16u32, 24, 32, 17, 25, 100]),
                       base in prop_oneof![Just(0u32), any::<u32>(), 0u32..100],
                       sot in -8i32..260) {
        check_read_dir(&bytes, count, length, base, sot);
    }

    #[test]
    fn write_dir_random(vals in proptest::collection::vec(any::<u32>(), 40),
                        count in 1u32..6,
                        length in prop::sample::select(vec![16u32, 24, 32])) {
        let a = alloc_array(count, length).unwrap();
        let mut a = a;
        let n = count as usize;
        let mut k = 0;
        let mut flat = vec![0u32; 8 * n];
        for (ci, col) in [&mut a.name, &mut a.value, &mut a.display_name, &mut a.display_value].into_iter().enumerate() {
            if let Some(e) = col {
                for i in 0..n {
                    e.offsets[i] = vals[(k + i) % 40];
                    e.sizes[i] = vals[(k + i + 7) % 40];
                }
                flat[2 * ci * n..(2 * ci + 1) * n].copy_from_slice(&e.offsets);
                flat[(2 * ci + 1) * n..(2 * ci + 2) * n].copy_from_slice(&e.sizes);
                k += 3;
            }
        }
        let mut out = vec![0u8; OUT];
        let mut len = 0u32;
        let c = unsafe { ref_de_write_dir(flat.as_ptr(), count, length, out.as_mut_ptr(), OUT as u32, &mut len) };
        let mut io = MemIo::open_write(OUT as u32).unwrap();
        write_offset_array(&mut io, &a, count, length).unwrap();
        prop_assert_eq!(c, 1);
        prop_assert_eq!(io.tell(), len);
        prop_assert_eq!(&io.data()[..len as usize], &out[..len as usize]);
    }

    #[test]
    fn read_wchar_random(bytes in proptest::collection::vec(any::<u8>(), 1..120),
                         off in prop_oneof![Just(0u32), 0u32..130, any::<u32>()],
                         sz in prop_oneof![0u32..140, any::<u32>(), Just(0xFFFFEu32), Just(0x100000u32)]) {
        check_read_wchar(&bytes, off, sz);
    }

    #[test]
    fn write_wchar_random(w in proptest::collection::vec(prop_oneof![
                              Just(0i32), 1i32..0x300, 0xD7FFi32..0xE001, 0xFFFFi32..0x110000, any::<i32>()], 0..12),
                          wnull in any::<bool>(), pre in 0u32..20, base in prop_oneof![Just(0u32), 0u32..30, any::<u32>()]) {
        let mut out = vec![0u8; OUT];
        let (mut len, mut off, mut sz) = (0u32, 0u32, 0u32);
        let c = unsafe {
            ref_de_write_wchar(w.as_ptr(), w.len() as u32, wnull as i32, pre, base, out.as_mut_ptr(), OUT as u32, &mut len, &mut off, &mut sz)
        };
        let mut io = MemIo::open_write(OUT as u32).unwrap();
        io.write(&vec![0u8; pre as usize]).unwrap();
        let mut e = alloc_elem(1).unwrap();
        e.offsets[0] = 0xdead;
        e.sizes[0] = 0xbeef;
        write_one_wchar(&mut io, &mut e, 0, if wnull { None } else { Some(&w) }, base).unwrap();
        prop_assert_eq!(c, 1);
        prop_assert_eq!(io.tell(), len);
        prop_assert_eq!(&io.data()[..len as usize], &out[..len as usize]);
        prop_assert_eq!((e.offsets[0], e.sizes[0]), (off, sz));
    }
}

fn check_read_wchar(bytes: &[u8], off: u32, sz: u32) {
    let cap = 0x80000usize;
    let mut out = vec![0i32; cap];
    let (mut n, mut pos) = (0u32, 0u32);
    let c = unsafe {
        ref_de_read_wchar(
            bytes.as_ptr(),
            bytes.len() as u32,
            off,
            sz,
            out.as_mut_ptr(),
            cap as u32,
            &mut n,
            &mut pos,
        )
    };
    let mut e = alloc_elem(1).unwrap();
    e.offsets[0] = off;
    e.sizes[0] = sz;
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_one_wchar(&mut io, &e, 0);
    assert_eq!(io.tell(), pos, "position");
    match (c, r) {
        (0, Err(_)) => {}
        (1, Ok(None)) => {}
        (2, Ok(Some(s))) => assert_eq!(&s[..], &out[..n as usize]),
        (c, r) => panic!("mismatch c={c} r={:?}", r.map(|o| o.map(|v| v.len()))),
    }
}

#[test]
fn read_wchar_cases() {
    let bytes: Vec<u8> = vec![0, 0, 0, 65, 0, 66, 0, 0, 0, 67, 0xD8, 0x3D, 0xDE, 0x00, 0xD8];
    for off in [0u32, 2, 3, 4, 14, 15, 100] {
        for sz in [0u32, 1, 2, 3, 4, 6, 12, 100, 0xFFFFE, 0x100000, u32::MAX] {
            check_read_wchar(&bytes, off, sz);
        }
    }
}

fn valid_mlu_bytes(text: &[u8]) -> Vec<u8> {
    let mut m = Mlu::alloc(1);
    assert!(m.set_ascii(b"en", b"US", text));
    let mut io = MemIo::open_write(4096).unwrap();
    write_mlu(&mut io, Some(&m)).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn check_read_mluc(bytes: &[u8], off: u32, sz: u32) {
    let mut out = vec![0u8; OUT];
    let (mut len, mut pos) = (0u32, 0u32);
    let c = unsafe {
        ref_de_read_mluc(
            bytes.as_ptr(),
            bytes.len() as u32,
            off,
            sz,
            out.as_mut_ptr(),
            OUT as u32,
            &mut len,
            &mut pos,
        )
    };
    let mut e = alloc_elem(1).unwrap();
    e.offsets[0] = off;
    e.sizes[0] = sz;
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_one_mluc(&ctx, &mut io, &e, 0);
    // On failure the position can differ: read_mlu (types-mlu) pre-checks the pool size instead of reading.
    if r.is_ok() {
        assert_eq!(io.tell(), pos, "position");
    }
    match (c, r) {
        (0, Err(_)) | (1, Ok(None)) => {}
        (2, Ok(Some(m))) => {
            let mut w = MemIo::open_write(OUT as u32).unwrap();
            write_mlu(&mut w, Some(&m)).unwrap();
            assert_eq!(w.tell(), len);
            assert_eq!(&w.data()[..len as usize], &out[..len as usize]);
        }
        (c, r) => panic!("mismatch c={c} r_ok={}", r.is_ok()),
    }
}

#[test]
fn read_mluc_valid() {
    for text in [&b"hello"[..], b"", b"a"] {
        let body = valid_mlu_bytes(text);
        for pre in [0usize, 4, 8, 10] {
            let mut bytes = vec![0xAAu8; pre];
            bytes.extend_from_slice(&body);
            let bl = body.len() as u32;
            for off in [0u32, pre as u32, pre as u32 + 1] {
                for sz in [0u32, bl, bl - 8, bl.saturating_sub(1), bl + 4, 1000] {
                    check_read_mluc(&bytes, off, sz);
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn read_mluc_random(bytes in proptest::collection::vec(any::<u8>(), 1..100),
                        off in 0u32..110, sz in prop_oneof![0u32..120, any::<u32>()]) {
        check_read_mluc(&bytes, off, sz);
    }

    #[test]
    fn read_mluc_mutated(text in "[a-z]{0,8}", muts in proptest::collection::vec((0usize..64, any::<u8>()), 0..3),
                         pre in 0usize..6, sz in 0u32..80) {
        let mut body = valid_mlu_bytes(text.as_bytes());
        for (i, v) in muts { let n = body.len(); body[i % n] = v; }
        let mut bytes = vec![0u8; pre];
        bytes.extend_from_slice(&body);
        check_read_mluc(&bytes, pre as u32, sz.max(body.len() as u32 - 3));
    }
}

#[test]
fn write_mluc_modes() {
    for mode in 0..3i32 {
        for text in [&b"hello\0"[..], b"\0", b"xyz\0"] {
            for pre in [0u32, 8, 13] {
                for base in [0u32, 8, 100, u32::MAX] {
                    let mut out = vec![0u8; OUT];
                    let (mut len, mut off, mut sz) = (0u32, 0u32, 0u32);
                    let c = unsafe {
                        ref_de_write_mluc(
                            text.as_ptr(),
                            mode,
                            pre,
                            base,
                            out.as_mut_ptr(),
                            OUT as u32,
                            &mut len,
                            &mut off,
                            &mut sz,
                        )
                    };
                    let mut io = MemIo::open_write(OUT as u32).unwrap();
                    io.write(&vec![0u8; pre as usize]).unwrap();
                    let mut e = alloc_elem(1).unwrap();
                    e.offsets[0] = 0xdead;
                    e.sizes[0] = 0xbeef;
                    let mlu = if mode == 0 {
                        None
                    } else {
                        let mut m = Mlu::alloc(1);
                        m.set_ascii(b"en", b"US", text);
                        Some(m)
                    };
                    write_one_mluc(
                        &mut io,
                        if mode == 2 { None } else { Some(&mut e) },
                        0,
                        mlu.as_ref(),
                        base,
                    )
                    .unwrap();
                    assert_eq!(c, 1);
                    assert_eq!(io.tell(), len, "mode {mode}");
                    assert_eq!(&io.data()[..len as usize], &out[..len as usize], "mode {mode}");
                    assert_eq!((e.offsets[0], e.sizes[0]), (off, sz), "mode {mode}");
                }
            }
        }
    }
}
