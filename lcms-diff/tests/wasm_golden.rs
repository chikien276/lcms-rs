//! Ties the wasm golden vectors (`lcms-wasm/tests/support/golden.rs`) to the C library.
//!
//! In every mode, the native `lcms_wasm` output must equal the shimmed C output byte for byte. With
//! `--no-default-features` (pure-Rust `libm`, the math used on wasm32) the output hashes must also equal `GOLDEN`,
//! which `lcms-wasm/tests/web.rs` checks on wasm32 under node. Together that makes the wasm build bit-exact vs C.
use core::ffi::c_void;
use lcms_diff as _;

include!("../../lcms-wasm/tests/support/golden.rs");

type H = *mut c_void;
extern "C" {
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsDoTransform(t: H, i: *const c_void, o: *mut c_void, n: u32);
    fn cmsDeleteTransform(x: H);
}

fn c_profile(p: GoldenProfile) -> H {
    // SAFETY: plain C constructors; the memory variant reads `bytes` only during the call.
    unsafe {
        match p {
            GoldenProfile::Srgb => cmsCreate_sRGBProfile(),
            GoldenProfile::Lab4 => cmsCreateLab4Profile(core::ptr::null()),
            GoldenProfile::Test1 | GoldenProfile::Test5 => {
                let b = p.bytes().unwrap();
                cmsOpenProfileFromMem(b.as_ptr().cast(), b.len() as u32)
            }
        }
    }
}

fn c_output(case: &GoldenCase) -> Vec<u8> {
    let input = case.data.input_bytes();
    let mut out = vec![0u8; golden_out_len(case)];
    // SAFETY: handles are checked for null and freed; buffers are sized for `pixels()` pixels of each format.
    unsafe {
        let (i, o) = (c_profile(case.input), c_profile(case.output));
        assert!(!i.is_null() && !o.is_null(), "{}: C profile", case.name);
        let x = cmsCreateTransform(i, case.in_format, o, case.out_format, case.intent, 0);
        assert!(!x.is_null(), "{}: C transform", case.name);
        cmsDoTransform(x, input.as_ptr().cast(), out.as_mut_ptr().cast(), case.data.pixels());
        cmsDeleteTransform(x);
        cmsCloseProfile(i);
        cmsCloseProfile(o);
    }
    out
}

#[test]
fn wasm_golden_cases_match_c() {
    let mut hashes = Vec::new();
    for case in GOLDEN_CASES {
        let rust = golden_rust_output(case);
        let c = c_output(case);
        assert_eq!(rust.len(), c.len(), "{}: length", case.name);
        if let Some(i) = rust.iter().zip(&c).position(|(a, b)| a != b) {
            panic!("{}: first mismatch at byte {i}: rust {:#04x} vs C {:#04x}", case.name, rust[i], c[i]);
        }
        hashes.push((case.name, golden_fnv64(&rust)));
    }
    for (name, h) in &hashes {
        println!("    (\"{name}\", {h:#018x}),");
    }
    // The GOLDEN constants describe the pure-Rust libm build; with system-libm only the C comparison applies.
    if cfg!(not(feature = "system-libm")) {
        assert_eq!(hashes.len(), GOLDEN.len());
        for ((name, h), (gname, g)) in hashes.iter().zip(GOLDEN) {
            assert_eq!(name, gname);
            assert_eq!(h, g, "{name}: hash differs from GOLDEN (regenerate per the header of support/golden.rs)");
        }
    }
}
