//! Differential tests: `lcms_core::pack::from_float_pcs` vs cmspack.c `Pack{Lab,XYZ}*FromFloat`,
//! `PackEncoded{Bytes,Words}LabV2FromFloat` (via c/shim_pack.c). Unit: pack-lab-xyz-from-float.
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::from_float_pcs::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[f32; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const f32, *mut u8, u32) -> u32;

extern "C" {
    fn ref_PackLabFloatFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackLabDoubleFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackEncodedBytesLabV2FromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackEncodedWordsLabV2FromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackXYZFloatFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackXYZDoubleFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
}

const POS: usize = 3;
const BUF: usize = 512;

fn run(rs: RustPack, cf: CPack, fmt: u32, w: &[f32; MAX_CHANNELS], init: &[u8], stride: u32) {
    let ctx = Context::new();
    let pf = PixelFormat(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut rb = init.to_vec();
    let rr = rs(&info, w, &mut rb, POS, stride);
    let mut cb = init.to_vec();
    let cr = unsafe { cf(fmt, w.as_ptr(), cb.as_mut_ptr().add(POS), stride) } as usize + POS;
    assert_eq!(rr, cr, "return offset, fmt {fmt:#x}");
    assert_bits_eq!(rb, cb);
}

fn f32_val() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => (-0.5f32..1.5f32),
        2 => (-1e6f32..1e6f32),
        1 => prop::sample::select(vec![
            0.0f32, -0.0, 1.0, 0.5, 128.0 / 255.0, 127.0 / 255.0, 1.0 / 255.0, 100.0, 1e-30,
        ]),
    ]
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

macro_rules! prop {
    ($name:ident, $rs:expr, $cf:expr, $bytes:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name(
                e in 0u32..=3, planar in any::<bool>(), ink in any::<bool>(),
                wv in proptest::collection::vec(f32_val(), MAX_CHANNELS),
                init in proptest::collection::vec(any::<u8>(), BUF),
                stride in 0u32..=32,
            ) {
                let mut w = [0f32; MAX_CHANNELS];
                w.copy_from_slice(&wv);
                let cs = if ink { PT_XYZ } else { PT_Lab };
                let fmt = colorspace_sh(cs) | channels_sh(3) | extra_sh(e) | bytes_sh($bytes) | planar_sh(planar as u32);
                run($rs, $cf, fmt, &w, &init, stride);
            }
        }
    };
}

prop!(lab_float, pack_lab_float_from_float, ref_PackLabFloatFromFloat, 4);
prop!(lab_double, pack_lab_double_from_float, ref_PackLabDoubleFromFloat, 0);
prop!(encoded_bytes, pack_encoded_bytes_lab_v2_from_float, ref_PackEncodedBytesLabV2FromFloat, 1);
prop!(encoded_words, pack_encoded_words_lab_v2_from_float, ref_PackEncodedWordsLabV2FromFloat, 2);
prop!(xyz_float, pack_xyz_float_from_float, ref_PackXYZFloatFromFloat, 4);
prop!(xyz_double, pack_xyz_double_from_float, ref_PackXYZDoubleFromFloat, 0);

/// Sweep the L channel over every k/65535 neighbourhood for the encoded packers.
#[test]
fn encoded_sweep() {
    let init = vec![0u8; 32];
    let fb = colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(1);
    let fw = colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(2);
    for k in 0..=65535u32 {
        let base = k as f32 / 65535.0;
        for d in [-1i32, 0, 1] {
            let v = f32::from_bits((base.to_bits() as i32 + d) as u32);
            let w = [v, v, 1.0 - v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            run(pack_encoded_bytes_lab_v2_from_float, ref_PackEncodedBytesLabV2FromFloat, fb, &w, &init, 0);
            run(pack_encoded_words_lab_v2_from_float, ref_PackEncodedWordsLabV2FromFloat, fw, &w, &init, 0);
        }
    }
}
