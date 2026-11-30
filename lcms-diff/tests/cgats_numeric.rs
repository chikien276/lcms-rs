//! Differential tests: lcms_core::cgats::numeric vs cmscgats.c statics (xpow10, ReadReal, ParseFloatNumber)
//! via c/shim_cgats.c.
use lcms_core::cgats::numeric::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;
use std::ffi::{c_char, CString};

extern "C" {
    fn ref_xpow10(n: i32) -> f64;
    fn ref_ParseFloatNumber(b: *const c_char) -> f64;
    fn ref_ReadReal(src: *const c_char, inum: i32, consumed: *mut i32, last_ch: *mut i32) -> f64;
}

struct Cur<'a> {
    b: &'a [u8],
    p: usize,
    ch: i32,
}
impl<'a> Cur<'a> {
    /// Emulates NextCh on a memory source: first char already loaded.
    fn new(b: &'a [u8]) -> Self {
        let mut c = Cur { b, p: 0, ch: 0 };
        c.next_ch();
        c
    }
}
impl CharCursor for Cur<'_> {
    fn ch(&self) -> i32 {
        self.ch
    }
    fn next_ch(&mut self) {
        self.ch = self.b.get(self.p).copied().unwrap_or(0) as i32;
        if self.ch != 0 {
            self.p += 1;
        }
    }
}

fn check_parse(s: &str) {
    let cs = CString::new(s).unwrap();
    let c = unsafe { ref_ParseFloatNumber(cs.as_ptr()) };
    let r = parse_float_str(s);
    assert_eq!(r.to_bits(), c.to_bits(), "ParseFloatNumber({s:?}): rust {r:?} c {c:?}");
}

fn check_read_real(s: &str, inum: i32) {
    let cs = CString::new(s).unwrap();
    let (mut consumed, mut last) = (0i32, 0i32);
    let c = unsafe { ref_ReadReal(cs.as_ptr(), inum, &mut consumed, &mut last) };
    let mut cur = Cur::new(s.as_bytes());
    let r = read_real(&mut cur, inum);
    assert_eq!(r.to_bits(), c.to_bits(), "ReadReal({s:?},{inum}): rust {r:?} c {c:?}");
    assert_eq!(cur.p as i32, consumed, "consumed {s:?}");
    assert_eq!(cur.ch, last, "last ch {s:?}");
}

#[test]
fn xpow10_range() {
    for n in -400..=400 {
        assert_eq!(xpow10(n).to_bits(), unsafe { ref_xpow10(n) }.to_bits(), "n={n}");
    }
    for n in [i32::MAX, i32::MIN, 1_000_000, -1_000_000] {
        assert_eq!(xpow10(n).to_bits(), unsafe { ref_xpow10(n) }.to_bits(), "n={n}");
    }
}

#[test]
fn parse_float_fixed_cases() {
    for s in [
        "",
        "0",
        "-0",
        "+0",
        "1",
        "-1",
        "+1.5",
        ".5",
        "-.5",
        "5.",
        "1e5",
        "1E5",
        "1e+5",
        "1e-5",
        "1e",
        "1e+",
        "1e-",
        "34.00E+20",
        "0.1",
        "0.2",
        "0.3",
        "123456789012345678901234567890",
        "0.000000000000000000000001",
        "1e400",
        "1e-400",
        "1e2147483647",
        "1e99999999999",
        "-1e-99999999999",
        "abc",
        "12abc",
        "1.2.3",
        "1e5e5",
        "--1",
        "+-1",
        " 1",
        "3.14159265358979323846",
        "100000000000000000000.00000000000000000001",
        "2147483647",
        "2147483648",
        "9.99999999999999999e22",
        "1e22",
        "1e23",
    ] {
        check_parse(s);
    }
}

#[test]
fn read_real_fixed_cases() {
    for (s, i) in [
        ("", 0),
        (".5", 0),
        (".5", 12),
        ("5", 1),
        ("34.00E+20", 12),
        ("e5", 3),
        ("E-3", 7),
        ("1e+", 2),
        ("0.1,", 0),
        ("12 34", 5),
        ("1.2.3", 0),
        ("00001e0010", 0),
        ("e99999999999", 1),
        ("e2147483646", 1),
        ("e-2147483647", 1),
        ("e2147483647", 1),
        ("e214748364", 1),
        (".0000000000000000001", 0),
        ("999999999999999999999.9", 0),
    ] {
        check_read_real(s, i);
    }
}

fn numeric_string() -> impl Strategy<Value = String> {
    // mostly well-formed decimal text, with some junk
    (
        prop::option::of(prop::sample::select(vec!["-", "+"])),
        "[0-9]{0,22}",
        prop::option::of("[0-9]{0,22}"),
        prop::option::of((
            prop::sample::select(vec!["e", "E"]),
            prop::option::of(prop::sample::select(vec!["-", "+"])),
            "[0-9]{0,4}",
        )),
        prop::sample::select(vec!["", "x", " 5", ",1"]),
    )
        .prop_map(|(sg, ip, fp, ex, tail)| {
            let mut s = String::new();
            if let Some(sg) = sg {
                s += sg;
            }
            s += &ip;
            if let Some(f) = fp {
                s += ".";
                s += &f;
            }
            if let Some((e, sg, d)) = ex {
                s += e;
                if let Some(sg) = sg {
                    s += sg;
                }
                s += &d;
            }
            s += tail;
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_parse(s in numeric_string()) {
        check_parse(&s);
    }
    #[test]
    fn p_read_real(s in numeric_string(), inum in 0i32..1_000_000) {
        // ReadReal continues after an integer prefix: skip any sign
        let t = s.trim_start_matches(['-', '+']);
        check_read_real(t, inum);
    }
    #[test]
    fn p_parse_bytes(b in prop::collection::vec(prop_oneof![Just(b'1'), Just(b'.'), Just(b'e'), Just(b'-'), Just(b'+'), (1u8..0x80)], 0..30)) {
        let cs = CString::new(b.clone()).unwrap();
        let c = unsafe { ref_ParseFloatNumber(cs.as_ptr()) };
        prop_assert_eq!(parse_float_number(Some(&b)).to_bits(), c.to_bits(), "{:?}", b);
    }
}
