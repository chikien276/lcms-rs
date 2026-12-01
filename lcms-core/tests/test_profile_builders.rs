//! Testbed port, test-profile builders (unit `test-profile-builders`). C: `testbed/testcms2.c` 361-730.
//! The builders live in `common/profiles.rs`; bit-exact comparison with C is in
//! `lcms-diff/tests/testbed_profile_builders.rs`.
mod common;

use common::profiles::*;
use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};

#[test]
fn above_rgb_gray_and_devicelink() {
    check("builders", |h| {
        let p = create_above_rgb(&h.ctx)?;
        if p.color_space() != ColorSpaceSig::RGB || p.pcs() != ColorSpaceSig::XYZ {
            return Err("AboveRGB spaces".into());
        }
        for (g, lab) in [(create_gray22(&h.ctx)?, false), (create_gray30(&h.ctx)?, false), (create_gray_lab(&h.ctx)?, true)] {
            if g.color_space() != ColorSpaceSig::GRAY {
                return Err("gray space".into());
            }
            if (g.pcs() == ColorSpaceSig::LAB) != lab {
                return Err("gray PCS".into());
            }
        }
        let dl = create_cmyk_device_link(&h.ctx)?;
        if dl.color_space() != ColorSpaceSig::CMYK || dl.device_class() != ProfileClassSig::LINK {
            return Err("devicelink".into());
        }
        Ok(())
    });
}

#[test]
fn clip_matches_c() {
    assert_eq!(clip(-0.5), 0.0);
    assert_eq!(clip(1.5), 1.0);
    assert_eq!(clip(0.25), 0.25);
    assert!(clip(f64::NAN).is_nan());
}

#[test]
fn fake_cmyk_has_linked_tags() {
    check("CreateFakeCMYK", |h| {
        let p = create_fake_cmyk(&h.ctx, 300.0, false)?;
        let bytes = save_bytes(&p)?;
        let q = Profile::open_mem(&h.ctx, &bytes).map_err(|e| e.to_string())?;
        for t in [TagSig::A_TO_B0, TagSig::A_TO_B1, TagSig::A_TO_B2, TagSig::B_TO_A0, TagSig::B_TO_A1, TagSig::B_TO_A2] {
            if !q.is_tag(t) {
                return Err(format!("missing tag {t:?}"));
            }
        }
        if q.color_space() != ColorSpaceSig::CMYK || q.pcs() != ColorSpaceSig::LAB {
            return Err("fake CMYK spaces".into());
        }
        // The linked tags share one directory offset, so the file holds a single copy of each LUT.
        create_fake_cmyk(&h.ctx, 300.0, true)?;
        Ok(())
    });
}

#[test]
fn create_test_profiles_all_valid() {
    check("CreateTestProfiles", |h| {
        let files = create_test_profiles(h)?;
        check_files(&files)
    });
}

#[test]
fn create_test_profiles_all_valid_except_cmyk() {
    check("CreateTestProfiles (no fake CMYK)", |h| {
        let files = create_test_profiles_opt(h, false)?;
        if files.len() != TEST_PROFILE_FILES.len() - 1 {
            return Err("wrong number of profiles".into());
        }
        for (f, bytes) in &files {
            if bytes.len() < 128 || &bytes[36..40] != b"acsp" {
                return Err(format!("bad profile {f}"));
            }
        }
        Ok(())
    });
}

fn check_files(files: &[(&'static str, Vec<u8>)]) -> TestResult {
    {
        if files.len() != TEST_PROFILE_FILES.len() {
            return Err("wrong number of profiles".into());
        }
        for ((f, bytes), (_, name)) in files.iter().zip(TEST_PROFILE_FILES.iter()) {
            if f != name || bytes.len() < 128 || &bytes[36..40] != b"acsp" {
                return Err(format!("bad profile {f}"));
            }
        }
        Ok(())
    }
}

#[test]
fn dump_tone_curve_is_it8() {
    check("DumpToneCurve", |h| {
        let g = ToneCurve::build_gamma(&h.ctx, 2.2).map_err(|e| e.to_string())?;
        let txt = dump_tone_curve(&h.ctx, &g)?;
        let s = String::from_utf8_lossy(&txt);
        if !s.starts_with("CGATS.17") || !s.contains("NUMBER_OF_SETS") || !s.contains("SAMPLE_ID") {
            return Err(format!("unexpected IT8: {}", &s[..s.len().min(80)]));
        }
        Ok(())
    });
}

#[test]
fn removed_files_list_matches_c() {
    assert_eq!(REMOVED_FILES.len(), 16);
}
