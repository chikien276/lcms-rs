//! Test registry for the testbed port (unit `test-registry-fixtures`).
//!
//! Mirrors `main()` of `testbed/testcms2.c`: the ordered table of every `Check(title, fn)` call, the
//! `--exhaustive` / `--chdir` options, the expected default rendering intents, and the `PrintSupportedIntents`
//! output. Each row names the C function it replaces; the test file that ports that function is owned by its
//! own unit, so this table is data only and the rows do not call any test body.
//!
//! Layout rules (PLAN 4.7):
//! * A check that exists in Rust is a `#[test]` in its own unit's file. Exhaustive checks are `#[ignore]`
//!   and run with `cargo test -- --include-ignored` in the nightly job.
//! * The speed tests (`SpeedTest*`) are not rows here. They become criterion benches (PLAN 6.4).
//! * The CMYK relative-colorimetric check is commented out in C and is not a row.
//! * The Windows-only zoo check is not a row; `lcms-std/tests/zoo.rs` covers it (PLAN 6.4).
//! * `CMS_NO_HALF_SUPPORT` is undefined in the reference build, so the two half-float rows are included.
//! * The debug memory plug-in, the mutex checks and the cleanup of temporary profiles are not rows
//!   (PLAN 6.6). `CheckAllocContext` and `CheckMutexPlugin` stay as rows: their Rust forms are smoke tests.
#![allow(dead_code)]

use lcms_core::Context;

/// C: `LCMS_VERSION` (include/lcms2.h). `main()` checks it against `cmsGetEncodedCMMversion()`.
pub const LCMS_VERSION: u32 = 2200;

/// C: the `DoCheckTests` / `DoPluginTests` / `DoSpeedTests` flags of `main()`, reduced to groups.
/// `Base` runs first, unconditionally in C. `Core` is the `DoCheckTests` block. `Plugin` is the `DoPluginTests` block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Base,
    Core,
    Plugin,
}

/// `Check` runs a test body. `Setup` only creates fixtures (C writes test profiles to disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Check,
    Setup,
}

/// One `Check(title, fn)` call of `main()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckSpec {
    /// The title string, trimmed of the C trailing spaces. Printed as the check name in C.
    pub title: &'static str,
    /// The C function name passed to `Check`.
    pub c_fn: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// True for the checks that `main()` runs only under `--exhaustive`.
    pub exhaustive: bool,
}

use Group::{Base, Core, Plugin};

const fn check(title: &'static str, c_fn: &'static str, group: Group) -> CheckSpec {
    CheckSpec { title, c_fn, group, kind: Kind::Check, exhaustive: false }
}

const fn setup(title: &'static str, c_fn: &'static str, group: Group) -> CheckSpec {
    CheckSpec { title, c_fn, group, kind: Kind::Setup, exhaustive: false }
}

const fn exhaustive(title: &'static str, c_fn: &'static str, group: Group) -> CheckSpec {
    CheckSpec { title, c_fn, group, kind: Kind::Check, exhaustive: true }
}

/// Every `Check(...)` call of `main()` in `testbed/testcms2.c`, in C order.
pub const CHECKS: &[CheckSpec] = &[
    check("Base types", "CheckBaseTypes", Base),
    check("endianness", "CheckEndianness", Base),
    check("quick floor", "CheckQuickFloor", Base),
    check("quick floor word", "CheckQuickFloorWord", Base),
    check("Fixed point 15.16 representation", "CheckFixedPoint15_16", Base),
    check("Fixed point 8.8 representation", "CheckFixedPoint8_8", Base),
    check("D50 roundtrip", "CheckD50Roundtrip", Base),
    setup("Creation of test profiles", "CreateTestProfiles", Base),
    check("1D interpolation in 2pt tables", "Check1DLERP2", Core),
    check("1D interpolation in 3pt tables", "Check1DLERP3", Core),
    check("1D interpolation in 4pt tables", "Check1DLERP4", Core),
    check("1D interpolation in 6pt tables", "Check1DLERP6", Core),
    check("1D interpolation in 18pt tables", "Check1DLERP18", Core),
    check("1D interpolation in descending 2pt tables", "Check1DLERP2Down", Core),
    check("1D interpolation in descending 3pt tables", "Check1DLERP3Down", Core),
    check("1D interpolation in descending 6pt tables", "Check1DLERP6Down", Core),
    check("1D interpolation in descending 18pt tables", "Check1DLERP18Down", Core),
    exhaustive("1D interpolation in n tables", "ExhaustiveCheck1DLERP", Core),
    exhaustive("1D interpolation in descending tables", "ExhaustiveCheck1DLERPDown", Core),
    check("3D interpolation Tetrahedral (float)", "Check3DinterpolationFloatTetrahedral", Core),
    check("3D interpolation Trilinear (float)", "Check3DinterpolationFloatTrilinear", Core),
    check("3D interpolation Tetrahedral (16)", "Check3DinterpolationTetrahedral16", Core),
    check("3D interpolation Trilinear (16)", "Check3DinterpolationTrilinear16", Core),
    exhaustive(
        "Exhaustive 3D interpolation Tetrahedral (float)",
        "ExaustiveCheck3DinterpolationFloatTetrahedral",
        Core,
    ),
    exhaustive(
        "Exhaustive 3D interpolation Trilinear  (float)",
        "ExaustiveCheck3DinterpolationFloatTrilinear",
        Core,
    ),
    exhaustive(
        "Exhaustive 3D interpolation Tetrahedral (16)",
        "ExhaustiveCheck3DinterpolationTetrahedral16",
        Core,
    ),
    exhaustive(
        "Exhaustive 3D interpolation Trilinear (16)",
        "ExhaustiveCheck3DinterpolationTrilinear16",
        Core,
    ),
    check("Reverse interpolation 3 -> 3", "CheckReverseInterpolation3x3", Core),
    check("Reverse interpolation 4 -> 3", "CheckReverseInterpolation4x3", Core),
    check("3D interpolation", "Check3Dinterp", Core),
    check("3D interpolation with granularity", "Check3DinterpGranular", Core),
    check("4D interpolation", "Check4Dinterp", Core),
    check("4D interpolation after resampling", "Check4DinterpResampled", Core),
    check("4D interpolation with granularity", "Check4DinterpGranular", Core),
    check("5D interpolation with granularity", "Check5DinterpGranular", Core),
    check("6D interpolation with granularity", "Check6DinterpGranular", Core),
    check("7D interpolation with granularity", "Check7DinterpGranular", Core),
    check("8D interpolation with granularity", "Check8DinterpGranular", Core),
    check("Lab to LCh and back (float only)", "CheckLab2LCh", Core),
    check("Lab to XYZ and back (float only)", "CheckLab2XYZ", Core),
    check("Lab to xyY and back (float only)", "CheckLab2xyY", Core),
    check("Lab V2 encoding", "CheckLabV2encoding", Core),
    check("Lab V4 encoding", "CheckLabV4encoding", Core),
    check("Blackbody radiator", "CheckTemp2CHRM", Core),
    check("Linear gamma curves (16 bits)", "CheckGammaCreation16", Core),
    check("Linear gamma curves (float)", "CheckGammaCreationFlt", Core),
    check("Curve 1.8 (float)", "CheckGamma18", Core),
    check("Curve 2.2 (float)", "CheckGamma22", Core),
    check("Curve 3.0 (float)", "CheckGamma30", Core),
    check("Curve 1.8 (table)", "CheckGamma18Table", Core),
    check("Curve 2.2 (table)", "CheckGamma22Table", Core),
    check("Curve 3.0 (table)", "CheckGamma30Table", Core),
    check("Curve 1.8 (word table)", "CheckGamma18TableWord", Core),
    check("Curve 2.2 (word table)", "CheckGamma22TableWord", Core),
    check("Curve 3.0 (word table)", "CheckGamma30TableWord", Core),
    check("Parametric curves", "CheckParametricToneCurves", Core),
    check("Join curves", "CheckJointCurves", Core),
    check("Join curves descending", "CheckJointCurvesDescending", Core),
    check("Join curves degenerated", "CheckReverseDegenerated", Core),
    check("Join curves sRGB (Float)", "CheckJointFloatCurves_sRGB", Core),
    check("Join curves sRGB (16 bits)", "CheckJoint16Curves_sRGB", Core),
    check("Join curves sigmoidal", "CheckJointCurvesSShaped", Core),
    check("LUT creation & dup", "CheckLUTcreation", Core),
    check("1 Stage LUT", "Check1StageLUT", Core),
    check("2 Stage LUT", "Check2StageLUT", Core),
    check("2 Stage LUT (16 bits)", "Check2Stage16LUT", Core),
    check("3 Stage LUT", "Check3StageLUT", Core),
    check("3 Stage LUT (16 bits)", "Check3Stage16LUT", Core),
    check("4 Stage LUT", "Check4StageLUT", Core),
    check("4 Stage LUT (16 bits)", "Check4Stage16LUT", Core),
    check("5 Stage LUT", "Check5StageLUT", Core),
    check("5 Stage LUT (16 bits)", "Check5Stage16LUT", Core),
    check("6 Stage LUT", "Check6StageLUT", Core),
    check("6 Stage LUT (16 bits)", "Check6Stage16LUT", Core),
    check("Lab to Lab LUT (float only)", "CheckLab2LabLUT", Core),
    check("XYZ to XYZ LUT (float only)", "CheckXYZ2XYZLUT", Core),
    check("Lab to Lab MAT LUT (float only)", "CheckLab2LabMatLUT", Core),
    check("Named Color LUT", "CheckNamedColorLUT", Core),
    check("Usual formatters", "CheckFormatters16", Core),
    check("Floating point formatters", "CheckFormattersFloat", Core),
    check("HALF formatters", "CheckFormattersHalf", Core),
    check("ChangeBuffersFormat", "CheckChangeBufferFormat", Core),
    check("Multilocalized Unicode", "CheckMLU", Core),
    check("Multilocalized Unicode (II)", "CheckMLU_UTF8", Core),
    check("Named color lists", "CheckNamedColorList", Core),
    setup("Create named color profile", "CreateNamedColorProfile", Core),
    check("Profile creation", "CheckProfileCreation", Core),
    check("Header version", "CheckVersionHeaderWriting", Core),
    check("Multilocalized profile", "CheckMultilocalizedProfile", Core),
    check("Error reporting on bad profiles", "CheckErrReportingOnBadProfiles", Core),
    check("Error reporting on bad transforms", "CheckErrReportingOnBadTransforms", Core),
    check("Curves only transforms", "CheckCurvesOnlyTransforms", Core),
    check("Float Lab->Lab transforms", "CheckFloatLabTransforms", Core),
    check("Encoded Lab->Lab transforms", "CheckEncodedLabTransforms", Core),
    check("Stored identities", "CheckStoredIdentities", Core),
    check("Matrix-shaper transform (float)", "CheckMatrixShaperXFORMFloat", Core),
    check("Matrix-shaper transform (16 bits)", "CheckMatrixShaperXFORM16", Core),
    check("Matrix-shaper transform (8 bits)", "CheckMatrixShaperXFORM8", Core),
    check("Primaries of sRGB", "CheckRGBPrimaries", Core),
    check("Known values across matrix-shaper", "Chack_sRGB_Float", Core),
    check("Gray input profile", "CheckInputGray", Core),
    check("Gray Lab input profile", "CheckLabInputGray", Core),
    check("Gray output profile", "CheckOutputGray", Core),
    check("Gray Lab output profile", "CheckLabOutputGray", Core),
    check("Matrix-shaper proofing transform (float)", "CheckProofingXFORMFloat", Core),
    check("Matrix-shaper proofing transform (16 bits)", "CheckProofingXFORM16", Core),
    check("Gamut check", "CheckGamutCheck", Core),
    check("CMYK roundtrip on perceptual transform", "CheckCMYKRoundtrip", Core),
    check("CMYK perceptual transform", "CheckCMYKPerceptual", Core),
    check("Black ink only preservation", "CheckKOnlyBlackPreserving", Core),
    check("Black plane preservation", "CheckKPlaneBlackPreserving", Core),
    check("Deciding curve types", "CheckV4gamma", Core),
    check("Black point detection", "CheckBlackPoint", Core),
    check("TAC detection", "CheckTAC", Core),
    check("CGATS parser", "CheckCGATS", Core),
    check("CGATS parser on junk", "CheckCGATS2", Core),
    check("CGATS parser on overflow", "CheckCGATS_Overflow", Core),
    check("PostScript generator", "CheckPostScript", Core),
    check("Segment maxima GBD", "CheckGBD", Core),
    check("MD5 digest", "CheckMD5", Core),
    check("Linking", "CheckLinking", Core),
    check("floating point tags on XYZ", "CheckFloatXYZ", Core),
    check("RGB->Lab->RGB with alpha on FLT", "ChecksRGB2LabFLT", Core),
    check("Parametric curve on Rec709", "CheckParametricRec709", Core),
    check("Floating Point sampled curve with non-zero start", "CheckFloatSamples", Core),
    check("Floating Point segmented curve with short sampled segment", "CheckFloatSegments", Core),
    check("Read RAW tags", "CheckReadRAW", Core),
    check("Check MetaTag", "CheckMeta", Core),
    check("Null transform on floats", "CheckFloatNULLxform", Core),
    check("Set free a tag", "CheckRemoveTag", Core),
    check("Matrix simplification", "CheckMatrixSimplify", Core),
    check("Planar 8 optimization", "CheckPlanar8opt", Core),
    check("Planar float to int16", "CheckPlanarFloat2int", Core),
    check("Planar half to int8", "CheckPlanarHalf2int8", Core),
    check("Planar Lab double from int16", "CheckPlanarLabDoubleFrom16", Core),
    check("Swap endian feature", "CheckSE", Core),
    check("Transform line stride RGB", "CheckTransformLineStride", Core),
    check("Forged MPE profile", "CheckForgedMPE", Core),
    check("Proofing intersection", "CheckProofingIntersection", Core),
    check("Empty MLUC", "CheckEmptyMLUC", Core),
    check("sRGB round-trips", "Check_sRGB_Rountrips", Core),
    check("OkLab color space", "Check_OkLab", Core),
    check("OkLab color space (2)", "Check_OkLab2", Core),
    check("centering of Lab16", "CheckCenteringOfLab", Core),
    check("Gamma space detection", "CheckGammaSpaceDetection", Core),
    check("Unbounded mode w/ integer output", "CheckIntToFloatTransform", Core),
    check("Corrupted built-in by using cmsWriteRawTag", "CheckInducedCorruption", Core),
    check("Bad CGATS file", "CheckBadCGATS", Core),
    check("Saving linearization devicelink", "CheckSaveLinearizationDevicelink", Core),
    check("Gamut check on floats", "CheckGamutCheckFloats", Core),
    check("Context memory handling", "CheckAllocContext", Plugin),
    check("Simple context functionality", "CheckSimpleContext", Plugin),
    check("Alarm codes context", "CheckAlarmColorsContext", Plugin),
    check("Adaptation state context", "CheckAdaptationStateContext", Plugin),
    check("1D interpolation plugin", "CheckInterp1DPlugin", Plugin),
    check("3D interpolation plugin", "CheckInterp3DPlugin", Plugin),
    check("Parametric curve plugin", "CheckParametricCurvePlugin", Plugin),
    check("Formatters plugin", "CheckFormattersPlugin", Plugin),
    check("Tag type plugin", "CheckTagTypePlugin", Plugin),
    check("MPE type plugin", "CheckMPEPlugin", Plugin),
    check("Optimization plugin", "CheckOptimizationPlugin", Plugin),
    check("Rendering intent plugin", "CheckIntentPlugin", Plugin),
    check("Full transform plugin", "CheckTransformPlugin", Plugin),
    check("Mutex plugin", "CheckMutexPlugin", Plugin),
    check("Double from float", "CheckMethodPackDoublesFromFloat", Plugin),
    check("Header plugin", "CheckHeaderPlugin", Plugin),
    check("Profile user data", "CheckProfileUserData", Plugin),
];

/// Command-line options of `main()`. C accepts exactly `--exhaustive` (argc == 2) or `--chdir <dir>` (argc == 3),
/// and ignores everything else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// C: `Exhaustive`. Enables the `exhaustive` rows.
    pub exhaustive: bool,
    /// C: `CHDIR(argv[2])`. The C tests read fixtures from the working directory. Rust embeds the fixtures
    /// (`common::fixture`), so the value is recorded and has no effect.
    pub chdir: Option<String>,
}

/// Parses the arguments after the program name, with the same argc rules as C `main()`.
pub fn parse_args(args: &[&str]) -> Options {
    let mut o = Options::default();
    match args {
        ["--exhaustive"] => o.exhaustive = true,
        ["--chdir", dir] => o.chdir = Some((*dir).to_string()),
        _ => {}
    }
    o
}

/// True when `main()` would run this row under `opts`. Exhaustive rows need `--exhaustive`.
pub fn should_run(spec: &CheckSpec, opts: &Options) -> bool {
    !spec.exhaustive || opts.exhaustive
}

/// C: `cmsGetSupportedIntents` on the default context. The defaults come first, in `DefaultIntents` order
/// (src/cmscnvrt.c lines 84-93). Plug-in intents follow; the default context has none.
pub const DEFAULT_INTENTS: &[(u32, &str)] = &[
    (0, "Perceptual"),
    (1, "Relative colorimetric"),
    (2, "Saturation"),
    (3, "Absolute colorimetric"),
    (10, "Perceptual preserving black ink"),
    (11, "Relative colorimetric preserving black ink"),
    (12, "Saturation preserving black ink"),
    (13, "Perceptual preserving black plane"),
    (14, "Relative colorimetric preserving black plane"),
    (15, "Saturation preserving black plane"),
];

/// C: `PrintSupportedIntents` output format: a header line, one `\t<code> - <description>` line per intent,
/// then a blank line (printf calls in testcms2.c).
pub fn format_supported_intents<S: AsRef<str>>(intents: &[(u32, S)]) -> String {
    let mut out = String::from("Supported intents:\n");
    for (code, desc) in intents {
        out.push_str(&format!("\t{code} - {}\n", desc.as_ref()));
    }
    out.push('\n');
    out
}

/// C: `PrintSupportedIntents()`. Returns the text that C prints to stdout.
pub fn print_supported_intents(ctx: &Context) -> String {
    let list = lcms_core::intents::registry::supported_intents(ctx);
    format_supported_intents(&list)
}
