//! Profile saving and ID. C: `SaveTags`, `SetLinks`, `cmsSaveProfileToIOhandler`, `cmsSaveProfileToMem`,
//! `cmsCloseProfile` (core part) and `cmsMD5computeID`. Unit: io0-save.
//!
//! DIVERGENCE(io0-save): C snapshots the whole profile struct (`Keep`), overwrites `TagOffsets`/`TagSizes` and the
//! I/O handler during the two passes, and restores everything afterwards. Here the save is `&self`: the two
//! passes work on scratch `(offset, size)` arrays, and the original handler is only borrowed for the verbatim copy
//! of untouched tags. The observable result is the same, since C restores all of it.
use super::header::write_header_dir;
use super::Profile;
use crate::error::Result;
use crate::io::codec::{write_alignment, write_type_base};
use crate::io::{Clock, IoHandler, MemIo, NullIo};
use crate::tagtypes::registry::get_tag_type_handler;
use crate::tagtypes::tags::get_tag_descriptor;
use crate::tagtypes::HandlerCx;
use alloc::vec::Vec;

impl Profile {
    /// C: `SaveTags`. `dir` holds the working `(offset, size)` of every slot, starting from the values in the slots.
    fn save_tags(&self, io: &mut dyn IoHandler, dir: &mut [(u32, u32)]) -> Result<()> {
        let version = self.version();
        for (i, slot) in self.tags.iter().enumerate() {
            if slot.sig.0 == 0 {
                continue;
            }
            // Linked tags are not written.
            if slot.linked.is_some() {
                continue;
            }
            let begin = io.used_space();
            dir[i].0 = begin;

            let cooked = slot.cooked.get();
            if slot.raw.is_none() && cooked.is_none() {
                // Untouched tag of a disk-based profile: blind copy from the original handler.
                if begin != 0 {
                    if let Some(cell) = self.io.as_ref() {
                        let (orig_off, orig_size) = (slot.offset, slot.size);
                        let mut src = cell
                            .try_borrow_mut()
                            .map_err(|_| cms_err!(Internal, "I/O handler is busy"))?;
                        src.seek(orig_off)?;
                        let mut mem = crate::alloc_util::try_vec::<u8>(orig_size as usize, usize::MAX)?;
                        src.read(&mut mem)?;
                        drop(src);
                        io.write(&mem)?;
                        dir[i].1 = io.used_space().wrapping_sub(begin);
                        write_alignment(io)?;
                    }
                }
                continue;
            }

            if slot.save_as_raw {
                let raw = slot.raw.as_deref().unwrap_or(&[]);
                let n = (dir[i].1 as usize).min(raw.len());
                io.write(&raw[..n])?;
            } else {
                let value = match cooked {
                    Some(v) => v,
                    None => continue,
                };
                let desc = match get_tag_descriptor(&self.ctx, slot.sig) {
                    Some(d) => d,
                    None => continue, // unsupported, ignore it
                };
                let ty = match desc.decide_type {
                    Some(f) => f(version, value),
                    None => match desc.supported_types.first() {
                        Some(t) => *t,
                        None => continue,
                    },
                };
                let handler = match get_tag_type_handler(&self.ctx, ty)
                    .and_then(|_| super::tagrw::tag_type_handler_arc(&self.ctx, ty))
                {
                    Some(h) => h,
                    None => {
                        self.ctx.warn(
                            crate::error::ErrorCode::Internal,
                            &alloc::format!("(Internal) no handler for tag {:x}", slot.sig.0),
                        );
                        continue;
                    }
                };
                write_type_base(io, handler.signature())?;
                let cx = HandlerCx { ctx: &self.ctx, icc_version: self.header.version };
                handler.write(&cx, io, value, desc.elem_count).map_err(|_| {
                    cms_err!(Write, "Couldn't write type '{}'", sig_str(handler.signature().0))
                })?;
            }

            dir[i].1 = io.used_space().wrapping_sub(begin);
            write_alignment(io)?;
        }
        Ok(())
    }

    /// C: `SetLinks`.
    fn set_links(&self, dir: &mut [(u32, u32)]) {
        for (i, slot) in self.tags.iter().enumerate() {
            if let Some(lnk) = slot.linked {
                if let Some(j) = self.search_tag(lnk, false) {
                    dir[i] = dir[j];
                }
            }
        }
    }

    fn initial_dir(&self) -> Vec<(u32, u32)> {
        self.tags.iter().map(|t| (t.offset, t.size)).collect()
    }

    /// C: `cmsSaveProfileToIOhandler(hProfile, NULL)`: the size of the saved profile, nothing written.
    /// `Err` is the C return of 0.
    pub fn saved_size(&self) -> Result<u32> {
        let mut dir = self.initial_dir();
        let mut null = NullIo::new();
        write_header_dir(self, &mut null, 0, Some(&dir))?;
        self.save_tags(&mut null, &mut dir)?;
        Ok(null.used_space())
    }

    /// C: `cmsSaveProfileToIOhandler`; returns bytes written (pass-1 size). The profile is not modified.
    ///
    /// `clock` is unused: C's save never reads the time (`Created` is fixed at placeholder creation).
    pub fn save_to_io(&self, io: &mut dyn IoHandler, _clock: &dyn Clock) -> Result<u32> {
        let mut dir = self.initial_dir();
        // Pass 1 computes offsets and sizes.
        let mut null = NullIo::new();
        write_header_dir(self, &mut null, 0, Some(&dir))?;
        self.save_tags(&mut null, &mut dir)?;
        let used = null.used_space();

        // Pass 2 writes.
        self.set_links(&mut dir);
        write_header_dir(self, io, used, Some(&dir))?;
        self.save_tags(io, &mut dir)?;
        Ok(used)
    }

    /// C: `cmsSaveProfileToMem` with a buffer of `capacity` bytes. Like C, a buffer that is too small is
    /// silently truncated (memory handler quirk) and the call still succeeds.
    pub fn save_to_mem_capped(&self, capacity: u32, clock: &dyn Clock) -> Result<Vec<u8>> {
        let mut io = MemIo::open_write(capacity)?;
        self.save_to_io(&mut io, clock)?;
        Ok(io.into_data())
    }

    /// C: `cmsSaveProfileToMem`, size query then write.
    pub fn save_to_vec(&self, clock: &dyn Clock) -> Result<Vec<u8>> {
        let size = self.saved_size()?;
        if size == 0 {
            return Err(cms_err!(Write, "profile has zero size"));
        }
        self.save_to_mem_capped(size, clock)
    }

    /// C: `cmsMD5computeID`. Zeroes flags, rendering intent and ID, saves to memory, hashes, restores the header
    /// fields (on every path) and stores the digest as the profile ID.
    pub fn compute_md5_id(&mut self) -> Result<()> {
        let keep = (self.header.flags, self.header.rendering_intent, self.header.profile_id);
        self.header.flags = 0;
        self.header.rendering_intent = 0;
        self.header.profile_id = crate::types::ProfileId::default();
        let clock = crate::io::FixedClock(self.created);
        let saved = self.save_to_vec(&clock);
        self.header.flags = keep.0;
        self.header.rendering_intent = keep.1;
        self.header.profile_id = keep.2;
        let bytes = saved?;
        self.header.profile_id = crate::types::ProfileId(crate::md5::digest(&bytes));
        Ok(())
    }

    /// C: `cmsCloseProfile` (core part). Freeing is `Drop`. The write-mode save to `PhysicalFile` belongs to
    /// lcms-std, so core always reports success.
    pub fn close(self) -> bool {
        drop(self);
        true
    }
}

fn sig_str(s: u32) -> alloc::string::String {
    s.to_be_bytes().iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::FixedClock;
    use crate::sig::TagSig;
    use crate::tagtypes::TagValue;
    use crate::types::{CieXyz, DateTime};

    fn clk() -> FixedClock {
        FixedClock(DateTime::default())
    }

    #[test]
    fn save_reopen_roundtrip() {
        let mut p = Profile::placeholder(&Context::new());
        let w = TagSig(0x77747074);
        p.write_tag(w, Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        let bytes = p.save_to_vec(&clk()).unwrap();
        assert_eq!(bytes.len() % 4, 0);
        assert_eq!(u32::from_be_bytes(bytes[0..4].try_into().unwrap()) as usize, bytes.len());
        let q = Profile::open_mem(&Context::new(), &bytes).unwrap();
        assert!(q.read_tag(w).unwrap().is_some());
        // untouched copy path
        let again = q.save_to_vec(&clk()).unwrap();
        assert_eq!(again, bytes);
    }

    #[test]
    fn link_and_short_buffer() {
        let mut p = Profile::placeholder(&Context::new());
        let a = TagSig(0x77747074);
        p.write_tag(a, Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        p.write_raw_tag(TagSig(0x63686164), &[1, 2, 3]).unwrap();
        let full = p.save_to_vec(&clk()).unwrap();
        let short = p.save_to_mem_capped(full.len() as u32 - 8, &clk()).unwrap();
        assert_eq!(short[..], full[..short.len()]);
    }

    #[test]
    fn md5_id_restores_header() {
        let mut p = Profile::placeholder(&Context::new());
        p.set_header_flags(7);
        p.set_header_rendering_intent(2);
        p.write_tag(TagSig(0x77747074), Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        p.compute_md5_id().unwrap();
        assert_eq!(p.header_flags(), 7);
        assert_eq!(p.header_rendering_intent(), 2);
        assert_ne!(p.header_profile_id().0, [0; 16]);
    }
}
