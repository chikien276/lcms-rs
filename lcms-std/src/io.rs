//! File-backed profile I/O (unit std-file-io). C: `FileRead`, `FileSeek`, `FileTell`, `FileWrite`, `FileClose`,
//! `cmsOpenIOhandlerFromFile`, `cmsOpenIOhandlerFromStream`, `cmsOpenProfileFromFile[THR]`,
//! `cmsOpenProfileFromStream[THR]`, `cmsSaveProfileToFile`, `cmsSaveProfileToStream`, the write-mode close hook of
//! `cmsCloseProfile`, and `cmsfilelength`.
//!
//! C signals an error and returns NULL or FALSE. Here those cases return `Err` (or `false` for the bool
//! functions), as PLAN 3.1 says. The error text keeps the C wording.
//!
//! DIVERGENCE(std-file-io): C copies file names into `cmsMAX_PATH` (256 byte) buffers and truncates them. The
//! truncated `PhysicalFile` is what the write-mode close hook saves to, so C can write a different file for paths
//! longer than 255 bytes. Rust keeps the full path.
//!
//! FIDELITY: writes are not buffered (C `FILE*` buffers them). Errors surface at the write call, not at `fclose`.
//! The outcome is the same: the save fails and the file is removed. `"e"` (close-on-exec) is accepted and ignored,
//! since Rust opens every file with close-on-exec already. `tell` on a failed position query returns 0 without
//! logging, because the core log hook is crate-private.
use lcms_core::context::Context;
use lcms_core::error::{Error, ErrorCode, Result};
use lcms_core::file_glue;
use lcms_core::io::{close_io_handler, Clock, IoHandler};
use lcms_core::profile::Profile;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// C: `cmsIOHANDLER` over a `FILE*` (`ReportedSize`, `UsedSpace`, `PhysicalFile`).
#[derive(Debug)]
pub struct FileIo {
    file: File,
    /// C: `PhysicalFile`. `None` for stream handles, where C leaves it empty.
    physical: Option<PathBuf>,
    /// C: `ReportedSize`.
    reported: u32,
    /// C: `UsedSpace`. Counts every byte passed to `write`, as C does.
    used: u32,
}

impl FileIo {
    /// The path this handle was opened on (C: `PhysicalFile`), if it was opened by name.
    pub fn physical_path(&self) -> Option<&Path> {
        self.physical.as_deref()
    }
}

impl IoHandler for FileIo {
    /// C: `FileRead`. A short read is an error (the C `nReaded != count` branch). The bytes that were read stay read.
    fn read(&mut self, buf: &mut [u8]) -> Result<()> {
        let mut got = 0usize;
        while got < buf.len() {
            match self.file.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if got != buf.len() {
            return Err(Error::new(
                ErrorCode::File,
                format!("Read error. Got {} bytes, block should be of {} bytes", got, buf.len()),
            ));
        }
        Ok(())
    }

    /// C: `FileSeek`. Seeking past the end is allowed, as with `fseek`.
    fn seek(&mut self, pos: u32) -> Result<()> {
        self.file
            .seek(SeekFrom::Start(u64::from(pos)))
            .map(|_| ())
            .map_err(|_| Error::new(ErrorCode::Seek, "Seek error; probably corrupted file"))
    }

    /// C: `FileTell`. Returns 0 when the position cannot be read. The position is truncated to 32 bits, as in C.
    fn tell(&self) -> u32 {
        (&self.file).stream_position().map(|p| p as u32).unwrap_or(0)
    }

    /// C: `FileWrite`. Zero bytes succeed without touching the file. `UsedSpace` grows before the write, as in C.
    fn write(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let n = u32::try_from(data.len()).map_err(|_| Error::new(ErrorCode::Write, "write larger than 4 GiB"))?;
        self.used = self.used.wrapping_add(n);
        self.file.write_all(data).map_err(|_| Error::new(ErrorCode::Write, "Write error"))
    }

    fn reported_size(&self) -> u32 {
        self.reported
    }

    fn used_space(&self) -> u32 {
        self.used
    }

    fn physical_file(&self) -> Option<&str> {
        // A non-UTF-8 path has no &str form. Such a write-mode profile cannot be saved on close (see module docs).
        self.physical.as_deref().and_then(Path::to_str)
    }
}

/// C: `cmsfilelength`. The total length of the file, found by seeking to the end and back. The position is kept.
/// `None` where C returns -1.
pub fn file_length(f: &mut File) -> Option<u64> {
    let p = f.stream_position().ok()?;
    let n = f.seek(SeekFrom::End(0)).ok()?;
    f.seek(SeekFrom::Start(p)).ok()?;
    Some(n)
}

/// C: `cmsOpenIOhandlerFromFile`. `access` is a string of mode letters: `r` or `w` (exactly one), and `e`
/// (close-on-exec, accepted and ignored). `r` opens an existing file and reports its size. `w` creates or truncates.
pub fn open_io_handler_from_file<P: AsRef<Path>>(path: P, access: &str) -> Result<FileIo> {
    let path = path.as_ref();
    let name = path.display();
    let mut mode: Option<u8> = None;
    for &c in access.as_bytes() {
        match c {
            b'r' | b'w' => {
                if mode.is_some() {
                    return Err(Error::new(ErrorCode::File, format!("Access mode already specified '{}'", c as char)));
                }
                mode = Some(c);
            }
            b'e' => {}
            _ => return Err(Error::new(ErrorCode::File, format!("Wrong access mode '{}'", c as char))),
        }
    }
    match mode {
        Some(b'r') => {
            let mut file = File::open(path).map_err(|_| Error::new(ErrorCode::File, format!("File '{name}' not found")))?;
            let len = file_length(&mut file)
                .ok_or_else(|| Error::new(ErrorCode::File, format!("Cannot get size of file '{name}'")))?;
            if len > u64::from(u32::MAX) {
                return Err(Error::new(ErrorCode::File, format!("File '{name}' is too large")));
            }
            // DIVERGENCE(std-file-io): the full path is kept. C truncates it to cmsMAX_PATH - 1 (see module docs).
            Ok(FileIo { file, physical: Some(path.to_path_buf()), reported: len as u32, used: 0 })
        }
        Some(b'w') => {
            let file = File::create(path).map_err(|_| Error::new(ErrorCode::File, format!("Couldn't create '{name}'")))?;
            // DIVERGENCE(std-file-io): the full path is kept, as above.
            Ok(FileIo { file, physical: Some(path.to_path_buf()), reported: 0, used: 0 })
        }
        _ => Err(Error::new(ErrorCode::File, "No access mode given")),
    }
}

/// C: `cmsOpenIOhandlerFromStream`. Takes ownership of the stream: C's `cmsCloseIOhandler` closes the `FILE*`.
pub fn open_io_handler_from_stream(mut file: File) -> Result<FileIo> {
    let len = file_length(&mut file).ok_or_else(|| Error::new(ErrorCode::File, "Cannot get size of stream"))?;
    if len > u64::from(u32::MAX) {
        return Err(Error::new(ErrorCode::File, "Stream is too large"));
    }
    Ok(FileIo { file, physical: None, reported: len as u32, used: 0 })
}

/// C: `cmsOpenProfileFromFileTHR`. A profile opened with `w` (or `W`) is write-mode and has no header to read.
/// It is saved to its file when it is closed with [`close_profile`].
pub fn open_profile_from_file<P: AsRef<Path>>(ctx: &Context, path: P, access: &str, clock: &dyn Clock) -> Result<Profile> {
    let io = open_io_handler_from_file(&path, access)?;
    let write = matches!(access.as_bytes().first(), Some(b'w' | b'W'));
    file_glue::open_profile_io(ctx, Box::new(io), write, clock)
}

/// C: `cmsOpenProfileFromStreamTHR`. Only a leading `w` makes the profile write-mode. Any other access string reads.
pub fn open_profile_from_stream(ctx: &Context, file: File, access: &str, clock: &dyn Clock) -> Result<Profile> {
    let io = open_io_handler_from_stream(file)?;
    let write = access.as_bytes().first() == Some(&b'w');
    file_glue::open_profile_io(ctx, Box::new(io), write, clock)
}

/// C: `cmsSaveProfileToFile`. Creates or truncates `path` and saves into it. On failure the file is removed.
/// `false` is the C FALSE result.
pub fn save_profile_to_file<P: AsRef<Path>>(p: &Profile, path: P, clock: &dyn Clock) -> bool {
    let path = path.as_ref();
    let Ok(mut io) = open_io_handler_from_file(path, "w") else {
        return false;
    };
    let saved = matches!(p.save_to_io(&mut io, clock), Ok(n) if n != 0);
    close_io_handler(io);
    if !saved {
        // C ignores the result of remove() here.
        let _ = fs::remove_file(path);
    }
    saved
}

/// C: `cmsSaveProfileToStream`. Saves into `file`, which is closed afterwards, as in C.
pub fn save_profile_to_stream(p: &Profile, file: File, clock: &dyn Clock) -> bool {
    let Ok(mut io) = open_io_handler_from_stream(file) else {
        return false;
    };
    let saved = matches!(p.save_to_io(&mut io, clock), Ok(n) if n != 0);
    close_io_handler(io);
    saved
}

/// C: `cmsCloseProfile`. A write-mode profile is saved to its physical file first. Its result is the result of
/// the close. Every other profile just closes, and the result is TRUE. The profile is consumed either way.
pub fn close_profile(p: Profile, clock: &dyn Clock) -> bool {
    if !file_glue::is_write_mode(&p) {
        return true;
    }
    // C: cmsSaveProfileToFile(hProfile, Icc->IOhandler->PhysicalFile). A stream has no physical file, so C's
    // fopen("") fails and the result is FALSE.
    // DIVERGENCE(std-file-io): a non-UTF-8 path has no `&str` physical name, so it is not saved here and the close
    // returns false. C saves to such a path.
    let physical = p.io_handler().and_then(|h| h.physical_file().map(str::to_owned));
    match physical {
        Some(path) => save_profile_to_file(&p, path, clock),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::io::FixedClock;
    use lcms_core::types::DateTime;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lcms_std_io_{}_{}", std::process::id(), name))
    }

    fn clk() -> FixedClock {
        FixedClock(DateTime::default())
    }

    #[test]
    fn access_modes_are_checked_like_c() {
        let p = temp("access_none");
        assert!(open_io_handler_from_file(&p, "x").is_err());
        assert!(open_io_handler_from_file(&p, "rw").is_err());
        assert!(open_io_handler_from_file(&p, "").is_err());
        assert!(open_io_handler_from_file(&p, "e").is_err());
        // Nothing was created by the failed opens.
        assert!(!p.exists());
    }

    #[test]
    fn read_mode_reports_size_and_reads_exact() {
        let p = temp("read_size");
        fs::write(&p, [1u8, 2, 3, 4, 5]).unwrap();
        let mut io = open_io_handler_from_file(&p, "r").unwrap();
        assert_eq!(io.reported_size(), 5);
        assert_eq!(io.used_space(), 0);
        assert_eq!(io.physical_file(), p.to_str());
        let mut b = [0u8; 3];
        io.read(&mut b).unwrap();
        assert_eq!(b, [1, 2, 3]);
        assert_eq!(io.tell(), 3);
        // Short read is an error, and the bytes that were there are consumed.
        let mut c = [0u8; 4];
        let e = io.read(&mut c).unwrap_err();
        assert_eq!(e.code, ErrorCode::File);
        assert!(e.msg.contains("Got 2 bytes, block should be of 4 bytes"));
        io.seek(0).unwrap();
        assert_eq!(io.tell(), 0);
        // Seeking past the end is allowed.
        io.seek(100).unwrap();
        assert_eq!(io.tell(), 100);
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn write_mode_truncates_and_counts_used_space() {
        let p = temp("write_used");
        fs::write(&p, b"old contents that are longer").unwrap();
        let mut io = open_io_handler_from_file(&p, "w").unwrap();
        assert_eq!(io.reported_size(), 0);
        io.write(&[]).unwrap();
        assert_eq!(io.used_space(), 0);
        io.write(b"abc").unwrap();
        io.write(b"de").unwrap();
        assert_eq!(io.used_space(), 5);
        assert_eq!(io.tell(), 5);
        drop(io);
        assert_eq!(fs::read(&p).unwrap(), b"abcde");
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn read_mode_rejects_writes() {
        let p = temp("read_only_write");
        fs::write(&p, b"xyz").unwrap();
        let mut io = open_io_handler_from_file(&p, "r").unwrap();
        assert_eq!(io.write(b"q").unwrap_err().code, ErrorCode::Write);
        drop(io);
        assert_eq!(fs::read(&p).unwrap(), b"xyz");
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn file_length_keeps_position() {
        let p = temp("length");
        fs::write(&p, [0u8; 10]).unwrap();
        let mut f = File::open(&p).unwrap();
        f.seek(SeekFrom::Start(4)).unwrap();
        assert_eq!(file_length(&mut f), Some(10));
        assert_eq!(f.stream_position().unwrap(), 4);
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn stream_handle_has_no_physical_file() {
        let p = temp("stream_phys");
        fs::write(&p, [7u8; 6]).unwrap();
        let f = File::open(&p).unwrap();
        let io = open_io_handler_from_stream(f).unwrap();
        assert_eq!(io.reported_size(), 6);
        assert!(io.physical_file().is_none());
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn save_then_open_roundtrip() {
        use lcms_core::sig::TagSig;
        use lcms_core::tagtypes::TagValue;
        use lcms_core::types::CieXyz;
        let ctx = Context::new();
        let mut p = Profile::placeholder_with_clock(&ctx, &clk());
        p.write_tag(TagSig(0x77747074), Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        let path = temp("roundtrip.icc");
        assert!(save_profile_to_file(&p, &path, &clk()));
        let bytes = p.save_to_vec(&clk()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let q = open_profile_from_file(&ctx, &path, "r", &clk()).unwrap();
        assert!(q.read_tag(TagSig(0x77747074)).unwrap().is_some());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn write_profile_saves_on_close() {
        use lcms_core::sig::TagSig;
        use lcms_core::tagtypes::TagValue;
        use lcms_core::types::CieXyz;
        let ctx = Context::new();
        let path = temp("close_hook.icc");
        let mut p = open_profile_from_file(&ctx, &path, "w", &clk()).unwrap();
        assert!(!path.exists() || fs::metadata(&path).unwrap().len() == 0);
        p.write_tag(TagSig(0x77747074), Some(TagValue::Xyz(CieXyz { X: 0.5, Y: 1.0, Z: 0.25 }))).unwrap();
        assert!(close_profile(p, &clk()));
        let q = open_profile_from_file(&ctx, &path, "r", &clk()).unwrap();
        assert!(q.read_tag(TagSig(0x77747074)).unwrap().is_some());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn stream_write_profile_close_is_false_without_physical_file() {
        let ctx = Context::new();
        let path = temp("stream_close.icc");
        let f = File::create(&path).unwrap();
        let p = open_profile_from_stream(&ctx, f, "w", &clk()).unwrap();
        assert!(!close_profile(p, &clk()));
        fs::remove_file(&path).unwrap();
    }
}
