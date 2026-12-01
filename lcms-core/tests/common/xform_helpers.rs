//! Testbed transform sweeps (unit `test-xform-helpers`). C: `testbed/testcms2.c` lines 5890-6080.
//!
//! Each helper drives a transform over a full ramp of input values and checks the result against the
//! identity (`Check*`) or against a second transform (`Compare*`):
//! * 8-bit: `j` in `0..0xFF`, every channel set to `j`, tolerance 2 contone.
//! * 16-bit: `j` in `0..0xFFFF`, tolerance `0x200`, checked after every value (C returns early).
//! * float: `j / 65535.0` cast to `f32`, tolerance 1/65535 through `IsGoodFixed15_16`.
//!
//! The C functions fill all 16 input channels but only check `nChan`. The Rust buffers are
//! zero-filled instead of left uninitialised. A transform reads only its own channels, so this does not
//! change any result. `n_chan` must not exceed the output channel count of the transform, as in C.
//! Only the float helpers touch [`Harness::max_err`], as C `IsGoodVal` does.
use super::{Harness, TestResult};
use lcms_core::types::MAX_CHANNELS;
use lcms_core::xform::Transform;

/// C: the title passed to `IsGoodFixed15_16` by `CheckFloatlinearXFORM` and `CompareFloatXFORM`.
const FLOAT_TITLE: &str = "linear xform cmsFloat32Number";

/// C: the `j / 65535.0` ramp value cast to `cmsFloat32Number`.
fn float_ramp(j: i32) -> f32 {
    (j as f64 / 65535.0) as f32
}

fn put_u16(buf: &mut [u8], i: usize, v: u16) {
    buf[2 * i..2 * i + 2].copy_from_slice(&v.to_ne_bytes());
}

fn get_u16(buf: &[u8], i: usize) -> u16 {
    u16::from_ne_bytes([buf[2 * i], buf[2 * i + 1]])
}

fn put_f32(buf: &mut [u8], i: usize, v: f32) {
    buf[4 * i..4 * i + 4].copy_from_slice(&v.to_ne_bytes());
}

fn get_f32(buf: &[u8], i: usize) -> f32 {
    f32::from_ne_bytes([buf[4 * i], buf[4 * i + 1], buf[4 * i + 2], buf[4 * i + 3]])
}

/// C: `Check8linearXFORM`. Identity check over the 8-bit ramp (`j` in `0..0xFF`, so 255 is excluded).
/// Fails when the largest `|out - j|` over the first `n_chan` channels exceeds 2.
pub fn check_8bit_linear(x: &Transform, n_chan: usize) -> TestResult {
    let mut n2: i32 = 0;
    let mut outw = [0u8; MAX_CHANNELS];
    for j in 0..0xFF_i32 {
        let inw = [j as u8; MAX_CHANNELS];
        x.apply(&inw, &mut outw, 1);
        for i in 0..n_chan {
            let dif = (outw[i] as i32 - j).abs();
            if dif > n2 {
                n2 = dif;
            }
        }
    }
    // We allow 2 contone of difference on 8 bits
    if n2 > 2 {
        return Err(format!("Differences too big ({:x})", n2));
    }
    Ok(())
}

/// C: `Compare8bitXFORM`. Two transforms on the 8-bit ramp; fails when `|out2 - out1| > 2` on any of the
/// first `n_chan` channels.
pub fn compare_8bit(x1: &Transform, x2: &Transform, n_chan: usize) -> TestResult {
    let mut n2: i32 = 0;
    let mut outw1 = [0u8; MAX_CHANNELS];
    let mut outw2 = [0u8; MAX_CHANNELS];
    for j in 0..0xFF_i32 {
        let inw = [j as u8; MAX_CHANNELS];
        x1.apply(&inw, &mut outw1, 1);
        x2.apply(&inw, &mut outw2, 1);
        for i in 0..n_chan {
            let dif = (outw2[i] as i32 - outw1[i] as i32).abs();
            if dif > n2 {
                n2 = dif;
            }
        }
    }
    // We allow 2 contone of difference on 8 bits
    if n2 > 2 {
        return Err(format!("Differences too big ({:x})", n2));
    }
    Ok(())
}

/// C: `Check16linearXFORM`. Identity check over the 16-bit ramp (`j` in `0..0xFFFF`). The threshold
/// `0x200` is tested after each value, so the reported maximum is the one at the first failure.
pub fn check_16bit_linear(x: &Transform, n_chan: usize) -> TestResult {
    let mut n2: i32 = 0;
    let mut inw = [0u8; 2 * MAX_CHANNELS];
    let mut outw = [0u8; 2 * MAX_CHANNELS];
    for j in 0..0xFFFF_i32 {
        for i in 0..n_chan {
            put_u16(&mut inw, i, j as u16);
        }
        x.apply(&inw, &mut outw, 1);
        for i in 0..n_chan {
            let dif = (get_u16(&outw, i) as i32 - j).abs();
            if dif > n2 {
                n2 = dif;
            }
        }
        // We allow 2 contone of difference on 16 bits
        if n2 > 0x200 {
            return Err(format!("Differences too big ({:x})", n2));
        }
    }
    Ok(())
}

/// C: `Compare16bitXFORM`. Two transforms on the 16-bit ramp; fails when `|out2 - out1| > 0x200`.
pub fn compare_16bit(x1: &Transform, x2: &Transform, n_chan: usize) -> TestResult {
    let mut n2: i32 = 0;
    let mut inw = [0u8; 2 * MAX_CHANNELS];
    let mut outw1 = [0u8; 2 * MAX_CHANNELS];
    let mut outw2 = [0u8; 2 * MAX_CHANNELS];
    for j in 0..0xFFFF_i32 {
        for i in 0..n_chan {
            put_u16(&mut inw, i, j as u16);
        }
        x1.apply(&inw, &mut outw1, 1);
        x2.apply(&inw, &mut outw2, 1);
        for i in 0..n_chan {
            let dif = (get_u16(&outw2, i) as i32 - get_u16(&outw1, i) as i32).abs();
            if dif > n2 {
                n2 = dif;
            }
        }
    }
    // We allow 2 contone of difference on 16 bits
    if n2 > 0x200 {
        return Err(format!("Differences too big ({:x})", n2));
    }
    Ok(())
}

/// C: `CheckFloatlinearXFORM`. Float identity over the 16-bit ramp. Every output goes through
/// `IsGoodFixed15_16(title, out, ramp)`, so the first failure returns its `IsGoodVal` message.
pub fn check_float_linear(h: &mut Harness, x: &Transform, n_chan: usize) -> TestResult {
    let mut inb = [0u8; 4 * MAX_CHANNELS];
    let mut outb = [0u8; 4 * MAX_CHANNELS];
    for j in 0..0xFFFF_i32 {
        let v = float_ramp(j);
        for i in 0..n_chan {
            put_f32(&mut inb, i, v);
        }
        x.apply(&inb, &mut outb, 1);
        for i in 0..n_chan {
            // We allow no difference in floating point
            h.is_good_fixed15_16(FLOAT_TITLE, get_f32(&outb, i) as f64, v as f64)?;
        }
    }
    Ok(())
}

/// C: `CompareFloatXFORM`. Two float transforms on the 16-bit ramp; every pair goes through
/// `IsGoodFixed15_16(title, out1, out2)`.
pub fn compare_float(h: &mut Harness, x1: &Transform, x2: &Transform, n_chan: usize) -> TestResult {
    let mut inb = [0u8; 4 * MAX_CHANNELS];
    let mut outb1 = [0u8; 4 * MAX_CHANNELS];
    let mut outb2 = [0u8; 4 * MAX_CHANNELS];
    for j in 0..0xFFFF_i32 {
        let v = float_ramp(j);
        for i in 0..n_chan {
            put_f32(&mut inb, i, v);
        }
        x1.apply(&inb, &mut outb1, 1);
        x2.apply(&inb, &mut outb2, 1);
        for i in 0..n_chan {
            // We allow no difference in floating point
            h.is_good_fixed15_16(FLOAT_TITLE, get_f32(&outb1, i) as f64, get_f32(&outb2, i) as f64)?;
        }
    }
    Ok(())
}
