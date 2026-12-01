//! Transform to devicelink profile. C: `cmsTransform2DeviceLink` and its statics `FixColorSpaces`,
//! `CreateNamedColorDevicelink`, `cmsAllowedLUT`/`AllowedLUTTypes`, `CheckOne`, `FindCombination`
//! (src/cmsvirt.c). Unit: virt-transform2devicelink.
//!
//! The C `ContextID` is the transform's own context. C `cmsTransform2DeviceLink` has no THR variant. It is
//! `transform_to_device_link` here, with a `_with_clock` form that stamps the creation date from a clock
//! (the plain form leaves the zero date, see DIVERGENCE(io0-profile-struct) in `profile`).
//!
//! The transform is taken by `&mut` because the named-colour path changes the buffer formats of the
//! transform, as C does (`cmsChangeBuffersFormat`), and leaves them changed.
use crate::error::Result;
use crate::format::{bytes_sh, channels_sh, colorspace_sh, float_sh, PixelFormat, TYPE_NAMED_COLOR_INDEX};
use crate::io::Clock;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::named::NamedColorList;
use crate::pcs::spaces::{channels_of_color_space, lcms_color_space};
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, StageSig, TagSig, TagTypeSig, FLAGS_8BITS_DEVICELINK, FLAGS_FORCE_CLUT,
    FLAGS_GUESSDEVICECLASS, FLAGS_NOWHITEONWHITEFIXUP,
};
use crate::tagtypes::TagValue;
use crate::virt::common::{is_pcs, set_text_tags};
use crate::xform::Transform;

/// C: `cmsAllowedLUT`. Which stage sequences a profile of a given version can store.
#[derive(Clone, Copy, Debug)]
pub struct AllowedLut {
    /// C: `IsV4`
    pub is_v4: bool,
    /// C: `RequiredTag`; `None` is `cmsSig0` (any tag).
    pub required_tag: Option<TagSig>,
    /// C: `LutType`
    pub lut_type: TagTypeSig,
    /// C: `MpeTypes[..nTypes]`
    pub mpe_types: &'static [StageSig],
}

const CV: StageSig = StageSig::CURVE_SET;
const MT: StageSig = StageSig::MATRIX;
const CL: StageSig = StageSig::C_LUT;

/// C: `AllowedLUTTypes`
pub const ALLOWED_LUT_TYPES: [AllowedLut; 11] = [
    AllowedLut { is_v4: false, required_tag: None, lut_type: TagTypeSig::LUT16, mpe_types: &[MT, CV, CL, CV] },
    AllowedLut { is_v4: false, required_tag: None, lut_type: TagTypeSig::LUT16, mpe_types: &[CV, CL, CV] },
    AllowedLut { is_v4: false, required_tag: None, lut_type: TagTypeSig::LUT16, mpe_types: &[CV, CL] },
    AllowedLut { is_v4: true, required_tag: None, lut_type: TagTypeSig::LUT_A_TO_B, mpe_types: &[CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::A_TO_B0), lut_type: TagTypeSig::LUT_A_TO_B, mpe_types: &[CV, MT, CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::A_TO_B0), lut_type: TagTypeSig::LUT_A_TO_B, mpe_types: &[CV, CL, CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::A_TO_B0), lut_type: TagTypeSig::LUT_A_TO_B, mpe_types: &[CV, CL, CV, MT, CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::B_TO_A0), lut_type: TagTypeSig::LUT_B_TO_A, mpe_types: &[CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::B_TO_A0), lut_type: TagTypeSig::LUT_B_TO_A, mpe_types: &[CV, MT, CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::B_TO_A0), lut_type: TagTypeSig::LUT_B_TO_A, mpe_types: &[CV, CL, CV] },
    AllowedLut { is_v4: true, required_tag: Some(TagSig::B_TO_A0), lut_type: TagTypeSig::LUT_B_TO_A, mpe_types: &[CV, MT, CV, CL, CV] },
];

/// C: static `CheckOne`. True when the pipeline's stage types equal the table entry's sequence.
pub fn check_one(tab: &AllowedLut, lut: &Pipeline) -> bool {
    let st = lut.stages();
    st.len() == tab.mpe_types.len() && st.iter().zip(tab.mpe_types).all(|(s, t)| s.ty == *t)
}

/// C: static `FindCombination`. First table entry that matches the version, the destination tag and the
/// stage sequence.
pub fn find_combination(lut: &Pipeline, is_v4: bool, destination_tag: TagSig) -> Option<&'static AllowedLut> {
    ALLOWED_LUT_TYPES.iter().find(|tab| {
        tab.is_v4 == is_v4
            && tab.required_tag.map_or(true, |t| t == destination_tag)
            && check_one(tab, lut)
    })
}

/// C: static `FixColorSpaces`. Sets class, colour space and PCS of the devicelink header. Note the swapped
/// colour space/PCS assignment of the output case, as in C.
pub fn fix_color_spaces(p: &mut Profile, color_space: ColorSpaceSig, pcs: ColorSpaceSig, flags: u32) {
    if flags & FLAGS_GUESSDEVICECLASS != 0 {
        if is_pcs(color_space) && is_pcs(pcs) {
            p.set_device_class(ProfileClassSig::ABSTRACT);
            p.set_color_space(color_space);
            p.set_pcs(pcs);
            return;
        }
        if is_pcs(color_space) && !is_pcs(pcs) {
            p.set_device_class(ProfileClassSig::OUTPUT);
            p.set_pcs(color_space);
            p.set_color_space(pcs);
            return;
        }
        if is_pcs(pcs) && !is_pcs(color_space) {
            p.set_device_class(ProfileClassSig::INPUT);
            p.set_color_space(color_space);
            p.set_pcs(pcs);
            return;
        }
    }
    p.set_device_class(ProfileClassSig::LINK);
    p.set_color_space(color_space);
    p.set_pcs(pcs);
}

/// C: static `CreateNamedColorDevicelink`. Runs every named colour through the transform and stores the
/// results as a NamedColor2 profile. Changes the transform's buffer formats (as C does).
fn create_named_color_device_link(x: &mut Transform, mut p: Profile) -> Result<Profile> {
    p.set_device_class(ProfileClassSig::NAMED_COLOR);
    p.set_color_space(x.exit_cs);
    p.set_pcs(ColorSpaceSig::LAB);

    set_text_tags(&mut p, "Named color devicelink")?;

    let original = x.named_color_list().ok_or_else(|| cms_err!(Internal, "no named color list in transform"))?;
    let n_colors = original.count() as usize;
    let mut nc2: NamedColorList = original.dup();
    let out_channels = x.lut.as_ref().map_or(0, |l| l.output_channels());
    nc2.colorant_count = out_channels;

    let exit = x.exit_cs;
    x.change_buffers_format(
        TYPE_NAMED_COLOR_INDEX,
        PixelFormat(
            float_sh(0)
                | colorspace_sh(lcms_color_space(exit) as u32)
                | bytes_sh(2)
                | channels_sh(channels_of_color_space(exit) as u32),
        ),
    )?;

    let nch = (channels_of_color_space(exit).max(0) as usize).min(16);
    for i in 0..n_colors {
        // C passes `&i` (a u32) to a 2-byte index format, so the low 16 bits are read.
        let inp = (i as u16).to_ne_bytes();
        let mut out = [0u8; 32];
        x.apply(&inp, &mut out, 1);
        for j in 0..nch {
            nc2.list[i].device_colorant[j] = u16::from_ne_bytes([out[2 * j], out[2 * j + 1]]);
        }
    }

    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(nc2)))?;
    Ok(p)
}

/// C: `cmsTransform2DeviceLink`. Converts a transform into a devicelink profile of the given ICC `version`.
/// Errors where C returns NULL (no pipeline, no allowed LUT layout, tag write failure).
pub fn transform_to_device_link(x: &mut Transform, version: f64, flags: u32) -> Result<Profile> {
    let p = Profile::placeholder(&x.ctx);
    build(x, p, version, flags)
}

/// As [`transform_to_device_link`], with the creation date taken from `clock`.
pub fn transform_to_device_link_with_clock(
    x: &mut Transform,
    clock: &dyn Clock,
    version: f64,
    flags: u32,
) -> Result<Profile> {
    let p = Profile::placeholder_with_clock(&x.ctx, clock);
    build(x, p, version, flags)
}

fn build(x: &mut Transform, mut p: Profile, version: f64, mut flags: u32) -> Result<Profile> {
    let lut0 = x.lut.as_ref().ok_or_else(|| cms_err!(Internal, "transform has no pipeline"))?;

    // Named colour transforms take their own path. In C the placeholder is made inside; the order of
    // calls is unobservable.
    if lut0.first_stage().map_or(false, |s| s.ty == StageSig::NAMED_COLOR) {
        return create_named_color_device_link(x, p);
    }

    let ctx = x.ctx.clone();
    let mut lut = lut0.dup()?;

    // Lab2/Lab4 issue.
    if x.entry_cs == ColorSpaceSig::LAB && version < 4.0 {
        lut.insert_stage(StageLoc::Begin, Stage::alloc_lab_v2_to_v4_curves(&ctx)?)?;
    }
    if x.exit_cs == ColorSpaceSig::LAB && version < 4.0 {
        flags |= FLAGS_NOWHITEONWHITEFIXUP;
        lut.insert_stage(StageLoc::End, Stage::alloc_lab_v4_to_v2()?)?;
    }

    p.set_version(version);
    fix_color_spaces(&mut p, x.entry_cs, x.exit_cs, flags);

    let chans_in = channels_of_color_space(x.entry_cs);
    let chans_out = channels_of_color_space(x.exit_cs);
    let bits_in = lcms_color_space(x.entry_cs);
    let bits_out = lcms_color_space(x.exit_cs);

    let mut frm_in = PixelFormat(colorspace_sh(bits_in as u32) | channels_sh(chans_in as u32) | bytes_sh(2));
    let mut frm_out = PixelFormat(colorspace_sh(bits_out as u32) | channels_sh(chans_out as u32) | bytes_sh(2));

    let device_class = p.device_class();
    let dest_tag = if device_class == ProfileClassSig::OUTPUT { TagSig::B_TO_A0 } else { TagSig::A_TO_B0 };
    let is_v4 = version >= 4.0;

    let mut allowed = if flags & FLAGS_FORCE_CLUT != 0 { None } else { find_combination(&lut, is_v4, dest_tag) };

    if allowed.is_none() {
        crate::opt::optimize_pipeline(&ctx, &mut lut, x.rendering_intent, &mut frm_in, &mut frm_out, &mut flags);
        allowed = find_combination(&lut, is_v4, dest_tag);
    }

    if allowed.is_none() {
        flags |= FLAGS_FORCE_CLUT;
        crate::opt::optimize_pipeline(&ctx, &mut lut, x.rendering_intent, &mut frm_in, &mut frm_out, &mut flags);

        if lut.first_stage().map_or(false, |s| s.ty != StageSig::CURVE_SET) {
            lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(&ctx, chans_in as u32)?)?;
        }
        if lut.last_stage().map_or(false, |s| s.ty != StageSig::CURVE_SET) {
            lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, chans_out as u32)?)?;
        }
        allowed = find_combination(&lut, is_v4, dest_tag);
    }

    if allowed.is_none() {
        return Err(cms_err!(NotSuitable, "pipeline cannot be stored in a devicelink profile"));
    }

    if flags & FLAGS_8BITS_DEVICELINK != 0 {
        lut.set_save_as_8bits(true);
    }

    set_text_tags(&mut p, "devicelink")?;

    p.write_tag(dest_tag, Some(TagValue::Lut(lut)))?;

    if let Some(ic) = &x.input_colorants {
        if device_class == ProfileClassSig::LINK || device_class == ProfileClassSig::INPUT {
            p.write_tag(TagSig::COLORANT_TABLE, Some(TagValue::NamedColors(ic.clone())))?;
        }
    }
    if let Some(oc) = &x.output_colorants {
        let tag = if device_class == ProfileClassSig::LINK { TagSig::COLORANT_TABLE_OUT } else { TagSig::COLORANT_TABLE };
        p.write_tag(tag, Some(TagValue::NamedColors(oc.clone())))?;
    }

    if device_class == ProfileClassSig::LINK {
        if let Some(seq) = &x.sequence {
            crate::iccio::seq::write_profile_sequence(&mut p, seq)?;
        }
    }

    let wp = if device_class == ProfileClassSig::INPUT { x.entry_wp } else { x.exit_wp };
    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(wp)))?;

    p.set_header_rendering_intent(x.rendering_intent);
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;

    fn pipe(types: &[StageSig]) -> Pipeline {
        let ctx = Context::new();
        let mut l = Pipeline::new(3, 3).unwrap();
        for t in types {
            let s = match *t {
                StageSig::CURVE_SET => Stage::alloc_identity_curves(&ctx, 3).unwrap(),
                StageSig::MATRIX => Stage::alloc_matrix(3, 3, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], None).unwrap(),
                _ => Stage::alloc_clut_16bit(&ctx, 2, 3, 3, None).unwrap(),
            };
            l.insert_stage(StageLoc::End, s).unwrap();
        }
        l
    }

    #[test]
    fn every_row_is_found_for_its_own_version_and_tag() {
        for (n, row) in ALLOWED_LUT_TYPES.iter().enumerate() {
            let l = pipe(row.mpe_types);
            let tag = row.required_tag.unwrap_or(TagSig::A_TO_B0);
            let f = find_combination(&l, row.is_v4, tag).expect("row found");
            // The first matching row wins; rows with the same sequence and version are never shadowed here.
            assert_eq!(f.mpe_types, row.mpe_types, "row {n}");
            assert!(find_combination(&l, !row.is_v4, tag).map_or(true, |o| o.is_v4 != row.is_v4));
        }
    }

    #[test]
    fn required_tag_and_near_misses() {
        let l = pipe(&[CV, MT, CV]);
        assert!(find_combination(&l, true, TagSig::A_TO_B0).is_some());
        assert!(find_combination(&l, true, TagSig::B_TO_A0).is_some());
        assert!(find_combination(&l, true, TagSig::A_TO_B1).is_none());
        assert!(find_combination(&l, false, TagSig::A_TO_B0).is_none());
        assert!(find_combination(&pipe(&[CV, CL, CV, CL]), true, TagSig::A_TO_B0).is_none());
        assert!(find_combination(&pipe(&[CL]), false, TagSig::A_TO_B0).is_none());
        assert!(find_combination(&pipe(&[]), true, TagSig::A_TO_B0).is_none());
        assert!(find_combination(&pipe(&[CV]), true, TagSig::A_TO_B1).is_some());
    }

    #[test]
    fn fix_color_spaces_matrix() {
        let ctx = Context::new();
        let xyz = ColorSpaceSig::XYZ;
        let lab = ColorSpaceSig::LAB;
        let rgb = ColorSpaceSig::RGB;
        let cases = [
            (xyz, lab, ProfileClassSig::ABSTRACT, xyz, lab),
            (lab, rgb, ProfileClassSig::OUTPUT, rgb, lab),
            (rgb, lab, ProfileClassSig::INPUT, rgb, lab),
            (rgb, ColorSpaceSig::CMYK, ProfileClassSig::LINK, rgb, ColorSpaceSig::CMYK),
        ];
        for (cs, pcs, class, ecs, epcs) in cases {
            let mut p = Profile::placeholder(&ctx);
            fix_color_spaces(&mut p, cs, pcs, FLAGS_GUESSDEVICECLASS);
            assert_eq!((p.device_class(), p.color_space(), p.pcs()), (class, ecs, epcs));
            let mut p = Profile::placeholder(&ctx);
            fix_color_spaces(&mut p, cs, pcs, 0);
            assert_eq!((p.device_class(), p.color_space(), p.pcs()), (ProfileClassSig::LINK, cs, pcs));
        }
    }
}
