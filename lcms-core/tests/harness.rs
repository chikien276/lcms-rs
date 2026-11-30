//! Testbed port, harness part (unit `test-harness`). C: `testbed/testcms2.c`, `CheckBaseTypes`,
//! `CheckEndianness`, `IsGood*`, `Fail` / `SubTest` / `Check`, plus the fixture and error-sink glue.
//! Spec: `port/analysis/testcms2-a.md` sections 2.1, 2.3.
mod common;

use common::*;
use lcms_core::types::S15Fixed16;
use lcms_core::{ErrorCode, LogSink};

// ---------------------------------------------------------------------------------------------
// CheckBaseTypes: C `sizeof` checks. Compile-time, so a wrong size fails the build.

const _: () = {
    assert!(core::mem::size_of::<u8>() == 1);
    assert!(core::mem::size_of::<i8>() == 1);
    assert!(core::mem::size_of::<u16>() == 2);
    assert!(core::mem::size_of::<i16>() == 2);
    assert!(core::mem::size_of::<u32>() == 4);
    assert!(core::mem::size_of::<i32>() == 4);
    assert!(core::mem::size_of::<u64>() == 8);
    assert!(core::mem::size_of::<i64>() == 8);
    assert!(core::mem::size_of::<f32>() == 4);
    assert!(core::mem::size_of::<f64>() == 8);
    // cmsSignature (u32), cmsU8Fixed8Number (u16), cmsS15Fixed16Number (i32), cmsU16Fixed16Number (u32)
    assert!(core::mem::size_of::<S15Fixed16>() == 4);
    // cmsERROR_* codes are 32-bit
    assert!(core::mem::size_of::<ErrorCode>() == 4);
};

#[test]
fn check_base_types() {
    check("Checking base types", |h| {
        h.sub_test("sizes");
        if core::mem::size_of::<u8>() != 1
            || core::mem::size_of::<i8>() != 1
            || core::mem::size_of::<u16>() != 2
            || core::mem::size_of::<i16>() != 2
            || core::mem::size_of::<u32>() != 4
            || core::mem::size_of::<i32>() != 4
            || core::mem::size_of::<u64>() != 8
            || core::mem::size_of::<i64>() != 8
            || core::mem::size_of::<f32>() != 4
            || core::mem::size_of::<f64>() != 8
            || core::mem::size_of::<S15Fixed16>() != 4
        {
            return Err("basic type size mismatch".into());
        }
        // The C check also covers the library's own ErrorCode, which mirrors cmsERROR_*.
        if core::mem::size_of::<ErrorCode>() != 4 {
            return Err("ErrorCode is not 32 bits".into());
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// CheckEndianness. The C toggle CMS_USE_BIG_ENDIAN has no Rust counterpart: the codec always
// uses explicit `to_be_bytes` / `from_be_bytes`, so the port is endian-neutral. The test keeps the
// C detection (Harbison & Steele) and checks that the explicit byte order is the same on any host.

#[test]
fn check_endianness() {
    check("Checking endianness", |h| {
        h.sub_test("host detection");
        // C: u.l = 1; BigEndian = (u.c[sizeof(long) - 1] == 1);
        let big_endian = 1usize.to_ne_bytes()[core::mem::size_of::<usize>() - 1] == 1;
        if big_endian != cfg!(target_endian = "big") {
            return Err("host byte order detection disagrees with cfg!(target_endian)".into());
        }

        h.sub_test("explicit big-endian codec");
        if 0x0102_0304u32.to_be_bytes() != [1, 2, 3, 4] {
            return Err("to_be_bytes is not big-endian".into());
        }
        if u32::from_be_bytes([1, 2, 3, 4]) != 0x0102_0304 {
            return Err("from_be_bytes is not big-endian".into());
        }
        if u16::from_be_bytes([0x12, 0x34]) != 0x1234 {
            return Err("u16 from_be_bytes is not big-endian".into());
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// IsGood* tolerance comparators.

#[test]
fn is_good_val_accepts_within_tolerance_and_tracks_max_err() {
    let mut h = Harness::new();
    assert!(h.is_good_val("t", 1.0, 1.0 + 0.5, 0.5).is_ok());
    assert!(h.is_good_val("t", 1.0, 1.0 - 0.25, 0.5).is_ok());
    assert_eq!(h.max_err, 0.5);
}

#[test]
fn is_good_val_rejects_outside_tolerance_with_c_message() {
    let mut h = Harness::new();
    let err = h.is_good_val("ramp", 0.5, 0.75, 0.1).unwrap_err();
    // C: Fail("(%s): Must be %f, But is %f ", title, in, out)
    assert_eq!(err, "(ramp): Must be 0.500000, But is 0.750000 ");
    assert!((h.max_err - 0.25).abs() < 1e-15);
}

#[test]
fn is_good_val_boundary_is_inclusive() {
    // C compares with `Err > max`, so an error equal to max passes.
    let mut h = Harness::new();
    assert!(h.is_good_val("edge", 0.0, 0.25, 0.25).is_ok());
    assert!(h.is_good_val("edge", 0.0, 0.2500001, 0.25).is_err());
}

#[test]
fn is_good_val_nan_error_passes_like_c() {
    // C: NaN > max is false, so the comparator reports success; MaxErr is not updated.
    let mut h = Harness::new();
    assert!(h.is_good_val("nan", 0.0, f64::NAN, 0.1).is_ok());
    assert_eq!(h.max_err, 0.0);
}

#[test]
fn is_good_fixed_wrappers_use_c_precisions() {
    let mut h = Harness::new();
    assert_eq!(FIXED_PRECISION_15_16, 1.0 / 65535.0);
    assert_eq!(FIXED_PRECISION_8_8, 1.0 / 255.0);
    assert!(h.is_good_fixed15_16("f15", 0.5, 0.5 + 1.0 / 65535.0).is_ok());
    assert!(h.is_good_fixed15_16("f15", 0.5, 0.5 + 2.0 / 65535.0).is_err());
    assert!(h.is_good_fixed8_8("f8", 0.5, 0.5 + 1.0 / 255.0).is_ok());
    assert!(h.is_good_fixed8_8("f8", 0.5, 0.5 + 2.0 / 255.0).is_err());
    assert_eq!(FLOAT_PRECISSION, 0.00001);
}

#[test]
fn is_good_word_is_exact_and_formats_hex() {
    let mut h = Harness::new();
    assert!(h.is_good_word("w", 0xFFFF, 0xFFFF).is_ok());
    let err = h.is_good_word("w", 0x00ab, 0x00ac).unwrap_err();
    assert_eq!(err, "(w): Must be ab, But is ac ");
}

#[test]
fn is_good_word_prec_uses_signed_difference() {
    // C promotes to int, so 0 vs 0xFFFF is a difference of 65535, not a wrapped small value.
    let mut h = Harness::new();
    assert!(h.is_good_word_prec("p", 0, 0xFFFF, 2).is_err());
    assert!(h.is_good_word_prec("p", 0xFFFF, 0, 0xFFFF).is_ok());
    assert!(h.is_good_word_prec("p", 10, 12, 2).is_ok());
    assert!(h.is_good_word_prec("p", 10, 13, 2).is_err());
    assert!(h.is_good_word_prec("p", 13, 10, 2).is_err());
}

// ---------------------------------------------------------------------------------------------
// Runner: Fail / SubTest / Check.

#[test]
fn check_passes_silently_when_body_is_ok() {
    check("passing", |h| {
        h.sub_test("noop");
        Ok(())
    });
}

#[test]
fn check_panics_with_reason_and_subtest() {
    let r = std::panic::catch_unwind(|| {
        check("failing", |h| {
            h.sub_test("case 3");
            Err("reason text".into())
        });
    });
    let msg = panic_text(r.unwrap_err());
    assert!(msg.contains("failing: [case 3]"), "{msg}");
    assert!(msg.contains("reason text"), "{msg}");
}

#[test]
fn check_fails_when_library_signals_an_error() {
    // C: `if (Fn() && !TrappedError)`. A signalled error fails the check even if Fn returned 1.
    let r = std::panic::catch_unwind(|| {
        check("trapped", |h| {
            h.sink.log(ErrorCode::Range, "bad input");
            Ok(())
        });
    });
    let msg = panic_text(r.unwrap_err());
    assert!(msg.contains("library signalled 1 error(s)"), "{msg}");
    assert!(msg.contains("bad input"), "{msg}");
}

#[test]
fn check_allows_expected_error_when_drained() {
    // A test of an error path drains the sink, so the check does not fail on it.
    check("expected error", |h| {
        h.sink.log(ErrorCode::BadSignature, "expected");
        let got = h.sink.take();
        if got.len() != 1 || got[0].0 != ErrorCode::BadSignature {
            return Err("sink did not record the expected error".into());
        }
        Ok(())
    });
}

#[test]
fn error_sink_captures_context_warnings() {
    // The harness context routes library diagnostics into the capture sink.
    let h = Harness::new();
    assert!(h.sink.is_empty());
    h.sink.log(ErrorCode::Internal, "x");
    assert_eq!(h.sink.len(), 1);
    assert_eq!(h.sink.events()[0].1, "x");
    assert_eq!(h.sink.take().len(), 1);
    assert!(h.sink.is_empty());
}

fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = e.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = e.downcast_ref::<&str>() {
        s.to_string()
    } else {
        String::from("<non-string panic>")
    }
}

// ---------------------------------------------------------------------------------------------
// Fixture loader (replaces the on-disk testbed reads).

#[test]
fn fixtures_have_pinned_sizes() {
    for &(name, len) in FIXTURES {
        assert_eq!(fixture(name).len(), len, "size of {name}");
    }
}

#[test]
fn good_fixtures_carry_icc_signature() {
    // ICC header: 'acsp' at byte offset 36. bad.icc is deliberately malformed and checked separately.
    for name in [
        "test1.icc",
        "test2.icc",
        "test3.icc",
        "test4.icc",
        "test5.icc",
        "crayons.icc",
        "ibm-t61.icc",
        "bad_mpe.icc",
        "toosmall.icc",
    ] {
        assert_eq!(&fixture(name)[36..40], b"acsp", "{name}");
    }
}

#[test]
fn bad_fixture_is_not_a_profile() {
    assert_ne!(&fixture("bad.icc")[36..40], b"acsp");
}

#[test]
#[should_panic(expected = "unknown testbed fixture")]
fn unknown_fixture_dies() {
    let _ = fixture("does-not-exist.icc");
}
