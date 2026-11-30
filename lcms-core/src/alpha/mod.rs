//! Alpha (extra channel) copy, `src/cmsalpha.c`. Module root.
//!
//! Submodules: `convert` (alpha-convert, the sample converters and the 6x6 formatter table), `quantize`,
//! `layout` and `extra` (alpha-quantize-extra, float to integer quantizers, extra-channel offsets and
//! `_cmsHandleExtraChannels`).
pub mod convert;
pub mod extra;
pub mod layout;
pub mod quantize;

pub use extra::handle_extra_channels;
pub use quantize::{
    from_dbl_to_16, from_dbl_to_16se, from_dbl_to_8, from_flt_to_16, from_flt_to_16se, from_flt_to_8,
    from_hlf_to_16, from_hlf_to_16se, from_hlf_to_8, quick_saturate_byte,
};
