//! Virtual OkLab profile. C: `cmsCreate_OkLabProfile` (src/cmsvirt.c). Unit: virt-oklab.
//!
//! Experimental: the profile cannot be saved as an ICC file (float pipeline stages). The creation date comes
//! from the `*_with_clock` variant; the clock-less one uses the zero date (see DIVERGENCE(io0-profile-struct)).
//! Error paths: the C code leaks or double-frees on partial failure; Rust RAII cleans up (no behavioural effect).
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::io::Clock;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_RELATIVE_COLORIMETRIC};
use crate::tagtypes::TagValue;

const M_D65_D50: [f64; 9] = [
    1.047886, 0.022919, -0.050216, 0.029582, 0.990484, -0.017079, -0.009252, 0.015073, 0.751678,
];
const M_D50_D65: [f64; 9] = [
    0.955512609517083,
    -0.023073214184645,
    0.063308961782107,
    -0.028324949364887,
    1.009942432477107,
    0.021054814890112,
    0.012328875695483,
    -0.020535835374141,
    1.330713916450354,
];
const M_D65_LMS: [f64; 9] = [
    0.8189330101,
    0.3618667424,
    -0.1288597137,
    0.0329845436,
    0.9293118715,
    0.0361456387,
    0.0482003018,
    0.2643662691,
    0.6338517070,
];
const M_LMS_D65: [f64; 9] = [
    1.227013851103521,
    -0.557799980651822,
    0.281256148966468,
    -0.040580178423281,
    1.112256869616830,
    -0.071676678665601,
    -0.076381284505707,
    -0.421481978418013,
    1.586163220440795,
];
const M_LMSPRIME_OKLAB: [f64; 9] = [
    0.2104542553,
    0.7936177850,
    -0.0040720468,
    1.9779984951,
    -2.4285922050,
    0.4505937099,
    0.0259040371,
    0.7827717662,
    -0.8086757660,
];
const M_OKLAB_LMSPRIME: [f64; 9] = [
    0.999999998450520,
    0.396337792173768,
    0.215803758060759,
    1.000000008881761,
    -0.105561342323656,
    -0.063854174771706,
    1.000000054672411,
    -0.089484182094966,
    -1.291485537864092,
];

fn mat(m: &[f64; 9]) -> Result<Stage> {
    Stage::alloc_matrix(3, 3, m, None)
}

fn build(ctx: &Context, mut p: Profile) -> Result<Profile> {
    let cube_root = ToneCurve::build_gamma(ctx, 1.0 / 3.0)?;
    let cube = ToneCurve::build_gamma(ctx, 3.0)?;
    let roots = [cube_root.clone(), cube_root.clone(), cube_root];
    let cubes = [cube.clone(), cube.clone(), cube];

    let mut a_to_b = Pipeline::new(3, 3)?;
    let mut b_to_a = Pipeline::new(3, 3)?;

    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::COLOR_SPACE);
    p.set_color_space(ColorSpaceSig::COLOR_3);
    p.set_pcs(ColorSpaceSig::XYZ);
    p.set_header_rendering_intent(INTENT_RELATIVE_COLORIMETRIC);

    // Conversion PCS (XYZ/D50) to OkLab
    b_to_a.insert_stage(StageLoc::End, Stage::normalize_to_xyz_float()?)?;
    b_to_a.insert_stage(StageLoc::End, mat(&M_D50_D65)?)?;
    b_to_a.insert_stage(StageLoc::End, mat(&M_D65_LMS)?)?;
    b_to_a.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&roots))?)?;
    b_to_a.insert_stage(StageLoc::End, mat(&M_LMSPRIME_OKLAB)?)?;
    p.write_tag(TagSig::B_TO_A0, Some(TagValue::Lut(b_to_a)))?;

    a_to_b.insert_stage(StageLoc::End, mat(&M_OKLAB_LMSPRIME)?)?;
    a_to_b.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&cubes))?)?;
    a_to_b.insert_stage(StageLoc::End, mat(&M_LMS_D65)?)?;
    a_to_b.insert_stage(StageLoc::End, mat(&M_D65_D50)?)?;
    a_to_b.insert_stage(StageLoc::End, Stage::normalize_from_xyz_float()?)?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(a_to_b)))?;
    Ok(p)
}

/// C: `cmsCreate_OkLabProfile` (src/cmsvirt.c), zero creation date.
pub fn create_oklab_profile(ctx: &Context) -> Result<Profile> {
    build(ctx, Profile::placeholder(ctx))
}

/// C: `cmsCreate_OkLabProfile` (src/cmsvirt.c), creation date from `clock`.
pub fn create_oklab_profile_with_clock(ctx: &Context, clock: &dyn Clock) -> Result<Profile> {
    build(ctx, Profile::placeholder_with_clock(ctx, clock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sig::TagSig;

    #[test]
    fn header_and_tags() {
        let ctx = Context::default();
        let p = create_oklab_profile(&ctx).unwrap();
        assert_eq!(p.version(), 4.4);
        assert_eq!(p.color_space(), ColorSpaceSig::COLOR_3);
        assert_eq!(p.pcs(), ColorSpaceSig::XYZ);
        assert!(p.read_tag(TagSig::A_TO_B0).unwrap().is_some());
        assert!(p.read_tag(TagSig::B_TO_A0).unwrap().is_some());
    }

    #[test]
    fn white_roundtrip() {
        let ctx = Context::default();
        let p = create_oklab_profile(&ctx).unwrap();
        let b = p.read_tag(TagSig::B_TO_A0).unwrap().unwrap();
        let TagValue::Lut(l) = &*b else { panic!() };
        // D50 white (normalized) -> OkLab ~ (L=~1, a~0, b~0)
        let k = 1.0 + 32767.0 / 32768.0;
        let mut o = [0f32; 3];
        l.eval_f32(&[(0.9642 / k) as f32, (1.0 / k) as f32, (0.8249 / k) as f32], &mut o);
        assert!((o[0] - 1.0).abs() < 1e-2 && o[1].abs() < 1e-1 && o[2].abs() < 1e-1, "{:?}", o);
    }
}
