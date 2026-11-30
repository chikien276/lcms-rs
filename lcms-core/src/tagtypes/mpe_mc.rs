//! MPE element codecs for the `matf` (matrix) and `clut` (float CLUT) elements. C: `Type_MPEmatrix_Read`,
//! `Type_MPEmatrix_Write`, `Type_MPEclut_Read` and `Type_MPEclut_Write` (src/cmstypes.c). Unit:
//! types-mpe-matrix-clut.
//!
//! The C functions are the element handlers of the `mpet` dispatcher (`types-mpe-dispatch`, `mpe.rs`). Here
//! they take and return a [`Stage`], the payload of an MPE element, so the dispatcher can call them directly.
//! The `SizeOfTag` and `nItems` parameters of the C handlers are not needed: the C code never uses them.
//!
//! FIDELITY: every float goes through `codec::read_f32` or `codec::write_f32`, which apply the same float32
//! sanitizer and raw-bit write as `_cmsReadFloat32Number` and `_cmsWriteFloat32Number`. The f64 -> f32 narrowing
//! of the matrix writer is the `as f32` cast, which rounds to nearest, as the C cast does.
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::io::codec::{read_f32, read_u16, write_f32, write_u16};
use crate::io::IoHandler;
use crate::lut::{ClutData, ClutTable, Stage, StageData};
use crate::types::{MAX_CHANNELS, MAX_INPUT_DIMENSIONS};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// C: `Type_MPEmatrix_Read` (src/cmstypes.c). Reads `matf`: input and output channel counts (u16), then
/// `Input * Output` float32 coefficients in row-major order, then `Output` float32 offsets. The result is a
/// matrix stage with `n_in == Input` and `n_out == Output`, with its offset always present.
///
/// Both counts must be below `cmsMAXCHANNELS` (16). A zero count is rejected: C's `_cmsCalloc(0)` returns
/// NULL for the coefficient array, so the read fails before any coefficient is read.
pub fn read_matrix(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Stage> {
    let _ = size_of_tag;
    let in_ch = read_u16(io)? as u32;
    let out_ch = read_u16(io)? as u32;
    if in_ch >= MAX_CHANNELS as u32 || out_ch >= MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "matrix element has too many channels ({} in, {} out)", in_ch, out_ch));
    }
    // Both counts are below 16, so the product cannot overflow.
    let n = (in_ch * out_ch) as usize;
    if n == 0 {
        return Err(cms_err!(Range, "matrix element has no coefficients"));
    }
    let mut matrix = vec![0f64; n];
    for m in matrix.iter_mut() {
        *m = read_f32(io)? as f64;
    }
    let mut offsets = vec![0f64; out_ch as usize];
    for o in offsets.iter_mut() {
        *o = read_f32(io)? as f64;
    }
    Stage::alloc_matrix(out_ch, in_ch, &matrix, Some(&offsets))
}

/// C: `Type_MPEmatrix_Write` (src/cmstypes.c). Writes the input and output channel counts (u16), then the
/// coefficients as float32, then the offsets as float32. A stage without offsets writes `0.0f` for each output
/// channel.
///
/// FIDELITY: the C element count is `InputChannels * OutputChannels` in u32 arithmetic, which is reproduced
/// with `wrapping_mul`. The counts are written as `(cmsUInt16Number)` truncations.
///
/// DIVERGENCE(types-mpe-matrix-clut): a stage that is not a matrix, or whose coefficient or offset arrays are
/// shorter than its channel counts, returns `Err`. C reads past the arrays (undefined behaviour) or
/// dereferences the wrong union member.
pub fn write_matrix(io: &mut dyn IoHandler, mpe: &Stage) -> Result<()> {
    let (coeffs, offset) = match &mpe.data {
        StageData::Matrix { coeffs, offset } => (coeffs.as_slice(), offset.as_deref()),
        _ => return Err(cms_err!(Internal, "matf writer given a stage that is not a matrix")),
    };
    let (n_in, n_out) = (mpe.n_in, mpe.n_out);
    write_u16(io, n_in as u16)?;
    write_u16(io, n_out as u16)?;

    let n = n_in.wrapping_mul(n_out) as usize;
    if coeffs.len() < n {
        return Err(cms_err!(Range, "matrix stage has {} coefficients, needs {}", coeffs.len(), n));
    }
    for &c in &coeffs[..n] {
        write_f32(io, c as f32)?;
    }

    for i in 0..n_out as usize {
        let v = match offset {
            None => 0.0f32,
            Some(o) => {
                let c = *o.get(i).ok_or_else(|| {
                    cms_err!(Range, "matrix stage offset array shorter than its output count")
                })?;
                c as f32
            }
        };
        write_f32(io, v)?;
    }
    Ok(())
}

/// C: `Type_MPEclut_Read` (src/cmstypes.c). Reads `clut`: input and output channel counts (u16), then 16 bytes
/// of grid sizes, then `prod(grid) * Output` float32 values. The grid is read as `Dimensions8[0..Input]`.
///
/// Rejected: a channel count of 0 or of 16 and above, a grid size of exactly 1, and a short header. A grid size
/// of 0 is accepted here but fails in the CLUT allocator (`CubeSize` returns 0), as in C. Every float goes
/// through the float32 sanitizer.
pub fn read_clut(ctx: &Context, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Stage> {
    let _ = size_of_tag;
    let in_ch = read_u16(io)? as u32;
    let out_ch = read_u16(io)? as u32;
    if in_ch == 0 || in_ch >= MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "CLUT element has {} input channels", in_ch));
    }
    if out_ch == 0 || out_ch >= MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "CLUT element has {} output channels", out_ch));
    }

    let mut dims8 = [0u8; 16];
    io.read(&mut dims8)?;

    // `nMaxGrids` is `min(InputChans, MAX_INPUT_DIMENSIONS)`. `InputChans` is at most 15 here, so it is `InputChans`.
    let n_max = (in_ch as usize).min(MAX_INPUT_DIMENSIONS);
    // Sized for the largest accepted `InputChans` (15): entries past `MAX_INPUT_DIMENSIONS` stay 0 (uninitialised in C)
    // and the allocator rejects such channel counts.
    let mut grid = [0u32; 16];
    for i in 0..n_max {
        if dims8[i] == 1 {
            return Err(cms_err!(CorruptionDetected, "CLUT grid size of 1 is not allowed"));
        }
        grid[i] = dims8[i] as u32;
    }

    // The zeroed table is allocated first, as in C. The sanitized values then overwrite it in place.
    let mut stage = Stage::alloc_clut_float_granular(ctx, &grid[..in_ch as usize], in_ch, out_ch, None)?;
    if let StageData::Clut(ClutData { table: ClutTable::F32(t), .. }) = &mut stage.data {
        let tab = Arc::get_mut(t).ok_or_else(|| cms_err!(Internal, "fresh CLUT table is shared"))?;
        for v in tab.iter_mut() {
            *v = read_f32(io)?;
        }
    }
    Ok(stage)
}

/// C: `Type_MPEclut_Write` (src/cmstypes.c). Writes `clut`: input and output channel counts (u16), then 16 grid
/// bytes (`Dimensions8[i] = nSamples[i]` for `i < Input`, zero elsewhere), then the `nEntries` float32 values.
///
/// FIDELITY: the grid size is truncated to a byte, so a grid of 256 is written as 0, as in C. An input count
/// above 15 fails before anything is written, and so does a CLUT without float values.
///
/// DIVERGENCE(types-mpe-matrix-clut): a stage that is not a CLUT, a table that is not `F32`, or a table shorter
/// than `n_entries` returns `Err`. C reads past the table (undefined behaviour) or reads the wrong union member.
pub fn write_clut(io: &mut dyn IoHandler, mpe: &Stage) -> Result<()> {
    let clut = match &mpe.data {
        StageData::Clut(c) => c,
        _ => return Err(cms_err!(Internal, "clut writer given a stage that is not a CLUT")),
    };
    if mpe.n_in > MAX_INPUT_DIMENSIONS as u32 {
        return Err(cms_err!(
            Range,
            "CLUT element has {} input channels, max is {}",
            mpe.n_in,
            MAX_INPUT_DIMENSIONS
        ));
    }
    let tab: &[f32] = match &clut.table {
        ClutTable::F32(t) => t,
        ClutTable::U16(_) => return Err(cms_err!(Internal, "clut writer needs float values")),
    };

    write_u16(io, mpe.n_in as u16)?;
    write_u16(io, mpe.n_out as u16)?;

    let mut dims8 = [0u8; 16];
    for i in 0..mpe.n_in as usize {
        dims8[i] = clut.params.n_samples[i] as u8;
    }
    io.write(&dims8)?;

    let n = clut.n_entries as usize;
    if tab.len() < n {
        return Err(cms_err!(Range, "CLUT table has {} entries, needs {}", tab.len(), n));
    }
    for &v in &tab[..n] {
        write_f32(io, v)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn be16(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    fn f32s(v: &[f32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_bits().to_be_bytes()).collect()
    }

    fn write_to_vec(f: impl FnOnce(&mut MemIo) -> Result<()>) -> Vec<u8> {
        let mut io = MemIo::open_write(1 << 12).unwrap();
        f(&mut io).unwrap();
        let n = io.tell() as usize;
        io.data()[..n].to_vec()
    }

    #[test]
    fn matrix_hand_values() {
        // 2 outputs x 3 inputs: [1 2 3; 4 5 6] with offsets [0.5, -1.0].
        let mut bytes = be16(&[3, 2]);
        bytes.extend(f32s(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.5, -1.0]));
        let mut io = MemIo::open_read(&bytes).unwrap();
        let s = read_matrix(&mut io, bytes.len() as u32).unwrap();
        assert_eq!(io.tell() as usize, bytes.len());
        assert_eq!((s.input_channels(), s.output_channels()), (3, 2));
        match s.data() {
            StageData::Matrix { coeffs, offset } => {
                assert_eq!(coeffs.as_slice(), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0][..]);
                assert_eq!(offset.as_deref(), Some(&[0.5, -1.0][..]));
            }
            _ => panic!("expected matrix"),
        }
        let back = write_to_vec(|io| write_matrix(io, &s));
        assert_eq!(back, bytes);
    }

    #[test]
    fn matrix_without_offsets_writes_zeros() {
        let s = Stage::alloc_matrix(2, 1, &[2.0, 3.0], None).unwrap();
        let out = write_to_vec(|io| write_matrix(io, &s));
        assert_eq!(out, [be16(&[1, 2]), f32s(&[2.0, 3.0, 0.0, 0.0])].concat());
    }

    #[test]
    fn matrix_rejects_zero_and_wide_counts() {
        for counts in [[0u16, 2], [2, 0], [16, 1], [1, 16], [0xffff, 1]] {
            let mut bytes = be16(&counts);
            bytes.extend(f32s(&[0.0; 256]));
            let mut io = MemIo::open_read(&bytes).unwrap();
            assert!(read_matrix(&mut io, bytes.len() as u32).is_err(), "{counts:?}");
        }
    }

    #[test]
    fn matrix_sanitizer_rejects_bad_floats() {
        for bad in [f32::NAN, f32::INFINITY, 1e-40f32, 1.0e21] {
            let mut bytes = be16(&[1, 1]);
            bytes.extend(f32s(&[bad, 0.0]));
            let mut io = MemIo::open_read(&bytes).unwrap();
            assert!(read_matrix(&mut io, 100).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn matrix_writer_rejects_wrong_payload() {
        let s = Stage::alloc_identity(2).unwrap();
        let mut io = MemIo::open_write(64).unwrap();
        assert!(write_matrix(&mut io, &s).is_err());
    }

    #[test]
    fn clut_hand_values() {
        // 2 inputs on a 2x3 grid, 1 output: 6 values.
        let mut bytes = be16(&[2, 1]);
        bytes.extend_from_slice(&[2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let vals = [0.0f32, 0.25, 0.5, 0.75, 1.0, -0.0];
        bytes.extend(f32s(&vals));
        let ctx = Context::new();
        let mut io = MemIo::open_read(&bytes).unwrap();
        let s = read_clut(&ctx, &mut io, bytes.len() as u32).unwrap();
        assert_eq!(io.tell() as usize, bytes.len());
        assert_eq!((s.input_channels(), s.output_channels()), (2, 1));
        match s.data() {
            StageData::Clut(c) => {
                assert_eq!(c.n_entries, 6);
                assert_eq!(&c.params.n_samples[..2], &[2, 3]);
                match &c.table {
                    ClutTable::F32(t) => assert_eq!(&t[..], &vals[..]),
                    _ => panic!("expected float table"),
                }
            }
            _ => panic!("expected CLUT"),
        }
        let back = write_to_vec(|io| write_clut(io, &s));
        assert_eq!(back, bytes);
    }

    #[test]
    fn clut_rejects_header_errors() {
        let ctx = Context::new();
        let cases: [(&[u16], [u8; 2]); 4] =
            [(&[0, 1], [0, 0]), (&[16, 1], [0, 0]), (&[1, 0], [0, 0]), (&[2, 1], [1, 2])];
        for (counts, dims) in cases {
            let mut bytes = be16(counts);
            bytes.extend_from_slice(&dims);
            bytes.extend_from_slice(&[0u8; 14]);
            bytes.extend(f32s(&[0.0; 64]));
            let mut io = MemIo::open_read(&bytes).unwrap();
            assert!(read_clut(&ctx, &mut io, 1000).is_err(), "{counts:?} {dims:?}");
        }
    }

    #[test]
    fn clut_rejects_more_than_max_input_dimensions_without_panic() {
        let ctx = Context::new();
        for n in 9u16..16 {
            let mut bytes = be16(&[n, 1]);
            bytes.extend_from_slice(&[2u8; 16]);
            bytes.extend(f32s(&[0.0; 64]));
            let mut io = MemIo::open_read(&bytes).unwrap();
            assert!(read_clut(&ctx, &mut io, 1000).is_err(), "{n}");
        }
    }

    #[test]
    fn clut_zero_grid_size_fails_in_allocator() {
        let ctx = Context::new();
        let mut bytes = be16(&[1, 1]);
        bytes.extend_from_slice(&[0u8; 16]);
        bytes.extend(f32s(&[0.0; 4]));
        let mut io = MemIo::open_read(&bytes).unwrap();
        assert!(read_clut(&ctx, &mut io, 1000).is_err());
    }

    #[test]
    fn clut_writer_truncates_grid_size_and_rejects_u16() {
        let s = Stage::alloc_clut_float(&Context::new(), 256, 1, 1, None).unwrap();
        let out = write_to_vec(|io| write_clut(io, &s));
        assert_eq!(&out[4..20], &[0u8; 16][..]);

        let u = Stage::alloc_clut_16bit(&Context::new(), 2, 1, 1, None).unwrap();
        let mut io = MemIo::open_write(64).unwrap();
        assert!(write_clut(&mut io, &u).is_err());
    }

    #[test]
    fn clut_writer_rejects_wrong_payload() {
        let s = Stage::alloc_identity(2).unwrap();
        let mut io = MemIo::open_write(64).unwrap();
        assert!(write_clut(&mut io, &s).is_err());
    }
}
