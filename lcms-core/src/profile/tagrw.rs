//! Tag read/write. C: cmsReadTag, cmsWriteTag, cmsReadRawTag, cmsWriteRawTag, cmsLinkTag. Unit: io0-tag-rw.
//!
//! `read_tag(&self)` decodes lazily into the per-slot `OnceCell` (D4). The C error path of `cmsReadTag` frees the
//! cached tag. A `&self` method cannot do that, so a failed read of an already-held payload leaves the payload in
//! place.
//!
//! DIVERGENCE(io0-tag-rw): see `port/DIVERGENCES.md`.
use super::{Profile, TagSlot};
use crate::context::Context;
use crate::error::Result;
use crate::io::codec::{read_type_base, write_type_base};
use crate::io::{IoHandler, MemIo, NullIo};
use crate::sig::{TagSig, TagTypeSig};
use crate::tagtypes::registry::{get_tag_type_handler, SUPPORTED_TAG_TYPES};
use crate::tagtypes::tags::{avoid_type_check_on_tags, get_tag_descriptor};
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::try_vec;
use super::tagdir::is_type_supported;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Adapter that lets a built-in `&'static dyn TagTypeHandler` be held as an `Arc`.
struct StaticHandler(&'static dyn TagTypeHandler);

impl TagTypeHandler for StaticHandler {
    fn signature(&self) -> TagTypeSig {
        self.0.signature()
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size: u32) -> Result<(TagValue, u32)> {
        self.0.read(cx, io, size)
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n: u32) -> Result<()> {
        self.0.write(cx, io, v, n)
    }
    fn dup(&self, v: &TagValue, n: u32) -> Result<TagValue> {
        self.0.dup(v, n)
    }
}

/// C: `_cmsGetTagTypeHandler`, returning a shared handle. Plug-ins first (newest first), then the built-in rows.
pub(crate) fn tag_type_handler_arc(ctx: &Context, sig: TagTypeSig) -> Option<Arc<dyn TagTypeHandler>> {
    for h in ctx.tag_type_plugins() {
        if h.signature() == sig {
            return Some(h.clone());
        }
    }
    SUPPORTED_TAG_TYPES
        .iter()
        .find(|h| h.signature() == sig)
        .map(|h| Arc::new(StaticHandler(*h)) as Arc<dyn TagTypeHandler>)
}

impl TagSlot {
    /// C: `TagTypeHandlers[i]`. A handler set by `write_tag` wins, otherwise the one recorded by a lazy read.
    pub(crate) fn handler_ref(&self) -> Option<&Arc<dyn TagTypeHandler>> {
        self.handler.as_ref().or_else(|| self.read_handler.get())
    }
}

impl Profile {
    /// C: `cmsReadTag`. `Ok(None)` when the tag is not in the directory. A tag that is present but cannot be
    /// read is `Err` (C returns NULL).
    pub fn read_tag(&self, sig: TagSig) -> Result<Option<Arc<TagValue>>> {
        let avoid_check = avoid_type_check_on_tags(&self.ctx);
        let n = match self.search_tag(sig, true) {
            Some(n) => n,
            None => return Ok(None),
        };
        let slot = &self.tags[n];

        // Already in memory.
        if slot.raw.is_some() || slot.cooked.get().is_some() {
            let handler = slot.handler_ref().ok_or_else(|| cms_err!(Internal, "tag has no type handler"))?;
            let base = handler.signature();
            if base.0 == 0 {
                return Err(cms_err!(Internal, "tag has a zero type"));
            }
            if !avoid_check {
                let desc = get_tag_descriptor(&self.ctx, sig)
                    .ok_or_else(|| cms_err!(UnknownExtension, "Unknown tag '{:08x}'", sig.0))?;
                if !is_type_supported(desc, base) {
                    return Err(cms_err!(UnknownExtension, "Unsupported type for tag '{:08x}'", sig.0));
                }
            }
            if slot.save_as_raw {
                return Err(cms_err!(Internal, "raw tags cannot be read as cooked"));
            }
            return match slot.cooked.get() {
                Some(v) => Ok(Some(v.clone())),
                None => Err(cms_err!(Internal, "tag has no decoded value")),
            };
        }

        let offset = slot.offset;
        let mut tag_size = slot.size;
        if tag_size < 8 {
            return Err(cms_err!(CorruptionDetected, "tag '{:08x}' is too small", sig.0));
        }
        let io_cell = match self.io.as_ref() {
            Some(c) => c,
            None => return Err(cms_err!(CorruptionDetected, "Corrupted built-in profile.")),
        };
        let mut io = io_cell.try_borrow_mut().map_err(|_| cms_err!(Internal, "I/O handler is busy"))?;
        let io: &mut dyn IoHandler = &mut **io;
        io.seek(offset)?;

        let mut descriptor = None;
        if !avoid_check {
            match get_tag_descriptor(&self.ctx, sig) {
                Some(d) => descriptor = Some(d),
                None => {
                    return Err(cms_err!(
                        UnknownExtension,
                        "Unknown tag type '{}' found.",
                        sig_string(sig.0)
                    ))
                }
            }
        }

        let base = read_type_base(io)?;
        if base.0 == 0 {
            return Err(cms_err!(CorruptionDetected, "zero tag type base"));
        }
        if let Some(d) = descriptor {
            if !is_type_supported(d, base) {
                return Err(cms_err!(
                    UnknownExtension,
                    "Unsupported type '{}' for tag '{}'",
                    sig_string(base.0),
                    sig_string(sig.0)
                ));
            }
        }
        tag_size -= 8;

        let handler = tag_type_handler_arc(&self.ctx, base)
            .ok_or_else(|| cms_err!(UnknownExtension, "no handler for type '{}'", sig_string(base.0)))?;
        // C records the handler before reading, so it stays even when the read fails.
        let _ = slot.read_handler.set(handler.clone());

        let cx = HandlerCx { ctx: &self.ctx, icc_version: self.header.version };
        let (value, elem_count) = handler
            .read(&cx, io, tag_size)
            .map_err(|_| cms_err!(CorruptionDetected, "Corrupted tag '{}'", sig_string(sig.0)))?;

        if let Some(d) = descriptor {
            if elem_count < d.elem_count {
                return Err(cms_err!(
                    CorruptionDetected,
                    "'{}' Inconsistent number of items: expected {}, got {}",
                    sig_string(sig.0),
                    d.elem_count,
                    elem_count
                ));
            }
        }

        let arc = Arc::new(value);
        let _ = slot.cooked.set(arc.clone());
        Ok(Some(arc))
    }

    /// C: `cmsWriteTag`; `None` deletes.
    pub fn write_tag(&mut self, sig: TagSig, v: Option<TagValue>) -> Result<()> {
        let v = match v {
            None => {
                return match self.search_tag(sig, false) {
                    Some(i) => {
                        self.delete_tag_by_pos(i);
                        self.tags[i].sig = TagSig(0);
                        Ok(())
                    }
                    None => Err(cms_err!(Range, "tag '{}' not found", sig_string(sig.0))),
                };
            }
            Some(v) => v,
        };

        let i = self.new_tag(sig)?;

        if self.tags[i].save_as_raw {
            return Err(cms_err!(AlreadyDefined, "Tag  '{:x}' was already saved as RAW", sig.0));
        }
        self.tags[i].linked = None;

        let version = self.version();
        let ctx = self.ctx.clone();
        let desc = get_tag_descriptor(&ctx, sig)
            .ok_or_else(|| cms_err!(UnknownExtension, "Unsupported tag '{:x}'", sig.0))?;

        let ty = match desc.decide_type {
            Some(f) => f(version, &v),
            None => match desc.supported_types.first() {
                Some(t) => *t,
                None => return Err(cms_err!(UnknownExtension, "Tag '{}' has no supported types", sig_string(sig.0))),
            },
        };
        if !is_type_supported(desc, ty) {
            return Err(cms_err!(
                UnknownExtension,
                "Unsupported type '{}' for tag '{}'",
                sig_string(ty.0),
                sig_string(sig.0)
            ));
        }
        let handler = get_tag_type_handler(&ctx, ty).and_then(|_| tag_type_handler_arc(&ctx, ty)).ok_or_else(|| {
            cms_err!(UnknownExtension, "Unsupported type '{}' for tag '{}'", sig_string(ty.0), sig_string(sig.0))
        })?;

        let slot = &mut self.tags[i];
        slot.handler = Some(handler.clone());
        slot.read_handler.take();
        slot.sig = sig;
        slot.size = 0;
        slot.offset = 0;

        let dup = handler
            .dup(&v, desc.elem_count)
            .map_err(|_| cms_err!(CorruptionDetected, "Malformed struct in type '{}' for tag '{}'", sig_string(ty.0), sig_string(sig.0)))?;
        let _ = self.tags[i].cooked.set(Arc::new(dup));
        Ok(())
    }

    /// C: `cmsReadRawTag`. The C size query (NULL buffer) is `.map(|v| v.len())`. `Ok(None)` when the tag is not
    /// in the directory.
    pub fn read_raw_tag(&self, sig: TagSig) -> Result<Option<Vec<u8>>> {
        let i = match self.search_tag(sig, true) {
            Some(i) => i,
            None => return Ok(None),
        };
        let slot = &self.tags[i];

        if slot.raw.is_none() && slot.cooked.get().is_none() {
            // Not read yet: copy straight from the file.
            let size = slot.size;
            let io_cell = self.io.as_ref().ok_or_else(|| cms_err!(Null, "profile has no I/O handler"))?;
            let mut io = io_cell.try_borrow_mut().map_err(|_| cms_err!(Internal, "I/O handler is busy"))?;
            io.seek(slot.offset)?;
            let mut buf = try_vec::<u8>(size as usize, usize::MAX)?;
            io.read(&mut buf)?;
            return Ok(Some(buf));
        }

        if slot.save_as_raw {
            return Ok(Some(slot.raw.clone().unwrap_or_default()));
        }

        // Cooked: serialize.
        let value = match self.read_tag(sig)? {
            Some(v) => v,
            None => return Err(cms_err!(Internal, "tag vanished")),
        };
        let desc = get_tag_descriptor(&self.ctx, sig)
            .ok_or_else(|| cms_err!(UnknownExtension, "Unsupported tag '{:x}'", sig.0))?;
        let handler = slot.handler_ref().ok_or_else(|| cms_err!(Internal, "tag has no type handler"))?;
        let cx = HandlerCx { ctx: &self.ctx, icc_version: self.header.version };

        let serialize = |io: &mut dyn IoHandler| -> Result<()> {
            write_type_base(io, handler.signature())?;
            handler.write(&cx, io, &value, desc.elem_count)
        };
        let mut count = NullIo::new();
        serialize(&mut count)?;
        let len = count.tell();
        let mut mem = MemIo::open_write(len)?;
        serialize(&mut mem)?;
        let n = mem.tell() as usize;
        let mut data = mem.into_data();
        data.truncate(n);
        Ok(Some(data))
    }

    /// C: `cmsWriteRawTag`
    pub fn write_raw_tag(&mut self, sig: TagSig, data: &[u8]) -> Result<()> {
        self.dir_write_raw_tag(sig, data)
    }

    /// C: `cmsLinkTag`
    pub fn link_tag(&mut self, sig: TagSig, dest: TagSig) -> Result<()> {
        self.dir_link_tag(sig, dest)
    }
}

/// C: `_cmsTagSignature2String`, as a displayable string.
fn sig_string(s: u32) -> alloc::string::String {
    s.to_be_bytes().iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CieXyz;

    #[test]
    fn write_read_roundtrip_and_delete() {
        let mut p = Profile::placeholder(&Context::new());
        let w = TagSig(0x77747074);
        p.write_tag(w, Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        match &*p.read_tag(w).unwrap().unwrap() {
            TagValue::Xyz(x) => assert_eq!((x.X, x.Y, x.Z), (0.5, 1.0, 0.25)),
            _ => panic!(),
        }
        assert_eq!(p.tag_true_type(w), Some(TagTypeSig::XYZ));
        assert_eq!(p.read_raw_tag(w).unwrap().unwrap().len(), 20);
        p.write_tag(w, None).unwrap();
        assert!(p.read_tag(w).unwrap().is_none());
        assert!(p.write_tag(w, None).is_err());
    }

    #[test]
    fn unknown_tag_and_raw_conflict() {
        let mut p = Profile::placeholder(&Context::new());
        assert!(p.write_tag(TagSig(0x01020304), Some(TagValue::Signature(1))).is_err());
        let s = TagSig(0x63686164);
        p.write_raw_tag(s, &[1, 2, 3]).unwrap();
        assert_eq!(p.read_raw_tag(s).unwrap().unwrap(), [1, 2, 3]);
        assert!(p.read_tag(s).is_err());
    }
}
