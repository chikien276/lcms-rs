//! Gamma, CLUT and DEF emitters of `cmsps2.c` (unit `ps2-gamma-clut`).
//!
//! These build on [`PsWriter`] and the static emitters of [`super::emit`]. The C process-global column is the
//! writer's `column` field, and the CLUT sampler calls [`PsWriter::reset_column`] at each major block, as C
//! sets `_cmsPSActualColumn = 0` there.

use super::emit::{emit_intent, emit_lab2xyz, emit_range_check, emit_white_black_d50, word2byte, PsWriter};
use crate::cfmt::fmt_g;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::lut::{ClutData, Pipeline, Stage, StageData};
use crate::pcs::spaces::end_points_by_space;
use crate::sig::{ColorSpaceSig, StageSig, SAMPLER_INSPECT};
use crate::types::{CieXyz, MAX_INPUT_DIMENSIONS};
use alloc::format;

/// C: `Emit1Gamma` (src/cmsps2.c). Writes one curve as `{ 1 } bind`, `{ %g exp } bind` or, when
/// `cmsEstimateGamma` fails (returns -1), a 16-bit table with interpolation code. A missing or empty curve
/// and a linear curve give gamma 1.0.
pub fn emit_1_gamma(w: &mut PsWriter<'_>, table: Option<&ToneCurve>) {
    let table = match table {
        Some(t) if !t.table16().is_empty() && !t.is_linear() => t,
        _ => {
            w.printf(b"{ 1 } bind ");
            return;
        }
    };

    // Check if it is really an exponential. If so, emit "exp".
    let gamma = table.estimate_gamma(0.001);
    if gamma > 0.0 {
        w.printf(format!("{{ {} exp }} bind ", fmt_g(gamma, 6)));
        return;
    }

    w.printf(b"{ ");
    emit_range_check(w);
    w.printf(b" [");
    for (i, v) in table.table16().iter().enumerate() {
        if i % 10 == 0 {
            w.printf(b"\n  ");
        }
        w.printf(format!("{} ", v));
    }
    w.printf(b"] ");
    w.printf(b"dup ");
    w.printf(b"length 1 sub ");
    w.printf(b"3 -1 roll ");
    w.printf(b"mul ");
    w.printf(b"dup ");
    w.printf(b"dup ");
    w.printf(b"floor cvi ");
    w.printf(b"exch ");
    w.printf(b"ceiling cvi ");
    w.printf(b"3 index ");
    w.printf(b"exch ");
    w.printf(b"get\n  ");
    w.printf(b"4 -1 roll ");
    w.printf(b"3 -1 roll ");
    w.printf(b"get ");
    w.printf(b"dup ");
    w.printf(b"3 1 roll ");
    w.printf(b"sub ");
    w.printf(b"3 -1 roll ");
    w.printf(b"dup ");
    w.printf(b"floor cvi ");
    w.printf(b"sub ");
    w.printf(b"mul ");
    w.printf(b"add ");
    w.printf(b"65535 div\n");
    w.printf(b" } bind ");
}

/// C: `GammaTableEquals` (src/cmsps2.c). Equal entry counts and equal 16-bit tables.
pub fn gamma_table_equals(g1: &[u16], g2: &[u16]) -> bool {
    g1 == g2
}

/// C: `EmitNGamma` (src/cmsps2.c). One curve per entry, `dup ` for a curve equal to the previous one (the
/// comparison is always against `g[i-1]`, not the first curve). C stops silently at a NULL curve; a slice
/// of curves has none.
pub fn emit_n_gamma(w: &mut PsWriter<'_>, g: &[ToneCurve]) {
    for i in 0..g.len() {
        if i > 0 && gamma_table_equals(g[i - 1].table16(), g[i].table16()) {
            w.printf(b"dup ");
        } else {
            emit_1_gamma(w, Some(&g[i]));
        }
    }
}

/// C: `cmsPsSamplerCargo` (src/cmsps2.c). The CLUT sampler state: the four delimiters, the last first and
/// second node coordinates (-1 marks "none yet"), the white fixup switch and the colour space.
struct PsSampler<'w, 'a> {
    w: &'w mut PsWriter<'a>,
    n_outputs: u32,
    first_component: i32,
    second_component: i32,
    pre_maj: &'static str,
    post_maj: &'static str,
    pre_min: &'static str,
    post_min: &'static str,
    fix_white: bool,
    color_space: ColorSpaceSig,
}

impl PsSampler<'_, '_> {
    /// C: `OutputValueSampler` (src/cmsps2.c). Returns false (C returns 0, ending the sweep) when the white
    /// fixup needs end points for an unsupported colour space.
    fn sample(&mut self, input: &[u16], out: &mut [u16]) -> bool {
        if self.fix_white && input[0] == 0xFFFF {
            // Only in L* = 100, ab = [-8..8]
            if (0x7800..=0x8800).contains(&input[1]) && (0x7800..=0x8800).contains(&input[2]) {
                let ep = match end_points_by_space(self.color_space) {
                    Some(e) => e,
                    None => return false,
                };
                // DIVERGENCE(ps2-gamma-clut): C writes `nOutputs` end-point values into `Out`, even past
                // the CLUT's own output count (stack buffer of 128). Rust copies at most `out.len()`.
                let n = (ep.n_outputs as usize).min(out.len());
                out[..n].copy_from_slice(&ep.white[..n]);
            }
        }

        // Handle the parenthesis on rows
        if input[0] as i32 != self.first_component {
            if self.first_component != -1 {
                self.w.printf(self.post_min);
                self.second_component = -1;
                self.w.printf(self.post_maj);
            }
            // Begin block
            self.w.reset_column();
            self.w.printf(self.pre_maj);
            self.first_component = input[0] as i32;
        }

        if input[1] as i32 != self.second_component {
            if self.second_component != -1 {
                self.w.printf(self.post_min);
            }
            self.w.printf(self.pre_min);
            self.second_component = input[1] as i32;
        }

        // Dump table. We always deal with Lab4.
        for i in 0..self.n_outputs as usize {
            self.w.write_byte(word2byte(out[i]));
        }
        true
    }
}

/// C: `WriteCLUT` (src/cmsps2.c). Writes `[ n n n [` and the table as hex bytes, then the closers. Does
/// nothing when the stage is not a 16-bit CLUT stage (C: NULL data or params).
pub fn write_clut(
    w: &mut PsWriter<'_>,
    mpe: &Stage,
    pre_maj: &'static str,
    post_maj: &'static str,
    pre_min: &'static str,
    post_min: &'static str,
    fix_white: bool,
    color_space: ColorSpaceSig,
) {
    let (n_inputs, n_samples, n_outputs) = match &mpe.data {
        StageData::Clut(ClutData { params, .. }) => (params.n_inputs, params.n_samples, params.n_outputs),
        _ => return,
    };

    w.printf(b"[");
    for i in 0..n_inputs as usize {
        if i < MAX_INPUT_DIMENSIONS {
            w.printf(format!(" {} ", n_samples[i]));
        }
    }
    w.printf(b" [\n");

    let mut sc = PsSampler {
        w: &mut *w,
        n_outputs,
        first_component: -1,
        second_component: -1,
        pre_maj,
        post_maj,
        pre_min,
        post_min,
        fix_white,
        color_space,
    };
    // The sweep is read-only (INSPECT), so a clone sharing the table is enough. The result is ignored, as in C.
    let mut stage = mpe.clone();
    let mut f = |i: &[u16], o: &mut [u16]| sc.sample(i, o);
    let _ = stage.sample_clut_16bit(&mut f, SAMPLER_INSPECT);

    w.printf(post_min);
    w.printf(post_maj);
    w.printf(b"] ");
}

/// C: `EmitCIEBasedDEF` (src/cmsps2.c), over the stage list of a pipeline. Writes a 3-channel
/// `/CIEBasedDEF` or 4-channel `/CIEBasedDEFG`. Only the leading curve set and the CLUT after it are
/// emitted. A list whose first stages are neither still gets the trailer (and an empty table), as in C.
/// Errors where C returns 0: other channel counts, and an empty list (C dereferences NULL).
pub fn emit_cie_based_def_stages(
    w: &mut PsWriter<'_>,
    stages: &[Stage],
    intent: u32,
    black_point: &CieXyz,
) -> Result<()> {
    let first = match stages.first() {
        Some(s) => s,
        None => return Err(crate::cms_err!(Internal, "EmitCIEBasedDEF: empty pipeline")),
    };
    let (pre_maj, post_maj, pre_min, post_min) = match first.input_channels() {
        3 => {
            w.printf(b"[ /CIEBasedDEF\n");
            ("<", ">\n", "", "")
        }
        4 => {
            w.printf(b"[ /CIEBasedDEFG\n");
            ("[", "]\n", "<", ">\n")
        }
        n => return Err(crate::cms_err!(Range, "EmitCIEBasedDEF: {} input channels, only 3 or 4", n)),
    };

    w.printf(b"<<\n");

    let mut idx = 0usize;
    if first.stage_type() == StageSig::CURVE_SET {
        w.printf(b"/DecodeDEF [ ");
        if let Some(curves) = first.curve_set() {
            emit_n_gamma(w, curves);
        }
        w.printf(b"]\n");
        idx = 1;
    }

    if let Some(mpe) = stages.get(idx) {
        if mpe.stage_type() == StageSig::C_LUT {
            w.printf(b"/Table ");
            write_clut(w, mpe, pre_maj, post_maj, pre_min, post_min, false, ColorSpaceSig(0));
            w.printf(b"]\n");
        }
    }

    emit_lab2xyz(w);
    emit_white_black_d50(w, black_point);
    emit_intent(w, intent);

    w.printf(b"   >>\n");
    w.printf(b"]\n");
    Ok(())
}

/// C: `EmitCIEBasedDEF` (src/cmsps2.c) over a [`Pipeline`].
pub fn emit_cie_based_def(
    w: &mut PsWriter<'_>,
    pipeline: &Pipeline,
    intent: u32,
    black_point: &CieXyz,
) -> Result<()> {
    emit_cie_based_def_stages(w, pipeline.stages(), intent, black_point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::{IoHandler, MemIo};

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
    fn gamma_exp_and_linear() {
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        assert_eq!(render(|w| emit_1_gamma(w, Some(&g))), "{ 2.2 exp } bind ");
        let l = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        assert_eq!(render(|w| emit_1_gamma(w, Some(&l))), "{ 1 } bind ");
        assert_eq!(render(|w| emit_1_gamma(w, None)), "{ 1 } bind ");
    }

    #[test]
    fn n_gamma_dups_equal_neighbours() {
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        let l = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let v = [g.clone(), g.clone(), l];
        assert_eq!(render(|w| emit_n_gamma(w, &v)), "{ 2.2 exp } bind dup { 1 } bind ");
    }

    #[test]
    fn clut_2x2x2_text() {
        let ctx = Context::new();
        let st = Stage::alloc_clut_16bit(&ctx, 2, 3, 1, Some(&[0, 257, 514, 771, 1028, 1285, 1542, 65535])).unwrap();
        let s = render(|w| write_clut(w, &st, "<", ">\n", "", "", false, ColorSpaceSig(0)));
        assert_eq!(s, "[ 2  2  2  [\n<00010203>\n<04050680>\n] ".replace("80", "ff"));
    }
}
