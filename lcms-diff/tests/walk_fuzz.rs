//! Differential test for unit test-profile-walk-fuzz: the profile walk of `fuzzers/fuzzers.c` (C) against
//! `lcms_core::walk` on every testbed fixture plus the fuzzer seed corpus and byte-mutated variants.
//! Compared: open success, tag count, the index at which `ReadAllTags` stops, raw tag sizes, TAC, and the
//! PostScript CSA/CRD sizes. Both walks must also complete without crashing.
use lcms_core::context::Context;
use lcms_core::gmt::detect::detect_tac;
use lcms_core::profile::Profile;
use lcms_core::walk;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, Once};

extern "C" {
    fn ref_set_utc();
    fn ref_GetPostScriptCRD(h: *mut c_void, intent: u32, flags: u32, buf: *mut u8, len: u32) -> u32;
    fn ref_GetPostScriptCSA(h: *mut c_void, intent: u32, flags: u32, buf: *mut u8, len: u32) -> u32;
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> *mut c_void;
    fn cmsCloseProfile(h: *mut c_void) -> i32;
    fn cmsGetTagCount(h: *mut c_void) -> i32;
    fn cmsGetTagSignature(h: *mut c_void, i: u32) -> u32;
    fn cmsReadTag(h: *mut c_void, sig: u32) -> *mut c_void;
    fn cmsReadRawTag(h: *mut c_void, sig: u32, buf: *mut c_void, n: u32) -> i32;
    fn cmsDetectTAC(h: *mut c_void) -> f64;
}

static C_LOCK: Mutex<()> = Mutex::new(());
static UTC: Once = Once::new();
fn lock() -> MutexGuard<'static, ()> {
    let g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    UTC.call_once(|| unsafe { ref_set_utc() });
    lcms_diff::set_fixed_time(1_700_000_000);
    g
}

const ALLTAGS: &[u8] = include_bytes!("../../littlecms/fuzzers/corpus/alltags.icc");
macro_rules! tb {
    ($n:expr) => {
        ($n, &include_bytes!(concat!("../../littlecms/testbed/", $n))[..])
    };
}

fn inputs() -> Vec<(&'static str, &'static [u8])> {
    vec![
        tb!("test1.icc"), tb!("test2.icc"), tb!("test3.icc"), tb!("test4.icc"), tb!("test5.icc"),
        tb!("bad.icc"), tb!("bad_mpe.icc"), tb!("toosmall.icc"), tb!("crayons.icc"), tb!("ibm-t61.icc"),
        ("alltags.icc", ALLTAGS),
    ]
}

fn compare(label: &str, data: &[u8]) {
    let _g = lock();
    let ctx = Context::new();
    let rp = Profile::open_mem(&ctx, data).ok();
    let cp = unsafe { cmsOpenProfileFromMem(data.as_ptr().cast(), data.len() as u32) };
    assert_eq!(rp.is_some(), !cp.is_null(), "{label}: open");
    let Some(rp) = rp else { return };
    unsafe {
        let n = cmsGetTagCount(cp);
        assert_eq!(rp.tag_count() as i32, n, "{label}: tag count");
        // ReadAllTags stop index and raw sizes
        let mut c_stop = n;
        let mut r_stop = n;
        for i in 0..n {
            let sig = cmsGetTagSignature(cp, i as u32);
            assert_eq!(rp.tag_signature(i as u32).unwrap().0, sig, "{label}: sig {i}");
            if c_stop == n && cmsReadTag(cp, sig).is_null() {
                c_stop = i;
            }
            if r_stop == n && !matches!(rp.read_tag(rp.tag_signature(i as u32).unwrap()), Ok(Some(_))) {
                r_stop = i;
            }
            let c_len = cmsReadRawTag(cp, sig, std::ptr::null_mut(), 0);
            let r_len = rp.read_raw_tag(rp.tag_signature(i as u32).unwrap()).ok().flatten().map(|v| v.len() as i32).unwrap_or(0);
            assert_eq!(r_len, c_len.max(0), "{label}: raw size of tag {i}");
        }
        assert_eq!(r_stop, c_stop, "{label}: ReadAllTags stop index");

        let ct = cmsDetectTAC(cp);
        assert_eq!(detect_tac(&rp).to_bits(), ct.to_bits(), "{label}: TAC");

        let cs = ref_GetPostScriptCSA(cp, 0, 0, std::ptr::null_mut(), 0);
        assert_eq!(walk::generate_csa(&rp), cs, "{label}: CSA size");
        let cr = ref_GetPostScriptCRD(cp, 0, 0, std::ptr::null_mut(), 0);
        let clk = lcms_core::io::FixedClock(lcms_core::types::DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 });
        assert_eq!(lcms_core::ps2::get_postscript_crd(&rp, 0, 0, None, &clk), cr, "{label}: CRD size");

        walk::drive_profile(&rp);
        let _ = walk::generate_crd(&rp);
        cmsCloseProfile(cp);
    }
}

#[test]
fn walk_matches_c_on_fixtures() {
    for (n, d) in inputs() {
        compare(n, d);
    }
}

#[test]
fn walk_matches_c_on_mutations() {
    let base = tb!("test5.icc").1;
    let mut s: u64 = 0x2545F4914F6CDD1D;
    for k in 0..200 {
        let mut d = base.to_vec();
        for _ in 0..3 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let i = (s as usize) % d.len();
            d[i] = (s >> 32) as u8;
        }
        compare(&format!("mut{k}"), &d);
    }
}
