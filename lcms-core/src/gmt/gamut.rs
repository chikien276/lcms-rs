//! Gamut check pipeline. Unit: gmt-gamut-check. C: `GAMUTCHAIN`, `GamutSampler`,
//! `_cmsCreateGamutCheckPipeline` (src/cmsgmt.c).
use crate::context::Context;
use crate::error::{signal_error, ErrorCode};
use crate::fixed::quick_floor;
use crate::format::{channels_sh, bytes_sh, PixelFormat, TYPE_Lab_DBL};
use crate::iccio::info::is_matrix_shaper;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::delta::delta_e;
use crate::pcs::spaces::{channels_of_color_space, reasonable_gridpoints_by_colorspace};
use crate::profile::Profile;
use crate::sig::{
    FLAGS_HIGHRESPRECALC, FLAGS_NOCACHE, INTENT_RELATIVE_COLORIMETRIC,
};
use crate::types::CieLab;
use crate::virt::simple::create_lab4_profile;
use crate::xform::Transform;
use alloc::vec::Vec;
use alloc::format;

/// C: `ERR_THRESHOLD`
const ERR_THRESHOLD: f64 = 5.0;

/// C: `GAMUTCHAIN`. Borrowed transforms plus the threshold.
pub struct GamutChain<'a> {
    pub input: &'a Transform,
    pub forward: &'a Transform,
    pub reverse: &'a Transform,
    pub threshold: f64,
}

fn lab_to_bytes(l: &CieLab) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[0..8].copy_from_slice(&l.L.to_ne_bytes());
    b[8..16].copy_from_slice(&l.a.to_ne_bytes());
    b[16..24].copy_from_slice(&l.b.to_ne_bytes());
    b
}

fn lab_from_bytes(b: &[u8; 24]) -> CieLab {
    let f = |i: usize| f64::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
    CieLab { L: f(0), a: f(8), b: f(16) }
}

fn u16_to_bytes(v: &[u16], n: usize) -> [u8; 32] {
    let mut b = [0u8; 32];
    for i in 0..n.min(16) {
        b[i * 2..i * 2 + 2].copy_from_slice(&v[i].to_ne_bytes());
    }
    b
}

fn do_lab_to_dev(t: &Transform, lab: &CieLab, n: usize) -> [u8; 32] {
    let mut out = [0u8; 32];
    t.apply(&lab_to_bytes(lab), &mut out, 1);
    let _ = n;
    out
}

fn do_dev_to_lab(t: &Transform, dev: &[u8; 32]) -> CieLab {
    let mut out = [0u8; 24];
    t.apply(dev, &mut out, 1);
    lab_from_bytes(&out)
}

impl GamutChain<'_> {
    /// C: `GamutSampler`. Returns the 16-bit encoded out-of-gamut distance for one node.
    pub fn sample(&self, input: &[u16], n_in_chan: usize, n_dev_chan: usize) -> u16 {
        let _ = n_dev_chan;
        let inb = u16_to_bytes(input, n_in_chan);
        let mut labb = [0u8; 24];
        self.input.apply(&inb, &mut labb, 1);
        let lab_in1 = lab_from_bytes(&labb);

        let proof = do_lab_to_dev(self.forward, &lab_in1, n_dev_chan);
        let lab_out1 = do_dev_to_lab(self.reverse, &proof);
        let lab_in2 = lab_out1;
        let proof2 = do_lab_to_dev(self.forward, &lab_out1, n_dev_chan);
        let lab_out2 = do_dev_to_lab(self.reverse, &proof2);

        let de1 = delta_e(&lab_in1, &lab_out1);
        let de2 = delta_e(&lab_in2, &lab_out2);
        let t = self.threshold;

        if de1 < t && de2 < t {
            0
        } else if de1 < t && de2 > t {
            0
        } else if de1 > t && de2 < t {
            quick_floor((de1 - t) + 0.5) as u16
        } else {
            let ratio = if de2 == 0.0 { de1 } else { de1 / de2 };
            if ratio > t {
                quick_floor((ratio - t) + 0.5) as u16
            } else {
                0
            }
        }
    }
}

/// C: `_cmsCreateGamutCheckPipeline`. `None` where C returns NULL.
pub fn create_gamut_check_pipeline(
    ctx: &Context,
    profiles: &[&Profile],
    bpc: &[bool],
    intents: &[u32],
    adaptation_states: &[f64],
    gamut_pcs_pos: u32,
    gamut: &Profile,
) -> Option<Pipeline> {
    if gamut_pcs_pos == 0 || gamut_pcs_pos > 255 {
        let _ = signal_error(
            ctx,
            ErrorCode::Range,
            &format!("Wrong position of PCS. 1..255 expected, {} found.", gamut_pcs_pos),
        );
        return None;
    }
    let pos = gamut_pcs_pos as usize;
    // C reads the parallel arrays unchecked.
    if profiles.len() < pos || bpc.len() < pos || intents.len() < pos || adaptation_states.len() < pos {
        return None;
    }

    let lab = create_lab4_profile(ctx, None).ok()?;
    let threshold = if is_matrix_shaper(gamut) { 1.0 } else { ERR_THRESHOLD };

    let mut plist: Vec<&Profile> = profiles[..pos].to_vec();
    let mut blist: Vec<bool> = bpc[..pos].to_vec();
    let mut alist: Vec<f64> = adaptation_states[..pos].to_vec();
    let mut ilist: Vec<u32> = intents[..pos].to_vec();
    plist.push(&lab);
    blist.push(false);
    alist.push(1.0);
    ilist.push(INTENT_RELATIVE_COLORIMETRIC);

    let color_space = gamut.color_space();
    let n_channels = channels_of_color_space(color_space);
    let n_gridpoints = reasonable_gridpoints_by_colorspace(color_space, FLAGS_HIGHRESPRECALC);

    let n_input_channels = channels_of_color_space(profiles[0].color_space());
    let in_fmt = PixelFormat(channels_sh(n_input_channels as u32) | bytes_sh(2));

    let h_input = Transform::new_extended(
        ctx, &plist, &blist, &ilist, &alist, None, 0, in_fmt, TYPE_Lab_DBL, FLAGS_NOCACHE,
    );
    let dev_fmt = PixelFormat(channels_sh(n_channels as u32) | bytes_sh(2));
    let h_forward = Transform::new(
        ctx, &lab, TYPE_Lab_DBL, Some(gamut), dev_fmt, INTENT_RELATIVE_COLORIMETRIC, FLAGS_NOCACHE,
    );
    let h_reverse = Transform::new(
        ctx, gamut, dev_fmt, Some(&lab), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, FLAGS_NOCACHE,
    );

    let (h_input, h_forward, h_reverse) = match (h_input, h_forward, h_reverse) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        _ => return None,
    };

    let mut pipe = Pipeline::new(3, 1).ok()?;
    if n_channels <= 0 {
        return None;
    }
    // C inserts the (possibly NULL) CLUT at the beginning; a failure frees the pipeline.
    let mut stage = Stage::alloc_clut_16bit(ctx, n_gridpoints, n_channels as u32, 1, None).ok()?;
    let chain = GamutChain { input: &h_input, forward: &h_forward, reverse: &h_reverse, threshold };
    let ndc = n_channels as usize;
    let mut sampler = |i: &[u16], o: &mut [u16]| -> bool {
        o[0] = chain.sample(i, ndc, ndc);
        true
    };
    // The sampler's input comes from the gamut CLUT grid (nChannels wide), exactly as in C, which feeds
    // those values to hInput.
    stage.sample_clut_16bit(&mut sampler, 0);
    pipe.insert_stage(StageLoc::Begin, stage).ok()?;
    Some(pipe)
}
