//! Differential tests: `lcms_core::pack::from16_float` vs cmspack.c (`Pack{Lab,XYZ}{Double,Float}From16`,
//! `Pack{Double,Float}From16`) via `c/shim_pack.c`. Unit: pack-from16-float-dest. Bit-exact on the return
//! offset and the whole (random pre-filled) output buffer.
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::from16_float::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const u16, *mut u8, u32) -> u32;

extern "C" {
    fn ref_PackLabDoubleFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackLabFloatFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackXYZDoubleFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackXYZFloatFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackDoubleFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackFloatFrom16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
}

const POS: usize = 3;
const BUF: usize = 8320;

fn filled(seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..BUF)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn run(rs: RustPack, cf: CPack, fmt: u32, w: &[u16; MAX_CHANNELS], init: &[u8], stride: u32) {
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

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

fn word(cs: u32, nchan: u32, extra: u32, bytes: u32, fl: [bool; 4]) -> u32 {
    colorspace_sh(cs)
        | channels_sh(nchan)
        | extra_sh(extra)
        | bytes_sh(bytes)
        | planar_sh(fl[0] as u32)
        | doswap_sh(fl[1] as u32)
        | swapfirst_sh(fl[2] as u32)
        | flavor_sh(fl[3] as u32)
        | float_sh(1)
}

fn wvec() -> impl Strategy<Value = Vec<u16>> {
    prop::collection::vec(
        prop_oneof![Just(0u16), Just(0xFFFF), Just(0x8000), Just(0xFF00), any::<u16>()],
        MAX_CHANNELS,
    )
}

fn to_w(v: &[u16]) -> [u16; MAX_CHANNELS] {
    let mut w = [0u16; MAX_CHANNELS];
    w.copy_from_slice(v);
    w
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn generic(nchan in 1u32..=15, extra in 0u32..=2, cs in prop::sample::select(vec![PT_RGB, PT_CMYK, PT_GRAY, PT_ANY, PT_CMY]),
               fl in any::<[bool; 4]>(), dbl in any::<bool>(), v in wvec(),
               seed in any::<u64>(), stride in 0u32..64) {
        let w = to_w(&v);
        let init = filled(seed);
        let fmt = word(cs, nchan, extra, if dbl { 0 } else { 4 }, fl);
        if dbl { run(pack_double_from16, ref_PackDoubleFrom16, fmt, &w, &init, stride) }
        else { run(pack_float_from16, ref_PackFloatFrom16, fmt, &w, &init, stride) }
    }

    #[test]
    fn lab_xyz(extra in 0u32..=3, planar in any::<bool>(), dbl in any::<bool>(), lab in any::<bool>(),
               v in wvec(), seed in any::<u64>(), stride in 0u32..64) {
        let w = to_w(&v);
        let init = filled(seed);
        let fmt = word(if lab { PT_Lab } else { PT_XYZ }, 3, extra, if dbl { 0 } else { 4 }, [planar, false, false, false]);
        match (lab, dbl) {
            (true, true) => run(pack_lab_double_from16, ref_PackLabDoubleFrom16, fmt, &w, &init, stride),
            (true, false) => run(pack_lab_float_from16, ref_PackLabFloatFrom16, fmt, &w, &init, stride),
            (false, true) => run(pack_xyz_double_from16, ref_PackXYZDoubleFrom16, fmt, &w, &init, stride),
            (false, false) => run(pack_xyz_float_from16, ref_PackXYZFloatFrom16, fmt, &w, &init, stride),
        }
    }
}

/// Exhaustive over all 16-bit values on the first channel, for each of the flag combinations (1 channel).
#[test]
#[ignore = "slow exhaustive; nightly"]
fn exhaustive_single_channel() {
    let init = vec![0x5Au8; 64];
    for flags in 0u32..16 {
        let fl = [flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0];
        for cs in [PT_GRAY, PT_CMYK] {
            for dbl in [false, true] {
                let fmt = word(cs, 1, 0, if dbl { 0 } else { 4 }, fl);
                for x in 0..=0xFFFFu32 {
                    let mut w = [0u16; MAX_CHANNELS];
                    w[0] = x as u16;
                    if dbl {
                        run(pack_double_from16, ref_PackDoubleFrom16, fmt, &w, &init, 16)
                    } else {
                        run(pack_float_from16, ref_PackFloatFrom16, fmt, &w, &init, 16)
                    }
                }
            }
        }
    }
}
