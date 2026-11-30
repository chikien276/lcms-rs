//! Transform state, accessors and the transform plug-in chain (PLAN 3.9). C: src/cmsxform.c (the parts that
//! are not kernels, formatter selection or creation).
//!
//! * Observer adaptation state and alarm codes live in [`Context`] (context.rs, unit core-context). They are
//!   atomics that the runners read at run time, as C does (D3), so the transform does not copy them.
//!   `cmsSetAdaptationState`/`cmsSetAlarmCodes` without a context map to `Context::default()` in Rust.
//! * `cmsDeleteTransform` is `Drop`. The pipelines, colorant lists, sequence, kernel and user data are freed by
//!   their own destructors, so nothing is written here.
//! * `_cmsRegisterTransformPlugin` with data is `Context::register(Plugin::Transform(..))` (context.rs). The C
//!   `Data == NULL` form, which clears only the transform factory chain, is
//!   [`Context::unregister_transform_plugins`] below.
//! * `DupPluginTransformList` and `_cmsAllocTransformPluginChunk` are the Arc copy-on-write of [`Context`].
//! * `_cmsTransform2toTransformAdaptor` (the pre-2.8 plug-in adaptor) is dropped. It only exists to call the
//!   `OldXform` callback, and the Rust factory trait has no old form.
use super::Transform;
use crate::context::{Context, SchedulerEntry};
use crate::format::{Formatter, PixelFormat};
use crate::lut::Pipeline;
use crate::named::NamedColorList;
use alloc::boxed::Box;
use alloc::sync::Arc;
use core::any::Any;

/// C: `PixelSize` (src/cmsxform.c). Bytes per sample of a format. The double encoding (`T_BYTES == 0`) is 8.
pub fn pixel_size(fmt: PixelFormat) -> u32 {
    fmt.bytes_per_sample()
}

impl Transform {
    /// C: `cmsGetTransformContextID`. The C NULL-transform case has no Rust counterpart.
    pub fn context(&self) -> &Context {
        &self.ctx
    }

    /// C: `cmsGetTransformInputFormat`
    pub fn input_format(&self) -> PixelFormat {
        self.in_fmt
    }

    /// C: `cmsGetTransformOutputFormat`
    pub fn output_format(&self) -> PixelFormat {
        self.out_fmt
    }

    /// C: `cmsGetTransformPipeline`. The optimized pipeline (`Lut`), read-only.
    pub fn pipeline(&self) -> Option<&Pipeline> {
        self.lut.as_ref()
    }

    /// C: `cmsGetTransformGamutCheckPipeline`. Read-only.
    pub fn gamut_check_pipeline(&self) -> Option<&Pipeline> {
        self.gamut_check.as_ref()
    }

    /// C: `cmsGetTransformInputColorants`
    pub fn input_colorants(&self) -> Option<&NamedColorList> {
        self.input_colorants.as_ref()
    }

    /// C: `cmsGetTransformOutputColorants`
    pub fn output_colorants(&self) -> Option<&NamedColorList> {
        self.output_colorants.as_ref()
    }

    /// C: `_cmsGetTransformFormatters16`, as `(FromInput, ToOutput)`. C keeps the 16-bit and float formatter
    /// pairs apart and leaves the unused pair NULL. This struct has one slot per side, so a float formatter
    /// reads back as `None` here.
    pub fn formatters16(&self) -> (Option<&Formatter>, Option<&Formatter>) {
        let i = self.from_input.as_ref().filter(|f| matches!(f, Formatter::In16(_) | Formatter::Dyn16In(_)));
        let o = self.to_output.as_ref().filter(|f| matches!(f, Formatter::Out16(_) | Formatter::Dyn16Out(_)));
        (i, o)
    }

    /// C: `_cmsGetTransformFormattersFloat`, as `(FromInput, ToOutput)`. See [`Transform::formatters16`].
    pub fn formatters_float(&self) -> (Option<&Formatter>, Option<&Formatter>) {
        let i = self.from_input.as_ref().filter(|f| matches!(f, Formatter::InFloat(_) | Formatter::DynFloatIn(_)));
        let o = self.to_output.as_ref().filter(|f| matches!(f, Formatter::OutFloat(_) | Formatter::DynFloatOut(_)));
        (i, o)
    }

    /// C: `_cmsGetTransformFlags`. Returns `dwOriginalFlags`, the flags after `AllocEmptyTransform` mutated them
    /// (the `flags` field holds that value).
    pub fn flags(&self) -> u32 {
        self.flags
    }

    /// C: `_cmsGetTransformWorker`. `Some` only when a parallelization plug-in wrapped the kernel (C: `Worker`
    /// non-NULL).
    pub fn worker(&self) -> Option<&SchedulerEntry> {
        self.worker.as_ref()
    }

    /// C: `_cmsGetTransformMaxWorkers`. C zero-initialises the field, so this is 0 without a scheduler.
    pub fn max_workers(&self) -> i32 {
        self.worker.as_ref().map_or(0, |w| w.max_workers)
    }

    /// C: `_cmsGetTransformWorkerFlags`. Zero without a scheduler. The field is reserved in C.
    pub fn worker_flags(&self) -> u32 {
        self.worker.as_ref().map_or(0, |w| w.flags)
    }

    /// C: `_cmsGetTransformUserData`. Plug-in private state. The built-in kernels do not use it.
    pub fn user_data(&self) -> Option<&(dyn Any + Send + Sync)> {
        self.user_data.as_deref()
    }

    /// C: `_cmsSetTransformUserData`. The C `FreeUserData` callback is the `Drop` of the value being replaced or
    /// of the transform. `None` clears it. C does not free the old pointer, so Rust drops it: an output-neutral
    /// difference that only matters to the plug-in's own bookkeeping.
    pub fn set_user_data(&mut self, d: Option<Box<dyn Any + Send + Sync>>) {
        self.user_data = d;
    }
}

impl Context {
    /// C: `_cmsRegisterTransformPlugin(ctx, NULL)`. Clears the transform factory chain only. Other plug-in
    /// registries and the alarm codes and adaptation state stay as they are.
    pub fn unregister_transform_plugins(&mut self) {
        Arc::make_mut(&mut self.0).xform_factories.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Stride, TransformInfo};
    use crate::sig::ColorSpaceSig;
    use crate::types::{CieXyz, MAX_CHANNELS};
    use crate::xform::{Kernel, Scheduler, TransformFactory, TransformKernel, WorkSlice};
    use core::sync::atomic::{AtomicUsize, Ordering};

    fn nop(_: &Transform, _: &[u8], _: &mut [u8], _: u32, _: u32, _: &Stride) {}

    /// A transform with every field at its C zero/default value, for the accessors under test.
    fn blank(ctx: &Context, in_fmt: PixelFormat, out_fmt: PixelFormat, flags: u32) -> Transform {
        Transform {
            ctx: ctx.clone(),
            in_fmt,
            out_fmt,
            flags,
            lut: None,
            gamut_check: None,
            from_input: None,
            to_output: None,
            kernel: Kernel::Builtin(nop),
            cache_in: [0; MAX_CHANNELS],
            cache_out: [0; MAX_CHANNELS],
            entry_cs: ColorSpaceSig::RGB,
            exit_cs: ColorSpaceSig::LAB,
            entry_wp: CieXyz::default(),
            exit_wp: CieXyz::default(),
            sequence: None,
            input_colorants: None,
            output_colorants: None,
            rendering_intent: 0,
            adaptation_state: 1.0,
            worker: None,
            user_data: None,
        }
    }

    fn both_none(p: (Option<&Formatter>, Option<&Formatter>)) -> bool {
        p.0.is_none() && p.1.is_none()
    }

    fn u16_in(_: &TransformInfo, _: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
        pos
    }
    fn u16_out(_: &TransformInfo, _: &[u16; MAX_CHANNELS], _: &mut [u8], pos: usize, _: u32) -> usize {
        pos
    }
    fn f32_in(_: &TransformInfo, _: &mut [f32; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
        pos
    }
    fn f32_out(_: &TransformInfo, _: &[f32; MAX_CHANNELS], _: &mut [u8], pos: usize, _: u32) -> usize {
        pos
    }

    #[test]
    fn pixel_size_is_t_bytes_with_double_as_eight() {
        // PixelSize reads only T_BYTES (the low three bits). Vary the other bits as well.
        for hi in [0u32, 0x0040_0000, 0x0000_0038, 0xFFFF_FFF8, 0x1234_5670] {
            for b in 0..8u32 {
                let fmt = PixelFormat(hi | b);
                let want = if b == 0 { 8 } else { b };
                assert_eq!(pixel_size(fmt), want, "fmt={:#x}", fmt.0);
            }
        }
    }

    #[test]
    fn accessors_return_stored_fields() {
        let ctx = Context::new();
        let t = blank(&ctx, PixelFormat(0x0001_8009), PixelFormat(0x0001_0011), 0x1234);
        assert!(alloc::sync::Arc::ptr_eq(&t.context().0, &ctx.0));
        assert_eq!(t.input_format(), PixelFormat(0x0001_8009));
        assert_eq!(t.output_format(), PixelFormat(0x0001_0011));
        assert_eq!(t.flags(), 0x1234);
        assert!(t.pipeline().is_none() && t.gamut_check_pipeline().is_none());
        assert!(t.input_colorants().is_none() && t.output_colorants().is_none());
    }

    #[test]
    fn scheduler_fields_are_zero_without_worker() {
        let ctx = Context::new();
        let t = blank(&ctx, PixelFormat(0), PixelFormat(0), 0);
        assert!(t.worker().is_none());
        assert_eq!(t.max_workers(), 0);
        assert_eq!(t.worker_flags(), 0);
    }

    struct Sched;
    impl Scheduler for Sched {
        fn run(
            &self,
            _: &Transform,
            _: &[u8],
            _: &mut [u8],
            _: u32,
            _: u32,
            _: &Stride,
            _: &(dyn Fn(&WorkSlice, &[u8], &mut [u8]) + Sync),
        ) {
        }
    }

    #[test]
    fn scheduler_fields_follow_worker_entry() {
        let ctx = Context::new();
        let mut t = blank(&ctx, PixelFormat(0), PixelFormat(0), 0);
        t.worker = Some(SchedulerEntry { max_workers: -1, flags: 0xABC, scheduler: alloc::sync::Arc::new(Sched) });
        assert!(t.worker().is_some());
        assert_eq!(t.max_workers(), -1);
        assert_eq!(t.worker_flags(), 0xABC);
    }

    #[test]
    fn formatter_getters_filter_by_width_and_side() {
        let ctx = Context::new();
        let mut t = blank(&ctx, PixelFormat(0), PixelFormat(0), 0);
        // 16-bit pair: both readable through formatters16, neither through formatters_float.
        t.from_input = Some(Formatter::In16(u16_in));
        t.to_output = Some(Formatter::Out16(u16_out));
        let (i, o) = t.formatters16();
        assert!(matches!(i, Some(Formatter::In16(_))) && matches!(o, Some(Formatter::Out16(_))));
        assert!(both_none(t.formatters_float()));
        // Float pair: the reverse.
        t.from_input = Some(Formatter::InFloat(f32_in));
        t.to_output = Some(Formatter::OutFloat(f32_out));
        assert!(both_none(t.formatters16()));
        let (i, o) = t.formatters_float();
        assert!(matches!(i, Some(Formatter::InFloat(_))) && matches!(o, Some(Formatter::OutFloat(_))));
        // A 16-bit formatter on the output side is not an input formatter.
        t.from_input = Some(Formatter::Out16(u16_out));
        assert!(t.formatters16().0.is_none());
    }

    struct Counted(alloc::sync::Arc<AtomicUsize>);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn user_data_round_trip_and_drop() {
        let ctx = Context::new();
        let mut t = blank(&ctx, PixelFormat(0), PixelFormat(0), 0);
        assert!(t.user_data().is_none());
        let drops = alloc::sync::Arc::new(AtomicUsize::new(0));
        t.set_user_data(Some(Box::new(Counted(drops.clone()))));
        assert!(t.user_data().unwrap().downcast_ref::<Counted>().is_some());
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        t.set_user_data(Some(Box::new(7u32)));
        assert_eq!(drops.load(Ordering::Relaxed), 1); // old value dropped
        assert_eq!(t.user_data().unwrap().downcast_ref::<u32>(), Some(&7));
        t.set_user_data(None);
        assert!(t.user_data().is_none());
    }

    struct Factory;
    impl TransformFactory for Factory {
        fn make(
            &self,
            _: &Context,
            _: &mut Option<Pipeline>,
            _: &mut PixelFormat,
            _: &mut PixelFormat,
            _: &mut u32,
        ) -> Option<Box<dyn TransformKernel>> {
            None
        }
    }

    #[test]
    fn unregister_transform_plugins_is_scoped_and_copy_on_write() {
        let mut c = Context::new();
        c.register(crate::context::Plugin::Transform(alloc::sync::Arc::new(Factory))).unwrap();
        c.register(crate::context::Plugin::Transform(alloc::sync::Arc::new(Factory))).unwrap();
        c.register(crate::context::Plugin::Optimization(alloc::sync::Arc::new(NoOpt))).unwrap();
        let d = c.clone();
        assert_eq!(c.xform_plugins().len(), 2);
        c.unregister_transform_plugins();
        assert!(c.xform_plugins().is_empty());
        assert_eq!(c.optimizer_plugins().len(), 1); // other registries untouched
        assert_eq!(d.xform_plugins().len(), 2); // clone keeps its chain
    }

    struct NoOpt;
    impl crate::opt::Optimizer for NoOpt {
        fn optimize(
            &self,
            _: &Context,
            _: &mut Pipeline,
            _: u32,
            _: &mut PixelFormat,
            _: &mut PixelFormat,
            _: &mut u32,
        ) -> bool {
            false
        }
    }
}
