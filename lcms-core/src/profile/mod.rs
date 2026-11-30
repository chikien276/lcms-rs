//! Profile container (PLAN 3.8). C: cmsio0.c.
//!
//! Units: io0-profile-struct (this file: struct, placeholder, accessors in `accessors`), io0-version
//! (`version`), io0-header-rw (`header`, and the `open_*` constructors below), io0-tag-dir (`tagdir`),
//! io0-tag-rw (`tagrw`), io0-save (`save`).
use crate::context::Context;
use crate::error::Result;
use crate::io::{Clock, IoHandler};
use crate::sig::{PlatformSig, ProfileClassSig, TagSig};
use crate::tagtypes::{TagTypeHandler, TagValue};
use crate::types::{DateTime, IccHeader};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;
use core::cell::{OnceCell, RefCell};

pub mod accessors;
pub mod header;
pub mod save;
pub mod tagdir;
pub mod tagrw;
pub mod version;

/// C: `lcmsSignature` ('lcms', lcms2.h). Default CMM and creator of a new profile.
pub const LCMS_SIGNATURE: u32 = 0x6c636d73;

/// One entry of the tag directory (C: the parallel arrays `TagNames`, `TagLinked`, `TagOffsets`,
/// `TagSizes`, `TagSaveAsRaw`, `TagPtrs`, `TagTypeHandlers` of `_cmsICCPROFILE`).
pub struct TagSlot {
    pub sig: TagSig,
    pub linked: Option<TagSig>,
    pub offset: u32,
    pub size: u32,
    pub save_as_raw: bool,
    /// Lazy decode cache (D4).
    pub(crate) cooked: OnceCell<Arc<TagValue>>,
    pub(crate) raw: Option<Vec<u8>>,
    pub(crate) handler: Option<Arc<dyn TagTypeHandler>>,
    /// Handler recorded by a lazy `read_tag` (C sets `TagTypeHandlers[n]` on read; `&self` cannot touch `handler`).
    pub(crate) read_handler: OnceCell<Arc<dyn TagTypeHandler>>,
}

impl TagSlot {
    /// A directory slot with no payload, no link and no type handler. C: a zeroed slot with `TagNames[i] = sig`.
    pub(crate) fn new(sig: TagSig) -> Self {
        TagSlot {
            sig,
            linked: None,
            offset: 0,
            size: 0,
            save_as_raw: false,
            cooked: OnceCell::new(),
            raw: None,
            handler: None,
            read_handler: OnceCell::new(),
        }
    }
}

/// `Send` but not `Sync` because of the `OnceCell` cache (D4).
pub struct Profile {
    pub(crate) ctx: Context,
    ///
    /// DIVERGENCE(io0-tag-rw): wrapped in a `RefCell` so `read_tag(&self)` can seek and read the handler.
    pub(crate) io: Option<RefCell<Box<dyn IoHandler + Send>>>,
    pub(crate) header: IccHeader,
    /// C: `Icc->Created`. This is the authoritative creation date. `header.date` is not read by the accessors.
    pub(crate) created: DateTime,
    /// at most `MAX_TABLE_TAG` (100)
    pub(crate) tags: Vec<TagSlot>,
    pub(crate) is_write: bool,
    pub(crate) user_data: Option<Box<dyn Any + Send>>,
}

impl Profile {
    /// C: `cmsCreateProfilePlaceholder`, with the creation date set to the zero `DateTime`.
    ///
    /// DIVERGENCE(io0-profile-struct): C stamps `Created` with the wall clock. This constructor has no clock,
    /// so use [`Profile::placeholder_with_clock`] for C-equivalent output (D13).
    pub fn placeholder(ctx: &Context) -> Self {
        Self::placeholder_at(ctx, DateTime::default())
    }

    /// C: `cmsCreateProfilePlaceholder`. `Created` is read from the injected clock (D13), as `_cmsGetTime` does.
    pub fn placeholder_with_clock(ctx: &Context, clock: &dyn Clock) -> Self {
        Self::placeholder_at(ctx, clock.now_utc())
    }

    fn placeholder_at(ctx: &Context, created: DateTime) -> Self {
        // C: zeroed struct, then Version 2.1, CMM and creator 'lcms', platform Macintosh (the non-Windows
        // default, hardcoded on every target), device class Display.
        let header = IccHeader {
            version: 0x0210_0000,
            cmm_id: LCMS_SIGNATURE,
            creator: LCMS_SIGNATURE,
            platform: PlatformSig::MACINTOSH,
            device_class: ProfileClassSig::DISPLAY,
            ..IccHeader::default()
        };
        Profile {
            ctx: ctx.clone(),
            io: None,
            header,
            created,
            tags: Vec::new(),
            is_write: false,
            user_data: None,
        }
    }
}

/// Plugin hook (`cmsPluginMultiProcess`-like for headers).
pub trait HeaderHandler: Send + Sync {
    fn read(&self, p: &mut Profile, io: &mut dyn IoHandler) -> bool;
    fn write(&self, p: &Profile, io: &mut dyn IoHandler) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::FixedClock;
    use crate::sig::ColorSpaceSig;
    use core::sync::atomic::{AtomicUsize, Ordering};

    fn clock_date() -> DateTime {
        DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 }
    }

    #[test]
    fn placeholder_defaults_match_c() {
        let ctx = Context::new();
        let p = Profile::placeholder_with_clock(&ctx, &FixedClock(clock_date()));
        assert_eq!(p.header.version, 0x0210_0000);
        assert_eq!(p.header.cmm_id, 0x6c636d73);
        assert_eq!(p.header.creator, 0x6c636d73);
        assert_eq!(p.header.platform, PlatformSig::MACINTOSH);
        assert_eq!(p.header.device_class, ProfileClassSig::DISPLAY);
        assert_eq!(p.created, clock_date());
        assert!(p.tags.is_empty() && p.io.is_none() && !p.is_write && p.user_data.is_none());
        assert_eq!(p.header.color_space, ColorSpaceSig(0));
        assert_eq!(p.header.size, 0);
        assert_eq!(p.header.magic, 0);
    }

    #[test]
    fn placeholder_without_clock_has_zero_date() {
        let p = Profile::placeholder(&Context::new());
        assert_eq!(p.created, DateTime::default());
    }

    #[test]
    fn placeholder_keeps_context() {
        let ctx = Context::with_user_data(Arc::new(9u32));
        let p = Profile::placeholder(&ctx);
        assert_eq!(p.context().user_data().unwrap().downcast_ref::<u32>(), Some(&9));
    }

    #[test]
    fn tag_slot_new_is_empty() {
        let s = TagSlot::new(TagSig::from_bytes(*b"wtpt"));
        assert_eq!(s.sig.to_bytes(), *b"wtpt");
        assert!(s.linked.is_none() && s.raw.is_none() && s.handler.is_none() && !s.save_as_raw);
        assert!(s.cooked.get().is_none());
    }

    #[test]
    fn user_data_replace_drops_old() {
        struct Tracked(Arc<AtomicUsize>);
        impl Drop for Tracked {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let mut p = Profile::placeholder(&Context::new());
        p.set_user_data(Some(Box::new(Tracked(drops.clone()))));
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        p.set_user_data(Some(Box::new(3u8)));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(p.user_data().unwrap().downcast_ref::<u8>(), Some(&3));
        p.set_user_data(None);
        assert!(p.user_data().is_none());
    }
}
