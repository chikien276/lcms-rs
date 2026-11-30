//! Named color pipeline stage. C: cmsnamed.c (`EvalNamedColorPCS`, `EvalNamedColor`, `DupNamedColorList`,
//! `FreeNamedColorList`, `_cmsStageAllocNamedColor`, `cmsGetNamedColorList`). Unit: namedcolor-stage.
//!
//! The payload is `StageData::NamedColor { list: Arc<NamedColorList>, use_pcs }`. Dup (C `DupNamedColorList`)
//! is `Stage::clone`, and free (C `FreeNamedColorList`) is `Drop`.
use crate::error::{Error, ErrorCode, Result};
use crate::fixed::quick_saturate_word;
use crate::lut::{Stage, StageData};
use crate::named::NamedColorList;
use crate::sig::StageSig;
use crate::xform::Transform;
use alloc::sync::Arc;

/// Shared index computation: `(cmsUInt16Number) _cmsQuickSaturateWord(In[0] * 65535.0)`. The product is f64.
#[inline]
fn stage_index(input: &[f32]) -> u16 {
    quick_saturate_word(input[0] as f64 * 65535.0)
}

/// C: `EvalNamedColorPCS` (src/cmsnamed.c). Writes 3 outputs. An out-of-range index zeroes the outputs and
/// returns the `cmsERROR_RANGE` error that C would signal through `cmsSignalError`.
pub fn eval_named_color_pcs(list: &NamedColorList, input: &[f32], out: &mut [f32]) -> Result<()> {
    let index = stage_index(input);
    if index as usize >= list.list.len() {
        out[0] = 0.0;
        out[1] = 0.0;
        out[2] = 0.0;
        return Err(Error::new(ErrorCode::Range, alloc::format!("Color {} out of range", index)));
    }
    let pcs = &list.list[index as usize].pcs;
    // f64 division then narrowing to f32, as C does.
    out[0] = (pcs[0] as f64 / 65535.0) as f32;
    out[1] = (pcs[1] as f64 / 65535.0) as f32;
    out[2] = (pcs[2] as f64 / 65535.0) as f32;
    Ok(())
}

/// C: `EvalNamedColor` (src/cmsnamed.c). Writes `colorant_count` outputs; same error behaviour as the PCS form.
pub fn eval_named_color(list: &NamedColorList, input: &[f32], out: &mut [f32]) -> Result<()> {
    let index = stage_index(input);
    let cc = list.colorant_count as usize;
    if index as usize >= list.list.len() {
        for o in out[..cc].iter_mut() {
            *o = 0.0;
        }
        return Err(Error::new(ErrorCode::Range, alloc::format!("Color {} out of range", index)));
    }
    let col = &list.list[index as usize].device_colorant;
    for j in 0..cc {
        out[j] = (col[j] as f64 / 65535.0) as f32;
    }
    Ok(())
}

impl Stage {
    /// C: `_cmsStageAllocNamedColor` (src/cmsnamed.c). One input, `3` (PCS) or `ColorantCount` outputs. The
    /// stage owns a duplicate of the list.
    pub fn alloc_named_color(list: &NamedColorList, use_pcs: bool) -> Stage {
        let n_out = if use_pcs { 3 } else { list.colorant_count };
        Stage::alloc_placeholder(
            StageSig::NAMED_COLOR,
            1,
            n_out,
            StageData::NamedColor { list: Arc::new(list.dup()), use_pcs },
        )
    }

    /// Evaluates a `NamedColor` stage (C: the stage's `EvalPtr`). `None` when this is not a named color stage;
    /// otherwise `Some` of the eval result (`Err` is the range error, outputs are already zeroed).
    pub fn eval_named_color(&self, input: &[f32], out: &mut [f32]) -> Option<Result<()>> {
        match &self.data {
            StageData::NamedColor { list, use_pcs: true } => Some(eval_named_color_pcs(list, input, out)),
            StageData::NamedColor { list, use_pcs: false } => Some(eval_named_color(list, input, out)),
            _ => None,
        }
    }

    /// The list held by a named color stage, if this is one.
    pub fn named_color_list(&self) -> Option<&NamedColorList> {
        match &self.data {
            StageData::NamedColor { list, .. } => Some(list),
            _ => None,
        }
    }
}

impl Transform {
    /// C: `cmsGetNamedColorList` (src/cmsnamed.c). The list of the first stage of the transform's pipeline,
    /// when that stage is a named color stage.
    pub fn named_color_list(&self) -> Option<&NamedColorList> {
        let first = self.lut.as_ref()?.stages.first()?;
        if first.ty != StageSig::NAMED_COLOR {
            return None;
        }
        first.named_color_list()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> NamedColorList {
        let mut l = NamedColorList::alloc(0, 3, b"", b"").unwrap();
        l.append(Some(b"a"), Some(&[0, 32768, 65535]), Some(&[1, 2, 3]));
        l.append(Some(b"b"), Some(&[65535, 1, 7]), Some(&[65535, 0, 100]));
        l
    }

    #[test]
    fn alloc_shape() {
        let l = list();
        let s = Stage::alloc_named_color(&l, true);
        assert_eq!((s.input_channels(), s.output_channels()), (1, 3));
        let s = Stage::alloc_named_color(&l, false);
        assert_eq!((s.input_channels(), s.output_channels()), (1, 3));
        assert_eq!(s.stage_type(), StageSig::NAMED_COLOR);
        assert_eq!(s.clone().named_color_list().unwrap().count(), 2);
    }

    #[test]
    fn eval_and_range() {
        let l = list();
        let s = Stage::alloc_named_color(&l, true);
        let mut o = [9.0f32; 3];
        s.eval_named_color(&[1.0 / 65535.0], &mut o).unwrap().unwrap();
        assert_eq!(o[0], (65535.0f64 / 65535.0) as f32);
        assert_eq!(o[1], (1.0f64 / 65535.0) as f32);
        let r = s.eval_named_color(&[0.5], &mut o).unwrap();
        assert_eq!(r.unwrap_err().code, ErrorCode::Range);
        assert_eq!(o, [0.0; 3]);
    }
}
