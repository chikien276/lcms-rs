//! Stock formatter tables of `cmspack.c` and their selection (unit pack-tables).
//!
//! C: `InputFormatters16`, `InputFormattersFloat`, `OutputFormatters16`, `OutputFormattersFloat`,
//! `_cmsGetStockInputFormatter`, `_cmsGetStockOutputFormatter` (src/cmspack.c, lines 3570-3905).
//!
//! Each table is an ordered list of `(Type, Mask, function)` rows. A row matches a format word `fmt` when
//! `(fmt & !Mask) == Type`, and the first matching row wins. Row order is therefore part of the behaviour:
//! specific rows come before generic ones, and the `OPTIMIZED` rows are kept even though the output getter
//! strips the OPTIMIZED bit before the scan, so they never match through the stock getters (same as C).
//!
//! The function bodies live in the unroller and packer units (`unroll16`, `pack16_fixed`, ...). The
//! half-float rows are included, as in the default C build (`CMS_NO_HALF_SUPPORT` not defined).
//!
//! Plug-in factories are not part of this unit. They are consulted before these tables by `_cmsGetFormatter`
//! (unit pack-registry).

use super::from16_float::*;
use super::from_float::*;
use super::from_float_pcs::*;
use super::half::*;
use super::pack16_3ch_1ch::*;
use super::pack16_3ch_skip1::*;
use super::pack16_fixed::*;
use super::pack16_generic::*;
use super::unroll16::*;
use super::unroll16_generic::*;
use super::unroll_f2_16::*;
use super::unroll_float::*;
use crate::format::*;
use crate::sig::{CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT};

// Wildcard masks of cmspack.c (lines 74-82). A bit set in a mask is ignored when a row is compared.

/// C: `ANYSPACE` = `COLORSPACE_SH(31)`.
pub const ANY_SPACE: u32 = colorspace_sh(31);
/// C: `ANYCHANNELS` = `CHANNELS_SH(15)`.
pub const ANY_CHANNELS: u32 = channels_sh(15);
/// C: `ANYEXTRA` = `EXTRA_SH(7)`.
pub const ANY_EXTRA: u32 = extra_sh(7);
/// C: `ANYPLANAR` = `PLANAR_SH(1)`.
pub const ANY_PLANAR: u32 = planar_sh(1);
/// C: `ANYENDIAN` = `ENDIAN16_SH(1)`.
pub const ANY_ENDIAN: u32 = endian16_sh(1);
/// C: `ANYSWAP` = `DOSWAP_SH(1)`.
pub const ANY_SWAP: u32 = doswap_sh(1);
/// C: `ANYSWAPFIRST` = `SWAPFIRST_SH(1)`.
pub const ANY_SWAPFIRST: u32 = swapfirst_sh(1);
/// C: `ANYFLAVOR` = `FLAVOR_SH(1)`.
pub const ANY_FLAVOR: u32 = flavor_sh(1);
/// C: `ANYPREMUL` = `PREMUL_SH(1)`.
pub const ANY_PREMUL: u32 = premul_sh(1);

/// One row of a stock table. C: `cmsFormatters16` / `cmsFormattersFloat`.
#[derive(Clone, Copy, Debug)]
pub struct FormatterRow<F: 'static> {
    /// C: `Type`. A format word, with the wildcard bits clear.
    pub ty: u32,
    /// C: `Mask`. Bits set here are ignored when the row is compared.
    pub mask: u32,
    /// C: `Frm`.
    pub func: F,
}

/// C: `InputFormatters16[]` (src/cmspack.c, line 3576). 16-bit unrollers, 45 rows.
pub static INPUT_FORMATTERS_16: &[FormatterRow<Unroll16>] = &[
    FormatterRow { ty: TYPE_Lab_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_lab_double_to_16 },
    FormatterRow { ty: TYPE_XYZ_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_xyz_double_to_16 },
    FormatterRow { ty: TYPE_Lab_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_lab_float_to_16 },
    FormatterRow { ty: TYPE_XYZ_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_xyz_float_to_16 },
    FormatterRow { ty: TYPE_GRAY_DBL.0, mask: 0, func: unroll_double_1chan },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(0),
        mask: ANY_CHANNELS | ANY_PLANAR | ANY_SWAPFIRST | ANY_FLAVOR | ANY_SWAP | ANY_EXTRA | ANY_SPACE,
        func: unroll_double_to_16,
    },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(4),
        mask: ANY_CHANNELS | ANY_PLANAR | ANY_SWAPFIRST | ANY_FLAVOR | ANY_SWAP | ANY_EXTRA | ANY_SPACE,
        func: unroll_float_to_16,
    },
    // Half-float rows (CMS_NO_HALF_SUPPORT not defined).
    FormatterRow {
        ty: float_sh(1) | bytes_sh(2),
        mask: ANY_CHANNELS | ANY_PLANAR | ANY_SWAPFIRST | ANY_FLAVOR | ANY_EXTRA | ANY_SWAP | ANY_SPACE,
        func: unroll_half_to16,
    },
    FormatterRow { ty: channels_sh(1) | bytes_sh(1), mask: ANY_SPACE, func: unroll1_byte },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(1) | extra_sh(1),
        mask: ANY_SPACE,
        func: unroll1_byte_skip1,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(1) | extra_sh(2),
        mask: ANY_SPACE,
        func: unroll1_byte_skip2,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(1) | flavor_sh(1),
        mask: ANY_SPACE,
        func: unroll1_byte_reversed,
    },
    FormatterRow { ty: colorspace_sh(PT_MCH2) | channels_sh(2) | bytes_sh(1), mask: 0, func: unroll2_bytes },
    FormatterRow { ty: TYPE_LabV2_8.0, mask: 0, func: unroll_lab_v2_8 },
    FormatterRow { ty: TYPE_ALabV2_8.0, mask: 0, func: unroll_alab_v2_8 },
    FormatterRow { ty: TYPE_LabV2_16.0, mask: 0, func: unroll_lab_v2_16 },
    FormatterRow { ty: channels_sh(3) | bytes_sh(1), mask: ANY_SPACE, func: unroll3_bytes },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll3_bytes_swap,
    },
    FormatterRow {
        ty: channels_sh(3) | extra_sh(1) | bytes_sh(1) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll3_bytes_skip1_swap,
    },
    FormatterRow {
        ty: channels_sh(3) | extra_sh(1) | bytes_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll3_bytes_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(3) | extra_sh(1) | bytes_sh(1) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll3_bytes_skip1_swap_swap_first,
    },
    FormatterRow { ty: channels_sh(4) | bytes_sh(1), mask: ANY_SPACE, func: unroll4_bytes },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | flavor_sh(1),
        mask: ANY_SPACE,
        func: unroll4_bytes_reverse,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll4_bytes_swap_first,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll4_bytes_swap,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll4_bytes_swap_swap_first,
    },
    FormatterRow {
        ty: bytes_sh(1) | planar_sh(1),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_PREMUL | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll_planar_bytes,
    },
    FormatterRow {
        ty: bytes_sh(1),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_PREMUL | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll_chunky_bytes,
    },
    FormatterRow { ty: channels_sh(1) | bytes_sh(2), mask: ANY_SPACE, func: unroll1_word },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(2) | flavor_sh(1),
        mask: ANY_SPACE,
        func: unroll1_word_reversed,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(2) | extra_sh(3),
        mask: ANY_SPACE,
        func: unroll1_word_skip3,
    },
    FormatterRow { ty: channels_sh(2) | bytes_sh(2), mask: ANY_SPACE, func: unroll2_words },
    FormatterRow { ty: channels_sh(3) | bytes_sh(2), mask: ANY_SPACE, func: unroll3_words },
    FormatterRow { ty: channels_sh(4) | bytes_sh(2), mask: ANY_SPACE, func: unroll4_words },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll3_words_swap,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll3_words_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll3_words_skip1_swap,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | flavor_sh(1),
        mask: ANY_SPACE,
        func: unroll4_words_reverse,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll4_words_swap_first,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | doswap_sh(1),
        mask: ANY_SPACE,
        func: unroll4_words_swap,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: unroll4_words_swap_swap_first,
    },
    FormatterRow {
        ty: bytes_sh(2) | planar_sh(1),
        mask: ANY_FLAVOR | ANY_SWAP | ANY_ENDIAN | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll_planar_words,
    },
    FormatterRow {
        ty: bytes_sh(2),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_ENDIAN | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll_any_words,
    },
    FormatterRow {
        ty: bytes_sh(2) | planar_sh(1),
        mask: ANY_FLAVOR | ANY_SWAP | ANY_ENDIAN | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE | ANY_PREMUL,
        func: unroll_planar_words_premul,
    },
    FormatterRow {
        ty: bytes_sh(2),
        mask: ANY_FLAVOR
            | ANY_SWAPFIRST
            | ANY_SWAP
            | ANY_ENDIAN
            | ANY_EXTRA
            | ANY_CHANNELS
            | ANY_SPACE
            | ANY_PREMUL,
        func: unroll_any_words_premul,
    },
];

/// C: `InputFormattersFloat[]` (src/cmspack.c, line 3651). Float unrollers, 12 rows.
pub static INPUT_FORMATTERS_FLOAT: &[FormatterRow<UnrollF>] = &[
    FormatterRow { ty: TYPE_Lab_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_lab_double_to_float },
    FormatterRow { ty: TYPE_Lab_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_lab_float_to_float },
    FormatterRow { ty: TYPE_XYZ_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_xyz_double_to_float },
    FormatterRow { ty: TYPE_XYZ_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: unroll_xyz_float_to_float },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(4),
        mask: ANY_PLANAR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_PREMUL | ANY_CHANNELS | ANY_SPACE,
        func: unroll_floats_to_float,
    },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(0),
        mask: ANY_PLANAR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE | ANY_PREMUL,
        func: unroll_doubles_to_float,
    },
    FormatterRow { ty: TYPE_LabV2_8.0, mask: 0, func: unroll_lab_v2_8_to_float },
    FormatterRow { ty: TYPE_ALabV2_8.0, mask: 0, func: unroll_alab_v2_8_to_float },
    FormatterRow { ty: TYPE_LabV2_16.0, mask: 0, func: unroll_lab_v2_16_to_float },
    FormatterRow {
        ty: bytes_sh(1),
        mask: ANY_PLANAR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll8_to_float,
    },
    FormatterRow {
        ty: bytes_sh(2),
        mask: ANY_PLANAR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll16_to_float,
    },
    // Half-float row (CMS_NO_HALF_SUPPORT not defined).
    FormatterRow {
        ty: float_sh(1) | bytes_sh(2),
        mask: ANY_PLANAR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: unroll_half_to_float,
    },
];

/// C: `OutputFormatters16[]` (src/cmspack.c, line 3729). 16-bit packers, 55 rows.
///
/// The `OPTIMIZED` rows (first block) are unreachable through `get_stock_output_formatter`, which strips the
/// OPTIMIZED bit before the scan. They are kept for parity and for plug-in factories that may return them.
pub static OUTPUT_FORMATTERS_16: &[FormatterRow<Pack16>] = &[
    FormatterRow { ty: TYPE_Lab_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_lab_double_from16 },
    FormatterRow { ty: TYPE_XYZ_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_xyz_double_from16 },
    FormatterRow { ty: TYPE_Lab_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_lab_float_from16 },
    FormatterRow { ty: TYPE_XYZ_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_xyz_float_from16 },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(0),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_CHANNELS | ANY_PLANAR | ANY_EXTRA | ANY_SPACE,
        func: pack_double_from16,
    },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(4),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_CHANNELS | ANY_PLANAR | ANY_EXTRA | ANY_SPACE,
        func: pack_float_from16,
    },
    // Half-float row (CMS_NO_HALF_SUPPORT not defined).
    FormatterRow {
        ty: float_sh(1) | bytes_sh(2),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_CHANNELS | ANY_PLANAR | ANY_EXTRA | ANY_SPACE,
        func: pack_half_from16,
    },
    FormatterRow { ty: channels_sh(1) | bytes_sh(1), mask: ANY_SPACE, func: pack1_byte },
    FormatterRow { ty: channels_sh(1) | bytes_sh(1) | extra_sh(1), mask: ANY_SPACE, func: pack1_byte_skip1 },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack1_byte_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(1) | flavor_sh(1),
        mask: ANY_SPACE,
        func: pack1_byte_reversed,
    },
    FormatterRow { ty: TYPE_LabV2_8.0, mask: 0, func: pack_lab_v2_8 },
    FormatterRow { ty: TYPE_ALabV2_8.0, mask: 0, func: pack_alab_v2_8 },
    FormatterRow { ty: TYPE_LabV2_16.0, mask: 0, func: pack_lab_v2_16 },
    // OPTIMIZED rows (dead through the stock getter, see the doc comment above).
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_optimized,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_optimized,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap_first_optimized,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1) | doswap_sh(1) | swapfirst_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap_swap_first_optimized,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | doswap_sh(1) | extra_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap_optimized,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | doswap_sh(1) | optimized_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_swap_optimized,
    },
    // Non-optimized rows.
    FormatterRow { ty: channels_sh(3) | bytes_sh(1), mask: ANY_SPACE, func: pack3_bytes },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | extra_sh(1) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap_swap_first,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(1) | doswap_sh(1) | extra_sh(1),
        mask: ANY_SPACE,
        func: pack3_bytes_and_skip1_swap,
    },
    FormatterRow { ty: channels_sh(3) | bytes_sh(1) | doswap_sh(1), mask: ANY_SPACE, func: pack3_bytes_swap },
    FormatterRow { ty: channels_sh(4) | bytes_sh(1), mask: ANY_SPACE, func: pack4_bytes },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | flavor_sh(1),
        mask: ANY_SPACE,
        func: pack4_bytes_reverse,
    },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack4_bytes_swap_first,
    },
    FormatterRow { ty: channels_sh(4) | bytes_sh(1) | doswap_sh(1), mask: ANY_SPACE, func: pack4_bytes_swap },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(1) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack4_bytes_swap_swap_first,
    },
    FormatterRow { ty: channels_sh(6) | bytes_sh(1), mask: ANY_SPACE, func: pack6_bytes },
    FormatterRow { ty: channels_sh(6) | bytes_sh(1) | doswap_sh(1), mask: ANY_SPACE, func: pack6_bytes_swap },
    FormatterRow {
        ty: bytes_sh(1),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE | ANY_PREMUL,
        func: pack_chunky_bytes,
    },
    FormatterRow {
        ty: bytes_sh(1) | planar_sh(1),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE | ANY_PREMUL,
        func: pack_planar_bytes,
    },
    FormatterRow { ty: channels_sh(1) | bytes_sh(2), mask: ANY_SPACE, func: pack1_word },
    FormatterRow { ty: channels_sh(1) | bytes_sh(2) | extra_sh(1), mask: ANY_SPACE, func: pack1_word_skip1 },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(2) | extra_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack1_word_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(2) | flavor_sh(1),
        mask: ANY_SPACE,
        func: pack1_word_reversed,
    },
    FormatterRow {
        ty: channels_sh(1) | bytes_sh(2) | endian16_sh(1),
        mask: ANY_SPACE,
        func: pack1_word_big_endian,
    },
    FormatterRow { ty: channels_sh(3) | bytes_sh(2), mask: ANY_SPACE, func: pack3_words },
    FormatterRow { ty: channels_sh(3) | bytes_sh(2) | doswap_sh(1), mask: ANY_SPACE, func: pack3_words_swap },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | endian16_sh(1),
        mask: ANY_SPACE,
        func: pack3_words_big_endian,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1),
        mask: ANY_SPACE,
        func: pack3_words_and_skip1,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1) | doswap_sh(1),
        mask: ANY_SPACE,
        func: pack3_words_and_skip1_swap,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack3_words_and_skip1_swap_first,
    },
    FormatterRow {
        ty: channels_sh(3) | bytes_sh(2) | extra_sh(1) | doswap_sh(1) | swapfirst_sh(1),
        mask: ANY_SPACE,
        func: pack3_words_and_skip1_swap_swap_first,
    },
    FormatterRow { ty: channels_sh(4) | bytes_sh(2), mask: ANY_SPACE, func: pack4_words },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | flavor_sh(1),
        mask: ANY_SPACE,
        func: pack4_words_reverse,
    },
    FormatterRow { ty: channels_sh(4) | bytes_sh(2) | doswap_sh(1), mask: ANY_SPACE, func: pack4_words_swap },
    FormatterRow {
        ty: channels_sh(4) | bytes_sh(2) | endian16_sh(1),
        mask: ANY_SPACE,
        func: pack4_words_big_endian,
    },
    FormatterRow { ty: channels_sh(6) | bytes_sh(2), mask: ANY_SPACE, func: pack6_words },
    FormatterRow { ty: channels_sh(6) | bytes_sh(2) | doswap_sh(1), mask: ANY_SPACE, func: pack6_words_swap },
    FormatterRow {
        ty: bytes_sh(2),
        mask: ANY_FLAVOR
            | ANY_SWAPFIRST
            | ANY_SWAP
            | ANY_ENDIAN
            | ANY_EXTRA
            | ANY_CHANNELS
            | ANY_SPACE
            | ANY_PREMUL,
        func: pack_chunky_words,
    },
    FormatterRow {
        ty: bytes_sh(2) | planar_sh(1),
        mask: ANY_FLAVOR | ANY_ENDIAN | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE | ANY_PREMUL,
        func: pack_planar_words,
    },
];

/// C: `OutputFormattersFloat[]` (src/cmspack.c, line 3823). Float packers, 11 rows.
pub static OUTPUT_FORMATTERS_FLOAT: &[FormatterRow<PackF>] = &[
    FormatterRow { ty: TYPE_Lab_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_lab_float_from_float },
    FormatterRow { ty: TYPE_XYZ_FLT.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_xyz_float_from_float },
    FormatterRow { ty: TYPE_Lab_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_lab_double_from_float },
    FormatterRow { ty: TYPE_XYZ_DBL.0, mask: ANY_PLANAR | ANY_EXTRA, func: pack_xyz_double_from_float },
    FormatterRow {
        ty: TYPE_LabV2_8.0,
        mask: ANY_PLANAR | ANY_EXTRA,
        func: pack_encoded_bytes_lab_v2_from_float,
    },
    FormatterRow {
        ty: TYPE_LabV2_16.0,
        mask: ANY_PLANAR | ANY_EXTRA,
        func: pack_encoded_words_lab_v2_from_float,
    },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(4),
        mask: ANY_PLANAR | ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: pack_floats_from_float,
    },
    FormatterRow {
        ty: float_sh(1) | bytes_sh(0),
        mask: ANY_PLANAR | ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: pack_doubles_from_float,
    },
    FormatterRow {
        ty: bytes_sh(2),
        mask: ANY_PLANAR | ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: pack_words_from_float,
    },
    FormatterRow {
        ty: bytes_sh(1),
        mask: ANY_PLANAR | ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: pack_bytes_from_float,
    },
    // Half-float row (CMS_NO_HALF_SUPPORT not defined).
    FormatterRow {
        ty: float_sh(1) | bytes_sh(2),
        mask: ANY_FLAVOR | ANY_SWAPFIRST | ANY_SWAP | ANY_EXTRA | ANY_CHANNELS | ANY_SPACE,
        func: pack_half_from_float,
    },
];

/// Index of the first row of `rows` that matches `fmt` (C: the scan in `_cmsGetStockInputFormatter`).
/// Bits set in a row's mask are ignored.
pub fn find_row<F>(rows: &[FormatterRow<F>], fmt: u32) -> Option<usize> {
    rows.iter().position(|r| (fmt & !r.mask) == r.ty)
}

/// Shared rejection test of both stock getters (C: `T_PLANAR && T_SWAPFIRST && T_EXTRA == 0`). The swap1
/// trick exists only for chunky formats.
#[inline]
fn rejected(fmt: PixelFormat) -> bool {
    fmt.planar() && fmt.swapfirst() && fmt.extra() == 0
}

/// Row index selected in `INPUT_FORMATTERS_16` (flags `CMS_PACK_FLAGS_16BITS`) or `INPUT_FORMATTERS_FLOAT`
/// (flags `CMS_PACK_FLAGS_FLOAT`), or `None` when the getter returns NULL. C: the scan of
/// `_cmsGetStockInputFormatter`. Any other flag value gives `None`.
pub fn stock_input_index(fmt: PixelFormat, flags: u32) -> Option<usize> {
    if rejected(fmt) {
        return None;
    }
    match flags {
        CMS_PACK_FLAGS_16BITS => find_row(INPUT_FORMATTERS_16, fmt.0),
        CMS_PACK_FLAGS_FLOAT => find_row(INPUT_FORMATTERS_FLOAT, fmt.0),
        _ => None,
    }
}

/// Row index selected in `OUTPUT_FORMATTERS_16` or `OUTPUT_FORMATTERS_FLOAT`, after the OPTIMIZED bit is
/// stripped (it is only a hint). C: the scan of `_cmsGetStockOutputFormatter`.
pub fn stock_output_index(fmt: PixelFormat, flags: u32) -> Option<usize> {
    if rejected(fmt) {
        return None;
    }
    let raw = fmt.0 & !optimized_sh(1);
    match flags {
        CMS_PACK_FLAGS_16BITS => find_row(OUTPUT_FORMATTERS_16, raw),
        CMS_PACK_FLAGS_FLOAT => find_row(OUTPUT_FORMATTERS_FLOAT, raw),
        _ => None,
    }
}

/// C: `_cmsGetStockInputFormatter` (src/cmspack.c). `flags` is `CMS_PACK_FLAGS_16BITS` (returns
/// `Formatter::In16`) or `CMS_PACK_FLAGS_FLOAT` (returns `Formatter::InFloat`). `None` is the C NULL formatter.
pub fn get_stock_input_formatter(fmt: PixelFormat, flags: u32) -> Option<Formatter> {
    let i = stock_input_index(fmt, flags)?;
    Some(match flags {
        CMS_PACK_FLAGS_FLOAT => Formatter::InFloat(INPUT_FORMATTERS_FLOAT[i].func),
        _ => Formatter::In16(INPUT_FORMATTERS_16[i].func),
    })
}

/// C: `_cmsGetStockOutputFormatter` (src/cmspack.c). Same flag handling as `get_stock_input_formatter`, but
/// returns `Formatter::Out16` or `Formatter::OutFloat`.
pub fn get_stock_output_formatter(fmt: PixelFormat, flags: u32) -> Option<Formatter> {
    let i = stock_output_index(fmt, flags)?;
    Some(match flags {
        CMS_PACK_FLAGS_FLOAT => Formatter::OutFloat(OUTPUT_FORMATTERS_FLOAT[i].func),
        _ => Formatter::Out16(OUTPUT_FORMATTERS_16[i].func),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{TYPE_CMYK_8, TYPE_GRAY_FLT, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};

    #[test]
    fn row_counts_match_c() {
        // Counted from src/cmspack.c with CMS_NO_HALF_SUPPORT undefined.
        assert_eq!(INPUT_FORMATTERS_16.len(), 45);
        assert_eq!(INPUT_FORMATTERS_FLOAT.len(), 12);
        assert_eq!(OUTPUT_FORMATTERS_16.len(), 55);
        assert_eq!(OUTPUT_FORMATTERS_FLOAT.len(), 11);
    }

    #[test]
    fn wildcard_masks_match_c_macros() {
        assert_eq!(ANY_SPACE, 31 << 16);
        assert_eq!(ANY_CHANNELS, 15 << 3);
        assert_eq!(ANY_EXTRA, 7 << 7);
        assert_eq!(ANY_PLANAR, 1 << 12);
        assert_eq!(ANY_ENDIAN, 1 << 11);
        assert_eq!(ANY_SWAP, 1 << 10);
        assert_eq!(ANY_SWAPFIRST, 1 << 14);
        assert_eq!(ANY_FLAVOR, 1 << 13);
        assert_eq!(ANY_PREMUL, 1 << 23);
    }

    #[test]
    fn input_rows_selected_by_type() {
        // TYPE_RGB_8 is row 17 (index 16) of InputFormatters16.
        assert_eq!(stock_input_index(TYPE_RGB_8, CMS_PACK_FLAGS_16BITS), Some(16));
        // TYPE_RGB_FLT is row 5 (index 4) of InputFormattersFloat.
        assert_eq!(stock_input_index(TYPE_RGB_FLT, CMS_PACK_FLAGS_FLOAT), Some(4));
        // TYPE_GRAY_FLT matches the same float row (ANYCHANNELS covers one channel).
        assert_eq!(stock_input_index(TYPE_GRAY_FLT, CMS_PACK_FLAGS_FLOAT), Some(4));
        // A 16-bit format read as float selects the Unroll16ToFloat row (index 10).
        assert_eq!(stock_input_index(TYPE_RGB_16, CMS_PACK_FLAGS_FLOAT), Some(10));
        // Flags FLOAT only scan the float table.
        assert!(matches!(
            get_stock_input_formatter(TYPE_RGB_16, CMS_PACK_FLAGS_FLOAT),
            Some(Formatter::InFloat(_))
        ));
    }

    #[test]
    fn output_optimized_hint_is_stripped() {
        let plain = stock_output_index(TYPE_RGB_8, CMS_PACK_FLAGS_16BITS);
        assert_eq!(plain, Some(20)); // OUTPUT_FORMATTERS_16 row 21: Pack3Bytes
        let hinted = PixelFormat(TYPE_RGB_8.0 | optimized_sh(1));
        assert_eq!(stock_output_index(hinted, CMS_PACK_FLAGS_16BITS), plain);
    }

    #[test]
    fn planar_swapfirst_without_extra_is_rejected() {
        let f = PixelFormat(TYPE_RGB_8.0 | planar_sh(1) | swapfirst_sh(1));
        assert_eq!(stock_input_index(f, CMS_PACK_FLAGS_16BITS), None);
        assert_eq!(stock_output_index(f, CMS_PACK_FLAGS_16BITS), None);
        let with_extra = PixelFormat(f.0 | extra_sh(1));
        assert!(stock_output_index(with_extra, CMS_PACK_FLAGS_16BITS).is_some());
    }

    #[test]
    fn unknown_flags_give_null() {
        assert!(get_stock_input_formatter(TYPE_RGB_8, 2).is_none());
        assert!(get_stock_output_formatter(TYPE_RGB_8, 2).is_none());
    }

    #[test]
    fn getters_return_matching_variant() {
        assert!(matches!(get_stock_input_formatter(TYPE_RGB_8, 0), Some(Formatter::In16(_))));
        assert!(matches!(get_stock_input_formatter(TYPE_RGB_FLT, 1), Some(Formatter::InFloat(_))));
        assert!(matches!(get_stock_output_formatter(TYPE_CMYK_8, 0), Some(Formatter::Out16(_))));
        assert!(matches!(get_stock_output_formatter(TYPE_RGB_FLT, 1), Some(Formatter::OutFloat(_))));
    }
}
