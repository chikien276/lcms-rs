//! Profile version handling and header-plugin hooks. Unit: io0-version. C: cmsio0.c.
use crate::context::Context;
use crate::io::IoHandler;
use crate::math;
use crate::profile::Profile;
use crate::sig::ProfileClassSig;

/// Maximum ICC version handled by the core (C literal in `SupportedICCVersion`).
pub const DEFAULT_SUPPORTED_ICC_VERSION: u32 = 0x0440_0000;

/// C: `BaseToBase` (src/cmsio0.c). Re-interprets the digits of `v` written in `base_in` as digits in `base_out`.
#[doc(hidden)]
pub fn base_to_base(v: u32, base_in: u32, base_out: u32) -> u32 {
    let mut buff = [0u8; 100];
    let mut v = v;
    let mut len = 0usize;
    while v > 0 && len < 100 {
        buff[len] = (v % base_in) as u8;
        v /= base_in;
        len += 1;
    }
    let mut out: u32 = 0;
    for i in (0..len).rev() {
        out = out.wrapping_mul(base_out).wrapping_add(buff[i] as u32);
    }
    out
}

/// C: `_validatedVersion` (src/cmsio0.c). Takes the four version bytes in file (big-endian) order and returns the
/// clamped value as a host integer, i.e. `_cmsAdjustEndianess32(_validatedVersion(Header.version))` on a
/// little-endian host.
#[doc(hidden)]
pub fn validated_version(bytes: [u8; 4]) -> u32 {
    let b0 = if bytes[0] > 0x09 { 0x09 } else { bytes[0] };
    let mut temp1 = bytes[1] & 0xf0;
    let mut temp2 = bytes[1] & 0x0f;
    if temp1 > 0x90 {
        temp1 = 0x90;
    }
    if temp2 > 0x09 {
        temp2 = 0x09;
    }
    u32::from_be_bytes([b0, temp1 | temp2, 0, 0])
}

/// C: `validDeviceClass` (src/cmsio0.c). Zero is accepted for old lcms profiles.
#[doc(hidden)]
pub fn valid_device_class(cl: ProfileClassSig) -> bool {
    if cl.0 == 0 {
        return true;
    }
    matches!(
        cl,
        ProfileClassSig::INPUT
            | ProfileClassSig::DISPLAY
            | ProfileClassSig::OUTPUT
            | ProfileClassSig::LINK
            | ProfileClassSig::ABSTRACT
            | ProfileClassSig::COLOR_SPACE
            | ProfileClassSig::NAMED_COLOR
            | ProfileClassSig::COLOR_ENCODING_SPACE
            | ProfileClassSig::MULTIPLEX_IDENTIFICATION
            | ProfileClassSig::MULTIPLEX_LINK
            | ProfileClassSig::MULTIPLEX_VISUALIZATION
    )
}

/// C: `SupportedICCVersion` (src/cmsio0.c). 0x04400000 or the header plugin's version.
#[doc(hidden)]
pub fn supported_icc_version(ctx: &Context) -> u32 {
    match ctx.header_plugin() {
        None => DEFAULT_SUPPORTED_ICC_VERSION,
        Some(h) => h.icc_version,
    }
}

/// C: `ReadHeaderPlugin` (src/cmsio0.c). Runs the header plugin's read hook and restores the I/O position.
/// Returns true when there is no plugin.
pub(crate) fn read_header_plugin(icc: &mut Profile, io: &mut dyn IoHandler) -> bool {
    let handler = match icc.ctx.header_plugin() {
        None => return true,
        Some(h) => h.handler.clone(),
    };
    let current = io.tell();
    let rc = handler.read(icc, io);
    if io.seek(current).is_err() {
        return false;
    }
    rc
}

/// C: `WriteHeaderPlugin` (src/cmsio0.c). Runs the header plugin's write hook and restores the I/O position.
/// Returns true when there is no plugin.
pub(crate) fn write_header_plugin(icc: &Profile, io: &mut dyn IoHandler) -> bool {
    let handler = match icc.ctx.header_plugin() {
        None => return true,
        Some(h) => h.handler.clone(),
    };
    let current = io.tell();
    let rc = handler.write(icc, io);
    if io.seek(current).is_err() {
        return false;
    }
    rc
}

impl Profile {
    /// C: `cmsSetProfileVersion`. 4.2 -> 0x04200000.
    pub fn set_version(&mut self, version: f64) {
        self.header.version = base_to_base(math::floor(version * 100.0 + 0.5) as u32, 10, 16) << 16;
    }

    /// C: `cmsGetProfileVersion`.
    pub fn version(&self) -> f64 {
        let n = self.header.version >> 16;
        base_to_base(n, 16, 10) as f64 / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Plugin;
    use crate::io::MemIo;
    use crate::profile::HeaderHandler;
    use alloc::sync::Arc;

    #[test]
    fn base_conversions() {
        assert_eq!(base_to_base(420, 10, 16), 0x420);
        assert_eq!(base_to_base(0x420, 16, 10), 420);
        assert_eq!(base_to_base(0, 10, 16), 0);
    }

    #[test]
    fn set_get_version() {
        let ctx = Context::new();
        let mut p = Profile::placeholder(&ctx);
        p.set_version(4.2);
        assert_eq!(p.encoded_icc_version(), 0x0420_0000);
        assert_eq!(p.version(), 4.2);
        p.set_version(2.1);
        assert_eq!(p.encoded_icc_version(), 0x0210_0000);
    }

    #[test]
    fn validated() {
        assert_eq!(validated_version([4, 0x20, 0, 0]), 0x0420_0000);
        assert_eq!(validated_version([0x0A, 0xFF, 1, 2]), 0x0999_0000);
        assert_eq!(validated_version([2, 0x1A, 9, 9]), 0x0219_0000);
    }

    #[test]
    fn device_class() {
        assert!(valid_device_class(ProfileClassSig(0)));
        assert!(valid_device_class(ProfileClassSig::LINK));
        assert!(!valid_device_class(ProfileClassSig(0x12345678)));
    }

    struct H;
    impl HeaderHandler for H {
        fn read(&self, _p: &mut Profile, io: &mut dyn IoHandler) -> bool {
            let mut b = [0u8; 2];
            let _ = io.read(&mut b);
            true
        }
        fn write(&self, _p: &Profile, _io: &mut dyn IoHandler) -> bool {
            false
        }
    }

    #[test]
    fn plugin_hooks() {
        let mut ctx = Context::new();
        assert_eq!(supported_icc_version(&ctx), 0x0440_0000);
        ctx.register(Plugin::Header { icc_version: 0x0500_0000, handler: Arc::new(H) }).unwrap();
        assert_eq!(supported_icc_version(&ctx), 0x0500_0000);
        let mut p = Profile::placeholder(&ctx);
        let mut io = MemIo::open_read(&[1u8, 2, 3, 4]).unwrap();
        assert!(read_header_plugin(&mut p, &mut io));
        assert_eq!(io.tell(), 0);
        assert!(!write_header_plugin(&p, &mut io));
    }
}
