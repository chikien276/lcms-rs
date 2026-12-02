//! Differential tests for the profile creation drivers of `testbed/testcms2.c` (unit `test-profile-creation`).
//!
//! The Rust side is `lcms-core/tests/profile_creation.rs`. `c/shim_profile_creation.c` compiles testcms2.c
//! unmodified, so the real C `CheckProfileCreation`, `CheckVersionHeaderWriting` and
//! `CheckMultilocalizedProfile` run here, and C's own `alltags.icc` bytes are captured. Rust then:
//! * opens that file, lists the same tags, and re-saves it with every raw tag byte-identical;
//! * reads every tag cooked without error;
//! * C reopens the Rust-saved bytes with the same tag directory.
//! Versions are compared through the encoded header word and saved bytes; crayons.icc is read by both.
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

extern "C" {
    fn shim_pc_check_profile_creation() -> i32;
    fn shim_pc_check_version_header() -> i32;
    fn shim_pc_check_multilocalized() -> i32;
    fn shim_pc_saved_bytes(n: *mut u32) -> *const u8;
    fn cmsCreateProfilePlaceholder(ctx: H) -> H;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsGetEncodedICCversion(h: H) -> u32;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: H, p: *const u8, n: u32) -> H;
    fn cmsGetTagCount(h: H) -> i32;
    fn cmsGetTagSignature(h: H, n: u32) -> u32;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;
    fn cmsMLUgetASCII(m: *const c_void, lang: *const c_char, country: *const c_char, buf: *mut c_char, n: u32) -> u32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() >= 36 {
        v[24..36].fill(0);
    }
    v
}

fn clock() -> FixedClock {
    FixedClock(DateTime::default())
}

fn c_raw(h: H, sig: u32) -> Vec<u8> {
    unsafe {
        let n = cmsReadRawTag(h, sig, std::ptr::null_mut(), 0);
        let mut v = vec![0u8; n as usize];
        if n > 0 {
            cmsReadRawTag(h, sig, v.as_mut_ptr(), n);
        }
        v
    }
}

fn c_sigs(h: H) -> Vec<u32> {
    unsafe { (0..cmsGetTagCount(h) as u32).map(|i| cmsGetTagSignature(h, i)).collect() }
}

/// The C drivers share the working directory (alltags.icc, versions.icc, crayons.icc) and the shim's capture
/// buffer, so they run in this one test, inside a scratch directory.
#[test]
fn c_drivers_and_cross_read() {
    let dir = std::env::temp_dir().join(format!("lcms_pc_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../littlecms/testbed/crayons.icc"), dir.join("crayons.icc")).unwrap();
    std::env::set_current_dir(&dir).unwrap();

    assert_eq!(unsafe { shim_pc_check_profile_creation() }, 1, "C CheckProfileCreation");
    let bytes: Vec<u8> = unsafe {
        let mut n = 0u32;
        let p = shim_pc_saved_bytes(&mut n);
        assert!(!p.is_null() && n > 0);
        std::slice::from_raw_parts(p, n as usize).to_vec()
    };
    assert_eq!(unsafe { shim_pc_check_version_header() }, 1, "C CheckVersionHeaderWriting");
    assert_eq!(unsafe { shim_pc_check_multilocalized() }, 1, "C CheckMultilocalizedProfile");
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    std::fs::remove_dir_all(&dir).ok();

    let ctx = Context::new();
    let rp = Profile::open_mem(&ctx, &bytes).expect("Rust opens C alltags.icc");
    let ch = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    assert!(!ch.is_null());
    let sigs = c_sigs(ch);
    assert!(sigs.len() > 60, "expected the full tag set, got {}", sigs.len());
    assert_eq!(rp.tag_count() as usize, sigs.len());
    for (i, s) in sigs.iter().enumerate() {
        assert_eq!(rp.tag_signature(i as u32), Some(TagSig(*s)), "tag {i}");
    }
    // Raw bytes equal, and every tag the C side can cook, Rust cooks too.
    // C's cmsReadRawTag on a tag that was already cooked re-serializes it (MHC2 then comes out truncated by the
    // writer's final stream position), so the raw bytes are taken once, before any cooked read.
    let raws: Vec<Vec<u8>> = sigs.iter().map(|&s| c_raw(ch, s)).collect();
    for (&s, want) in sigs.iter().zip(&raws) {
        let want = want.clone();
        let got = rp.read_raw_tag(TagSig(s)).ok().flatten().unwrap_or_default();
        assert_eq!(got, want, "raw {s:08x}");
        let c_ok = unsafe { !cmsReadTag(ch, s).is_null() };
        let r = rp.read_tag(TagSig(s));
        if c_ok {
            assert!(matches!(r, Ok(Some(_))), "Rust failed to read {s:08x}: {:?}", r.err());
        }
    }
    // Rust re-save: C reopens it with the same directory and identical raw tags.
    let saved = rp.save_to_vec(&clock()).expect("Rust re-save");
    let saved_for_c = saved.clone();
    let ch2 = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), saved_for_c.as_ptr(), saved_for_c.len() as u32) };
    assert!(!ch2.is_null(), "C reopens Rust-saved bytes");
    assert_eq!(c_sigs(ch2), sigs);
    // Both libraries re-serialize every cooked tag (C's dictionary list order is not the file order, so this
    // is not the original file); the two outputs must agree byte for byte.
    assert_eq!(norm(save_profile_to_vec(ch)), norm(saved), "Rust and C re-save of C's alltags.icc");
    unsafe {
        cmsCloseProfile(ch);
        cmsCloseProfile(ch2);
    }
}

#[test]
fn version_header_vs_c() {
    let ctx = Context::new();
    for v in [2.3f32, 4.08f32, 4.09f32, 4.3f32] {
        let mut p = Profile::placeholder(&ctx);
        p.set_version(v as f64);
        let rb = norm(p.save_to_vec(&clock()).unwrap());
        unsafe {
            let h = cmsCreateProfilePlaceholder(std::ptr::null_mut());
            cmsSetProfileVersion(h, v as f64);
            assert_eq!(cmsGetEncodedICCversion(h), p.encoded_icc_version());
            assert_eq!(norm(save_profile_to_vec(h)), rb, "saved bytes v{v}");
            cmsCloseProfile(h);
        }
    }
}

/// Every version 0.00..=99.99 in steps of 0.01: encoded word identical.
#[test]
fn set_version_encoding_exhaustive() {
    let ctx = Context::new();
    let mut p = Profile::placeholder(&ctx);
    unsafe {
        let h = cmsCreateProfilePlaceholder(std::ptr::null_mut());
        for i in 0..10000u32 {
            let v = i as f64 / 100.0;
            p.set_version(v);
            cmsSetProfileVersion(h, v);
            assert_eq!(cmsGetEncodedICCversion(h), p.encoded_icc_version(), "v {v}");
        }
        cmsCloseProfile(h);
    }
}

#[test]
fn crayons_vs_c() {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../littlecms/testbed/crayons.icc")).unwrap();
    let ctx = Context::new();
    let rp = Profile::open_mem(&ctx, &bytes).unwrap();
    let v = rp.read_tag(TagSig::PROFILE_DESCRIPTION).unwrap().unwrap();
    let TagValue::Mlu(m) = &*v else { panic!("not MLU") };
    let ch = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let cm = unsafe { cmsReadTag(ch, TagSig::PROFILE_DESCRIPTION.0) };
    assert!(!cm.is_null());
    for (l, c) in [(b"en\0", b"GB\0"), (b"en\0", b"US\0"), (b"fr\0", b"FR\0"), (b"xx\0", b"YY\0")] {
        let mut cb = [0 as c_char; 256];
        unsafe { cmsMLUgetASCII(cm, l.as_ptr().cast(), c.as_ptr().cast(), cb.as_mut_ptr(), 256) };
        let cs: Vec<u8> = cb.iter().take_while(|&&b| b != 0).map(|&b| b as u8).collect();
        let mut rb = [0u8; 256];
        m.get_ascii(&l[..2], &c[..2], Some(&mut rb));
        let rs: Vec<u8> = rb.iter().copied().take_while(|&b| b != 0).collect();
        assert_eq!(rs, cs, "{:?}/{:?}", l, c);
    }
    unsafe { cmsCloseProfile(ch) };
}
