# Follow-up: differential tests for wave-1/2 units

Files added (lcms-rs/lcms-diff): tests/{core_fixed,core_half,core_md5,pixel_format,cgats_numeric,core_cfmt,mlu_codec}.rs;
c/shim_fixed.c (inline helpers/macros of lcms2_internal.h), c/shim_types.c (generated TYPE_*/PT_* table + T_*/*_SH wrappers),
c/shim_lut.c (cmslut.c statics FromFloatTo16/From16ToFloat), c/shim_named.c (cmsnamed.c statics strTo16/strFrom16/decodeUTF8/encodeUTF8),
c/shim_cgats.c (xpow10/ParseFloatNumber/ReadReal on a memory source); wrappers LinearInterp/fclamp appended to c/shim_intrp.c.
Each test file starts with `use lcms_diff as _;` so the C archive is linked.

Tests (all pass, release and debug; 1e5 proptest cases where not exhaustive):
- core_fixed (25): exhaustive u16 for FROM_16_TO_8, FROM_8_TO_16, quick_saturate_word (x14 fractional offsets), quick_floor_word, to/from_fixed_domain,
  8.8 fixed (both directions), From16ToFloat (all 65536), FromFloatTo16 (all codes +-1ulp, half-way), quantize_val (all i<max, max<=300);
  quick_floor 1/16-step sweep over +-32768; proptest: quick_floor/word/saturate on random bit patterns incl NaN/inf, 15.16 conversions,
  align_long, endian 16/32/64, lerp, fclamp, fixed macros.
- core_half (5): all 65536 half->float, float_to_half over ALL 512 sign/exponent x 8192 top-mantissa x 4 low patterns (16.7M), roundtrip, proptest any f32 bits.
- core_md5 (4): lengths 0..600, every split point, 1 MB input, random chunked proptest (via cmsMD5alloc/add/finish).
- pixel_format (2): all 178 TYPE_* + 29 PT_* values vs lcms2.h (generated names; counts compared), T_*/*_SH macros on 200k random words.
- cgats_numeric (6): xpow10 -400..400 + extremes, ParseFloatNumber and ReadReal (incl. consumed byte count and final char) on fixed edge cases and
  1e5 random numeric strings, random ASCII byte soup.
- core_cfmt (6): vs host libc snprintf: %g/%e/%f/%E/%G/%F with random flags/width/precision on random finite f64 (1e5), common lcms formats (2e5),
  fmt_g, %d %i %u %x %X %o with flags, %c. Non-finite values: reported only.
- mlu_codec (8): strTo16/strFrom16 all inputs, decodeUTF8 every 1- and 2-byte input + every Unicode scalar + random bytes, encodeUTF8 random wchar
  (incl. surrogates, >0x10FFFF, negatives) with random max_wchars/max_chars (size query, written bytes, untouched bytes compared).

Mismatches in Rust code: none (no fidelity bugs found, no Rust source changed).
Platform notes (documented, not DIVERGENCEs): host libc here is macOS. (1) NaN with sign bit: glibc/lcms-core print `-nan`, macOS `nan`; (2) exact
decimal ties in %g keep a trailing zero on macOS (`%.9g` of 1357015905.0 -> `1.35701590e+09`); core_cfmt `equiv()` tolerates only that (g/G without `#`,
padding and mantissa trailing zeros stripped). On glibc both pass unnormalised. Golden tests in lcms-core kept.
Not covered: core_numeric `math` wrappers are the libm crate shared by the C reference (identity), nothing to diff.
