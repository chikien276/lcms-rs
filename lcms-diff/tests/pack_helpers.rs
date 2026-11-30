//! Differential tests: `lcms_core::pack::helpers` vs the C reference (cmspack.c file-local helpers, exported
//! through `c/shim_pack.c`, and the `T_*` accessors through `c/shim_types.c`).
//! Unit: pack-helpers. Exhaustive on the 8-bit and 16-bit domains, proptest (1e5 cases) on format words.
use lcms_core::format::{PT_LabV2, PixelFormat, PT_CMY, PT_CMYK, PT_MCH15, PT_MCH4, PT_MCH5, PT_RGB};
use lcms_core::pack::helpers::*;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    fn ref_CHANGE_ENDIAN(w: u16) -> u16;
    fn ref_REVERSE_FLAVOR_8(x: u8) -> u8;
    fn ref_REVERSE_FLAVOR_16(x: u16) -> u16;
    fn ref_FomLabV2ToLabV4(x: u16) -> u16;
    fn ref_FomLabV4ToLabV2(x: u16) -> u16;
    fn ref_IsInkSpace(t: u32) -> i32;
    fn ref_PixelSize(f: u32) -> u32;
    fn ref_ExtraFirst(f: u32) -> u32;
    fn ref_T_CHANNELS(x: u32) -> u32;
    fn ref_T_EXTRA(x: u32) -> u32;
    fn ref_T_BYTES(x: u32) -> u32;
    fn ref_T_COLORSPACE(x: u32) -> u32;
    fn ref_T_PLANAR(x: u32) -> u32;
    fn ref_T_DOSWAP(x: u32) -> u32;
    fn ref_T_SWAPFIRST(x: u32) -> u32;
    fn ref_T_FLAVOR(x: u32) -> u32;
    fn ref_T_ENDIAN16(x: u32) -> u32;
    fn ref_T_PREMUL(x: u32) -> u32;
    fn ref_T_FLOAT(x: u32) -> u32;
}

const CASES: u32 = 100_000;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() }
}

/// Arbitrary format words, plus words biased to the colour-space and byte fields the helpers read.
fn any_format_word() -> impl Strategy<Value = u32> {
    prop_oneof![
        any::<u32>(),
        (0u32..32, 0u32..16, 0u32..8, any::<u32>()).prop_map(|(cs, ch, b, rest)| {
            // Keep the other fields random, overwrite colour space, channels and bytes.
            (rest & !((31 << 16) | (15 << 3) | 7)) | (cs << 16) | (ch << 3) | b
        }),
    ]
}

#[test]
fn change_endian_exhaustive() {
    let rust: Vec<u16> = (0..=u16::MAX).map(change_endian).collect();
    let c: Vec<u16> = (0..=u16::MAX).map(|w| unsafe { ref_CHANGE_ENDIAN(w) }).collect();
    assert_bits_eq!(rust, c);
}

#[test]
fn reverse_flavor_8_exhaustive() {
    let rust: Vec<u8> = (0..=u8::MAX).map(reverse_flavor_8).collect();
    let c: Vec<u8> = (0..=u8::MAX).map(|x| unsafe { ref_REVERSE_FLAVOR_8(x) }).collect();
    assert_bits_eq!(rust, c);
}

#[test]
fn reverse_flavor_16_exhaustive() {
    let rust: Vec<u16> = (0..=u16::MAX).map(reverse_flavor_16).collect();
    let c: Vec<u16> = (0..=u16::MAX).map(|x| unsafe { ref_REVERSE_FLAVOR_16(x) }).collect();
    assert_bits_eq!(rust, c);
}

#[test]
fn fom_lab_v2_to_lab_v4_exhaustive() {
    let rust: Vec<u16> = (0..=u16::MAX).map(fom_lab_v2_to_lab_v4).collect();
    let c: Vec<u16> = (0..=u16::MAX).map(|x| unsafe { ref_FomLabV2ToLabV4(x) }).collect();
    assert_bits_eq!(rust, c);
}

#[test]
fn fom_lab_v4_to_lab_v2_exhaustive() {
    let rust: Vec<u16> = (0..=u16::MAX).map(fom_lab_v4_to_lab_v2).collect();
    let c: Vec<u16> = (0..=u16::MAX).map(|x| unsafe { ref_FomLabV4ToLabV2(x) }).collect();
    assert_bits_eq!(rust, c);
}

#[test]
fn is_ink_space_colorspace_exhaustive() {
    // Every 5-bit colour space, under several channel/byte/flag contexts.
    for cs in 0u32..32 {
        for ctx in [0u32, 0xFFFF_FFFF, 0x0000_0007 | (3 << 3), 1 << 23, 1 << 22] {
            let fmt = (ctx & !(31 << 16)) | (cs << 16);
            let c = unsafe { ref_IsInkSpace(fmt) } != 0;
            assert_eq!(is_ink_space(PixelFormat(fmt)), c, "cs={cs} fmt={fmt:#x}");
        }
    }
    for cs in [PT_CMY, PT_CMYK, PT_MCH4, PT_MCH5, PT_MCH15, PT_LabV2, PT_RGB] {
        let fmt = cs << 16;
        assert_eq!(is_ink_space(PixelFormat(fmt)), unsafe { ref_IsInkSpace(fmt) } != 0);
    }
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn is_ink_space_matches_c(f in any_format_word()) {
        let c = unsafe { ref_IsInkSpace(f) } != 0;
        prop_assert_eq!(is_ink_space(PixelFormat(f)), c);
    }

    #[test]
    fn pixel_size_matches_c(f in any_format_word()) {
        let c = unsafe { ref_PixelSize(f) };
        prop_assert_eq!(pixel_size(PixelFormat(f)), c);
        prop_assert_eq!(FormatInfo::decode(PixelFormat(f)).pixel_size(), c);
    }

    #[test]
    fn extra_first_matches_c(f in any_format_word()) {
        let c = unsafe { ref_ExtraFirst(f) } != 0;
        prop_assert_eq!(FormatInfo::decode(PixelFormat(f)).extra_first(), c);
    }

    #[test]
    fn format_info_fields_match_c_accessors(f in any_format_word()) {
        let fi = FormatInfo::decode(PixelFormat(f));
        unsafe {
            prop_assert_eq!(fi.nchan, ref_T_CHANNELS(f));
            prop_assert_eq!(fi.extra, ref_T_EXTRA(f));
            prop_assert_eq!(fi.bytes, ref_T_BYTES(f));
            prop_assert_eq!(fi.colorspace, ref_T_COLORSPACE(f));
            prop_assert_eq!(fi.planar, ref_T_PLANAR(f) != 0);
            prop_assert_eq!(fi.do_swap, ref_T_DOSWAP(f) != 0);
            prop_assert_eq!(fi.swap_first, ref_T_SWAPFIRST(f) != 0);
            prop_assert_eq!(fi.flavor, ref_T_FLAVOR(f) != 0);
            prop_assert_eq!(fi.endian16, ref_T_ENDIAN16(f) != 0);
            prop_assert_eq!(fi.premul, ref_T_PREMUL(f) != 0);
            prop_assert_eq!(fi.float, ref_T_FLOAT(f) != 0);
        }
        prop_assert_eq!(fi.is_ink(), is_ink_space(PixelFormat(f)));
        prop_assert_eq!(fi.raw.0, f);
    }
}
