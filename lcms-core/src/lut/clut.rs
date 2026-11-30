//! CLUT stage: allocation, evaluation and sampling sweeps of `cmslut.c` (unit lut-stage-clut).
//!
//! The table is owned by the stage as `Arc<[u16]>` / `Arc<[f32]>` (PLAN D5). `InterpParams` owns no table,
//! so `CLUTElemDup` is `Clone for Stage` (the `Arc` is shared and un-shared by `Stage::sample_clut_*`
//! on the first write, which gives the same observable result as the C deep copy).
use super::stage::cube_size;
use super::{ClutData, ClutTable, Sampler16, SamplerF32, Stage, StageData};
use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::fixed::{from_16_to_float, from_float_to_16, quantize_val};
use crate::intrp::InterpParams;
use crate::sig::{StageSig, CMS_LERP_FLAGS_16BITS, CMS_LERP_FLAGS_FLOAT, SAMPLER_INSPECT};
use crate::types::{MAX_CHANNELS, MAX_INPUT_DIMENSIONS, MAX_STAGE_CHANNELS};
use alloc::sync::Arc;
use alloc::vec::Vec;

/// C: `EvaluateCLUTfloat` (src/cmslut.c). Interpolates a float table in true floating point.
/// A stage that is not a float CLUT is a programming error (C would read the wrong union member).
pub fn evaluate_clut_float(input: &[f32], out: &mut [f32], mpe: &Stage) {
    match &mpe.data {
        StageData::Clut(ClutData { table: ClutTable::F32(t), params, .. }) => params.eval_f32(t, input, out),
        _ => debug_assert!(false, "EvaluateCLUTfloat on a stage without a float CLUT"),
    }
}

/// C: `EvaluateCLUTfloatIn16` (src/cmslut.c). Converts to 16 bits, interpolates, converts back to float.
pub fn evaluate_clut_float_in16(input: &[f32], out: &mut [f32], mpe: &Stage) {
    match &mpe.data {
        StageData::Clut(ClutData { table: ClutTable::U16(t), params, .. }) => {
            let n_in = mpe.n_in as usize;
            let n_out = mpe.n_out as usize;
            debug_assert!(n_in <= MAX_STAGE_CHANNELS && n_out <= MAX_STAGE_CHANNELS);
            let mut in16 = [0u16; MAX_STAGE_CHANNELS];
            let mut out16 = [0u16; MAX_STAGE_CHANNELS];
            from_float_to_16(input, &mut in16, n_in);
            params.eval16(t, &in16[..n_in], &mut out16[..n_out]);
            from_16_to_float(&out16, out, n_out);
        }
        _ => debug_assert!(false, "EvaluateCLUTfloatIn16 on a stage without a 16-bit CLUT"),
    }
}

/// Shared body of the two granular allocators. `n` is computed with C's u32 wrapping product.
// DIVERGENCE(lut-stage-clut): output channels above MAX_STAGE_CHANNELS and tables shorter than the
// node count are rejected (C overflows its 128-entry buffers / reads past `Table`).
fn clut_entries(clut_points: &[u32], input_chan: u32, output_chan: u32) -> Result<u32> {
    if input_chan > MAX_INPUT_DIMENSIONS as u32 {
        return Err(cms_err!(
            Range,
            "Too many input channels ({} channels, max={})",
            input_chan,
            MAX_INPUT_DIMENSIONS
        ));
    }
    if output_chan as usize > MAX_STAGE_CHANNELS {
        return Err(cms_err!(
            Range,
            "Too many output channels ({}, max={})",
            output_chan,
            MAX_STAGE_CHANNELS
        ));
    }
    let n = output_chan.wrapping_mul(cube_size(clut_points, input_chan as usize));
    if n == 0 {
        return Err(cms_err!(Range, "CLUT has no entries"));
    }
    Ok(n)
}

impl Stage {
    /// C: `cmsStageAllocCLut16bitGranular` (src/cmslut.c). `table == None` gives a zero-filled table.
    /// Errors where C returns NULL: more than 15 inputs, an empty or overflowing grid (n == 0).
    pub fn alloc_clut_16bit_granular(
        ctx: &Context,
        clut_points: &[u32],
        input_chan: u32,
        output_chan: u32,
        table: Option<&[u16]>,
    ) -> Result<Stage> {
        let n = clut_entries(clut_points, input_chan, output_chan)?;
        let mut tab: Vec<u16> = try_vec(n as usize, MAX_MEMORY_FOR_ALLOC)?;
        if let Some(t) = table {
            if t.len() < n as usize {
                return Err(cms_err!(Range, "CLUT table needs {} entries, got {}", n, t.len()));
            }
            tab.copy_from_slice(&t[..n as usize]);
        }
        let params = InterpParams::new(ctx, clut_points, input_chan, output_chan, CMS_LERP_FLAGS_16BITS)?;
        Ok(Stage::alloc_placeholder(
            StageSig::C_LUT,
            input_chan,
            output_chan,
            StageData::Clut(ClutData { table: ClutTable::U16(Arc::from(tab)), params, n_entries: n }),
        ))
    }

    /// C: `cmsStageAllocCLut16bit` (src/cmslut.c). Same grid size on every dimension.
    pub fn alloc_clut_16bit(
        ctx: &Context,
        n_grid_points: u32,
        input_chan: u32,
        output_chan: u32,
        table: Option<&[u16]>,
    ) -> Result<Stage> {
        let dims = [n_grid_points; MAX_INPUT_DIMENSIONS];
        Stage::alloc_clut_16bit_granular(ctx, &dims, input_chan, output_chan, table)
    }

    /// C: `cmsStageAllocCLutFloat` (src/cmslut.c). Same grid size on every dimension.
    pub fn alloc_clut_float(
        ctx: &Context,
        n_grid_points: u32,
        input_chan: u32,
        output_chan: u32,
        table: Option<&[f32]>,
    ) -> Result<Stage> {
        let dims = [n_grid_points; MAX_INPUT_DIMENSIONS];
        Stage::alloc_clut_float_granular(ctx, &dims, input_chan, output_chan, table)
    }

    /// C: `cmsStageAllocCLutFloatGranular` (src/cmslut.c). Float table, evaluated in true floating point.
    pub fn alloc_clut_float_granular(
        ctx: &Context,
        clut_points: &[u32],
        input_chan: u32,
        output_chan: u32,
        table: Option<&[f32]>,
    ) -> Result<Stage> {
        let n = clut_entries(clut_points, input_chan, output_chan)?;
        let mut tab: Vec<f32> = try_vec(n as usize, MAX_MEMORY_FOR_ALLOC)?;
        if let Some(t) = table {
            if t.len() < n as usize {
                return Err(cms_err!(Range, "CLUT table needs {} entries, got {}", n, t.len()));
            }
            tab.copy_from_slice(&t[..n as usize]);
        }
        let params = InterpParams::new(ctx, clut_points, input_chan, output_chan, CMS_LERP_FLAGS_FLOAT)?;
        Ok(Stage::alloc_placeholder(
            StageSig::C_LUT,
            input_chan,
            output_chan,
            StageData::Clut(ClutData { table: ClutTable::F32(Arc::from(tab)), params, n_entries: n }),
        ))
    }

    /// C: `_cmsStageAllocIdentityCLut` (src/cmslut.c). 2-node identity 16-bit CLUT, `implements` is the
    /// identity element.
    pub fn alloc_identity_clut(ctx: &Context, n_chan: u32) -> Result<Stage> {
        let dims = [2u32; MAX_INPUT_DIMENSIONS];
        let mut mpe = Stage::alloc_clut_16bit_granular(ctx, &dims, n_chan, n_chan, None)?;
        // C: IdentitySampler copies the first nChan inputs to the outputs.
        let mut sampler = |i: &[u16], o: &mut [u16]| -> bool {
            identity_sampler(i, o, n_chan as usize);
            true
        };
        if !mpe.sample_clut_16bit(&mut sampler, 0) {
            return Err(cms_err!(Internal, "identity CLUT sampling failed"));
        }
        mpe.implements = StageSig::IDENTITY;
        Ok(mpe)
    }

    /// C: `cmsStageSampleCLut16bit` (src/cmslut.c). Sweeps every grid node, last input dimension fastest.
    /// The sampler receives the node coordinates and the current table values; unless `SAMPLER_INSPECT`
    /// is set its output is written back. Returns false when the stage has no 16-bit CLUT, the sizes are
    /// invalid or the sampler returns false (the table keeps the nodes already written).
    pub fn sample_clut_16bit(&mut self, sampler: &mut Sampler16<'_>, flags: u32) -> bool {
        let clut = match &mut self.data {
            StageData::Clut(c) => c,
            _ => return false,
        };
        let n_samples = clut.params.n_samples;
        let n_inputs = clut.params.n_inputs;
        let n_outputs = clut.params.n_outputs;
        if n_inputs == 0 || n_outputs == 0 {
            return false;
        }
        if n_inputs > MAX_INPUT_DIMENSIONS as u32 || n_outputs >= MAX_STAGE_CHANNELS as u32 {
            return false;
        }
        let n_total = cube_size(&n_samples, n_inputs as usize);
        if n_total == 0 {
            return false;
        }
        let tab: &mut [u16] = match &mut clut.table {
            ClutTable::U16(a) => {
                if flags & SAMPLER_INSPECT != 0 {
                    // Read-only sweep: never un-share the table.
                    return sweep16_inspect(a, &n_samples, n_inputs, n_outputs, n_total, sampler);
                }
                make_mut_slice(a)
            }
            // C reads `Tab.T` of a float CLUT (same union), which is a type confusion. Refuse.
            ClutTable::F32(_) => return false,
        };
        let (ni, no) = (n_inputs as usize, n_outputs as usize);
        let mut in16 = [0u16; MAX_INPUT_DIMENSIONS + 1];
        let mut out16 = [0u16; MAX_STAGE_CHANNELS];
        let mut index = 0usize;
        for i in 0..(n_total as i32) {
            let mut rest = i as u32;
            for t in (0..ni).rev() {
                let colorant = rest % n_samples[t];
                rest /= n_samples[t];
                in16[t] = quantize_val(colorant as f64, n_samples[t]);
            }
            out16[..no].copy_from_slice(&tab[index..index + no]);
            if !sampler(&in16[..ni], &mut out16[..no]) {
                return false;
            }
            tab[index..index + no].copy_from_slice(&out16[..no]);
            index += no;
        }
        true
    }

    /// C: `cmsStageSampleCLutFloat` (src/cmslut.c). Same as [`Stage::sample_clut_16bit`] for a float CLUT.
    /// The node coordinate is `(f32)(quantize_val(..) / 65535.0)`, a double division as in C.
    pub fn sample_clut_float(&mut self, sampler: &mut SamplerF32<'_>, flags: u32) -> bool {
        let clut = match &mut self.data {
            StageData::Clut(c) => c,
            _ => return false,
        };
        let n_samples = clut.params.n_samples;
        let n_inputs = clut.params.n_inputs;
        let n_outputs = clut.params.n_outputs;
        if n_inputs == 0 || n_outputs == 0 {
            return false;
        }
        if n_inputs > MAX_INPUT_DIMENSIONS as u32 || n_outputs >= MAX_STAGE_CHANNELS as u32 {
            return false;
        }
        let n_total = cube_size(&n_samples, n_inputs as usize);
        if n_total == 0 {
            return false;
        }
        let inspect = flags & SAMPLER_INSPECT != 0;
        let tab: &mut [f32] = match &mut clut.table {
            ClutTable::F32(a) => {
                if inspect {
                    return sweep_f32_inspect(a, &n_samples, n_inputs, n_outputs, n_total, sampler);
                }
                make_mut_slice(a)
            }
            ClutTable::U16(_) => return false,
        };
        let (ni, no) = (n_inputs as usize, n_outputs as usize);
        let mut inp = [0f32; MAX_INPUT_DIMENSIONS + 1];
        let mut out = [0f32; MAX_STAGE_CHANNELS];
        let mut index = 0usize;
        for i in 0..(n_total as i32) {
            let mut rest = i as u32;
            for t in (0..ni).rev() {
                let colorant = rest % n_samples[t];
                rest /= n_samples[t];
                inp[t] = (quantize_val(colorant as f64, n_samples[t]) as f64 / 65535.0) as f32;
            }
            out[..no].copy_from_slice(&tab[index..index + no]);
            if !sampler(&inp[..ni], &mut out[..no]) {
                return false;
            }
            tab[index..index + no].copy_from_slice(&out[..no]);
            index += no;
        }
        true
    }
}

/// C: `IdentitySampler` (src/cmslut.c). Copies `n_chan` values.
fn identity_sampler(i: &[u16], o: &mut [u16], n_chan: usize) {
    o[..n_chan].copy_from_slice(&i[..n_chan]);
}

/// Un-shares an `Arc<[T]>` (copy on write) and returns the mutable slice.
fn make_mut_slice<T: Clone>(a: &mut Arc<[T]>) -> &mut [T] {
    if Arc::get_mut(a).is_none() {
        let v: Vec<T> = a.to_vec();
        *a = Arc::from(v);
    }
    Arc::get_mut(a).expect("unique after copy")
}

/// `SAMPLER_INSPECT` sweep: the sampler sees the table values but its output is dropped.
fn sweep16_inspect(
    tab: &[u16],
    n_samples: &[u32; MAX_INPUT_DIMENSIONS],
    n_inputs: u32,
    n_outputs: u32,
    n_total: u32,
    sampler: &mut Sampler16<'_>,
) -> bool {
    let (ni, no) = (n_inputs as usize, n_outputs as usize);
    let mut in16 = [0u16; MAX_INPUT_DIMENSIONS + 1];
    let mut out16 = [0u16; MAX_STAGE_CHANNELS];
    let mut index = 0usize;
    for i in 0..(n_total as i32) {
        let mut rest = i as u32;
        for t in (0..ni).rev() {
            let colorant = rest % n_samples[t];
            rest /= n_samples[t];
            in16[t] = quantize_val(colorant as f64, n_samples[t]);
        }
        out16[..no].copy_from_slice(&tab[index..index + no]);
        if !sampler(&in16[..ni], &mut out16[..no]) {
            return false;
        }
        index += no;
    }
    true
}

fn sweep_f32_inspect(
    tab: &[f32],
    n_samples: &[u32; MAX_INPUT_DIMENSIONS],
    n_inputs: u32,
    n_outputs: u32,
    n_total: u32,
    sampler: &mut SamplerF32<'_>,
) -> bool {
    let (ni, no) = (n_inputs as usize, n_outputs as usize);
    let mut inp = [0f32; MAX_INPUT_DIMENSIONS + 1];
    let mut out = [0f32; MAX_STAGE_CHANNELS];
    let mut index = 0usize;
    for i in 0..(n_total as i32) {
        let mut rest = i as u32;
        for t in (0..ni).rev() {
            let colorant = rest % n_samples[t];
            rest /= n_samples[t];
            inp[t] = (quantize_val(colorant as f64, n_samples[t]) as f64 / 65535.0) as f32;
        }
        out[..no].copy_from_slice(&tab[index..index + no]);
        if !sampler(&inp[..ni], &mut out[..no]) {
            return false;
        }
        index += no;
    }
    true
}

/// C: `cmsSliceSpace16` (src/cmslut.c). Sweeps a grid without a table. The C sampler gets `Out == NULL`;
/// here it gets an empty output slice. `n_inputs >= 16` (cmsMAXCHANNELS) is rejected.
pub fn slice_space_16(n_inputs: u32, clut_points: &[u32], sampler: &mut Sampler16<'_>) -> bool {
    if n_inputs as usize >= MAX_CHANNELS {
        return false;
    }
    let n_total = cube_size(clut_points, n_inputs as usize);
    if n_total == 0 {
        return false;
    }
    let ni = n_inputs as usize;
    let mut in16 = [0u16; MAX_CHANNELS];
    for i in 0..(n_total as i32) {
        let mut rest = i as u32;
        for t in (0..ni).rev() {
            let colorant = rest % clut_points[t];
            rest /= clut_points[t];
            in16[t] = quantize_val(colorant as f64, clut_points[t]);
        }
        if !sampler(&in16[..ni], &mut []) {
            return false;
        }
    }
    true
}

/// C: `cmsSliceSpaceFloat` (src/cmslut.c). Float version of [`slice_space_16`].
pub fn slice_space_float(n_inputs: u32, clut_points: &[u32], sampler: &mut SamplerF32<'_>) -> bool {
    if n_inputs as usize >= MAX_CHANNELS {
        return false;
    }
    let n_total = cube_size(clut_points, n_inputs as usize);
    if n_total == 0 {
        return false;
    }
    let ni = n_inputs as usize;
    let mut inp = [0f32; MAX_CHANNELS];
    for i in 0..(n_total as i32) {
        let mut rest = i as u32;
        for t in (0..ni).rev() {
            let colorant = rest % clut_points[t];
            rest /= clut_points[t];
            inp[t] = (quantize_val(colorant as f64, clut_points[t]) as f64 / 65535.0) as f32;
        }
        if !sampler(&inp[..ni], &mut []) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_clut_is_identity() {
        let ctx = Context::new();
        let s = Stage::alloc_identity_clut(&ctx, 3).unwrap();
        assert_eq!(s.implements(), StageSig::IDENTITY);
        assert_eq!(s.stage_type(), StageSig::C_LUT);
        let mut out = [0f32; 3];
        evaluate_clut_float_in16(&[0.25, 0.5, 1.0], &mut out, &s);
        for (a, b) in out.iter().zip([0.25f32, 0.5, 1.0]) {
            assert!((a - b).abs() < 1e-4, "{a} vs {b}");
        }
    }

    #[test]
    fn alloc_errors() {
        let ctx = Context::new();
        assert!(Stage::alloc_clut_16bit(&ctx, 2, 16, 3, None).is_err());
        assert!(Stage::alloc_clut_16bit(&ctx, 1, 3, 3, None).is_err());
        assert!(Stage::alloc_clut_16bit(&ctx, 0, 3, 3, None).is_err());
        assert!(Stage::alloc_clut_16bit(&ctx, 17, 15, 3, None).is_err());
        assert!(Stage::alloc_clut_float(&ctx, 2, 3, 0, None).is_err());
    }

    #[test]
    fn sampling_order_and_inspect() {
        let ctx = Context::new();
        let mut s = Stage::alloc_clut_16bit_granular(&ctx, &[2, 3], 2, 1, None).unwrap();
        let mut seen = Vec::new();
        let mut k = 0u16;
        let mut f = |i: &[u16], o: &mut [u16]| {
            seen.push((i[0], i[1]));
            k += 1;
            o[0] = k;
            true
        };
        assert!(s.sample_clut_16bit(&mut f, SAMPLER_INSPECT));
        match &s.data {
            StageData::Clut(ClutData { table: ClutTable::U16(t), .. }) => assert!(t.iter().all(|&v| v == 0)),
            _ => unreachable!(),
        }
        assert_eq!(seen.len(), 6);
        assert_eq!(seen[1], (0, 0x8000));
        assert_eq!(seen[3], (0xffff, 0));
        let mut f = |_: &[u16], o: &mut [u16]| {
            o[0] = 7;
            true
        };
        assert!(s.sample_clut_16bit(&mut f, 0));
        match &s.data {
            StageData::Clut(ClutData { table: ClutTable::U16(t), .. }) => assert!(t.iter().all(|&v| v == 7)),
            _ => unreachable!(),
        }
    }

    #[test]
    fn clone_is_independent() {
        let ctx = Context::new();
        let s = Stage::alloc_identity_clut(&ctx, 2).unwrap();
        let mut c = s.clone();
        let mut f = |_: &[u16], o: &mut [u16]| {
            o[0] = 0;
            o[1] = 0;
            true
        };
        assert!(c.sample_clut_16bit(&mut f, 0));
        let mut out = [0f32; 2];
        evaluate_clut_float_in16(&[1.0, 1.0], &mut out, &s);
        assert!(out[0] > 0.99);
    }

    #[test]
    fn slice_space_limits() {
        let mut n = 0;
        let mut f = |_: &[u16], _: &mut [u16]| {
            n += 1;
            true
        };
        assert!(!slice_space_16(16, &[2; 16], &mut f));
        assert!(slice_space_16(3, &[2, 3, 4], &mut f));
        assert_eq!(n, 24);
    }
}
