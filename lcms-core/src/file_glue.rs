//! Core side of the file layer (unit std-file-io). lcms-std owns the file handles, the path handling and the
//! host clock. The functions here need private core state (`Profile::io`, `Profile::created`, `Profile::is_write`,
//! the `It8` file stack), which lcms-std cannot reach, so they live in core. Nothing here touches the disk.
//!
//! C: `cmsOpenProfileFromIOhandler2THR` (with an injected clock), `cmsIT8LoadFromFile` (after the file is opened),
//! `cmsCreateDeviceLinkFromCubeFileTHR` (after the file is opened).
use crate::cgats::cube::CubeParts;
use crate::cgats::lexer::IncludeResolver;
use crate::cgats::types::{ByteStream, InputSource, It8};
use crate::context::Context;
use crate::error::{Error, ErrorCode, Result};
use crate::io::{Clock, IoHandler};
use crate::lut::{Pipeline, StageLoc};
use crate::named::Mlu;
use crate::profile::header::read_header;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use crate::tagtypes::TagValue;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;

/// C: `cmsOpenProfileFromIOhandler2THR`. `Created` comes from the injected clock (C stamps it in the placeholder).
/// For `write == true` the header is not read and the profile is marked write-mode. Otherwise the header is read,
/// which also sets `Created` from the file.
pub fn open_profile_io(
    ctx: &Context,
    io: Box<dyn IoHandler + Send>,
    write: bool,
    clock: &dyn Clock,
) -> Result<Profile> {
    let mut p = Profile::placeholder_with_clock(ctx, clock);
    p.io = Some(RefCell::new(io));
    if write {
        p.is_write = true;
        return Ok(p);
    }
    read_header(&mut p)?;
    Ok(p)
}

/// The write-mode flag set by [`open_profile_io`] (C: `Icc->IsWrite`).
pub fn is_write_mode(p: &Profile) -> bool {
    p.is_write
}

/// C: `cmsIT8LoadFromFile` after the file is open. `ty` is the `IsMyBlock` result of the file head (1 or 2), and
/// 0 means "not a CGATS file". `file_name` is the name of the root file (used for `$INCLUDE` paths and errors).
/// `source` reads the root file, and `resolver` opens included files.
///
/// The parse, cooking and `n_table` reset are the same as [`It8::load_from_mem_with`]. The byte source is the only
/// difference, because a file stream (C `FILE*`) does not stop at NUL the way the memory source does.
pub fn load_cgats_stream(
    ctx: &Context,
    file_name: &[u8],
    source: Box<dyn ByteStream>,
    resolver: Option<Box<dyn IncludeResolver>>,
    ty: i32,
) -> Result<It8> {
    if ty == 0 {
        return Err(Error::new(ErrorCode::BadSignature, "not a CGATS/IT8 file"));
    }
    let mut it8 = It8::new(ctx);
    it8.resolver = resolver;
    it8.file_stack[0].file_name = file_name.to_vec();
    it8.file_stack[0].source = InputSource::Stream(source);
    if !it8.parse_it8(ty - 1 != 0) {
        return Err(it8.last_error.take().unwrap_or_else(|| Error::new(ErrorCode::CorruptionDetected, "CGATS parse error")));
    }
    it8.cook_pointers();
    it8.n_table = 0;
    Ok(it8)
}

/// C: `cmsCreateDeviceLinkFromCubeFileTHR` after the file is open. Parses the `.cube` text from `source` and builds
/// the RGB device link. The profile construction mirrors `cgats::cube::create_device_link_from_cube_with_clock`,
/// which only differs in the byte source it parses (memory there, a stream here).
pub fn cube_device_link_from_stream(
    ctx: &Context,
    file_name: &[u8],
    source: Box<dyn ByteStream>,
    clock: &dyn Clock,
) -> Result<Profile> {
    let mut cube = It8::new(ctx);
    cube.is_cube = true;
    cube.file_stack[0].file_name = file_name.to_vec();
    cube.file_stack[0].source = InputSource::Stream(source);

    let parts: CubeParts = match cube.parse_cube() {
        Some(p) => p,
        None => {
            return Err(cube
                .last_error
                .take()
                .unwrap_or_else(|| Error::new(ErrorCode::CorruptionDetected, "cube parse error")));
        }
    };

    let mut profile = Profile::placeholder_with_clock(ctx, clock);
    profile.set_version(4.4);
    profile.set_device_class(ProfileClassSig::LINK);
    profile.set_color_space(ColorSpaceSig::RGB);
    profile.set_pcs(ColorSpaceSig::RGB);
    profile.set_header_rendering_intent(INTENT_PERCEPTUAL);

    let mut pipeline = Pipeline::new(3, 3)?;
    if let Some(shaper) = parts.shaper {
        pipeline.insert_stage(StageLoc::Begin, shaper)?;
    }
    if let Some(clut) = parts.clut {
        pipeline.insert_stage(StageLoc::End, clut)?;
    }

    // No copyright: nothing is known about the copyright state of the .cube.
    let mut desc = Mlu::alloc(1);
    if !desc.set_utf8(b"", b"", &parts.title) {
        return Err(Error::new(ErrorCode::Internal, "cannot set the profile description"));
    }
    profile.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(desc)))?;
    profile.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(pipeline)))?;
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{FixedClock, MemIo};
    use crate::types::DateTime;
    use alloc::collections::VecDeque;

    struct Bytes(VecDeque<u8>);
    impl ByteStream for Bytes {
        fn getc(&mut self) -> Option<u8> {
            self.0.pop_front()
        }
    }
    fn stream(b: &[u8]) -> Box<dyn ByteStream> {
        Box::new(Bytes(b.iter().copied().collect()))
    }

    const IT8: &[u8] = b"CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n";

    #[test]
    fn load_stream_parses_like_memory() {
        let it8 = load_cgats_stream(&Context::new(), b"f.it8", stream(IT8), None, 1).unwrap();
        assert_eq!(it8.get_data_row_col(1, 1), Some(&b"2"[..]));
        assert_eq!(it8.n_table, 0);
        let mem = It8::load_from_mem(&Context::new(), IT8).unwrap();
        assert_eq!(it8.get_data_row_col(0, 1), mem.get_data_row_col(0, 1));
    }

    #[test]
    fn load_stream_rejects_type_zero_and_bad_text() {
        let e = load_cgats_stream(&Context::new(), b"f", stream(IT8), None, 0).err().unwrap();
        assert_eq!(e.code, ErrorCode::BadSignature);
        let bad = b"CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 3\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\n";
        assert!(load_cgats_stream(&Context::new(), b"f", stream(bad), None, 1).is_err());
    }

    #[test]
    fn open_write_mode_has_no_header_and_keeps_clock_date() {
        let d = DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 };
        let io = Box::new(MemIo::open_write(16).unwrap());
        let p = open_profile_io(&Context::new(), io, true, &FixedClock(d)).unwrap();
        assert!(is_write_mode(&p));
        assert_eq!(p.header_creation_date_time(), d);
    }

    #[test]
    fn open_read_mode_rejects_short_block() {
        let io = Box::new(MemIo::open_read(&[1, 2, 3]).unwrap());
        assert!(open_profile_io(&Context::new(), io, false, &FixedClock(DateTime::default())).is_err());
    }

    #[test]
    fn cube_stream_builds_link() {
        let cube = b"TITLE \"t\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n";
        let p = cube_device_link_from_stream(&Context::new(), b"x.cube", stream(cube), &FixedClock(DateTime::default()))
            .unwrap();
        assert_eq!(p.device_class(), ProfileClassSig::LINK);
    }
}
