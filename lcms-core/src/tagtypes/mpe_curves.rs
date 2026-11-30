//! MPE curve-set element (`cvst`) handler and embedded segmented curves.
//! C: `GenericMPEdup`, `GenericMPEfree`, `ReadSegmentedCurve`, `ReadMPECurve`, `Type_MPEcurve_Read`,
//! `WriteSegmentedCurve`, `WriteMPECurve`, `Type_MPEcurve_Write` (src/cmstypes.c).
//!
//! Positioning convention: like the C handlers, `read_mpe_curve_stage` / `write_mpe_curve_stage` expect
//! `io` to be just after the 8-byte element base (signature + reserved), so `BaseOffset = Tell - 8`.
use crate::alloc_util::check_alloc_size;
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::gamma::parametric::{MINUS_INF, PLUS_INF};
use crate::gamma::{CurveSegment, ToneCurve};
use crate::io::codec::{read_f32, read_u16, read_u32, write_f32, write_u16, write_u32};
use crate::io::IoHandler;
use crate::lut::{Stage, StageData};
use crate::sig::{CurveSegSig, StageSig, TagTypeSig};
use crate::tagtypes::common::{read_position_table, write_position_table};
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

/// C: `sizeof(_cmsTagBase)`
const TAG_BASE_SIZE: u32 = 8;

/// C: `_cmsTagSignature2String`
fn sig_to_string(v: u32) -> String {
    v.to_be_bytes().iter().map(|&b| b as char).collect()
}

/// C: `GenericMPEdup` (`cmsStageDup`)
pub fn generic_mpe_dup(s: &Stage) -> Stage {
    s.clone()
}

/// C: `GenericMPEfree` is `Drop`.
pub fn generic_mpe_free(_s: Stage) {}

/// C: `ReadSegmentedCurve`.
///
/// FIDELITY: the ICC-implicit first sample of each sampled segment is patched in *after* the 4096-entry
/// `Table16` was built (so the table sees 0.0 there), in segment order, each evaluation seeing the earlier
/// patches. Do not rebuild the table.
pub fn read_segmented_curve(ctx: &Context, io: &mut dyn IoHandler) -> Result<ToneCurve> {
    let sig = read_u32(io)?;
    if sig != CurveSegSig::SEGMENTED_CURVE.0 {
        return Err(cms_err!(CorruptionDetected, "not a segmented curve"));
    }
    read_u32(io)?;
    let n_segments = read_u16(io)? as usize;
    read_u16(io)?;
    if n_segments < 1 {
        return Err(cms_err!(CorruptionDetected, "segmented curve with no segments"));
    }

    // x0/x1 of every segment
    let mut x0s = alloc::vec![0f32; n_segments];
    let mut x1s = alloc::vec![0f32; n_segments];
    let mut prev = MINUS_INF;
    for i in 0..n_segments - 1 {
        x0s[i] = prev;
        x1s[i] = read_f32(io)?;
        prev = x1s[i];
    }
    x0s[n_segments - 1] = prev;
    x1s[n_segments - 1] = PLUS_INF;

    let mut segs: Vec<CurveSegment> = Vec::with_capacity(n_segments);
    for i in 0..n_segments {
        let esig = read_u32(io)?;
        read_u32(io)?;
        if esig == CurveSegSig::FORMULA.0 {
            const PARAMS_BY_TYPE: [usize; 3] = [4, 5, 5];
            let ty = read_u16(io)?;
            read_u16(io)?;
            if ty > 2 {
                return Err(cms_err!(UnknownExtension, "unknown formula curve type {}", ty));
            }
            let mut params = [0f64; 10];
            for p in params.iter_mut().take(PARAMS_BY_TYPE[ty as usize]) {
                *p = read_f32(io)? as f64;
            }
            segs.push(CurveSegment::Parametric { x0: x0s[i], x1: x1s[i], ty: ty as i32 + 6, params });
        } else if esig == CurveSegSig::SAMPLED.0 {
            let count = read_u32(io)?;
            // The first point is implicit in the ICC format; one extra slot is allocated.
            let count = count.wrapping_add(1);
            // C `_cmsCalloc(count, 4)`: zero count or more than 512 MiB fails.
            match count.checked_mul(4) {
                Some(b) => {
                    check_alloc_size(b as usize)?;
                }
                None => return Err(cms_err!(Range, "sampled segment too large")),
            }
            let mut points: Vec<f32> = Vec::new();
            points.push(0.0);
            for _ in 1..count {
                points.push(read_f32(io)?);
            }
            segs.push(CurveSegment::Sampled { x0: x0s[i], x1: x1s[i], points });
        } else {
            return Err(signal_error(
                ctx,
                ErrorCode::UnknownExtension,
                &alloc::format!("Unknown curve element type '{}' found.", sig_to_string(esig)),
            ));
        }
    }

    let mut curve = ToneCurve::build_segmented(ctx, &segs)?;

    // Explore for missing implicit points
    for i in 0..n_segments {
        if let CurveSegment::Sampled { x0, .. } = curve.segments[i] {
            let v = curve.eval_f32(x0);
            if let CurveSegment::Sampled { points, .. } = &mut curve.segments[i] {
                points[0] = v;
            }
        }
    }
    Ok(curve)
}

/// C: `Type_MPEcurve_Read`. Returns the stage (`*nItems` is always 1 on success).
pub fn read_mpe_curve_stage(ctx: &Context, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Stage> {
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let in_chans = read_u16(io)?;
    let out_chans = read_u16(io)?;
    if in_chans != out_chans {
        return Err(cms_err!(CorruptionDetected, "curve set with differing channel counts"));
    }
    let mut curves: Vec<ToneCurve> = Vec::new();
    // ReadMPECurve
    read_position_table(io, in_chans as u32, base_offset, |io, _n, _size| {
        curves.push(read_segmented_curve(ctx, io)?);
        Ok(())
    })?;
    Stage::alloc_tone_curves(ctx, in_chans as u32, Some(&curves))
}

/// C: `WriteSegmentedCurve`. No validity check beyond the segment types (as in C).
pub fn write_segmented_curve(io: &mut dyn IoHandler, g: &ToneCurve) -> Result<()> {
    let segs = &g.segments;
    let n = segs.len();
    write_u32(io, CurveSegSig::SEGMENTED_CURVE.0)?;
    write_u32(io, 0)?;
    write_u16(io, n as u16)?;
    write_u16(io, 0)?;

    for s in &segs[..n.saturating_sub(1)] {
        let x1 = match s {
            CurveSegment::Parametric { x1, .. } | CurveSegment::Sampled { x1, .. } => *x1,
        };
        write_f32(io, x1)?;
    }

    for s in segs {
        match s {
            CurveSegment::Sampled { points, .. } => {
                write_u32(io, CurveSegSig::SAMPLED.0)?;
                write_u32(io, 0)?;
                write_u32(io, (points.len() as u32).wrapping_sub(1))?;
                for &p in points.iter().skip(1) {
                    write_f32(io, p)?;
                }
            }
            CurveSegment::Parametric { ty, params, .. } => {
                const PARAMS_BY_TYPE: [usize; 3] = [4, 5, 5];
                write_u32(io, CurveSegSig::FORMULA.0)?;
                write_u32(io, 0)?;
                let t = ty.wrapping_sub(6);
                if !(0..=2).contains(&t) {
                    return Err(cms_err!(
                        UnknownExtension,
                        "curve type {} cannot be written to an MPE element",
                        ty
                    ));
                }
                write_u16(io, t as u16)?;
                write_u16(io, 0)?;
                for &p in params.iter().take(PARAMS_BY_TYPE[t as usize]) {
                    write_f32(io, p as f32)?;
                }
            }
        }
    }
    Ok(())
}

/// C: `Type_MPEcurve_Write`.
pub fn write_mpe_curve_stage(io: &mut dyn IoHandler, mpe: &Stage) -> Result<()> {
    let curves = match &mpe.data {
        StageData::Curves(c) => c,
        _ => return Err(cms_err!(Range, "stage is not a curve set")),
    };
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);
    write_u16(io, mpe.n_in as u16)?;
    write_u16(io, mpe.n_in as u16)?;
    write_position_table(io, 0, mpe.n_in, base_offset, |io, n, _| match curves.get(n as usize) {
        Some(c) => write_segmented_curve(io, c),
        None => Err(cms_err!(Range, "missing curve {}", n)),
    })
}

/// Handler for the `cvst` MPE element. The value is `TagValue::Custom(Box<Stage>)`.
pub struct MpeCurveHandler;

impl TagTypeHandler for MpeCurveHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig(StageSig::CURVE_SET.0)
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let s = read_mpe_curve_stage(cx.ctx, io, size_of_tag)?;
        Ok((TagValue::Custom(Box::new(s)), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n: u32) -> Result<()> {
        match v {
            TagValue::Custom(b) => match b.downcast_ref::<Stage>() {
                Some(s) => write_mpe_curve_stage(io, s),
                None => Err(cms_err!(Range, "value is not a stage")),
            },
            _ => Err(cms_err!(Range, "value is not a stage")),
        }
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        match v {
            TagValue::Custom(b) => match b.downcast_ref::<Stage>() {
                Some(s) => Ok(TagValue::Custom(Box::new(generic_mpe_dup(s)))),
                None => Err(cms_err!(Range, "value is not a stage")),
            },
            _ => Err(cms_err!(Range, "value is not a stage")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    #[test]
    fn round_trip_formula_and_sampled() {
        let ctx = Context::new();
        let segs = [
            CurveSegment::Parametric {
                x0: MINUS_INF,
                x1: 0.5,
                ty: 6,
                params: [2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            CurveSegment::Sampled { x0: 0.5, x1: PLUS_INF, points: alloc::vec![0.25, 0.5, 1.0] },
        ];
        let g = ToneCurve::build_segmented(&ctx, &segs).unwrap();
        let s = Stage::alloc_tone_curves(&ctx, 2, Some(&[g.clone(), g])).unwrap();
        let mut io = MemIo::open_write(1024).unwrap();
        io.seek(8).unwrap();
        write_mpe_curve_stage(&mut io, &s).unwrap();
        let n = io.tell() as usize;
        let data = io.data()[..n].to_vec();
        let mut rd = MemIo::open_read(&data).unwrap();
        rd.seek(8).unwrap();
        let back = read_mpe_curve_stage(&ctx, &mut rd, n as u32).unwrap();
        assert_eq!(back.n_in, 2);
        let mut io2 = MemIo::open_write(1024).unwrap();
        io2.seek(8).unwrap();
        write_mpe_curve_stage(&mut io2, &back).unwrap();
        assert_eq!(&io2.data()[..io2.tell() as usize], &data[..]);
    }

    #[test]
    fn parametric_type_5_is_not_writable() {
        let ctx = Context::new();
        let g = ToneCurve::build_parametric(&ctx, 5, &[2.2, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        let mut io = MemIo::open_write(256).unwrap();
        assert!(write_segmented_curve(&mut io, &g).is_err());
    }
}
