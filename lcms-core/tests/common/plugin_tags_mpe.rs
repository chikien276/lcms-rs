//! Shared Rust side of the tag-type and MPE plug-in checks of `testbed/testplugin.c`
//! (unit `test-plugin-tags-mpe`). Included by path from `lcms-diff/tests/testbed_plugin_tags_mpe.rs`.
#![allow(dead_code)]

use lcms_core::io::codec::{read_u16, read_u32, write_u16, write_u32};
use lcms_core::io::{FixedClock, IoHandler};
use lcms_core::lut::stage::custom_stage;
use lcms_core::lut::{Pipeline, Stage, StageImpl, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{StageSig, TagSig, TagTypeSig};
use lcms_core::tagtypes::{HandlerCx, TagDescriptor, TagTypeHandler, TagValue};
use lcms_core::types::DateTime;
use lcms_core::{cms_err, Context, Plugin, Result};
use std::any::Any;
use std::borrow::Cow;
use std::sync::Arc;

/// C: `SigIntType` ('tttH', also the tag signature `SigInt`).
pub const SIG_INT_TYPE: TagTypeSig = TagTypeSig(0x7474_7448);
pub const SIG_INT: TagSig = TagSig(0x7474_7448);
/// C: `SigInt32` ('tttI'), a new tag stored with the built-in `cmsSigUInt32ArrayType`.
pub const SIG_INT32: TagSig = TagSig(0x7474_7449);
/// C: `SigNegateType` ('n   ').
pub const SIG_NEGATE: StageSig = StageSig(0x6E20_2020);

/// C: `Type_int_Read/Write/Dup` (`Type_int_Free` is `Drop`).
pub struct IntHandler;

impl TagTypeHandler for IntHandler {
    fn signature(&self) -> TagTypeSig {
        SIG_INT_TYPE
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        let v = read_u32(io)?;
        Ok((TagValue::Custom(Box::new(v)), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n: u32) -> Result<()> {
        match v {
            TagValue::Custom(b) => match b.downcast_ref::<u32>() {
                Some(x) => write_u32(io, *x),
                None => Err(cms_err!(Range, "not a u32")),
            },
            _ => Err(cms_err!(Range, "not a u32")),
        }
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        match v {
            TagValue::Custom(b) => match b.downcast_ref::<u32>() {
                Some(x) => Ok(TagValue::Custom(Box::new(*x))),
                None => Err(cms_err!(Range, "not a u32")),
            },
            _ => Err(cms_err!(Range, "not a u32")),
        }
    }
}

/// C: `HiddenTagPluginSample`, `HiddenTagPluginSample2`, `TagTypePluginSample` (the C `next` chain becomes a list).
pub fn tag_type_plugins() -> Vec<Plugin> {
    vec![
        Plugin::TagType(Arc::new(IntHandler)),
        Plugin::Tag {
            sig: SIG_INT32,
            desc: TagDescriptor { elem_count: 1, supported_types: Cow::Owned(vec![TagTypeSig::U_INT32_ARRAY]), decide_type: None },
        },
        Plugin::Tag {
            sig: SIG_INT,
            desc: TagDescriptor { elem_count: 1, supported_types: Cow::Owned(vec![SIG_INT_TYPE]), decide_type: None },
        },
    ]
}

/// C: `EvaluateNegate` (`1.0f - In[k]`, three channels).
#[derive(Clone)]
pub struct Negate;

impl StageImpl for Negate {
    fn eval(&self, input: &[f32], out: &mut [f32]) {
        out[0] = 1.0f32 - input[0];
        out[1] = 1.0f32 - input[1];
        out[2] = 1.0f32 - input[2];
    }
    fn box_clone(&self) -> Box<dyn StageImpl> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// C: `StageAllocNegate`.
pub fn stage_alloc_negate() -> Stage {
    custom_stage(SIG_NEGATE, 3, 3, Box::new(Negate)).expect("negate stage")
}

/// C: `Type_negate_Read/Write`.
pub struct NegateHandler;

impl TagTypeHandler for NegateHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig(SIG_NEGATE.0)
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        let chans = read_u16(io)?;
        if chans != 3 {
            return Err(cms_err!(Range, "negate stage needs 3 channels"));
        }
        Ok((TagValue::Custom(Box::new(stage_alloc_negate())), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _v: &TagValue, _n: u32) -> Result<()> {
        write_u16(io, 3)
    }
    fn dup(&self, _v: &TagValue, _n: u32) -> Result<TagValue> {
        // C: NULL DupPtr; the generic MPE dup clones the stage and never calls this.
        Err(cms_err!(Range, "negate handler has no dup"))
    }
}

pub fn mpe_plugin() -> Plugin {
    Plugin::MultiProcessElement(Arc::new(NegateHandler))
}

/// C: `ctx = WatchDogContext(NULL); cmsPluginTHR(ctx, ..); cpy = DupContext(ctx); cpy2 = DupContext(cpy);`
/// followed by deleting the first two. Returns the innermost copy.
pub fn plugin_context(plugins: Vec<Plugin>) -> Context {
    let mut ctx = Context::new();
    for p in plugins {
        ctx.register(p).expect("register");
    }
    ctx.dup(None).dup(None)
}

pub fn fixed_clock() -> FixedClock {
    FixedClock(DateTime { year: 2020, month: 1, day: 2, hours: 3, minutes: 4, seconds: 5 })
}

/// C: `CheckTagTypePlugin` up to `cmsSaveProfileToMem`. Returns the profile bytes.
pub fn tag_type_profile_bytes(ctx: &Context, my_tag: u32, my_tag32: u32) -> Vec<u8> {
    let mut h = Profile::placeholder_with_clock(ctx, &fixed_clock());
    h.write_tag(SIG_INT, Some(TagValue::Custom(Box::new(my_tag)))).expect("write tttH");
    h.write_tag(SIG_INT32, Some(TagValue::U32Array(vec![my_tag32]))).expect("write tttI");
    h.save_to_vec(&fixed_clock()).expect("save")
}

/// C: the read half of `CheckTagTypePlugin`: `(tttH, tttI)` values, `None` when `cmsReadTag` is NULL.
pub fn read_int_tags(ctx: &Context, bytes: &[u8]) -> (Option<u32>, Option<u32>) {
    let h = Profile::open_mem(ctx, bytes).expect("open");
    let a = h.read_tag(SIG_INT).ok().flatten().and_then(|v| match &*v {
        TagValue::Custom(b) => b.downcast_ref::<u32>().copied(),
        _ => None,
    });
    let b = h.read_tag(SIG_INT32).ok().flatten().and_then(|v| match &*v {
        TagValue::U32Array(a) => a.first().copied(),
        _ => None,
    });
    (a, b)
}

pub fn negate_pipeline(ctx: &Context) -> Pipeline {
    let _ = ctx;
    let mut p = Pipeline::new(3, 3).expect("pipeline");
    p.insert_stage(StageLoc::Begin, stage_alloc_negate()).expect("insert");
    p
}

/// C: `CheckMPEPlugin` up to `cmsSaveProfileToMem`.
pub fn mpe_profile_bytes(ctx: &Context) -> Vec<u8> {
    let mut h = Profile::placeholder_with_clock(ctx, &fixed_clock());
    let p = negate_pipeline(ctx);
    h.write_tag(TagSig::D_TO_B3, Some(TagValue::Lut(p))).expect("write DToB3");
    h.save_to_vec(&fixed_clock()).expect("save")
}

/// Evaluates the DToB3 pipeline read back from `bytes`, `None` when `cmsReadTag` is NULL.
pub fn read_mpe_eval(ctx: &Context, bytes: &[u8], input: [f32; 3]) -> Option<[f32; 3]> {
    let h = Profile::open_mem(ctx, bytes).expect("open");
    let v = h.read_tag(TagSig::D_TO_B3).ok().flatten()?;
    match &*v {
        TagValue::Lut(p) => {
            let mut out = [0f32; 3];
            p.eval_f32(&input, &mut out);
            Some(out)
        }
        _ => None,
    }
}
