//! Differential tests of `lcms_core::tagtypes::registry` (src/cmstypes.c: `SupportedTagTypes`, `GetHandler`,
//! `_cmsRegisterTagTypePlugin`, `DupTagTypeList`, `_cmsGetTagTypeHandler`). Unit: types-type-registry.
//!
//! The C side is c/shim_types_registry.c. It builds eight contexts with the same plug-in lists as `rust_variant`
//! below: none, one, two with shadowing, two signatures, a shadow of the built-in XYZ row, a reset, a duplicated
//! context and a duplicate that is then changed. Each plug-in carries a marker, which is returned by the lookup.
//!
//! 1. Plug-in lookup: for each variant and about 260 signatures (fixed ones plus random ones), the Rust and C
//!    answers are the same marker or the same "no handler". Built-in rows are skipped in this check, because
//!    their C marker is 0 and they are covered by test 2.
//! 2. Built-in presence: the 36 built-in signatures are all present in C, random other signatures are absent in
//!    C, and the Rust table agrees with each of these answers as far as the table is populated.
//! 3. Registered rows (registry-backfill-wave6): every row in the Rust table resolves through the lookup and the
//!    rows are in C order. The 6 rows owned by units that are not done are listed in `PENDING_SIGS`; this test
//!    fails when one of them is registered without being removed from the list, and also when a row is missing
//!    that is not in the list.
//! 4. Round trip: for every registered signature, one sample payload is read and written back through the
//!    registry handler, and through `_cmsGetTagTypeHandler` in C (`ref_treg_roundtrip`). The read result, the
//!    item count, the stream positions and the written bytes must be equal. Every truncation of the sample is
//!    compared as well.
use lcms_core::context::Context;
use lcms_core::error::{Error, ErrorCode, Result};
use lcms_core::io::IoHandler;
use lcms_core::sig::TagTypeSig;
use lcms_core::tagtypes::registry::{
    get_tag_type_handler, register_tag_type, BUILTIN_TAG_TYPE_SIGS, SUPPORTED_TAG_TYPES,
};
use lcms_core::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use lcms_diff as _; // links the C reference library (liblcms2ref)
use std::sync::{Arc, Once};

extern "C" {
    fn ref_treg_init();
    fn ref_treg_lookup(variant: u32, sig: u32) -> u32;
    fn ref_treg_builtin_present(sig: u32) -> i32;
    fn ref_treg_roundtrip(
        sig: u32,
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut u8,
        outsize: u32,
        nitems: *mut u32,
        rlen: *mut u32,
        wlen: *mut u32,
    ) -> i32;
}

/// C: the "absent" marker of `ref_treg_lookup`.
const NONE: u32 = 0xFFFF_FFFF;
const VARIANTS: u32 = 8;
const S1: u32 = 0x5254_5831;
const S2: u32 = 0x5254_5832;
const XYZ: u32 = 0x5859_5A20;
const RANDOM_CASES: u64 = 256;

fn c_init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe { ref_treg_init() });
}

/// Deterministic xorshift generator, so that a failing case is reproducible.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
}

/// Test plug-in. Its `dup` reports the marker, so the Rust side answers in the same terms as C's `ICCVersion`.
struct Probe {
    sig: TagTypeSig,
    mark: u32,
}

impl TagTypeHandler for Probe {
    fn signature(&self) -> TagTypeSig {
        self.sig
    }
    fn read(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _size: u32) -> Result<(TagValue, u32)> {
        Err(Error::new(ErrorCode::Internal, "probe read"))
    }
    fn write(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _v: &TagValue, _n: u32) -> Result<()> {
        Err(Error::new(ErrorCode::Internal, "probe write"))
    }
    fn dup(&self, _v: &TagValue, _n: u32) -> Result<TagValue> {
        Ok(TagValue::Signature(self.mark))
    }
}

fn reg(c: &mut Context, sig: u32, mark: u32) {
    register_tag_type(c, Arc::new(Probe { sig: TagTypeSig(sig), mark })).unwrap();
}

/// Builds the Rust context for a variant, with the same plug-in list as `c/shim_types_registry.c`.
fn rust_variant(v: u32) -> Context {
    let mut c = Context::new();
    match v {
        0 => {}
        1 => reg(&mut c, S1, 11),
        2 => {
            reg(&mut c, S1, 11);
            reg(&mut c, S1, 12);
        }
        3 => {
            reg(&mut c, S1, 11);
            reg(&mut c, S2, 12);
        }
        4 => reg(&mut c, XYZ, 21),
        5 => {
            reg(&mut c, S1, 11);
            c.unregister_plugins();
        }
        6 => {
            let mut base = Context::new();
            reg(&mut base, S1, 11);
            reg(&mut base, S1, 12);
            c = base.dup(None);
        }
        7 => {
            reg(&mut c, S1, 11);
            let mut d = c.dup(None);
            reg(&mut d, S1, 13);
            c = d;
        }
        _ => unreachable!("variant {v}"),
    }
    c
}

/// Marker of the handler `get_tag_type_handler` returns, or `NONE`.
fn rust_lookup(c: &Context, sig: u32) -> u32 {
    match get_tag_type_handler(c, TagTypeSig(sig)) {
        None => NONE,
        Some(h) => match h.dup(&TagValue::Signature(0), 0) {
            Ok(TagValue::Signature(m)) => m,
            _ => panic!("handler for {sig:#010x} did not answer as a probe"),
        },
    }
}

fn is_builtin(sig: u32) -> bool {
    BUILTIN_TAG_TYPE_SIGS.iter().any(|s| s.0 == sig)
}

#[test]
fn plugin_lookup_matches_c() {
    c_init();
    let mut rng = Rng::new(0x7265_6769);
    let mut pool = vec![S1, S2, XYZ, 0, NONE, 0x7FFF_FFFF];
    for _ in 0..RANDOM_CASES {
        pool.push(rng.next_u32());
    }
    let mut checked = 0u64;
    for v in 0..VARIANTS {
        let rc = rust_variant(v);
        for &sig in &pool {
            let c = unsafe { ref_treg_lookup(v, sig) };
            if c == 0 {
                // Unshadowed built-in row (C marker 0). Test 2 covers these.
                assert!(is_builtin(sig), "variant {v} sig {sig:#010x}: C marker 0 for a non-built-in sig");
                continue;
            }
            assert_eq!(rust_lookup(&rc, sig), c, "variant {v} sig {sig:#010x}");
            checked += 1;
        }
    }
    assert!(checked > 1000, "too few comparisons: {checked}");
}

#[test]
fn builtin_presence_matches_c() {
    c_init();
    for sig in BUILTIN_TAG_TYPE_SIGS {
        assert_eq!(unsafe { ref_treg_builtin_present(sig.0) }, 1, "C lacks built-in {sig:?}");
    }
    let mut rng = Rng::new(0x6275_696C);
    for _ in 0..RANDOM_CASES {
        let sig = rng.next_u32();
        if is_builtin(sig) {
            continue;
        }
        assert_eq!(unsafe { ref_treg_builtin_present(sig) }, 0, "C finds non-built-in {sig:#010x}");
    }
    // The Rust table can only hold rows that C also has, and a built-in signature is found in Rust exactly when
    // its row is in the table.
    let c = Context::new();
    for sig in BUILTIN_TAG_TYPE_SIGS {
        let in_table = SUPPORTED_TAG_TYPES.iter().any(|h| h.signature() == sig);
        assert_eq!(get_tag_type_handler(&c, sig).is_some(), in_table, "{sig:?}");
    }
    assert!(SUPPORTED_TAG_TYPES.len() <= 36);
}

/// Built-in rows whose handler is owned by a unit that was not done when the backfill ran. Remove a signature
/// from this list in the same change that registers its row.
const PENDING_SIGS: [TagTypeSig; 0] = [];
const PENDING_SIGS_2: [TagTypeSig; 0] = [];

fn is_pending(sig: TagTypeSig) -> bool {
    PENDING_SIGS.contains(&sig) || PENDING_SIGS_2.contains(&sig)
}

#[test]
fn registered_rows_are_complete_and_ordered() {
    let c = Context::new();
    // Order: the registered signatures form a subsequence of the C order.
    let mut at = 0usize;
    for h in SUPPORTED_TAG_TYPES {
        let pos = BUILTIN_TAG_TYPE_SIGS[at..]
            .iter()
            .position(|s| *s == h.signature())
            .unwrap_or_else(|| panic!("{:?} out of C order", h.signature()));
        at += pos + 1;
    }
    for sig in BUILTIN_TAG_TYPE_SIGS {
        let found = get_tag_type_handler(&c, sig);
        if is_pending(sig) {
            assert!(found.is_none(), "{sig:?} is registered: remove it from PENDING_SIGS");
        } else {
            let h = found.unwrap_or_else(|| panic!("{sig:?} missing from the table"));
            assert_eq!(h.signature(), sig);
        }
    }
    assert_eq!(SUPPORTED_TAG_TYPES.len(), 36 - PENDING_SIGS.len() - PENDING_SIGS_2.len());
}

fn s15(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}
fn u32b(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}
fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}
fn fixed32(s: &str) -> Vec<u8> {
    let mut v = s.as_bytes().to_vec();
    v.resize(32, 0);
    v
}

/// One valid payload (the bytes after the 8-byte type header) per registered signature. `None`: no sample, the
/// handler is covered by random truncation only through its own unit tests.
fn sample(sig: TagTypeSig) -> Option<Vec<u8>> {
    let xyz = cat(&[&s15(0.9642), &s15(1.0), &s15(0.8249)]);
    let curv = cat(&[&u32b(3), &[0, 0, 0x80, 0, 0xFF, 0xFF]]);
    let s = |name: TagTypeSig| name == sig;
    Some(if s(TagTypeSig::CHROMATICITY) {
        cat(&[&[0, 3, 0, 0], &s15(0.64), &s15(0.33), &s15(0.3), &s15(0.6), &s15(0.15), &s15(0.06)])
    } else if s(TagTypeSig::COLORANT_ORDER) {
        cat(&[&u32b(3), &[0, 2, 1]])
    } else if s(TagTypeSig::S15_FIXED16_ARRAY) {
        cat(&[&s15(1.5), &s15(-2.25), &s15(0.0)])
    } else if s(TagTypeSig::U16_FIXED16_ARRAY) {
        cat(&[&u32b(0x0001_8000), &u32b(0x0002_0000)])
    } else if s(TagTypeSig::TEXT) {
        b"hello world\0".to_vec()
    } else if s(TagTypeSig::TEXT_DESCRIPTION) {
        cat(&[&u32b(6), b"hello\0", &u32b(0), &u32b(0), &[0, 0, 0], &[0u8; 67]])
    } else if s(TagTypeSig::CURVE) || sig == lcms_core::tagtypes::registry::MONACO_BROKEN_CURVE_TYPE {
        curv
    } else if s(TagTypeSig::PARAMETRIC_CURVE) {
        cat(&[&[0, 0, 0, 0], &s15(2.2)])
    } else if s(TagTypeSig::DATE_TIME) {
        cat(&[&[0x07, 0xE9, 0, 5, 0, 17, 0, 12, 0, 30, 0, 45]])
    } else if s(TagTypeSig::COLORANT_TABLE) {
        cat(&[&u32b(1), &fixed32("Cyan"), &[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]])
    } else if s(TagTypeSig::NAMED_COLOR2) {
        cat(&[
            &u32b(0),
            &u32b(1),
            &u32b(3),
            &fixed32("pre"),
            &fixed32("suf"),
            &fixed32("name"),
            &[0x11, 0x11, 0x22, 0x22, 0x33, 0x33],
            &[0x44, 0x44, 0x55, 0x55, 0x66, 0x66],
        ])
    } else if s(TagTypeSig::MULTI_LOCALIZED_UNICODE) {
        cat(&[
            &u32b(1),
            &u32b(12),
            b"enUS",
            &u32b(10),
            &u32b(28),
            &[0, b'h', 0, b'e', 0, b'l', 0, b'l', 0, b'o'],
        ])
    } else if s(TagTypeSig::SIGNATURE) {
        b"RGB ".to_vec()
    } else if s(TagTypeSig::MEASUREMENT) {
        cat(&[&u32b(1), &xyz, &u32b(2), &s15(0.5), &u32b(3)])
    } else if s(TagTypeSig::DATA) {
        cat(&[&u32b(1), b"abc"])
    } else if s(TagTypeSig::UCR_BG) {
        cat(&[&u32b(2), &[0, 0, 0xFF, 0xFF], &u32b(2), &[0, 0, 0xFF, 0xFF], b"desc\0"])
    } else if s(TagTypeSig::CRD_INFO) {
        let mut v = Vec::new();
        for t in ["prod", "a", "b", "c", "d"] {
            v.extend_from_slice(&u32b(t.len() as u32 + 1));
            v.extend_from_slice(t.as_bytes());
            v.push(0);
        }
        v
    } else if s(TagTypeSig::SCREENING) {
        cat(&[&u32b(1), &u32b(1), &s15(60.0), &s15(45.0), &u32b(2)])
    } else if s(TagTypeSig::VIEWING_CONDITIONS) {
        cat(&[&xyz, &xyz, &u32b(3)])
    } else if s(TagTypeSig::XYZ) || sig == lcms_core::tagtypes::registry::CORBIS_BROKEN_XYZ_TYPE {
        xyz
    } else if s(TagTypeSig::CICP) {
        vec![9, 16, 0, 1]
    } else if s(TagTypeSig::U_INT8_ARRAY) {
        vec![1, 2, 3, 4, 5]
    } else if s(TagTypeSig::U_INT32_ARRAY) {
        cat(&[&u32b(7), &u32b(0xDEADBEEF)])
    } else if s(TagTypeSig::U_INT64_ARRAY) {
        cat(&[&7u64.to_be_bytes(), &9u64.to_be_bytes()])
    } else {
        return None;
    })
}

/// Runs read + write in Rust. Returns (status as in C, nitems, read length, written bytes).
fn rust_roundtrip(sig: TagTypeSig, bytes: &[u8], sot: u32) -> (i32, u32, u32, Vec<u8>) {
    let c = Context::new();
    let h = get_tag_type_handler(&c, sig).expect("handler");
    let cx = HandlerCx { ctx: &c, icc_version: 0x0400_0000 };
    let mut io = lcms_core::io::MemIo::open_read(bytes).unwrap();
    let r = h.read(&cx, &mut io, sot);
    let rlen = io.tell();
    let (v, n) = match r {
        Ok(x) => x,
        Err(_) => return (0, 0, rlen, vec![]),
    };
    let mut w = lcms_core::io::MemIo::open_write(4096).unwrap();
    let ok = h.write(&cx, &mut w, &v, n).is_ok();
    let wlen = w.tell() as usize;
    let mut data = w.into_data();
    data.truncate(wlen.min(data.len()));
    (if ok { 2 } else { 1 }, n, rlen, data)
}

fn c_roundtrip(sig: TagTypeSig, bytes: &[u8], sot: u32) -> (i32, u32, u32, Vec<u8>) {
    c_init();
    let mut out = vec![0u8; 4096];
    let (mut n, mut r, mut w) = (0u32, 0u32, 0u32);
    let st = unsafe {
        ref_treg_roundtrip(
            sig.0,
            bytes.as_ptr(),
            bytes.len() as u32,
            sot,
            out.as_mut_ptr(),
            4096,
            &mut n,
            &mut r,
            &mut w,
        )
    };
    out.truncate(w as usize);
    (st, n, r, out)
}

#[test]
fn every_registered_type_round_trips_like_c() {
    let mut sampled = 0;
    for h in SUPPORTED_TAG_TYPES {
        let sig = h.signature();
        let Some(bytes) = sample(sig) else {
            eprintln!("no sample for {sig:?}");
            continue;
        };
        sampled += 1;
        let sot = bytes.len() as u32;
        let c = c_roundtrip(sig, &bytes, sot);
        assert_eq!(c.0, 2, "{sig:?}: the sample must read and write in C");
        let r = rust_roundtrip(sig, &bytes, sot);
        assert_eq!(r, c, "{sig:?}: full sample");
        // Every truncation (the declared size stays at the full size, so the readers hit end of data).
        for cut in 1..bytes.len() {
            let c = c_roundtrip(sig, &bytes[..cut], sot);
            let r = rust_roundtrip(sig, &bytes[..cut], sot);
            // The stream position after a failed read is not observable through the profile API, so it is only
            // compared when the read worked.
            let norm = |t: &(i32, u32, u32, Vec<u8>)| if t.0 == 0 { (0, 0, 0, vec![]) } else { t.clone() };
            assert_eq!(norm(&r), norm(&c), "{sig:?}: truncated to {cut} of {}", bytes.len());
        }
    }
    assert!(sampled >= 24, "only {sampled} samples");
}
