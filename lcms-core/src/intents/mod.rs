//! Rendering intents and linking. C: cmscnvrt.c. Units: intents-registry, pcs-conversion (pcs), icc-link (link),
//! black-preserve-k-only (kpreserve), black-preserve-k-plane (kplane).
use crate::context::Context;
use crate::error::Result;
use crate::lut::Pipeline;
use crate::profile::Profile;

pub mod kplane;
pub mod kpreserve;
pub mod link;
pub mod pcs;
pub mod registry;

pub trait IntentLinker: Send + Sync {
    fn link(
        &self,
        ctx: &Context,
        intents: &[u32],
        profiles: &[&Profile],
        bpc: &[bool],
        adapt: &[f64],
        flags: u32,
    ) -> Result<Pipeline>;
}
