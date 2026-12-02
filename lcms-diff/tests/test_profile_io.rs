//! Differential tests for the testbed profile I/O checks (unit `test-profile-io`): `CheckReadRAW`, `CheckMeta`,
//! `CheckLinking`, `CheckMD5`, `CheckEmptyMLUC`, `CheckForgedMPE`, `CheckInducedCorruption`. Every Rust result
//! is compared with the C reference. Profiles are exchanged as byte images.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::rgb::{create_rgb_profile, create_srgb_profile};
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;
    fn cmsGetTagCount(h: H) -> i32;
    fn cmsGetTagSignature(h: H, n: u32) -> u32;
    fn cmsMD5computeID(h: H) -> i32;
    fn cmsGetHeaderProfileID(h: H, id: *mut u8);
    fn cmsTagLinkedTo(h: H, sig: u32) -> u32;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsPipelineDup(p: *const c_void) -> *mut c_void;
    fn cmsPipelineFree(p: *mut c_void);
    fn cmsPipelineUnlinkStage(p: *mut c_void, loc: u32, out: *mut *mut c_void);
    fn cmsPipelineInsertStage(p: *mut c_void, loc: u32, s: *mut c_void) -> i32;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateTransform(i: H, ifmt: u32, o: H, ofmt: u32, intent: u32, flags: u32) -> *mut c_void;
    fn cmsDeleteTransform(t: *mut c_void);
    fn cmsGetColorSpace(h: H) -> u32;
    fn cmsCreateContext(plugin: *mut c_void, user: *mut c_void) -> *mut c_void;
    fn cmsDeleteContext(c: *mut c_void);
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsCreateRGBProfileTHR(ctx: *mut c_void, wp: *const f64, prim: *const f64, tf: *const *mut c_void) -> H;
    fn cmsMLUalloc(ctx: *mut c_void, n: u32) -> *mut c_void;
    fn cmsMLUsetASCII(m: *mut c_void, l: *const u8, c: *const u8, s: *const u8) -> i32;
    fn cmsMLUsetWide(m: *mut c_void, l: *const u8, c: *const u8, s: *const i32) -> i32;
    fn cmsMLUfree(m: *mut c_void);
}

fn clk() -> FixedClock {
    FixedClock(DateTime::default())
}

fn testbed() -> Vec<(String, Vec<u8>)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../littlecms/testbed");
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map_or(false, |x| x == "icc") {
            v.push((p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
        }
    }
    v.sort();
    v
}

fn fixture(name: &str) -> Vec<u8> {
    testbed().into_iter().find(|(n, _)| n == name).unwrap().1
}

fn c_open(b: &[u8]) -> H {
    unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), b.as_ptr(), b.len() as u32) }
}

fn r_open(b: &[u8]) -> Option<Profile> {
    Profile::open_mem(&Context::default(), b).ok()
}

fn open_both(b: &[u8]) -> Option<(H, Profile)> {
    let c = c_open(b);
    let r = r_open(b);
    assert_eq!(c.is_null(), r.is_none(), "open parity");
    r.map(|p| (c, p))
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

fn srgb_bytes() -> Vec<u8> {
    let p = create_srgb_profile(&Context::default()).unwrap();
    p.save_to_vec(&clk()).unwrap()
}

/// CheckReadRAW: the two documented sizes, and raw bytes of every tag of every fixture plus sRGB.
#[test]
fn read_raw_parity() {
    let (c, p) = open_both(&fixture("test1.icc")).unwrap();
    assert_eq!(unsafe { cmsReadRawTag(c, TagSig::GAMUT.0, std::ptr::null_mut(), 0) }, 37009);
    assert_eq!(p.read_raw_tag(TagSig::GAMUT).unwrap().unwrap().len(), 37009);
    unsafe { cmsCloseProfile(c) };

    let mut all = testbed();
    all.push(("sRGB".into(), srgb_bytes()));
    for (name, b) in all {
        let Some((c, p)) = open_both(&b) else { continue };
        assert_eq!(unsafe { cmsGetTagCount(c) } as u32, p.tag_count(), "{name}");
        for i in 0..p.tag_count() {
            let sig = p.tag_signature(i).unwrap();
            assert_eq!(unsafe { cmsGetTagSignature(c, i) }, sig.0);
            let cr = c_raw(c, sig.0);
            let rr = p.read_raw_tag(sig).ok().flatten();
            assert_eq!(cr, rr, "{name} raw tag {:08x}", sig.0);
        }
        unsafe { cmsCloseProfile(c) };
    }
    // in-memory sRGB green colorant is 20 bytes
    let (c, p) = open_both(&srgb_bytes()).unwrap();
    assert_eq!(c_raw(c, TagSig::GREEN_COLORANT.0).unwrap().len(), 20);
    assert_eq!(p.read_raw_tag(TagSig::GREEN_COLORANT).unwrap().unwrap().len(), 20);
    unsafe { cmsCloseProfile(c) };
}

/// CheckMeta: read `meta`, save to memory (byte-identical to C), reload and read again.
#[test]
fn meta_roundtrip_parity() {
    let b = fixture("ibm-t61.icc");
    let (c, p) = open_both(&b).unwrap();
    assert!(!unsafe { cmsReadTag(c, TagSig::META.0) }.is_null());
    assert!(matches!(&*p.read_tag(TagSig::META).unwrap().unwrap(), TagValue::Dict(_)));
    let cb = save_profile_to_vec(c);
    let rb = p.save_to_vec(&clk()).unwrap();
    assert_eq!(cb, rb, "saved bytes");
    unsafe { cmsCloseProfile(c) };
    let (c2, p2) = open_both(&rb).unwrap();
    assert!(!unsafe { cmsReadTag(c2, TagSig::META.0) }.is_null());
    assert!(p2.read_tag(TagSig::META).unwrap().is_some());
    assert_eq!(save_profile_to_vec(c2), p2.save_to_vec(&clk()).unwrap());
    unsafe { cmsCloseProfile(c2) };
}

fn c_id(h: H) -> Option<[u8; 16]> {
    if unsafe { cmsMD5computeID(h) } == 0 {
        return None;
    }
    let mut id = [0u8; 16];
    unsafe { cmsGetHeaderProfileID(h, id.as_mut_ptr()) };
    Some(id)
}

/// CheckMD5: profile ID of every fixture and sRGB equals C's, and is idempotent.
#[test]
fn md5_id_parity() {
    let mut all = testbed();
    all.push(("sRGB".into(), srgb_bytes()));
    for (name, b) in all {
        let Some((c, mut p)) = open_both(&b) else { continue };
        let c1 = c_id(c);
        let c2 = c_id(c);
        let r1 = p.compute_md5_id().ok().map(|_| p.header_profile_id().0);
        let r2 = p.compute_md5_id().ok().map(|_| p.header_profile_id().0);
        assert_eq!(c1, r1, "{name}");
        assert_eq!(c2, r2, "{name}");
        assert_eq!(r1, r2, "{name} idempotent");
        unsafe { cmsCloseProfile(c) };
    }
}

fn link_profile_bytes() -> Vec<u8> {
    let ctx = Context::default();
    let mut p = Profile::placeholder(&ctx);
    p.set_version(2.1); // mAB handler not registered yet : use lut16
    p.set_device_class(ProfileClassSig::LINK);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::CMYK);
    let curves: Vec<ToneCurve> = (0..4).map(|_| ToneCurve::build_gamma(&ctx, 1.0).unwrap()).collect();
    let mut pl = Pipeline::new(4, 4).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&ctx, 4, Some(&curves)).unwrap()).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_identity_clut(&ctx, 4).unwrap()).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&ctx, 4, Some(&curves)).unwrap()).unwrap();
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(pl))).unwrap();
    p.link_tag(TagSig::A_TO_B1, TagSig::A_TO_B0).unwrap();
    p.save_to_vec(&clk()).unwrap()
}

/// CheckLinking: the linked profile reopened in both implementations, pipeline stage surgery, rewrite and save.
#[test]
fn linking_parity() {
    let b1 = link_profile_bytes();
    let (c, mut p) = open_both(&b1).unwrap();
    // Directory: the two tags share one blob.
    assert_eq!(unsafe { cmsTagLinkedTo(c, TagSig::A_TO_B1.0) }, TagSig::A_TO_B0.0);
    assert_eq!(p.tag_linked_to(TagSig::A_TO_B1), Some(TagSig::A_TO_B0));
    assert_eq!(save_profile_to_vec(c), p.save_to_vec(&clk()).unwrap(), "plain re-save");

    // C side.
    unsafe {
        let pl = cmsReadTag(c, TagSig::A_TO_B1.0);
        assert!(!pl.is_null());
        let d = cmsPipelineDup(pl);
        let (mut sb, mut se) = (std::ptr::null_mut(), std::ptr::null_mut());
        cmsPipelineUnlinkStage(d, 0, &mut sb);
        cmsPipelineUnlinkStage(d, 1, &mut se);
        cmsPipelineInsertStage(d, 1, se);
        cmsPipelineInsertStage(d, 0, sb);
        cmsWriteTag(c, TagSig::A_TO_B0.0, d);
        cmsPipelineFree(d);
    }
    // Rust side.
    let v = p.read_tag(TagSig::A_TO_B1).unwrap().unwrap();
    let TagValue::Lut(pl) = &*v else { panic!() };
    let mut d = pl.dup().unwrap();
    let sb = d.unlink_stage(StageLoc::Begin).unwrap();
    let se = d.unlink_stage(StageLoc::End).unwrap();
    d.insert_stage(StageLoc::End, se).unwrap();
    d.insert_stage(StageLoc::Begin, sb).unwrap();
    drop(v);
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(d))).unwrap();
    assert_eq!(unsafe { cmsTagLinkedTo(c, TagSig::A_TO_B1.0) }, p.tag_linked_to(TagSig::A_TO_B1).map_or(0, |s| s.0));
    assert_eq!(save_profile_to_vec(c), p.save_to_vec(&clk()).unwrap(), "after rewrite");
    unsafe { cmsCloseProfile(c) };
}

/// CheckEmptyMLUC: empty copyright strings, MD5 must not crash; C and Rust agree on the serialized bytes
/// (creation date zeroed: C stamps the fixed test clock, Rust zero) and the Rust ID is the MD5 of its own image.
#[test]
fn empty_mluc_parity() {
    let white = [0.31271, 0.32902, 1.0];
    let prim = [0.640, 0.330, 1.0, 0.300, 0.600, 1.0, 0.150, 0.060, 1.0];
    let mut params = [0.0f64; 10];
    params[0] = 2.6;
    let cb = unsafe {
        let ctx = cmsCreateContext(std::ptr::null_mut(), std::ptr::null_mut());
        let tc = cmsBuildParametricToneCurve(ctx, 1, params.as_ptr());
        let tcs = [tc, tc, tc];
        let h = cmsCreateRGBProfileTHR(ctx, white.as_ptr(), prim.as_ptr(), tcs.as_ptr());
        cmsFreeToneCurve(tc);
        let m = cmsMLUalloc(ctx, 1);
        cmsMLUsetASCII(m, b"en\0".as_ptr(), b"AU\0".as_ptr(), b"\0".as_ptr());
        let w = [0i32];
        cmsMLUsetWide(m, b"en\0".as_ptr(), b"EN\0".as_ptr(), w.as_ptr());
        assert_ne!(cmsWriteTag(h, TagSig::COPYRIGHT.0, m), -1);
        cmsMLUfree(m);
        assert!(cmsMD5computeID(h) != 0);
        let bytes = save_profile_to_vec(h);
        cmsCloseProfile(h);
        cmsDeleteContext(ctx);
        bytes
    };

    let ctx = Context::default();
    let wp = CieXyY { x: 0.31271, y: 0.32902, Y: 1.0 };
    let pr = CieXyYTriple {
        Red: CieXyY { x: 0.640, y: 0.330, Y: 1.0 },
        Green: CieXyY { x: 0.300, y: 0.600, Y: 1.0 },
        Blue: CieXyY { x: 0.150, y: 0.060, Y: 1.0 },
    };
    let tc = ToneCurve::build_parametric(&ctx, 1, &params).unwrap();
    let mut p = create_rgb_profile(&ctx, Some(&wp), Some(&pr), Some([&tc, &tc, &tc])).unwrap();
    let mut mlu = lcms_core::named::Mlu::alloc(1);
    mlu.set_ascii(b"en", b"AU", b"");
    mlu.set_wide(b"en", b"EN", &[]);
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(mlu))).unwrap();
    p.compute_md5_id().unwrap();
    let rb = p.save_to_vec(&clk()).unwrap();

    let (mut cn, mut rn) = (cb.clone(), rb.clone());
    cn[24..36].fill(0);
    rn[24..36].fill(0);
    // The profile ID (84..100) hashes the date too, so it legitimately differs: compare the rest.
    cn[84..100].fill(0);
    rn[84..100].fill(0);
    assert_eq!(cn, rn);
    // Rust ID is the MD5 of the image with flags, intent and ID zeroed.
    let mut img = rb.clone();
    img[44..48].fill(0);
    img[64..68].fill(0);
    img[84..100].fill(0);
    assert_eq!(&rb[84..100], &lcms_core::md5::digest(&img));
}

/// CheckForgedMPE: tag-by-tag Ok/Err parity on bad_mpe.icc, and C's transform creation fails.
#[test]
fn forged_mpe_parity() {
    let b = fixture("bad_mpe.icc");
    if let Some((c, p)) = open_both(&b) {
        for i in 0..p.tag_count() {
            let sig = p.tag_signature(i).unwrap();
            let cr = !unsafe { cmsReadTag(c, sig.0) }.is_null();
            let rr = matches!(p.read_tag(sig), Ok(Some(_)));
            assert_eq!(cr, rr, "tag {:08x}", sig.0);
        }
        // C reference: transform must not be created (TYPE_BGR_8 = 0x40000 | ... ; use COLORSPACE/CHANNELS/BYTES words)
        let cs = unsafe { cmsGetColorSpace(c) };
        let n = lcms_core::sig::ColorSpaceSig(cs);
        let _ = n;
        let nch = p_channels(cs);
        let src = if cs == ColorSpaceSig::LAB.0 { (10u32 << 16) | (nch << 3) } else { (nch << 3) | 1 };
        unsafe {
            let dst = cmsCreate_sRGBProfile();
            let t = cmsCreateTransform(c, src, dst, 0x0010_0000 | (3 << 3) | 1 | (1 << 10), 0, 0);
            assert!(t.is_null(), "C must refuse the forged MPE transform");
            if !t.is_null() {
                cmsDeleteTransform(t);
            }
            cmsCloseProfile(dst);
            cmsCloseProfile(c);
        }
    }
}

fn p_channels(cs: u32) -> u32 {
    match cs {
        0x434D594B => 4,
        _ => 3,
    }
}

/// CheckInducedCorruption: garbage in the blue colorant raw tag; reading fails on both sides, and the image
/// (raw tag kept as is) saves identically.
#[test]
fn induced_corruption_parity() {
    let garbage: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    let (c, mut p) = open_both(&srgb_bytes()).unwrap();
    assert_ne!(unsafe { cmsWriteRawTag(c, TagSig::BLUE_COLORANT.0, garbage.as_ptr(), 11) }, 0);
    p.write_raw_tag(TagSig::BLUE_COLORANT, &garbage).unwrap();
    // Raw read first: C's failed cmsReadTag frees the raw payload (documented DIVERGENCE(io0-tag-rw): Rust keeps it).
    assert_eq!(c_raw(c, TagSig::BLUE_COLORANT.0), p.read_raw_tag(TagSig::BLUE_COLORANT).unwrap());
    assert!(unsafe { cmsReadTag(c, TagSig::BLUE_COLORANT.0) }.is_null());
    assert!(!matches!(p.read_tag(TagSig::BLUE_COLORANT), Ok(Some(_))));
    // The save after a failed cooked read: C lost the payload, so only the pre-read image is comparable.
    let (c2, mut p2) = open_both(&srgb_bytes()).unwrap();
    unsafe { cmsWriteRawTag(c2, TagSig::BLUE_COLORANT.0, garbage.as_ptr(), 11) };
    p2.write_raw_tag(TagSig::BLUE_COLORANT, &garbage).unwrap();
    assert_eq!(save_profile_to_vec(c2), p2.save_to_vec(&clk()).unwrap());
    unsafe { cmsCloseProfile(c2) };
    unsafe { cmsCloseProfile(c) };
}
