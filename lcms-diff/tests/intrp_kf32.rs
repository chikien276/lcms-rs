//! Differential tests: float 1D..3D interpolators vs the C reference (unit intrp-float-1d-3d).
use lcms_core::intrp::{kf32, InterpParams, Interpolator};
use lcms_core::types::MAX_INPUT_DIMENSIONS;
use lcms_diff as _;
use proptest::prelude::*; // links the C reference

extern "C" {
    fn ref_eval_float(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        flags: u32,
        table: *const f32,
        i: *const f32,
        o: *mut f32,
    ) -> i32;
}

type F = fn(&InterpParams, &[f32], &[f32], &mut [f32]);

fn params(samples: &[u32], n_out: u32, f: F) -> InterpParams {
    let n_in = samples.len();
    let (mut ns, mut dom, mut opta) =
        ([0u32; MAX_INPUT_DIMENSIONS], [0u32; MAX_INPUT_DIMENSIONS], [0u32; MAX_INPUT_DIMENSIONS]);
    opta[0] = n_out;
    for i in 1..n_in {
        opta[i] = opta[i - 1] * samples[n_in - i];
    }
    for i in 0..n_in {
        ns[i] = samples[i];
        dom[i] = samples[i] - 1;
    }
    InterpParams {
        flags: 0,
        n_inputs: n_in as u32,
        n_outputs: n_out,
        n_samples: ns,
        domain: dom,
        opta,
        interp: Interpolator::F32(f),
    }
}

fn input_val() -> impl Strategy<Value = f32> {
    prop_oneof![
        6 => 0.0f32..=1.0f32,
        1 => Just(0.0f32), 1 => Just(1.0f32), 1 => Just(-1.0f32), 1 => Just(2.0f32),
        1 => Just(f32::NAN), 1 => Just(f32::INFINITY), 1 => Just(f32::NEG_INFINITY),
        1 => Just(1e-10f32), 1 => Just(0.5f32),
        1 => (0u32..=64, 1u32..=64).prop_map(|(i, d)| (i.min(d)) as f32 / d as f32),
    ]
}

fn check(samples: &[u32], n_out: u32, flags: u32, f: F, table: &[f32], inp: &[f32], strict_edge: bool) {
    let p = params(samples, n_out, f);
    let mut r = [0f32; 4];
    p.eval_f32(table, inp, &mut r[..n_out as usize]);
    let mut c = [0f32; 4];
    let ok = unsafe {
        ref_eval_float(
            samples.as_ptr(),
            samples.len() as u32,
            n_out,
            flags,
            table.as_ptr(),
            inp.as_ptr(),
            c.as_mut_ptr(),
        )
    };
    assert_eq!(ok, 1);
    let _ = strict_edge;
    for k in 0..n_out as usize {
        assert!(
            r[k].to_bits() == c[k].to_bits() || (r[k].is_nan() && c[k].is_nan()),
            "in {inp:?} out {k}: rust {} C {}",
            r[k],
            c[k]
        );
    }
}

/// Inputs for which C reads past the table (DIVERGENCE(intrp-float-1d-3d)) are skipped: product fclamp(v)*Domain rounds to Domain while v < 1.
fn hits_d6(samples: &[u32], inp: &[f32]) -> bool {
    inp.iter().zip(samples).any(|(&v, &n)| {
        let c = lcms_core::fixed::fclamp(v);
        c < 1.0 && c * ((n - 1) as f32) >= (n - 1) as f32
    })
}

const FLOAT: u32 = 0x0001; // CMS_LERP_FLAGS_FLOAT
const TRILINEAR: u32 = 0x0100;

proptest! {
    #[test]
    fn d1(n in 1u32..=40, n_out in 1u32..=3, tab in prop::collection::vec(-2.0f32..2.0, 120), x in input_val()) {
        let table = &tab[..(n * n_out) as usize];
        if hits_d6(&[n], &[x]) { return Ok(()); }
        let f: F = if n_out == 1 { kf32::lin_lerp_1d_float } else { kf32::eval_1_input_float };
        check(&[n], n_out, FLOAT, f, table, &[x], false);
    }

    #[test]
    fn d2(nx in 1u32..=9, ny in 1u32..=9, n_out in 1u32..=3, tab in prop::collection::vec(-2.0f32..2.0, 243), x in input_val(), y in input_val()) {
        if hits_d6(&[nx, ny], &[x, y]) { return Ok(()); }
        let table = &tab[..(nx * ny * n_out) as usize];
        check(&[nx, ny], n_out, FLOAT, kf32::bilinear_interp_float, table, &[x, y], false);
    }

    #[test]
    fn d3(n in 2u32..=7, n_out in 1u32..=3, tab in prop::collection::vec(-2.0f32..2.0, 1029), x in input_val(), y in input_val(), z in input_val()) {
        if hits_d6(&[n, n, n], &[x, y, z]) { return Ok(()); }
        let table = &tab[..(n * n * n * n_out) as usize];
        check(&[n, n, n], n_out, FLOAT, kf32::tetrahedral_interp_float, table, &[x, y, z], false);
        check(&[n, n, n], n_out, FLOAT | TRILINEAR, kf32::trilinear_interp_float, table, &[x, y, z], false);
    }
}
