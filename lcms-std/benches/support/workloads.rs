//! Shared workloads of the speed tests (unit `bench-speed`).
//!
//! Included by `benches/speed.rs` (criterion) and by the differential tests in `lcms-diff/tests/bench_speed.rs`
//! through `#[path]`, so it depends only on `lcms-core` and `std`.
//!
//! C: `SpeedTest`, `SpeedTest{8,16,32}bits{,CMYK,Gray}`, `CreateCurves` (testbed/testcms2.c lines 9062-9727).
//! The 27 rows of the `SpeedTest` driver are in `scenarios()`, in C order, with the C titles.
//! The timing and printing of C are replaced by criterion in `benches/speed.rs`.
#![allow(dead_code)]

use lcms_core::context::Context;
use lcms_core::format::{
    PixelFormat, TYPE_CMYK_16, TYPE_CMYK_8, TYPE_CMYK_FLT, TYPE_GRAY_16, TYPE_GRAY_8, TYPE_GRAY_FLT,
    TYPE_RGBA_FLT, TYPE_RGB_16, TYPE_RGB_8,
};
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    ColorSpaceSig, FLAGS_NOCACHE, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL,
    INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::types::{CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::rgb::create_rgb_profile;
use lcms_core::virt::simple::{create_gray_profile, create_linearization_device_link};
use lcms_core::wtpnt::{d50_xyy, white_point_from_temp};
use lcms_core::xform::Transform;

/// Testbed directory. Both crates that include this file sit two levels below the repository root.
pub const TESTBED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../littlecms/testbed");

/// `false` until `bp-detect` lands. `cmsDetectBlackPoint` is still `todo!` in `lcms-core`
/// (`intents/pcs.rs`), and perceptual or saturation intents on v4 profiles force BPC (`cmscnvrt.c:1153`).
// STUB(bp-detect): flip to true when cmsDetectBlackPoint is ported; then no scenario is skipped.
pub const BPC_DETECT_AVAILABLE: bool = false;

/// Buffer layouts of the C speed tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// `SpeedTest8bits`: `Scanline_rgb8`, TYPE_RGB_8.
    Rgb8,
    /// `SpeedTest16bits`: `Scanline_rgb16`, TYPE_RGB_16.
    Rgb16,
    /// `SpeedTest32bits`: `Scanline_rgba32`, TYPE_RGBA_FLT.
    Rgba32,
    /// `SpeedTest8bitsCMYK`: `Scanline_rgba8` with a = 0, TYPE_CMYK_8.
    Cmyk8,
    /// `SpeedTest16bitsCMYK`: `Scanline_rgba16` with a = 0, TYPE_CMYK_16.
    Cmyk16,
    /// `SpeedTest32bitsCMYK`: `Scanline_rgba32`, TYPE_CMYK_FLT.
    Cmyk32,
    /// `SpeedTest8bitsGray`, TYPE_GRAY_8.
    Gray8,
    /// `SpeedTest16bitsGray`, TYPE_GRAY_16.
    Gray16,
    /// `SpeedTest32bitsGray`, TYPE_GRAY_FLT.
    Gray32,
}

impl Depth {
    pub fn format(self) -> PixelFormat {
        match self {
            Depth::Rgb8 => TYPE_RGB_8,
            Depth::Rgb16 => TYPE_RGB_16,
            Depth::Rgba32 => TYPE_RGBA_FLT,
            Depth::Cmyk8 => TYPE_CMYK_8,
            Depth::Cmyk16 => TYPE_CMYK_16,
            Depth::Cmyk32 => TYPE_CMYK_FLT,
            Depth::Gray8 => TYPE_GRAY_8,
            Depth::Gray16 => TYPE_GRAY_16,
            Depth::Gray32 => TYPE_GRAY_FLT,
        }
    }

    /// `sizeof` of the C scanline struct, which is the format's pixel size.
    pub fn pixel_size(self) -> usize {
        match self {
            Depth::Rgb8 => 3,
            Depth::Rgb16 => 6,
            Depth::Rgba32 | Depth::Cmyk32 => 16,
            Depth::Cmyk8 => 4,
            Depth::Cmyk16 => 8,
            Depth::Gray8 => 1,
            Depth::Gray16 => 2,
            Depth::Gray32 => 4,
        }
    }

    /// Loop-kind number of the C shim `ref_speed_fill` (`c/shim_speed.c`).
    pub fn c_kind(self) -> i32 {
        match self {
            Depth::Rgb8 => 0,
            Depth::Rgb16 => 1,
            Depth::Rgba32 | Depth::Cmyk32 => 2,
            Depth::Cmyk8 => 3,
            Depth::Cmyk16 => 4,
            Depth::Gray32 => 5,
            Depth::Gray16 => 6,
            Depth::Gray8 => 7,
        }
    }

    /// The float tests step by `Interval = 4` in C. The integer tests always step by 1.
    pub fn is_float(self) -> bool {
        matches!(self, Depth::Rgba32 | Depth::Cmyk32 | Depth::Gray32)
    }
}

/// Loop increment of the C benchmark for this depth (`Interval`).
pub fn bench_step(depth: Depth) -> u32 {
    if depth.is_float() {
        4
    } else {
        1
    }
}

/// Number of pixels produced by `fill_input(_, step)`: (ceil(256 / step))^3.
pub fn pixel_count(step: u32) -> u32 {
    let per_axis = (0..256u32).step_by(step as usize).count() as u32;
    per_axis * per_axis * per_axis
}

/// The C input loops (`for r..for g..for b`, b innermost). Returns the packed buffer in native byte order.
pub fn fill_input(depth: Depth, step: u32) -> Vec<u8> {
    let vals: Vec<u32> = (0..256u32).step_by(step as usize).collect();
    let mut out = Vec::with_capacity(vals.len().pow(3) * depth.pixel_size());
    for &r in &vals {
        for &g in &vals {
            for &b in &vals {
                let ru = r as u8;
                let gu = g as u8;
                let bu = b as u8;
                let r16 = ((r << 8) | r) as u16;
                let g16 = ((g << 8) | g) as u16;
                let b16 = ((b << 8) | b) as u16;
                // `r / 256.0f`, and `a = (r + g + b) / 3` in float.
                let fr = r as f32 / 256.0;
                let fg = g as f32 / 256.0;
                let fb = b as f32 / 256.0;
                match depth {
                    Depth::Rgb8 => out.extend_from_slice(&[ru, gu, bu]),
                    Depth::Rgb16 => {
                        out.extend_from_slice(&r16.to_ne_bytes());
                        out.extend_from_slice(&g16.to_ne_bytes());
                        out.extend_from_slice(&b16.to_ne_bytes());
                    }
                    Depth::Rgba32 | Depth::Cmyk32 => {
                        let a = (fr + fg + fb) / 3.0;
                        for v in [fr, fg, fb, a] {
                            out.extend_from_slice(&v.to_ne_bytes());
                        }
                    }
                    Depth::Cmyk8 => out.extend_from_slice(&[ru, gu, bu, 0]),
                    Depth::Cmyk16 => {
                        for v in [r16, g16, b16, 0] {
                            out.extend_from_slice(&v.to_ne_bytes());
                        }
                    }
                    // `(r + g + b) / 768.0f`
                    Depth::Gray32 => out.extend_from_slice(&(((r + g + b) as f32) / 768.0).to_ne_bytes()),
                    // `(cmsUInt16Number) ((r + g + b) / 3)`
                    Depth::Gray16 => out.extend_from_slice(&(((r + g + b) / 3) as u16).to_ne_bytes()),
                    Depth::Gray8 => out.push(ru),
                }
            }
        }
    }
    out
}

/// A profile of the speed tests. The `Builtin` variants are the C `Create_*` builders, and `File` is a testbed
/// fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src {
    /// `cmsOpenProfileFromFile(name)` on a testbed file.
    File(&'static str),
    /// `Create_AboveRGB` (saved to memory and reopened, as `OneVirtual` does with the file).
    ARgb,
    /// `Create_Gray22` (gamma 2.2).
    Gray22,
    /// `Create_Gray30` (gamma 3.0).
    Gray30,
    /// `Create_GrayLab` (gamma 1.0, Lab PCS).
    GrayLab,
    /// `CreateCurves` (gamma 1.1 linearization device link, RGB).
    Curves,
}

/// One row of the `SpeedTest` driver.
#[derive(Clone, Copy, Debug)]
pub struct Scenario {
    pub title: &'static str,
    pub depth: Depth,
    pub input: Src,
    pub output: Src,
    pub intent: u32,
}

/// The 27 rows of `SpeedTest` (testcms2.c 9562-9727), in C order.
pub fn scenarios() -> Vec<Scenario> {
    use Depth::*;
    use Src::*;
    let p = INTENT_PERCEPTUAL;
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    let abs = INTENT_ABSOLUTE_COLORIMETRIC;
    let t5 = File("test5.icc");
    let t3 = File("test3.icc");
    let t1 = File("test1.icc");
    let t2 = File("test2.icc");
    vec![
        // CLUT profiles
        Scenario { title: "8 bits on CLUT profiles", depth: Rgb8, input: t5, output: t3, intent: p },
        Scenario { title: "16 bits on CLUT profiles", depth: Rgb16, input: t5, output: t3, intent: p },
        Scenario { title: "32 bits on CLUT profiles", depth: Rgba32, input: t5, output: t3, intent: p },
        // Matrix-shaper profiles
        Scenario {
            title: "8 bits on Matrix-Shaper profiles",
            depth: Rgb8,
            input: t5,
            output: ARgb,
            intent: p,
        },
        Scenario {
            title: "16 bits on Matrix-Shaper profiles",
            depth: Rgb16,
            input: t5,
            output: ARgb,
            intent: p,
        },
        Scenario {
            title: "32 bits on Matrix-Shaper profiles",
            depth: Rgba32,
            input: t5,
            output: ARgb,
            intent: p,
        },
        // SAME matrix-shaper profiles (8 bits on test5, 16 and 32 bits on aRGB)
        Scenario {
            title: "8 bits on SAME Matrix-Shaper profiles",
            depth: Rgb8,
            input: t5,
            output: t5,
            intent: p,
        },
        Scenario {
            title: "16 bits on SAME Matrix-Shaper profiles",
            depth: Rgb16,
            input: ARgb,
            output: ARgb,
            intent: p,
        },
        Scenario {
            title: "32 bits on SAME Matrix-Shaper profiles",
            depth: Rgba32,
            input: ARgb,
            output: ARgb,
            intent: p,
        },
        // Matrix-shaper, absolute colorimetric
        Scenario {
            title: "8 bits on Matrix-Shaper profiles (AbsCol)",
            depth: Rgb8,
            input: t5,
            output: ARgb,
            intent: abs,
        },
        Scenario {
            title: "16 bits on Matrix-Shaper profiles (AbsCol)",
            depth: Rgb16,
            input: t5,
            output: ARgb,
            intent: abs,
        },
        Scenario {
            title: "32 bits on Matrix-Shaper profiles (AbsCol)",
            depth: Rgba32,
            input: t5,
            output: ARgb,
            intent: abs,
        },
        // curves
        Scenario { title: "8 bits on curves", depth: Rgb8, input: Curves, output: Curves, intent: p },
        Scenario { title: "16 bits on curves", depth: Rgb16, input: Curves, output: Curves, intent: p },
        Scenario { title: "32 bits on curves", depth: Rgba32, input: Curves, output: Curves, intent: p },
        // CMYK profiles
        Scenario { title: "8 bits on CMYK profiles", depth: Cmyk8, input: t1, output: t2, intent: p },
        Scenario { title: "16 bits on CMYK profiles", depth: Cmyk16, input: t1, output: t2, intent: p },
        Scenario { title: "32 bits on CMYK profiles", depth: Cmyk32, input: t1, output: t2, intent: p },
        // gray to gray
        Scenario {
            title: "8 bits on gray-to gray",
            depth: Gray8,
            input: Gray30,
            output: Gray22,
            intent: rel,
        },
        Scenario {
            title: "16 bits on gray-to gray",
            depth: Gray16,
            input: Gray30,
            output: Gray22,
            intent: rel,
        },
        Scenario {
            title: "32 bits on gray-to gray",
            depth: Gray32,
            input: Gray30,
            output: Gray22,
            intent: rel,
        },
        // gray to Lab gray
        Scenario {
            title: "8 bits on gray-to-lab gray",
            depth: Gray8,
            input: Gray22,
            output: GrayLab,
            intent: rel,
        },
        Scenario {
            title: "16 bits on gray-to-lab gray",
            depth: Gray16,
            input: Gray22,
            output: GrayLab,
            intent: rel,
        },
        Scenario {
            title: "32 bits on gray-to-lab gray",
            depth: Gray32,
            input: Gray22,
            output: GrayLab,
            intent: rel,
        },
        // SAME gray to gray
        Scenario {
            title: "8 bits on SAME gray-to-gray",
            depth: Gray8,
            input: Gray22,
            output: Gray22,
            intent: p,
        },
        Scenario {
            title: "16 bits on SAME gray-to-gray",
            depth: Gray16,
            input: Gray22,
            output: Gray22,
            intent: p,
        },
        Scenario {
            title: "32 bits on SAME gray-to-gray",
            depth: Gray32,
            input: Gray22,
            output: Gray22,
            intent: p,
        },
    ]
}

fn e<T, E: core::fmt::Debug>(r: Result<T, E>, what: &str) -> Result<T, String> {
    r.map_err(|x| format!("{what}: {x:?}"))
}

/// C: `Create_AboveRGB` (testcms2.c 367-386).
pub fn create_above_rgb(ctx: &Context) -> Result<Profile, String> {
    let curve = e(ToneCurve::build_gamma(ctx, 2.19921875), "cmsBuildGamma")?;
    let primaries = CieXyYTriple {
        Red: CieXyY { x: 0.64, y: 0.33, Y: 1.0 },
        Green: CieXyY { x: 0.21, y: 0.71, Y: 1.0 },
        Blue: CieXyY { x: 0.15, y: 0.06, Y: 1.0 },
    };
    let d65 = e(white_point_from_temp(6504.0), "cmsWhitePointFromTemp")?;
    e(
        create_rgb_profile(ctx, Some(&d65), Some(&primaries), Some([&curve, &curve, &curve])),
        "cmsCreateRGBProfile",
    )
}

fn gray_gamma(ctx: &Context, g: f64) -> Result<Profile, String> {
    let curve = e(ToneCurve::build_gamma(ctx, g), "cmsBuildGamma")?;
    e(create_gray_profile(ctx, Some(&d50_xyy()), Some(&curve)), "cmsCreateGrayProfile")
}

/// C: `CreateCurves` (testcms2.c 9546-9559).
pub fn create_curves(ctx: &Context) -> Result<Profile, String> {
    let g = e(ToneCurve::build_gamma(ctx, 1.1), "cmsBuildGamma")?;
    let curves = [g.clone(), g.clone(), g];
    e(create_linearization_device_link(ctx, ColorSpaceSig::RGB, &curves), "cmsCreateLinearizationDeviceLink")
}

/// Bytes of a profile as the C driver sees it: a testbed file, or a built-in saved to memory. Built-ins are
/// saved with a zero creation date, so the bytes are reproducible.
pub fn profile_bytes(ctx: &Context, src: Src) -> Result<Vec<u8>, String> {
    if let Src::File(name) = src {
        return std::fs::read(format!("{TESTBED}/{name}")).map_err(|e| format!("{name}: {e}"));
    }
    let p = match src {
        Src::ARgb => create_above_rgb(ctx)?,
        Src::Gray22 => gray_gamma(ctx, 2.2)?,
        Src::Gray30 => gray_gamma(ctx, 3.0)?,
        Src::GrayLab => {
            let mut p = gray_gamma(ctx, 1.0)?;
            p.set_pcs(ColorSpaceSig::LAB);
            p
        }
        Src::Curves => create_curves(ctx)?,
        Src::File(_) => unreachable!(),
    };
    e(p.save_to_vec(&FixedClock(DateTime::default())), "cmsSaveProfileToMem")
}

/// The encoded ICC version word of saved profile bytes (header offset 8).
pub fn encoded_version(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]])
}

/// C: `ComputeConversion` / `DefaultICCintents` (cmscnvrt.c 1148-1154). Perceptual and saturation force BPC
/// on v4 profiles, so the transform needs black-point detection.
pub fn bpc_forced(intent: u32, in_bytes: &[u8], out_bytes: &[u8]) -> bool {
    let perceptual_or_sat = intent == INTENT_PERCEPTUAL || intent == 2;
    perceptual_or_sat && [in_bytes, out_bytes].iter().any(|b| encoded_version(b) >= 0x0400_0000)
}

/// `Transform::new` with `cmsCreateTransform(in, fmt, out, fmt, intent, cmsFLAGS_NOCACHE)`. The transform does
/// not borrow the profiles.
pub fn build_transform(
    ctx: &Context,
    sc: &Scenario,
    in_bytes: &[u8],
    out_bytes: &[u8],
) -> Result<Transform, String> {
    let pin = e(Profile::open_mem(ctx, in_bytes), "open input")?;
    let pout = e(Profile::open_mem(ctx, out_bytes), "open output")?;
    let fmt = sc.depth.format();
    e(Transform::new(ctx, &pin, fmt, Some(&pout), fmt, sc.intent, FLAGS_NOCACHE), "cmsCreateTransform")
}
