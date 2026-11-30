//! Differential tests: lcms_core::md5 vs cmsMD5alloc/add/finish (src/cmsmd5.c).
use lcms_core::md5::{digest, Md5};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;
use std::ffi::c_void;

extern "C" {
    fn cmsMD5alloc(ctx: *mut c_void) -> *mut c_void;
    fn cmsMD5add(h: *mut c_void, buf: *const u8, len: u32);
    // cmsMD5finish frees the handle and writes the 16-byte ID
    fn cmsMD5finish(id: *mut u8, h: *mut c_void);
}

/// C digest of `chunks` fed in order.
fn c_md5(chunks: &[&[u8]]) -> [u8; 16] {
    unsafe {
        let h = cmsMD5alloc(std::ptr::null_mut());
        assert!(!h.is_null());
        for c in chunks {
            cmsMD5add(h, c.as_ptr(), c.len() as u32);
        }
        let mut id = [0u8; 16];
        cmsMD5finish(id.as_mut_ptr(), h);
        id
    }
}

fn rust_md5(chunks: &[&[u8]]) -> [u8; 16] {
    let mut m = Md5::new();
    for c in chunks {
        m.update(c);
    }
    m.finalize()
}

#[test]
fn every_length_0_to_600() {
    let data: Vec<u8> = (0..600u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    for n in 0..=600 {
        assert_eq!(digest(&data[..n]), c_md5(&[&data[..n]]), "len={n}");
    }
}

#[test]
fn all_split_points() {
    let data: Vec<u8> = (0..200u32).map(|i| (i * 7 + 3) as u8).collect();
    for s in 0..=200 {
        let (a, b) = data.split_at(s);
        assert_eq!(rust_md5(&[a, b]), c_md5(&[a, b]), "split={s}");
        assert_eq!(rust_md5(&[a, b]), c_md5(&[&data]), "split vs whole={s}");
    }
}

#[test]
fn large_input() {
    let data: Vec<u8> = (0..1_000_003u32).map(|i| (i ^ (i >> 8)) as u8).collect();
    assert_eq!(digest(&data), c_md5(&[&data]));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_random_chunks(chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..150), 0..6)) {
        let refs: Vec<&[u8]> = chunks.iter().map(|v| v.as_slice()).collect();
        prop_assert_eq!(rust_md5(&refs), c_md5(&refs));
    }
}
