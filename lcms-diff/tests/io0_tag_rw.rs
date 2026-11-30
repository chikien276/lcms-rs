//! Differential tests: `cmsReadTag`, `cmsReadRawTag`, `cmsWriteTag`, `cmsWriteRawTag`, `cmsLinkTag` against the C
//! reference. Unit: io0-tag-rw. Profiles are built as raw bytes (the Rust saver is another unit) and opened on
//! both sides.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::CieXyz;
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsLinkTag(h: H, sig: u32, dest: u32) -> i32;
}

const WTPT: u32 = 0x77747074;
const TECH: u32 = 0x74656368;
const CALT: u32 = 0x63616C74;
const CHAD: u32 = 0x63686164;
const RXYZ: u32 = 0x7258595A;
const UNKNOWN: u32 = 0x01020304;
const SIGS: [u32; 6] = [WTPT, TECH, CALT, CHAD, RXYZ, UNKNOWN];

fn t(s: u32) -> TagSig {
    TagSig(s)
}

/// Builds a profile image: header, directory, then each tag blob at 4-aligned offsets. `size_override`
/// replaces the directory size of a tag.
fn build(tags: &[(u32, Vec<u8>, Option<u32>)]) -> Vec<u8> {
    let dir_end = 132 + 12 * tags.len();
    let mut b = vec![0u8; dir_end];
    b[4..8].copy_from_slice(b"lcms");
    b[8..12].copy_from_slice(&[4, 0x20, 0, 0]);
    b[12..16].copy_from_slice(&0x6D6E7472u32.to_be_bytes());
    b[16..20].copy_from_slice(b"RGB ");
    b[20..24].copy_from_slice(b"XYZ ");
    b[36..40].copy_from_slice(b"acsp");
    b[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (i, (s, blob, ov)) in tags.iter().enumerate() {
        while b.len() % 4 != 0 {
            b.push(0);
        }
        let off = b.len() as u32;
        b.extend_from_slice(blob);
        let at = 132 + 12 * i;
        b[at..at + 4].copy_from_slice(&s.to_be_bytes());
        b[at + 4..at + 8].copy_from_slice(&off.to_be_bytes());
        b[at + 8..at + 12].copy_from_slice(&ov.unwrap_or(blob.len() as u32).to_be_bytes());
    }
    while b.len() % 4 != 0 {
        b.push(0);
    }
    let n = b.len() as u32;
    b[0..4].copy_from_slice(&n.to_be_bytes());
    b
}

fn xyz_blob(v: [i32; 3]) -> Vec<u8> {
    let mut b = b"XYZ \0\0\0\0".to_vec();
    for x in v {
        b.extend_from_slice(&x.to_be_bytes());
    }
    b
}

fn c_raw(h: H, sig: u32) -> Option<Vec<u8>> {
    let n = unsafe { cmsReadRawTag(h, sig, std::ptr::null_mut(), 0) };
    if n == 0 {
        return None;
    }
    let mut v = vec![0u8; n as usize];
    let m = unsafe { cmsReadRawTag(h, sig, v.as_mut_ptr(), n) };
    assert_eq!(m, n);
    Some(v)
}

fn r_raw(p: &Profile, sig: u32) -> Option<Vec<u8>> {
    match p.read_raw_tag(t(sig)) {
        Ok(Some(v)) if !v.is_empty() => Some(v),
        _ => None,
    }
}

/// Compares the decoded value when it is one of the scalar kinds C hands back as a plain struct.
fn same_cooked(c: *const c_void, r: &TagValue, sig: u32) {
    match r {
        TagValue::Xyz(x) => {
            let d = unsafe { std::slice::from_raw_parts(c as *const f64, 3) };
            assert_eq!((d[0].to_bits(), d[1].to_bits(), d[2].to_bits()), (x.X.to_bits(), x.Y.to_bits(), x.Z.to_bits()), "{sig:x}");
        }
        TagValue::Signature(s) => assert_eq!(unsafe { *(c as *const u32) }, *s),
        _ => {}
    }
}

/// Reads every pool signature on both sides, raw before cooked, cooked, then raw again (serialized).
fn check_reads(bytes: &[u8]) {
    let c = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let r = Profile::open_mem(&Context::new(), bytes);
    assert_eq!(c.is_null(), r.is_err());
    let Ok(p) = r else { return };
    for &s in &SIGS {
        assert_eq!(c_raw(c, s), r_raw(&p, s), "raw before {s:x}");
        let cv = unsafe { cmsReadTag(c, s) };
        let rv = p.read_tag(t(s));
        assert_eq!(cv.is_null(), !matches!(rv, Ok(Some(_))), "cooked null {s:x}");
        if let Ok(Some(v)) = &rv {
            same_cooked(cv, v, s);
            // second read hits the cache
            let again = p.read_tag(t(s)).unwrap().unwrap();
            assert!(std::sync::Arc::ptr_eq(v, &again));
        }
        assert_eq!(c_raw(c, s), r_raw(&p, s), "raw after {s:x}");
    }
    unsafe { cmsCloseProfile(c) };
}

#[test]
fn read_valid_tags() {
    let b = build(&[
        (WTPT, xyz_blob([0xF6D6, 0x10000, 0xD32D]), None),
        (RXYZ, xyz_blob([1, 2, 3]), None),
        (TECH, [b"sig \0\0\0\0".as_slice(), b"CRT "].concat(), None),
        (CALT, [b"dtim\0\0\0\0".as_slice(), &[0x07, 0xE0, 0, 5, 0, 17, 0, 13, 0, 59, 0, 3]].concat(), None),
    ]);
    check_reads(&b);
}

#[test]
fn read_bad_tags() {
    // wrong type for tag, tiny size, truncated, unknown tag, size lying about extent
    let b = build(&[
        (WTPT, [b"sig \0\0\0\0".as_slice(), b"CRT "].concat(), None),
        (RXYZ, xyz_blob([1, 2, 3]), Some(7)),
        (TECH, b"sig \0\0\0\0".to_vec(), None),
        (CALT, b"dtim\0\0\0\0\0\0".to_vec(), None),
        (UNKNOWN, xyz_blob([1, 2, 3]), None),
        (CHAD, xyz_blob([1, 2, 3]), Some(0xFFFF_FF00)),
    ]);
    check_reads(&b);
}

#[test]
fn write_then_read_and_raw() {
    let c = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
    let mut p = Profile::placeholder(&Context::new());
    let xyz = CieXyz { X: 0.9642, Y: 1.0, Z: 0.8249 };
    assert_eq!(unsafe { cmsWriteTag(c, WTPT, &xyz as *const _ as *const c_void) }, 1);
    p.write_tag(t(WTPT), Some(TagValue::Xyz(xyz))).unwrap();
    let sg: u32 = 0x43525420;
    assert_eq!(unsafe { cmsWriteTag(c, TECH, &sg as *const _ as *const c_void) }, 1);
    p.write_tag(t(TECH), Some(TagValue::Signature(sg))).unwrap();
    // unknown tag fails on both sides
    assert_eq!(unsafe { cmsWriteTag(c, UNKNOWN, &sg as *const _ as *const c_void) }, 0);
    assert!(p.write_tag(t(UNKNOWN), Some(TagValue::Signature(sg))).is_err());
    for s in [WTPT, TECH, UNKNOWN] {
        let cv = unsafe { cmsReadTag(c, s) };
        let rv = p.read_tag(t(s));
        assert_eq!(cv.is_null(), !matches!(rv, Ok(Some(_))), "{s:x}");
        if let Ok(Some(v)) = rv {
            same_cooked(cv, &v, s);
        }
        assert_eq!(c_raw(c, s), r_raw(&p, s), "{s:x}");
    }
    // delete
    assert_eq!(unsafe { cmsWriteTag(c, TECH, std::ptr::null()) }, 1);
    p.write_tag(t(TECH), None).unwrap();
    assert!(unsafe { cmsReadTag(c, TECH) }.is_null());
    assert!(matches!(p.read_tag(t(TECH)), Ok(None)));
    assert_eq!(unsafe { cmsWriteTag(c, TECH, std::ptr::null()) }, 0);
    assert!(p.write_tag(t(TECH), None).is_err());
    // raw write then cooked read fails, raw read works; link
    let raw = [1u8, 2, 3, 4, 5];
    assert_eq!(unsafe { cmsWriteRawTag(c, CHAD, raw.as_ptr(), 5) }, 1);
    p.write_raw_tag(t(CHAD), &raw).unwrap();
    assert_eq!(c_raw(c, CHAD), r_raw(&p, CHAD));
    // C frees the raw payload on this failed cooked read (DIVERGENCE: Rust keeps it), so raw is read first.
    assert!(unsafe { cmsReadTag(c, CHAD) }.is_null());
    assert!(!matches!(p.read_tag(t(CHAD)), Ok(Some(_))));
    assert_eq!(unsafe { cmsLinkTag(c, RXYZ, WTPT) }, 1);
    p.link_tag(t(RXYZ), t(WTPT)).unwrap();
    assert_eq!(c_raw(c, RXYZ), r_raw(&p, RXYZ));
    let cv = unsafe { cmsReadTag(c, RXYZ) };
    let rv = p.read_tag(t(RXYZ)).unwrap().unwrap();
    same_cooked(cv, &rv, RXYZ);
    // cooked write over a raw tag
    assert_eq!(unsafe { cmsWriteTag(c, CHAD, &xyz as *const _ as *const c_void) }, 0);
    assert!(p.write_tag(t(CHAD), Some(TagValue::Xyz(xyz))).is_err());
    unsafe { cmsCloseProfile(c) };
}

#[test]
fn write_over_file_tag() {
    let b = build(&[(WTPT, xyz_blob([0xF6D6, 0x10000, 0xD32D]), None)]);
    let c = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    let mut p = Profile::open_mem(&Context::new(), &b).unwrap();
    let xyz = CieXyz { X: 0.5, Y: 0.25, Z: 0.125 };
    assert_eq!(unsafe { cmsWriteTag(c, WTPT, &xyz as *const _ as *const c_void) }, 1);
    p.write_tag(t(WTPT), Some(TagValue::Xyz(xyz))).unwrap();
    let cv = unsafe { cmsReadTag(c, WTPT) };
    let rv = p.read_tag(t(WTPT)).unwrap().unwrap();
    same_cooked(cv, &rv, WTPT);
    assert_eq!(c_raw(c, WTPT), r_raw(&p, WTPT));
    unsafe { cmsCloseProfile(c) };
}

fn blob_strategy() -> impl Strategy<Value = Vec<u8>> {
    (
        prop_oneof![Just(*b"XYZ "), Just(*b"sig "), Just(*b"dtim"), Just(*b"sf32"), Just([0u8; 4]), any::<[u8; 4]>()],
        proptest::collection::vec(any::<u8>(), 0..28),
    )
        .prop_map(|(ty, body)| {
            let mut b = ty.to_vec();
            b.extend_from_slice(&[0; 4]);
            b.extend_from_slice(&body);
            b
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5000))]
    #[test]
    fn read_random(
        blobs in proptest::collection::vec((0usize..6, blob_strategy(), proptest::option::of(0u32..40)), 0..7),
    ) {
        let tags: Vec<_> = blobs.into_iter().map(|(s, b, o)| (SIGS[s], b, o)).collect();
        check_reads(&build(&tags));
    }
}
