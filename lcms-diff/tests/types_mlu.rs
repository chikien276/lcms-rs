//! Differential tests for the types-mlu unit: `tagtypes::mluc` read/write/dup against
//! `Type_MLU_Read/Write/Dup` (src/cmstypes.c) through the shim TU `c/shim_cmstypes.c`.
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::Mlu;
use lcms_core::tagtypes::mluc::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_mlu_read_rewrite(
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        pos_after: *mut u32,
        n_items: *mut u32,
    ) -> i32;
    fn ref_mlu_build_write(
        n: u32,
        langs: *const u8,
        countries: *const u8,
        wide: *const i32,
        lens: *const u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        dup_ok: *mut i32,
    ) -> i32;
}

const OUT: usize = 1 << 16;

fn rust_write(m: &Mlu) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_mlu(&mut io, Some(m)).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn check_read(bytes: &[u8], size_of_tag: u32) {
    if bytes.is_empty() {
        return; // memory handlers reject empty buffers (covered by io tests)
    }
    let mut out = vec![0u8; OUT];
    let (mut out_len, mut pos, mut n) = (0u32, 0u32, 0u32);
    let c_ok = unsafe {
        ref_mlu_read_rewrite(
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
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_mlu(&ctx, &mut io, size_of_tag);
    match (c_ok, r) {
        (0, Err(_)) => {}
        (1, Ok(m)) => {
            assert_eq!(n, 1);
            assert_eq!(io.tell(), pos, "position after read");
            assert_eq!(rust_write(&m), &out[..out_len as usize], "re-serialized bytes");
        }
        (c, r) => panic!("C status {c} vs Rust ok={}", r.is_ok()),
    }
}

fn be(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_be_bytes()).collect()
}

/// Well-formed MLU record with `strs` as UTF-16 code unit lists.
fn record(strs: &[Vec<u16>], rec_len: u32) -> Vec<u8> {
    let n = strs.len() as u32;
    let mut b = be(&[n, rec_len]);
    let mut off = 12 * n + 8 + 8;
    let mut pool = vec![];
    for (i, s) in strs.iter().enumerate() {
        b.extend_from_slice(&[b'e', b'n']);
        b.extend_from_slice(&[b'A' + i as u8, b'B']);
        b.extend(be(&[s.len() as u32 * 2, off]));
        off += s.len() as u32 * 2;
        pool.extend(s.iter().flat_map(|u| u.to_be_bytes()));
    }
    b.extend(pool);
    b
}

#[test]
fn read_well_formed_and_edge_cases() {
    let strs = vec![vec![0x48, 0x69, 0], vec![0xd83d, 0xde00, 0x41]];
    let rec = record(&strs, 12);
    check_read(&rec, rec.len() as u32);
    check_read(&rec, rec.len() as u32 + 8);
    check_read(&rec, rec.len() as u32 - 1); // string exceeds tag
    check_read(&rec[..rec.len() - 2], rec.len() as u32); // truncated stream
    check_read(&record(&strs, 11), rec.len() as u32); // bad rec len
    check_read(&be(&[0, 12]), 8); // empty
    check_read(&[], 0);
    check_read(&be(&[1]), 4);
    // odd offset, offset inside directory, odd-length string, huge count
    let mut odd = record(&[vec![1, 2]], 12);
    odd[19] += 1;
    check_read(&odd, 100);
    let mut low = record(&[vec![1, 2]], 12);
    low[19] -= 4;
    check_read(&low, 100);
    check_read(&be(&[0xffff_ffff, 12, 0]), 100);
    check_read(&be(&[0x2000_0000, 12]), 100);
    // len with odd number of bytes (pool not a multiple of 4)
    let mut oddlen = record(&[vec![1, 2, 3]], 12);
    oddlen[15] = 3;
    check_read(&oddlen, 100);
    // lone surrogates in the pool
    check_read(&record(&[vec![0xdc00, 0x41]], 12), 100);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn read_structured(strs in prop::collection::vec(prop::collection::vec(any::<u16>(), 0..6), 0..4),
                       tweak in prop::option::of((0usize..64, any::<u8>())), tag_delta in -4i32..4) {
        let mut b = record(&strs, 12);
        if let Some((i, v)) = tweak { if !b.is_empty() { let i = i % b.len(); b[i] = v; } }
        let size = (b.len() as i32 + tag_delta).max(0) as u32;
        check_read(&b, size);
    }

    #[test]
    fn read_random_bytes(b in prop::collection::vec(any::<u8>(), 0..80), size in 0u32..100) {
        let mut b = b;
        if b.len() >= 8 { b[4..8].copy_from_slice(&12u32.to_be_bytes()); b[0..3].fill(0); }
        check_read(&b, size);
    }

    #[test]
    fn write_and_dup(items in prop::collection::vec(
        (any::<[u8; 2]>(), any::<[u8; 2]>(), prop::collection::vec(1i32..0x3_0000, 1..8)), 1..5)) {
        // language/country codes: printable, non-NUL
        let items: Vec<_> = items.into_iter().map(|(l, c, s)| (l.map(|x| b'a' + x % 26), c.map(|x| b'A' + x % 26), s)).collect();
        let mut m = Mlu::alloc(items.len() as u32);
        let (mut langs, mut countries, mut wide, mut lens) = (vec![], vec![], vec![], vec![]);
        for (l, c, s) in &items {
            m.set_wide(l, c, s);
            langs.extend_from_slice(l); countries.extend_from_slice(c);
            wide.extend_from_slice(s); lens.push(s.len() as u32);
        }
        let mut out = vec![0u8; OUT];
        let (mut out_len, mut dup_ok) = (0u32, 0i32);
        let ok = unsafe { ref_mlu_build_write(items.len() as u32, langs.as_ptr(), countries.as_ptr(), wide.as_ptr(),
            lens.as_ptr(), out.as_mut_ptr(), OUT as u32, &mut out_len, &mut dup_ok) };
        prop_assert_eq!(ok, 1);
        prop_assert_eq!(rust_write(&m), &out[..out_len as usize]);
        prop_assert_eq!(dup_ok == 1, dup_mlu(&m).is_ok());
        let d = dup_mlu(&m).unwrap();
        prop_assert_eq!(rust_write(&d), rust_write(&m));
    }
}
