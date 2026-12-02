//! Differential tests: lcms_core::cfmt vs the host C library's snprintf (%g %.Ng %e %f %E %G %F, flags, width, and
//! %d %u %x %X %o %c). Non-finite values are compared separately and only REPORTED (glibc vs macOS libc differ;
//! lcms-core follows glibc: `nan`/`-nan`/`inf`).
//! Known platform difference handled here (see `norm`): some libcs keep a trailing zero in exact `%g` ties.
use lcms_core::cfmt::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;
use std::ffi::{c_char, c_int, CString};

extern "C" {
    fn snprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ...) -> c_int;
}

fn c_fmt_f64(fmt: &str, v: f64) -> String {
    let f = CString::new(fmt).unwrap();
    let mut buf = vec![0u8; 4096];
    let n = unsafe { snprintf(buf.as_mut_ptr() as *mut c_char, buf.len(), f.as_ptr(), v) };
    assert!(n >= 0 && (n as usize) < buf.len(), "fmt {fmt} v {v:?}: n={n}");
    String::from_utf8(buf[..n as usize].to_vec()).unwrap()
}
fn c_fmt_i32(fmt: &str, v: i32) -> String {
    let f = CString::new(fmt).unwrap();
    let mut buf = vec![0u8; 4096];
    let n = unsafe { snprintf(buf.as_mut_ptr() as *mut c_char, buf.len(), f.as_ptr(), v as c_int) };
    String::from_utf8_lossy(&buf[..n as usize]).into_owned()
}

fn spec_string(sp: &Spec) -> String {
    let mut s = String::from("%");
    if sp.left {
        s.push('-');
    }
    if sp.plus {
        s.push('+');
    }
    if sp.space {
        s.push(' ');
    }
    if sp.alt {
        s.push('#');
    }
    if sp.zero {
        s.push('0');
    }
    if sp.width > 0 {
        s += &sp.width.to_string();
    }
    if let Some(p) = sp.prec {
        s += &format!(".{p}");
    }
    s.push(sp.conv as char);
    s
}

/// Tolerated host-libc difference: on macOS libc, an EXACT decimal tie in `%g` keeps the trailing zero
/// (`%.9g` of 1357015905.0 gives `1.35701590e+09`, glibc and lcms-core give `1.3570159e+09`). Applied only to
/// non-`#` g/G conversions and only after the raw strings differ: padding and trailing mantissa zeros are
/// stripped on both sides, everything else (digits, sign, exponent) must still be identical.
fn equiv(r: &str, c: &str, conv: u8, alt: bool) -> bool {
    if r == c {
        return true;
    }
    if !matches!(conv, b'g' | b'G') || alt {
        return false;
    }
    fn strip(s: &str) -> String {
        let t: String = s.chars().filter(|&ch| ch != ' ').collect();
        let (sign, body) = match t.strip_prefix(['-', '+']) {
            Some(b) => (&t[..1], b),
            None => ("", t.as_str()),
        };
        let body = body.trim_start_matches('0');
        let body = if body.starts_with('.') || body.is_empty() || body.starts_with(['e', 'E']) {
            format!("0{body}")
        } else {
            body.to_string()
        };
        let (mant, exp) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], &body[i..]),
            None => (body.as_str(), ""),
        };
        let mant = if mant.contains('.') { mant.trim_end_matches('0').trim_end_matches('.') } else { mant };
        format!("{sign}{mant}{exp}")
    }
    strip(r) == strip(c)
}

fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits).prop_filter("finite", |v| v.is_finite()),
        (-1.0e6f64..1.0e6),
        (-1.0f64..1.0),
        (any::<i32>(), -40i32..40).prop_map(|(m, e)| m as f64 * 10f64.powi(e)),
        (any::<i32>(), 0u32..40).prop_map(|(m, e)| m as f64 / (1u64 << e) as f64),
        (any::<i32>(), 0u32..8).prop_map(|(m, d)| m as f64 / 10f64.powi(d as i32)),
        prop::sample::select(vec![
            0.0,
            -0.0,
            0.5,
            1.5,
            2.5,
            0.05,
            0.15,
            0.25,
            0.35,
            9.5,
            99.5,
            999999.5,
            9999995.0,
            1e-5,
            9.9999995e-5,
            1e15,
            1e16,
            1e17,
            123456789.0,
            0.1 + 0.2
        ]),
    ]
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0usize..30,
        prop::option::of(0usize..22),
        prop::sample::select(vec![b'g', b'g', b'g', b'e', b'f', b'E', b'G', b'F']),
    )
        .prop_map(|(left, plus, space, alt, zero, width, prec, conv)| Spec {
            left,
            plus,
            space,
            alt,
            zero,
            width,
            prec,
            conv,
        })
}

/// glibc (seen on 2.41) gets `%#g`/`%#G` wrong when rounding carries into a new exponent and the result switches
/// to e-style: `printf("%#g", 999999.5)` gives `1.e+06` instead of the C-standard `1.00000e+06` (macOS libc and
/// lcms-core both print the latter; `%#.3g` is unaffected). Accept exactly that shape: glibc's text is "1." followed
/// directly by the exponent, and both agree once width padding and the zeros after "1." are removed.
/// See port/DIVERGENCES.md (core-cfmt).
fn glibc_alt_g_carry_bug(sp: &Spec, rust: &str, c: &str) -> bool {
    if !cfg!(target_env = "gnu") || !sp.alt || !matches!(sp.conv, b'g' | b'G') {
        return false;
    }
    let e = if sp.conv == b'g' { "1.e" } else { "1.E" };
    // Drop width padding (spaces, or zeros between the sign and the leading "1") and the zeros after "1.".
    let norm = |s: &str| -> String {
        let t = s.trim();
        let (sign, body) = t.split_at(t.find(|ch: char| ch.is_ascii_digit()).unwrap_or(0));
        let body = body.trim_start_matches('0');
        let body = match body.strip_prefix("1.") {
            Some(rest) => format!("1.{}", rest.trim_start_matches('0')),
            None => body.to_string(),
        };
        format!("{sign}{body}")
    };
    c.contains(e) && norm(rust) == norm(c)
}

fn check(sp: &Spec, v: f64) -> Result<(), String> {
    let fmt = spec_string(sp);
    let c = c_fmt_f64(&fmt, v);
    let r = format_f64(sp, v);
    if equiv(&r, &c, sp.conv, sp.alt) || glibc_alt_g_carry_bug(sp, &r, &c) {
        Ok(())
    } else {
        Err(format!("fmt {fmt} v {v:?} ({:#x}): rust {r:?} c {c:?}", v.to_bits()))
    }
}

#[test]
fn default_and_common_formats_random() {
    // the formats lcms actually uses: %g, %.10g, %.17g, %f, %e, %.Nf
    let mut seed = 0x9e3779b97f4a7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let fmts = [
        "%g", "%.10g", "%.17g", "%f", "%e", "%.4f", "%.6g", "%.15g", "%.0f", "%.1e", "%10.4f", "%-12.5g|",
        "%+.3g",
    ];
    let mut bad = Vec::new();
    for i in 0..200_000u32 {
        let v = match i % 4 {
            0 => f64::from_bits(next()),
            1 => (next() as i64 as f64) / 1e6,
            2 => (next() >> 11) as f64 / (1u64 << 40) as f64,
            _ => (next() as u32 as f64) / 1000.0,
        };
        if !v.is_finite() {
            continue;
        }
        let fmt = fmts[(next() % fmts.len() as u64) as usize];
        let df = DblFormat::parse(fmt).unwrap();
        let c = c_fmt_f64(fmt, v);
        let r = String::from_utf8(df.format(v, 4096)).unwrap();
        if !equiv(&r, &c, b'g', false) {
            bad.push(format!("{fmt} {v:?}: rust {r:?} c {c:?}"));
        }
    }
    assert!(bad.is_empty(), "{} mismatches, first: {:?}", bad.len(), &bad[..bad.len().min(5)]);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_float_conversions(sp in any_spec(), v in any_f64()) {
        if let Err(e) = check(&sp, v) { prop_assert!(false, "{}", e); }
    }
    #[test]
    fn p_fmt_g(prec in 0usize..25, v in any_f64()) {
        let c = c_fmt_f64(&format!("%.{prec}g"), v);
        let r = fmt_g(v, prec);
        prop_assert!(equiv(&r, &c, b'g', false), "%.{}g {:?}: rust {:?} c {:?}", prec, v, r, c);
    }
    #[test]
    fn p_int_conversions(v in any::<i32>(), left in any::<bool>(), plus in any::<bool>(), space in any::<bool>(), alt in any::<bool>(), zero in any::<bool>(), width in 0usize..20, prec in prop::option::of(0usize..14), conv in prop::sample::select(vec![b'd', b'i', b'u', b'x', b'X', b'o'])) {
        let sp = Spec { left, plus, space, alt, zero, width, prec, conv };
        let fmt = spec_string(&sp);
        let c = c_fmt_i32(&fmt, v);
        let r = if matches!(conv, b'd' | b'i') { format_i32(&sp, v) } else { format_u32(&sp, v as u32) };
        // `+`/space are ignored by C for unsigned conversions; `#` on %d is undefined-ish: compare only defined combos
        if matches!(conv, b'd' | b'i') && alt { return Ok(()); }
        if !matches!(conv, b'd' | b'i') && (plus || space) { return Ok(()); }
        prop_assert_eq!(r, c, "fmt {}", fmt);
    }
    #[test]
    fn p_char(v in 1u8..=255, left in any::<bool>(), width in 0usize..12) {
        let sp = Spec { left, plus: false, space: false, alt: false, zero: false, width, prec: None, conv: b'c' };
        let fmt = spec_string(&sp);
        let f = CString::new(fmt).unwrap();
        let mut buf = vec![0u8; 64];
        let n = unsafe { snprintf(buf.as_mut_ptr() as *mut c_char, 64, f.as_ptr(), v as c_int) } as usize;
        prop_assert_eq!(format_char(&sp, v), buf[..n].to_vec());
    }
}

/// Non-finite values: reported, never failing (glibc: `nan`, `-nan`, `inf`; macOS: `nan`, `nan`, `inf`).
#[test]
fn non_finite_platform_differences_are_reported() {
    let vals = [f64::NAN, -f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
    let mut diffs = Vec::new();
    for fmt in ["%g", "%.10g", "%f", "%e", "%G", "%+g", "%10g", "%-10g|", "%010g"] {
        let df = DblFormat::parse(fmt).unwrap();
        for v in vals {
            let c = c_fmt_f64(fmt, v);
            let r = String::from_utf8(df.format(v, 4096)).unwrap();
            if r != c {
                diffs.push(format!("{fmt} {v:?}: rust {r:?} libc {c:?}"));
            }
        }
    }
    // infinities must always agree; only NaN sign handling may legitimately differ
    for d in &diffs {
        assert!(d.contains("NaN") || d.contains("nan"), "non-NaN non-finite difference: {d}");
    }
    eprintln!("non-finite differences vs host libc (documented, not failures): {diffs:#?}");
}
