//! Extra-channel layout: byte offsets and strides. Unit alpha-quantize-extra.
//! C: `src/cmsalpha.c` (`trueBytesSize`, `ComputeIncrementsForChunky`, `ComputeIncrementsForPlanar`,
//! `ComputeComponentIncrements`).

use crate::format::PixelFormat;

/// C: `cmsMAXCHANNELS`
pub const MAX_CHANNELS: usize = 16;

/// C: `trueBytesSize`. Bytes per sample, 8 for double (T_BYTES == 0).
pub fn true_bytes_size(fmt: PixelFormat) -> u32 {
    match fmt.bytes() {
        0 => 8,
        b => b,
    }
}

/// Channel position table shared by chunky and planar: DOSWAP reverses, SWAPFIRST rotates left by one.
fn channel_order(fmt: PixelFormat, total: u32) -> [u32; MAX_CHANNELS] {
    let mut channels = [0u32; MAX_CHANNELS];
    for i in 0..total {
        channels[i as usize] = if fmt.doswap() { total - i - 1 } else { i };
    }
    if fmt.swapfirst() && total > 1 {
        let tmp = channels[0];
        for i in 0..(total - 1) as usize {
            channels[i] = channels[i + 1];
        }
        channels[(total - 1) as usize] = tmp;
    }
    channels
}

/// C: `ComputeIncrementsForChunky`. Fills the first `extra` entries of both arrays. False if the total
/// channel count is 0 or >= 16.
pub fn compute_increments_for_chunky(
    fmt: PixelFormat,
    starting_order: &mut [u32; MAX_CHANNELS],
    pointer_increments: &mut [u32; MAX_CHANNELS],
) -> bool {
    let extra = fmt.extra();
    let nchannels = fmt.channels();
    let total = nchannels + extra;
    let channel_size = true_bytes_size(fmt);
    let pixel_size = channel_size.wrapping_mul(total);

    if total == 0 || total >= MAX_CHANNELS as u32 {
        return false;
    }
    for i in 0..extra as usize {
        pointer_increments[i] = pixel_size;
    }
    let mut channels = channel_order(fmt, total);
    if channel_size > 1 {
        for c in channels.iter_mut().take(total as usize) {
            *c = c.wrapping_mul(channel_size);
        }
    }
    for i in 0..extra as usize {
        starting_order[i] = channels[i + nchannels as usize];
    }
    true
}

/// C: `ComputeIncrementsForPlanar`.
pub fn compute_increments_for_planar(
    fmt: PixelFormat,
    bytes_per_plane: u32,
    starting_order: &mut [u32; MAX_CHANNELS],
    pointer_increments: &mut [u32; MAX_CHANNELS],
) -> bool {
    let extra = fmt.extra();
    let nchannels = fmt.channels();
    let total = nchannels + extra;
    let channel_size = true_bytes_size(fmt);

    if total == 0 || total >= MAX_CHANNELS as u32 {
        return false;
    }
    for i in 0..extra as usize {
        pointer_increments[i] = channel_size;
    }
    let mut channels = channel_order(fmt, total);
    for c in channels.iter_mut().take(total as usize) {
        *c = c.wrapping_mul(bytes_per_plane);
    }
    for i in 0..extra as usize {
        starting_order[i] = channels[i + nchannels as usize];
    }
    true
}

/// C: `ComputeComponentIncrements`. Dispatches on the planar flag.
pub fn compute_component_increments(
    fmt: PixelFormat,
    bytes_per_plane: u32,
    starting_order: &mut [u32; MAX_CHANNELS],
    pointer_increments: &mut [u32; MAX_CHANNELS],
) -> bool {
    if fmt.planar() {
        compute_increments_for_planar(fmt, bytes_per_plane, starting_order, pointer_increments)
    } else {
        compute_increments_for_chunky(fmt, starting_order, pointer_increments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::*;

    #[test]
    fn chunky_rgba8_and_bgra8() {
        let rgba = PixelFormat(channels_sh(3) | extra_sh(1) | bytes_sh(1));
        let (mut s, mut p) = ([0; 16], [0; 16]);
        assert!(compute_increments_for_chunky(rgba, &mut s, &mut p));
        assert_eq!((s[0], p[0]), (3, 4));
        let bgra = PixelFormat(rgba.0 | doswap_sh(1));
        assert!(compute_increments_for_chunky(bgra, &mut s, &mut p));
        assert_eq!((s[0], p[0]), (0, 4));
        let argb = PixelFormat(rgba.0 | swapfirst_sh(1));
        assert!(compute_increments_for_chunky(argb, &mut s, &mut p));
        assert_eq!(s[0], 0); // rotate left: [1,2,3,0]
    }

    #[test]
    fn planar_and_limits() {
        let f = PixelFormat(channels_sh(3) | extra_sh(1) | bytes_sh(2) | planar_sh(1));
        let (mut s, mut p) = ([0; 16], [0; 16]);
        assert!(compute_component_increments(f, 100, &mut s, &mut p));
        assert_eq!((s[0], p[0]), (300, 2));
        let bad = PixelFormat(channels_sh(15) | extra_sh(1) | bytes_sh(1));
        assert!(!compute_component_increments(bad, 0, &mut s, &mut p));
        assert!(!compute_component_increments(PixelFormat(bytes_sh(1)), 0, &mut s, &mut p));
        assert_eq!(true_bytes_size(PixelFormat(float_sh(1))), 8);
    }
}
