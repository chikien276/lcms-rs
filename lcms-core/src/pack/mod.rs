//! Pixel pack/unpack formatters (cmspack.c).
pub mod from16_float;
pub mod from_float;
pub mod from_float_pcs;
pub mod half;
pub mod helpers;
pub mod pack16_3ch_1ch;
pub mod pack16_3ch_skip1;
pub mod pack16_fixed;
pub mod pack16_generic;
pub mod registry;
pub mod tables;
pub mod unroll16;
pub mod unroll16_generic;
pub mod unroll_f2_16;
pub mod unroll_float;
