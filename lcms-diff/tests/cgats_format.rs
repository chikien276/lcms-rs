//! Differential test for the DoubleFormatter paths of lcms_core::cgats (follow-up cgats-format-fix) against
//! `cmsIT8DefineDblFormat`, `cmsIT8SetPropertyDbl`, `cmsIT8SetDataRowColDbl` and `cmsIT8SaveToMem`.
//! Formats cover no conversion (literal text), `%%`, prefix/suffix text, width, precision, flags and `%e/%f/%g`.
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;

use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_diff as _;

extern "C" {
    fn cmsIT8SetPropertyDbl(h: *mut c_void, k: *const c_char, v: f64) -> i32;
    fn cmsIT8GetProperty(h: *mut c_void, k: *const c_char) -> *const c_char;
    fn cmsIT8DefineDblFormat(h: *mut c_void, f: *const c_char);
    fn cmsIT8SetDataFormat(h: *mut c_void, n: i32, s: *const c_char) -> i32;
    fn cmsIT8SetDataRowColDbl(h: *mut c_void, row: i32, col: i32, v: f64) -> i32;
    fn cmsIT8SaveToMem(h: *mut c_void, mem: *mut c_void, needed: *mut u32) -> i32;
    fn ref_api_new() -> *mut c_void;
    fn ref_api_free(h: *mut c_void);
}

static LOCK: Mutex<()> = Mutex::new(());

const FORMATS: &[&str] = &[
    "%.10g", "abc", "", "%%", "100%%", "x%5.2fy", "%+08.3e", "%-10.4gZ", "%G", "%10.3f%%", "%%%.2f%%", "%#.3g",
    "% .4f", "%E", "%12.6F|", "%.0f", "%.15g", "pre%gpost", "%5.1f %%", "no conversion at all",
];
const VALUES: &[f64] = &[0.0, 1.5, -2.25, 1e-5, 123456.789, 1e300, -0.0, 0.1, 99.99999, 1e15];

#[test]
fn double_formatter_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for fmt in FORMATS {
        for &v in VALUES {
            let mut it8 = It8::new(&Context::new());
            // SAFETY: fresh handle, freed below.
            let h = unsafe { ref_api_new() };
            let cf = CString::new(*fmt).unwrap();
            unsafe { cmsIT8DefineDblFormat(h, cf.as_ptr()) };
            it8.define_dbl_format(Some(fmt.as_bytes()));

            let key = CString::new("KEY").unwrap();
            let rc = unsafe { cmsIT8SetPropertyDbl(h, key.as_ptr(), v) };
            let rr = it8.set_property_dbl(b"KEY", v);
            assert_eq!(rc != 0, rr, "set_property_dbl ret {fmt:?} {v}");
            let pc = unsafe {
                let p = cmsIT8GetProperty(h, key.as_ptr());
                (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_bytes().to_vec())
            };
            assert_eq!(it8.get_property(b"KEY").map(|s| s.to_vec()), pc, "property {fmt:?} {v}");

            let lab = CString::new("SAMPLE_ID").unwrap();
            let c1 = unsafe { cmsIT8SetDataFormat(h, 0, lab.as_ptr()) };
            let r1 = it8.set_data_format(0, Some(b"SAMPLE_ID"));
            assert_eq!(c1 != 0, r1);
            let cd = unsafe { cmsIT8SetDataRowColDbl(h, 0, 0, v) };
            let rd = it8.set_data_row_col_dbl(0, 0, v);
            assert_eq!(cd != 0, rd, "set data dbl ret {fmt:?} {v}");

            let mut nc = 0u32;
            unsafe { cmsIT8SaveToMem(h, core::ptr::null_mut(), &mut nc) };
            let nr = it8.save_to_mem(None, 0);
            assert_eq!(nr, nc, "needed {fmt:?} {v}");
            let mut bc = vec![0u8; nc as usize];
            let mut io = nc;
            unsafe { cmsIT8SaveToMem(h, bc.as_mut_ptr() as *mut c_void, &mut io) };
            let mut br = vec![0u8; nr as usize];
            it8.save_to_mem(Some(&mut br), nr);
            assert_eq!(String::from_utf8_lossy(&br), String::from_utf8_lossy(&bc), "saved text {fmt:?} {v}");
            unsafe { ref_api_free(h) };
        }
    }
}
