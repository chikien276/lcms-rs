//! Color Space Array (CSA) generation of `cmsps2.c` (unit `ps2-csa`).
//!
//! The C functions write to a `cmsIOHANDLER`; here they write to a [`PsWriter`]. C returns `UsedSpace` from
//! `GenerateCSA`; the caller of [`generate_csa`] reads the used space from the IO handler it wrapped.

use super::clut::{emit_1_gamma, emit_cie_based_def, emit_n_gamma};
use super::emit::{emit_cie_based_a, emit_cie_based_abc, emit_ps_escaped, PsWriter};
use crate::cfmt::{format_f64, Spec};
use crate::error::{signal_error, ErrorCode, Result};
use crate::fixed::{quick_saturate_word, MAX_ENCODEABLE_XYZ};
use crate::format::{TYPE_GRAY_8, TYPE_Lab_16, TYPE_Lab_DBL, TYPE_NAMED_COLOR_INDEX, TYPE_XYZ_DBL};
use crate::gamma::ToneCurve;
use crate::lut::{Stage, StageData};
use crate::opt::optimize_pipeline;
use crate::pack::registry::formatter_for_colorspace_of_profile;
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, StageSig, FLAGS_FORCE_CLUT, FLAGS_NOOPTIMIZE, INTENT_RELATIVE_COLORIMETRIC,
};
use crate::iccio::luts::read_input_lut;
use crate::samp::detect::detect_black_point;
use crate::types::CieXyz;
use crate::virt::simple::{create_lab4_profile, create_xyz_profile};
use crate::xform::Transform;
use alloc::vec::Vec;

/// C: `ExtractGray2Y` (src/cmsps2.c). A 256-entry curve of the Y of each gray level of `profile`, built by an
/// unoptimised Gray8 to XYZ transform. As in C, a failed transform leaves the all-zero table.
pub fn extract_gray2y(profile: &Profile, intent: u32) -> Result<ToneCurve> {
    let ctx = profile.context();
    let mut table = alloc::vec![0u16; 256];
    let h_xyz = create_xyz_profile(ctx);
    let xform = match &h_xyz {
        Ok(x) => Transform::new(ctx, profile, TYPE_GRAY_8, Some(x), TYPE_XYZ_DBL, intent, FLAGS_NOOPTIMIZE).ok(),
        Err(_) => None,
    };
    if let Some(xform) = xform {
        for (i, t) in table.iter_mut().enumerate() {
            let gray = [i as u8];
            let mut out = [0u8; 24];
            xform.apply(&gray, &mut out, 1);
            let y = f64::from_ne_bytes([out[8], out[9], out[10], out[11], out[12], out[13], out[14], out[15]]);
            *t = quick_saturate_word(y * 65535.0);
        }
    }
    ToneCurve::build_tabulated16(ctx, &table)
}

/// C: `WriteInputLUT` (src/cmsps2.c). Profile to Lab4 device link, dumped as a gray (`/CIEBasedA`) or
/// 3/4 channel (`/CIEBasedDEF`, `/CIEBasedDEFG`) CSA.
pub fn write_input_lut(w: &mut PsWriter<'_>, profile: &Profile, intent: u32, flags: u32) -> Result<()> {
    let ctx = profile.context();
    let mut input_format = formatter_for_colorspace_of_profile(profile, 2, false);
    let n_channels = input_format.channels();

    let (_, black_point) = detect_black_point(profile, intent, 0);

    let h_lab = create_lab4_profile(ctx, None)?;
    let xform = Transform::new_multiprofile(ctx, &[profile, &h_lab], input_format, TYPE_Lab_DBL, intent, 0);
    let xform = match xform {
        Ok(x) => x,
        Err(_) => {
            return Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "Cannot create transform Profile -> Lab"));
        }
    };

    match n_channels {
        1 => {
            let gray2y = extract_gray2y(profile, intent)?;
            emit_cie_based_a(w, |w| emit_1_gamma(w, Some(&gray2y)), &black_point);
        }
        3 | 4 => {
            let mut out_frm = TYPE_Lab_16;
            let src = xform.pipeline().ok_or_else(|| crate::cms_err!(Internal, "transform has no pipeline"))?;
            let mut device_link = src.dup()?;
            let mut flags = flags | FLAGS_FORCE_CLUT;
            // The result is ignored, as in C.
            let _ = optimize_pipeline(ctx, &mut device_link, intent, &mut input_format, &mut out_frm, &mut flags);
            emit_cie_based_def(w, &device_link, intent, &black_point)?;
        }
        n => {
            return Err(signal_error(
                ctx,
                ErrorCode::ColorspaceCheck,
                &alloc::format!("Only 3, 4 channels are supported for CSA. This profile has {} channels.", n),
            ));
        }
    }
    Ok(())
}

/// C: `GetPtrToMatrix` (src/cmsps2.c). The coefficients of a matrix stage, `None` for other stages.
pub fn get_ptr_to_matrix(mpe: &Stage) -> Option<&[f64]> {
    match mpe.data() {
        StageData::Matrix { coeffs, .. } => Some(coeffs.as_slice()),
        _ => None,
    }
}

/// C: `WriteInputMatrixShaper` (src/cmsps2.c). Gray or RGB matrix-shaper CSA.
pub fn write_input_matrix_shaper(
    w: &mut PsWriter<'_>,
    profile: &Profile,
    matrix: &Stage,
    shaper: &Stage,
) -> Result<()> {
    let ctx = profile.context();
    let space = profile.color_space();
    let (_, black_point) = detect_black_point(profile, INTENT_RELATIVE_COLORIMETRIC, 0);
    let curves = shaper.curve_set().ok_or_else(|| crate::cms_err!(Internal, "shaper stage is not a curve set"))?;

    if space == ColorSpaceSig::GRAY {
        let c = curves.first().ok_or_else(|| crate::cms_err!(Internal, "empty curve set"))?;
        emit_cie_based_a(w, |w| emit_1_gamma(w, Some(c)), &black_point);
        Ok(())
    } else if space == ColorSpaceSig::RGB {
        let src = get_ptr_to_matrix(matrix).filter(|m| m.len() >= 9);
        let src = src.ok_or_else(|| crate::cms_err!(Internal, "matrix stage is not 3x3"))?;
        let mut mat = [0f64; 9];
        for (d, s) in mat.iter_mut().zip(src.iter()) {
            *d = *s * MAX_ENCODEABLE_XYZ;
        }
        emit_cie_based_abc(w, &mat, |w| emit_n_gamma(w, curves), &black_point);
        Ok(())
    } else {
        Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "Profile is not suitable for CSA. Unsupported colorspace."))
    }
}

/// C: `WriteNamedColorCSA` (src/cmsps2.c). The HP named colour list, in Lab.
pub fn write_named_color_csa(w: &mut PsWriter<'_>, named: &Profile, intent: u32) -> Result<()> {
    let ctx = named.context();
    let h_lab = create_lab4_profile(ctx, None)?;
    let xform = Transform::new(ctx, named, TYPE_NAMED_COLOR_INDEX, Some(&h_lab), TYPE_Lab_DBL, intent, 0)?;
    let list = xform.named_color_list().ok_or_else(|| crate::cms_err!(Internal, "no named color list"))?;

    w.printf(b"<<\n");
    w.printf(b"(colorlistcomment) (Named color CSA)\n");
    w.printf(b"(Prefix) [ (Pantone ) (PANTONE ) ]\n");
    w.printf(b"(Suffix) [ ( CV) ( CVC) ( C) ]\n");

    let spec = Spec::with_prec(3, b'f');
    for i in 0..list.count() {
        let Some(info) = list.info(i) else { continue };
        let idx = (i as u16).to_ne_bytes();
        let mut out = [0u8; 24];
        xform.apply(&idx, &mut out, 1);
        let f = |k: usize| {
            let mut b = [0u8; 8];
            b.copy_from_slice(&out[k * 8..k * 8 + 8]);
            f64::from_ne_bytes(b)
        };
        w.printf(b"  (");
        // C copies the name into a 256-byte buffer and escapes up to its first NUL.
        let name: Vec<u8> = info.name.iter().copied().take_while(|&c| c != 0).take(255).collect();
        emit_ps_escaped(w, &name);
        let line = alloc::format!(
            ") [ {} {} {} ]\n",
            format_f64(&spec, f(0)),
            format_f64(&spec, f(1)),
            format_f64(&spec, f(2))
        );
        w.printf(line);
    }
    w.printf(b">>\n");
    Ok(())
}

/// C: `GenerateCSA` (src/cmsps2.c). Writes a CSA for `profile` to `w`. `Err` where C returns 0.
pub fn generate_csa(w: &mut PsWriter<'_>, profile: &Profile, intent: u32, flags: u32) -> Result<()> {
    let ctx = profile.context();
    if profile.device_class() == ProfileClassSig::NAMED_COLOR {
        return write_named_color_csa(w, profile, intent);
    }

    // Any profile class is allowed, but the PCS must be XYZ or Lab.
    let pcs = profile.pcs();
    if pcs != ColorSpaceSig::XYZ && pcs != ColorSpaceSig::LAB {
        return Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "Invalid output color space"));
    }

    let lut = read_input_lut(profile, intent).ok_or_else(|| crate::cms_err!(Internal, "cannot read input LUT"))?;

    // Tone curves + matrix can be implemented without any LUT.
    if let Some(idx) = lut.check_and_retrieve(&[StageSig::CURVE_SET, StageSig::MATRIX]) {
        let stages = lut.stages();
        write_input_matrix_shaper(w, profile, &stages[idx[1]], &stages[idx[0]])
    } else {
        write_input_lut(w, profile, intent, flags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::{IoHandler, MemIo};

    #[test]
    fn srgb_csa_is_abc() {
        let ctx = Context::new();
        let p = crate::virt::rgb::create_srgb_profile(&ctx).unwrap();
        let mut io = MemIo::open_write(1 << 16).unwrap();
        {
            let mut w = PsWriter::new(&mut io);
            generate_csa(&mut w, &p, 0, 0).unwrap();
        }
        let used = io.used_space() as usize;
        let s = alloc::string::String::from_utf8(io.into_data()[..used].to_vec()).unwrap();
        assert!(s.starts_with("[ /CIEBasedABC\n<<\n/DecodeABC [ "), "{s}");
        assert!(s.contains("/MatrixABC [ "));
    }

    #[test]
    fn gray2y_linear_gray_is_identity_like() {
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let p = crate::virt::simple::create_gray_profile(&ctx, None, Some(&g)).unwrap();
        let c = extract_gray2y(&p, 0).unwrap();
        assert_eq!(c.table16().len(), 256);
        assert_eq!(c.table16()[0], 0);
        assert_eq!(c.table16()[255], 65535);
    }
}
