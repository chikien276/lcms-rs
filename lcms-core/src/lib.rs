//! Little-CMS 2 ported to Rust. `no_std + alloc`, memory buffers only.
//!
//! This is the module tree from `port/PLAN.md` section 2. Type and trait skeletons (section 3) live in
//! the module named by the owning unit; bodies marked `todo!("STUB(unit-id)")` are filled in later waves.
#![no_std]
// The only unsafe code is the audited libm FFI in `math::sys` (feature `system-libm`, PLAN 4.4).
#![cfg_attr(not(feature = "system-libm"), forbid(unsafe_code))]
#![cfg_attr(feature = "system-libm", deny(unsafe_code))]
#![allow(dead_code, unused_variables, unused_imports, clippy::new_without_default)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[macro_use]
pub mod error;
pub mod alloc_util;
pub mod alpha;
#[doc(hidden)]
pub mod alpha_ref;
pub mod cam02;
pub mod cfmt;
pub mod cgats;
pub mod context;
pub mod file_glue;
pub mod fixed;
pub mod format;
pub mod gamma;
pub mod gbd;
pub mod gmt;
pub mod half;
pub mod iccio;
pub mod intents;
pub mod intrp;
pub mod io;
pub mod lut;
pub mod math;
pub mod md5;
pub mod mtrx;
pub mod named;
pub mod opt;
pub mod pack;
pub mod pcs;
pub mod profile;
pub mod ps2;
pub mod samp;
pub mod sig;
pub mod tagtypes;
pub mod types;
pub mod virt;
#[doc(hidden)]
pub mod walk;
pub mod wtpnt;
pub mod xform;

#[doc(hidden)]
pub mod __private {
    pub use alloc::format;
}

pub use context::{Context, ContextBuilder, Plugin};
pub use error::{Error, ErrorCode, LogSink, Result};

#[cfg(test)]
mod shell_tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn auto_traits() {
        assert_send_sync::<Context>();
        assert_send_sync::<gamma::ToneCurve>();
        assert_send_sync::<lut::Pipeline>();
        assert_send_sync::<lut::Stage>();
        assert_send_sync::<tagtypes::TagValue>();
        assert_send_sync::<Error>();
        assert_send::<profile::Profile>(); // Send, deliberately not Sync (D4)
        assert_send_sync::<xform::Transform>();
    }

    #[test]
    fn pixel_format_is_transparent_u32() {
        assert_eq!(core::mem::size_of::<format::PixelFormat>(), 4);
    }
}
