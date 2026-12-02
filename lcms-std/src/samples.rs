//! Logic of the v2 sample programs in `utils/samples/`: `roundtrip.c`, `vericc.c`, `wtpt.c` and `mktiff8.c`.
//! Unit: samples-tools. The binaries live in `lcms-std/examples/` and are thin wrappers over this module, so the
//! differential tests in lcms-diff can drive the same code the samples run.
//!
//! Output text is produced with [`lcms_core::cfmt`], which matches the C `printf` conversions.
//!
//! DIVERGENCE(samples-tools): `wtpt.c` dereferences the NULL result of `cmsReadTag` when the profile has no
//! MediaWhitePointTag. [`read_white_point`] returns an error instead.
use crate::cli::support::c_atof;
use crate::io::{close_profile, open_profile_from_file, save_profile_to_file};
use lcms_core::cfmt::{fmt_g, format_f64, Spec};
use lcms_core::context::Context;
use lcms_core::error::{Error, ErrorCode, Result};
use lcms_core::format::TYPE_RGB_8;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::Clock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::math;
use lcms_core::named::Mlu;
use lcms_core::pcs::delta::lab_to_lch;
use lcms_core::pcs::lab::xyz_to_lab;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, FLAGS_NOOPTIMIZE, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieLCh, CieLab, CieXyz};
use lcms_core::xform::Transform;
use std::fs;

// ------------------------------------------------------------------------------------------------------------------
// roundtrip.c

/// C: `VecDist`. Euclidean distance between two RGB8 triples. The sum is `(r*r + g*g) + b*b`, as in C.
pub fn vec_dist(bin: [u8; 3], bout: [u8; 3]) -> f64 {
    let rdist = math::fabs(bout[0] as f64 - bin[0] as f64);
    let gdist = math::fabs(bout[1] as f64 - bin[1] as f64);
    let bdist = math::fabs(bout[2] as f64 - bin[2] as f64);
    math::sqrt(rdist * rdist + gdist * gdist + bdist * bdist)
}

/// The running sums of `roundtrip.c` `main`: `SumX`, `SumX2`, `Peak` and `n`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundtripStats {
    pub sum_x: f64,
    pub sum_x2: f64,
    pub peak: f64,
    pub n: f64,
}

impl RoundtripStats {
    /// C: one iteration of the inner loop (`SumX += err; SumX2 += err * err; n += 1.0; if (err > Peak) ...`).
    pub fn add(&mut self, err: f64) {
        self.sum_x += err;
        self.sum_x2 += err * err;
        self.n += 1.0;
        if err > self.peak {
            self.peak = err;
        }
    }

    /// C: `SumX / n`.
    pub fn average(&self) -> f64 {
        self.sum_x / self.n
    }

    /// C: `Peak`.
    pub fn max(&self) -> f64 {
        self.peak
    }

    /// C: `sqrt((n*SumX2 - SumX * SumX) / (n*(n-1)))`.
    pub fn std(&self) -> f64 {
        let n = self.n;
        math::sqrt((n * self.sum_x2 - self.sum_x * self.sum_x) / (n * (n - 1.0)))
    }
}

/// The `%g` lines `roundtrip` prints at the end: `Average`, `Max` and `Std` (two spaces after `Std`).
pub fn roundtrip_report(st: &RoundtripStats) -> String {
    format!(
        "Average {}\nMax {}\nStd  {}\n",
        fmt_g(st.average(), 6),
        fmt_g(st.max(), 6),
        fmt_g(st.std(), 6)
    )
}

/// One pixel of the `roundtrip` loop: transform `rgb` and return its distance to the result.
fn roundtrip_one(xform: &Transform, rgb: [u8; 3]) -> f64 {
    let mut out = [0u8; 3];
    xform.apply(&rgb, &mut out, 1);
    vec_dist(rgb, out)
}

/// The inner accumulation of `roundtrip.c`, over the given RGB triples in order.
pub fn roundtrip_over<I: IntoIterator<Item = [u8; 3]>>(xform: &Transform, samples: I) -> RoundtripStats {
    let mut st = RoundtripStats::default();
    for rgb in samples {
        st.add(roundtrip_one(xform, rgb));
    }
    st
}

/// C: the full 256^3 sweep of `roundtrip` `main`. `on_red_plane(r)` runs before each red plane, where C prints
/// `"%d  \r"`.
pub fn roundtrip_full(xform: &Transform, mut on_red_plane: impl FnMut(u32)) -> RoundtripStats {
    let mut st = RoundtripStats::default();
    for r in 0..256u32 {
        on_red_plane(r);
        for g in 0..256u32 {
            for b in 0..256u32 {
                st.add(roundtrip_one(xform, [r as u8, g as u8, b as u8]));
            }
        }
    }
    st
}

/// C: `cmsCreateTransform(h, TYPE_RGB_8, h, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC, cmsFLAGS_NOOPTIMIZE)`, the
/// transform `roundtrip` runs.
pub fn roundtrip_transform(ctx: &Context, p: &Profile) -> Result<Transform> {
    Transform::new(
        ctx,
        p,
        TYPE_RGB_8,
        Some(p),
        TYPE_RGB_8,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_NOOPTIMIZE,
    )
}

// ------------------------------------------------------------------------------------------------------------------
// vericc.c

/// Result of checking the `--r<version>` argument of `vericc`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VersionArg {
    /// Not `--r...`. C prints the usage text.
    Usage,
    /// `--r` with nothing after it. C prints `Wrong version number`.
    MissingNumber,
    /// The version, as `atof` reads the text after `--r`.
    Version(f64),
}

/// C: the argument handling of `vericc` `main`: `strncmp(ptr, "--r", 3)`, the empty-number test, then `atof(ptr)`.
pub fn parse_version_arg(arg: &str) -> VersionArg {
    let Some(rest) = arg.strip_prefix("--r") else {
        return VersionArg::Usage;
    };
    if rest.is_empty() {
        VersionArg::MissingNumber
    } else {
        VersionArg::Version(c_atof(rest))
    }
}

/// The usage text of `vericc` (C `PrintUsage`, stderr).
pub const VERICC_USAGE: &str = "Sets profile version\n\nUsage: vericc --r<version> iccprofile.icc\n";

/// C: the temporary file `vericc` writes in the working directory.
pub const VERICC_TMP_NAME: &str = "$$tmp.icc";

/// C: the file part of `vericc` `main`. The profile is opened (the only step that can fail, and the error is
/// returned), its version is set, it is saved to `$$tmp.icc`, closed, the original is removed and the temporary
/// file renamed over it. The save, remove and rename results are ignored, as in C.
pub fn rewrite_profile_version(ctx: &Context, path: &str, version: f64, clock: &dyn Clock) -> Result<()> {
    let mut p = open_profile_from_file(ctx, path, "r", clock)?;
    p.set_version(version);
    let _ = save_profile_to_file(&p, VERICC_TMP_NAME, clock);
    let _ = close_profile(p, clock);
    let _ = fs::remove_file(path);
    let _ = fs::rename(VERICC_TMP_NAME, path);
    Ok(())
}

// ------------------------------------------------------------------------------------------------------------------
// wtpt.c

/// The `-l`, `-c` and `-x` switches of `wtpt`. The default shows XYZ only, as in C.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowFlags {
    /// C: `lShowXYZ` (cleared by `-x`).
    pub xyz: bool,
    /// C: `lShowLab` (set by `-l`).
    pub lab: bool,
    /// C: `lShowLCh` (set by `-c`).
    pub lch: bool,
}

impl Default for ShowFlags {
    fn default() -> Self {
        Self { xyz: true, lab: false, lch: false }
    }
}

/// C: the value `ShowWhitePoint` derives from a white point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhitePointReport {
    pub xyz: CieXyz,
    pub lab: CieLab,
    pub lch: CieLCh,
    /// C: `Ssens`.
    pub sens: f64,
}

/// C: the computation at the top of `ShowWhitePoint`. Lab uses the D50 white point (`cmsXYZ2Lab(NULL, ...)`).
pub fn white_point_report(wt: &CieXyz) -> WhitePointReport {
    let lab = xyz_to_lab(None, wt);
    let lch = lab_to_lch(&lab);
    // C: Ssens = (LCh.C * 100.0 ) / sqrt(LCh.C*LCh.C + LCh.L * LCh.L)
    let sens = (lch.C * 100.0) / math::sqrt(lch.C * lch.C + lch.L * lch.L);
    WhitePointReport { xyz: *wt, lab, lch, sens }
}

/// C: `printf` with a `%<width>.<prec>f` conversion.
fn fmt_fixed(v: f64, width: usize, prec: usize) -> String {
    format_f64(&Spec { width, ..Spec::with_prec(prec, b'f') }, v)
}

/// C: the printing part of `ShowWhitePoint`. Lines are `XYZ=(%3.1f, %3.1f, %3.1f)`, `Lab=(%3.3f, ...)`,
/// `LCh=(%3.3f, ...)` (each only if its flag is set) and always `Sens = %f`.
pub fn format_white_point(wt: &CieXyz, show: ShowFlags) -> String {
    let r = white_point_report(wt);
    let mut out = String::new();
    if show.xyz {
        out.push_str(&format!(
            "XYZ=({}, {}, {})\n",
            fmt_fixed(wt.X, 3, 1),
            fmt_fixed(wt.Y, 3, 1),
            fmt_fixed(wt.Z, 3, 1)
        ));
    }
    if show.lab {
        out.push_str(&format!(
            "Lab=({}, {}, {})\n",
            fmt_fixed(r.lab.L, 3, 3),
            fmt_fixed(r.lab.a, 3, 3),
            fmt_fixed(r.lab.b, 3, 3)
        ));
    }
    if show.lch {
        out.push_str(&format!(
            "LCh=({}, {}, {})\n",
            fmt_fixed(r.lch.L, 3, 3),
            fmt_fixed(r.lch.C, 3, 3),
            fmt_fixed(r.lch.h, 3, 3)
        ));
    }
    out.push_str(&format!("Sens = {}\n", fmt_fixed(r.sens, 0, 6)));
    out
}

/// C: the text `Help()` writes to stderr. `LCMS_VERSION / 1000.0` is printed with `%2.2f`.
pub fn wtpt_help_text() -> String {
    let version = fmt_fixed(lcms_core::sig::LCMS_VERSION as f64 / 1000.0, 0, 2);
    let mut s = String::new();
    s.push_str(&format!("little CMS ICC white point utility - v3 [LittleCMS {}]\n", version));
    s.push_str("usage: wtpt [flags] [<ICC profile>]\n\n");
    s.push_str("flags:\n\n");
    s.push_str("-l - CIE Lab\n");
    s.push_str("-c - CIE LCh\n");
    s.push_str("-x - Don't show XYZ\n");
    s.push_str("\nIf no parameters are given, then this program will\n");
    s.push_str("ask for XYZ value of media white. If parameter given, it must be\n");
    s.push_str("the profile to inspect.\n\n");
    s.push_str(
        "This program is intended to be a demo of the little cms\n\
         engine. Both lcms and this program are freeware. You can\n\
         obtain both in source code at http://www.littlecms.com\n\
         For suggestions, comments, bug reports etc. send mail to\n\
         info@littlecms.com\n\n",
    );
    s
}

/// C: `cmsReadTag(h, cmsSigMediaWhitePointTag)`, which `wtpt` then uses without a check.
/// A missing or differently typed tag is an error here.
// DIVERGENCE(samples-tools): C dereferences the NULL tag pointer (undefined behaviour). Rust returns `Err`.
pub fn read_white_point(p: &Profile) -> Result<CieXyz> {
    match p.read_tag(TagSig::MEDIA_WHITE_POINT)? {
        Some(v) => match &*v {
            TagValue::Xyz(x) => Ok(*x),
            _ => Err(Error::new(ErrorCode::Undefined, "Media white point tag has an unexpected type")),
        },
        None => Err(Error::new(ErrorCode::Undefined, "Media white point tag not found")),
    }
}

// ------------------------------------------------------------------------------------------------------------------
// mktiff8.c

/// C: `DecodeAbTIFF`. Maps the a/b byte value (0..255) to the signed range.
pub fn decode_ab_tiff(ab: f64) -> f64 {
    if ab <= 128.0 {
        ab + 127.0
    } else {
        ab - 127.0
    }
}

/// C: `CreateStep`. A 4096-entry 16-bit table of `DecodeAbTIFF(i * 255 / 4095)`.
pub fn create_step(ctx: &Context) -> Result<ToneCurve> {
    let mut table = vec![0u16; 4096];
    for (i, slot) in table.iter_mut().enumerate() {
        let a = (i as f64) * 255.0 / 4095.0;
        let a = decode_ab_tiff(a);
        *slot = math::floor(a * 257.0 + 0.5) as u16;
    }
    ToneCurve::build_tabulated16(ctx, &table)
}

/// C: `CreateLinear`. A two-entry identity curve `{0, 0xffff}`.
pub fn create_linear(ctx: &Context) -> Result<ToneCurve> {
    ToneCurve::build_tabulated16(ctx, &[0, 0xffff])
}

/// C: `SetTextTags`. Writes the description and copyright in `en`/`US`. Returns false on the first failure.
pub fn set_text_tags(p: &mut Profile) -> bool {
    let mut description = Mlu::alloc(1);
    let mut copyright = Mlu::alloc(1);
    if !description.set_ascii(b"en", b"US", b"Little cms Tiff8 CIELab") {
        return false;
    }
    if !copyright.set_ascii(b"en", b"US", b"Copyright (c) Marti Maria, 2010. All rights reserved.") {
        return false;
    }
    if p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(description))).is_err() {
        return false;
    }
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(copyright))).is_ok()
}

/// C: the profile part of `mktiff8` `main`. A Lab-to-Lab link profile (v4.2) whose AToB0 is one 3-channel tone
/// curve stage: the linear curve for channel 0 and [`create_step`] for channels 1 and 2. Errors from the tag writes
/// are ignored, as in C.
pub fn create_tiff8_lab_link(ctx: &Context, clock: &dyn Clock) -> Result<Profile> {
    let lin = create_linear(ctx)?;
    let step = create_step(ctx)?;
    let pre_linear = [lin, step.clone(), step];

    let stage = Stage::alloc_tone_curves(ctx, 3, Some(&pre_linear))?;
    let mut atob0 = Pipeline::new(3, 3)?;
    atob0.insert_stage(StageLoc::Begin, stage)?;

    let mut p = Profile::placeholder_with_clock(ctx, clock);
    p.set_color_space(ColorSpaceSig::LAB);
    p.set_pcs(ColorSpaceSig::LAB);
    p.set_device_class(ProfileClassSig::LINK);
    p.set_version(4.2);
    let _ = p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(atob0)));
    let _ = set_text_tags(&mut p);
    Ok(p)
}

/// The file name `mktiff8` writes.
pub const TIFF8_FILE_NAME: &str = "lcmstiff8.icm";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::SystemClock;
    use lcms_core::io::FixedClock;
    use lcms_core::types::DateTime;
    use lcms_core::virt::rgb::create_srgb_profile_with_clock;

    #[test]
    fn vec_dist_hand_values() {
        assert_eq!(vec_dist([0, 0, 0], [3, 4, 0]), 5.0);
        assert_eq!(vec_dist([10, 20, 30], [10, 20, 30]), 0.0);
        assert_eq!(vec_dist([0, 0, 0], [0, 0, 0]), 0.0);
        let d = vec_dist([0, 0, 0], [255, 255, 255]);
        assert_eq!(d, math::sqrt(3.0 * 255.0 * 255.0));
    }

    #[test]
    fn stats_two_values() {
        let mut st = RoundtripStats::default();
        st.add(1.0);
        st.add(3.0);
        assert_eq!(st.average(), 2.0);
        assert_eq!(st.max(), 3.0);
        assert_eq!(st.std(), math::sqrt(2.0));
    }

    #[test]
    fn report_format() {
        let mut st = RoundtripStats::default();
        st.add(1.0);
        st.add(3.0);
        assert_eq!(roundtrip_report(&st), "Average 2\nMax 3\nStd  1.41421\n");
    }

    #[test]
    fn version_arg_parsing() {
        assert_eq!(parse_version_arg("--r4.3"), VersionArg::Version(4.3));
        assert_eq!(parse_version_arg("--r2.1x"), VersionArg::Version(2.1));
        assert_eq!(parse_version_arg("--r"), VersionArg::MissingNumber);
        assert_eq!(parse_version_arg("-r4"), VersionArg::Usage);
        assert_eq!(parse_version_arg("4.2"), VersionArg::Usage);
    }

    #[test]
    fn white_point_d50_lines() {
        let d50 = lcms_core::types::D50_XYZ;
        let text = format_white_point(&d50, ShowFlags::default());
        assert_eq!(text.lines().next(), Some("XYZ=(1.0, 1.0, 0.8)"));
        assert!(text.ends_with('\n'));
        assert!(text.lines().last().unwrap().starts_with("Sens = "));
        assert_eq!(text.lines().count(), 2);
        let all = format_white_point(&d50, ShowFlags { xyz: true, lab: true, lch: true });
        assert_eq!(all.lines().count(), 4);
        assert!(all.lines().nth(1).unwrap().starts_with("Lab=("));
        assert!(all.lines().nth(2).unwrap().starts_with("LCh=("));
    }

    #[test]
    fn help_shows_version() {
        assert!(wtpt_help_text().starts_with("little CMS ICC white point utility - v3 [LittleCMS 2.20]\n"));
    }

    #[test]
    fn tiff8_link_shape() {
        let ctx = Context::new();
        let clock = FixedClock(DateTime::default());
        let p = create_tiff8_lab_link(&ctx, &clock).unwrap();
        assert_eq!(p.device_class(), ProfileClassSig::LINK);
        assert_eq!(p.color_space(), ColorSpaceSig::LAB);
        assert_eq!(p.pcs(), ColorSpaceSig::LAB);
        assert_eq!(p.version(), 4.2);
        let lut = p.read_tag(TagSig::A_TO_B0).unwrap().unwrap();
        match &*lut {
            TagValue::Lut(pl) => {
                assert_eq!(pl.input_channels(), 3);
                assert_eq!(pl.output_channels(), 3);
            }
            _ => panic!("AToB0 is not a pipeline"),
        }
    }

    #[test]
    fn vericc_rewrites_version_in_place() {
        let ctx = Context::new();
        let clock = SystemClock;
        let srgb = create_srgb_profile_with_clock(&ctx, &clock).unwrap();
        let bytes = srgb.save_to_vec(&clock).unwrap();
        // vericc renames `$$tmp.icc` (in the working directory) over the target, as C does; `rename` cannot cross
        // filesystems, so the target must live in the working directory too, not in temp_dir.
        let path = std::env::current_dir().unwrap().join("lcms_samples_vericc_test.icc");
        fs::write(&path, &bytes).unwrap();
        let path_str = path.to_str().unwrap();
        rewrite_profile_version(&ctx, path_str, 4.3, &clock).unwrap();
        let out = fs::read(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(&out[8..10], &[0x04, 0x30]);
        assert_eq!(out.len(), bytes.len());
        assert!(rewrite_profile_version(&ctx, "/nonexistent/none.icc", 4.3, &clock).is_err());
    }
}
