//! PostScript writer primitives and the static emitters of `cmsps2.c` (unit `ps2-writer-static`).
//!
//! C keeps the output column in the process global `_cmsPSActualColumn`. Here it is the `column` field of
//! [`PsWriter`]. C only reads the column after a major block has reset it (the sampler in `ps2-gamma-clut`
//! calls [`PsWriter::reset_column`] at each block start), so a fresh writer starting at 0 gives the same bytes.
//!
//! Output goes through [`IoHandler`], which supplies the NULL and memory sink behaviour (C `cmsIOHANDLER`).
//! Every chunk follows `_cmsIOPrintf` (cmsplugin.c): a chunk of 2047 bytes or more is dropped, and each `,`
//! becomes `.`. The comma rule covers every chunk, including colour names and descriptions, as in C.
//!
//! Number formatting uses `cfmt` (exact `printf` digits). `ctime` is replaced by [`ctime_text`], and the
//! caller supplies the time, so there is no clock here (D13).
//!
//! Emitters that need a tone curve (`Emit1Gamma`, `EmitNGamma`, owned by `ps2-gamma-clut`) are not called
//! from here. `emit_cie_based_a` and `emit_cie_based_abc` take the decode text as a closure. This keeps the
//! unit graph acyclic, because the gamma emitter itself calls [`emit_range_check`] from this module.

use crate::cfmt::{fmt_g, format_f64, Spec};
use crate::io::IoHandler;
use crate::math::floor;
use crate::named::Mlu;
use crate::sig::{
    INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC, INTENT_SATURATION,
};
use crate::types::{CieXyz, DateTime, D50_XYZ, MAX_CHANNELS};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// C: `MAXPSCOLS` (src/cmsps2.c). A hex line is broken when the column passes this value.
pub const MAXPSCOLS: i32 = 60;

/// C: `_cmsIOPrintf` drops a formatted chunk of this many bytes or more.
pub const PRINTF_LIMIT: usize = 2047;

/// C: `RemoveCR` copies at most 2047 bytes (`strncpy(Buffer, txt, 2047)`).
const REMOVE_CR_MAX: usize = 2047;

/// Writer state: the sink, plus the column counter that C keeps in the global `_cmsPSActualColumn`.
pub struct PsWriter<'a> {
    io: &'a mut dyn IoHandler,
    column: i32,
}

impl<'a> PsWriter<'a> {
    /// A writer over `io` with the column at 0.
    pub fn new(io: &'a mut dyn IoHandler) -> Self {
        PsWriter { io, column: 0 }
    }

    /// Current column (C: `_cmsPSActualColumn`).
    pub fn column(&self) -> i32 {
        self.column
    }

    /// C: `_cmsPSActualColumn = 0`. The CLUT sampler calls this at the start of each major block.
    pub fn reset_column(&mut self) {
        self.column = 0;
    }

    /// C: `_cmsIOPrintf`. The caller passes the already formatted text.
    ///
    /// Returns `false` when the chunk is dropped (2047 bytes or more) or the handler refuses the write. C
    /// callers of `_cmsIOPrintf` in this file ignore the result, so the emitters do too.
    pub fn printf(&mut self, text: impl AsRef<[u8]>) -> bool {
        let text = text.as_ref();
        if text.len() >= PRINTF_LIMIT {
            return false;
        }
        let res = if text.contains(&b',') {
            let fixed: Vec<u8> = text.iter().map(|&c| if c == b',' { b'.' } else { c }).collect();
            self.io.write(&fixed)
        } else {
            self.io.write(text)
        };
        res.is_ok()
    }

    /// C: `WriteByte`. Writes `%02x`, adds 2 to the column, and breaks the line once the column exceeds
    /// [`MAXPSCOLS`]. The break is written after the byte, so a line can end right before a closing `>`.
    pub fn write_byte(&mut self, b: u8) {
        self.printf(format!("{:02x}", b));
        self.column += 2;
        if self.column > MAXPSCOLS {
            self.printf(b"\n");
            self.column = 0;
        }
    }
}

/// C: `Word2Byte`. `floor(w / 257.0 + 0.5)`, computed in f64 as in C.
#[inline]
pub fn word2byte(w: u16) -> u8 {
    floor((w as f64) / 257.0 + 0.5) as u8
}

/// C: `RemoveCR` (src/cmsps2.c). Copies at most 2047 bytes, stops at the first NUL, and turns `\n` and `\r`
/// into spaces. Returns the copy. The C static buffer is not needed.
pub fn remove_cr(txt: &[u8]) -> Vec<u8> {
    let n = txt.iter().position(|&c| c == 0).unwrap_or(txt.len()).min(REMOVE_CR_MAX);
    txt[..n].iter().map(|&c| if c == b'\n' || c == b'\r' { b' ' } else { c }).collect()
}

/// C: `EmitPSEscaped`. Writes the body of a PostScript string literal. `\`, `(` and `)` get a backslash.
/// Bytes below 0x20 and from 0x7F up become `\ooo`. Stops at the first NUL. The caller writes the parentheses.
pub fn emit_ps_escaped(w: &mut PsWriter<'_>, txt: &[u8]) {
    for &c in txt.iter().take_while(|&&c| c != 0) {
        if c == b'\\' || c == b'(' || c == b')' {
            w.printf([b'\\', c]);
        } else if c < 0x20 || c >= 0x7F {
            w.printf(format!("\\{:03o}", c));
        } else {
            w.printf([c]);
        }
    }
}

/// C: `cmsMLUgetASCII(mlu, cmsNoLanguage, cmsNoCountry, buf, 255)` with `buf` zeroed first, as `EmitHeader`
/// does. `None` (tag absent) gives an empty string. The result is at most 254 bytes and stops at a NUL.
pub fn header_ascii(mlu: Option<&Mlu>) -> Vec<u8> {
    let Some(mlu) = mlu else { return Vec::new() };
    let mut buf = [0u8; 255];
    if mlu.get_ascii(&[], &[], Some(&mut buf[..])) == 0 {
        return Vec::new();
    }
    buf.iter().take_while(|&&c| c != 0).copied().collect()
}

/// Weekday index (0 = Sunday) of a proleptic Gregorian date. Sakamoto's method, with Euclidean division so
/// that years before 1 stay correct.
fn weekday(y: i64, m: i64, d: i64) -> usize {
    const T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + T[(m - 1) as usize] + d).rem_euclid(7)
        as usize
}

/// The text `ctime` gives for `t`, without the trailing newline: `"Mon Nov 30 12:34:56 2026"`. C prints
/// `ctime(&timer)` in local time, so the caller passes the time it wants shown. Month or weekday names that
/// are out of range print as `???`, as in glibc.
pub fn ctime_text(t: &DateTime) -> String {
    const WDAY: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MON: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = (i64::from(t.year), i64::from(t.month), i64::from(t.day));
    let valid = (1..=12).contains(&m);
    let wd = if valid { WDAY[weekday(y, m, d)] } else { "???" };
    let mon = if valid { MON[(m - 1) as usize] } else { "???" };
    format!("{} {}{:>3} {:02}:{:02}:{:02} {}", wd, mon, t.day, t.hours, t.minutes, t.seconds, t.year)
}

/// C: `EmitHeader`. Writes the `%!PS-Adobe-3.0` banner with the title, source description, copyright and
/// creation time.
///
/// `desc_ascii` and `copyright_ascii` are the ASCII texts from [`header_ascii`]. `RemoveCR` is applied here.
/// C reads them from the profile's description and copyright tags; this function takes them as data.
pub fn emit_header(
    w: &mut PsWriter<'_>,
    title: &str,
    desc_ascii: &[u8],
    copyright_ascii: &[u8],
    created: &DateTime,
) {
    w.printf(b"%!PS-Adobe-3.0\n");
    w.printf(b"%\n");
    w.printf(format!("% {}\n", title));
    let mut line = Vec::from(&b"% Source: "[..]);
    line.extend(remove_cr(desc_ascii));
    line.push(b'\n');
    w.printf(line);
    let mut line = Vec::from(&b"%         "[..]);
    line.extend(remove_cr(copyright_ascii));
    line.push(b'\n');
    w.printf(line);
    // C: ctime() ends with a newline, which is printed here
    w.printf(format!("% Created: {}\n", ctime_text(created)));
    w.printf(b"%\n");
    w.printf(b"%%BeginResource\n");
}

/// C: `EmitWhiteBlackD50`. `/BlackPoint` with the given point, then `/WhitePoint` with D50, both `%f`.
pub fn emit_white_black_d50(w: &mut PsWriter<'_>, black_point: &CieXyz) {
    let f = |v: f64| format_f64(&Spec::with_prec(6, b'f'), v);
    w.printf(format!("/BlackPoint [{} {} {}]\n", f(black_point.X), f(black_point.Y), f(black_point.Z)));
    w.printf(format!("/WhitePoint [{} {} {}]\n", f(D50_XYZ.X), f(D50_XYZ.Y), f(D50_XYZ.Z)));
}

/// C: `EmitRangeCheck`. Clamps the value on the stack to 0..1.
pub fn emit_range_check(w: &mut PsWriter<'_>) {
    w.printf(
        "dup 0.0 lt { pop 0.0 } if \
         dup 1.0 gt { pop 1.0 } if ",
    );
}

/// C: `EmitIntent`. `/RenderingIntent (name)`. Unknown values print `Undefined`.
pub fn emit_intent(w: &mut PsWriter<'_>, rendering_intent: u32) {
    let name = match rendering_intent {
        INTENT_PERCEPTUAL => "Perceptual",
        INTENT_RELATIVE_COLORIMETRIC => "RelativeColorimetric",
        INTENT_ABSOLUTE_COLORIMETRIC => "AbsoluteColorimetric",
        INTENT_SATURATION => "Saturation",
        _ => "Undefined",
    };
    w.printf(format!("/RenderingIntent ({})\n", name));
}

/// C: `EmitLab2XYZ`. Fixed PostScript block that converts Lab to XYZ.
pub fn emit_lab2xyz(w: &mut PsWriter<'_>) {
    w.printf(b"/RangeABC [ 0 1 0 1 0 1]\n");
    w.printf(b"/DecodeABC [\n");
    w.printf(b"{100 mul  16 add 116 div } bind\n");
    w.printf(b"{255 mul 128 sub 500 div } bind\n");
    w.printf(b"{255 mul 128 sub 200 div } bind\n");
    w.printf(b"]\n");
    w.printf(b"/MatrixABC [ 1 1 1 1 0 0 0 0 -1]\n");
    w.printf(b"/RangeLMN [ -0.236 1.254 0 1 -0.635 1.640 ]\n");
    w.printf(b"/DecodeLMN [\n");
    w.printf(
        b"{dup 6 29 div ge {dup dup mul mul} {4 29 div sub 108 841 div mul} ifelse 0.964200 mul} bind\n",
    );
    w.printf(b"{dup 6 29 div ge {dup dup mul mul} {4 29 div sub 108 841 div mul} ifelse } bind\n");
    w.printf(
        b"{dup 6 29 div ge {dup dup mul mul} {4 29 div sub 108 841 div mul} ifelse 0.824900 mul} bind\n",
    );
    w.printf(b"]\n");
}

/// C: `EmitXYZ2Lab`. Fixed PostScript block that converts XYZ to Lab. `EncodeABC` divides by 256, not 255,
/// as the C code does.
pub fn emit_xyz2lab(w: &mut PsWriter<'_>) {
    w.printf(b"/RangeLMN [ -0.635 2.0 0 2 -0.635 2.0 ]\n");
    w.printf(b"/EncodeLMN [\n");
    w.printf(b"{ 0.964200  div dup 0.008856 le {7.787 mul 16 116 div add}{1 3 div exp} ifelse } bind\n");
    w.printf(b"{ 1.000000  div dup 0.008856 le {7.787 mul 16 116 div add}{1 3 div exp} ifelse } bind\n");
    w.printf(b"{ 0.824900  div dup 0.008856 le {7.787 mul 16 116 div add}{1 3 div exp} ifelse } bind\n");
    w.printf(b"]\n");
    w.printf(b"/MatrixABC [ 0 1 0 1 -1 1 0 0 -1 ]\n");
    w.printf(b"/EncodeABC [\n");
    w.printf(b"{ 116 mul  16 sub 100 div  } bind\n");
    w.printf(b"{ 500 mul 128 add 256 div  } bind\n");
    w.printf(b"{ 200 mul 128 add 256 div  } bind\n");
    w.printf(b"]\n");
}

/// C: `EmitPQRStage`. Writes the `MatrixPQR`, `RangePQR` and `TransformPQR` block of a CRD.
///
/// `absolute_white` is `Some(media white point)` for the absolute colorimetric intent (C `lIsAbsolute`). The
/// caller reads that point, which C gets from `_cmsReadMediaWhitePoint`. `None` gives the Bradford cone
/// space, with black point compensation when `do_bpc` is set.
pub fn emit_pqr_stage(w: &mut PsWriter<'_>, do_bpc: bool, absolute_white: Option<&CieXyz>) {
    if let Some(white) = absolute_white {
        w.printf(b"/MatrixPQR [1 0 0 0 1 0 0 0 1 ]\n");
        w.printf(b"/RangePQR [ -0.5 2 -0.5 2 -0.5 2 ]\n");
        w.printf(format!(
            "% Absolute colorimetric -- encode to relative to maximize LUT usage\n\
             /TransformPQR [\n\
             {{0.9642 mul {} div exch pop exch pop exch pop exch pop}} bind\n\
             {{1.0000 mul {} div exch pop exch pop exch pop exch pop}} bind\n\
             {{0.8249 mul {} div exch pop exch pop exch pop exch pop}} bind\n]\n",
            fmt_g(white.X, 6),
            fmt_g(white.Y, 6),
            fmt_g(white.Z, 6),
        ));
        return;
    }

    w.printf(
        "% Bradford Cone Space\n\
         /MatrixPQR [0.8951 -0.7502 0.0389 0.2664 1.7135 -0.0685 -0.1614 0.0367 1.0296 ] \n",
    );
    w.printf("/RangePQR [ -0.5 2 -0.5 2 -0.5 2 ]\n");

    if !do_bpc {
        w.printf(
            "% VonKries-like transform in Bradford Cone Space\n\
             /TransformPQR [\n\
             {exch pop exch 3 get mul exch pop exch 3 get div} bind\n\
             {exch pop exch 4 get mul exch pop exch 4 get div} bind\n\
             {exch pop exch 5 get mul exch pop exch 5 get div} bind\n]\n",
        );
    } else {
        w.printf("% VonKries-like transform in Bradford Cone Space plus BPC\n/TransformPQR [\n");
        w.printf(
            "{4 index 3 get div 2 index 3 get mul \
             2 index 3 get 2 index 3 get sub mul \
             2 index 3 get 4 index 3 get 3 index 3 get sub mul sub \
             3 index 3 get 3 index 3 get exch sub div \
             exch pop exch pop exch pop exch pop } bind\n",
        );
        w.printf(
            "{4 index 4 get div 2 index 4 get mul \
             2 index 4 get 2 index 4 get sub mul \
             2 index 4 get 4 index 4 get 3 index 4 get sub mul sub \
             3 index 4 get 3 index 4 get exch sub div \
             exch pop exch pop exch pop exch pop } bind\n",
        );
        w.printf(
            "{4 index 5 get div 2 index 5 get mul \
             2 index 5 get 2 index 5 get sub mul \
             2 index 5 get 4 index 5 get 3 index 5 get sub mul sub \
             3 index 5 get 3 index 5 get exch sub div \
             exch pop exch pop exch pop exch pop } bind\n]\n",
        );
    }
}

/// C: `BuildColorantList`. Joins up to 16 values as `%.3f` of `out[j] / 65535.0`, separated by one space.
/// C clamps `nColorant` to `cmsMAXCHANNELS`. This version also clamps to `out.len()`, which C would read
/// past (UB), and callers never pass fewer values.
// DIVERGENCE(ps2-writer-static): C reads past `Out` when `nColorant` exceeds the array (UB). Rust stops at
// `out.len()` instead. Not reachable from the C callers.
pub fn build_colorant_list(out: &[u16], n_colorant: u32) -> String {
    let n = (n_colorant.min(MAX_CHANNELS as u32) as usize).min(out.len());
    let spec = Spec::with_prec(3, b'f');
    let mut s = String::new();
    for j in 0..n {
        s += &format_f64(&spec, f64::from(out[j]) / 65535.0);
        if j + 1 < n {
            s.push(' ');
        }
    }
    s
}

/// C: `EmitCIEBasedA`. The gray CSA. `decode` writes the `/DecodeA` procedure (C `Emit1Gamma`), with no
/// leading or trailing whitespace of its own.
pub fn emit_cie_based_a(w: &mut PsWriter<'_>, decode: impl FnOnce(&mut PsWriter<'_>), black_point: &CieXyz) {
    w.printf(b"[ /CIEBasedA\n");
    w.printf(b"  <<\n");
    w.printf(b"/DecodeA ");
    decode(w);
    w.printf(b" \n");
    w.printf(b"/MatrixA [ 0.9642 1.0000 0.8249 ]\n");
    w.printf(b"/RangeLMN [ 0.0 0.9642 0.0 1.0000 0.0 0.8249 ]\n");
    emit_white_black_d50(w, black_point);
    emit_intent(w, INTENT_PERCEPTUAL);
    w.printf(b">>\n");
    w.printf(b"]\n");
}

/// C: `EmitCIEBasedABC`. The RGB matrix-shaper CSA. `matrix` is row-major. It is printed transposed, as C
/// does: for each `i`, the values `m[i]`, `m[i+3]`, `m[i+6]` at `%.6f`. `decode` writes the three
/// `/DecodeABC` procedures (C `EmitNGamma`).
pub fn emit_cie_based_abc(
    w: &mut PsWriter<'_>,
    matrix: &[f64; 9],
    decode: impl FnOnce(&mut PsWriter<'_>),
    black_point: &CieXyz,
) {
    let spec = Spec::with_prec(6, b'f');
    w.printf(b"[ /CIEBasedABC\n");
    w.printf(b"<<\n");
    w.printf(b"/DecodeABC [ ");
    decode(w);
    w.printf(b"]\n");
    w.printf(b"/MatrixABC [ ");
    for i in 0..3 {
        let line = format!(
            "{} {} {} ",
            format_f64(&spec, matrix[i]),
            format_f64(&spec, matrix[i + 3]),
            format_f64(&spec, matrix[i + 6]),
        );
        w.printf(line);
    }
    w.printf(b"]\n");
    w.printf(b"/RangeLMN [ 0.0 0.9642 0.0 1.0000 0.0 0.8249 ]\n");
    emit_white_black_d50(w, black_point);
    emit_intent(w, INTENT_PERCEPTUAL);
    w.printf(b">>\n");
    w.printf(b"]\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;
    use crate::types::CieXyz;

    /// Runs `f` on a writer over a 64 KiB memory block and returns the text written.
    fn render(f: impl FnOnce(&mut PsWriter<'_>)) -> alloc::string::String {
        let mut io = MemIo::open_write(1 << 16).unwrap();
        {
            let mut w = PsWriter::new(&mut io);
            f(&mut w);
        }
        let used = io.used_space() as usize;
        alloc::string::String::from_utf8(io.into_data()[..used].to_vec()).unwrap()
    }

    #[test]
    fn word2byte_hand_values() {
        assert_eq!(word2byte(0), 0);
        assert_eq!(word2byte(128), 0); // 128/257 + 0.5 = 0.998
        assert_eq!(word2byte(129), 1); // 129/257 + 0.5 = 1.0019
        assert_eq!(word2byte(256), 1);
        assert_eq!(word2byte(386), 2);
        assert_eq!(word2byte(0xFFFF), 255);
    }

    #[test]
    fn write_byte_breaks_after_31_bytes() {
        // Column 2k after k bytes. It passes 60 at the 31st byte, so the break follows that byte.
        let text = render(|w| {
            for _ in 0..31 {
                w.write_byte(0xAB);
            }
            assert_eq!(w.column(), 0);
            w.write_byte(0x01);
            assert_eq!(w.column(), 2);
        });
        let line = "ab".repeat(31);
        assert_eq!(text, alloc::format!("{line}\n01"));
    }

    #[test]
    fn write_byte_30_bytes_no_break() {
        let text = render(|w| {
            for _ in 0..30 {
                w.write_byte(0);
            }
            assert_eq!(w.column(), 60);
        });
        assert_eq!(text, "00".repeat(30));
    }

    #[test]
    fn printf_maps_commas_and_drops_long_chunks() {
        let text = render(|w| {
            assert!(w.printf("a,b"));
            assert!(!w.printf(alloc::vec![b'x'; PRINTF_LIMIT]));
            assert!(w.printf(alloc::vec![b'y'; PRINTF_LIMIT - 1]));
        });
        assert!(text.starts_with("a.b"));
        assert_eq!(text.len(), 3 + PRINTF_LIMIT - 1);
    }

    #[test]
    fn ps_escape_rules() {
        let text = render(|w| emit_ps_escaped(w, b"a(b)c\\d\n\x7f,\x01"));
        assert_eq!(text, "a\\(b\\)c\\\\d\\012\\177.\\001");
        // NUL ends the string.
        let text = render(|w| emit_ps_escaped(w, b"ab\0cd"));
        assert_eq!(text, "ab");
    }

    #[test]
    fn remove_cr_replaces_and_truncates() {
        assert_eq!(remove_cr(b"a\nb\rc"), b"a b c".to_vec());
        assert_eq!(remove_cr(b"ab\0cd\n"), b"ab".to_vec());
        assert_eq!(remove_cr(&alloc::vec![b'q'; 3000]).len(), REMOVE_CR_MAX);
    }

    #[test]
    fn ctime_text_format() {
        let t = DateTime { year: 2026, month: 11, day: 30, hours: 12, minutes: 34, seconds: 56 };
        assert_eq!(ctime_text(&t), "Mon Nov 30 12:34:56 2026");
        // Single-digit day is padded with a space, not a zero.
        let t = DateTime { year: 2026, month: 3, day: 5, hours: 0, minutes: 0, seconds: 1 };
        assert_eq!(ctime_text(&t), "Thu Mar  5 00:00:01 2026");
        let t = DateTime { year: 2026, month: 13, day: 1, hours: 0, minutes: 0, seconds: 0 };
        assert_eq!(ctime_text(&t), "??? ???  1 00:00:00 2026");
    }

    #[test]
    fn colorant_list_format() {
        assert_eq!(build_colorant_list(&[0, 32767, 65535], 3), "0.000 0.500 1.000");
        assert_eq!(build_colorant_list(&[65535; 20], 20).matches(' ').count(), 15);
        assert_eq!(build_colorant_list(&[1, 2], 0), "");
    }

    #[test]
    fn intent_names() {
        assert_eq!(render(|w| emit_intent(w, 0)), "/RenderingIntent (Perceptual)\n");
        assert_eq!(render(|w| emit_intent(w, 1)), "/RenderingIntent (RelativeColorimetric)\n");
        assert_eq!(render(|w| emit_intent(w, 3)), "/RenderingIntent (AbsoluteColorimetric)\n");
        assert_eq!(render(|w| emit_intent(w, 2)), "/RenderingIntent (Saturation)\n");
        assert_eq!(render(|w| emit_intent(w, 9)), "/RenderingIntent (Undefined)\n");
    }

    #[test]
    fn white_black_lines() {
        let bp = CieXyz { X: 0.0, Y: -0.0, Z: 1e-9 };
        let text = render(|w| emit_white_black_d50(w, &bp));
        assert_eq!(
            text,
            "/BlackPoint [0.000000 -0.000000 0.000000]\n/WhitePoint [0.964200 1.000000 0.824900]\n"
        );
    }

    #[test]
    fn pqr_absolute_uses_g_format() {
        let white = CieXyz { X: 0.95, Y: 1.0, Z: 0.9 };
        let text = render(|w| emit_pqr_stage(w, false, Some(&white)));
        assert!(text.contains("{0.9642 mul 0.95 div exch pop"), "{text}");
        assert!(text.contains("{1.0000 mul 1 div"), "{text}");
        assert!(text.contains("{0.8249 mul 0.9 div"), "{text}");
        assert!(text.starts_with("/MatrixPQR [1 0 0 0 1 0 0 0 1 ]\n"));
    }

    #[test]
    fn header_structure() {
        let created = DateTime { year: 2026, month: 11, day: 30, hours: 12, minutes: 34, seconds: 56 };
        let text = render(|w| emit_header(w, "Test, title", b"Desc\nx", b"Copy", &created));
        let expect = "%!PS-Adobe-3.0\n%\n% Test. title\n% Source: Desc x\n%         Copy\n\
                      % Created: Mon Nov 30 12:34:56 2026\n%\n%%BeginResource\n";
        assert_eq!(text, expect);
    }

    #[test]
    fn cie_based_a_wraps_decode() {
        let bp = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };
        let text = render(|w| {
            emit_cie_based_a(
                w,
                |w| {
                    w.printf("{ 1 } bind");
                },
                &bp,
            )
        });
        assert!(text.starts_with("[ /CIEBasedA\n  <<\n/DecodeA { 1 } bind \n"));
        assert!(text.ends_with(">>\n]\n"));
    }

    #[test]
    fn cie_based_abc_transposes_matrix() {
        let bp = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };
        let m = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let text = render(|w| {
            emit_cie_based_abc(
                w,
                &m,
                |w| {
                    w.printf("D");
                },
                &bp,
            )
        });
        assert!(text.contains("/MatrixABC [ 1.000000 4.000000 7.000000 2.000000 5.000000 8.000000 3.000000 6.000000 9.000000 ]\n"), "{text}");
        assert!(text.contains("/DecodeABC [ D]\n"));
    }
}
