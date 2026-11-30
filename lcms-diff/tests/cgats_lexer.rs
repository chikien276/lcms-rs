//! Differential tests: lcms_core::cgats::lexer vs cmscgats.c (InSymbol, InStringSymbol, NextCh, SynError,
//! GetVal, GetTable) via c/shim_cgats.c. Tokens, numbers (bit-exact), line numbers, stack depth, the
//! current character and the last error text are compared after every symbol.
use lcms_core::cgats::lexer::IncludeResolver;
use lcms_core::cgats::types::{ByteStream, InputSource, It8, Symbol};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;
use std::ffi::{c_char, CStr, CString};
use std::fmt::Write as _;
use std::sync::Mutex;

extern "C" {
    fn ref_lex_trace(
        src: *const c_char,
        cube: i32,
        fname: *const c_char,
        maxtok: i32,
        out: *mut c_char,
        cap: i32,
    ) -> i32;
    fn ref_GetVal(
        sy: i32,
        inum: i32,
        dnum: f64,
        id: *const c_char,
        s: *const c_char,
        fmt: *const c_char,
        max: u32,
        out: *mut c_char,
        err: *mut c_char,
    ) -> i32;
    fn ref_GetTable(n: u32, sy: *mut i32, err: *mut c_char) -> i32;
}

// The C side uses a global log handler and one static buffer.
static LOCK: Mutex<()> = Mutex::new(());

fn hex(b: &[u8]) -> String {
    let mut s = String::new();
    for x in b {
        write!(s, "{:02x}", x).unwrap();
    }
    s
}

struct FileStream(Vec<u8>, usize);
impl ByteStream for FileStream {
    fn getc(&mut self) -> Option<u8> {
        let r = self.0.get(self.1).copied();
        self.1 += 1;
        r
    }
}
struct FsResolver;
impl IncludeResolver for FsResolver {
    fn open(&mut self, path: &[u8]) -> Option<Box<dyn ByteStream>> {
        let p = std::str::from_utf8(path).ok()?;
        let data = std::fs::read(p).ok()?;
        Some(Box::new(FileStream(data, 0)))
    }
}

fn rust_trace(src: &[u8], cube: bool, fname: &str, maxtok: i32, resolver: bool) -> String {
    let mut it = It8::default();
    let mut b = src.to_vec();
    b.push(0);
    it.file_stack[0].source = InputSource::Memory { buf: b, pos: 0 };
    it.file_stack[0].file_name = fname.as_bytes().to_vec();
    it.is_cube = cube;
    if resolver {
        it.resolver = Some(Box::new(FsResolver));
    }
    let mut out = String::new();
    for _ in 0..maxtok {
        it.in_symbol();
        let id = lcms_core::cgats::strings::string_ptr(&it.id).to_vec();
        let st = lcms_core::cgats::strings::string_ptr(&it.str_buf).to_vec();
        writeln!(
            out,
            "{} {} {:x} {} {} id={} str={} ch={}",
            it.sy as i32,
            it.inum,
            it.dnum.to_bits(),
            it.lineno,
            it.include_sp(),
            hex(&id),
            hex(&st),
            it.ch
        )
        .unwrap();
        if it.sy == Symbol::Eof || it.sy == Symbol::SynError {
            break;
        }
    }
    out.push_str("ERR:");
    if let Some(e) = &it.last_error {
        out.push_str(&e.msg);
    }
    out
}

fn c_trace(src: &[u8], cube: bool, fname: &str, maxtok: i32) -> String {
    let cs = CString::new(src.split(|&b| b == 0).next().unwrap()).unwrap();
    let cf = CString::new(fname).unwrap();
    let mut out = vec![0u8; 1 << 18];
    let n = unsafe {
        ref_lex_trace(
            cs.as_ptr(),
            cube as i32,
            cf.as_ptr(),
            maxtok,
            out.as_mut_ptr() as *mut c_char,
            out.len() as i32,
        )
    };
    String::from_utf8_lossy(&out[..n as usize]).into_owned()
}

fn check(src: &[u8], cube: bool) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let c = c_trace(src, cube, "x.it8", 5000);
    let r = rust_trace(src, cube, "x.it8", 5000, false);
    assert_eq!(r, c, "src {:?} cube {}", String::from_utf8_lossy(src), cube);
}

#[test]
fn fixed_cases() {
    let cases: &[&str] = &[
        "",
        "   ",
        "CGATS.17\nORIGINATOR \"me\"\nNUMBER_OF_FIELDS 3\nBEGIN_DATA_FORMAT\nSAMPLE_ID RGB_R\nEND_DATA_FORMAT\nBEGIN_DATA\n1 0.5 -2e3\nEND_DATA\n",
        "KEYWORD $include .INCLUDE Begin_Data end_data_format DATA_FORMAT_IDENTIFIER",
        "0x7FFFFFFF 0x80000000 0xg 0b1111 0b2 0B101 0b11111111111111111111111111111111 0X1f",
        "2147483647 2147483648 99999999999 -2147483648 -99999999999999999999 +5 -0 -",
        "1.5 .5 5. -1.5e3 1E+5 1e-5 1e 1e+ 3.14abc 12abc 1-2 1.2.3 -abc +x",
        "'single' \"double\" 'unterminated\nnext 'a\"b' \"\"",
        "# comment\n#c2\r\nA\rB\r\nC\n\n",
        "ab#c d'e",
        "\x01", "@ foo", "\u{e9}", "a\x1ab", "x\x7f", "\t\t a \t b",
        "LUT_1D_SIZE 3 LUT_3D_SIZE 2 TITLE DOMAIN_MIN DOMAIN_MAX LUT_1D_INPUT_RANGE LUT_3D_INPUT_RANGE LUT_IN_VIDEO_RANGE",
        "0x 0b 0 00 007 0.5 -.5e1",
        "1e99999999999 1e-99999999999 1e2147483647 123456789012345678901234567890.5",
        "$INCLUDE", "$INCLUDE 5", "$INCLUDE 'nothere.txt'", ".include \"a\"",
    ];
    for s in cases {
        check(s.as_bytes(), false);
        check(s.as_bytes(), true);
    }
    check(b"\xff abc", false);
    check(b"abc \xff def", false);
    check(b"a \x80 b", false);
    check(b"'a\xe9b' c", false);
    let long = "x".repeat(3000);
    check(long.as_bytes(), false);
    check(format!("'{}'", long).as_bytes(), false);
    check(format!("{}\n", "9".repeat(400)).as_bytes(), false);
    check(format!("1.{}", "9".repeat(400)).as_bytes(), false);
}

#[test]
fn long_error_message_truncation() {
    // File name long enough to hit the 255 / 1023 limits of SynError.
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for len in [10usize, 200, 240, 254, 255] {
        let name = "n".repeat(len);
        let c = c_trace(b"\x01", false, &name, 10);
        let r = rust_trace(b"\x01", false, &name, 10, false);
        assert_eq!(r, c, "name len {len}");
    }
}

#[test]
fn include_files() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("lcms_cgats_lexer_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"AAA 12\n# c\n$INCLUDE 'b.txt'\nA2").unwrap();
    std::fs::write(dir.join("b.txt"), b"BBB 1.5\n'str'").unwrap();
    std::fs::write(dir.join("loop.txt"), b"$INCLUDE 'loop.txt'\n").unwrap();
    std::fs::write(dir.join("empty.txt"), b"").unwrap();
    std::fs::write(dir.join("bad.txt"), b"$INCLUDE 7").unwrap();
    let main = format!("{}/main.it8", dir.display());
    let abs_b = format!("{}/b.txt", dir.display());
    let cases: Vec<String> = vec![
        "X $INCLUDE 'a.txt'\nY\nZ".into(),
        ".include \"a.txt\" tail".into(),
        "$INCLUDE 'empty.txt' after".into(),
        "$INCLUDE 'loop.txt'".into(),
        "$INCLUDE 'bad.txt'".into(),
        "$INCLUDE 'missing.txt'".into(),
        format!("$INCLUDE '{}' end", abs_b),
        "$INCLUDE 'a.txt' $INCLUDE 'b.txt' last".into(),
        "$INCLUDE".into(),
        "$INCLUDE 'unterminated".into(),
    ];
    for s in &cases {
        let c = c_trace(s.as_bytes(), false, &main, 5000);
        let r = rust_trace(s.as_bytes(), false, &main, 5000, true);
        assert_eq!(r, c, "src {s:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const ALPHABET: &[u8] = b" \t\r\n#'\"$.+-0123456789xXbBeEaAfFzZ_<>,;{}\x1a\x80\xff/\\%";

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50000))]
    #[test]
    fn random_streams(v in proptest::collection::vec(proptest::sample::select(ALPHABET.to_vec()), 0..60), cube in any::<bool>()) {
        let mut src = v;
        src.retain(|&b| b != 0);
        check(&src, cube);
    }

    #[test]
    fn random_bytes(src in proptest::collection::vec(1u8..=255, 0..80)) {
        check(&src, false);
    }

    #[test]
    fn random_numbers(sign in "[+-]?", a in "[0-9]{0,12}", dot in "\\.?", b in "[0-9]{0,12}", e in "([eE][+-]?[0-9]{0,12})?", tail in "[a-z ]{0,2}") {
        let s = format!("{sign}{a}{dot}{b}{e}{tail}");
        check(s.as_bytes(), false);
    }

    #[test]
    fn random_hex_bin(p in "0[xXbB]", d in "[0-9a-fA-Fgz]{0,12}") {
        check(format!("{p}{d} ").as_bytes(), false);
    }
}

#[test]
fn get_val_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let syms = [
        Symbol::Eoln,
        Symbol::Ident,
        Symbol::INum,
        Symbol::DNum,
        Symbol::Str,
        Symbol::Eof,
        Symbol::Comment,
        Symbol::SynError,
        Symbol::Keyword,
    ];
    let dnums = [0.0, 1.5, -3.25e10, 1e-7, 123456789.123456789, f64::MAX];
    let inums = [0, 7, -12345, i32::MAX, i32::MIN];
    let fmts = ["%.10g", "%.3f", "%g", "%10.2e", "v=%.4g;", "%.0f"];
    for &sy in &syms {
        for &max in &[1u32, 2, 5, 11, 32, 128] {
            for &inum in &inums {
                for &dnum in &dnums {
                    for fmt in &fmts {
                        let mut out = vec![0u8; max as usize + 1];
                        let mut err = vec![0u8; 2048];
                        let cid = CString::new("identifier_text").unwrap();
                        let cstr = CString::new("string text value").unwrap();
                        let cf = CString::new(*fmt).unwrap();
                        let cr = unsafe {
                            ref_GetVal(
                                sy as i32,
                                inum,
                                dnum,
                                cid.as_ptr(),
                                cstr.as_ptr(),
                                cf.as_ptr(),
                                max,
                                out.as_mut_ptr() as *mut c_char,
                                err.as_mut_ptr() as *mut c_char,
                            )
                        };
                        let cerr = unsafe { CStr::from_ptr(err.as_ptr() as *const c_char) }
                            .to_string_lossy()
                            .into_owned();
                        let cval =
                            unsafe { CStr::from_ptr(out.as_ptr() as *const c_char) }.to_bytes().to_vec();

                        let mut it = It8::default();
                        it.file_stack[0].file_name = b"f".to_vec();
                        it.sy = sy;
                        it.inum = inum;
                        it.dnum = dnum;
                        it.id = b"identifier_text".to_vec();
                        it.str_buf = b"string text value".to_vec();
                        it.double_formatter = fmt.as_bytes().to_vec();
                        let r = it.get_val(max as usize, "bad value");
                        assert_eq!(r.is_some() as i32, cr, "{sy:?} max {max}");
                        if let Some(v) = r {
                            assert_eq!(v, cval, "{sy:?} max {max} fmt {fmt} inum {inum} dnum {dnum}");
                        } else {
                            let e = it.last_error.as_ref().unwrap();
                            assert_eq!(e.msg, cerr);
                            assert_eq!(it.sy, Symbol::SynError);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn get_table_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for n in [0u32, 1, 2, 5, 254] {
        let mut sy = 0;
        let mut err = vec![0u8; 2048];
        let ci = unsafe { ref_GetTable(n, &mut sy, err.as_mut_ptr() as *mut c_char) };
        let cerr = unsafe { CStr::from_ptr(err.as_ptr() as *const c_char) }.to_string_lossy().into_owned();
        let mut it = It8::default();
        it.file_stack[0].file_name = b"g".to_vec();
        it.n_table = n;
        let ri = it.get_table();
        assert_eq!(ri as i32, ci, "n {n}");
        assert_eq!(it.sy as i32, sy, "n {n}");
        assert_eq!(it.last_error.as_ref().map(|e| e.msg.to_string()).unwrap_or_default(), cerr, "n {n}");
    }
}
