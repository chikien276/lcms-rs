//! cgats::lexer: the tokenizer of `src/cmscgats.c` (`NextCh`, `InStringSymbol`, `InSymbol`, `SynError`, `Check`,
//! `CheckEOLN`, `Skip`, `SkipEOLN`, `GetVal`, `GetTable`) as methods of [`It8`]. Unit: cgats-lexer.
//!
//! Errors: as in C, `SynError` sets `sy = Symbol::SynError`, logs through the optional context and returns
//! `false`. The message is also kept in `It8::last_error`.
//!
//! `$INCLUDE` goes through an [`IncludeResolver`] stored in `It8::resolver`. Without one, every include fails
//! with `File <path> not found`.
//!
//! FIDELITY: a memory source reads bytes as C `char` (signed on the reference host), so bytes >= 0x80 give a
//! negative `ch`, and 0xFF gives -1 (end of input in `InSymbol`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use super::numeric::{read_real, CharCursor};
use super::strings::{
    build_absolute_path, isfirstidchar, isidchar, isseparator, no_meta, string_ptr, PathStyle,
};
use super::types::{bin_srch_key, keyword_table, ByteStream, FileCtx, InputSource, It8, Symbol, MAXINCLUDE};
use crate::cfmt::DblFormat;
use crate::error::{signal_error, Error, ErrorCode};

/// C: `fopen(name, "rt")` of the include handler. Supplied by the host (lcms-std: `FsIncludeResolver`).
pub trait IncludeResolver: Send {
    /// Opens the file `path` (already joined with the directory of the including file). `None` is a
    /// failed `fopen`.
    fn open(&mut self, path: &[u8]) -> Option<Box<dyn ByteStream>>;
}

/// C: `cmsMAX_PATH`.
const CMS_MAX_PATH: usize = 256;

#[inline]
fn is_digit(c: i32) -> bool {
    (b'0' as i32..=b'9' as i32).contains(&c)
}

#[inline]
fn to_upper(c: i32) -> i32 {
    if (b'a' as i32..=b'z' as i32).contains(&c) {
        c - 32
    } else {
        c
    }
}

#[inline]
fn is_xdigit(c: i32) -> bool {
    is_digit(c) || (b'a' as i32..=b'f' as i32).contains(&c) || (b'A' as i32..=b'F' as i32).contains(&c)
}

impl CharCursor for It8 {
    fn ch(&self) -> i32 {
        self.ch
    }
    fn next_ch(&mut self) {
        It8::next_ch(self)
    }
}

impl It8 {
    /// C: `NextCh`. Reads the next character into `ch`. At the end of an included file the include stack is
    /// popped and `ch` is a space. At the end of the outermost source `ch` is 0.
    pub fn next_ch(&mut self) {
        let last = self.file_stack.len() - 1;
        match &mut self.file_stack[last].source {
            InputSource::Stream(s) => match s.getc() {
                Some(b) => self.ch = b as i32,
                None => {
                    if last > 0 {
                        self.file_stack.pop();
                        self.ch = b' ' as i32; // Whitespace to be ignored
                    } else {
                        self.ch = 0; // EOF
                    }
                }
            },
            InputSource::Memory { buf, pos } => {
                let c = buf.get(*pos).copied().unwrap_or(0) as i8 as i32;
                self.ch = c;
                if c != 0 {
                    *pos += 1;
                }
            }
        }
    }

    /// C: `SynError`. Sets `sy = SSYNERROR`, signals `CorruptionDetected` with `"<file>: Line <n>, <msg>"` and
    /// returns `false`. `msg` is cut to 254 bytes, the whole text to 1022, as the C buffers do.
    pub fn syn_error(&mut self, msg: &[u8]) -> bool {
        let msg = &msg[..msg.len().min(254)];
        let mut full: Vec<u8> = Vec::new();
        let name = self.file_stack.last().map(|f| string_ptr(&f.file_name)).unwrap_or(&[]);
        full.extend_from_slice(name);
        full.extend_from_slice(b": Line ");
        full.extend_from_slice(alloc::format!("{}", self.lineno).as_bytes());
        full.extend_from_slice(b", ");
        full.extend_from_slice(msg);
        full.truncate(1022);
        let text: String = String::from_utf8_lossy(&full).into_owned();
        self.sy = Symbol::SynError;
        let err = match &self.ctx {
            Some(ctx) => signal_error(ctx, ErrorCode::CorruptionDetected, &text),
            None => Error::new(ErrorCode::CorruptionDetected, text),
        };
        self.last_error = Some(err);
        false
    }

    /// C: `Check`. `false` (after a `SynError`) when the current symbol is not `sy`.
    pub fn check(&mut self, sy: Symbol, err: &str) -> bool {
        if self.sy != sy {
            return self.syn_error(no_meta(err).as_bytes());
        }
        true
    }

    /// C: `InStringSymbol`. Reads a quoted string into `str_buf`, special case to avoid infinite recursion on
    /// `.include`.
    pub fn in_string_symbol(&mut self) {
        while isseparator(self.ch) {
            self.next_ch();
        }
        if self.ch == b'\'' as i32 || self.ch == b'"' as i32 {
            let sng = self.ch;
            self.str_buf.clear();
            self.next_ch();
            while self.ch != sng {
                if self.ch == b'\n' as i32 || self.ch == b'\r' as i32 || self.ch == 0 {
                    break;
                }
                self.str_buf.push(self.ch as u8);
                self.next_ch();
            }
            self.sy = Symbol::Str;
            self.next_ch();
        } else {
            self.syn_error(b"String expected");
        }
    }

    /// C: `InSymbol`. Reads the next symbol into `sy` (and `id`, `str_buf`, `inum`, `dnum`).
    pub fn in_symbol(&mut self) {
        loop {
            while isseparator(self.ch) {
                self.next_ch();
            }

            if isfirstidchar(self.ch) {
                // Identifier
                self.id.clear();
                loop {
                    self.id.push(self.ch as u8);
                    self.next_ch();
                    if !isidchar(self.ch) {
                        break;
                    }
                }
                let key = bin_srch_key(&self.id, keyword_table(self.is_cube));
                self.sy = if key == Symbol::Undefined { Symbol::Ident } else { key };
            } else if is_digit(self.ch)
                || self.ch == b'.' as i32
                || self.ch == b'-' as i32
                || self.ch == b'+' as i32
            {
                // Is a number
                let mut sign: i32 = 1;
                if self.ch == b'-' as i32 {
                    sign = -1;
                    self.next_ch();
                } else if self.ch == b'+' as i32 {
                    sign = 1;
                    self.next_ch();
                }

                self.inum = 0;
                self.sy = Symbol::INum;

                if self.ch == b'0' as i32 {
                    // 0xnnnn (Hexa) or 0bnnnn (Binary)
                    self.next_ch();
                    if to_upper(self.ch) == b'X' as i32 {
                        self.next_ch();
                        while is_xdigit(self.ch) {
                            self.ch = to_upper(self.ch);
                            let j = if self.ch >= b'A' as i32 && self.ch <= b'F' as i32 {
                                self.ch - b'A' as i32 + 10
                            } else {
                                self.ch - b'0' as i32
                            };
                            if (self.inum as f64) * 16.0 + (j as f64) > 2147483647.0 {
                                self.syn_error(b"Invalid hexadecimal number");
                                return;
                            }
                            self.inum = self.inum * 16 + j;
                            self.next_ch();
                        }
                        return;
                    }
                    if to_upper(self.ch) == b'B' as i32 {
                        // Binary
                        self.next_ch();
                        while self.ch == b'0' as i32 || self.ch == b'1' as i32 {
                            let j = self.ch - b'0' as i32;
                            if (self.inum as f64) * 2.0 + (j as f64) > 2147483647.0 {
                                self.syn_error(b"Invalid binary number");
                                return;
                            }
                            self.inum = self.inum * 2 + j;
                            self.next_ch();
                        }
                        return;
                    }
                }

                while is_digit(self.ch) {
                    let digit = self.ch - b'0' as i32;
                    if (self.inum as f64) * 10.0 + (digit as f64) > 2147483647.0 {
                        self.dnum = read_real(self, self.inum);
                        self.sy = Symbol::DNum;
                        self.dnum *= sign as f64;
                        return;
                    }
                    self.inum = self.inum * 10 + digit;
                    self.next_ch();
                }

                if self.ch == b'.' as i32 {
                    self.dnum = read_real(self, self.inum);
                    self.sy = Symbol::DNum;
                    self.dnum *= sign as f64;
                    return;
                }

                self.inum = self.inum.wrapping_mul(sign);

                // Special case. Numbers followed by letters are taken as identifiers
                if isidchar(self.ch) {
                    // `sy` is always INum here (hex, binary and real returned above), so C's DoubleFormatter
                    // branch is unreachable.
                    self.id.clear();
                    self.id.extend_from_slice(alloc::format!("{}", self.inum).as_bytes());
                    loop {
                        self.id.push(self.ch as u8);
                        self.next_ch();
                        if !isidchar(self.ch) {
                            break;
                        }
                    }
                    self.sy = Symbol::Ident;
                }
                return;
            } else {
                match self.ch {
                    // Eof stream markers
                    0x1a | 0 | -1 => self.sy = Symbol::Eof,
                    // Next line
                    0x0d => {
                        self.next_ch();
                        if self.ch == b'\n' as i32 {
                            self.next_ch();
                        }
                        self.sy = Symbol::Eoln;
                        self.lineno = self.lineno.wrapping_add(1);
                    }
                    0x0a => {
                        self.next_ch();
                        self.sy = Symbol::Eoln;
                        self.lineno = self.lineno.wrapping_add(1);
                    }
                    // Comment
                    0x23 => {
                        self.next_ch();
                        while self.ch != 0 && self.ch != b'\n' as i32 && self.ch != b'\r' as i32 {
                            self.next_ch();
                        }
                        self.sy = Symbol::Comment;
                    }
                    // String
                    0x27 | 0x22 => self.in_string_symbol(),
                    _ => {
                        let m = alloc::format!("Unrecognized character: 0x{:x}", self.ch as u32);
                        self.syn_error(m.as_bytes());
                        return;
                    }
                }
            }
            if self.sy != Symbol::Comment {
                break;
            }
        }

        // Handle the include special token
        if self.sy == Symbol::Include {
            if self.include_sp() >= MAXINCLUDE - 1 {
                self.syn_error(b"Too many recursion levels");
                return;
            }

            self.in_string_symbol();
            if !self.check(Symbol::Str, "Filename expected") {
                return;
            }

            let base = self.file_stack[self.include_sp()].file_name.clone();
            let path = match build_absolute_path(
                string_ptr(&self.str_buf),
                &base,
                CMS_MAX_PATH - 1,
                PathStyle::HOST,
            ) {
                Some(p) => p,
                None => {
                    self.syn_error(b"File path too long");
                    return;
                }
            };

            let stream = match self.resolver.as_mut() {
                Some(r) => r.open(&path),
                None => None,
            };
            let Some(stream) = stream else {
                let mut m: Vec<u8> = Vec::new();
                m.extend_from_slice(b"File ");
                m.extend_from_slice(string_ptr(&path));
                m.extend_from_slice(b" not found");
                self.syn_error(&m);
                return;
            };
            self.file_stack.push(FileCtx { file_name: path, source: InputSource::Stream(stream) });

            self.ch = b' ' as i32;
            self.in_symbol();
        }
    }

    /// C: `CheckEOLN`. Requires an end of line and skips all that follow.
    pub fn check_eoln(&mut self) -> bool {
        if !self.check(Symbol::Eoln, "Expected separator") {
            return false;
        }
        while self.sy == Symbol::Eoln {
            self.in_symbol();
        }
        true
    }

    /// C: `Skip`. Reads the next symbol when the current one is `sy` (and not EOF or an error).
    pub fn skip(&mut self, sy: Symbol) {
        if self.sy == sy && self.sy != Symbol::Eof && self.sy != Symbol::SynError {
            self.in_symbol();
        }
    }

    /// C: `SkipEOLN`.
    pub fn skip_eoln(&mut self) {
        while self.sy == Symbol::Eoln {
            self.in_symbol();
        }
    }

    /// C: `GetVal`. The current value as text, at most `max - 1` bytes. `None` is C `FALSE` (after a `SynError`
    /// with `error_title`).
    // DIVERGENCE(cgats-lexer): C writes `Buffer[max] = 0`, one byte past the buffer; not reproduced.
    // DIVERGENCE(cgats-lexer): an invalid `double_formatter` (UB in C) falls back to `%.10g`.
    pub fn get_val(&mut self, max: usize, error_title: &str) -> Option<Vec<u8>> {
        let cap = max.saturating_sub(1);
        let mut out: Vec<u8> = match self.sy {
            Symbol::Eoln => Vec::new(), // Empty value
            Symbol::Ident => string_ptr(&self.id).to_vec(),
            Symbol::INum => alloc::format!("{}", self.inum).into_bytes(),
            Symbol::DNum => {
                crate::cgats::data::format_with_formatter(&self.double_formatter, self.dnum, max)
            }
            Symbol::Str => string_ptr(&self.str_buf).to_vec(),
            _ => {
                self.syn_error(error_title.as_bytes());
                return None;
            }
        };
        out.truncate(cap);
        Some(out)
    }

    /// C: `GetTable`. Index of the current table. Out of sequence is a `SynError` and index 0.
    pub fn get_table(&mut self) -> usize {
        if self.n_table as usize >= self.tables.len() {
            let m = alloc::format!("Table {} out of sequence", self.n_table as i32);
            self.syn_error(m.as_bytes());
            return 0;
        }
        self.n_table as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn mem(src: &[u8]) -> It8 {
        let mut it = It8::default();
        let mut b = src.to_vec();
        b.push(0);
        it.file_stack[0].source = InputSource::Memory { buf: b, pos: 0 };
        it.file_stack[0].file_name = b"t.it8".to_vec();
        it.next_ch();
        it
    }

    struct Bs(Vec<u8>, usize);
    impl ByteStream for Bs {
        fn getc(&mut self) -> Option<u8> {
            let r = self.0.get(self.1).copied();
            self.1 += 1;
            r
        }
    }
    /// `p` with `/` replaced by the host separator, since includes resolve with `PathStyle::HOST`.
    fn host_path(p: &[u8]) -> Vec<u8> {
        p.iter().map(|&c| if c == b'/' { PathStyle::HOST.dir_char() } else { c }).collect()
    }

    struct Res;
    impl IncludeResolver for Res {
        fn open(&mut self, path: &[u8]) -> Option<Box<dyn ByteStream>> {
            if path == host_path(b"/d/inc.txt") {
                Some(Box::new(Bs(b"AAA BBB".to_vec(), 0)))
            } else {
                None
            }
        }
    }

    #[test]
    fn tokens() {
        let mut it = mem(b"KEYWORD foo 12 -3 0x1F 0b101 1.5 'a b' # c\nEND_DATA");
        let mut seen = vec![];
        loop {
            it.in_symbol();
            seen.push(it.sy);
            if it.sy == Symbol::Eof || it.sy == Symbol::SynError {
                break;
            }
        }
        use Symbol::*;
        assert_eq!(seen, vec![Keyword, Ident, INum, INum, INum, INum, DNum, Str, Eoln, EndData, Eof]);
    }

    #[test]
    fn number_then_letters_is_ident() {
        let mut it = mem(b"12ab");
        it.in_symbol();
        assert_eq!(it.sy, Symbol::Ident);
        assert_eq!(it.id, b"12ab");
    }

    #[test]
    fn error_and_getval() {
        let mut it = mem(b"\x01");
        it.in_symbol();
        assert_eq!(it.sy, Symbol::SynError);
        assert_eq!(it.last_error.as_ref().unwrap().msg, "t.it8: Line 1, Unrecognized character: 0x1");
        let mut it = mem(b"7");
        it.in_symbol();
        assert_eq!(it.get_val(10, "x").unwrap(), b"7");
        it.sy = Symbol::Comment;
        assert!(it.get_val(10, "bad").is_none());
    }

    #[test]
    fn include_works_and_fails() {
        let mut it = mem(b"$INCLUDE 'inc.txt'\nZ");
        it.file_stack[0].file_name = host_path(b"/d/main.it8");
        it.resolver = Some(Box::new(Res));
        let mut ids = vec![];
        loop {
            it.in_symbol();
            if it.sy == Symbol::Ident {
                ids.push(it.id.clone());
            }
            if it.sy == Symbol::Eof || it.sy == Symbol::SynError {
                break;
            }
        }
        assert_eq!(ids, vec![b"AAA".to_vec(), b"BBB".to_vec(), b"Z".to_vec()]);
        let mut it = mem(b"$INCLUDE 'inc.txt'");
        it.file_stack[0].file_name = host_path(b"/d/main.it8");
        it.in_symbol();
        assert_eq!(it.sy, Symbol::SynError);
    }
}
