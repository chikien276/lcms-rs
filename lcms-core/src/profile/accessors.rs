//! Profile field accessors: context, IO handler, user data, the tag-directory counters and the header
//! getters and setters. Unit: io0-profile-struct. C: cmsio0.c (`cmsGetProfileContextID`,
//! `cmsGetProfileIOhandler`, `cmsGetTagCount`, `cmsGetTagSignature`, `cmsGetTagOffsetAndSize`,
//! `_cmsSetProfileUserData`, `_cmsGetProfileUserData` and the header accessors).
//!
//! Header getters read the fields of `Profile::header`. The creation date is `Profile::created`.
use super::Profile;
use crate::context::Context;
use crate::io::IoHandler;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use crate::types::{DateTime, ProfileId};
use alloc::boxed::Box;
use core::any::Any;

impl Profile {
    /// C: `cmsGetProfileContextID`
    pub fn context(&self) -> &Context {
        &self.ctx
    }

    /// C: `cmsGetProfileIOhandler`. `None` for a placeholder or an in-memory profile without a handler.
    ///
    /// DIVERGENCE(io0-tag-rw): returns a `RefCell` guard because the handler sits behind interior mutability.
    pub fn io_handler(&self) -> Option<core::cell::Ref<'_, dyn IoHandler + Send>> {
        Some(core::cell::Ref::map(self.io.as_ref()?.borrow(), |b| &**b))
    }

    /// C: `_cmsSetProfileUserData`. The previous value is dropped, which is the C `FreeUsrData` call.
    pub fn set_user_data(&mut self, data: Option<Box<dyn Any + Send>>) {
        self.user_data = data;
    }

    /// C: `_cmsGetProfileUserData`
    pub fn user_data(&self) -> Option<&(dyn Any + Send)> {
        self.user_data.as_deref()
    }

    /// C: `cmsGetTagCount`
    pub fn tag_count(&self) -> u32 {
        self.tags.len() as u32
    }

    /// C: `cmsGetTagSignature`.
    ///
    /// DIVERGENCE(io0-profile-struct): C returns 0 for `n == TagCount` (a zeroed slot), and the bounds
    /// check there is `n > TagCount`. This returns `None` for every `n >= TagCount` (D22).
    pub fn tag_signature(&self, n: u32) -> Option<TagSig> {
        self.tags.get(n as usize).map(|t| t.sig)
    }

    /// C: `cmsGetTagOffsetAndSize`. Returns `(offset, size)`.
    ///
    /// DIVERGENCE(io0-profile-struct): C returns TRUE with `(0, 0)` for `n == TagCount`, because the bounds
    /// check is `n > TagCount`. This returns `None` for every `n >= TagCount` (D22).
    pub fn tag_offset_and_size(&self, n: u32) -> Option<(u32, u32)> {
        self.tags.get(n as usize).map(|t| (t.offset, t.size))
    }

    /// C: `cmsGetHeaderCMM`
    pub fn header_cmm(&self) -> u32 {
        self.header.cmm_id
    }
    /// C: `_cmsSetHeaderCMM`
    pub fn set_header_cmm(&mut self, cmm: u32) {
        self.header.cmm_id = cmm;
    }

    /// C: `cmsGetHeaderRenderingIntent`
    pub fn header_rendering_intent(&self) -> u32 {
        self.header.rendering_intent
    }
    /// C: `cmsSetHeaderRenderingIntent`
    pub fn set_header_rendering_intent(&mut self, intent: u32) {
        self.header.rendering_intent = intent;
    }

    /// C: `cmsGetHeaderFlags`
    pub fn header_flags(&self) -> u32 {
        self.header.flags
    }
    /// C: `cmsSetHeaderFlags`
    pub fn set_header_flags(&mut self, flags: u32) {
        self.header.flags = flags;
    }

    /// C: `cmsGetHeaderManufacturer`
    pub fn header_manufacturer(&self) -> u32 {
        self.header.manufacturer
    }
    /// C: `cmsSetHeaderManufacturer`
    pub fn set_header_manufacturer(&mut self, m: u32) {
        self.header.manufacturer = m;
    }

    /// C: `cmsGetHeaderCreator`. C has no setter.
    pub fn header_creator(&self) -> u32 {
        self.header.creator
    }

    /// C: `cmsGetHeaderModel`
    pub fn header_model(&self) -> u32 {
        self.header.model
    }
    /// C: `cmsSetHeaderModel`
    pub fn set_header_model(&mut self, model: u32) {
        self.header.model = model;
    }

    /// C: `cmsGetHeaderAttributes`. The 64-bit attributes, host order.
    pub fn header_attributes(&self) -> u64 {
        self.header.attributes
    }
    /// C: `cmsSetHeaderAttributes`
    pub fn set_header_attributes(&mut self, attributes: u64) {
        self.header.attributes = attributes;
    }

    /// C: `cmsGetHeaderProfileID`
    pub fn header_profile_id(&self) -> ProfileId {
        self.header.profile_id
    }
    /// C: `cmsSetHeaderProfileID`
    pub fn set_header_profile_id(&mut self, id: ProfileId) {
        self.header.profile_id = id;
    }

    /// C: `cmsGetHeaderCreationDateTime`. Always succeeds in C (it returns TRUE), so this returns the value.
    pub fn header_creation_date_time(&self) -> DateTime {
        self.created
    }

    /// C: `cmsGetPCS`
    pub fn pcs(&self) -> ColorSpaceSig {
        self.header.pcs
    }
    /// C: `cmsSetPCS`
    pub fn set_pcs(&mut self, pcs: ColorSpaceSig) {
        self.header.pcs = pcs;
    }

    /// C: `cmsGetColorSpace`
    pub fn color_space(&self) -> ColorSpaceSig {
        self.header.color_space
    }
    /// C: `cmsSetColorSpace`
    pub fn set_color_space(&mut self, cs: ColorSpaceSig) {
        self.header.color_space = cs;
    }

    /// C: `cmsGetDeviceClass`
    pub fn device_class(&self) -> ProfileClassSig {
        self.header.device_class
    }
    /// C: `cmsSetDeviceClass`
    pub fn set_device_class(&mut self, class: ProfileClassSig) {
        self.header.device_class = class;
    }

    /// C: `cmsGetEncodedICCversion`. The raw 0xMMmm0000 word.
    pub fn encoded_icc_version(&self) -> u32 {
        self.header.version
    }
    /// C: `cmsSetEncodedICCversion`. Stores any value. The write-time check is in the header unit.
    pub fn set_encoded_icc_version(&mut self, v: u32) {
        self.header.version = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::FixedClock;
    use crate::profile::TagSlot;
    use alloc::vec;

    fn profile() -> Profile {
        Profile::placeholder_with_clock(&Context::new(), &FixedClock(DateTime::default()))
    }

    #[test]
    fn header_setters_round_trip() {
        let mut p = profile();
        p.set_header_cmm(0x1234_5678);
        p.set_header_rendering_intent(3);
        p.set_header_flags(0xDEAD_BEEF);
        p.set_header_manufacturer(0x4D534654);
        p.set_header_model(0x0102_0304);
        p.set_header_attributes(0x0123_4567_89AB_CDEF);
        p.set_header_profile_id(ProfileId([7; 16]));
        p.set_pcs(ColorSpaceSig::XYZ);
        p.set_color_space(ColorSpaceSig::RGB);
        p.set_device_class(ProfileClassSig::INPUT);
        p.set_encoded_icc_version(0x0440_0000);
        assert_eq!(p.header_cmm(), 0x1234_5678);
        assert_eq!(p.header_rendering_intent(), 3);
        assert_eq!(p.header_flags(), 0xDEAD_BEEF);
        assert_eq!(p.header_manufacturer(), 0x4D534654);
        assert_eq!(p.header_model(), 0x0102_0304);
        assert_eq!(p.header_attributes(), 0x0123_4567_89AB_CDEF);
        assert_eq!(p.header_profile_id(), ProfileId([7; 16]));
        assert_eq!(p.pcs(), ColorSpaceSig::XYZ);
        assert_eq!(p.color_space(), ColorSpaceSig::RGB);
        assert_eq!(p.device_class(), ProfileClassSig::INPUT);
        assert_eq!(p.encoded_icc_version(), 0x0440_0000);
        // The creator has no setter in C and keeps its default.
        assert_eq!(p.header_creator(), crate::profile::LCMS_SIGNATURE);
    }

    #[test]
    fn creation_date_comes_from_clock() {
        let d = DateTime { year: 2001, month: 2, day: 3, hours: 4, minutes: 5, seconds: 6 };
        let p = Profile::placeholder_with_clock(&Context::new(), &FixedClock(d));
        assert_eq!(p.header_creation_date_time(), d);
    }

    #[test]
    fn tag_getters_bounds() {
        let mut p = profile();
        assert_eq!(p.tag_count(), 0);
        assert_eq!(p.tag_signature(0), None);
        assert_eq!(p.tag_offset_and_size(0), None);

        let mut a = TagSlot::new(TagSig::from_bytes(*b"rXYZ"));
        a.offset = 128;
        a.size = 20;
        let mut b = TagSlot::new(TagSig::from_bytes(*b"wtpt"));
        b.offset = 148;
        b.size = 4;
        p.tags = vec![a, b];
        assert_eq!(p.tag_count(), 2);
        assert_eq!(p.tag_signature(0), Some(TagSig::from_bytes(*b"rXYZ")));
        assert_eq!(p.tag_signature(1), Some(TagSig::from_bytes(*b"wtpt")));
        // Off-by-one fix (D22): index == count is out of range.
        assert_eq!(p.tag_signature(2), None);
        assert_eq!(p.tag_offset_and_size(1), Some((148, 4)));
        assert_eq!(p.tag_offset_and_size(2), None);
        assert_eq!(p.tag_signature(u32::MAX), None);
        assert_eq!(p.tag_offset_and_size(u32::MAX), None);
    }

    #[test]
    fn io_handler_absent_for_placeholder() {
        let p = profile();
        assert!(p.io_handler().is_none());
    }

    #[test]
    fn user_data_round_trip() {
        let mut p = profile();
        assert!(p.user_data().is_none());
        p.set_user_data(Some(Box::new(alloc::string::String::from("x"))));
        let s = p.user_data().and_then(|d| d.downcast_ref::<alloc::string::String>());
        assert_eq!(s.map(|s| s.as_str()), Some("x"));
    }
}
