//! Interpolation (PLAN 3.5). C: cmsintrp.c. Units: intrp-params-factory (this file), intrp-16-1d-3d (k16),
//! intrp-float-1d-3d (kf32), intrp-nd (nd).
//!
//! C plug-in chunk handling is not ported: `_cmsInterpPluginChunk`, `_cmsAllocInterpPluginChunk` and
//! `_cmsFreeInterpParams` have no counterpart. The factory lives in `Context` (cloned with it), and
//! `InterpParams` owns no memory, so it is dropped like any value.
use crate::context::Context;
use crate::error::{signal_error, Error, ErrorCode, Result};
use crate::sig::{CMS_LERP_FLAGS_FLOAT, CMS_LERP_FLAGS_TRILINEAR};
use crate::types::{MAX_INPUT_DIMENSIONS, MAX_STAGE_CHANNELS};
use alloc::sync::Arc;

pub mod k16;
pub mod kf32;
pub mod nd;

/// Owns NO table (D5): eval functions take the table slice as a parameter.
#[derive(Clone)]
pub struct InterpParams {
    pub flags: u32,
    pub n_inputs: u32,
    pub n_outputs: u32,
    pub n_samples: [u32; MAX_INPUT_DIMENSIONS],
    pub domain: [u32; MAX_INPUT_DIMENSIONS],
    pub opta: [u32; MAX_INPUT_DIMENSIONS],
    pub interp: Interpolator,
}

#[derive(Clone)]
pub enum Interpolator {
    L16(fn(&InterpParams, table: &[u16], input: &[u16], out: &mut [u16])),
    F32(fn(&InterpParams, table: &[f32], input: &[f32], out: &mut [f32])),
    Dyn16(Arc<dyn Fn(&InterpParams, &[u16], &[u16], &mut [u16]) + Send + Sync>),
    DynF32(Arc<dyn Fn(&InterpParams, &[f32], &[f32], &mut [f32]) + Send + Sync>),
}

impl InterpParams {
    /// C: `_cmsComputeInterpParamsEx` (src/cmsintrp.c). `n_samples` gives the node count per input
    /// dimension; only the first `n_in` entries are used.
    ///
    /// Errors (all logged to the context like `cmsSignalError`):
    /// - `Range` when `n_in > 15`, when `n_samples` is shorter than `n_in`, or when a node count is 0.
    /// - `UnknownExtension` when no factory (user or built-in) supplies an interpolator.
    // DIVERGENCE(intrp-params-factory): C does not check for short or zero node counts (see DIVERGENCES.md).
    pub fn new(ctx: &Context, n_samples: &[u32], n_in: u32, n_out: u32, flags: u32) -> Result<Self> {
        if n_in > MAX_INPUT_DIMENSIONS as u32 {
            return Err(signal_error(
                ctx,
                ErrorCode::Range,
                &alloc::format!("Too many input channels ({} channels, max={})", n_in, MAX_INPUT_DIMENSIONS),
            ));
        }
        let dims = n_in as usize;
        if n_samples.len() < dims {
            return Err(signal_error(
                ctx,
                ErrorCode::Range,
                "nSamples has fewer entries than input channels",
            ));
        }

        let mut p = InterpParams {
            flags,
            n_inputs: n_in,
            n_outputs: n_out,
            n_samples: [0; MAX_INPUT_DIMENSIONS],
            domain: [0; MAX_INPUT_DIMENSIONS],
            opta: [0; MAX_INPUT_DIMENSIONS],
            // Replaced below; `set_interpolation_routine` must succeed before the value is used.
            interp: Interpolator::L16(no_interp_16),
        };
        for i in 0..dims {
            // DIVERGENCE(intrp-params-factory): C accepts 0 nodes, so Domain wraps to 0xFFFFFFFF and the
            // evaluators read out of bounds. Rust rejects it (see DIVERGENCES.md).
            if n_samples[i] == 0 {
                return Err(signal_error(
                    ctx,
                    ErrorCode::Range,
                    &alloc::format!("nSamples[{}] is 0 (need at least one node)", i),
                ));
            }
            p.n_samples[i] = n_samples[i];
            p.domain[i] = n_samples[i] - 1;
        }

        // Strides into the grid. opta[0] is set even for zero inputs, as in C.
        p.opta[0] = n_out;
        for i in 1..dims {
            p.opta[i] = p.opta[i - 1].wrapping_mul(n_samples[dims - i]);
        }

        match select_interpolator(ctx, n_in, n_out, flags) {
            Ok(interp) => p.interp = interp,
            Err(e) => return Err(signal_error(ctx, e.code, &e.msg)),
        }
        Ok(p)
    }

    /// C: `_cmsComputeInterpParams`. Same as [`InterpParams::new`] with every dimension using `n_samples` nodes.
    pub fn new_uniform(ctx: &Context, n_samples: u32, n_in: u32, n_out: u32, flags: u32) -> Result<Self> {
        Self::new(ctx, &[n_samples; MAX_INPUT_DIMENSIONS], n_in, n_out, flags)
    }

    /// C: `_cmsSetInterpolationRoutine`. Chooses the interpolator for the current `flags`, `n_inputs` and
    /// `n_outputs`: the context's factory first, then the built-in one. Used again after changing `flags`
    /// (for example to add `CMS_LERP_FLAGS_TRILINEAR`, as `cmsio1.c` does). On error `self` is unchanged.
    pub fn set_interpolation_routine(&mut self, ctx: &Context) -> Result<()> {
        self.interp = select_interpolator(ctx, self.n_inputs, self.n_outputs, self.flags)?;
        Ok(())
    }

    #[inline]
    pub fn eval16(&self, t: &[u16], i: &[u16], o: &mut [u16]) {
        match &self.interp {
            Interpolator::L16(f) => f(self, t, i, o),
            Interpolator::Dyn16(f) => f(self, t, i, o),
            _ => debug_assert!(false, "eval16 on a float interpolator"),
        }
    }
    #[inline]
    pub fn eval_f32(&self, t: &[f32], i: &[f32], o: &mut [f32]) {
        match &self.interp {
            Interpolator::F32(f) => f(self, t, i, o),
            Interpolator::DynF32(f) => f(self, t, i, o),
            _ => debug_assert!(false, "eval_f32 on a 16-bit interpolator"),
        }
    }
}

/// Plug-in interpolator factory (C: `cmsPluginInterpolation.InterpolatorsFactory`). `None` means
/// "not supported here", and the built-in factory is then tried.
pub trait InterpolatorFactory: Send + Sync {
    fn make(&self, n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator>;
}

/// C: `_cmsRegisterInterpPlugin`. `Some` installs the factory and replaces any earlier one. `None` removes it
/// (C: `Data == NULL`).
pub fn register_interp_plugin(ctx: &mut Context, factory: Option<Arc<dyn InterpolatorFactory>>) {
    let inner = Arc::make_mut(&mut ctx.0);
    inner.interp = factory;
}

/// C: `_cmsSetInterpolationRoutine` lookup without side effects. Plug-in first, then the built-in table.
fn select_interpolator(ctx: &Context, n_in: u32, n_out: u32, flags: u32) -> Result<Interpolator> {
    let from_plugin = ctx.interp_plugin().and_then(|f| f.make(n_in, n_out, flags));
    match from_plugin.or_else(|| default_interpolators_factory(n_in, n_out, flags)) {
        Some(i) => Ok(i),
        None => Err(Error::new(
            ErrorCode::UnknownExtension,
            alloc::format!("Unsupported interpolation ({}->{} channels)", n_in, n_out),
        )),
    }
}

/// C: `DefaultInterpolatorsFactory` (src/cmsintrp.c). Built-in dispatch, `None` where C returns a NULL table.
pub fn default_interpolators_factory(n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator> {
    let is_float = (flags & CMS_LERP_FLAGS_FLOAT) != 0;
    let is_trilinear = (flags & CMS_LERP_FLAGS_TRILINEAR) != 0;

    // Safety check: 4 or more inputs with 128 or more outputs has no kernel.
    if n_in >= 4 && n_out >= MAX_STAGE_CHANNELS as u32 {
        return None;
    }

    Some(match n_in {
        1 => {
            if n_out == 1 {
                if is_float {
                    Interpolator::F32(kf32::lin_lerp_1d_float)
                } else {
                    Interpolator::L16(k16::lin_lerp_1d)
                }
            } else if is_float {
                Interpolator::F32(kf32::eval_1_input_float)
            } else {
                Interpolator::L16(k16::eval_1_input)
            }
        }
        2 => {
            if is_float {
                Interpolator::F32(kf32::bilinear_interp_float)
            } else {
                Interpolator::L16(k16::bilinear_interp_16)
            }
        }
        3 => match (is_float, is_trilinear) {
            (true, true) => Interpolator::F32(kf32::trilinear_interp_float),
            (true, false) => Interpolator::F32(kf32::tetrahedral_interp_float),
            (false, true) => Interpolator::L16(k16::trilinear_interp_16),
            (false, false) => Interpolator::L16(k16::tetrahedral_interp_16),
        },
        4..=15 => {
            if is_float {
                Interpolator::F32(nd::lerp_f32_for(n_in)?)
            } else {
                Interpolator::L16(nd::lerp16_for(n_in)?)
            }
        }
        _ => return None,
    })
}

/// Placeholder that is never selected: `InterpParams::new` replaces it before returning.
fn no_interp_16(_p: &InterpParams, _t: &[u16], _i: &[u16], o: &mut [u16]) {
    o.fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Plugin;
    use crate::error::ErrorCode;

    fn code_of(r: Result<InterpParams>) -> Option<ErrorCode> {
        r.err().map(|e| e.code)
    }

    fn const_16(_p: &InterpParams, _t: &[u16], _i: &[u16], o: &mut [u16]) {
        o.fill(0xABCD);
    }

    /// Test factory: handles 2-input 16-bit only, leaves everything else to the built-in table.
    struct OnlyTwoInputs;
    impl InterpolatorFactory for OnlyTwoInputs {
        fn make(&self, n_in: u32, _n_out: u32, flags: u32) -> Option<Interpolator> {
            (n_in == 2 && flags & CMS_LERP_FLAGS_FLOAT == 0).then_some(Interpolator::L16(const_16))
        }
    }

    #[test]
    fn default_factory_dispatch() {
        assert!(default_interpolators_factory(0, 1, 0).is_none());
        assert!(default_interpolators_factory(16, 1, 0).is_none());
        assert!(default_interpolators_factory(4, 128, 0).is_none());
        assert!(default_interpolators_factory(15, 200, CMS_LERP_FLAGS_FLOAT).is_none());
        assert!(default_interpolators_factory(3, 200, 0).is_some());
        assert!(matches!(default_interpolators_factory(1, 1, 0), Some(Interpolator::L16(_))));
        assert!(matches!(
            default_interpolators_factory(1, 3, CMS_LERP_FLAGS_FLOAT),
            Some(Interpolator::F32(_))
        ));
        assert!(matches!(default_interpolators_factory(3, 3, 0), Some(Interpolator::L16(_))));
        assert!(matches!(
            default_interpolators_factory(15, 3, CMS_LERP_FLAGS_FLOAT),
            Some(Interpolator::F32(_))
        ));
    }

    #[test]
    fn params_fields_match_c_layout() {
        // nSamples 3,5,2 with 2 outputs: Domain 2,4,1; opta[0]=2, opta[1]=2*nSamples[2]=4, opta[2]=4*nSamples[1]=20.
        let ctx = Context::new();
        let p = InterpParams::new(&ctx, &[3, 5, 2], 3, 2, 0).unwrap();
        assert_eq!(&p.n_samples[..3], &[3, 5, 2]);
        assert_eq!(&p.domain[..3], &[2, 4, 1]);
        assert_eq!(&p.opta[..3], &[2, 4, 20]);
        assert_eq!((p.n_inputs, p.n_outputs), (3, 2));
        assert!(p.domain[3..].iter().all(|&d| d == 0));
    }

    #[test]
    fn rejects_bad_arguments() {
        let ctx = Context::new();
        assert_eq!(code_of(InterpParams::new(&ctx, &[2; 16], 16, 1, 0)), Some(ErrorCode::Range));
        assert_eq!(code_of(InterpParams::new(&ctx, &[2, 0], 2, 1, 0)), Some(ErrorCode::Range));
        assert_eq!(code_of(InterpParams::new(&ctx, &[2], 2, 1, 0)), Some(ErrorCode::Range));
        assert_eq!(code_of(InterpParams::new(&ctx, &[2; 4], 4, 128, 0)), Some(ErrorCode::UnknownExtension));
        assert_eq!(code_of(InterpParams::new(&ctx, &[2], 0, 1, 0)), Some(ErrorCode::UnknownExtension));
    }

    #[test]
    fn uniform_matches_explicit_samples() {
        let ctx = Context::new();
        let a = InterpParams::new_uniform(&ctx, 3, 4, 2, 0).unwrap();
        let b = InterpParams::new(&ctx, &[3; 15], 4, 2, 0).unwrap();
        assert_eq!(a.n_samples, b.n_samples);
        assert_eq!(a.domain, b.domain);
        assert_eq!(a.opta, b.opta);
    }

    #[test]
    fn plugin_overrides_then_falls_back_then_clears() {
        let mut ctx = Context::new();
        let table = [0x1234u16; 8];
        let mut out = [0u16; 1];

        // Factory installed: handles 2 inputs.
        register_interp_plugin(&mut ctx, Some(Arc::new(OnlyTwoInputs)));
        let p = InterpParams::new(&ctx, &[2, 2], 2, 1, 0).unwrap();
        p.eval16(&table, &[0, 0], &mut out);
        assert_eq!(out[0], 0xABCD);

        // Factory returns None for 3 inputs: the built-in trilinear/tetrahedral is used.
        let p = InterpParams::new(&ctx, &[2, 2, 2], 3, 1, 0).unwrap();
        p.eval16(&table, &[0, 0, 0], &mut out);
        assert_eq!(out[0], 0x1234);

        // The factory returns None here, so the built-in safety check (4 inputs x 128 outputs) rejects it.
        let p = InterpParams::new(&ctx, &[2; 4], 4, 128, 0);
        assert_eq!(code_of(p), Some(ErrorCode::UnknownExtension));

        // Cleared: 2 inputs use the built-in kernel again.
        register_interp_plugin(&mut ctx, None);
        let p = InterpParams::new(&ctx, &[2, 2], 2, 1, 0).unwrap();
        p.eval16(&table, &[0, 0], &mut out);
        assert_eq!(out[0], 0x1234);
    }

    #[test]
    fn plugin_through_context_register() {
        let mut ctx = Context::new();
        ctx.register(Plugin::Interpolation(Arc::new(OnlyTwoInputs))).unwrap();
        let p = InterpParams::new(&ctx, &[2, 2], 2, 1, 0).unwrap();
        let mut out = [0u16; 1];
        p.eval16(&[0u16; 4], &[0, 0], &mut out);
        assert_eq!(out[0], 0xABCD);
    }

    #[test]
    fn routine_reselected_after_trilinear_flag() {
        let ctx = Context::new();
        let mut p = InterpParams::new(&ctx, &[2, 2, 2], 3, 1, 0).unwrap();
        p.flags |= CMS_LERP_FLAGS_TRILINEAR;
        p.set_interpolation_routine(&ctx).unwrap();
        assert!(matches!(p.interp, Interpolator::L16(_)));
        let q = InterpParams::new(&ctx, &[2, 2, 2], 3, 1, CMS_LERP_FLAGS_TRILINEAR).unwrap();
        let t: alloc::vec::Vec<u16> = (0..8).map(|i| (i * 9001) as u16).collect();
        let (mut a, mut b) = ([0u16], [0u16]);
        for x in [[0u16, 0, 0], [0x8000, 0x4000, 0xFFFF], [0xFFFF, 0xFFFF, 0xFFFF]] {
            p.eval16(&t, &x, &mut a);
            q.eval16(&t, &x, &mut b);
            assert_eq!(a, b);
        }
    }
}
