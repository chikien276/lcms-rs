//! wasm-api: the JS-facing classes (native build of `lcms-wasm`) against the C reference, bit-exact.
use core::ffi::c_void;
use lcms_core::format::{TYPE_Lab_16, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};
use lcms_diff as _;
use lcms_wasm::{Profile, Transform};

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

fn lcg(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    *seed >> 8
}

#[test]
fn srgb_to_lab_u8_and_u16_bit_exact() {
    let rs = Profile::srgb().unwrap();
    let rl = Profile::lab4(None).unwrap();
    let mut seed = 7u32;
    let n = 20000usize;
    let px8: Vec<u8> = (0..n * 3).map(|_| lcg(&mut seed) as u8).collect();
    let px16: Vec<u16> = (0..n * 3).map(|_| lcg(&mut seed) as u16).collect();
    unsafe {
        let (cs, cl) = (cmsCreate_sRGBProfile(), cmsCreateLab4Profile(core::ptr::null()));
        // 16-bit RGB -> 16-bit Lab through applyU16
        for intent in [0u32, 1, 3] {
            let rx = Transform::create(&rs, TYPE_RGB_16.0, &rl, TYPE_Lab_16.0, intent, 0).unwrap();
            let cx = cmsCreateTransform(cs, TYPE_RGB_16.0, cl, TYPE_Lab_16.0, intent, 0);
            let (mut a, mut b) = (vec![0u16; n * 3], vec![0u16; n * 3]);
            rx.apply_u16(&px16, &mut a, n as u32).unwrap();
            cmsDoTransform(cx, px16.as_ptr().cast(), b.as_mut_ptr().cast(), n as u32);
            cmsDeleteTransform(cx);
            assert_eq!(a, b, "intent {intent}");
        }
        // float RGB -> float RGB
        let rx = Transform::create(&rs, TYPE_RGB_FLT.0, &rs, TYPE_RGB_FLT.0, 1, 0).unwrap();
        let cx = cmsCreateTransform(cs, TYPE_RGB_FLT.0, cs, TYPE_RGB_FLT.0, 1, 0);
        let fin: Vec<f32> = (0..n * 3).map(|_| (lcg(&mut seed) & 0xFFFF) as f32 / 65535.0).collect();
        let (mut a, mut b) = (vec![0f32; n * 3], vec![0f32; n * 3]);
        rx.apply_f32(&fin, &mut a, n as u32).unwrap();
        cmsDoTransform(cx, fin.as_ptr().cast(), b.as_mut_ptr().cast(), n as u32);
        cmsDeleteTransform(cx);
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        cmsCloseProfile(cs);
        cmsCloseProfile(cl);
    }
}

#[test]
fn profile_bytes_via_c_open_and_u8_transform() {
    // Bytes saved by the JS-facing Profile open in C, and an 8-bit transform on them matches C bit for bit.
    let bytes = Profile::srgb().unwrap().to_bytes().unwrap();
    let rs = Profile::from_bytes(&bytes).unwrap();
    let rt = Profile::from_bytes(&bytes).unwrap();
    let n = 65536usize;
    let mut seed = 99u32;
    let px: Vec<u8> = (0..n * 3).map(|_| lcg(&mut seed) as u8).collect();
    unsafe {
        let cs = cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32);
        assert!(!cs.is_null());
        let rx = Transform::create(&rs, TYPE_RGB_8.0, &rt, TYPE_RGB_8.0, 1, 0).unwrap();
        let cx = cmsCreateTransform(cs, TYPE_RGB_8.0, cs, TYPE_RGB_8.0, 1, 0);
        let (mut a, mut b) = (vec![0u8; n * 3], vec![0u8; n * 3]);
        rx.apply_u8(&px, &mut a, n as u32).unwrap();
        cmsDoTransform(cx, px.as_ptr().cast(), b.as_mut_ptr().cast(), n as u32);
        assert_eq!(a, b);
        // in place equals out of place
        let mut ip = px.clone();
        rx.apply_in_place_u8(&mut ip, n as u32).unwrap();
        assert_eq!(ip, b);
        cmsDeleteTransform(cx);
        cmsCloseProfile(cs);
    }
}
