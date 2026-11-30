//! Differential tests for lcms_core::opt::prelin8 (opt-prelin8) against PrelinOpt8alloc / PrelinEval8 of src/cmsopt.c.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::intrp::InterpParams;
use lcms_core::opt::eval::Lerp16Table;
use lcms_core::opt::prelin8::Prelin8;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;
use std::sync::Arc;

extern "C" {
    fn ref_prelin8_batch(
        ns: *const u32,
        n_out: u32,
        flags: u32,
        clut: *const u16,
        has_g: i32,
        len: u32,
        tab: *const u16,
        dup: i32,
        count: u32,
        i: *const u16,
        o: *mut u16,
        tabs: *mut u32,
        rtabs: *mut u16,
    ) -> i32;
}

#[derive(Debug)]
struct Case {
    ns: [u32; 3],
    n_out: u32,
    flags: u32,
    table: Vec<u16>,
    has_g: bool,
    len: u32,
    gtab: Vec<u16>,
    dup: bool,
}

struct Out {
    out: Vec<u16>,
    tabs: Vec<u32>,
    rtabs: Vec<u16>,
}

fn run_c(c: &Case, inputs: &[u16]) -> Out {
    let count = inputs.len() / 3;
    let mut out = vec![0u16; count * c.n_out as usize];
    let mut tabs = vec![0u32; 768];
    let mut rtabs = vec![0u16; 768];
    let ok = unsafe {
        ref_prelin8_batch(
            c.ns.as_ptr(),
            c.n_out,
            c.flags,
            c.table.as_ptr(),
            c.has_g as i32,
            c.len,
            c.gtab.as_ptr(),
            c.dup as i32,
            count as u32,
            inputs.as_ptr(),
            out.as_mut_ptr(),
            tabs.as_mut_ptr(),
            rtabs.as_mut_ptr(),
        )
    };
    assert_eq!(ok, 1);
    Out { out, tabs, rtabs }
}

fn run_rust(c: &Case, inputs: &[u16]) -> Out {
    let ctx = Context::new();
    let n_out = c.n_out as usize;
    let params = InterpParams::new(&ctx, &c.ns, 3, c.n_out, c.flags).unwrap();
    let clut = Lerp16Table { params, table: Arc::from(c.table.clone()) };
    let curves: Option<Vec<ToneCurve>> = c.has_g.then(|| {
        (0..3).map(|i| ToneCurve::build_tabulated16(&ctx, &c.gtab[i * c.len as usize..(i + 1) * c.len as usize]).unwrap()).collect()
    });
    let p = Prelin8::alloc(clut, curves.as_deref()).unwrap();
    let p = if c.dup { p.clone() } else { p };
    let (x, y, z, rx, ry, rz) = p.tables();
    let mut tabs = Vec::new();
    tabs.extend_from_slice(x);
    tabs.extend_from_slice(y);
    tabs.extend_from_slice(z);
    let mut rtabs = Vec::new();
    rtabs.extend_from_slice(rx);
    rtabs.extend_from_slice(ry);
    rtabs.extend_from_slice(rz);
    let count = inputs.len() / 3;
    let mut out = vec![0u16; count * n_out];
    for k in 0..count {
        p.eval16(&inputs[k * 3..k * 3 + 3], &mut out[k * n_out..(k + 1) * n_out]);
    }
    Out { out, tabs, rtabs }
}

fn check(c: &Case, inputs: &[u16]) {
    let want = run_c(c, inputs);
    let got = run_rust(c, inputs);
    assert_bits_eq!(got.tabs, want.tabs);
    assert_bits_eq!(got.rtabs, want.rtabs);
    assert_bits_eq!(got.out, want.out);
}

fn case_strategy() -> impl Strategy<Value = (Case, Vec<u16>)> {
    (prop::array::uniform3(2u32..=9), 1u32..=4, any::<bool>(), any::<bool>(), 2u32..=300, any::<bool>()).prop_flat_map(
        |(ns, n_out, tri, has_g, len, dup)| {
            let tlen = (ns[0] * ns[1] * ns[2] * n_out) as usize;
            (
                prop::collection::vec(any::<u16>(), tlen),
                prop::collection::vec(any::<u16>(), 3 * len as usize),
                prop::collection::vec(any::<u16>(), 3 * 24),
            )
                .prop_map(move |(table, gtab, inputs)| {
                    (
                        Case { ns, n_out, flags: if tri { 0x0100 } else { 0 }, table, has_g, len, gtab, dup },
                        inputs,
                    )
                })
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn prelin8_matches_c((c, inputs) in case_strategy()) {
        check(&c, &inputs);
    }
}

/// Every 8-bit grey/colour ramp value through grids of several sizes, with and without curves.
#[test]
fn exhaustive_8bit_ramps() {
    for &n in &[2u32, 3, 5, 9, 17, 33] {
        for has_g in [false, true] {
            let len = 256u32;
            let gtab: Vec<u16> = (0..3 * len as usize).map(|i| ((i % 256) * (i % 256) / 255 * 257).min(65535) as u16).collect();
            let tlen = (n * n * n * 3) as usize;
            let table: Vec<u16> = (0..tlen).map(|i| (i as u32).wrapping_mul(2654435761).rotate_left(7) as u16).collect();
            let c = Case { ns: [n; 3], n_out: 3, flags: 0, table, has_g, len, gtab, dup: false };
            // Full 256 values per channel, with shifted channels to exercise all tetrahedra.
            let mut inputs = Vec::new();
            for v in 0..256u32 {
                let a = (v * 257) as u16;
                inputs.extend_from_slice(&[a, ((v * 7 + 31) % 256 * 257) as u16, ((v * 13 + 101) % 256 * 257) as u16]);
                inputs.extend_from_slice(&[a, a, a]);
            }
            check(&c, &inputs);
        }
    }
}
