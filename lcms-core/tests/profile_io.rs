//! Testbed port, profile I/O part (unit `test-profile-io`). C: `testbed/testcms2.c`: `CheckReadRAW`,
//! `CheckMeta`, `CheckLinking`, `CheckMD5`, `CheckEmptyMLUC`, `CheckForgedMPE`, `CheckInducedCorruption`.
//! Spec: `port/analysis/testcms2-c.md`.
//!
//! Disk files of the C testbed (`lcms2link.icc`, `new.icc`, `sRGBlcms2.icc`) become in-memory byte vectors.
//! The two checks that need `cmsCreateTransform` (ForgedMPE, InducedCorruption) are split in two: the
//! profile-level half runs now; the transform half is `#[ignore]` until `Transform::new` lands (STUB(xform-create)).
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::rgb::{create_rgb_profile, create_srgb_profile};
use lcms_core::Context;

fn clk() -> FixedClock {
    FixedClock(DateTime::default())
}

#[test]
fn check_read_raw() {
    check("RAW read", |h| {
        h.sub_test("RAW read on on-disk");
        let p = Profile::open_mem(&h.ctx, fixture("test1.icc")).map_err(|e| e.to_string())?;
        let raw = p.read_raw_tag(TagSig::GAMUT).map_err(|e| e.to_string())?.ok_or("no gamut tag")?;
        if raw.len() != 37009 {
            return Err(format!("gamut raw size {}", raw.len()));
        }
        h.sub_test("RAW read on in-memory created profiles");
        let p = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let raw = p.read_raw_tag(TagSig::GREEN_COLORANT).map_err(|e| e.to_string())?.ok_or("no green")?;
        if raw.len() != 20 {
            return Err(format!("green colorant raw size {}", raw.len()));
        }
        Ok(())
    });
}

#[test]
fn check_meta() {
    check("Check Meta", |h| {
        let p = Profile::open_mem(&h.ctx, fixture("ibm-t61.icc")).map_err(|e| e.to_string())?;
        match p.read_tag(TagSig::META).map_err(|e| e.to_string())? {
            Some(v) if matches!(&*v, TagValue::Dict(_)) => {}
            _ => return Err("meta tag not read".into()),
        }
        let bytes = p.save_to_vec(&clk()).map_err(|e| e.to_string())?;
        drop(p);
        let p = Profile::open_mem(&h.ctx, &bytes).map_err(|e| e.to_string())?;
        match p.read_tag(TagSig::META).map_err(|e| e.to_string())? {
            Some(v) if matches!(&*v, TagValue::Dict(_)) => Ok(()),
            _ => Err("meta tag not read after round trip".into()),
        }
    });
}

#[test]
fn check_md5() {
    check("Check MD5 of profile", |h| {
        let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let bytes = srgb.save_to_vec(&clk()).map_err(|e| e.to_string())?;
        let id_of = |times: usize| -> Result<Vec<[u8; 16]>, String> {
            let mut p = Profile::open_mem(&h.ctx, &bytes).map_err(|e| e.to_string())?;
            let mut v = Vec::new();
            for _ in 0..times {
                p.compute_md5_id().map_err(|e| e.to_string())?;
                v.push(p.header_profile_id().0);
            }
            Ok(v)
        };
        let a = id_of(2)?;
        let b = id_of(2)?;
        if a[0] != b[0] || a[1] != b[1] {
            return Err("IDs differ between sessions".into());
        }
        Ok(())
    });
}

/// CMYK device link with curves, CLUT, curves (the shape of `cmsCreateInkLimitingDeviceLink`).
fn cmyk_link(ctx: &Context) -> Profile {
    let mut p = Profile::placeholder(ctx);
    // C uses 4.3 (lutAtoB). The mAB handler is not registered yet , so use lut16 (v2.1).
    p.set_version(2.1);
    p.set_device_class(ProfileClassSig::LINK);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::CMYK);
    let curves: Vec<ToneCurve> = (0..4).map(|_| ToneCurve::build_gamma(ctx, 1.0).unwrap()).collect();
    let mut pl = Pipeline::new(4, 4).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 4, Some(&curves)).unwrap()).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_identity_clut(ctx, 4).unwrap()).unwrap();
    pl.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 4, Some(&curves)).unwrap()).unwrap();
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(pl))).unwrap();
    p
}

#[test]
fn check_linking() {
    check("Check linking", |h| {
        let mut p = cmyk_link(&h.ctx);
        p.link_tag(TagSig::A_TO_B1, TagSig::A_TO_B0).map_err(|e| e.to_string())?;
        let b1 = p.save_to_vec(&clk()).map_err(|e| e.to_string())?;
        drop(p);

        let mut p = Profile::open_mem(&h.ctx, &b1).map_err(|e| e.to_string())?;
        let v = p.read_tag(TagSig::A_TO_B1).map_err(|e| e.to_string())?.ok_or("AToB1 missing")?;
        let TagValue::Lut(pl) = &*v else { return Err("AToB1 not a pipeline".into()) };
        let mut pl = pl.dup().map_err(|e| e.to_string())?;
        let begin = pl.unlink_stage(StageLoc::Begin).ok_or("no begin stage")?;
        let end = pl.unlink_stage(StageLoc::End).ok_or("no end stage")?;
        pl.insert_stage(StageLoc::End, end).map_err(|e| e.to_string())?;
        pl.insert_stage(StageLoc::Begin, begin).map_err(|e| e.to_string())?;
        if pl.stage_count() != 3 {
            return Err("stage count changed".into());
        }
        if p.tag_linked_to(TagSig::A_TO_B1) != Some(TagSig::A_TO_B0) {
            return Err("link lost after reopen".into());
        }
        drop(v);
        p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(pl))).map_err(|e| e.to_string())?;
        let b2 = p.save_to_vec(&clk()).map_err(|e| e.to_string())?;
        // Rewriting the target leaves AToB1 as an independent copy of the same data: both must read back.
        let p = Profile::open_mem(&h.ctx, &b2).map_err(|e| e.to_string())?;
        for s in [TagSig::A_TO_B0, TagSig::A_TO_B1] {
            if p.read_tag(s).map_err(|e| e.to_string())?.is_none() {
                return Err("tag missing in second save".into());
            }
        }
        Ok(())
    });
}

#[test]
fn check_empty_mluc() {
    check("Empty MLUC", |h| {
        let ctx = &h.ctx;
        let white = CieXyY { x: 0.31271, y: 0.32902, Y: 1.0 };
        let prim = CieXyYTriple {
            Red: CieXyY { x: 0.640, y: 0.330, Y: 1.0 },
            Green: CieXyY { x: 0.300, y: 0.600, Y: 1.0 },
            Blue: CieXyY { x: 0.150, y: 0.060, Y: 1.0 },
        };
        let mut params = [0.0f64; 10];
        params[0] = 2.6;
        let tc = ToneCurve::build_parametric(ctx, 1, &params).map_err(|e| e.to_string())?;
        let mut p = create_rgb_profile(ctx, Some(&white), Some(&prim), Some([&tc, &tc, &tc]))
            .map_err(|e| e.to_string())?;
        let mut mlu = lcms_core::named::Mlu::alloc(1);
        mlu.set_ascii(b"en", b"AU", b"");
        mlu.set_wide(b"en", b"EN", &[]);
        p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(mlu))).map_err(|e| e.to_string())?;
        // Must not crash or underflow.
        p.compute_md5_id().map_err(|e| e.to_string())?;
        Ok(())
    });
}

#[test]
fn forged_mpe_profile_level() {
    check("Forged MPE (profile level)", |h| {
        // bad_mpe.icc may fail to open or to decode its tags; it must not panic.
        if let Ok(p) = Profile::open_mem(&h.ctx, fixture("bad_mpe.icc")) {
            for i in 0..p.tag_count() {
                if let Some(sig) = p.tag_signature(i) {
                    let _ = p.read_tag(sig);
                }
            }
        }
        h.sink.take();
        Ok(())
    });
}

#[test]
#[ignore = "blocked: STUB(xform-create), Transform::new"]
fn check_forged_mpe() {
    use lcms_core::format::*;
    use lcms_core::xform::Transform;
    check("Forged MPE", |h| {
        let src = Profile::open_mem(&h.ctx, fixture("bad_mpe.icc")).map_err(|e| e.to_string())?;
        let dst = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let cs = src.color_space();
        let nch = lcms_core::pcs::spaces::channels_of(cs);
        let fmt = if cs == ColorSpaceSig::LAB {
            PixelFormat(colorspace_sh(PT_Lab) | channels_sh(nch) | bytes_sh(0))
        } else {
            PixelFormat(colorspace_sh(PT_ANY) | channels_sh(nch) | bytes_sh(1))
        };
        let t = Transform::new(&h.ctx, &src, fmt, Some(&dst), TYPE_BGR_8, 0, 0);
        h.sink.take();
        if t.is_ok() {
            return Err("transform from forged MPE must not be created".into());
        }
        Ok(())
    });
}

#[test]
fn induced_corruption_profile_level() {
    check("Induced corruption (profile level)", |h| {
        let mut p = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let garbage = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        p.write_raw_tag(TagSig::BLUE_COLORANT, &garbage).map_err(|e| e.to_string())?;
        // Reading the corrupted tag fails (or yields nothing) but never panics.
        let r = p.read_tag(TagSig::BLUE_COLORANT);
        if let Ok(Some(_)) = r {
            return Err("garbage decoded as a colorant".into());
        }
        h.sink.take();
        Ok(())
    });
}

#[test]
#[ignore = "blocked: STUB(xform-create), Transform::new"]
fn check_induced_corruption() {
    use lcms_core::format::PixelFormat;
    use lcms_core::xform::Transform;
    check("Induced corruption", |h| {
        let mut srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        srgb.write_raw_tag(TagSig::BLUE_COLORANT, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]).map_err(|e| e.to_string())?;
        // TYPE_RGB_16 and TYPE_Lab_16 bit layouts
        let rgb16 = PixelFormat((4u32 << 16) | (3 << 3) | 2);
        let lab16 = PixelFormat((10u32 << 16) | (3 << 3) | 2);
        let lab = create_rgb_profile(&h.ctx, None, None, None).ok();
        let _ = Transform::new(&h.ctx, &srgb, rgb16, lab.as_ref(), lab16, 1, 0);
        h.sink.take();
        Ok(())
    });
}
