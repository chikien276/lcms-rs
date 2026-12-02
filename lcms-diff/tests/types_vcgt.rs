//! Differential tests for types-vcgt: `Type_vcgt_Read/Write/Dup/Free` against the C functions reached
//! through the shim TU `c/shim_cmstypes.c`. Bit-exact on accept/reject, stream position, curve tables,
//! parametric parameters and written bytes.
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::tagtypes::vcgt::{type_vcgt_dup, type_vcgt_read, type_vcgt_write, VcgtHandler};
use lcms_core::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_vcgt_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        pos: *mut u32,
        nitems: *mut u32,
        ok: *mut i32,
    ) -> *mut c_void;
    fn ref_vcgt_write(curves: *const c_void, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_vcgt_dup(curves: *const c_void) -> *mut c_void;
    fn ref_vcgt_free(curves: *mut c_void);
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsGetToneCurveParametricType(c: *const c_void) -> i32;
}

struct Triple(*mut c_void);
impl Drop for Triple {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: allocated by the C vcgt reader/dup, freed once.
            unsafe { ref_vcgt_free(self.0) }
        }
    }
}

fn c_curve(t: &Triple, i: usize) -> *const c_void {
    // SAFETY: a live triple holds three curve pointers.
    unsafe { *(t.0 as *const *const c_void).add(i) }
}

fn compare(r: &[ToneCurve; 3], t: &Triple) {
    for i in 0..3 {
        let c = c_curve(t, i);
        // SAFETY: `c` is a live curve owned by the triple.
        unsafe {
            let n = cmsGetToneCurveEstimatedTableEntries(c);
            assert_eq!(r[i].estimated_table_entries(), n);
            let tab = core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(c), n as usize);
            lcms_diff::assert_bits_eq!(r[i].estimated_table(), tab);
            assert_eq!(r[i].parametric_type(), cmsGetToneCurveParametricType(c));
        }
    }
}

/// The formula writer stores `Max = pow(Params[1], Gamma) + Min` as s15.16; when that is out of range C's
/// `_cmsDoubleTo15Fixed16` cast is UB. On x86-64 it yields INT_MIN (0x80000000) where lcms-core saturates
/// (0x7fffffff, or 0 for NaN). On x86-64 only, return Rust's bytes with exactly those 4-byte words replaced by C's,
/// so every other byte is still compared. See DIVERGENCES.md (s15.16 overflow).
fn x86_s15_overflow_as_c(rust: &[u8], c: &[u8]) -> Vec<u8> {
    let mut out = rust.to_vec();
    if cfg!(target_arch = "x86_64") && rust.len() == c.len() {
        for i in (0..rust.len().saturating_sub(3)).step_by(4) {
            let (r, cw) = (&rust[i..i + 4], &c[i..i + 4]);
            if cw == [0x80, 0, 0, 0] && (r == [0x7f, 0xff, 0xff, 0xff] || r == [0, 0, 0, 0]) {
                out[i..i + 4].copy_from_slice(cw);
            }
        }
    }
    out
}

fn write_both(r: &[ToneCurve; 3], t: &Triple) {
    const CAP: usize = 4096;
    let mut out_c = vec![0u8; CAP];
    let mut pos_c = 0u32;
    // SAFETY: buffers valid for CAP bytes.
    let ok_c = unsafe { ref_vcgt_write(t.0, out_c.as_mut_ptr(), CAP as u32, &mut pos_c) };
    let mut io = MemIo::open_write(CAP as u32).unwrap();
    let res = type_vcgt_write(&mut io, r);
    assert_eq!(res.is_ok(), ok_c == 1);
    assert_eq!(io.tell(), pos_c);
    let n = pos_c as usize;
    lcms_diff::assert_bits_eq!(x86_s15_overflow_as_c(&io.data()[..n], &out_c[..n]), out_c[..n]);
    // Dup then write must also agree.
    let d = type_vcgt_dup(r);
    let mut io2 = MemIo::open_write(CAP as u32).unwrap();
    type_vcgt_write(&mut io2, &d).unwrap();
    assert_eq!(&io2.data()[..io2.tell() as usize], &io.data()[..n]);
    // SAFETY: `t.0` is live.
    let cd = Triple(unsafe { ref_vcgt_dup(t.0) });
    compare(&d, &cd);
}

fn read_case(bytes: &[u8], sot: u32) {
    if bytes.is_empty() {
        return;
    }
    let (mut c_pos, mut c_n, mut c_ok) = (0u32, 0u32, 0i32);
    // SAFETY: bytes valid for len.
    let cp =
        unsafe { ref_vcgt_read(bytes.as_ptr(), bytes.len() as u32, sot, &mut c_pos, &mut c_n, &mut c_ok) };
    let c = Triple(cp);
    assert_ne!(c_ok, -1);
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0x0440_0000 };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = match VcgtHandler.read(&cx, &mut io, sot) {
        Ok((TagValue::Vcgt(v), n)) => {
            assert_eq!(n, c_n);
            Some(v)
        }
        Ok(_) => panic!("wrong payload"),
        Err(_) => None,
    };
    assert_eq!(r.is_some(), c_ok == 1, "accept/reject bytes={bytes:02x?}");
    assert_eq!(io.tell(), c_pos, "position bytes={bytes:02x?}");
    if let Some(r) = r {
        compare(&r, &c);
        write_both(&r, &c);
        // Direct function agrees with handler.
        let mut io = MemIo::open_read(bytes).unwrap();
        assert!(type_vcgt_read(&ctx, &mut io, sot).is_ok());
    }
}

#[test]
fn adobe_quirk_and_tables() {
    for (n_elems, n_bytes, sot) in
        [(256u16, 1u16, 1576u32), (256, 1, 1000), (256, 2, 1576), (4, 1, 0), (4, 2, 0), (0, 2, 0), (3, 3, 0)]
    {
        let mut b = vec![0, 0, 0, 0, 0, 3];
        b.extend_from_slice(&n_elems.to_be_bytes());
        b.extend_from_slice(&n_bytes.to_be_bytes());
        b.extend((0..(3 * n_elems as usize * 2 + 3)).map(|i| (i as u8).wrapping_mul(31).wrapping_add(7)));
        read_case(&b, sot);
        // truncated
        read_case(&b[..b.len() / 2], sot);
    }
}

#[test]
fn channels_and_types_exhaustive() {
    for tt in 0..4u32 {
        for ch in 0..8u16 {
            let mut b = tt.to_be_bytes().to_vec();
            b.extend_from_slice(&ch.to_be_bytes());
            b.extend_from_slice(&[
                0, 2, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
                23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
            ]);
            read_case(&b, b.len() as u32);
        }
    }
}

fn fixed() -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(0u32),
        Just(0x10000),
        Just(0x20000),
        Just(0x1_8000),
        Just(0x8000),
        any::<u32>(),
        0u32..0x80000
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn formula_read(v in prop::collection::vec(fixed(), 0..10), cut in 0usize..4) {
        let mut b = vec![0, 0, 0, 1];
        for x in &v { b.extend_from_slice(&x.to_be_bytes()); }
        let k = b.len().saturating_sub(cut);
        b.truncate(k);
        read_case(&b, b.len() as u32);
    }

    #[test]
    fn table_read(n in 0u16..300, nb in prop_oneof![Just(1u16), Just(2u16), 0u16..5], data in prop::collection::vec(any::<u8>(), 0..1800), sot in prop_oneof![Just(1576u32), any::<u32>()]) {
        let mut b = vec![0, 0, 0, 0, 0, 3];
        b.extend_from_slice(&n.to_be_bytes());
        b.extend_from_slice(&nb.to_be_bytes());
        b.extend(data);
        read_case(&b, sot);
    }
}

#[test]
fn write_non_formula_curves() {
    let ctx = Context::new();
    let specs: Vec<Vec<u16>> =
        vec![vec![0, 65535], vec![0, 100, 40000, 65535], (0..300u32).map(|i| (i * 200) as u16).collect()];
    for t in &specs {
        // SAFETY: valid table.
        let cs: Vec<*mut c_void> = (0..3)
            .map(|_| unsafe {
                cmsBuildTabulatedToneCurve16(core::ptr::null_mut(), t.len() as u32, t.as_ptr())
            })
            .collect();
        let r = [0, 1, 2].map(|_| ToneCurve::build_tabulated16(&ctx, t).unwrap());
        write_both_raw(&r, &cs);
    }
    // mixed: two type-5, one gamma type 1; and type 5 triples
    for tys in [[5, 5, 5], [5, 5, 1], [1, 1, 1], [4, 5, 5]] {
        let mut p = [0.0f64; 10];
        p[0] = 2.2;
        p[1] = 0.9;
        p[5] = 0.05;
        let cs: Vec<*mut c_void> = tys
            .iter()
            .map(|&ty| unsafe { cmsBuildParametricToneCurve(core::ptr::null_mut(), ty, p.as_ptr()) })
            .collect();
        let r = tys.map(|ty| ToneCurve::build_parametric(&ctx, ty, &p).unwrap());
        if let CurveSegment::Parametric { .. } = r[0].segment(0).unwrap() {}
        write_both_raw(&r, &cs);
    }
}

fn write_both_raw(r: &[ToneCurve; 3], cs: &[*mut c_void]) {
    // Build a C triple array that Triple can free: C free calls cmsFreeToneCurveTriple, which frees curves.
    let arr = Box::into_raw(Box::new([cs[0], cs[1], cs[2]]));
    // SAFETY: duplicate the curve pointers into a C-owned triple through ref_vcgt_dup, then free ours.
    let t = Triple(unsafe { ref_vcgt_dup(arr as *const c_void) });
    // SAFETY: free the originals (curves are duplicated).
    unsafe {
        for &c in cs {
            lcms_free_curve(c);
        }
        drop(Box::from_raw(arr));
    }
    write_both(r, &t);
}

unsafe fn lcms_free_curve(c: *mut c_void) {
    extern "C" {
        fn cmsFreeToneCurve(c: *mut c_void);
    }
    // SAFETY: caller passes a live curve.
    unsafe { cmsFreeToneCurve(c) };
}
