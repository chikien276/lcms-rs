//! `_cmsHandleExtraChannels`: copy the extra (alpha) channels from input to output. Unit alpha-quantize-extra.
//! C: `src/cmsalpha.c`.

use crate::alpha::convert::get_formatter_alpha;
use crate::alpha::layout::{compute_component_increments, MAX_CHANNELS};
use crate::context::Context;
use crate::error::{Error, ErrorCode};
use crate::format::{PixelFormat, Stride};
use crate::sig::FLAGS_COPY_ALPHA;

// DIVERGENCE(alpha-quantize-extra): C does raw pointer arithmetic and would read or write out of bounds
// when the buffers are too small. Here every offset is checked and the call returns `Err(Range)` at the
// first access outside the slices (samples already copied stay copied). Valid input is unchanged. Also,
// C's `in == out` test becomes the explicit `in_place` argument, since `&[u8]` and `&mut [u8]` cannot alias.

fn range_err() -> Error {
    Error::new(ErrorCode::Range, "alpha channel copy outside buffer")
}

/// Offset arithmetic helper: `base + inc` as checked usize.
#[inline]
fn add(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b).ok_or_else(range_err)
}

/// C: `_cmsHandleExtraChannels`. `flags` is `dwOriginalFlags`; `in_place` says the C `in == out` test would
/// hold. Early exits (flag off, in-place identical formats, extra count mismatch, no extras, bad channel
/// count) return `Ok(())` with nothing copied, like C. An unknown sample width signals
/// `UnknownExtension` (through `get_formatter_alpha`) and returns that error; callers ignore it, as C does.
#[allow(clippy::too_many_arguments)]
pub fn handle_extra_channels(
    ctx: &Context,
    flags: u32,
    input_format: PixelFormat,
    output_format: PixelFormat,
    input: &[u8],
    output: &mut [u8],
    pixels_per_line: u32,
    line_count: u32,
    stride: &Stride,
    in_place: bool,
) -> Result<(), Error> {
    if flags & FLAGS_COPY_ALPHA == 0 {
        return Ok(());
    }
    if input_format == output_format && in_place {
        return Ok(());
    }
    let n_extra = input_format.extra();
    if n_extra != output_format.extra() {
        return Ok(());
    }
    if n_extra == 0 {
        return Ok(());
    }

    let mut src_start = [0u32; MAX_CHANNELS];
    let mut src_inc = [0u32; MAX_CHANNELS];
    let mut dst_start = [0u32; MAX_CHANNELS];
    let mut dst_inc = [0u32; MAX_CHANNELS];

    if !compute_component_increments(input_format, stride.bytes_per_plane_in, &mut src_start, &mut src_inc) {
        return Ok(());
    }
    if !compute_component_increments(output_format, stride.bytes_per_plane_out, &mut dst_start, &mut dst_inc)
    {
        return Ok(());
    }

    let copy = get_formatter_alpha(ctx, input_format, output_format)?;

    // One code path covers both the C nExtra == 1 fast path and the general case: the per-line base
    // offsets are identical and the copy order (pixel, then channel) is the same.
    let n = n_extra as usize;
    let line_in = stride.bytes_per_line_in as usize;
    let line_out = stride.bytes_per_line_out as usize;
    for i in 0..line_count as usize {
        let in_line = i.checked_mul(line_in).ok_or_else(range_err)?;
        let out_line = i.checked_mul(line_out).ok_or_else(range_err)?;
        let mut sp = [0usize; MAX_CHANNELS];
        let mut dp = [0usize; MAX_CHANNELS];
        for j in 0..n {
            sp[j] = add(in_line, src_start[j] as usize)?;
            dp[j] = add(out_line, dst_start[j] as usize)?;
        }
        for _ in 0..pixels_per_line {
            for k in 0..n {
                let s = input.get(sp[k]..).ok_or_else(range_err)?;
                let d = output.get_mut(dp[k]..).ok_or_else(range_err)?;
                copy(d, s);
                sp[k] = add(sp[k], src_inc[k] as usize)?;
                dp[k] = add(dp[k], dst_inc[k] as usize)?;
            }
        }
    }
    Ok(())
}
