//! cgats::cube: the `.cube` (Adobe / Resolve 3D LUT) reader of `src/cmscgats.c`: `ReadNumbers`, `ParseCube`
//! and `cmsCreateDeviceLinkFromCubeFile[THR]` in its bytes form. Unit: cgats-cube.
//!
//! The file open of C is the caller's job: [`create_device_link_from_cube`] takes the file contents.
//!
//! FIDELITY: values are normalised in f64 and then narrowed to f32, as C does. The CLUT stores the file triple
//! reversed (`out0 = nums[2]`), and the domain index follows the `nums` index. `ParseCube` returns TRUE when
//! the lexer itself stopped on a syntax error (`while sy != SEOF && sy != SSYNERROR`), as C does.
//!
//! DIVERGENCE(cgats-cube): the input is an in-memory source, so a NUL byte ends the input, where a C `FILE*`
//! would pass it on as a character. The title is copied up to its NUL and cut to 1023 bytes, where C copies
//! 1024 bytes from the string buffer (an over-read when the buffer is smaller).

use alloc::vec::Vec;

use super::strings::string_ptr;
use super::types::{InputSource, It8, Symbol, MAXSTR};
use crate::context::Context;
use crate::error::{Error, ErrorCode, Result};
use crate::gamma::ToneCurve;
use crate::io::{Clock, FixedClock};
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::named::Mlu;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use crate::tagtypes::TagValue;
use crate::types::DateTime;

/// What `ParseCube` produces: the optional shaper and CLUT stages (C `*Shaper`, `*CLUT`) and the title.
#[derive(Default)]
pub struct CubeParts {
    pub shaper: Option<Stage>,
    pub clut: Option<Stage>,
    /// C `title`, without its NUL.
    pub title: Vec<u8>,
}

impl It8 {
    /// C: `ReadNumbers`. Reads `n` numbers (integer or real tokens) into `arr`, then requires an end of line.
    pub fn read_numbers(&mut self, n: usize, arr: &mut [f64]) -> bool {
        for slot in arr.iter_mut().take(n) {
            if self.sy == Symbol::INum {
                *slot = self.inum as f64;
            } else if self.sy == Symbol::DNum {
                *slot = self.dnum;
            } else {
                return self.syn_error(b"Number expected");
            }
            self.in_symbol();
        }
        self.check_eoln()
    }

    /// C: `ParseCube`. `None` is C FALSE (the error is in `last_error`). Unlike C, a failed stage allocation
    /// is a failure instead of a NULL stage.
    pub fn parse_cube(&mut self) -> Option<CubeParts> {
        let mut out = CubeParts::default();
        let mut domain_min = [0.0f64; 3];
        let mut domain_max = [1.0f64; 3];
        let mut check_0_1 = [0.0f64, 1.0];
        let mut shaper_size: i32 = 0;
        let mut lut_size: i32 = 0;

        self.in_symbol();

        while self.sy != Symbol::Eof && self.sy != Symbol::SynError {
            match self.sy {
                Symbol::Title => {
                    self.in_symbol();
                    if !self.check(Symbol::Str, "Title string expected") {
                        return None;
                    }
                    let s = string_ptr(&self.str_buf);
                    out.title = s[..s.len().min(MAXSTR - 1)].to_vec();
                    self.in_symbol();
                }
                Symbol::DomainMin => {
                    self.in_symbol();
                    if !self.read_numbers(3, &mut domain_min) {
                        return None;
                    }
                }
                Symbol::DomainMax => {
                    self.in_symbol();
                    if !self.read_numbers(3, &mut domain_max) {
                        return None;
                    }
                }
                Symbol::Lut1dSize => {
                    self.in_symbol();
                    if !self.check(Symbol::INum, "Shaper size expected") {
                        return None;
                    }
                    shaper_size = self.inum;
                    if !(2..=65536).contains(&shaper_size) {
                        let m = alloc::format!("LUT_1D_SIZE '{}' is out of bounds", shaper_size);
                        self.syn_error(m.as_bytes());
                        return None;
                    }
                    self.in_symbol();
                }
                Symbol::Lut3dSize => {
                    self.in_symbol();
                    if !self.check(Symbol::INum, "LUT size expected") {
                        return None;
                    }
                    lut_size = self.inum;
                    self.in_symbol();
                }
                Symbol::Lut1dInputRange | Symbol::Lut3dInputRange => {
                    self.in_symbol();
                    if !self.read_numbers(2, &mut check_0_1) {
                        return None;
                    }
                    if check_0_1[0] != 0.0 || check_0_1[1] != 1.0 {
                        self.syn_error(b"Unsupported format");
                        return None;
                    }
                }
                Symbol::Eoln => self.in_symbol(),
                Symbol::INum | Symbol::DNum => {
                    if shaper_size > 0 {
                        let n = shaper_size as usize;
                        let mut shapers = alloc::vec![0.0f32; 3 * n];
                        for i in 0..n {
                            let mut nums = [0.0f64; 3];
                            if !self.read_numbers(3, &mut nums) {
                                return None;
                            }
                            for k in 0..3 {
                                shapers[i + k * n] =
                                    ((nums[k] - domain_min[k]) / (domain_max[k] - domain_min[k])) as f32;
                            }
                        }
                        let ctx = self.ctx.clone().unwrap_or_default();
                        let mut curves: Vec<ToneCurve> = Vec::with_capacity(3);
                        for k in 0..3 {
                            match ToneCurve::build_tabulated_f32(&ctx, &shapers[k * n..(k + 1) * n]) {
                                Ok(c) => curves.push(c),
                                Err(e) => {
                                    self.last_error = Some(e);
                                    return None;
                                }
                            }
                        }
                        match Stage::alloc_tone_curves(&ctx, 3, Some(&curves)) {
                            Ok(s) => out.shaper = Some(s),
                            Err(e) => {
                                self.last_error = Some(e);
                                return None;
                            }
                        }
                    }

                    if lut_size > 0 {
                        // Professional LUT tools list 65x65x65 as their highest supported size.
                        if !(2..=65).contains(&lut_size) {
                            let m = alloc::format!("LUT size '{}' is not allowed", lut_size);
                            self.syn_error(m.as_bytes());
                            return None;
                        }
                        let nodes = (lut_size * lut_size * lut_size) as usize;
                        let mut table = alloc::vec![0.0f32; nodes * 3];
                        for i in 0..nodes {
                            let mut nums = [0.0f64; 3];
                            if !self.read_numbers(3, &mut nums) {
                                return None;
                            }
                            for k in 0..3 {
                                table[i * 3 + 2 - k] =
                                    ((nums[k] - domain_min[k]) / (domain_max[k] - domain_min[k])) as f32;
                            }
                        }
                        let ctx = self.ctx.clone().unwrap_or_default();
                        match Stage::alloc_clut_float(&ctx, lut_size as u32, 3, 3, Some(&table)) {
                            Ok(s) => out.clut = Some(s),
                            Err(e) => {
                                self.last_error = Some(e);
                                return None;
                            }
                        }
                    }

                    if !self.check(Symbol::Eof, "Extra symbols found in file") {
                        return None;
                    }
                }
                // C: `default:`, LUT_IN_VIDEO_RANGE and LUT_OUT_VIDEO_RANGE.
                _ => {
                    self.syn_error(b"Unsupported format");
                    return None;
                }
            }
        }
        Some(out)
    }
}

/// C: `cmsCreateDeviceLinkFromCubeFileTHR`, from the file contents. The profile creation date is the zero
/// date (see `Profile::placeholder`); use [`create_device_link_from_cube_with_clock`] to stamp one.
pub fn create_device_link_from_cube(ctx: &Context, data: &[u8]) -> Result<Profile> {
    create_device_link_from_cube_with_clock(ctx, data, &FixedClock(DateTime::default()))
}

/// C: `cmsCreateDeviceLinkFromCubeFileTHR`, from the file contents, with the clock that stamps `Created`.
pub fn create_device_link_from_cube_with_clock(ctx: &Context, data: &[u8], clock: &dyn Clock) -> Result<Profile> {
    let mut cube = It8::new(ctx);
    cube.is_cube = true;
    cube.file_stack[0].file_name = Vec::new();
    cube.file_stack[0].source = InputSource::Memory { buf: string_ptr(data).to_vec(), pos: 0 };

    let parts = match cube.parse_cube() {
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

    fn parse(data: &[u8]) -> Option<CubeParts> {
        let mut it = It8::new(&Context::new());
        it.is_cube = true;
        it.file_stack[0].source = InputSource::Memory { buf: data.to_vec(), pos: 0 };
        it.parse_cube()
    }

    #[test]
    fn parses_3d_and_title() {
        let p = parse(b"TITLE \"t\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        assert_eq!(p.title, b"t");
        assert!(p.shaper.is_none() && p.clut.is_some());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(b"LUT_3D_SIZE 1\n0 0 0\n").is_none());
        assert!(parse(b"LUT_1D_SIZE 65537\n").is_none());
        assert!(parse(b"LUT_IN_VIDEO_RANGE 0 1\n").is_none());
        assert!(parse(b"0 0 0\n").is_none());
    }

    #[test]
    fn empty_is_ok() {
        let p = parse(b"").unwrap();
        assert!(p.shaper.is_none() && p.clut.is_none());
    }
}
