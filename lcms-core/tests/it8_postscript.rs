//! Testbed port, IT8 and PostScript part (unit `test-it8-postscript`). C: `testbed/testcms2.c`
//! `CheckCGATS`, `CheckCGATS2`, `CheckCGATS_Overflow`, `CheckBadCGATS`, `GenerateCSA`, `GenerateCRD`,
//! `CheckPostScript`. Spec: `port/analysis/testcms2-c.md`. Bit-exact comparison with C is in
//! `lcms-diff/tests/testbed_it8_postscript.rs`.
//!
//! Disk files become byte vectors: `TEST.IT8` is `save_to_vec` / `load_from_mem`, the `.ps` files are the
//! returned buffers. The profiles `aRGBlcms2.icc` and `graylcms2.icc`, which C reads from the files written by
//! `CreateTestProfiles`, come from the in-memory builders.
mod common;

use common::profiles::*;
use common::*;
use lcms_core::cgats::types::It8;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::ps2::{get_postscript_crd, get_postscript_csa};
use lcms_core::types::DateTime;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_core::Context;

const NPOINTS_IT8: i32 = 10;

#[test]
fn check_cgats() {
    check("CGATS", |h| {
        h.sub_test("IT8 creation");
        let mut it8 = It8::new(&h.ctx);
        it8.set_sheet_type(b"LCMS/TESTING");
        it8.set_property_str(b"ORIGINATOR", b"1 2 3 4");
        it8.set_property_uncooked(b"DESCRIPTOR", Some(b"1234"));
        it8.set_property_str(b"MANUFACTURER", b"3");
        it8.set_property_dbl(b"CREATED", 4.0);
        it8.set_property_dbl(b"SERIAL", 5.0);
        it8.set_property_hex(b"MATERIAL", 0x123);
        it8.set_property_dbl(b"NUMBER_OF_SETS", NPOINTS_IT8 as f64);
        it8.set_property_dbl(b"NUMBER_OF_FIELDS", 4.0);
        it8.set_data_format(0, Some(b"SAMPLE_ID"));
        it8.set_data_format(1, Some(b"RGB_R"));
        it8.set_data_format(2, Some(b"RGB_G"));
        it8.set_data_format(3, Some(b"RGB_B"));

        h.sub_test("Table creation");
        for i in 0..NPOINTS_IT8 {
            let patch = format!("P{i}");
            it8.set_data_row_col(i, 0, Some(patch.as_bytes()));
            for c in 1..4 {
                it8.set_data_row_col_dbl(i, c, i as f64);
            }
        }

        h.sub_test("Save to file");
        let file = it8.save_to_vec().map_err(|e| e.to_string())?;
        drop(it8);

        h.sub_test("Load from file");
        let mut it8 = It8::load_from_mem(&h.ctx, &file).map_err(|e| e.to_string())?;

        h.sub_test("Save again file");
        let file2 = it8.save_to_vec().map_err(|e| e.to_string())?;
        drop(it8);
        // The second save differs from the first only in MATERIAL: the hex form is not kept by the parser (as in C).

        h.sub_test("Load from file (II)");
        let mut it8 = It8::load_from_mem(&h.ctx, &file2).map_err(|e| e.to_string())?;

        h.sub_test("Change prop value");
        if it8.get_property_dbl(b"DESCRIPTOR") != 1234.0 {
            return Err("DESCRIPTOR != 1234".into());
        }
        it8.set_property_dbl(b"DESCRIPTOR", 5678.0);
        if it8.get_property_dbl(b"DESCRIPTOR") != 5678.0 {
            return Err("DESCRIPTOR != 5678".into());
        }

        h.sub_test("Positive numbers");
        if it8.get_data_dbl(b"P3", b"RGB_G") != 3.0 {
            return Err("P3/RGB_G != 3".into());
        }

        h.sub_test("Positive exponent numbers");
        it8.set_property_dbl(b"DBL_PROP", 123E+12);
        if it8.get_property_dbl(b"DBL_PROP") - 123E+12 > 1.0 {
            return Err("DBL_PROP".into());
        }

        h.sub_test("Negative exponent numbers");
        it8.set_property_dbl(b"DBL_PROP_NEG", 123E-45);
        if it8.get_property_dbl(b"DBL_PROP_NEG") - 123E-45 > 1E-45 {
            return Err("DBL_PROP_NEG".into());
        }

        h.sub_test("Negative numbers");
        it8.set_property_dbl(b"DBL_NEG_VAL", -123.0);
        if it8.get_property_dbl(b"DBL_NEG_VAL") != -123.0 {
            return Err("DBL_NEG_VAL".into());
        }
        Ok(())
    });
}

/// Junk that must be handled without a panic, an out-of-bounds index or a hang. Accepting or rejecting is free.
#[test]
fn check_cgats2() {
    let junk: [u8; 15] = [0x0, 0xd, 0xd, 0xa, 0x20, 0xd, 0x20, 0x20, 0x20, 0x3a, 0x31, 0x3d, 0x3d, 0x3d, 0x3d];
    let _ = It8::load_from_mem(&Context::new(), &junk);
}

/// C passes `sizeof(junk)`, which counts the trailing NUL.
#[test]
fn check_cgats_overflow() {
    let junk = b"@\nA 1.e2147483648\n\0";
    let _ = It8::load_from_mem(&Context::new(), junk);
    let _ = It8::load_from_mem(&Context::new(), &junk[..junk.len() - 1]);
}

pub const BAD_IT8: &[u8] = b" \"\"\nNUMBER_OF_FIELDS 4\nBEGIN_DATA_FORMAT\nI R G G\nEND_DATA_FORMAT\nNUMBER_OF_FIELDS 9\nNUMBER_OF_SETS 2\nBEGIN_DATA\nd\n0 0Bd\n0Ba\t$ $ t .";

#[test]
fn check_bad_cgats() {
    assert!(It8::load_from_mem(&Context::new(), BAD_IT8).is_err(), "Wrong IT8 accepted as ok");
}

fn clock() -> FixedClock {
    FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 })
}

/// C: `GenerateCSA`. `None` is the built-in Lab4 profile. Returns the PostScript text (empty when C returns early).
fn generate_csa(ctx: &Context, p: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let prof = match p {
        None => create_lab4_profile(ctx, None).map_err(|e| e.to_string())?,
        Some(b) => Profile::open_mem(ctx, b).map_err(|e| e.to_string())?,
    };
    let n = get_postscript_csa(&prof, 0, 0, None);
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut buf = vec![0u8; n as usize + 1];
    let w = get_postscript_csa(&prof, 0, 0, Some(&mut buf[..n as usize]));
    if w != n {
        return Err(format!("CSA wrote {w} of {n}"));
    }
    buf.truncate(n as usize);
    Ok(buf)
}

/// C: `GenerateCRD`.
fn generate_crd(ctx: &Context, p: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let prof = match p {
        None => create_lab4_profile(ctx, None).map_err(|e| e.to_string())?,
        Some(b) => Profile::open_mem(ctx, b).map_err(|e| e.to_string())?,
    };
    let clk = clock();
    let n = get_postscript_crd(&prof, 0, 0, None, &clk);
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut buf = vec![0u8; n as usize + 1];
    let w = get_postscript_crd(&prof, 0, 0, Some(&mut buf[..n as usize]), &clk);
    if w != n {
        return Err(format!("CRD wrote {w} of {n}"));
    }
    buf.truncate(n as usize);
    Ok(buf)
}

/// The six profiles of `CheckPostScript`: `(name, bytes)`; `None` bytes is the built-in Lab4.
pub fn ps_profiles(h: &mut Harness) -> Result<Vec<(&'static str, Option<Vec<u8>>)>, String> {
    let made = create_test_profiles_opt(h, false)?;
    let get = |n: &str| made.iter().find(|(f, _)| *f == n).map(|(_, b)| b.clone()).ok_or(format!("no {n}"));
    Ok(vec![
        ("test5.icc", Some(fixture("test5.icc").to_vec())),
        ("aRGBlcms2.icc", Some(get("aRGBlcms2.icc")?)),
        ("test4.icc", Some(fixture("test4.icc").to_vec())),
        ("test1.icc", Some(fixture("test1.icc").to_vec())),
        ("Lab", None),
        ("graylcms2.icc", Some(get("graylcms2.icc")?)),
    ])
}

#[test]
fn check_postscript() {
    check("PostScript generation", |h| {
        let profs = ps_profiles(h)?;
        for (name, bytes) in &profs {
            h.sub_test(format!("CSA {name}"));
            let t = generate_csa(&h.ctx, bytes.as_deref())?;
            if t.is_empty() || !t.starts_with(b"[") && !t.starts_with(b"%") && !t.starts_with(b"/") {
                return Err(format!("CSA {name}: unexpected output ({} bytes)", t.len()));
            }
            h.sub_test(format!("CRD {name}"));
            let t = generate_crd(&h.ctx, bytes.as_deref())?;
            if t.is_empty() {
                return Err(format!("CRD {name}: empty"));
            }
        }
        Ok(())
    });
}
