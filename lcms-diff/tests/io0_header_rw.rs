//! Differential tests: `_cmsReadHeader` (via `cmsOpenProfileFromMem`/`cmsOpenProfileFromIOhandler2THR`),
//! `_cmsWriteHeader` and `CompatibleTypes` against the C reference. Unit: io0-header-rw.
//! C-side helpers for the statics live in `c/shim_io0_version.c`.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::io::MemIo;
use lcms_core::profile::header::compatible_tag_sigs;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_diff::ffi::Tm;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsOpenProfileFromIOhandler2THR(ctx: *mut c_void, io: *mut c_void, write: i32) -> H;
    fn cmsOpenIOhandlerFromMem(ctx: *mut c_void, buf: *mut u8, size: u32, mode: *const u8) -> *mut c_void;
    fn cmsCloseIOhandler(io: *mut c_void) -> i32;
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsGetTagCount(h: H) -> i32;
    fn cmsGetTagSignature(h: H, n: u32) -> u32;
    fn cmsGetTagOffsetAndSize(h: H, n: u32, offset: *mut u32, size: *mut u32) -> i32;
    fn cmsTagLinkedTo(h: H, sig: u32) -> u32;
    fn cmsGetHeaderCMM(h: H) -> u32;
    fn cmsGetHeaderRenderingIntent(h: H) -> u32;
    fn cmsGetHeaderFlags(h: H) -> u32;
    fn cmsGetHeaderManufacturer(h: H) -> u32;
    fn cmsGetHeaderCreator(h: H) -> u32;
    fn cmsGetHeaderModel(h: H) -> u32;
    fn cmsGetHeaderAttributes(h: H, out: *mut u64);
    fn cmsGetHeaderProfileID(h: H, id: *mut u8);
    fn cmsGetHeaderCreationDateTime(h: H, dest: *mut Tm) -> i32;
    fn cmsGetPCS(h: H) -> u32;
    fn cmsGetColorSpace(h: H) -> u32;
    fn cmsGetDeviceClass(h: H) -> u32;
    fn cmsGetEncodedICCversion(h: H) -> u32;
    fn cmsSetPCS(h: H, v: u32);
    fn cmsSetColorSpace(h: H, v: u32);
    fn cmsSetDeviceClass(h: H, v: u32);
    fn cmsSetEncodedICCversion(h: H, v: u32);
    fn cmsSetHeaderFlags(h: H, v: u32);
    fn cmsSetHeaderManufacturer(h: H, v: u32);
    fn cmsSetHeaderModel(h: H, v: u32);
    fn cmsSetHeaderAttributes(h: H, v: u64);
    fn cmsSetHeaderRenderingIntent(h: H, v: u32);
    fn _cmsSetHeaderCMM(h: H, v: u32);
    fn cmsSetHeaderProfileID(h: H, id: *const u8);

    fn ref_compatible_types(ctx: *mut c_void, a: u32, b: u32) -> i32;
    fn ref_push_tag_slot(h: H, sig: u32, off: u32, size: u32) -> i32;
    fn ref_write_header(h: H, io: *mut c_void, used: u32) -> i32;
}

#[derive(Debug, PartialEq, Eq)]
struct Snap {
    cmm: u32,
    intent: u32,
    flags: u32,
    manufacturer: u32,
    creator: u32,
    model: u32,
    attributes: u64,
    id: [u8; 16],
    date: [i32; 6],
    pcs: u32,
    cs: u32,
    class: u32,
    version: u32,
    /// (sig, offset, size, linked-to)
    tags: Vec<(u32, u32, u32, u32)>,
}

fn c_snap(h: H) -> Snap {
    unsafe {
        let mut attributes = 0u64;
        cmsGetHeaderAttributes(h, &mut attributes);
        let mut id = [0u8; 16];
        cmsGetHeaderProfileID(h, id.as_mut_ptr());
        let mut tm = Tm::default();
        cmsGetHeaderCreationDateTime(h, &mut tm);
        let n = cmsGetTagCount(h) as u32;
        let mut tags = vec![];
        for i in 0..n {
            let (mut o, mut s) = (0, 0);
            let sig = cmsGetTagSignature(h, i);
            cmsGetTagOffsetAndSize(h, i, &mut o, &mut s);
            tags.push((sig, o, s, cmsTagLinkedTo(h, sig)));
        }
        Snap {
            cmm: cmsGetHeaderCMM(h),
            intent: cmsGetHeaderRenderingIntent(h),
            flags: cmsGetHeaderFlags(h),
            manufacturer: cmsGetHeaderManufacturer(h),
            creator: cmsGetHeaderCreator(h),
            model: cmsGetHeaderModel(h),
            attributes,
            id,
            date: [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec],
            pcs: cmsGetPCS(h),
            cs: cmsGetColorSpace(h),
            class: cmsGetDeviceClass(h),
            version: cmsGetEncodedICCversion(h),
            tags,
        }
    }
}

fn rust_snap(p: &Profile) -> Snap {
    let d = p.header_creation_date_time();
    let n = p.tag_count();
    let tags = (0..n)
        .map(|i| {
            let sig = p.tag_signature(i).unwrap();
            let (o, s) = p.tag_offset_and_size(i).unwrap();
            (sig.0, o, s, p.raw_tag_link(i as usize).map_or(0, |t| t.0))
        })
        .collect();
    Snap {
        cmm: p.header_cmm(),
        intent: p.header_rendering_intent(),
        flags: p.header_flags(),
        manufacturer: p.header_manufacturer(),
        creator: p.header_creator(),
        model: p.header_model(),
        attributes: p.header_attributes(),
        id: p.header_profile_id().0,
        date: [
            d.year as i32,
            d.month as i32,
            d.day as i32,
            d.hours as i32,
            d.minutes as i32,
            d.seconds as i32,
        ],
        pcs: p.pcs().0,
        cs: p.color_space().0,
        class: p.device_class().0,
        version: p.encoded_icc_version(),
        tags,
    }
}

/// Opens `bytes` on both sides; both must agree on success, and on success on every parsed field.
fn check_open(bytes: &[u8]) {
    let c = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let r = Profile::open_mem(&Context::new(), bytes);
    assert_eq!(c.is_null(), r.is_err(), "open success mismatch for {:02x?}", &bytes[..bytes.len().min(160)]);
    if let Ok(p) = r {
        // Normalise the Rust creation date the way C stores it (tm), via the same getters.
        assert_eq!(c_snap(c), rust_snap(&p));
    }
    if !c.is_null() {
        unsafe { cmsCloseProfile(c) };
    }
}

const SIGS: [u32; 10] = [
    0x77747074, 0x626B7074, 0x63707274, 0x64657363, 0x7258595A, 0x72545243, 0x67545243, 0x41324230,
    0x62666420, 0x01020304,
];

fn header(
    version: [u8; 4],
    class: u32,
    size_field: u32,
    tags: &[(u32, u32, u32)],
    total: usize,
    fill: u8,
) -> Vec<u8> {
    let mut b = vec![fill; total.max(132 + 12 * tags.len())];
    b[..128].fill(0);
    b[0..4].copy_from_slice(&size_field.to_be_bytes());
    b[4..8].copy_from_slice(b"lcms");
    b[8..12].copy_from_slice(&version);
    b[12..16].copy_from_slice(&class.to_be_bytes());
    b[16..20].copy_from_slice(b"RGB ");
    b[20..24].copy_from_slice(b"XYZ ");
    for (i, v) in [2000u16, 5, 17, 13, 59, 3].iter().enumerate() {
        b[24 + 2 * i..26 + 2 * i].copy_from_slice(&v.to_be_bytes());
    }
    b[36..40].copy_from_slice(b"acsp");
    b[40..44].copy_from_slice(b"APPL");
    b[64..68].copy_from_slice(&1u32.to_be_bytes());
    for (i, x) in b[84..100].iter_mut().enumerate() {
        *x = i as u8 * 7 + 1;
    }
    b[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (i, &(s, o, z)) in tags.iter().enumerate() {
        let at = 132 + 12 * i;
        b[at..at + 4].copy_from_slice(&s.to_be_bytes());
        b[at + 4..at + 8].copy_from_slice(&o.to_be_bytes());
        b[at + 8..at + 12].copy_from_slice(&z.to_be_bytes());
    }
    b
}

const CLASSES: [u32; 6] = [0x6D6E7472, 0x73706163, 0x6C696E6B, 0, 0x7A7A7A7A, 0x6D6E7472];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn open_structured(
        v0 in 0u8..=0x0c, v1 in any::<u8>(), v2 in any::<u8>(), v3 in any::<u8>(),
        class in 0usize..6,
        size_field in prop_oneof![Just(0u32), 128u32..600, any::<u32>()],
        total in 128usize..600,
        tags in proptest::collection::vec(
            (0usize..10, prop_oneof![Just(0u32), 128u32..500, any::<u32>(), 0xFFFF_FF00u32..], prop_oneof![Just(0u32), 1u32..200, any::<u32>(), 0xFFFF_FF00u32..]), 0..14),
        dup_extent in any::<bool>(),
    ) {
        let mut tl: Vec<(u32, u32, u32)> = tags.iter().map(|&(s, o, z)| (SIGS[s], o, z)).collect();
        if dup_extent {
            // force identical extents so link detection is exercised
            for t in tl.iter_mut() { t.1 = 200; t.2 = 40; }
        }
        let b = header([v0, v1, v2, v3], CLASSES[class], size_field.max(if dup_extent { 300 } else { 0 }), &tl, total.max(if dup_extent { 300 } else { 0 }), 0xAB);
        check_open(&b);
    }

    #[test]
    fn open_mutated(
        pos in 0usize..180, val in any::<u8>(), pos2 in 0usize..180, val2 in any::<u8>(),
        n in 0usize..4,
    ) {
        let tl: Vec<(u32, u32, u32)> = (0..n).map(|i| (SIGS[i], 200 + 8 * i as u32, 8)).collect();
        let mut b = header([4, 0x20, 0, 0], 0x6D6E7472, 400, &tl, 400, 0);
        b[pos] = val;
        b[pos2] = val2;
        check_open(&b);
    }

    #[test]
    fn open_random_bytes(b in proptest::collection::vec(any::<u8>(), 0..200)) {
        check_open(&b);
    }
}

#[test]
fn open_empty_and_short() {
    check_open(&[]);
    check_open(&[0u8; 127]);
    check_open(&[0u8; 128]);
    let b = header([4, 0x20, 0, 0], 0x6D6E7472, 200, &[], 131, 0);
    check_open(&b[..131]); // header present but TagCount truncated
}

#[test]
fn open_directory_edge_cases() {
    // exactly-at-end, one-past-end, offset+size wrap, zero entries, 100 and 101 tags
    let cases: Vec<Vec<(u32, u32, u32)>> = vec![
        vec![(SIGS[0], 300, 100)],
        vec![(SIGS[0], 300, 101)],
        vec![(SIGS[0], 0xFFFF_FFF0, 0x20)],
        vec![(SIGS[0], 0, 20), (SIGS[1], 200, 0)],
        vec![(SIGS[0], 200, 20), (SIGS[0], 220, 20)],
        vec![(SIGS[0], 200, 20), (SIGS[1], 200, 20), (SIGS[2], 200, 20)],
        (0..100).map(|i| (0x61000000 + i, 200, 4)).collect(),
        (0..101).map(|i| (0x61000000 + i, 200, 4)).collect(),
    ];
    for t in cases {
        check_open(&header([4, 0x20, 0, 0], 0x6D6E7472, 400, &t, 400, 0));
    }
}

#[test]
fn open_io_variants() {
    // read mode through the IOhandler2 constructor, write mode skips the header
    let b = header([2, 0x10, 0, 0], 0x6D6E7472, 300, &[(SIGS[0], 200, 20)], 300, 0);
    unsafe {
        let mut copy = b.clone();
        let io = cmsOpenIOhandlerFromMem(
            std::ptr::null_mut(),
            copy.as_mut_ptr(),
            copy.len() as u32,
            b"r\0".as_ptr(),
        );
        let c = cmsOpenProfileFromIOhandler2THR(std::ptr::null_mut(), io, 0);
        assert!(!c.is_null());
        let p = Profile::open_io(&Context::new(), Box::new(MemIo::open_read(&b).unwrap()), false).unwrap();
        assert_eq!(c_snap(c), rust_snap(&p));
        cmsCloseProfile(c);

        let mut buf = vec![0u8; 16];
        let io = cmsOpenIOhandlerFromMem(std::ptr::null_mut(), buf.as_mut_ptr(), 16, b"w\0".as_ptr());
        let c = cmsOpenProfileFromIOhandler2THR(std::ptr::null_mut(), io, 1);
        assert!(!c.is_null(), "write mode does not read the header");
        let p = Profile::open_io(&Context::new(), Box::new(MemIo::open_write(16).unwrap()), true).unwrap();
        // Write mode never reads a header, so `Created` keeps the placeholder value: C wall clock (fixed shim),
        // Rust zero date (D13, io0-profile-struct). Compare everything else.
        let (mut cs, rs) = (c_snap(c), rust_snap(&p));
        assert_eq!(cs.date, [2023, 11, 14, 22, 13, 20]);
        cs.date = rs.date;
        assert_eq!(cs, rs);
        assert_eq!(p.tag_count(), 0);
        cmsCloseProfile(c);

        // write == false on a garbage handler fails on both sides
        let mut z = vec![0u8; 200];
        let io = cmsOpenIOhandlerFromMem(std::ptr::null_mut(), z.as_mut_ptr(), 200, b"r\0".as_ptr());
        let c = cmsOpenProfileFromIOhandler2THR(std::ptr::null_mut(), io, 0);
        assert!(c.is_null());
        assert!(Profile::open_io(&Context::new(), Box::new(MemIo::open_read(&z).unwrap()), false).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn write_header_bytes_match(
        version in prop_oneof![Just(0x0420_0000u32), Just(0x0210_0000), Just(0x0440_0000), Just(0x0441_0000), any::<u32>()],
        cmm in any::<u32>(), class in any::<u32>(), cs in any::<u32>(), pcs in any::<u32>(),
        flags in any::<u32>(), man in any::<u32>(), model in any::<u32>(), attr in any::<u64>(),
        intent in any::<u32>(), id in any::<[u8; 16]>(),
        used in any::<u32>(),
        slots in proptest::collection::vec((prop_oneof![Just(0u32), any::<u32>()], any::<u32>(), any::<u32>()), 0..20),
    ) {
        unsafe {
            let c = cmsCreateProfilePlaceholder(std::ptr::null_mut());
            let mut p = Profile::placeholder(&Context::new());
            _cmsSetHeaderCMM(c, cmm); p.set_header_cmm(cmm);
            cmsSetEncodedICCversion(c, version); p.set_encoded_icc_version(version);
            cmsSetDeviceClass(c, class); p.set_device_class(lcms_core::sig::ProfileClassSig(class));
            cmsSetColorSpace(c, cs); p.set_color_space(lcms_core::sig::ColorSpaceSig(cs));
            cmsSetPCS(c, pcs); p.set_pcs(lcms_core::sig::ColorSpaceSig(pcs));
            cmsSetHeaderFlags(c, flags); p.set_header_flags(flags);
            cmsSetHeaderManufacturer(c, man); p.set_header_manufacturer(man);
            cmsSetHeaderModel(c, model); p.set_header_model(model);
            cmsSetHeaderAttributes(c, attr); p.set_header_attributes(attr);
            cmsSetHeaderRenderingIntent(c, intent); p.set_header_rendering_intent(intent);
            cmsSetHeaderProfileID(c, id.as_ptr()); p.set_header_profile_id(lcms_core::types::ProfileId(id));
            for &(s, o, z) in &slots {
                assert!(ref_push_tag_slot(c, s, o, z) > 0);
                assert!(p.push_raw_tag_slot(TagSig(s), o, z));
            }
            let size = 128 + 4 + 12 * slots.len() as u32 + 16;
            let mut cbuf = vec![0u8; size as usize];
            let io = cmsOpenIOhandlerFromMem(std::ptr::null_mut(), cbuf.as_mut_ptr(), size, b"w\0".as_ptr());
            let crc = ref_write_header(c, io, used);
            cmsCloseIOhandler(io);
            let mut rio = MemIo::open_write(size).unwrap();
            let rrc = p.write_header_to(&mut rio, used);
            prop_assert_eq!(crc != 0, rrc.is_ok());
            // The creation date is the C wall clock (fixed shim) vs zero on the Rust placeholder: compare
            // everything except the 12 date bytes.
            let mut rb = rio.into_data();
            cbuf[24..36].fill(0);
            rb[24..36].fill(0);
            prop_assert_eq!(cbuf, rb);
            cmsCloseProfile(c);
        }
    }
}

#[test]
fn compatible_types_all_pairs() {
    // every pair among a broad list of built-in signatures, plus unknown ones
    let sigs: Vec<u32> = [
        "A2B0", "A2B1", "A2B2", "bXYZ", "bTRC", "B2A0", "B2A1", "B2A2", "calt", "targ", "chad", "chrm",
        "clro", "clrt", "cprt", "crdi", "data", "dmnd", "dmdd", "devs", "gamt", "kTRC", "gXYZ", "gTRC",
        "lumi", "meas", "bkpt", "ncl2", "resp", "rIgm", "rXYZ", "rTRC", "scrd", "scrn", "tech", "bfd ",
        "vued", "view", "wtpt", "ccmt", "ptex", "ptod", "ptoc", "ps2s", "ps2i", "ps2r", "pseq", "psid",
        "psd0", "psd1", "psd2", "psd3", "ptlw", "pdmc", "ncl2", "vcgt", "dscm", "cicp", "meta", "mhc2",
        "arts", "zzzz", "\0\0\0\0", "desc",
    ]
    .iter()
    .map(|s| {
        let b = s.as_bytes();
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
    .collect();
    let ctx = Context::new();
    let mut n = 0;
    for &a in &sigs {
        for &b in &sigs {
            let c = unsafe { ref_compatible_types(std::ptr::null_mut(), a, b) } != 0;
            let r = compatible_tag_sigs(&ctx, TagSig(a), TagSig(b));
            assert_eq!(c, r, "CompatibleTypes({a:08x},{b:08x})");
            n += c as u32;
        }
    }
    assert!(n > sigs.len() as u32, "some distinct built-in pairs must be compatible");
}
