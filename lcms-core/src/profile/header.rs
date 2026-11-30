//! ICC header and tag directory read/write, and the profile open constructors. Unit: io0-header-rw.
//! C: cmsio0.c (`_cmsReadHeader`, `_cmsWriteHeader`, `CompatibleTypes`, `cmsOpenProfileFromMem(THR)`,
//! `cmsOpenProfileFromIOhandler(2)THR`).
use super::version::{
    read_header_plugin, supported_icc_version, valid_device_class, validated_version, write_header_plugin,
};
use super::{Profile, TagSlot};
use crate::context::Context;
use crate::error::{ErrorCode, Result};
use crate::fixed::double_to_s15f16;
use crate::io::codec::{decode_date_time_number, encode_date_time_number, read_u32, write_u32};
use crate::io::{IoHandler, MemIo};
use crate::sig::{ColorSpaceSig, PlatformSig, ProfileClassSig, TagSig};
use crate::tagtypes::tags::get_tag_descriptor;
use crate::tagtypes::TagDescriptor;
use crate::types::{ProfileId, D50_XYZ, MAX_TABLE_TAG};
use alloc::boxed::Box;

/// C: `cmsMagicNumber` ('acsp').
pub const MAGIC_NUMBER: u32 = 0x61637370;
/// C: `sizeof(cmsICCHeader)`.
pub const HEADER_SIZE: usize = 128;

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// C: `CompatibleTypes` (static). Same number of supported types, same element count, same type list.
/// A missing descriptor is never compatible.
pub(crate) fn compatible_types(d1: Option<&TagDescriptor>, d2: Option<&TagDescriptor>) -> bool {
    let (d1, d2) = match (d1, d2) {
        (Some(a), Some(b)) => (a, b),
        _ => return false,
    };
    if d1.supported_types.len() != d2.supported_types.len() {
        return false;
    }
    if d1.elem_count != d2.elem_count {
        return false;
    }
    d1.supported_types.iter().zip(d2.supported_types.iter()).all(|(a, b)| a == b)
}

/// C: `_cmsReadHeader`. Reads the 128-byte header and the tag directory from `icc.io` into `icc`.
///
/// Failures that C reports by returning FALSE are `Err`. The "size field seems incorrect" diagnostic is a
/// warning (C logs and still returns TRUE).
///
/// While the header plugin hook runs, `icc.io` is temporarily `None` because the hook receives the handler
/// as a separate argument.
pub(crate) fn read_header(icc: &mut Profile) -> Result<()> {
    let mut io = match icc.io.take() {
        Some(io) => io.into_inner(),
        None => return Err(cms_err!(Null, "profile has no I/O handler")),
    };
    let r = read_header_io(icc, &mut *io);
    icc.io = Some(core::cell::RefCell::new(io));
    r
}

fn read_header_io(icc: &mut Profile, io: &mut (dyn IoHandler + Send)) -> Result<()> {
    let mut h = [0u8; HEADER_SIZE];
    io.read(&mut h)?;

    if be32(&h, 36) != MAGIC_NUMBER {
        return Err(cms_err!(BadSignature, "not an ICC profile, invalid signature"));
    }

    icc.header.cmm_id = be32(&h, 4);
    icc.header.device_class = ProfileClassSig(be32(&h, 12));
    icc.header.color_space = ColorSpaceSig(be32(&h, 16));
    icc.header.pcs = ColorSpaceSig(be32(&h, 20));
    icc.header.rendering_intent = be32(&h, 64);
    icc.header.platform = PlatformSig(be32(&h, 40));
    icc.header.flags = be32(&h, 44);
    icc.header.manufacturer = be32(&h, 48);
    icc.header.model = be32(&h, 52);
    icc.header.creator = be32(&h, 80);
    let mut attr = [0u8; 8];
    attr.copy_from_slice(&h[56..64]);
    icc.header.attributes = u64::from_be_bytes(attr);
    icc.header.version = validated_version([h[8], h[9], h[10], h[11]]);

    if icc.header.version > supported_icc_version(&icc.ctx) {
        return Err(cms_err!(UnknownExtension, "Unsupported profile version '0x{:x}'", icc.header.version));
    }
    if !valid_device_class(icc.header.device_class) {
        return Err(cms_err!(
            UnknownExtension,
            "Unsupported device class '0x{:x}'",
            icc.header.device_class.0
        ));
    }

    // Size as reported in the header, clamped to what the handler can actually deliver.
    let mut header_size = be32(&h, 0);
    if header_size >= io.reported_size() {
        header_size = io.reported_size();
    }

    let mut date = [0u8; 12];
    date.copy_from_slice(&h[24..36]);
    icc.created = decode_date_time_number(&date);

    let mut id = [0u8; 16];
    id.copy_from_slice(&h[84..100]);
    icc.header.profile_id = ProfileId(id);

    if !read_header_plugin(icc, io) {
        return Err(cms_err!(Read, "header plugin read failed"));
    }

    let tag_count = read_u32(io)?;
    if tag_count as usize > MAX_TABLE_TAG {
        return Err(cms_err!(Range, "Too many tags ({})", tag_count));
    }

    icc.tags.clear();
    let mut corrupted = false;
    for _ in 0..tag_count {
        let sig = TagSig(read_u32(io)?);
        let offset = read_u32(io)?;
        let size = read_u32(io)?;

        // Sanity check: offset + size must fall inside the file. Zero entries are skipped silently.
        if size == 0 || offset == 0 {
            continue;
        }
        let end = offset.wrapping_add(size);
        if end > header_size || end < offset {
            corrupted = true;
            continue;
        }

        let mut slot = TagSlot::new(sig);
        slot.offset = offset;
        slot.size = size;

        // Search for links: the last compatible earlier slot with the same extent wins.
        let new_desc = get_tag_descriptor(&icc.ctx, sig);
        for prev in icc.tags.iter() {
            if prev.offset == offset && prev.size == size {
                let pd = get_tag_descriptor(&icc.ctx, prev.sig);
                if compatible_types(pd, new_desc) {
                    slot.linked = Some(prev.sig);
                }
            }
        }
        icc.tags.push(slot);
    }

    for (i, a) in icc.tags.iter().enumerate() {
        for (j, b) in icc.tags.iter().enumerate() {
            if i != j && a.sig == b.sig {
                return Err(cms_err!(Range, "Duplicate tag found"));
            }
        }
    }

    if corrupted {
        icc.ctx.warn(ErrorCode::CorruptionDetected, "'size' field in header seems incorrect.");
    }
    Ok(())
}

/// C: `_cmsWriteHeader`. Serializes the 128-byte header and the tag directory to `io`.
/// `used_space` goes into the header size field. Placeholder slots (signature 0) are skipped.
pub(crate) fn write_header(icc: &Profile, io: &mut dyn IoHandler, used_space: u32) -> Result<()> {
    write_header_dir(icc, io, used_space, None)
}

/// `write_header` with the directory offsets and sizes taken from `dir` (indexed by slot position) instead of the
/// slots. The save unit (io0-save) uses this so that saving can stay `&self`.
pub(crate) fn write_header_dir(
    icc: &Profile,
    io: &mut dyn IoHandler,
    used_space: u32,
    dir: Option<&[(u32, u32)]>,
) -> Result<()> {
    if icc.header.version > supported_icc_version(&icc.ctx) {
        return Err(cms_err!(UnknownExtension, "Unsupported profile version '0x{:x}'", icc.header.version));
    }

    let mut h = [0u8; HEADER_SIZE];
    let mut put = |at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_be_bytes());
    put(0, used_space);
    put(4, icc.header.cmm_id);
    put(8, icc.header.version);
    put(12, icc.header.device_class.0);
    put(16, icc.header.color_space.0);
    put(20, icc.header.pcs.0);
    put(36, MAGIC_NUMBER);
    put(40, icc.header.platform.0);
    put(44, icc.header.flags);
    put(48, icc.header.manufacturer);
    put(52, icc.header.model);
    put(64, icc.header.rendering_intent);
    // Illuminant is always D50.
    put(68, double_to_s15f16(D50_XYZ.X) as u32);
    put(72, double_to_s15f16(D50_XYZ.Y) as u32);
    put(76, double_to_s15f16(D50_XYZ.Z) as u32);
    put(80, icc.header.creator);
    h[24..36].copy_from_slice(&encode_date_time_number(&icc.created));
    h[56..64].copy_from_slice(&icc.header.attributes.to_be_bytes());
    h[84..100].copy_from_slice(&icc.header.profile_id.0);

    io.write(&h)?;

    if !write_header_plugin(icc, io) {
        return Err(cms_err!(Write, "header plugin write failed"));
    }

    let count = icc.tags.iter().filter(|t| t.sig.0 != 0).count() as u32;
    write_u32(io, count)?;

    for (idx, t) in icc.tags.iter().enumerate().filter(|(_, t)| t.sig.0 != 0) {
        let (offset, size) = match dir {
            Some(d) => d[idx],
            None => (t.offset, t.size),
        };
        let mut e = [0u8; 12];
        e[0..4].copy_from_slice(&t.sig.0.to_be_bytes());
        e[4..8].copy_from_slice(&offset.to_be_bytes());
        e[8..12].copy_from_slice(&size.to_be_bytes());
        io.write(&e)?;
    }
    Ok(())
}

/// Test hook: C `CompatibleTypes(_cmsGetTagDescriptor(a), _cmsGetTagDescriptor(b))`.
#[doc(hidden)]
pub fn compatible_tag_sigs(ctx: &Context, a: TagSig, b: TagSig) -> bool {
    compatible_types(get_tag_descriptor(ctx, a), get_tag_descriptor(ctx, b))
}

impl Profile {
    /// Test hook for the differential tests: appends a raw directory slot (C: writing `TagNames`,
    /// `TagOffsets`, `TagSizes` and bumping `TagCount`). Returns false beyond `MAX_TABLE_TAG` slots.
    #[doc(hidden)]
    pub fn push_raw_tag_slot(&mut self, sig: TagSig, offset: u32, size: u32) -> bool {
        if self.tags.len() >= MAX_TABLE_TAG {
            return false;
        }
        let mut s = TagSlot::new(sig);
        s.offset = offset;
        s.size = size;
        self.tags.push(s);
        true
    }

    /// Test hook: the link target recorded for the slot at index `n` (C: `TagLinked[n]`).
    #[doc(hidden)]
    pub fn raw_tag_link(&self, n: usize) -> Option<TagSig> {
        self.tags.get(n).and_then(|t| t.linked)
    }

    /// Test hook for `_cmsWriteHeader` (internal in C, reached by the save unit).
    #[doc(hidden)]
    pub fn write_header_to(&self, io: &mut dyn IoHandler, used_space: u32) -> Result<()> {
        write_header(self, io, used_space)
    }

    /// C: `cmsOpenProfileFromMemTHR`; copies bytes into an owned `MemIo`.
    pub fn open_mem(ctx: &Context, bytes: &[u8]) -> Result<Self> {
        let mut p = Profile::placeholder(ctx);
        p.io = Some(core::cell::RefCell::new(Box::new(MemIo::open_read(bytes)?)));
        read_header(&mut p)?;
        Ok(p)
    }

    /// C: `cmsOpenProfileFromIOhandlerTHR` (`write == false`) / `cmsOpenProfileFromIOhandler2THR`.
    /// With `write == true` the header is not read and the profile is marked write-mode.
    pub fn open_io(ctx: &Context, io: Box<dyn IoHandler + Send>, write: bool) -> Result<Self> {
        let mut p = Profile::placeholder(ctx);
        p.io = Some(core::cell::RefCell::new(io));
        if write {
            p.is_write = true;
            return Ok(p);
        }
        read_header(&mut p)?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Plugin;
    use crate::sig::TagTypeSig;
    use alloc::borrow::Cow;
    use alloc::vec;
    use alloc::vec::Vec;

    fn build(tags: &[(u32, u32, u32)], total: u32, version: u32) -> Vec<u8> {
        let mut p = Profile::placeholder(&Context::new());
        p.header.version = version;
        p.header.device_class = ProfileClassSig::DISPLAY;
        p.header.color_space = ColorSpaceSig::RGB;
        p.header.pcs = ColorSpaceSig::XYZ;
        for &(s, o, z) in tags {
            let mut t = TagSlot::new(TagSig(s));
            t.offset = o;
            t.size = z;
            p.tags.push(t);
        }
        let mut io = MemIo::open_write(total).unwrap();
        write_header(&p, &mut io, total).unwrap();
        io.into_data()
    }

    #[test]
    fn roundtrip_and_layout() {
        let bytes = build(&[(0x77747074, 200, 20), (0x72545243, 220, 20)], 256, 0x0420_0000);
        assert_eq!(&bytes[36..40], b"acsp");
        assert_eq!(&bytes[68..80], &[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]);
        assert_eq!(be32(&bytes, 128), 2);
        let p = Profile::open_mem(&Context::new(), &bytes).unwrap();
        assert_eq!(p.tags.len(), 2);
        assert_eq!(p.tags[1].offset, 220);
        assert_eq!(p.header.version, 0x0420_0000);
        assert_eq!(p.header.color_space, ColorSpaceSig::RGB);
    }

    #[test]
    fn rejects_bad_magic_version_class() {
        let mut b = build(&[], 256, 0x0420_0000);
        b[36] = b'x';
        assert_eq!(Profile::open_mem(&Context::new(), &b).err().unwrap().code, ErrorCode::BadSignature);
    }

    #[test]
    fn writer_refuses_unsupported_version() {
        let mut p = Profile::placeholder(&Context::new());
        p.header.version = 0x0450_0000;
        let mut io = MemIo::open_write(256).unwrap();
        assert_eq!(write_header(&p, &mut io, 0).err().unwrap().code, ErrorCode::UnknownExtension);
    }

    #[test]
    fn rejects_unsupported_version_and_class_on_read() {
        let mut b = build(&[], 256, 0x0420_0000);
        b[8] = 5; // 5.x
        assert_eq!(Profile::open_mem(&Context::new(), &b).err().unwrap().code, ErrorCode::UnknownExtension);
        let mut b = build(&[], 256, 0x0420_0000);
        b[12..16].copy_from_slice(b"zzzz");
        assert_eq!(Profile::open_mem(&Context::new(), &b).err().unwrap().code, ErrorCode::UnknownExtension);
    }

    #[test]
    fn short_and_empty_inputs_fail() {
        assert!(Profile::open_mem(&Context::new(), &[]).is_err());
        assert!(Profile::open_mem(&Context::new(), &[0u8; 100]).is_err());
    }

    #[test]
    fn directory_sanity() {
        // zero size/offset skipped silently; out of range and wrapping skipped; duplicate is an error
        let b = build(
            &[(1, 0, 10), (2, 10, 0), (3, 200, 100), (4, 0xFFFF_FFF0, 0x20), (5, 130, 20)],
            256,
            0x0420_0000,
        );
        let p = Profile::open_mem(&Context::new(), &b).unwrap();
        assert_eq!(p.tags.len(), 1);
        assert_eq!(p.tags[0].sig.0, 5);
        let b = build(&[(7, 150, 10), (7, 160, 10)], 256, 0x0420_0000);
        assert_eq!(Profile::open_mem(&Context::new(), &b).err().unwrap().code, ErrorCode::Range);
    }

    #[test]
    fn too_many_tags() {
        let mut b = build(&[], 256, 0x0420_0000);
        b[128..132].copy_from_slice(&101u32.to_be_bytes());
        assert_eq!(Profile::open_mem(&Context::new(), &b).err().unwrap().code, ErrorCode::Range);
    }

    #[test]
    fn size_clamped_to_reported() {
        // header claims 10000 bytes but the buffer is 256: tag at 250 + 20 is out of range
        let mut b = build(&[(5, 250, 20)], 256, 0x0420_0000);
        b[0..4].copy_from_slice(&10000u32.to_be_bytes());
        let p = Profile::open_mem(&Context::new(), &b).unwrap();
        assert!(p.tags.is_empty());
    }

    #[test]
    fn link_detection_with_plugin_descriptors() {
        let d = |n: u32| TagDescriptor {
            elem_count: n,
            supported_types: Cow::Owned(vec![TagTypeSig(0x58595A20)]),
            decide_type: None,
        };
        let mut ctx = Context::new();
        ctx.register(Plugin::Tag { sig: TagSig(0x61616161), desc: d(1) }).unwrap();
        ctx.register(Plugin::Tag { sig: TagSig(0x62626262), desc: d(1) }).unwrap();
        ctx.register(Plugin::Tag { sig: TagSig(0x63636363), desc: d(2) }).unwrap();
        let b = build(
            &[(0x61616161, 200, 20), (0x62626262, 200, 20), (0x63636363, 200, 20), (0x64646464, 200, 20)],
            256,
            0x0420_0000,
        );
        let p = Profile::open_mem(&ctx, &b).unwrap();
        assert_eq!(p.tags[0].linked, None);
        assert_eq!(p.tags[1].linked, Some(TagSig(0x61616161)));
        assert_eq!(p.tags[2].linked, None); // elem count differs
        assert_eq!(p.tags[3].linked, None); // unknown descriptor
                                            // built-in descriptors: cprt and desc differ; two identical-extent built-ins of the same descriptor link
        let b = build(&[(0x77747074, 200, 20), (0x626B7074, 200, 20)], 256, 0x0420_0000);
        let p = Profile::open_mem(&Context::new(), &b).unwrap();
        assert_eq!(p.tags[1].linked, Some(TagSig(0x77747074))); // wtpt and bkpt are both single XYZ
    }

    #[test]
    fn open_io_write_mode_skips_header() {
        let io = Box::new(MemIo::open_write(16).unwrap());
        let p = Profile::open_io(&Context::new(), io, true).unwrap();
        assert!(p.is_write && p.tags.is_empty() && p.io.is_some());
        let io = Box::new(MemIo::open_write(16).unwrap());
        assert!(Profile::open_io(&Context::new(), io, false).is_err());
    }
}
