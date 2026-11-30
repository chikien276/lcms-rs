//! File-backed IT8 / CGATS and `.cube` (unit std-file-io). C: `cmsIT8LoadFromFile`, `cmsIT8SaveToFile`,
//! `cmsCreateDeviceLinkFromCubeFile[THR]`, `IsMyFile`, and the `fopen` of the `$INCLUDE` handler (`FsIncludeResolver`).
//!
//! PLAN 2.2 names these `It8::load_file` and `It8::save_file`. Rust cannot add inherent methods to a type from another
//! crate, so they are free functions here.
//!
//! DIVERGENCE(std-file-io): see `io` for the path-length truncation. The root file name and include names are kept
//! in full, not cut to `cmsMAX_PATH - 1`.
use lcms_core::cgats::lexer::IncludeResolver;
use lcms_core::cgats::parse::is_my_block;
use lcms_core::cgats::types::{ByteStream, It8};
use lcms_core::context::Context;
use lcms_core::error::{Error, ErrorCode, Result};
use lcms_core::file_glue;
use lcms_core::io::Clock;
use lcms_core::profile::Profile;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// Buffered byte source over a file. C: `fgetc` on a `FILE*` opened "rt". `None` is EOF or a read error.
pub struct FileByteStream {
    reader: BufReader<File>,
}

impl FileByteStream {
    pub fn new(file: File) -> Self {
        FileByteStream { reader: BufReader::new(file) }
    }
}

impl ByteStream for FileByteStream {
    fn getc(&mut self) -> Option<u8> {
        let mut b = [0u8; 1];
        match self.reader.read(&mut b) {
            Ok(1) => Some(b[0]),
            _ => None,
        }
    }
}

/// C: the `fopen(FileNest->FileName, "rt")` of the `$INCLUDE` handler. The name is already absolute or relative to
/// the including file, as `build_absolute_path` made it.
pub struct FsIncludeResolver;

impl IncludeResolver for FsIncludeResolver {
    fn open(&mut self, path: &[u8]) -> Option<Box<dyn ByteStream>> {
        let file = File::open(bytes_to_path(path)?).ok()?;
        Some(Box::new(FileByteStream::new(file)))
    }
}

#[cfg(unix)]
fn bytes_to_path(b: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(b)))
}

#[cfg(not(unix))]
fn bytes_to_path(b: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(b).ok().map(PathBuf::from)
}

#[cfg(unix)]
fn path_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().into_owned().into_bytes()
}

/// C: `cmsIT8LoadFromFile`. Classifies the file head as `IsMyFile` does, then parses the file as a stream, with
/// `$INCLUDE` resolved from the disk.
pub fn load_file<P: AsRef<Path>>(ctx: &Context, path: P) -> Result<It8> {
    let path = path.as_ref();
    let name = path.display();
    let not_found = || Error::new(ErrorCode::File, format!("File '{name}' not found"));

    // C: IsMyFile reads at most 132 bytes and classifies them.
    let mut head = Vec::new();
    let mut f = File::open(path).map_err(|_| not_found())?;
    let _ = (&mut f).take(132).read_to_end(&mut head);
    drop(f);
    let ty = is_my_block(&head);
    if ty == 0 {
        return Err(Error::new(ErrorCode::BadSignature, "not a CGATS/IT8 file"));
    }

    // DIVERGENCE(std-file-io): the full name is kept as the root file name. C truncates it to cmsMAX_PATH - 1.
    let file = File::open(path).map_err(|_| not_found())?;
    file_glue::load_cgats_stream(
        ctx,
        &path_bytes(path),
        Box::new(FileByteStream::new(file)),
        Some(Box::new(FsIncludeResolver)),
        ty,
    )
}

/// C: `cmsIT8SaveToFile`. Creates or truncates `path` and writes every table. The bytes are the same as
/// [`It8::save_to_vec_partial`]. When a table is not writable, the file keeps the earlier tables and the result is
/// `false`, as in C. `n_table` moves while the tables are written.
pub fn save_file<P: AsRef<Path>>(it8: &mut It8, path: P) -> bool {
    let Ok(mut f) = File::create(path) else {
        return false;
    };
    let (bytes, complete) = it8.save_to_vec_partial();
    let wrote = f.write_all(&bytes).is_ok();
    complete && wrote
}

/// C: `cmsCreateDeviceLinkFromCubeFileTHR`. Reads a `.cube` file as a stream and builds the RGB device link. `Created`
/// comes from `clock`, as C's placeholder stamps it.
pub fn load_cube_file<P: AsRef<Path>>(ctx: &Context, path: P, clock: &dyn Clock) -> Result<Profile> {
    let path = path.as_ref();
    let name = path.display();
    let file = File::open(path).map_err(|_| Error::new(ErrorCode::File, format!("File '{name}' not found")))?;
    file_glue::cube_device_link_from_stream(ctx, &path_bytes(path), Box::new(FileByteStream::new(file)), clock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::io::FixedClock;
    use lcms_core::types::DateTime;

    const IT8: &[u8] = b"CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n";

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lcms_std_cgats_{}_{}", std::process::id(), name))
    }

    #[test]
    fn load_and_save_roundtrip() {
        let src = temp("rt_in.it8");
        let dst = temp("rt_out.it8");
        std::fs::write(&src, IT8).unwrap();
        let mut it8 = load_file(&Context::new(), &src).unwrap();
        assert_eq!(it8.get_data_row_col(1, 1), Some(&b"2"[..]));
        assert!(save_file(&mut it8, &dst));
        let expect = It8::load_from_mem(&Context::new(), IT8).unwrap().save_to_vec().unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), expect);
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(&dst);
    }

    #[test]
    fn include_is_read_from_disk() {
        let dir = temp("inc_dir");
        std::fs::create_dir_all(&dir).unwrap();
        let inc = dir.join("part.txt");
        std::fs::write(&inc, "BEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n").unwrap();
        let main = dir.join("main.it8");
        std::fs::write(
            &main,
            "CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\n$INCLUDE \"part.txt\"\n",
        )
        .unwrap();
        let it8 = load_file(&Context::new(), &main).unwrap();
        assert_eq!(it8.get_data_row_col(1, 1), Some(&b"2"[..]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_and_non_cgats_files_are_errors() {
        assert_eq!(load_file(&Context::new(), temp("nope.it8")).err().unwrap().code, ErrorCode::File);
        let p = temp("plain.txt");
        std::fs::write(&p, "this is not an IT8 file at all, just prose").unwrap();
        assert_eq!(load_file(&Context::new(), &p).err().unwrap().code, ErrorCode::BadSignature);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn cube_file_builds_link() {
        let p = temp("lut.cube");
        std::fs::write(&p, "TITLE \"t\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
        let prof = load_cube_file(&Context::new(), &p, &FixedClock(DateTime::default())).unwrap();
        assert_eq!(prof.device_class(), lcms_core::sig::ProfileClassSig::LINK);
        let _ = std::fs::remove_file(&p);
    }
}
