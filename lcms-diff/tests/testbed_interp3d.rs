//! Differential tests for the testbed 3D interpolation checks (unit `test-interp3d`).
//! Same 2x2x2 tables and inputs as `testcms2.c` 1160-1536, compared bit for bit with the C kernels
//! (`ref_eval16`, `ref_eval_float` in lcms-diff/c/shim_intrp.c).
use lcms_core::context::Context;
use lcms_core::intrp::InterpParams;
use lcms_core::sig::{CMS_LERP_FLAGS_16BITS, CMS_LERP_FLAGS_FLOAT, CMS_LERP_FLAGS_TRILINEAR};
use lcms_diff as _;

extern "C" {
    fn ref_eval16(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        flags: u32,
        table: *const u16,
        input: *const u16,
        out: *mut u16,
    ) -> i32;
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

#[rustfmt::skip]
const FLOAT_TABLE: [f32; 24] = [
    0.0, 0.0, 0.0,   0.0, 0.0, 0.25,
    0.0, 0.5, 0.0,   0.0, 0.5, 0.25,
    1.0, 0.0, 0.0,   1.0, 0.0, 0.25,
    1.0, 0.5, 0.0,   1.0, 0.5, 0.25,
];
#[rustfmt::skip]
const TABLE16: [u16; 24] = [
    0, 0, 0,          0, 0, 0xffff,
    0, 0xffff, 0,     0, 0xffff, 0xffff,
    0xffff, 0, 0,     0xffff, 0, 0xffff,
    0xffff, 0xffff, 0, 0xffff, 0xffff, 0xffff,
];
const NS: [u32; 3] = [2, 2, 2];

fn cmp16(flags: u32, inputs: impl Iterator<Item = [u16; 3]>) {
    let ctx = Context::new();
    let p = InterpParams::new_uniform(&ctx, 2, 3, 3, flags).unwrap();
    for i in inputs {
        let mut r = [0u16; 3];
        p.eval16(&TABLE16, &i, &mut r);
        let mut c = [0u16; 3];
        assert_eq!(
            unsafe { ref_eval16(NS.as_ptr(), 3, 3, flags, TABLE16.as_ptr(), i.as_ptr(), c.as_mut_ptr()) },
            1
        );
        assert_eq!(r, c, "flags={flags:#x} in={i:?}");
    }
}

fn cmp_f32(flags: u32, inputs: impl Iterator<Item = [f32; 3]>) {
    let ctx = Context::new();
    let p = InterpParams::new_uniform(&ctx, 2, 3, 3, flags).unwrap();
    for i in inputs {
        let mut r = [0f32; 3];
        p.eval_f32(&FLOAT_TABLE, &i, &mut r);
        let mut c = [0f32; 3];
        assert_eq!(
            unsafe {
                ref_eval_float(NS.as_ptr(), 3, 3, flags, FLOAT_TABLE.as_ptr(), i.as_ptr(), c.as_mut_ptr())
            },
            1
        );
        let rb = r.map(f32::to_bits);
        let cb = c.map(f32::to_bits);
        assert_eq!(rb, cb, "flags={flags:#x} in={i:?}");
    }
}

fn diag16() -> impl Iterator<Item = [u16; 3]> {
    (0..0xffffu32).map(|i| [i as u16; 3])
}
fn diag_f() -> impl Iterator<Item = [f32; 3]> {
    (0..0xffffu32).map(|i| [i as f32 / 65535.0f32; 3])
}
fn grid16(step: usize) -> impl Iterator<Item = [u16; 3]> {
    (0..255u16).step_by(step).flat_map(move |r| {
        (0..255u16).step_by(step).flat_map(move |g| (0..255u16).step_by(step).map(move |b| [r, g, b]))
    })
}
fn grid_f(step: usize) -> impl Iterator<Item = [f32; 3]> {
    grid16(step).map(|[r, g, b]| [r as f32 / 255.0f32, g as f32 / 255.0f32, b as f32 / 255.0f32])
}

#[test]
fn diag_tetrahedral16_bit_exact() {
    cmp16(CMS_LERP_FLAGS_16BITS, diag16());
}
#[test]
fn diag_trilinear16_bit_exact() {
    cmp16(CMS_LERP_FLAGS_TRILINEAR, diag16());
}
#[test]
fn diag_float_tetrahedral_bit_exact() {
    cmp_f32(CMS_LERP_FLAGS_FLOAT, diag_f());
}
#[test]
fn diag_float_trilinear_bit_exact() {
    cmp_f32(CMS_LERP_FLAGS_FLOAT | CMS_LERP_FLAGS_TRILINEAR, diag_f());
}
#[test]
fn grid_stride5_bit_exact() {
    cmp16(CMS_LERP_FLAGS_16BITS, grid16(5));
    cmp16(CMS_LERP_FLAGS_TRILINEAR, grid16(5));
    cmp_f32(CMS_LERP_FLAGS_FLOAT, grid_f(5));
    cmp_f32(CMS_LERP_FLAGS_FLOAT | CMS_LERP_FLAGS_TRILINEAR, grid_f(5));
}
#[test]
#[ignore = "exhaustive (255^3 x 4 kernels, per-call C param allocation)"]
fn grid_exhaustive_bit_exact() {
    cmp16(CMS_LERP_FLAGS_16BITS, grid16(1));
    cmp16(CMS_LERP_FLAGS_TRILINEAR, grid16(1));
    cmp_f32(CMS_LERP_FLAGS_FLOAT, grid_f(1));
    cmp_f32(CMS_LERP_FLAGS_FLOAT | CMS_LERP_FLAGS_TRILINEAR, grid_f(1));
}
