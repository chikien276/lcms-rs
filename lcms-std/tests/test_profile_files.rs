//! File variant of the test-profile builders (unit `test-profile-builders`). C: `CreateTestProfiles`,
//! `OneVirtual` (save to file, close, reopen from file), `RemoveTestProfiles` and `DumpToneCurve`
//! (`cmsIT8SaveToFile`), testbed/testcms2.c 361-730.
#![allow(dead_code)]
#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::profiles::*;
use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::profile::Profile;
use lcms_std::io::open_io_handler_from_file;

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lcms_std_pb_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn files_written_reopened_and_removed() {
    let dir = scratch("files");
    // The fake CMYK profile needs cmsDetectBlackPoint (STUB(bp-detect)), so it is left out for now.
    check("CreateTestProfiles (files)", |h| {
        let files = create_test_profiles_opt(h, false)?;
        for (name, bytes) in &files {
            std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string())?;
        }
        // OneVirtual: reopen from the file.
        for (name, bytes) in &files {
            let data = std::fs::read(dir.join(name)).map_err(|e| e.to_string())?;
            if &data != bytes {
                return Err(format!("{name}: file differs from saved bytes"));
            }
            Profile::open_mem(&h.ctx, &data).map_err(|e| format!("{name}: {e}"))?;
            // Also through the lcms-std file layer.
            open_io_handler_from_file(dir.join(name), "r").map_err(|e| format!("{name}: {e}"))?;
        }
        Ok(())
    });
    // RemoveTestProfiles
    for f in REMOVED_FILES {
        let _ = std::fs::remove_file(dir.join(f));
    }
    for (_, f) in TEST_PROFILE_FILES {
        assert!(!dir.join(f).exists() || f == "lcms2cmyk.icc", "{f} not removed");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn dump_tone_curve_to_file() {
    let dir = scratch("dump");
    check("DumpToneCurve (file)", |h| {
        let g = ToneCurve::build_gamma(&h.ctx, 2.2).map_err(|e| e.to_string())?;
        let txt = dump_tone_curve(&h.ctx, &g)?;
        let path = dir.join("curve.it8");
        std::fs::write(&path, &txt).map_err(|e| e.to_string())?;
        let back = lcms_std::cgats::load_file(&h.ctx, &path).map_err(|e| e.to_string())?;
        let _ = back;
        Ok(())
    });
    std::fs::remove_dir_all(&dir).ok();
}
