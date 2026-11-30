//! Context and plugin registration (PLAN 3.2). Unit: core-context fills `register*` and friends.
use crate::error::{ErrorCode, LogSink, Result};
use crate::format::FormatterFactory;
use crate::gamma::ParametricCurves;
use crate::intents::IntentLinker;
use crate::intrp::InterpolatorFactory;
use crate::io::IoHandler;
use crate::opt::Optimizer;
use crate::profile::HeaderHandler;
use crate::sig::{TagSig, MAX_TYPES_IN_LCMS_PLUGIN};
use crate::tagtypes::{TagDescriptor, TagTypeHandler};
use crate::types::MAX_CHANNELS;
use crate::xform::{Scheduler, TransformFactory};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;
use core::sync::atomic::{AtomicU16, AtomicU64, Ordering};

/// `Clone` == `cmsDupContext` (cheap Arc clone, copy-on-write on `register`).
#[derive(Clone)]
pub struct Context(pub(crate) Arc<ContextInner>);

#[derive(Clone)]
pub struct IntentEntry {
    pub intent: u32,
    pub description: String,
    pub link: Arc<dyn IntentLinker>,
}

#[derive(Clone)]
pub struct SchedulerEntry {
    pub max_workers: i32,
    pub flags: u32,
    pub scheduler: Arc<dyn Scheduler>,
}

#[derive(Clone)]
pub struct HeaderEntry {
    pub icc_version: u32,
    pub handler: Arc<dyn HeaderHandler>,
}

pub struct ContextInner {
    pub(crate) user_data: Option<Arc<dyn Any + Send + Sync>>,
    pub(crate) log: Option<Arc<dyn LogSink>>,
    /// default `[0x7F00; 3]` + zeros
    pub(crate) alarm_codes: [AtomicU16; MAX_CHANNELS],
    /// f64 bits, default 1.0
    pub(crate) adaptation_state: AtomicU64,
    pub(crate) interp: Option<Arc<dyn InterpolatorFactory>>,
    pub(crate) curves: Vec<Arc<dyn ParametricCurves>>,
    pub(crate) formatters: Vec<Arc<dyn FormatterFactory>>,
    pub(crate) tag_types: Vec<Arc<dyn TagTypeHandler>>,
    pub(crate) mpe_types: Vec<Arc<dyn TagTypeHandler>>,
    pub(crate) tags: Vec<(TagSig, TagDescriptor)>,
    pub(crate) intents: Vec<IntentEntry>,
    pub(crate) optimizers: Vec<Arc<dyn Optimizer>>,
    pub(crate) xform_factories: Vec<Arc<dyn TransformFactory>>,
    pub(crate) scheduler: Option<SchedulerEntry>,
    pub(crate) header: Option<HeaderEntry>,
}

impl Clone for ContextInner {
    fn clone(&self) -> Self {
        ContextInner {
            user_data: self.user_data.clone(),
            log: self.log.clone(),
            alarm_codes: core::array::from_fn(|i| {
                AtomicU16::new(self.alarm_codes[i].load(Ordering::Relaxed))
            }),
            adaptation_state: AtomicU64::new(self.adaptation_state.load(Ordering::Relaxed)),
            interp: self.interp.clone(),
            curves: self.curves.clone(),
            formatters: self.formatters.clone(),
            tag_types: self.tag_types.clone(),
            mpe_types: self.mpe_types.clone(),
            tags: self.tags.clone(),
            intents: self.intents.clone(),
            optimizers: self.optimizers.clone(),
            xform_factories: self.xform_factories.clone(),
            scheduler: self.scheduler.clone(),
            header: self.header.clone(),
        }
    }
}

pub enum Plugin {
    Interpolation(Arc<dyn InterpolatorFactory>),
    ParametricCurves(Arc<dyn ParametricCurves>),
    Formatters(Arc<dyn FormatterFactory>),
    TagType(Arc<dyn TagTypeHandler>),
    MultiProcessElement(Arc<dyn TagTypeHandler>),
    Tag { sig: TagSig, desc: TagDescriptor },
    RenderingIntent { intent: u32, description: String, link: Arc<dyn IntentLinker> },
    Optimization(Arc<dyn Optimizer>),
    Transform(Arc<dyn TransformFactory>),
    Parallelization { max_workers: i32, flags: u32, scheduler: Arc<dyn Scheduler> },
    Header { icc_version: u32, handler: Arc<dyn HeaderHandler> },
}

impl ContextInner {
    fn defaults() -> Self {
        ContextInner {
            user_data: None,
            log: None,
            alarm_codes: core::array::from_fn(|i| AtomicU16::new(if i < 3 { 0x7F00 } else { 0 })),
            adaptation_state: AtomicU64::new(1.0f64.to_bits()),
            interp: None,
            curves: Vec::new(),
            formatters: Vec::new(),
            tag_types: Vec::new(),
            mpe_types: Vec::new(),
            tags: Vec::new(),
            intents: Vec::new(),
            optimizers: Vec::new(),
            xform_factories: Vec::new(),
            scheduler: None,
            header: None,
        }
    }
}

impl Context {
    /// C: `cmsCreateContext(NULL, NULL)`
    pub fn new() -> Self {
        Context(Arc::new(ContextInner::defaults()))
    }
    pub fn with_user_data(d: Arc<dyn Any + Send + Sync>) -> Self {
        let mut inner = ContextInner::defaults();
        inner.user_data = Some(d);
        Context(Arc::new(inner))
    }
    /// C: `cmsPluginTHR` for a single plug-in node (src/cmsplugin.c). The magic/version checks of C have no
    /// Rust counterpart (the enum is the type tag), so registration cannot fail; the `Result` is kept for API stability.
    /// Prepend semantics (newest first) for list registries, replace semantics for the single slots.
    pub fn register(&mut self, p: Plugin) -> Result<()> {
        let inner = Arc::make_mut(&mut self.0);
        match p {
            // C: _cmsRegisterInterpPlugin
            Plugin::Interpolation(f) => inner.interp = Some(f),
            // C: _cmsRegisterParametricCurvesPlugin (nFunctions capped to MAX_TYPES_IN_LCMS_PLUGIN)
            Plugin::ParametricCurves(c) => {
                let c: Arc<dyn ParametricCurves> =
                    if c.types().len() > MAX_TYPES_IN_LCMS_PLUGIN { Arc::new(CappedCurves(c)) } else { c };
                inner.curves.insert(0, c)
            }
            // C: _cmsRegisterFormattersPlugin
            Plugin::Formatters(f) => inner.formatters.insert(0, f),
            // C: _cmsRegisterTagTypePlugin
            Plugin::TagType(h) => inner.tag_types.insert(0, h),
            // C: _cmsRegisterMultiProcessElementPlugin
            Plugin::MultiProcessElement(h) => inner.mpe_types.insert(0, h),
            // C: _cmsRegisterTagPlugin
            Plugin::Tag { sig, desc } => inner.tags.insert(0, (sig, desc)),
            // C: _cmsRegisterRenderingIntentPlugin (description truncated to 255 bytes)
            Plugin::RenderingIntent { intent, mut description, link } => {
                if description.len() > 255 {
                    let mut n = 255;
                    while !description.is_char_boundary(n) {
                        n -= 1;
                    }
                    description.truncate(n);
                }
                inner.intents.insert(0, IntentEntry { intent, description, link })
            }
            // C: _cmsRegisterOptimizationPlugin
            Plugin::Optimization(o) => inner.optimizers.insert(0, o),
            // C: _cmsRegisterTransformPlugin
            Plugin::Transform(t) => inner.xform_factories.insert(0, t),
            // C: _cmsRegisterParallelizationPlugin
            Plugin::Parallelization { max_workers, flags, scheduler } => {
                inner.scheduler = Some(SchedulerEntry { max_workers, flags, scheduler })
            }
            // C: _cmsRegisterHeaderPlugin
            Plugin::Header { icc_version, handler } => {
                inner.header = Some(HeaderEntry { icc_version, handler })
            }
        }
        Ok(())
    }
    /// Partial registration on failure, like C (no rollback).
    pub fn register_all(&mut self, ps: impl IntoIterator<Item = Plugin>) -> Result<()> {
        for p in ps {
            self.register(p)?;
        }
        Ok(())
    }
    /// C: `cmsUnregisterPluginsTHR`. Resets every plug-in registry; user data, log sink,
    /// alarm codes and adaptation state are untouched (as in C).
    pub fn unregister_plugins(&mut self) {
        let inner = Arc::make_mut(&mut self.0);
        inner.interp = None;
        inner.curves.clear();
        inner.formatters.clear();
        inner.tag_types.clear();
        inner.mpe_types.clear();
        inner.tags.clear();
        inner.intents.clear();
        inner.optimizers.clear();
        inner.xform_factories.clear();
        inner.scheduler = None;
        inner.header = None;
    }
    /// C: `cmsDupContext(ctx, NewUserData)`. Unlike `Clone` (shared `Arc`, shared atomics until the
    /// first copy-on-write), this deep-copies alarm codes and adaptation state so the two contexts
    /// are independent. `new_user_data == None` keeps the source's user data.
    pub fn dup(&self, new_user_data: Option<Arc<dyn Any + Send + Sync>>) -> Context {
        let mut inner = (*self.0).clone();
        if new_user_data.is_some() {
            inner.user_data = new_user_data;
        }
        Context(Arc::new(inner))
    }
    /// C: `cmsGetContextUserData`, as a shareable handle.
    pub fn user_data_arc(&self) -> Option<Arc<dyn Any + Send + Sync>> {
        self.0.user_data.clone()
    }
    /// Plug-in lookups used by the owning modules (newest first). Built-ins are searched by the caller afterwards.
    pub(crate) fn interp_plugin(&self) -> Option<&Arc<dyn InterpolatorFactory>> {
        self.0.interp.as_ref()
    }
    pub(crate) fn curve_plugins(&self) -> &[Arc<dyn ParametricCurves>] {
        &self.0.curves
    }
    pub(crate) fn formatter_plugins(&self) -> &[Arc<dyn FormatterFactory>] {
        &self.0.formatters
    }
    pub(crate) fn tag_type_plugins(&self) -> &[Arc<dyn TagTypeHandler>] {
        &self.0.tag_types
    }
    pub(crate) fn mpe_type_plugins(&self) -> &[Arc<dyn TagTypeHandler>] {
        &self.0.mpe_types
    }
    pub(crate) fn tag_plugins(&self) -> &[(TagSig, TagDescriptor)] {
        &self.0.tags
    }
    pub(crate) fn intent_plugins(&self) -> &[IntentEntry] {
        &self.0.intents
    }
    pub(crate) fn optimizer_plugins(&self) -> &[Arc<dyn Optimizer>] {
        &self.0.optimizers
    }
    pub(crate) fn xform_plugins(&self) -> &[Arc<dyn TransformFactory>] {
        &self.0.xform_factories
    }
    pub(crate) fn scheduler_plugin(&self) -> Option<&SchedulerEntry> {
        self.0.scheduler.as_ref()
    }
    pub(crate) fn header_plugin(&self) -> Option<&HeaderEntry> {
        self.0.header.as_ref()
    }
    pub fn user_data(&self) -> Option<&(dyn Any + Send + Sync)> {
        self.0.user_data.as_deref()
    }
    pub fn set_log_sink(&mut self, s: Option<Arc<dyn LogSink>>) {
        Arc::make_mut(&mut self.0).log = s;
    }
    /// `&self`: atomics, visible to existing transforms (C semantics).
    pub fn set_alarm_codes(&self, c: &[u16; MAX_CHANNELS]) {
        for (a, v) in self.0.alarm_codes.iter().zip(c.iter()) {
            a.store(*v, Ordering::Relaxed);
        }
    }
    pub fn alarm_codes(&self) -> [u16; MAX_CHANNELS] {
        core::array::from_fn(|i| self.0.alarm_codes[i].load(Ordering::Relaxed))
    }
    /// `d < 0` queries only. Returns the previous value.
    pub fn set_adaptation_state(&self, d: f64) -> f64 {
        let prev = f64::from_bits(self.0.adaptation_state.load(Ordering::Relaxed));
        if d >= 0.0 {
            self.0.adaptation_state.store(d.to_bits(), Ordering::Relaxed);
        }
        prev
    }
    pub(crate) fn warn(&self, code: ErrorCode, msg: &str) {
        if let Some(l) = &self.0.log {
            l.log(code, msg);
        }
    }
}

/// Wrapper capping a plug-in's function list to `MAX_TYPES_IN_LCMS_PLUGIN`, as C does at registration.
struct CappedCurves(Arc<dyn ParametricCurves>);
impl ParametricCurves for CappedCurves {
    fn types(&self) -> &[(i32, u32)] {
        let t = self.0.types();
        &t[..t.len().min(MAX_TYPES_IN_LCMS_PLUGIN)]
    }
    fn eval(&self, ty: i32, params: &[f64; 10], r: f64) -> f64 {
        self.0.eval(ty, params, r)
    }
}

/// Builder == `cmsCreateContext(Plugin, UserData)`.
#[derive(Default)]
pub struct ContextBuilder {
    user_data: Option<Arc<dyn Any + Send + Sync>>,
    log: Option<Arc<dyn LogSink>>,
    plugins: Vec<Plugin>,
}

impl ContextBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn user_data(mut self, d: Arc<dyn Any + Send + Sync>) -> Self {
        self.user_data = Some(d);
        self
    }
    pub fn log_sink(mut self, s: Arc<dyn LogSink>) -> Self {
        self.log = Some(s);
        self
    }
    pub fn plugin(mut self, p: Plugin) -> Self {
        self.plugins.push(p);
        self
    }
    /// C: `cmsCreateContext`; a failing registration discards the context.
    pub fn build(self) -> Result<Context> {
        let mut c = Context::new();
        {
            let i = Arc::make_mut(&mut c.0);
            i.user_data = self.user_data;
            i.log = self.log;
        }
        c.register_all(self.plugins)?;
        Ok(c)
    }
}

impl Default for Context {
    fn default() -> Self {
        Context::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::sync::Arc;
    use core::sync::atomic::AtomicUsize;

    #[test]
    fn defaults() {
        let c = Context::new();
        let a = c.alarm_codes();
        assert_eq!(&a[..4], &[0x7F00, 0x7F00, 0x7F00, 0]);
        assert_eq!(c.set_adaptation_state(-1.0), 1.0);
        assert_eq!(c.set_adaptation_state(0.5), 1.0);
        assert_eq!(c.set_adaptation_state(-1.0), 0.5);
    }

    #[test]
    fn clone_shares_alarm_state_until_cow() {
        let c = Context::new();
        let d = c.clone();
        c.set_alarm_codes(&[1; MAX_CHANNELS]);
        assert_eq!(d.alarm_codes()[0], 1); // shared Arc
        struct S(Arc<AtomicUsize>);
        impl LogSink for S {
            fn log(&self, _: ErrorCode, _: &str) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let n = Arc::new(AtomicUsize::new(0));
        let mut e = c.clone();
        e.set_log_sink(Some(Arc::new(S(n.clone()))));
        e.warn(ErrorCode::Range, "x");
        c.warn(ErrorCode::Range, "x"); // COW: original has no sink
        assert_eq!(n.load(Ordering::Relaxed), 1);
    }

    struct Hdr;
    impl HeaderHandler for Hdr {
        fn read(&self, _: &mut crate::profile::Profile, _: &mut dyn IoHandler) -> bool {
            true
        }
        fn write(&self, _: &crate::profile::Profile, _: &mut dyn IoHandler) -> bool {
            true
        }
    }
    struct Opt;
    impl Optimizer for Opt {
        fn optimize(
            &self,
            _: &Context,
            _: &mut crate::lut::Pipeline,
            _: u32,
            _: &mut crate::format::PixelFormat,
            _: &mut crate::format::PixelFormat,
            _: &mut u32,
        ) -> bool {
            false
        }
    }
    struct Curves(usize);
    impl ParametricCurves for Curves {
        fn types(&self) -> &[(i32, u32)] {
            const T: [(i32, u32); 30] = [(1, 1); 30];
            &T[..self.0]
        }
        fn eval(&self, _: i32, _: &[f64; 10], r: f64) -> f64 {
            r
        }
    }

    #[test]
    fn register_order_replace_and_unregister() {
        let mut c = Context::new();
        let a: Arc<dyn Optimizer> = Arc::new(Opt);
        let b: Arc<dyn Optimizer> = Arc::new(Opt);
        c.register_all([Plugin::Optimization(a.clone()), Plugin::Optimization(b.clone())]).unwrap();
        assert!(Arc::ptr_eq(&c.optimizer_plugins()[0], &b)); // newest first
        c.register(Plugin::Header { icc_version: 1, handler: Arc::new(Hdr) }).unwrap();
        c.register(Plugin::Header { icc_version: 2, handler: Arc::new(Hdr) }).unwrap();
        assert_eq!(c.header_plugin().unwrap().icc_version, 2); // replace
        c.register(Plugin::ParametricCurves(Arc::new(Curves(30)))).unwrap();
        assert_eq!(c.curve_plugins()[0].types().len(), MAX_TYPES_IN_LCMS_PLUGIN);
        let d = c.clone();
        c.unregister_plugins();
        assert!(c.optimizer_plugins().is_empty() && c.header_plugin().is_none());
        assert_eq!(d.optimizer_plugins().len(), 2); // COW: clone keeps plugins
    }

    #[test]
    fn dup_is_independent_and_user_data() {
        let c = ContextBuilder::new().user_data(Arc::new(7u32)).build().unwrap();
        let d = c.dup(None);
        c.set_alarm_codes(&[9; MAX_CHANNELS]);
        c.set_adaptation_state(0.25);
        assert_eq!(d.alarm_codes()[0], 0x7F00);
        assert_eq!(d.set_adaptation_state(-1.0), 1.0);
        assert_eq!(d.user_data().unwrap().downcast_ref::<u32>(), Some(&7));
        let e = c.dup(Some(Arc::new(8u32)));
        assert_eq!(e.user_data().unwrap().downcast_ref::<u32>(), Some(&8));
        assert_eq!(e.alarm_codes()[0], 9);
    }

    #[test]
    fn intent_description_truncated() {
        struct L;
        impl IntentLinker for L {
            fn link(
                &self,
                _: &Context,
                _: &[u32],
                _: &[&crate::profile::Profile],
                _: &[bool],
                _: &[f64],
                _: u32,
            ) -> Result<crate::lut::Pipeline> {
                unimplemented!()
            }
        }
        let mut c = Context::new();
        c.register(Plugin::RenderingIntent { intent: 99, description: "é".repeat(200), link: Arc::new(L) })
            .unwrap();
        assert_eq!(c.intent_plugins()[0].description.len(), 254);
    }
}
