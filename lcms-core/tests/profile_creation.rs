//! Testbed port, profile creation drivers (unit `test-profile-creation`).
//!
//! C: `testbed/testcms2.c` lines 5479-5720: `CheckProfileCreation`, `CheckVersionHeaderWriting` and
//! `CheckMultilocalizedProfile`.
//!
//! The per-tag checks that `CheckProfileCreation` calls live in `tags_simple.rs` and `tags_complex.rs`
//! (each already has an "all tags in one profile" test). This file ports the driver itself: the empty
//! profile and header-field checks, the Pass 1 / save / reopen / Pass 2 flow (`alltags.icc` becomes a
//! `Vec<u8>`), a tag mix that goes through that flow, the version round trip and the `crayons.icc` read.
//! Bit-exact comparison with C, including C's own `alltags.icc`, lives in
//! `lcms-diff/tests/testbed_profile_creation.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::named::Mlu;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_SATURATION};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};

fn reopen(h: &Harness, p: &Profile) -> Result<Profile, String> {
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(|e| format!("save failed: {e}"))?;
    Profile::open_mem(&h.ctx, &bytes).map_err(|e| format!("reopen failed: {e}"))
}

fn ascii(m: &Mlu, language: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(language, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

const XYZ_TAGS: [TagSig; 6] = [
    TagSig::BLUE_COLORANT,
    TagSig::GREEN_COLORANT,
    TagSig::RED_COLORANT,
    TagSig::MEDIA_BLACK_POINT,
    TagSig::MEDIA_WHITE_POINT,
    TagSig::LUMINANCE,
];
const CURVE_TAGS: [TagSig; 4] = [TagSig::BLUE_TRC, TagSig::GRAY_TRC, TagSig::GREEN_TRC, TagSig::RED_TRC];

/// C: `CheckProfileCreation`, header part, then Pass 1 / save / reopen / Pass 2 over a tag mix.
#[test]
fn profile_creation_driver() {
    check("CheckProfileCreation", |h| {
        let mut p = Profile::placeholder(&h.ctx);
        p.set_version(4.3);
        if p.tag_count() != 0 {
            return Err("Empty profile with nonzero number of tags".into());
        }
        if p.is_tag(TagSig::A_TO_B0) {
            return Err("Found a tag in an empty profile".into());
        }
        p.set_color_space(ColorSpaceSig::RGB);
        if p.color_space() != ColorSpaceSig::RGB {
            return Err("Unable to set colorspace".into());
        }
        p.set_pcs(ColorSpaceSig::LAB);
        if p.pcs() != ColorSpaceSig::LAB {
            return Err("Unable to set colorspace".into());
        }
        p.set_device_class(ProfileClassSig::DISPLAY);
        if p.device_class() != ProfileClassSig::DISPLAY {
            return Err("Unable to set deviceclass".into());
        }
        p.set_header_rendering_intent(INTENT_SATURATION);
        if p.header_rendering_intent() != INTENT_SATURATION {
            return Err("Unable to set rendering intent".into());
        }

        // Pass 1
        h.sub_test("Tags holding XYZ");
        for t in XYZ_TAGS {
            p.write_tag(t, Some(TagValue::Xyz(CieXyz { X: 1.0, Y: 1.1, Z: 1.2 }))).map_err(|e| e.to_string())?;
        }
        h.sub_test("Tags holding curves");
        for t in CURVE_TAGS {
            let c = ToneCurve::build_gamma(p.context(), 1.0).map_err(|e| e.to_string())?;
            p.write_tag(t, Some(TagValue::Curve(c))).map_err(|e| e.to_string())?;
        }
        h.sub_test("Tags holding text");
        let mut m = Mlu::alloc(0);
        if !m.set_ascii(b"en", b"US", b"1 1 1 1") || !m.set_ascii(b"en", b"GB", b"444444444") {
            return Err("cmsMLUsetASCII failed".into());
        }
        p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(m))).map_err(|e| e.to_string())?;
        h.sub_test("Tags holding signatures");
        p.write_tag(TagSig::TECHNOLOGY, Some(TagValue::Signature(0x6D6F6E69))).map_err(|e| e.to_string())?;
        let n = (XYZ_TAGS.len() + CURVE_TAGS.len() + 2) as u32;
        if p.tag_count() != n {
            return Err(format!("tag count {} != {n}", p.tag_count()));
        }

        // Save and reopen (C: alltags.icc), then Pass 2 on the reopened profile.
        let q = reopen(h, &p)?;
        if q.tag_count() != n {
            return Err("tag count changed across save".into());
        }
        if q.color_space() != ColorSpaceSig::RGB
            || q.pcs() != ColorSpaceSig::LAB
            || q.device_class() != ProfileClassSig::DISPLAY
            || q.header_rendering_intent() != INTENT_SATURATION
        {
            return Err("header fields changed across save".into());
        }
        h.sub_test("Tags holding XYZ (Pass 2)");
        for t in XYZ_TAGS {
            let v = q.read_tag(t).map_err(|e| e.to_string())?.ok_or("NULL tag")?;
            let TagValue::Xyz(x) = &*v else { return Err("not XYZ".into()) };
            h.is_good_fixed15_16("X", 1.0, x.X)?;
            h.is_good_fixed15_16("Y", 1.1, x.Y)?;
            h.is_good_fixed15_16("Z", 1.2, x.Z)?;
        }
        h.sub_test("Tags holding curves (Pass 2)");
        for t in CURVE_TAGS {
            let v = q.read_tag(t).map_err(|e| e.to_string())?.ok_or("NULL tag")?;
            let TagValue::Curve(c) = &*v else { return Err("not a curve".into()) };
            if !c.is_linear() {
                return Err("Gamma curve is not linear".into());
            }
        }
        h.sub_test("Tags holding text (Pass 2)");
        let v = q.read_tag(TagSig::COPYRIGHT).map_err(|e| e.to_string())?.ok_or("NULL tag")?;
        let TagValue::Mlu(m) = &*v else { return Err("not an MLU".into()) };
        if ascii(m, b"en", b"US") != b"1 1 1 1" || ascii(m, b"en", b"GB") != b"444444444" {
            return Err("text differs".into());
        }
        match q.read_tag(TagSig::TECHNOLOGY).map_err(|e| e.to_string())?.as_deref() {
            Some(TagValue::Signature(0x6D6F6E69)) => {}
            _ => return Err("signature differs".into()),
        }
        Ok(())
    });
}

/// C: `CheckVersionHeaderWriting`. 2.3, 4.08, 4.09 and 4.3 round trip within 0.005.
#[test]
fn version_header_writing() {
    check("CheckVersionHeaderWriting", |h| {
        for v in [2.3f32, 4.08f32, 4.09f32, 4.3f32] {
            let mut p = Profile::placeholder(&h.ctx);
            // C passes the float promoted to double.
            p.set_version(v as f64);
            let q = reopen(h, &p)?;
            if (q.version() - v as f64).abs() > 0.005 {
                return Err(format!("Version failed to round-trip: wrote {v:.2}, read {:.2}", q.version()));
            }
        }
        Ok(())
    });
}

/// C: `CheckMultilocalizedProfile`, on Richard Hughes' `crayons.icc`.
#[test]
fn multilocalized_profile() {
    check("CheckMultilocalizedProfile", |h| {
        let p = Profile::open_mem(&h.ctx, fixture("crayons.icc")).map_err(|e| e.to_string())?;
        let v = p.read_tag(TagSig::PROFILE_DESCRIPTION).map_err(|e| e.to_string())?.ok_or("NULL tag")?;
        let TagValue::Mlu(m) = &*v else { return Err("not an MLU".into()) };
        if ascii(m, b"en", b"GB") != b"Crayon Colours" {
            return Err("en_GB differs".into());
        }
        if ascii(m, b"en", b"US") != b"Crayon Colors" {
            return Err("en_US differs".into());
        }
        Ok(())
    });
}
