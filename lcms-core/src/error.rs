//! Errors and diagnostics. C: `cmsSignalError`, `cmsERROR_*` (lcms2.h, cmserr.c). Unit: core-error-log.
use crate::sig::TagSig;
use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt;

/// Numeric values equal the C `cmsERROR_*` constants.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    Undefined = 0,
    File = 1,
    Range = 2,
    Internal = 3,
    Null = 4,
    Read = 5,
    Seek = 6,
    Write = 7,
    UnknownExtension = 8,
    ColorspaceCheck = 9,
    AlreadyDefined = 10,
    BadSignature = 11,
    CorruptionDetected = 12,
    NotSuitable = 13,
}

#[derive(Clone, Debug)]
pub struct Error {
    pub code: ErrorCode,
    pub msg: Cow<'static, str>,
}

impl Error {
    pub fn new(code: ErrorCode, msg: impl Into<Cow<'static, str>>) -> Self {
        Error { code, msg: msg.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.msg)
    }
}

impl core::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;

/// `cms_err!(Range, "bad {}", x)` builds an [`Error`] (not returned; use `return Err(cms_err!(..))`).
#[macro_export]
macro_rules! cms_err {
    ($code:ident, $($fmt:tt)*) => {
        $crate::error::Error::new($crate::error::ErrorCode::$code, $crate::__private::format!($($fmt)*))
    };
}

/// Non-fatal diagnostics. C logs these and carries on.
pub trait LogSink: Send + Sync {
    fn log(&self, code: ErrorCode, msg: &str);
}

/// C: `MAX_ERROR_MESSAGE_LEN` (cmserr.c). The C log buffer has this many bytes.
pub const MAX_ERROR_MESSAGE_LEN: usize = 1024;

/// Longest text that reaches the log. C calls `vsnprintf(Buffer, MAX_ERROR_MESSAGE_LEN-1, ...)`, which
/// writes at most `size - 1` characters plus the NUL, so 1022 bytes survive (the spec says 1023; the C
/// source gives 1022).
pub const MAX_LOGGED_MESSAGE_BYTES: usize = MAX_ERROR_MESSAGE_LEN - 2;

/// C: `cmsGetEncodedCMMversion`. Returns `LCMS_VERSION` (2200 for this tree).
pub fn get_encoded_cmm_version() -> u32 {
    crate::sig::LCMS_VERSION
}

/// C: `cmsstrcasecmp`. Compares two byte strings ignoring ASCII case, C-locale `toupper`.
///
/// A slice is read as a NUL-terminated string: the first `0` byte ends it, and reads past the end
/// count as `0`. Returns the difference of the uppercased bytes at the first mismatch, as C does,
/// so callers may rely on the sign or on `== 0`. Bytes `>= 0x80` are not case-mapped.
pub fn strcasecmp(s1: &[u8], s2: &[u8]) -> i32 {
    let at = |s: &[u8], i: usize| -> u8 { s.get(i).copied().unwrap_or(0) };
    let mut i = 0usize;
    loop {
        let a = at(s1, i).to_ascii_uppercase();
        let b = at(s2, i).to_ascii_uppercase();
        if a != b {
            return a as i32 - b as i32;
        }
        if a == 0 {
            return 0;
        }
        i += 1;
    }
}

/// C: `_cmsTagSignature2String`. The four bytes of the signature, most significant first (big-endian,
/// independent of host endianness), followed by a NUL. Non-printable bytes are copied unchanged.
pub fn tag_signature_to_string(sig: TagSig) -> [u8; 5] {
    let b = sig.to_bytes();
    [b[0], b[1], b[2], b[3], 0]
}

/// Truncates a log message the way C does: at most [`MAX_LOGGED_MESSAGE_BYTES`] bytes. The cut moves
/// back to a char boundary, so valid UTF-8 stays valid. C may split a multi-byte character here.
// FIDELITY: byte-exact for ASCII; for multi-byte UTF-8 the cut is moved back to a char boundary.
pub fn truncate_message(msg: &str) -> &str {
    if msg.len() <= MAX_LOGGED_MESSAGE_BYTES {
        return msg;
    }
    let mut end = MAX_LOGGED_MESSAGE_BYTES;
    while !msg.is_char_boundary(end) {
        end -= 1;
    }
    &msg[..end]
}

/// C: `cmsSignalError`. The message goes to the context's log sink (if any), truncated as in C. The
/// same text is returned as an [`Error`] for the caller to propagate. C continues after logging; in
/// Rust the caller decides, through the returned `Result`.
pub fn signal_error(ctx: &crate::context::Context, code: ErrorCode, text: &str) -> Error {
    let t = truncate_message(text);
    ctx.warn(code, t);
    Error::new(code, String::from(t))
}

/// C: `cmsSetLogErrorHandlerTHR`. `None` restores the default logger, which discards messages (C NULL).
/// The global `cmsSetLogErrorHandler` has no Rust counterpart; the context is always explicit.
pub fn set_log_handler(ctx: &mut crate::context::Context, sink: Option<alloc::sync::Arc<dyn LogSink>>) {
    ctx.set_log_sink(sink);
}

// C `DefaultLogErrorHandlerFunction` (a no-op) is the state with no sink installed (`log: None`).
// C `_cmsAllocLogErrorChunk` (copy the logger into a new context) is `ContextInner::clone`.

#[allow(unused)]
fn _assert_string(_: String) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::sig::TagSig;
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    struct Recorder {
        code: AtomicU32,
        len: AtomicUsize,
        calls: AtomicUsize,
    }
    impl LogSink for Recorder {
        fn log(&self, code: ErrorCode, msg: &str) {
            self.code.store(code as u32, Ordering::Relaxed);
            self.len.store(msg.len(), Ordering::Relaxed);
            self.calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn version_is_2200() {
        assert_eq!(get_encoded_cmm_version(), 2200);
    }

    #[test]
    fn strcasecmp_golden() {
        assert_eq!(strcasecmp(b"", b""), 0);
        assert_eq!(strcasecmp(b"abc", b"ABC"), 0);
        assert_eq!(strcasecmp(b"abc", b"ABD"), -1); // 'C' - 'D'
        assert_eq!(strcasecmp(b"a", b""), 65); // 'A' - 0
        assert_eq!(strcasecmp(b"", b"a"), -65);
        assert_eq!(strcasecmp(b"abc", b"ab"), 67); // 'C' - 0
        assert_eq!(strcasecmp(&[0xE9], &[0xC9]), 32); // high bytes are not case-mapped: 233 - 201
        assert_eq!(strcasecmp(b"a\0b", b"A\0c"), 0); // stops at the first NUL
        assert_eq!(strcasecmp(b"a\0", b"a"), 0);
    }

    #[test]
    fn strcasecmp_exhaustive_single_byte() {
        // Every pair of one-byte strings against the C-locale definition, written out in full.
        for a in 0u16..=255 {
            for b in 0u16..=255 {
                let (a, b) = (a as u8, b as u8);
                let ua = if a.is_ascii_lowercase() { a - 32 } else { a } as i32;
                let ub = if b.is_ascii_lowercase() { b - 32 } else { b } as i32;
                assert_eq!(strcasecmp(&[a], &[b]), if ua == ub { 0 } else { ua - ub }, "a={a} b={b}");
            }
        }
    }

    #[test]
    fn tag_signature_golden() {
        assert_eq!(&tag_signature_to_string(TagSig::from_bytes(*b"wtpt")), b"wtpt\0");
        assert_eq!(&tag_signature_to_string(TagSig::from_bytes(*b"A2B0")), b"A2B0\0");
        // Non-printable bytes are copied as they are.
        assert_eq!(&tag_signature_to_string(TagSig(0x01020304)), &[1, 2, 3, 4, 0]);
    }

    #[test]
    fn truncate_limits() {
        let ok = "a".repeat(MAX_LOGGED_MESSAGE_BYTES);
        assert_eq!(truncate_message(&ok).len(), 1022);
        let long = "a".repeat(1023);
        assert_eq!(truncate_message(&long).len(), 1022);
        let huge = "a".repeat(5000);
        assert_eq!(truncate_message(&huge).len(), 1022);
        assert_eq!(truncate_message("").len(), 0);
        assert_eq!(truncate_message("short"), "short");
    }

    #[test]
    fn truncate_respects_char_boundary() {
        // 1021 ASCII bytes, then a 2-byte char occupying bytes 1021..1023: cut at 1022 falls inside it.
        let mut s = "a".repeat(1021);
        s.push('\u{e9}');
        s.push('z');
        let t = truncate_message(&s);
        assert_eq!(t.len(), 1021);
        assert!(core::str::from_utf8(t.as_bytes()).is_ok());
    }

    #[test]
    fn signal_error_logs_and_returns() {
        let rec = Arc::new(Recorder {
            code: AtomicU32::new(0),
            len: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
        });
        let mut ctx = Context::new();
        let e = signal_error(&ctx, ErrorCode::Range, "no sink yet");
        assert_eq!(e.code, ErrorCode::Range);
        assert_eq!(e.msg, "no sink yet");
        assert_eq!(rec.calls.load(Ordering::Relaxed), 0);

        set_log_handler(&mut ctx, Some(rec.clone()));
        let long = "x".repeat(5000);
        let e = signal_error(&ctx, ErrorCode::BadSignature, &long);
        assert_eq!(e.code, ErrorCode::BadSignature);
        assert_eq!(e.msg.len(), 1022);
        assert_eq!(rec.calls.load(Ordering::Relaxed), 1);
        assert_eq!(rec.code.load(Ordering::Relaxed), ErrorCode::BadSignature as u32);
        assert_eq!(rec.len.load(Ordering::Relaxed), 1022);

        // None restores the silent default.
        set_log_handler(&mut ctx, None);
        let _ = signal_error(&ctx, ErrorCode::Range, "again");
        assert_eq!(rec.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn codes_match_c() {
        assert_eq!(ErrorCode::Undefined as u32, 0);
        assert_eq!(ErrorCode::File as u32, 1);
        assert_eq!(ErrorCode::Range as u32, 2);
        assert_eq!(ErrorCode::Read as u32, 5);
        assert_eq!(ErrorCode::UnknownExtension as u32, 8);
        assert_eq!(ErrorCode::NotSuitable as u32, 13);
    }

    #[test]
    fn macro_formats() {
        let e = cms_err!(Range, "bad {}", 7);
        assert_eq!(e.code, ErrorCode::Range);
        assert_eq!(e.msg, "bad 7");
    }
}
