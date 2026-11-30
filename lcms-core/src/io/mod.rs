//! I/O abstraction (PLAN 3.3). Units: io-handlers (NullIo/MemIo, cmsio0.c), io-codec (`codec`).
use crate::alloc_util::{try_dup, try_vec};
use crate::error::{Error, ErrorCode, Result};
use crate::types::DateTime;
use alloc::vec::Vec;

pub mod codec;

pub trait IoHandler {
    /// Exact read: `buf.len()` bytes, or an error. C: the `Read` slot with `size * count == buf.len()`.
    fn read(&mut self, buf: &mut [u8]) -> Result<()>;

    /// C: `io->Read(io, Buffer, size, count)`. Reads `count` items of `size` bytes into `buf`
    /// (`buf.len()` must be `size * count`) and returns `count`. Zero `size` or `count` returns `Ok(0)`
    /// without touching the handler.
    ///
    /// The product is checked for `u32` overflow and reported as an error. `NullIo` overrides this to
    /// keep the C NULL handler's wrapping arithmetic.
    fn read_items(&mut self, size: u32, count: u32, buf: &mut [u8]) -> Result<u32> {
        if size == 0 || count == 0 {
            return Ok(0);
        }
        let len = size.checked_mul(count).ok_or_else(read_error)?;
        if buf.len() != len as usize {
            return Err(cms_err!(
                Range,
                "read buffer of {} bytes for {} items of {} bytes",
                buf.len(),
                count,
                size
            ));
        }
        self.read(buf)?;
        Ok(count)
    }

    fn seek(&mut self, pos: u32) -> Result<()>;
    fn tell(&self) -> u32;
    fn write(&mut self, data: &[u8]) -> Result<()>;
    /// `ReportedSize`
    fn reported_size(&self) -> u32;
    /// `UsedSpace`
    fn used_space(&self) -> u32;
    fn physical_file(&self) -> Option<&str> {
        None
    }
}

fn read_error() -> Error {
    Error::new(ErrorCode::Read, "Read from memory error")
}

/// C: `cmsCloseIOhandler`. Dropping the handler frees it. Always reports success, as the C close functions do.
pub fn close_io_handler<T: IoHandler>(io: T) -> bool {
    drop(io);
    true
}

/// C: memory `cmsIOHANDLER` (`cmsOpenIOhandlerFromMem`). `data.len()` is C's `Size`.
///
/// A read-mode handle owns a copy of the block and reports its length. A write-mode handle owns a zeroed
/// buffer of the requested size and reports 0. Both modes accept writes, which are truncated at the end of
/// the block (C `MemoryWrite`). `UsedSpace` starts at 0 in both modes, as in C.
#[derive(Debug)]
pub struct MemIo {
    pub(crate) data: Vec<u8>,
    pub(crate) pos: u32,
    pub(crate) used: u32,
    pub(crate) is_write: bool,
}

impl MemIo {
    /// C: `cmsOpenIOhandlerFromMem(ctx, Buffer, size, "r")`. Copies the block.
    ///
    /// An empty block fails, because C's `_cmsMalloc(0)` returns NULL. So does a block over
    /// `MAX_MEMORY_FOR_ALLOC`, since C refuses that allocation too.
    pub fn open_read(bytes: &[u8]) -> Result<Self> {
        let fail = || cms_err!(Read, "Couldn't allocate {} bytes for profile", bytes.len());
        if bytes.len() > u32::MAX as usize {
            return Err(fail());
        }
        let data = try_dup(bytes).map_err(|_| fail())?;
        Ok(MemIo { data, pos: 0, used: 0, is_write: false })
    }

    /// C: `cmsOpenIOhandlerFromMem(ctx, Buffer, size, "w")`. Allocates a zeroed block of `size` bytes.
    /// Take the written block back with [`MemIo::into_data`].
    pub fn open_write(size: u32) -> Result<Self> {
        let data = try_vec::<u8>(size as usize, usize::MAX)
            .map_err(|_| cms_err!(Write, "Couldn't write profile: out of memory for {} bytes", size))?;
        Ok(MemIo { data, pos: 0, used: 0, is_write: true })
    }

    /// The whole block (`Size` bytes), including anything written so far.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Consumes the handle and returns the block.
    pub fn into_data(self) -> Vec<u8> {
        self.data
    }
}

impl IoHandler for MemIo {
    /// C: `MemoryRead`. A zero-length read succeeds silently. Bounds are checked against `Size` and the
    /// current position, and a failed read leaves the position unchanged.
    fn read(&mut self, buf: &mut [u8]) -> Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let len = u32::try_from(buf.len()).map_err(|_| read_error())?;
        let size = self.data.len() as u32;
        if len > size || self.pos > size - len {
            return Err(read_error());
        }
        let start = self.pos as usize;
        buf.copy_from_slice(&self.data[start..start + len as usize]);
        self.pos += len;
        Ok(())
    }

    /// C: `MemorySeek`. `offset == Size` is allowed. Anything larger fails.
    fn seek(&mut self, pos: u32) -> Result<()> {
        if pos > self.data.len() as u32 {
            return Err(cms_err!(Seek, "Seek to {} beyond memory block of {} bytes", pos, self.data.len()));
        }
        self.pos = pos;
        Ok(())
    }

    fn tell(&self) -> u32 {
        self.pos
    }

    /// C: `MemoryWrite`. The write is truncated to the bytes left in the block. The call still succeeds
    /// when it is truncated (colord compatibility, C issue 147). `UsedSpace` tracks the high-water mark.
    fn write(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let remaining = self.data.len() - self.pos as usize;
        let n = data.len().min(remaining);
        let start = self.pos as usize;
        self.data[start..start + n].copy_from_slice(&data[..n]);
        self.pos += n as u32;
        if self.pos > self.used {
            self.used = self.pos;
        }
        Ok(())
    }

    fn reported_size(&self) -> u32 {
        if self.is_write {
            0
        } else {
            self.data.len() as u32
        }
    }

    fn used_space(&self) -> u32 {
        self.used
    }
}

/// C: `cmsOpenIOhandlerFromNULL`: counts written bytes and never stores them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NullIo {
    pub(crate) pos: u32,
    pub(crate) used: u32,
}

impl NullIo {
    /// C: `cmsOpenIOhandlerFromNULL`
    pub fn new() -> Self {
        NullIo { pos: 0, used: 0 }
    }
}

impl IoHandler for NullIo {
    /// C: `NULLRead`. Advances the position by `buf.len()` (wrapping) and leaves `buf` untouched.
    fn read(&mut self, buf: &mut [u8]) -> Result<()> {
        // Truncation to u32 matches the C u32 position arithmetic.
        self.pos = self.pos.wrapping_add(buf.len() as u32);
        Ok(())
    }

    /// C: `NULLRead` with `size * count` computed in `u32` (wrapping). It returns `count` for any
    /// `size` and `count`, including zero, and never looks at the buffer.
    fn read_items(&mut self, size: u32, count: u32, _buf: &mut [u8]) -> Result<u32> {
        self.pos = self.pos.wrapping_add(size.wrapping_mul(count));
        Ok(count)
    }

    /// C: `NULLSeek`. Any offset is accepted.
    fn seek(&mut self, pos: u32) -> Result<()> {
        self.pos = pos;
        Ok(())
    }

    fn tell(&self) -> u32 {
        self.pos
    }

    /// C: `NULLWrite`. Fails when the position would pass `0xFFFFFFFF`. Otherwise advances the position
    /// and raises `UsedSpace` to it.
    fn write(&mut self, data: &[u8]) -> Result<()> {
        let size =
            u32::try_from(data.len()).map_err(|_| cms_err!(Write, "NULL write of {} bytes", data.len()))?;
        if size > u32::MAX - self.pos {
            return Err(cms_err!(Write, "NULL write past 4 GiB"));
        }
        self.pos += size;
        if self.pos > self.used {
            self.used = self.pos;
        }
        Ok(())
    }

    fn reported_size(&self) -> u32 {
        0
    }

    fn used_space(&self) -> u32 {
        self.used
    }
}

/// Injected time source (D13). `FixedClock` lives in core, `SystemClock` in lcms-std.
pub trait Clock: Send + Sync {
    fn now_utc(&self) -> DateTime;
}

#[derive(Clone, Copy, Debug)]
pub struct FixedClock(pub DateTime);

impl Clock for FixedClock {
    fn now_utc(&self) -> DateTime {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_clock() {
        let d = DateTime { year: 2020, month: 1, day: 2, hours: 3, minutes: 4, seconds: 5 };
        assert_eq!(FixedClock(d).now_utc(), d);
    }

    #[test]
    fn mem_open_read_rejects_empty() {
        assert_eq!(MemIo::open_read(&[]).unwrap_err().code, ErrorCode::Read);
    }

    #[test]
    fn mem_read_seek_tell() {
        let mut io = MemIo::open_read(&[1, 2, 3, 4]).unwrap();
        assert_eq!(io.reported_size(), 4);
        assert_eq!(io.used_space(), 0);
        let mut b = [0u8; 2];
        io.read(&mut b).unwrap();
        assert_eq!(b, [1, 2]);
        assert_eq!(io.tell(), 2);
        // Reading past the end fails and leaves the position alone.
        let mut c = [0u8; 3];
        assert!(io.read(&mut c).is_err());
        assert_eq!(io.tell(), 2);
        // Seek to exactly Size is allowed, beyond is not.
        io.seek(4).unwrap();
        assert!(io.seek(5).is_err());
        assert_eq!(io.tell(), 4);
        // Zero-length reads succeed silently anywhere.
        io.read(&mut []).unwrap();
    }

    #[test]
    fn mem_read_items_checks_overflow() {
        let mut io = MemIo::open_read(&[9; 8]).unwrap();
        assert_eq!(io.read_items(0x10000, 0x10001, &mut []).unwrap_err().code, ErrorCode::Read);
        assert_eq!(io.read_items(0, 5, &mut []).unwrap(), 0);
        assert_eq!(io.read_items(5, 0, &mut []).unwrap(), 0);
        let mut b = [0u8; 4];
        assert_eq!(io.read_items(2, 2, &mut b).unwrap(), 2);
        assert_eq!(b, [9; 4]);
        assert_eq!(io.tell(), 4);
    }

    #[test]
    fn mem_write_mode_truncates_and_tracks_used() {
        let mut io = MemIo::open_write(4).unwrap();
        assert_eq!(io.reported_size(), 0);
        io.write(&[1, 2, 3, 4, 5, 6]).unwrap(); // truncated, still Ok
        assert_eq!(io.tell(), 4);
        assert_eq!(io.used_space(), 4);
        io.write(&[7]).unwrap(); // no room left: Ok, nothing stored
        assert_eq!(io.tell(), 4);
        io.seek(1).unwrap();
        io.write(&[9]).unwrap();
        assert_eq!(io.used_space(), 4);
        assert_eq!(io.into_data(), [1, 9, 3, 4]);
    }

    #[test]
    fn mem_read_mode_write_changes_the_copy() {
        let src = [1u8, 2, 3];
        let mut io = MemIo::open_read(&src).unwrap();
        io.write(&[9]).unwrap();
        assert_eq!(io.used_space(), 1);
        assert_eq!(io.reported_size(), 3);
        assert_eq!(io.data(), &[9, 2, 3]);
        assert_eq!(src, [1, 2, 3]);
    }

    #[test]
    fn null_write_limit_and_used_space() {
        let mut io = NullIo::new();
        io.write(&[0; 10]).unwrap();
        assert_eq!((io.tell(), io.used_space()), (10, 10));
        io.seek(4).unwrap();
        io.write(&[0; 2]).unwrap();
        assert_eq!((io.tell(), io.used_space()), (6, 10));
        io.seek(0xFFFF_FFF0).unwrap();
        assert!(io.write(&[0; 32]).is_err());
        assert_eq!(io.tell(), 0xFFFF_FFF0);
        io.write(&[0; 15]).unwrap();
        assert_eq!(io.tell(), 0xFFFF_FFFF);
        assert!(io.write(&[0; 1]).is_err());
        assert_eq!(io.used_space(), 0xFFFF_FFFF);
        assert_eq!(io.reported_size(), 0);
    }

    #[test]
    fn null_read_wraps_like_c() {
        let mut io = NullIo::new();
        // 0x10000 * 0x10001 = 0x1_0001_0000, which wraps to 0x0001_0000 in u32.
        assert_eq!(io.read_items(0x10000, 0x10001, &mut []).unwrap(), 0x10001);
        assert_eq!(io.tell(), 0x10000);
        assert_eq!(io.read_items(0, 5, &mut []).unwrap(), 5);
        assert_eq!(io.tell(), 0x10000);
        assert_eq!(io.used_space(), 0);
    }

    #[test]
    fn close_reports_true() {
        assert!(close_io_handler(NullIo::new()));
        assert!(close_io_handler(MemIo::open_write(3).unwrap()));
    }
}
