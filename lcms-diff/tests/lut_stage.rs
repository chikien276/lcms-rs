//! Differential tests for lut-core-stages: stage constructors, getters and Clone against the C
//! reference (src/cmslut.c). Only exported C functions are used. The C stage struct is opaque, except
//! for `_cmsStageMatrixData`, which is read through `cmsStageData` (include/lcms2_plugin.h).
// Links lcms-diff so that its build script's native library (the C reference) is pulled into this test.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::lut::{Stage, StageData};
use lcms_core::sig::StageSig;
use proptest::prelude::*;

type CStage = *mut c_void;

/// `_cmsStageMatrixData` (include/lcms2_plugin.h).
#[repr(C)]
struct CMatrixData {
    double: *mut f64,
    offset: *mut f64,
}

extern "C" {
    fn cmsStageAllocIdentity(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageAllocMatrix(ctx: *mut c_void, rows: u32, cols: u32, m: *const f64, off: *const f64) -> CStage;
    fn _cmsStageClipNegatives(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageDup(s: CStage) -> CStage;
    fn cmsStageFree(s: CStage);
    fn cmsStageInputChannels(s: CStage) -> u32;
    fn cmsStageOutputChannels(s: CStage) -> u32;
    fn cmsStageType(s: CStage) -> u32;
    fn cmsStageData(s: CStage) -> *mut c_void;
}

/// Compares the stage metadata of a Rust stage with a C stage.
fn assert_meta_eq(r: &Stage, c: CStage) -> Result<(), TestCaseError> {
    // SAFETY: `c` is a non-null stage returned by the C allocators above and not yet freed.
    let (cin, cout, cty) = unsafe { (cmsStageInputChannels(c), cmsStageOutputChannels(c), cmsStageType(c)) };
    prop_assert_eq!(r.input_channels(), cin);
    prop_assert_eq!(r.output_channels(), cout);
    prop_assert_eq!(r.stage_type().0, cty);
    Ok(())
}

/// Compares the matrix payload bits of a Rust stage with the C `_cmsStageMatrixData`.
fn assert_matrix_payload_eq(r: &Stage, c: CStage) -> Result<(), TestCaseError> {
    let (coeffs_r, offset_r) = match r.data() {
        StageData::Matrix { coeffs, offset } => (coeffs, offset),
        _ => return Err(TestCaseError::fail("expected matrix payload")),
    };
    // SAFETY: C matrix stages store `_cmsStageMatrixData` in `Data`. `c` is live (see above).
    let d = unsafe { cmsStageData(c) as *const CMatrixData };
    prop_assert!(!d.is_null());
    // SAFETY: `d` points at a live `_cmsStageMatrixData`, and `Double` has rows*cols entries.
    unsafe {
        for (i, want) in coeffs_r.iter().enumerate() {
            let got = *(*d).double.add(i);
            prop_assert_eq!(got.to_bits(), want.to_bits(), "coefficient {}", i);
        }
        match offset_r {
            None => prop_assert!((*d).offset.is_null()),
            Some(o) => {
                prop_assert!(!(*d).offset.is_null());
                for (i, want) in o.iter().enumerate() {
                    let got = *(*d).offset.add(i);
                    prop_assert_eq!(got.to_bits(), want.to_bits(), "offset {}", i);
                }
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// cmsStageAllocMatrix: acceptance matches C (NULL vs non-NULL), and the channels, type and
    /// coefficient bits match, including NaN and infinity payloads. Duplicates match too.
    #[test]
    fn matrix_matches_c(
        rows in 0u32..=5,
        cols in 0u32..=5,
        coeffs in proptest::collection::vec(any::<f64>(), 25),
        offs in proptest::option::of(proptest::collection::vec(any::<f64>(), 5)),
    ) {
        let n = (rows * cols) as usize;
        let m = &coeffs[..n];
        let o: Option<&[f64]> = offs.as_ref().map(|v| &v[..rows as usize]);
        let rust = Stage::alloc_matrix(rows, cols, m, o);
        let c = unsafe {
            cmsStageAllocMatrix(
                null_mut(),
                rows,
                cols,
                m.as_ptr(),
                o.map_or(null(), |s| s.as_ptr()),
            )
        };
        match (rust, c.is_null()) {
            (Err(_), true) => {}
            (Ok(r), false) => {
                assert_meta_eq(&r, c)?;
                prop_assert_eq!(r.stage_type(), StageSig::MATRIX);
                assert_matrix_payload_eq(&r, c)?;
                // cmsStageDup versus Clone.
                let cd = unsafe { cmsStageDup(c) };
                prop_assert!(!cd.is_null());
                assert_meta_eq(&r.clone(), cd)?;
                assert_matrix_payload_eq(&r.clone(), cd)?;
                unsafe { cmsStageFree(cd) };
                unsafe { cmsStageFree(c) };
            }
            (Ok(_), true) => prop_assert!(false, "Rust accepted a size that C rejects"),
            (Err(e), false) => prop_assert!(false, "Rust rejected a size C accepts: {}", e),
        }
    }

    /// cmsStageAllocIdentity: channels, type and implements match, and Data is NULL in C.
    #[test]
    fn identity_matches_c(n in 0u32..=128) {
        let r = Stage::alloc_identity(n).expect("identity up to 128 channels");
        let c = unsafe { cmsStageAllocIdentity(null_mut(), n) };
        prop_assert!(!c.is_null());
        assert_meta_eq(&r, c)?;
        prop_assert_eq!(r.stage_type(), StageSig::IDENTITY);
        let data_is_null = unsafe { cmsStageData(c) }.is_null();
        prop_assert!(data_is_null, "C identity Data must be NULL");
        let is_identity = matches!(r.data(), StageData::Identity);
        prop_assert!(is_identity, "Rust identity payload");
        unsafe { cmsStageFree(c) };
    }

    /// _cmsStageClipNegatives: channels and type match.
    #[test]
    fn clip_negatives_matches_c(n in 0u32..=128) {
        let r = Stage::alloc_clip_negatives(n).expect("clip up to 128 channels");
        let c = unsafe { _cmsStageClipNegatives(null_mut(), n) };
        prop_assert!(!c.is_null());
        assert_meta_eq(&r, c)?;
        prop_assert_eq!(r.stage_type(), StageSig::CLIP_NEGATIVES);
        unsafe { cmsStageFree(c) };
    }
}

#[test]
fn channel_cap_is_the_only_extra_rejection() {
    // C accepts these (its evaluators would overflow their 128-entry buffers, see DIVERGENCE). Rust rejects.
    for n in [129u32, 200] {
        assert!(Stage::alloc_identity(n).is_err());
        assert!(Stage::alloc_clip_negatives(n).is_err());
        let c = unsafe { cmsStageAllocIdentity(null_mut(), n) };
        assert!(!c.is_null());
        unsafe { cmsStageFree(c) };
    }
}
