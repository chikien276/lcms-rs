//! Profile walk used by the fuzz targets and `tests/walk.rs` (unit `test-profile-walk-fuzz`).
//! C: `fuzzers/fuzzers.c` (`ReadAllTags`, `ReadAllRAWTags`, `FetchInfo`, `FetchAllInfos`, `ReadAllLUTS`,
//! `GenerateCSA`, `GenerateCRD`, `LLVMFuzzerTestOneInput`). Results are discarded: the point is that no input panics,
//! overflows or hangs. Also hosts the extra drivers behind the other fuzz targets.
use crate::cgats::cube::create_device_link_from_cube;
use crate::cgats::types::It8;
use crate::context::Context;
use crate::format::{bytes_sh, channels_sh, colorspace_sh, PixelFormat, PT_ANY};
use crate::gmt::detect::detect_tac;
use crate::iccio::info::{get_profile_info, InfoType};
use crate::iccio::luts::{read_devicelink_lut, read_input_lut, read_output_lut};
use crate::io::FixedClock;
use crate::named::codec::WChar;
use crate::pcs::spaces::channels_of;
use crate::profile::Profile;
use crate::ps2::{get_postscript_crd, get_postscript_csa};
use crate::samp::detect::detect_destination_black_point;
use crate::sig::{
    TagSig, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC, INTENT_SATURATION,
};
use crate::types::DateTime;
use crate::virt::rgb::create_srgb_profile;
use crate::xform::Transform;
use alloc::vec;
use alloc::vec::Vec;

const INTENTS: [u32; 4] = [
    INTENT_PERCEPTUAL,
    INTENT_RELATIVE_COLORIMETRIC,
    INTENT_SATURATION,
    INTENT_ABSOLUTE_COLORIMETRIC,
];

/// C: `ReadAllTags`. Stops at the first tag that fails to decode (as C stops at the first NULL).
pub fn read_all_tags(p: &Profile) {
    for i in 0..p.tag_count() {
        let Some(sig) = p.tag_signature(i) else { return };
        if !matches!(p.read_tag(sig), Ok(Some(_))) {
            return;
        }
    }
}

/// C: `ReadAllRAWTags`.
pub fn read_all_raw_tags(p: &Profile) {
    for i in 0..p.tag_count() {
        if let Some(sig) = p.tag_signature(i) {
            let _ = p.read_raw_tag(sig);
        }
    }
}

/// C: `FetchInfo`. Size query, then fetch into a buffer of that size.
pub fn fetch_info(p: &Profile, info: InfoType) {
    let len = get_profile_info(p, info, b"en", b"US", None);
    if len == 0 {
        return;
    }
    let mut buf: Vec<WChar> = vec![0; (len as usize).div_ceil(4)];
    get_profile_info(p, info, b"en", b"US", Some(&mut buf));
}

/// C: `FetchAllInfos`.
pub fn fetch_all_infos(p: &Profile) {
    for i in [InfoType::Description, InfoType::Manufacturer, InfoType::Model, InfoType::Copyright] {
        fetch_info(p, i);
    }
}

/// C: `ReadAllLUTS`: input, output and device-link LUTs for the 4 intents, destination black point, TAC.
pub fn read_all_luts(p: &Profile) {
    for &i in &INTENTS {
        let _ = read_input_lut(p, i);
    }
    for &i in &INTENTS {
        let _ = read_output_lut(p, i);
    }
    for &i in &INTENTS {
        let _ = read_devicelink_lut(p, i);
    }
    for &i in &INTENTS {
        let _ = detect_destination_black_point(p, i, 0);
    }
    let _ = detect_tac(p);
}

fn clock() -> FixedClock {
    FixedClock(DateTime::default())
}

/// C: `GenerateCSA`. Size query, then fill. Returns the byte count (0 when the profile has no CSA).
pub fn generate_csa(p: &Profile) -> u32 {
    let n = get_postscript_csa(p, 0, 0, None);
    if n == 0 {
        return 0;
    }
    let mut buf = vec![0u8; n as usize];
    get_postscript_csa(p, 0, 0, Some(&mut buf));
    n
}

/// C: `GenerateCRD`.
pub fn generate_crd(p: &Profile) -> u32 {
    let n = get_postscript_crd(p, 0, 0, None, &clock());
    if n == 0 {
        return 0;
    }
    let mut buf = vec![0u8; n as usize];
    get_postscript_crd(p, 0, 0, Some(&mut buf), &clock());
    n
}

/// C: `LLVMFuzzerTestOneInput` body after the open. Runs the whole read side on an open profile.
pub fn drive_profile(p: &Profile) {
    read_all_tags(p);
    read_all_raw_tags(p);
    fetch_all_infos(p);
    read_all_luts(p);
    generate_csa(p);
    generate_crd(p);
}

/// C: `LLVMFuzzerTestOneInput`. Returns false when the bytes do not open as a profile.
pub fn fuzz_profile_all(data: &[u8]) -> bool {
    let ctx = Context::new();
    match Profile::open_mem(&ctx, data) {
        Ok(p) => {
            drive_profile(&p);
            true
        }
        Err(_) => false,
    }
}

/// Save the profile and reopen the result, then walk it again (target `profile_roundtrip`).
pub fn fuzz_profile_roundtrip(data: &[u8]) {
    let ctx = Context::new();
    let Ok(p) = Profile::open_mem(&ctx, data) else { return };
    let Ok(bytes) = p.save_to_vec(&clock()) else { return };
    if let Ok(q) = Profile::open_mem(&ctx, &bytes) {
        read_all_tags(&q);
    }
}

fn format_for(p: &Profile) -> Option<PixelFormat> {
    let ch = channels_of(p.color_space());
    if ch == 0 || ch > 15 {
        return None;
    }
    Some(PixelFormat(colorspace_sh(PT_ANY) | channels_sh(ch) | bytes_sh(1)))
}

/// Build a transform from the fuzzed profile to sRGB for each intent and run a few pixels (target
/// `transform_build`).
pub fn fuzz_transform_build(data: &[u8]) {
    let ctx = Context::new();
    let Ok(p) = Profile::open_mem(&ctx, data) else { return };
    let Some(fmt) = format_for(&p) else { return };
    let Ok(srgb) = create_srgb_profile(&ctx) else { return };
    let out_fmt = crate::format::TYPE_RGB_8;
    for &i in &INTENTS {
        if let Ok(x) = Transform::new(&ctx, &p, fmt, Some(&srgb), out_fmt, i, 0) {
            let ch = fmt.channels() as usize;
            let input = vec![0x80u8; ch * 4];
            let mut out = vec![0u8; 3 * 4];
            x.apply(&input, &mut out, 4);
        }
    }
}

/// Evaluate every readable LUT of the profile in 16 bit and float at a few points (target `pipeline_eval`).
pub fn fuzz_pipeline_eval(data: &[u8]) {
    let ctx = Context::new();
    let Ok(p) = Profile::open_mem(&ctx, data) else { return };
    for &i in &INTENTS {
        for lut in [read_input_lut(&p, i), read_output_lut(&p, i), read_devicelink_lut(&p, i)].into_iter().flatten() {
            let (ni, no) = (lut.input_channels() as usize, lut.output_channels() as usize);
            if ni > 16 || no > 16 {
                continue;
            }
            for v in [0u16, 0x8000, 0xffff] {
                let mut o = [0u16; 16];
                lut.eval16(&vec![v; ni], &mut o[..no]);
                let mut of = [0f32; 16];
                lut.eval_f32(&vec![v as f32 / 65535.0; ni], &mut of[..no]);
            }
        }
    }
}

/// Copy every decodable tag to a fresh profile as raw data and save it (target `tag_types`).
pub fn fuzz_tag_types(data: &[u8]) {
    let ctx = Context::new();
    let Ok(p) = Profile::open_mem(&ctx, data) else { return };
    let mut w = Profile::placeholder(&ctx);
    for i in 0..p.tag_count() {
        let Some(sig) = p.tag_signature(i) else { continue };
        if matches!(p.read_tag(sig), Ok(Some(_))) {
            if let Ok(Some(raw)) = p.read_raw_tag(sig) {
                let _ = w.write_raw_tag(sig, &raw);
            }
        }
    }
    let _ = w.save_to_vec(&clock());
}

/// Parse CGATS text (target `cgats_parse`).
pub fn fuzz_cgats_parse(data: &[u8]) {
    let ctx = Context::new();
    if let Ok(mut t) = It8::load_from_mem(&ctx, data) {
        let n = t.save_to_mem(None, 0);
        if n > 0 && n < (1 << 24) {
            let mut b = vec![0u8; n as usize];
            t.save_to_mem(Some(&mut b), n);
        }
    }
}

/// Build a device link from .cube text (target `cube_parse`).
pub fn fuzz_cube_parse(data: &[u8]) {
    let ctx = Context::new();
    if let Ok(p) = create_device_link_from_cube(&ctx, data) {
        read_all_tags(&p);
    }
}

/// Parse, save, re-parse (target `it8_roundtrip`).
pub fn fuzz_it8_roundtrip(data: &[u8]) {
    let ctx = Context::new();
    if let Ok(mut t) = It8::load_from_mem(&ctx, data) {
        if let Ok(bytes) = t.save_to_vec() {
            let _ = It8::load_from_mem(&ctx, &bytes);
        }
    }
}

/// Generate PostScript CSA/CRD for all intents (target `postscript`).
pub fn fuzz_postscript(data: &[u8]) {
    let ctx = Context::new();
    let Ok(p) = Profile::open_mem(&ctx, data) else { return };
    for &i in &INTENTS {
        let n = get_postscript_csa(&p, i, 0, None);
        if n > 0 {
            let mut b = vec![0u8; n as usize];
            get_postscript_csa(&p, i, 0, Some(&mut b));
        }
        let n = get_postscript_crd(&p, i, 0, None, &clock());
        if n > 0 {
            let mut b = vec![0u8; n as usize];
            get_postscript_crd(&p, i, 0, Some(&mut b), &clock());
        }
    }
}
