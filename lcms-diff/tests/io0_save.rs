//! Differential tests: `cmsSaveProfileToMem`, `cmsSaveProfileToIOhandler` (via mem) and `cmsMD5computeID`
//! against the C reference. Unit: io0-save.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsLinkTag(h: H, sig: u32, dest: u32) -> i32;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsSetHeaderFlags(h: H, v: u32);
    fn cmsSetHeaderRenderingIntent(h: H, v: u32);
    fn cmsGetHeaderFlags(h: H) -> u32;
    fn cmsGetHeaderRenderingIntent(h: H) -> u32;
    fn cmsGetHeaderProfileID(h: H, id: *mut u8);
    fn cmsSaveProfileToMem(h: H, mem: *mut u8, needed: *mut u32) -> i32;
    fn cmsMD5computeID(h: H) -> i32;
    fn cmsGetTagCount(h: H) -> i32;
    fn cmsGetTagSignature(h: H, n: u32) -> u32;
}

const WTPT: u32 = 0x77747074;
const CHAD: u32 = 0x63686164;
const RXYZ: u32 = 0x7258595A;
const BXYZ: u32 = 0x6258595A;
const LUMI: u32 = 0x6C756D69;
const TECH: u32 = 0x74656368;

fn clk() -> FixedClock {
    FixedClock(DateTime::default())
}

/// C save: (size query result, bytes) with `cap` bytes of buffer (None = exact size).
fn c_save(h: H, cap: Option<u32>) -> (u32, Option<Vec<u8>>) {
    let mut n = 0u32;
    let ok = unsafe { cmsSaveProfileToMem(h, std::ptr::null_mut(), &mut n) };
    if ok == 0 {
        return (0, None);
    }
    let size = n;
    let mut m = cap.unwrap_or(n);
    let mut buf = vec![0u8; m as usize];
    let ok = unsafe { cmsSaveProfileToMem(h, buf.as_mut_ptr(), &mut m) };
    (size, if ok != 0 { Some(buf) } else { None })
}

fn norm(mut v: Vec<u8>, normalize_date: bool) -> Vec<u8> {
    if normalize_date && v.len() >= 36 {
        v[24..36].fill(0);
    }
    v
}

fn compare(c: H, r: &Profile, cap: Option<u32>, date: bool) {
    let (csize, cbytes) = c_save(c, cap);
    let rsize = r.saved_size().unwrap_or(0);
    assert_eq!(csize, rsize, "size query");
    let rbytes = r.save_to_mem_capped(cap.unwrap_or(rsize), &clk()).ok();
    assert_eq!(cbytes.map(|b| norm(b, date)), rbytes.map(|b| norm(b, date)), "bytes");
    // C directory state must be unchanged by saving, on both sides.
    assert_eq!(unsafe { cmsGetTagCount(c) } as u32, r.tag_count());
    for i in 0..r.tag_count() {
        assert_eq!(unsafe { cmsGetTagSignature(c, i) }, r.tag_signature(i).unwrap().0);
    }
}

fn open_both(bytes: &[u8]) -> Option<(H, Profile)> {
    let c = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let r = Profile::open_mem(&Context::new(), bytes);
    assert_eq!(c.is_null(), r.is_err());
    match r {
        Ok(p) => Some((c, p)),
        Err(_) => None,
    }
}

fn testbed() -> Vec<(String, Vec<u8>)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../littlecms/testbed");
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map_or(false, |x| x == "icc") {
            v.push((p.display().to_string(), std::fs::read(&p).unwrap()));
        }
    }
    v.sort();
    v
}

#[test]
fn testbed_unmodified_copy_path() {
    let mut n = 0;
    for (name, bytes) in testbed() {
        if let Some((c, p)) = open_both(&bytes) {
            compare(c, &p, None, false);
            n += 1;
            unsafe { cmsCloseProfile(c) };
        } else {
            eprintln!("skip {name}");
        }
    }
    assert!(n >= 4);
}

#[test]
fn testbed_read_all_tags_then_save() {
    let mut compared = 0;
    for (_, bytes) in testbed() {
        if let Some((c, p)) = open_both(&bytes) {
            let mut mismatch = false;
            for i in 0..p.tag_count() {
                let s = p.tag_signature(i).unwrap();
                let cv = unsafe { cmsReadTag(c, s.0) };
                let rv = p.read_tag(s);
                if cv.is_null() != !matches!(rv, Ok(Some(_))) {
                    // Tag types whose handlers belong to units not ported yet (e.g. lutv4 'mAB '/'mBA ').
                    eprintln!("read mismatch {:08x}: c_null={} r={:?}", s.0, cv.is_null(), rv.as_ref().err());
                    mismatch = true;
                }
            }
            if !mismatch {
                compare(c, &p, None, false);
                compared += 1;
            }
            unsafe { cmsCloseProfile(c) };
        }
    }
    assert!(compared >= 3);
}

#[test]
fn testbed_short_buffer() {
    for (_, bytes) in testbed() {
        if let Some((c, p)) = open_both(&bytes) {
            let size = p.saved_size().unwrap_or(0);
            if size > 300 {
                compare(c, &p, Some(size - 100), false);
                compare(c, &p, Some(200), false);
            }
            unsafe { cmsCloseProfile(c) };
        }
    }
}

#[test]
fn testbed_md5_id() {
    for (_, bytes) in testbed() {
        if let Some((c, mut p)) = open_both(&bytes) {
            unsafe { cmsSetHeaderFlags(c, 5) };
            p.set_header_flags(5);
            unsafe { cmsSetHeaderRenderingIntent(c, 2) };
            p.set_header_rendering_intent(2);
            let ok = unsafe { cmsMD5computeID(c) } != 0;
            assert_eq!(ok, p.compute_md5_id().is_ok());
            let mut id = [0u8; 16];
            unsafe { cmsGetHeaderProfileID(c, id.as_mut_ptr()) };
            assert_eq!(id, p.header_profile_id().0);
            assert_eq!(unsafe { cmsGetHeaderFlags(c) }, p.header_flags());
            assert_eq!(unsafe { cmsGetHeaderRenderingIntent(c) }, p.header_rendering_intent());
            compare(c, &p, None, false);
            unsafe { cmsCloseProfile(c) };
        }
    }
}

fn both_placeholder() -> (H, Profile) {
    (unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) }, Profile::placeholder(&Context::new()))
}

fn xyz(c: H, p: &mut Profile, sig: u32, v: [f64; 3]) {
    let d = v;
    assert_eq!(unsafe { cmsWriteTag(c, sig, d.as_ptr() as *const c_void) } != 0, true);
    p.write_tag(TagSig(sig), Some(TagValue::Xyz(CieXyz { X: v[0], Y: v[1], Z: v[2] }))).unwrap();
}

#[test]
fn built_profiles() {
    let (c, mut p) = both_placeholder();
    compare(c, &p, None, true); // header only
    xyz(c, &mut p, WTPT, [0.9642, 1.0, 0.8249]);
    compare(c, &p, None, true);
    xyz(c, &mut p, RXYZ, [0.4360, 0.2225, 0.0139]);
    xyz(c, &mut p, BXYZ, [0.1430, 0.0606, 0.7141]);
    compare(c, &p, None, true);
    // raw tag, odd size (alignment)
    let raw = [b't', b'e', b'x', b't', 0, 0, 0, 0, 65, 66, 67];
    assert!(unsafe { cmsWriteRawTag(c, TECH, raw.as_ptr(), raw.len() as u32) } != 0);
    p.write_raw_tag(TagSig(TECH), &raw).unwrap();
    compare(c, &p, None, true);
    // links
    assert!(unsafe { cmsLinkTag(c, LUMI, WTPT) } != 0);
    p.link_tag(TagSig(LUMI), TagSig(WTPT)).unwrap();
    compare(c, &p, None, true);
    // link to a tag that comes later / replaced
    assert!(unsafe { cmsLinkTag(c, CHAD, RXYZ) } != 0);
    p.link_tag(TagSig(CHAD), TagSig(RXYZ)).unwrap();
    compare(c, &p, None, true);
    // delete a tag
    assert!(unsafe { cmsWriteTag(c, BXYZ, std::ptr::null()) } != 0);
    p.write_tag(TagSig(BXYZ), None).unwrap();
    compare(c, &p, None, true);
    // version change
    unsafe { cmsSetProfileVersion(c, 4.3) };
    p.set_version(4.3);
    compare(c, &p, None, true);
    unsafe { cmsSetProfileVersion(c, 2.1) };
    p.set_version(2.1);
    compare(c, &p, Some(150), true);
    unsafe { cmsCloseProfile(c) };
}

#[test]
fn open_modify_save() {
    for (_, bytes) in testbed() {
        let Some((c, mut p)) = open_both(&bytes) else { continue };
        // replace wtpt if present, add a linked tag and a raw tag
        let w = [0.96, 1.0, 0.82];
        if p.is_tag(TagSig(WTPT)) {
            xyz(c, &mut p, WTPT, w);
        }
        let raw = [1u8, 2, 3, 4, 5];
        let a = unsafe { cmsWriteRawTag(c, 0x64657363, raw.as_ptr(), 5) } != 0;
        assert_eq!(a, p.write_raw_tag(TagSig(0x64657363), &raw).is_ok());
        compare(c, &p, None, false);
        unsafe { cmsCloseProfile(c) };
    }
}

#[test]
fn md5_placeholder_header_restore() {
    let mut p = Profile::placeholder_with_clock(&Context::new(), &clk());
    p.set_header_flags(9);
    p.write_tag(TagSig(WTPT), Some(TagValue::Xyz(CieXyz { X: 0.9, Y: 1.0, Z: 0.8 }))).unwrap();
    p.compute_md5_id().unwrap();
    assert_eq!(p.header_flags(), 9);
    let id = p.header_profile_id();
    // deterministic
    p.compute_md5_id().unwrap();
    assert_eq!(id, p.header_profile_id());
}
