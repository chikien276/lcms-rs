//! Tone-curve tag types `curv` and `para` (PLAN 3.6, 3.8). C: src/cmstypes.c, sections "cmsSigCurveType" and
//! "cmsSigParametricCurveType" (`Type_Curve_*`, `DecideCurveType`, `Type_ParametricCurve_*`).
//!
//! The payload is a [`ToneCurve`] (unit gamma-curve). The 8.8 gamma and 15.16 parameter encodings come from the
//! shared helpers in `lcms_core::fixed` and the codec in `lcms_core::io::codec`.
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::fixed::{double_to_u8f8, u8f8_to_double};
use crate::gamma::{CurveSegment, ToneCurve};
use crate::io::codec::{
    read_s15f16, read_u16, read_u16_array, read_u32, write_s15f16, write_u16, write_u16_array, write_u32,
};
use crate::io::IoHandler;
use crate::sig::TagTypeSig;
use alloc::vec;

/// C: `ParamsByType` in `Type_ParametricCurve_Read`, indexed by the ICC `para` function type 0..=4.
pub const PARAMS_BY_TYPE_READ: [u32; 5] = [1, 3, 4, 5, 7];
/// C: `ParamsByType` in `Type_ParametricCurve_Write`, indexed by the internal type 0..=5 (0 is never written).
pub const PARAMS_BY_TYPE_WRITE: [u32; 6] = [0, 1, 3, 4, 5, 7];

/// C: the largest `Count` accepted by `Type_Curve_Read` ("to prevent bad guys").
const MAX_CURVE_COUNT_READ: u32 = 0x7FFF;
/// C: `AllocateToneCurveStruct` rejects more than 32760 entries. `Type_Curve_Read` builds the table before it
/// reads any entry, so for `Count` in 32761..=0x7FFF C fails right after the count.
const MAX_TABLE_ENTRIES: u32 = 32760;

/// C: `Type_Curve_Read`. `Count == 0` is linear, `Count == 1` is an 8.8 gamma, anything else is a 16-bit table.
pub fn read_curve(ctx: &Context, io: &mut dyn IoHandler) -> Result<ToneCurve> {
    let count = read_u32(io)?;
    match count {
        0 => ToneCurve::build_gamma(ctx, 1.0),
        1 => {
            let raw = read_u16(io)?;
            ToneCurve::build_gamma(ctx, u8f8_to_double(raw))
        }
        _ => {
            if count > MAX_CURVE_COUNT_READ {
                return Err(cms_err!(Range, "curv count {} is too large", count));
            }
            if count > MAX_TABLE_ENTRIES {
                return Err(signal_error(
                    ctx,
                    ErrorCode::Range,
                    "Couldn't create tone curve of more than 32760 entries",
                ));
            }
            // Bounded by MAX_TABLE_ENTRIES (64 KiB), so no try_vec cap is needed.
            let mut table = vec![0u16; count as usize];
            read_u16_array(io, &mut table)?;
            ToneCurve::build_tabulated16(ctx, &table)
        }
    }
}

/// C: `Type_Curve_Write`. A curve whose only segment is a type-1 (gamma) parametric segment is written as
/// `Count = 1` with its gamma in 8.8. Any other curve is written as its `nEntries` table, so a curve with no
/// segment information (or a multi-segment one) writes its evaluated table.
pub fn write_curve(io: &mut dyn IoHandler, curve: &ToneCurve) -> Result<()> {
    if let [CurveSegment::Parametric { ty: 1, params, .. }] = curve.segments.as_slice() {
        write_u32(io, 1)?;
        return write_u16(io, double_to_u8f8(params[0]));
    }
    let table = curve.table16();
    write_u32(io, table.len() as u32)?;
    write_u16_array(io, table)
}

/// C: `DecideCurveType`. A version below 4.0, or a curve that is not exactly one segment of ICC type 0..=5, is
/// written as `curv`. A sampled segment has type 0 and so is written as `para`, which then fails in
/// [`write_parametric_curve`]. C does the same.
pub fn decide_curve_type(icc_version: f64, v: &TagValue) -> TagTypeSig {
    let TagValue::Curve(curve) = v else {
        return TagTypeSig::CURVE;
    };
    if icc_version < 4.0 {
        return TagTypeSig::CURVE;
    }
    if curve.segments.len() != 1 {
        return TagTypeSig::CURVE;
    }
    let ty = match &curve.segments[0] {
        CurveSegment::Parametric { ty, .. } => *ty,
        CurveSegment::Sampled { .. } => 0,
    };
    if !(0..=5).contains(&ty) {
        return TagTypeSig::CURVE;
    }
    TagTypeSig::PARAMETRIC_CURVE
}

/// C: `Type_ParametricCurve_Read`. Reads the ICC function type (0..=4), a reserved word and the 1, 3, 4, 5 or 7
/// parameters of that type, then builds the internal type `Type + 1`.
pub fn read_parametric_curve(ctx: &Context, io: &mut dyn IoHandler) -> Result<ToneCurve> {
    let ty = read_u16(io)?;
    let _reserved = read_u16(io)?;
    if ty > 4 {
        return Err(signal_error(
            ctx,
            ErrorCode::UnknownExtension,
            &alloc::format!("Unknown parametric curve type '{}'", ty),
        ));
    }
    let n = PARAMS_BY_TYPE_READ[ty as usize] as usize;
    let mut params = [0.0f64; 10];
    for p in params.iter_mut().take(n) {
        *p = read_s15f16(io)?;
    }
    ToneCurve::build_parametric(ctx, ty as i32 + 1, &params[..n])
}

/// C: `Type_ParametricCurve_Write`. Only a single, non-inverted curve of internal type 1..=5 can be written. The
/// parameters are rounded to 15.16 by `write_s15f16`.
///
/// DIVERGENCE(types-curves): a curve with no segments (a plain table) makes C dereference a NULL segment array.
/// Rust reports the same error as for an unwritable curve.
pub fn write_parametric_curve(ctx: &Context, io: &mut dyn IoHandler, curve: &ToneCurve) -> Result<()> {
    let (typen, params) = match curve.segments.first() {
        Some(CurveSegment::Parametric { ty, params, .. }) => (*ty, *params),
        Some(CurveSegment::Sampled { .. }) => (0, [0.0f64; 10]),
        None => (0, [0.0f64; 10]),
    };
    if curve.segments.len() > 1 || typen < 1 {
        return Err(signal_error(
            ctx,
            ErrorCode::UnknownExtension,
            "Multisegment or Inverted parametric curves cannot be written",
        ));
    }
    if typen > 5 {
        return Err(signal_error(ctx, ErrorCode::UnknownExtension, "Unsupported parametric curve"));
    }
    let n = PARAMS_BY_TYPE_WRITE[typen as usize] as usize;
    write_u16(io, (typen - 1) as u16)?;
    write_u16(io, 0)?;
    for &p in params.iter().take(n) {
        write_s15f16(io, p)?;
    }
    Ok(())
}

fn curve_of<'a>(v: &'a TagValue, what: &str) -> Result<&'a ToneCurve> {
    match v {
        TagValue::Curve(c) => Ok(c),
        _ => Err(cms_err!(Internal, "{} handler given a value that is not a tone curve", what)),
    }
}

/// Tag type handler for `curv` (C: `Type_Curve_*`). The payload is one [`ToneCurve`].
pub struct CurveHandler;

impl TagTypeHandler for CurveHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::CURVE
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Curve(read_curve(cx.ctx, io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        write_curve(io, curve_of(v, "curv")?)
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        Ok(TagValue::Curve(curve_of(v, "curv")?.clone()))
    }
}

/// Tag type handler for `para` (C: `Type_ParametricCurve_*`). The payload is one [`ToneCurve`].
pub struct ParametricCurveHandler;

impl TagTypeHandler for ParametricCurveHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::PARAMETRIC_CURVE
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Curve(read_parametric_curve(cx.ctx, io)?), 1))
    }

    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        write_parametric_curve(cx.ctx, io, curve_of(v, "para")?)
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        Ok(TagValue::Curve(curve_of(v, "para")?.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn read_with<T>(bytes: &[u8], f: impl FnOnce(&mut MemIo) -> T) -> (T, u32) {
        let mut io = MemIo::open_read(bytes).unwrap();
        let v = f(&mut io);
        (v, io.tell())
    }

    #[test]
    fn curv_linear_and_gamma() {
        let ctx = Context::new();
        let (c, pos) = read_with(&[0, 0, 0, 0], |io| read_curve(&ctx, io).unwrap());
        assert_eq!(pos, 4);
        assert_eq!(c.table16(), &[0, 65535]);
        assert_eq!(c.parametric_type(), 1);

        // 2.19921875 = 0x0233 / 256 is exact in 8.8 and survives a write
        let bytes = [0, 0, 0, 1, 0x02, 0x33];
        let (c, _) = read_with(&bytes, |io| read_curve(&ctx, io).unwrap());
        let mut out = MemIo::open_write(16).unwrap();
        write_curve(&mut out, &c).unwrap();
        assert_eq!(out.data()[..6], bytes);
    }

    #[test]
    fn curv_table_round_trip_and_limits() {
        let ctx = Context::new();
        let bytes = [0, 0, 0, 3, 0, 1, 0x80, 0, 0xff, 0xff];
        let (c, pos) = read_with(&bytes, |io| read_curve(&ctx, io).unwrap());
        assert_eq!(pos, 10);
        assert_eq!(c.table16(), &[1, 0x8000, 0xffff]);
        assert_eq!(c.parametric_type(), 0);
        let mut out = MemIo::open_write(16).unwrap();
        write_curve(&mut out, &c).unwrap();
        assert_eq!(out.data()[..10], bytes);

        // Count above 0x7FFF: rejected after the count only
        let (r, pos) = read_with(&[0, 0, 0x80, 0, 0, 0], |io| read_curve(&ctx, io).map(|_| ()));
        assert!(r.is_err());
        assert_eq!(pos, 4);
        // Count in 32761..=0x7FFF fails in the table allocation before reading entries
        let (r, pos) = read_with(&[0, 0, 0x7f, 0xff, 0, 0], |io| read_curve(&ctx, io).map(|_| ()));
        assert!(r.is_err());
        assert_eq!(pos, 4);
        // Truncated table fails
        assert!(read_curve(&ctx, &mut MemIo::open_read(&[0, 0, 0, 2, 0, 1]).unwrap()).is_err());
    }

    #[test]
    fn para_read_write_round_trip() {
        let ctx = Context::new();
        // type 0 (gamma), reserved, 2.4 = 157286 / 65536 after rounding to 15.16
        let bytes = [0, 0, 0, 0, 0, 0x02, 0x66, 0x66];
        let (c, pos) = read_with(&bytes, |io| read_parametric_curve(&ctx, io).unwrap());
        assert_eq!(pos, 8);
        assert_eq!(c.parametric_type(), 1);
        let mut out = MemIo::open_write(16).unwrap();
        write_parametric_curve(&ctx, &mut out, &c).unwrap();
        assert_eq!(out.data()[..8], bytes);
    }

    #[test]
    fn para_rejects_unknown_type_and_bad_curves() {
        let ctx = Context::new();
        let (r, pos) = read_with(&[0, 5, 0, 0], |io| read_parametric_curve(&ctx, io).map(|_| ()));
        assert!(r.is_err());
        assert_eq!(pos, 4);

        let mut out = MemIo::open_write(64).unwrap();
        let table = ToneCurve::build_tabulated16(&ctx, &[0, 65535]).unwrap();
        assert!(write_parametric_curve(&ctx, &mut out, &table).is_err());
        assert_eq!(out.tell(), 0);
        let inverted = ToneCurve::build_parametric(&ctx, -1, &[2.2]).unwrap();
        assert!(write_parametric_curve(&ctx, &mut out, &inverted).is_err());
        let sampled = ToneCurve::build_tabulated_f32(&ctx, &[0.0, 0.25, 1.0]).unwrap();
        assert!(write_parametric_curve(&ctx, &mut out, &sampled).is_err());
    }

    #[test]
    fn decide_types() {
        let ctx = Context::new();
        let gamma = TagValue::Curve(ToneCurve::build_gamma(&ctx, 2.2).unwrap());
        assert_eq!(decide_curve_type(3.9999, &gamma), TagTypeSig::CURVE);
        assert_eq!(decide_curve_type(4.0, &gamma), TagTypeSig::PARAMETRIC_CURVE);
        let table = TagValue::Curve(ToneCurve::build_tabulated16(&ctx, &[0, 65535]).unwrap());
        assert_eq!(decide_curve_type(4.4, &table), TagTypeSig::CURVE);
        let inverted = TagValue::Curve(ToneCurve::build_parametric(&ctx, -1, &[2.2]).unwrap());
        assert_eq!(decide_curve_type(4.4, &inverted), TagTypeSig::CURVE);
        // sampled segment has type 0, which the decision accepts (C behaviour)
        let sampled = TagValue::Curve(ToneCurve::build_tabulated_f32(&ctx, &[0.0, 1.0]).unwrap());
        assert_eq!(decide_curve_type(4.4, &sampled), TagTypeSig::CURVE);
    }

    #[test]
    fn handlers_dispatch() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x04000000 };
        let mut io = MemIo::open_read(&[0, 0, 0, 0]).unwrap();
        let (v, n) = CurveHandler.read(&cx, &mut io, 4).unwrap();
        assert_eq!(n, 1);
        let mut out = MemIo::open_write(8).unwrap();
        CurveHandler.write(&cx, &mut out, &v, n).unwrap();
        // a linear curve is written as the 8.8 gamma 1.0
        assert_eq!(&out.data()[..6], &[0, 0, 0, 1, 0x01, 0x00]);
        let d = CurveHandler.dup(&v, 1).unwrap();
        assert!(matches!(d, TagValue::Curve(_)));
        assert!(CurveHandler.write(&cx, &mut out, &TagValue::Signature(0), 1).is_err());
        assert_eq!(ParametricCurveHandler.signature(), TagTypeSig::PARAMETRIC_CURVE);
    }
}
