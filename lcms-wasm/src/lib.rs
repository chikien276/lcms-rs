//! wasm-bindgen JS API for `lcms-core` (unit `wasm-api`, PLAN 2.3).
//!
//! Idiomatic JS surface (camelCase, `Profile`/`Transform`/`It8`/`Cam02` classes, `fromBytes` constructors, errors as
//! JS `Error` objects with a numeric `code`). There are no C-name aliases (DECISIONS 2026-12-01, Q4); the C typos
//! (`Paralellization` ...) therefore have no JS counterpart either.
//!
//! Everything below is plain Rust over `lcms_core` and compiles natively, so the logic is unit-tested with
//! `cargo test`. Only the JS glue (error objects, `console.warn`, `Date`) is guarded by `target_arch = "wasm32"`.
#![allow(clippy::new_without_default)]

mod consts;

use std::rc::Rc;
use std::sync::Arc;

use js_sys::{Array, Float32Array, Object, Reflect, Uint16Array, Uint8Array};
use wasm_bindgen::prelude::*;

use lcms_core::cam02::{Cam02 as CoreCam02, Surround, ViewingConditions};
use lcms_core::cgats::types::It8 as CoreIt8;
use lcms_core::error::{Error, ErrorCode, LogSink};
use lcms_core::format::PixelFormat;
use lcms_core::gamma::ToneCurve;
use lcms_core::iccio::info::{self, InfoType};
use lcms_core::io::Clock;
use lcms_core::pcs::delta;
use lcms_core::pcs::lab::{lab_to_xyz, xyz_to_lab};
use lcms_core::profile::Profile as CoreProfile;
use lcms_core::types::{CieLab, CieXyY, CieXyYTriple, CieXyz, DateTime};
use lcms_core::xform::Transform as CoreTransform;
use lcms_core::{samp, virt, Context, ContextBuilder};

type JsResult<T> = Result<T, JsValue>;
type CoreResult<T> = lcms_core::Result<T>;

// ---------------------------------------------------------------------------------------------------------------
// Errors, clock, log sink
// ---------------------------------------------------------------------------------------------------------------

/// Builds the JS `Error` `{name: "LcmsError", code, message}`. C: `cmsSignalError`.
pub fn to_js_error(e: Error) -> JsValue {
    let err = js_sys::Error::new(&e.msg);
    err.set_name("LcmsError");
    let _ = Reflect::set(&err, &"code".into(), &JsValue::from_f64(e.code as u32 as f64));
    err.into()
}

fn js<T>(r: CoreResult<T>) -> JsResult<T> {
    r.map_err(to_js_error)
}

fn range_err(msg: impl Into<std::borrow::Cow<'static, str>>) -> JsValue {
    to_js_error(Error::new(ErrorCode::Range, msg))
}

/// `Clock` over `Date` (D13). Off wasm32 it returns the zero date, so native tests are deterministic.
#[derive(Clone, Copy, Debug, Default)]
pub struct JsDateClock;

impl Clock for JsDateClock {
    #[cfg(target_arch = "wasm32")]
    fn now_utc(&self) -> DateTime {
        let d = js_sys::Date::new_0();
        DateTime {
            year: d.get_utc_full_year() as u16,
            month: d.get_utc_month() as u16 + 1,
            day: d.get_utc_date() as u16,
            hours: d.get_utc_hours() as u16,
            minutes: d.get_utc_minutes() as u16,
            seconds: d.get_utc_seconds() as u16,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn now_utc(&self) -> DateTime {
        DateTime::default()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = warn)]
    fn console_warn(s: &str);
}

/// Non-fatal diagnostics go to `console.warn`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConsoleSink;

impl LogSink for ConsoleSink {
    fn log(&self, code: ErrorCode, msg: &str) {
        #[cfg(target_arch = "wasm32")]
        console_warn(&format!("lcms2 [{:?}]: {}", code, msg));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (code, msg);
    }
}

thread_local! {
    static CONTEXT: Context = ContextBuilder::new()
        .log_sink(Arc::new(ConsoleSink))
        .build()
        .unwrap_or_default();
}

fn ctx() -> Context {
    CONTEXT.with(|c| c.clone())
}

fn xyy(v: &[f64]) -> CoreResult<CieXyY> {
    match v {
        [x, y, yy] => Ok(CieXyY { x: *x, y: *y, Y: *yy }),
        _ => Err(Error::new(ErrorCode::Range, "a xyY white point is [x, y, Y]")),
    }
}

fn opt_xyy(v: Option<Vec<f64>>) -> CoreResult<Option<CieXyY>> {
    v.as_deref().map(xyy).transpose()
}

fn fourcc(sig: u32) -> String {
    sig.to_be_bytes().iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect()
}

fn parse_fourcc(s: &str) -> CoreResult<u32> {
    let b = s.as_bytes();
    if b.len() != 4 {
        return Err(Error::new(ErrorCode::Range, "a signature is exactly 4 ASCII characters"));
    }
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

// ---------------------------------------------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------------------------------------------

/// A frozen object holding `TYPE_*` pixel formats, `INTENT_*`, `FLAGS_*` and the `USED_AS_*` directions.
#[wasm_bindgen(js_name = constants)]
pub fn constants() -> JsValue {
    let o = Object::new();
    let put = |k: &str, v: u32| {
        let _ = Reflect::set(&o, &k.into(), &JsValue::from_f64(v as f64));
    };
    for (k, v) in consts::pixel_format_consts().iter().chain(consts::sig_consts()) {
        put(k, *v);
    }
    put("USED_AS_INPUT", info::LCMS_USED_AS_INPUT);
    put("USED_AS_OUTPUT", info::LCMS_USED_AS_OUTPUT);
    put("USED_AS_PROOF", info::LCMS_USED_AS_PROOF);
    put("INFO_DESCRIPTION", 0);
    put("INFO_MANUFACTURER", 1);
    put("INFO_MODEL", 2);
    put("INFO_COPYRIGHT", 3);
    put("LCMS_VERSION", lcms_core::sig::LCMS_VERSION);
    Object::freeze(&o);
    o.into()
}

/// `LCMS_VERSION` of the ported library (2200).
#[wasm_bindgen(js_name = version)]
pub fn version() -> u32 {
    lcms_core::sig::LCMS_VERSION
}

// ---------------------------------------------------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------------------------------------------------

/// An ICC profile. Cheap to clone on the Rust side, so it can be passed in arrays (`Transform.multi`).
#[wasm_bindgen]
#[derive(Clone)]
pub struct Profile {
    inner: Rc<CoreProfile>,
}

impl Profile {
    fn wrap(p: CoreProfile) -> Profile {
        Profile { inner: Rc::new(p) }
    }
}

fn gamma_curves(gamma: &[f64]) -> CoreResult<[ToneCurve; 3]> {
    if gamma.len() != 3 {
        return Err(Error::new(ErrorCode::Range, "gamma needs 3 values"));
    }
    let c = ctx();
    Ok([ToneCurve::build_gamma(&c, gamma[0])?, ToneCurve::build_gamma(&c, gamma[1])?, ToneCurve::build_gamma(&c, gamma[2])?])
}

#[wasm_bindgen]
impl Profile {
    /// C: `cmsOpenProfileFromMemTHR`.
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(bytes: &[u8]) -> JsResult<Profile> {
        js(CoreProfile::open_mem(&ctx(), bytes).map(Profile::wrap))
    }

    /// C: `cmsCreate_sRGBProfileTHR`.
    pub fn srgb() -> JsResult<Profile> {
        js(virt::rgb::create_srgb_profile_with_clock(&ctx(), &JsDateClock).map(Profile::wrap))
    }

    /// C: `cmsCreateLab4ProfileTHR`. `whitePoint` is `[x, y, Y]`; omitted means D50.
    pub fn lab4(white_point: Option<Vec<f64>>) -> JsResult<Profile> {
        let wp = js(opt_xyy(white_point))?;
        js(virt::simple::create_lab4_profile_with_clock(&ctx(), &JsDateClock, wp.as_ref()).map(Profile::wrap))
    }

    /// C: `cmsCreateLab2ProfileTHR`.
    pub fn lab2(white_point: Option<Vec<f64>>) -> JsResult<Profile> {
        let wp = js(opt_xyy(white_point))?;
        js(virt::simple::create_lab2_profile_with_clock(&ctx(), &JsDateClock, wp.as_ref()).map(Profile::wrap))
    }

    /// C: `cmsCreateXYZProfileTHR`.
    pub fn xyz() -> JsResult<Profile> {
        js(virt::simple::create_xyz_profile_with_clock(&ctx(), &JsDateClock).map(Profile::wrap))
    }

    /// C: `cmsCreateOkLabProfileTHR`.
    #[wasm_bindgen(js_name = okLab)]
    pub fn ok_lab() -> JsResult<Profile> {
        js(virt::oklab::create_oklab_profile_with_clock(&ctx(), &JsDateClock).map(Profile::wrap))
    }

    /// C: `cmsCreateGrayProfileTHR` with a pure gamma curve. `whitePoint` is `[x, y, Y]`.
    pub fn gray(white_point: Vec<f64>, gamma: f64) -> JsResult<Profile> {
        let wp = js(xyy(&white_point))?;
        let curve = js(ToneCurve::build_gamma(&ctx(), gamma))?;
        js(virt::simple::create_gray_profile_with_clock(&ctx(), &JsDateClock, Some(&wp), Some(&curve)).map(Profile::wrap))
    }

    /// C: `cmsCreateRGBProfileTHR`. `whitePoint` is `[x, y, Y]`, `primaries` is `[rx, ry, gx, gy, bx, by]`,
    /// `gamma` is one exponent per channel.
    pub fn rgb(white_point: Vec<f64>, primaries: Vec<f64>, gamma: Vec<f64>) -> JsResult<Profile> {
        let wp = js(xyy(&white_point))?;
        if primaries.len() != 6 {
            return Err(range_err("primaries is [rx, ry, gx, gy, bx, by]"));
        }
        let p = |i: usize| CieXyY { x: primaries[i], y: primaries[i + 1], Y: 1.0 };
        let tri = CieXyYTriple { Red: p(0), Green: p(2), Blue: p(4) };
        let curves = js(gamma_curves(&gamma))?;
        js(virt::rgb::create_rgb_profile_with_clock(
            &ctx(),
            &JsDateClock,
            Some(&wp),
            Some(&tri),
            Some([&curves[0], &curves[1], &curves[2]]),
        )
        .map(Profile::wrap))
    }

    /// C: `cmsCreateDeviceLinkFromCubeFileTHR`, from the file contents.
    #[wasm_bindgen(js_name = fromCube)]
    pub fn from_cube(bytes: &[u8]) -> JsResult<Profile> {
        js(lcms_core::cgats::cube::create_device_link_from_cube_with_clock(&ctx(), bytes, &JsDateClock).map(Profile::wrap))
    }

    /// C: `cmsSaveProfileToMem`.
    #[wasm_bindgen(js_name = toBytes)]
    pub fn to_bytes(&self) -> JsResult<Vec<u8>> {
        js(self.inner.save_to_vec(&JsDateClock))
    }

    /// C: `cmsGetProfileInfoUTF8`. `kind` is `INFO_DESCRIPTION` (0), `INFO_MANUFACTURER`, `INFO_MODEL` or
    /// `INFO_COPYRIGHT`. Returns the empty string when the text is absent.
    pub fn info(&self, kind: u32, language: Option<String>, country: Option<String>) -> JsResult<String> {
        let kind = match kind {
            0 => InfoType::Description,
            1 => InfoType::Manufacturer,
            2 => InfoType::Model,
            3 => InfoType::Copyright,
            _ => return Err(range_err("info kind must be 0..=3")),
        };
        let (l, c) = (language.unwrap_or_else(|| "en".into()), country.unwrap_or_else(|| "US".into()));
        Ok(profile_info(&self.inner, kind, l.as_bytes(), c.as_bytes()))
    }

    /// Four-character colour space signature of the device side, such as `"RGB "`.
    #[wasm_bindgen(getter, js_name = colorSpace)]
    pub fn color_space(&self) -> String {
        fourcc(self.inner.color_space().0)
    }

    /// Four-character profile connection space signature (`"XYZ "` or `"Lab "`).
    #[wasm_bindgen(getter)]
    pub fn pcs(&self) -> String {
        fourcc(self.inner.pcs().0)
    }

    /// Four-character device class signature, such as `"mntr"`.
    #[wasm_bindgen(getter, js_name = deviceClass)]
    pub fn device_class(&self) -> String {
        fourcc(self.inner.device_class().0)
    }

    /// ICC version as a decimal number, such as 4.3.
    #[wasm_bindgen(getter)]
    pub fn version(&self) -> f64 {
        self.inner.version()
    }

    /// C: `cmsIsIntentSupported`. `direction` is `USED_AS_INPUT` (0), `USED_AS_OUTPUT` (1) or `USED_AS_PROOF` (2).
    #[wasm_bindgen(js_name = isIntentSupported)]
    pub fn is_intent_supported(&self, intent: u32, direction: u32) -> bool {
        info::is_intent_supported(&self.inner, intent, direction)
    }

    /// C: `cmsIsMatrixShaper`.
    #[wasm_bindgen(js_name = isMatrixShaper)]
    pub fn is_matrix_shaper(&self) -> bool {
        info::is_matrix_shaper(&self.inner)
    }

    /// Tag signatures in directory order, as 4-character strings.
    pub fn tags(&self) -> Vec<String> {
        (0..self.inner.tag_count()).filter_map(|i| self.inner.tag_signature(i)).map(|s| fourcc(s.0)).collect()
    }

    /// C: `cmsIsTag`. `sig` is a 4-character signature.
    #[wasm_bindgen(js_name = hasTag)]
    pub fn has_tag(&self, sig: &str) -> JsResult<bool> {
        let s = js(parse_fourcc(sig))?;
        Ok(self.inner.is_tag(lcms_core::sig::TagSig(s)))
    }

    /// C: `cmsDetectBlackPoint`. `[X, Y, Z]`, or `undefined` when the profile has none.
    #[wasm_bindgen(js_name = detectBlackPoint)]
    pub fn detect_black_point(&self, intent: u32, flags: u32) -> Option<Vec<f64>> {
        let (ok, bp) = samp::detect::detect_black_point(&self.inner, intent, flags);
        ok.then(|| vec![bp.X, bp.Y, bp.Z])
    }

    /// C: `cmsDetectDestinationBlackPoint`.
    #[wasm_bindgen(js_name = detectDestinationBlackPoint)]
    pub fn detect_destination_black_point(&self, intent: u32, flags: u32) -> Option<Vec<f64>> {
        let (ok, bp) = samp::detect::detect_destination_black_point(&self.inner, intent, flags);
        ok.then(|| vec![bp.X, bp.Y, bp.Z])
    }

    /// C: `cmsDetectTAC`. Total area coverage in percent.
    #[wasm_bindgen(js_name = detectTac)]
    pub fn detect_tac(&self) -> f64 {
        lcms_core::gmt::detect::detect_tac(&self.inner)
    }

    /// C: `cmsDetectRGBProfileGamma`. Negative when the profile is not a matrix-shaper RGB.
    #[wasm_bindgen(js_name = detectRgbGamma)]
    pub fn detect_rgb_gamma(&self, threshold: f64) -> f64 {
        lcms_core::gmt::detect::detect_rgb_profile_gamma(&self.inner, threshold)
    }

    /// C: `cmsGetPostScriptCSA`.
    #[wasm_bindgen(js_name = postscriptCsa)]
    pub fn postscript_csa(&self, intent: u32, flags: u32) -> JsResult<String> {
        js(ps_text(&self.inner, false, intent, flags))
    }

    /// C: `cmsGetPostScriptCRD`.
    #[wasm_bindgen(js_name = postscriptCrd)]
    pub fn postscript_crd(&self, intent: u32, flags: u32) -> JsResult<String> {
        js(ps_text(&self.inner, true, intent, flags))
    }
}

fn profile_info(p: &CoreProfile, kind: InfoType, lang: &[u8], country: &[u8]) -> String {
    let n = info::get_profile_info_utf8(p, kind, lang, country, None) as usize;
    if n == 0 {
        return String::new();
    }
    let mut buf = vec![0u8; n];
    let n = info::get_profile_info_utf8(p, kind, lang, country, Some(&mut buf)) as usize;
    buf.truncate(n.min(buf.len()));
    while buf.last() == Some(&0) {
        buf.pop();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn ps_text(p: &CoreProfile, crd: bool, intent: u32, flags: u32) -> CoreResult<String> {
    let run = |buf: Option<&mut [u8]>| {
        if crd {
            lcms_core::ps2::get_postscript_crd(p, intent, flags, buf, &JsDateClock)
        } else {
            lcms_core::ps2::get_postscript_csa(p, intent, flags, buf)
        }
    };
    let n = run(None) as usize;
    if n == 0 {
        return Err(Error::new(ErrorCode::NotSuitable, "profile cannot be converted to a PostScript resource"));
    }
    let mut buf = vec![0u8; n];
    let used = run(Some(&mut buf)) as usize;
    if used == 0 {
        return Err(Error::new(ErrorCode::Internal, "PostScript generation failed"));
    }
    buf.truncate(used.min(n));
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

// ---------------------------------------------------------------------------------------------------------------
// Transform
// ---------------------------------------------------------------------------------------------------------------

/// A colour transform between profiles.
#[wasm_bindgen]
pub struct Transform {
    inner: CoreTransform,
}

/// Bytes of one pixel: `(channels + extra) * bytes-per-sample` (the double encoding counts 8).
pub fn pixel_bytes(fmt: PixelFormat) -> usize {
    (fmt.channels() + fmt.extra()) as usize * fmt.bytes_per_sample() as usize
}

fn check_len(what: &str, have: usize, fmt: PixelFormat, pixels: u32) -> CoreResult<()> {
    let need = pixel_bytes(fmt) as u64 * pixels as u64;
    if (have as u64) < need {
        return Err(Error::new(ErrorCode::Range, format!("{what} buffer holds {have} bytes, {need} needed")));
    }
    Ok(())
}

fn check_sample(what: &str, fmt: PixelFormat, bytes: u32, float: bool) -> CoreResult<()> {
    if fmt.bytes_per_sample() != bytes || fmt.is_float() != float {
        return Err(Error::new(
            ErrorCode::ColorspaceCheck,
            format!("{what} format does not match the typed array ({bytes}-byte {} samples expected)", if float { "float" } else { "integer" }),
        ));
    }
    Ok(())
}

impl Transform {
    fn build(r: CoreResult<CoreTransform>) -> JsResult<Transform> {
        js(r.map(|inner| Transform { inner }))
    }

    fn run_u8(&self, input: &[u8], out: &mut [u8], pixels: u32) -> CoreResult<()> {
        let (fi, fo) = (self.inner.input_format(), self.inner.output_format());
        check_sample("input", fi, 1, false)?;
        check_sample("output", fo, 1, false)?;
        self.run_bytes(input, out, pixels)
    }

    fn run_bytes(&self, input: &[u8], out: &mut [u8], pixels: u32) -> CoreResult<()> {
        check_len("input", input.len(), self.inner.input_format(), pixels)?;
        check_len("output", out.len(), self.inner.output_format(), pixels)?;
        self.inner.apply(input, out, pixels);
        Ok(())
    }

    fn run_u16(&self, input: &[u16], out: &mut [u16], pixels: u32) -> CoreResult<()> {
        let (fi, fo) = (self.inner.input_format(), self.inner.output_format());
        check_sample("input", fi, 2, false)?;
        check_sample("output", fo, 2, false)?;
        let bytes_in: Vec<u8> = input.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut bytes_out = vec![0u8; out.len() * 2];
        self.run_bytes(&bytes_in, &mut bytes_out, pixels)?;
        for (o, c) in out.iter_mut().zip(bytes_out.chunks_exact(2)) {
            *o = u16::from_ne_bytes([c[0], c[1]]);
        }
        Ok(())
    }

    fn run_f32(&self, input: &[f32], out: &mut [f32], pixels: u32) -> CoreResult<()> {
        let (fi, fo) = (self.inner.input_format(), self.inner.output_format());
        check_sample("input", fi, 4, true)?;
        check_sample("output", fo, 4, true)?;
        let bytes_in: Vec<u8> = input.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut bytes_out = vec![0u8; out.len() * 4];
        self.run_bytes(&bytes_in, &mut bytes_out, pixels)?;
        for (o, c) in out.iter_mut().zip(bytes_out.chunks_exact(4)) {
            *o = f32::from_ne_bytes([c[0], c[1], c[2], c[3]]);
        }
        Ok(())
    }

    fn run_in_place_bytes(&self, buf: &mut [u8], pixels: u32) -> CoreResult<()> {
        let (fi, fo) = (self.inner.input_format(), self.inner.output_format());
        if pixel_bytes(fi) != pixel_bytes(fo) {
            return Err(Error::new(ErrorCode::NotSuitable, "in-place needs equal input and output pixel sizes"));
        }
        check_len("input", buf.len(), fi, pixels)?;
        self.inner.apply_in_place(buf, pixels);
        Ok(())
    }
}

#[wasm_bindgen]
impl Transform {
    /// C: `cmsCreateTransformTHR`. Formats are `TYPE_*` constants.
    pub fn create(
        input: &Profile,
        in_format: u32,
        output: &Profile,
        out_format: u32,
        intent: u32,
        flags: u32,
    ) -> JsResult<Transform> {
        Self::build(CoreTransform::new(
            &ctx(),
            &input.inner,
            PixelFormat(in_format),
            Some(&output.inner),
            PixelFormat(out_format),
            intent,
            flags,
        ))
    }

    /// C: `cmsCreateMultiprofileTransformTHR`.
    pub fn multi(profiles: Vec<Profile>, in_format: u32, out_format: u32, intent: u32, flags: u32) -> JsResult<Transform> {
        let refs: Vec<&CoreProfile> = profiles.iter().map(|p| &*p.inner).collect();
        Self::build(CoreTransform::new_multiprofile(&ctx(), &refs, PixelFormat(in_format), PixelFormat(out_format), intent, flags))
    }

    /// C: `cmsCreateProofingTransformTHR`.
    pub fn proofing(
        input: &Profile,
        in_format: u32,
        output: &Profile,
        out_format: u32,
        proofing: &Profile,
        intent: u32,
        proofing_intent: u32,
        flags: u32,
    ) -> JsResult<Transform> {
        Self::build(CoreTransform::new_proofing(
            &ctx(),
            &input.inner,
            PixelFormat(in_format),
            &output.inner,
            PixelFormat(out_format),
            &proofing.inner,
            intent,
            proofing_intent,
            flags,
        ))
    }

    /// C: `cmsDoTransform` on `Uint8Array` buffers.
    #[wasm_bindgen(js_name = applyU8)]
    pub fn apply_u8(&self, input: &[u8], output: &mut [u8], pixels: u32) -> JsResult<()> {
        js(self.run_u8(input, output, pixels))
    }

    /// C: `cmsDoTransform` on `Uint16Array` buffers.
    #[wasm_bindgen(js_name = applyU16)]
    pub fn apply_u16(&self, input: &[u16], output: &mut [u16], pixels: u32) -> JsResult<()> {
        js(self.run_u16(input, output, pixels))
    }

    /// C: `cmsDoTransform` on `Float32Array` buffers (`*_FLT` formats).
    #[wasm_bindgen(js_name = applyF32)]
    pub fn apply_f32(&self, input: &[f32], output: &mut [f32], pixels: u32) -> JsResult<()> {
        js(self.run_f32(input, output, pixels))
    }

    /// C: `cmsDoTransform`. Dispatches on the typed-array class of `input` (`Uint8Array`, `Uint16Array` or
    /// `Float32Array`); `output` must be the same class.
    pub fn apply(&self, input: &JsValue, output: &JsValue, pixels: u32) -> JsResult<()> {
        if let (Some(i), Some(o)) = (input.dyn_ref::<Uint8Array>(), output.dyn_ref::<Uint8Array>()) {
            let mut out = o.to_vec();
            js(self.run_u8(&i.to_vec(), &mut out, pixels))?;
            o.copy_from(&out);
        } else if let (Some(i), Some(o)) = (input.dyn_ref::<Uint16Array>(), output.dyn_ref::<Uint16Array>()) {
            let mut out = o.to_vec();
            js(self.run_u16(&i.to_vec(), &mut out, pixels))?;
            o.copy_from(&out);
        } else if let (Some(i), Some(o)) = (input.dyn_ref::<Float32Array>(), output.dyn_ref::<Float32Array>()) {
            let mut out = o.to_vec();
            js(self.run_f32(&i.to_vec(), &mut out, pixels))?;
            o.copy_from(&out);
        } else {
            return Err(range_err("input and output must be the same typed array: Uint8Array, Uint16Array or Float32Array"));
        }
        Ok(())
    }

    /// In-place transform of a `Uint8Array` (input and output pixel sizes must match).
    #[wasm_bindgen(js_name = applyInPlaceU8)]
    pub fn apply_in_place_u8(&self, buf: &mut [u8], pixels: u32) -> JsResult<()> {
        js(self.run_in_place_bytes(buf, pixels))
    }

    /// In-place transform of a `Uint8Array`, `Uint16Array` or `Float32Array`.
    #[wasm_bindgen(js_name = applyInPlace)]
    pub fn apply_in_place(&self, buf: &JsValue, pixels: u32) -> JsResult<()> {
        if let Some(b) = buf.dyn_ref::<Uint8Array>() {
            let mut v = b.to_vec();
            js(self.run_in_place_bytes(&mut v, pixels))?;
            b.copy_from(&v);
        } else if let Some(b) = buf.dyn_ref::<Uint16Array>() {
            let src = b.to_vec();
            let mut out = src.clone();
            js(self.run_u16(&src, &mut out, pixels))?;
            b.copy_from(&out);
        } else if let Some(b) = buf.dyn_ref::<Float32Array>() {
            let src = b.to_vec();
            let mut out = src.clone();
            js(self.run_f32(&src, &mut out, pixels))?;
            b.copy_from(&out);
        } else {
            return Err(range_err("buffer must be a Uint8Array, Uint16Array or Float32Array"));
        }
        Ok(())
    }

    /// C: `cmsDoTransformLineStride` on `Uint8Array` buffers. Lets callers split an image into row bands for
    /// Web Workers. Strides are in bytes.
    #[wasm_bindgen(js_name = applyLines)]
    pub fn apply_lines(
        &self,
        input: &[u8],
        output: &mut [u8],
        pixels_per_line: u32,
        lines: u32,
        bytes_per_line_in: u32,
        bytes_per_line_out: u32,
    ) -> JsResult<()> {
        let (fi, fo) = (self.inner.input_format(), self.inner.output_format());
        if fi.planar() || fo.planar() {
            return Err(range_err("applyLines does not support planar formats"));
        }
        let need = |fmt: PixelFormat, bpl: u32| -> u64 {
            if lines == 0 {
                0
            } else {
                (lines as u64 - 1) * bpl as u64 + (pixel_bytes(fmt) as u64 * pixels_per_line as u64)
            }
        };
        if (input.len() as u64) < need(fi, bytes_per_line_in) || (output.len() as u64) < need(fo, bytes_per_line_out) {
            return Err(range_err("buffer too small for the requested lines"));
        }
        self.inner.apply_line_stride(input, output, pixels_per_line, lines, bytes_per_line_in, bytes_per_line_out, 0, 0);
        Ok(())
    }

    /// C: `cmsTransform2DeviceLink`.
    #[wasm_bindgen(js_name = toDeviceLink)]
    pub fn to_device_link(&mut self, version: f64, flags: u32) -> JsResult<Profile> {
        js(virt::devicelink::transform_to_device_link_with_clock(&mut self.inner, &JsDateClock, version, flags).map(Profile::wrap))
    }

    /// Input pixel format (`TYPE_*`).
    #[wasm_bindgen(getter, js_name = inputFormat)]
    pub fn input_format(&self) -> u32 {
        self.inner.input_format().0
    }

    /// Output pixel format (`TYPE_*`).
    #[wasm_bindgen(getter, js_name = outputFormat)]
    pub fn output_format(&self) -> u32 {
        self.inner.output_format().0
    }
}

// ---------------------------------------------------------------------------------------------------------------
// IT8 / CGATS
// ---------------------------------------------------------------------------------------------------------------

/// A CGATS.17 (IT8) data set.
#[wasm_bindgen]
pub struct It8 {
    inner: CoreIt8,
}

fn text(b: Option<&[u8]>) -> Option<String> {
    b.map(|b| String::from_utf8_lossy(b).into_owned())
}

fn flag(ok: bool, what: &str) -> JsResult<()> {
    if ok {
        Ok(())
    } else {
        Err(to_js_error(Error::new(ErrorCode::Range, format!("CGATS: {what} failed"))))
    }
}

#[wasm_bindgen]
impl It8 {
    /// C: `cmsIT8Alloc`. An empty `CGATS.17` sheet.
    #[wasm_bindgen(constructor)]
    pub fn new() -> It8 {
        It8 { inner: CoreIt8::new(&ctx()) }
    }

    /// C: `cmsIT8LoadFromMem`.
    pub fn parse(bytes: &[u8]) -> JsResult<It8> {
        js(CoreIt8::load_from_mem(&ctx(), bytes).map(|inner| It8 { inner }))
    }

    /// C: `cmsIT8SaveToMem`.
    #[wasm_bindgen(js_name = toBytes)]
    pub fn to_bytes(&mut self) -> JsResult<Vec<u8>> {
        js(self.inner.save_to_vec())
    }

    /// C: `cmsIT8GetSheetType`.
    #[wasm_bindgen(getter, js_name = sheetType)]
    pub fn sheet_type(&self) -> String {
        String::from_utf8_lossy(self.inner.get_sheet_type()).into_owned()
    }

    /// C: `cmsIT8SetSheetType`.
    #[wasm_bindgen(setter, js_name = sheetType)]
    pub fn set_sheet_type(&mut self, ty: &str) -> JsResult<()> {
        flag(self.inner.set_sheet_type(ty.as_bytes()), "setSheetType")
    }

    /// C: `cmsIT8TableCount`.
    #[wasm_bindgen(getter, js_name = tableCount)]
    pub fn table_count(&self) -> u32 {
        self.inner.table_count()
    }

    /// C: `cmsIT8SetTable`. Selects (and with `n == tableCount`, appends) a table.
    #[wasm_bindgen(js_name = setTable)]
    pub fn set_table(&mut self, n: u32) -> JsResult<()> {
        flag(self.inner.set_table(n) >= 0, "setTable")
    }

    /// C: `cmsIT8GetProperty`.
    pub fn property(&self, key: &str) -> Option<String> {
        text(self.inner.get_property(key.as_bytes()))
    }

    /// C: `cmsIT8GetPropertyDbl`.
    #[wasm_bindgen(js_name = propertyNumber)]
    pub fn property_number(&self, key: &str) -> f64 {
        self.inner.get_property_dbl(key.as_bytes())
    }

    /// C: `cmsIT8SetPropertyStr`.
    #[wasm_bindgen(js_name = setProperty)]
    pub fn set_property(&mut self, key: &str, value: &str) -> JsResult<()> {
        flag(self.inner.set_property_str(key.as_bytes(), value.as_bytes()), "setProperty")
    }

    /// C: `cmsIT8SetPropertyDbl`.
    #[wasm_bindgen(js_name = setPropertyNumber)]
    pub fn set_property_number(&mut self, key: &str, value: f64) -> JsResult<()> {
        flag(self.inner.set_property_dbl(key.as_bytes(), value), "setPropertyNumber")
    }

    /// C: `cmsIT8EnumProperties`.
    pub fn properties(&self) -> Vec<String> {
        self.inner.enum_properties().into_iter().map(|p| String::from_utf8_lossy(p).into_owned()).collect()
    }

    /// C: `cmsIT8SetComment`.
    pub fn comment(&mut self, text: &str) -> JsResult<()> {
        flag(self.inner.set_comment(text.as_bytes()), "comment")
    }

    /// C: `cmsIT8EnumDataFormat`. The sample names of the current table.
    #[wasm_bindgen(js_name = dataFormats)]
    pub fn data_formats(&self) -> Vec<String> {
        match self.inner.enum_data_format() {
            (n, Some(v)) if n > 0 => v
                .iter()
                .take(n as usize)
                .map(|s| s.as_deref().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// C: `cmsIT8SetDataFormat`.
    #[wasm_bindgen(js_name = setDataFormat)]
    pub fn set_data_format(&mut self, column: i32, label: &str) -> JsResult<()> {
        flag(self.inner.set_data_format(column, Some(label.as_bytes())), "setDataFormat")
    }

    /// C: `cmsIT8GetPatchName`.
    #[wasm_bindgen(js_name = patchName)]
    pub fn patch_name(&self, patch: i32) -> Option<String> {
        text(self.inner.get_patch_name(patch))
    }

    /// C: `cmsIT8GetDataRowCol`.
    #[wasm_bindgen(js_name = getData)]
    pub fn get_data(&self, row: i32, col: i32) -> Option<String> {
        text(self.inner.get_data_row_col(row, col))
    }

    /// C: `cmsIT8GetDataRowColDbl`.
    #[wasm_bindgen(js_name = getNumber)]
    pub fn get_number(&self, row: i32, col: i32) -> f64 {
        self.inner.get_data_row_col_dbl(row, col)
    }

    /// C: `cmsIT8SetDataRowCol`.
    #[wasm_bindgen(js_name = setData)]
    pub fn set_data(&mut self, row: i32, col: i32, value: &str) -> JsResult<()> {
        flag(self.inner.set_data_row_col(row, col, Some(value.as_bytes())), "setData")
    }

    /// C: `cmsIT8SetDataRowColDbl`.
    #[wasm_bindgen(js_name = setNumber)]
    pub fn set_number(&mut self, row: i32, col: i32, value: f64) -> JsResult<()> {
        flag(self.inner.set_data_row_col_dbl(row, col, value), "setNumber")
    }

    /// C: `cmsIT8GetData`, by patch and sample names.
    #[wasm_bindgen(js_name = getDataByName)]
    pub fn get_data_by_name(&self, patch: &str, sample: &str) -> Option<String> {
        text(self.inner.get_data(patch.as_bytes(), sample.as_bytes()))
    }

    /// C: `cmsIT8GetDataDbl`, by patch and sample names.
    #[wasm_bindgen(js_name = getNumberByName)]
    pub fn get_number_by_name(&self, patch: &str, sample: &str) -> f64 {
        self.inner.get_data_dbl(patch.as_bytes(), sample.as_bytes())
    }

    /// C: `cmsIT8SetData`, by patch and sample names.
    #[wasm_bindgen(js_name = setDataByName)]
    pub fn set_data_by_name(&mut self, patch: &str, sample: &str, value: &str) -> JsResult<()> {
        flag(self.inner.set_data(patch.as_bytes(), sample.as_bytes(), Some(value.as_bytes())), "setDataByName")
    }
}

// ---------------------------------------------------------------------------------------------------------------
// CIECAM02, delta E, Lab/XYZ
// ---------------------------------------------------------------------------------------------------------------

/// CIECAM02 appearance model. C: `cmsCIECAM02Init`.
#[wasm_bindgen]
pub struct Cam02 {
    inner: CoreCam02,
}

fn xyz3(v: &[f64]) -> CoreResult<CieXyz> {
    match v {
        [x, y, z] => Ok(CieXyz { X: *x, Y: *y, Z: *z }),
        _ => Err(Error::new(ErrorCode::Range, "expected [X, Y, Z]")),
    }
}

fn lab3(v: &[f64]) -> CoreResult<CieLab> {
    match v {
        [l, a, b] => Ok(CieLab { L: *l, a: *a, b: *b }),
        _ => Err(Error::new(ErrorCode::Range, "expected [L, a, b]")),
    }
}

#[wasm_bindgen]
impl Cam02 {
    /// `whitePoint` is `[X, Y, Z]`; `surround` is 1 average, 2 dim, 3 dark, 4 cut-sheet; `d` is the degree of
    /// adaptation, or -1 to compute it.
    #[wasm_bindgen(constructor)]
    pub fn new(white_point: Vec<f64>, yb: f64, la: f64, surround: u32, d: f64) -> JsResult<Cam02> {
        let vc = ViewingConditions { white_point: js(xyz3(&white_point))?, yb, la, surround: Surround::from_u32(surround), d_value: d };
        Ok(Cam02 { inner: CoreCam02::new(&vc) })
    }

    /// C: `cmsCIECAM02Forward`. XYZ to `[J, C, h]`.
    pub fn forward(&self, xyz: Vec<f64>) -> JsResult<Vec<f64>> {
        let r = self.inner.forward(js(xyz3(&xyz))?);
        Ok(vec![r.J, r.C, r.h])
    }

    /// C: `cmsCIECAM02Reverse`. `[J, C, h]` to XYZ.
    pub fn reverse(&self, jch: Vec<f64>) -> JsResult<Vec<f64>> {
        let [j, c, h] = <[f64; 3]>::try_from(jch).map_err(|_| range_err("expected [J, C, h]"))?;
        let r = self.inner.reverse(lcms_core::types::CieJCh { J: j, C: c, h });
        Ok(vec![r.X, r.Y, r.Z])
    }
}

/// C: `cmsDeltaE` (CIE76). Inputs are `[L, a, b]`.
#[wasm_bindgen(js_name = deltaE)]
pub fn delta_e(lab1: Vec<f64>, lab2: Vec<f64>) -> JsResult<f64> {
    Ok(delta::delta_e(&js(lab3(&lab1))?, &js(lab3(&lab2))?))
}

/// C: `cmsCIE94DeltaE`.
#[wasm_bindgen(js_name = deltaE94)]
pub fn delta_e94(lab1: Vec<f64>, lab2: Vec<f64>) -> JsResult<f64> {
    Ok(delta::cie94_delta_e(&js(lab3(&lab1))?, &js(lab3(&lab2))?))
}

/// C: `cmsBFDdeltaE`.
#[wasm_bindgen(js_name = deltaEBfd)]
pub fn delta_e_bfd(lab1: Vec<f64>, lab2: Vec<f64>) -> JsResult<f64> {
    Ok(delta::bfd_delta_e(&js(lab3(&lab1))?, &js(lab3(&lab2))?))
}

/// C: `cmsCMCdeltaE`.
#[wasm_bindgen(js_name = deltaECmc)]
pub fn delta_e_cmc(lab1: Vec<f64>, lab2: Vec<f64>, l: f64, c: f64) -> JsResult<f64> {
    Ok(delta::cmc_delta_e(&js(lab3(&lab1))?, &js(lab3(&lab2))?, l, c))
}

/// C: `cmsCIE2000DeltaE`.
#[wasm_bindgen(js_name = deltaE2000)]
pub fn delta_e2000(lab1: Vec<f64>, lab2: Vec<f64>, kl: f64, kc: f64, kh: f64) -> JsResult<f64> {
    Ok(delta::cie2000_delta_e(&js(lab3(&lab1))?, &js(lab3(&lab2))?, kl, kc, kh))
}

/// C: `cmsXYZ2Lab`. `whitePoint` omitted means D50.
#[wasm_bindgen(js_name = xyzToLab)]
pub fn xyz_to_lab_js(white_point: Option<Vec<f64>>, xyz: Vec<f64>) -> JsResult<Vec<f64>> {
    let wp = white_point.as_deref().map(xyz3).transpose().map_err(to_js_error)?;
    let l = xyz_to_lab(wp.as_ref(), &js(xyz3(&xyz))?);
    Ok(vec![l.L, l.a, l.b])
}

/// C: `cmsLab2XYZ`.
#[wasm_bindgen(js_name = labToXyz)]
pub fn lab_to_xyz_js(white_point: Option<Vec<f64>>, lab: Vec<f64>) -> JsResult<Vec<f64>> {
    let wp = white_point.as_deref().map(xyz3).transpose().map_err(to_js_error)?;
    let x = lab_to_xyz(wp.as_ref(), &js(lab3(&lab))?);
    Ok(vec![x.X, x.Y, x.Z])
}

/// Returns the array `[major, minor]`-free list of exported `TYPE_*` names, for discovery in tooling.
#[wasm_bindgen(js_name = formatNames)]
pub fn format_names() -> Array {
    consts::pixel_format_consts().iter().map(|(k, _)| JsValue::from_str(k)).collect()
}

#[cfg(test)]
mod tests;
