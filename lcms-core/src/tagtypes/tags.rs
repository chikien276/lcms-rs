//! Tag registry (PLAN 3.8). Unit: types-tag-registry.
//!
//! C: src/cmstypes.c, `SupportedTags` (the built-in table), `DupTagList`, `_cmsAllocTagPluginChunk`,
//! `_cmsRegisterTagPlugin`, `_cmsGetTagDescriptor` and `_cmsAvoidTypeCheckOnTags`.
//!
//! The built-in table is immutable data. Plug-in descriptors live in [`Context`] (newest first) and are searched
//! before the built-ins, so a plug-in shadows a built-in with the same signature. Context duplication is `Clone`
//! of the plug-in list, which keeps the order as C's `DupTagList` does.
use super::scalars::decide_xyz;
use super::{TagDescriptor, TagValue};
use crate::context::{Context, Plugin};
use crate::error::Result;
use crate::sig::{TagSig, TagTypeSig};
use alloc::borrow::Cow;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// C: `cmsCorbisBrokenXYZtype` (src/cmstypes.c). Not in `sig.rs`; only the tag registry uses it.
pub const CORBIS_BROKEN_XYZ_TYPE: TagTypeSig = TagTypeSig(0x17A505B8);
/// C: `cmsMonacoBrokenCurveType` (src/cmstypes.c). Not in `sig.rs`; only the tag registry uses it.
pub const MONACO_BROKEN_CURVE_TYPE: TagTypeSig = TagTypeSig(0x9478ee00);

pub use super::lut_common::{decide_lut_type_a2b, decide_lut_type_b2a};

/// C: `SupportedTags` (src/cmstypes.c, 66 descriptors, in C table order). `get_tag_descriptor` returns the
/// first match, so the order matters if a signature ever appears twice.
pub static SUPPORTED_TAGS: [(TagSig, TagDescriptor); 66] = [
    (
        TagSig::A_TO_B0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_A_TO_B, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_a2b),
        },
    ),
    (
        TagSig::A_TO_B1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_A_TO_B, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_a2b),
        },
    ),
    (
        TagSig::A_TO_B2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_A_TO_B, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_a2b),
        },
    ),
    (
        TagSig::B_TO_A0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::B_TO_A1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::B_TO_A2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::RED_COLORANT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]),
            decide_type: Some(super::scalars::decide_xyz),
        },
    ),
    (
        TagSig::GREEN_COLORANT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]),
            decide_type: Some(super::scalars::decide_xyz),
        },
    ),
    (
        TagSig::BLUE_COLORANT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]),
            decide_type: Some(super::scalars::decide_xyz),
        },
    ),
    (
        TagSig::RED_TRC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::CURVE,
                TagTypeSig::PARAMETRIC_CURVE,
                MONACO_BROKEN_CURVE_TYPE,
            ]),
            decide_type: Some(super::curves::decide_curve_type),
        },
    ),
    (
        TagSig::GREEN_TRC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::CURVE,
                TagTypeSig::PARAMETRIC_CURVE,
                MONACO_BROKEN_CURVE_TYPE,
            ]),
            decide_type: Some(super::curves::decide_curve_type),
        },
    ),
    (
        TagSig::BLUE_TRC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::CURVE,
                TagTypeSig::PARAMETRIC_CURVE,
                MONACO_BROKEN_CURVE_TYPE,
            ]),
            decide_type: Some(super::curves::decide_curve_type),
        },
    ),
    (
        TagSig::CALIBRATION_DATE_TIME,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATE_TIME]),
            decide_type: None,
        },
    ),
    (
        TagSig::CHAR_TARGET,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::TEXT]),
            decide_type: None,
        },
    ),
    (
        TagSig::CHROMATIC_ADAPTATION,
        TagDescriptor {
            elem_count: 9,
            supported_types: Cow::Borrowed(&[TagTypeSig::S15_FIXED16_ARRAY]),
            decide_type: None,
        },
    ),
    (
        TagSig::CHROMATICITY,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::CHROMATICITY]),
            decide_type: None,
        },
    ),
    (
        TagSig::COLORANT_ORDER,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::COLORANT_ORDER]),
            decide_type: None,
        },
    ),
    (
        TagSig::COLORANT_TABLE,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::COLORANT_TABLE]),
            decide_type: None,
        },
    ),
    (
        TagSig::COLORANT_TABLE_OUT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::COLORANT_TABLE]),
            decide_type: None,
        },
    ),
    (
        TagSig::COPYRIGHT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::TEXT,
                TagTypeSig::MULTI_LOCALIZED_UNICODE,
                TagTypeSig::TEXT_DESCRIPTION,
            ]),
            decide_type: Some(super::text::decide_text_type),
        },
    ),
    (
        TagSig::DATE_TIME,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATE_TIME]),
            decide_type: None,
        },
    ),
    (
        TagSig::DEVICE_MFG_DESC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::TEXT_DESCRIPTION,
                TagTypeSig::MULTI_LOCALIZED_UNICODE,
                TagTypeSig::TEXT,
            ]),
            decide_type: Some(super::text::decide_text_desc_type),
        },
    ),
    (
        TagSig::DEVICE_MODEL_DESC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::TEXT_DESCRIPTION,
                TagTypeSig::MULTI_LOCALIZED_UNICODE,
                TagTypeSig::TEXT,
            ]),
            decide_type: Some(super::text::decide_text_desc_type),
        },
    ),
    (
        TagSig::GAMUT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::GRAY_TRC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::CURVE, TagTypeSig::PARAMETRIC_CURVE]),
            decide_type: Some(super::curves::decide_curve_type),
        },
    ),
    (
        TagSig::LUMINANCE,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ]),
            decide_type: None,
        },
    ),
    (
        TagSig::MEDIA_BLACK_POINT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]),
            decide_type: None,
        },
    ),
    (
        TagSig::MEDIA_WHITE_POINT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]),
            decide_type: None,
        },
    ),
    (
        TagSig::NAMED_COLOR2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::NAMED_COLOR2]),
            decide_type: None,
        },
    ),
    (
        TagSig::PREVIEW0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::PREVIEW1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::PREVIEW2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::LUT16, TagTypeSig::LUT_B_TO_A, TagTypeSig::LUT8]),
            decide_type: Some(decide_lut_type_b2a),
        },
    ),
    (
        TagSig::PROFILE_DESCRIPTION,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::TEXT_DESCRIPTION,
                TagTypeSig::MULTI_LOCALIZED_UNICODE,
                TagTypeSig::TEXT,
            ]),
            decide_type: Some(super::text::decide_text_desc_type),
        },
    ),
    (
        TagSig::PROFILE_SEQUENCE_DESC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::PROFILE_SEQUENCE_DESC]),
            decide_type: None,
        },
    ),
    (
        TagSig::TECHNOLOGY,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::SIGNATURE]),
            decide_type: None,
        },
    ),
    (
        TagSig::COLORIMETRIC_INTENT_IMAGE_STATE,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::SIGNATURE]),
            decide_type: None,
        },
    ),
    (
        TagSig::PERCEPTUAL_RENDERING_INTENT_GAMUT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::SIGNATURE]),
            decide_type: None,
        },
    ),
    (
        TagSig::SATURATION_RENDERING_INTENT_GAMUT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::SIGNATURE]),
            decide_type: None,
        },
    ),
    (
        TagSig::MEASUREMENT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MEASUREMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_CRD0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_CRD1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_CRD2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_CRD3,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_CSA,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::PS2_RENDERING_INTENT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DATA]),
            decide_type: None,
        },
    ),
    (
        TagSig::VIEWING_COND_DESC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[
                TagTypeSig::TEXT_DESCRIPTION,
                TagTypeSig::MULTI_LOCALIZED_UNICODE,
                TagTypeSig::TEXT,
            ]),
            decide_type: Some(super::text::decide_text_desc_type),
        },
    ),
    (
        TagSig::UCR_BG,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::UCR_BG]),
            decide_type: None,
        },
    ),
    (
        TagSig::CRD_INFO,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::CRD_INFO]),
            decide_type: None,
        },
    ),
    (
        TagSig::D_TO_B0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::D_TO_B1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::D_TO_B2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::D_TO_B3,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::B_TO_D0,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::B_TO_D1,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::B_TO_D2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::B_TO_D3,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_PROCESS_ELEMENT]),
            decide_type: None,
        },
    ),
    (
        TagSig::SCREENING_DESC,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::TEXT_DESCRIPTION]),
            decide_type: None,
        },
    ),
    (
        TagSig::VIEWING_CONDITIONS,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::VIEWING_CONDITIONS]),
            decide_type: None,
        },
    ),
    (
        TagSig::SCREENING,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::SCREENING]),
            decide_type: None,
        },
    ),
    (
        TagSig::VCGT,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::VCGT]),
            decide_type: None,
        },
    ),
    (
        TagSig::META,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::DICT]),
            decide_type: None,
        },
    ),
    (
        TagSig::PROFILE_SEQUENCE_ID,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::PROFILE_SEQUENCE_ID]),
            decide_type: None,
        },
    ),
    (
        TagSig::PROFILE_DESCRIPTION_ML,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MULTI_LOCALIZED_UNICODE]),
            decide_type: None,
        },
    ),
    (
        TagSig::CICP,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::CICP]),
            decide_type: None,
        },
    ),
    (
        TagSig::ARGYLL_ARTS,
        TagDescriptor {
            elem_count: 9,
            supported_types: Cow::Borrowed(&[TagTypeSig::S15_FIXED16_ARRAY]),
            decide_type: None,
        },
    ),
    (
        TagSig::MHC2,
        TagDescriptor {
            elem_count: 1,
            supported_types: Cow::Borrowed(&[TagTypeSig::MHC2]),
            decide_type: None,
        },
    ),
];

/// C: `_cmsGetTagDescriptor` (src/cmstypes.c). Plug-ins first (newest first), then the built-in table.
/// Exact signature match only, as in C: a plug-in registered with signature 0 is found by a lookup of 0.
pub fn get_tag_descriptor(ctx: &Context, sig: TagSig) -> Option<&TagDescriptor> {
    ctx.tag_plugins()
        .iter()
        .find(|(s, _)| *s == sig)
        .map(|(_, d)| d)
        .or_else(|| SUPPORTED_TAGS.iter().find(|(s, _)| *s == sig).map(|(_, d)| d))
}

/// C: `_cmsAvoidTypeCheckOnTags` (src/cmstypes.c). True when a plug-in tag is registered with signature 0,
/// which is the wildcard that tells the tag writer to skip the type check. Only plug-ins are looked at.
pub fn avoid_type_check_on_tags(ctx: &Context) -> bool {
    ctx.tag_plugins().iter().any(|(s, _)| *s == TagSig(0))
}

/// C: `_cmsRegisterTagPlugin` (src/cmstypes.c). `Some` prepends the descriptor to the plug-in list, so the newest
/// registration wins (through [`Context::register`]). `None` clears the plug-in list only, and the built-in
/// table stays in effect (C: `TagPluginChunk->Tag = NULL`).
pub fn register_tag_plugin(ctx: &mut Context, data: Option<(TagSig, TagDescriptor)>) -> Result<()> {
    match data {
        Some((sig, desc)) => ctx.register(Plugin::Tag { sig, desc }),
        None => {
            Arc::make_mut(&mut ctx.0).tags.clear();
            Ok(())
        }
    }
}

/// C: `DupTagList` (src/cmstypes.c). Copies the plug-in list in order. `Context::clone` does the same copy.
pub fn dup_tag_list(src: &[(TagSig, TagDescriptor)]) -> Vec<(TagSig, TagDescriptor)> {
    src.to_vec()
}

/// C: `_cmsAllocTagPluginChunk` (src/cmstypes.c). With a source context the plug-in list is duplicated, otherwise
/// the list starts empty.
pub fn alloc_tag_plugin_chunk(src: Option<&Context>) -> Vec<(TagSig, TagDescriptor)> {
    match src {
        Some(c) => dup_tag_list(c.tag_plugins()),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagtypes::curves::decide_curve_type;
    use crate::tagtypes::text::{decide_text_desc_type, decide_text_type};
    use alloc::vec;

    fn elem_and_types(d: &TagDescriptor) -> (u32, Vec<TagTypeSig>) {
        (d.elem_count, d.supported_types.to_vec())
    }

    #[test]
    fn table_has_66_unique_entries_ending_with_mhc2() {
        assert_eq!(SUPPORTED_TAGS.len(), 66);
        for (i, (s, _)) in SUPPORTED_TAGS.iter().enumerate() {
            assert!(SUPPORTED_TAGS[..i].iter().all(|(t, _)| t != s), "duplicate signature at {i}");
        }
        let (last_sig, last) = &SUPPORTED_TAGS[65];
        assert_eq!(*last_sig, TagSig::MHC2);
        assert_eq!(elem_and_types(last), (1, vec![TagTypeSig::MHC2]));
        assert!(last.decide_type.is_none());
    }

    #[test]
    fn spot_check_rows() {
        let ctx = Context::new();
        // A2B: LUT16 is first (default write type), decide present.
        let a2b = get_tag_descriptor(&ctx, TagSig::A_TO_B0).unwrap();
        assert_eq!(elem_and_types(a2b).1, vec![TagTypeSig::LUT16, TagTypeSig::LUT_A_TO_B, TagTypeSig::LUT8]);
        assert!(a2b.decide_type.is_some());
        // Chromatic adaptation: 9 elements, s15Fixed16 array only.
        let ca = get_tag_descriptor(&ctx, TagSig::CHROMATIC_ADAPTATION).unwrap();
        assert_eq!(elem_and_types(ca), (9, vec![TagTypeSig::S15_FIXED16_ARRAY]));
        assert!(ca.decide_type.is_none());
        // Argyll arts: 9 elements.
        assert_eq!(get_tag_descriptor(&ctx, TagSig::ARGYLL_ARTS).unwrap().elem_count, 9);
        // Gray TRC: two types only, no Monaco broken curve.
        let gray = get_tag_descriptor(&ctx, TagSig::GRAY_TRC).unwrap();
        assert_eq!(elem_and_types(gray).1, vec![TagTypeSig::CURVE, TagTypeSig::PARAMETRIC_CURVE]);
        // Red TRC: Monaco broken curve is third.
        let red = get_tag_descriptor(&ctx, TagSig::RED_TRC).unwrap();
        assert_eq!(elem_and_types(red).1[2], MONACO_BROKEN_CURVE_TYPE);
        // Media white point: Corbis XYZ, no decide function.
        let wp = get_tag_descriptor(&ctx, TagSig::MEDIA_WHITE_POINT).unwrap();
        assert_eq!(elem_and_types(wp).1, vec![TagTypeSig::XYZ, CORBIS_BROKEN_XYZ_TYPE]);
        assert!(wp.decide_type.is_none());
        // Decide functions are the owners' functions.
        let red_col = get_tag_descriptor(&ctx, TagSig::RED_COLORANT).unwrap();
        assert!(red_col.decide_type.unwrap() as usize == decide_xyz as *const () as usize);
        let trc = get_tag_descriptor(&ctx, TagSig::GRAY_TRC).unwrap();
        assert!(trc.decide_type.unwrap() as usize == decide_curve_type as *const () as usize);
        let copy = get_tag_descriptor(&ctx, TagSig::COPYRIGHT).unwrap();
        assert!(copy.decide_type.unwrap() as usize == decide_text_type as *const () as usize);
        let desc = get_tag_descriptor(&ctx, TagSig::PROFILE_DESCRIPTION).unwrap();
        assert!(desc.decide_type.unwrap() as usize == decide_text_desc_type as *const () as usize);
    }

    #[test]
    fn unknown_lookups_miss() {
        let ctx = Context::new();
        assert!(get_tag_descriptor(&ctx, TagSig(0)).is_none());
        assert!(get_tag_descriptor(&ctx, TagSig(0xDEAD_BEEF)).is_none());
        assert!(!avoid_type_check_on_tags(&ctx));
    }

    fn plain(types: &[TagTypeSig]) -> TagDescriptor {
        TagDescriptor { elem_count: 1, supported_types: Cow::Owned(types.to_vec()), decide_type: None }
    }

    #[test]
    fn plugin_shadows_builtin_and_newest_wins() {
        let mut ctx = Context::new();
        register_tag_plugin(&mut ctx, Some((TagSig::RED_TRC, plain(&[TagTypeSig::DATA])))).unwrap();
        assert_eq!(
            elem_and_types(get_tag_descriptor(&ctx, TagSig::RED_TRC).unwrap()).1,
            vec![TagTypeSig::DATA]
        );
        register_tag_plugin(&mut ctx, Some((TagSig::RED_TRC, plain(&[TagTypeSig::TEXT])))).unwrap();
        assert_eq!(
            elem_and_types(get_tag_descriptor(&ctx, TagSig::RED_TRC).unwrap()).1,
            vec![TagTypeSig::TEXT]
        );
        // Other built-ins are not touched.
        assert!(get_tag_descriptor(&ctx, TagSig::GREEN_TRC).unwrap().decide_type.is_some());
    }

    #[test]
    fn none_clears_plugins_and_keeps_builtins() {
        let mut ctx = Context::new();
        register_tag_plugin(&mut ctx, Some((TagSig(0x7A7A7A7A), plain(&[TagTypeSig::DATA])))).unwrap();
        assert!(get_tag_descriptor(&ctx, TagSig(0x7A7A7A7A)).is_some());
        register_tag_plugin(&mut ctx, None).unwrap();
        assert!(get_tag_descriptor(&ctx, TagSig(0x7A7A7A7A)).is_none());
        assert_eq!(get_tag_descriptor(&ctx, TagSig::RED_TRC).unwrap().supported_types.len(), 3);
    }

    #[test]
    fn wildcard_plugin_sets_avoid_flag() {
        let mut ctx = Context::new();
        register_tag_plugin(&mut ctx, Some((TagSig(0x7A7A7A7A), plain(&[TagTypeSig::DATA])))).unwrap();
        assert!(!avoid_type_check_on_tags(&ctx));
        register_tag_plugin(&mut ctx, Some((TagSig(0), plain(&[])))).unwrap();
        assert!(avoid_type_check_on_tags(&ctx));
        // Exact match, as in C: a lookup of signature 0 finds the wildcard plug-in.
        assert!(get_tag_descriptor(&ctx, TagSig(0)).is_some());
        register_tag_plugin(&mut ctx, None).unwrap();
        assert!(!avoid_type_check_on_tags(&ctx));
    }

    #[test]
    fn alloc_and_dup_keep_order() {
        let mut ctx = Context::new();
        register_tag_plugin(&mut ctx, Some((TagSig(0x41414141), plain(&[TagTypeSig::DATA])))).unwrap();
        register_tag_plugin(&mut ctx, Some((TagSig(0x42424242), plain(&[TagTypeSig::TEXT])))).unwrap();
        let list = alloc_tag_plugin_chunk(Some(&ctx));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, TagSig(0x42424242));
        assert_eq!(list[1].0, TagSig(0x41414141));
        assert!(alloc_tag_plugin_chunk(None).is_empty());
        // Context clone keeps the same lookups.
        let dup = ctx.clone();
        assert_eq!(
            get_tag_descriptor(&dup, TagSig(0x42424242)).unwrap().supported_types.to_vec(),
            vec![TagTypeSig::TEXT]
        );
    }
}
