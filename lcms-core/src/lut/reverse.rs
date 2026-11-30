//! Reverse evaluation. C: `cmsPipelineEvalReverseFloat` plus statics `IncDelta`, `EuclideanDistance`.
use super::Pipeline;
use crate::math::sqrtf;
use crate::types::{Mat3, Vec3};

const JACOBIAN_EPSILON: f32 = 0.001;
const INVERSION_MAX_ITERATIONS: u32 = 30;

/// C: static `IncDelta`. Increment with reflexion on boundary.
/// FIDELITY: threshold `1.0 - 0.001f` is computed in f64, as in C.
#[inline]
fn inc_delta(v: &mut f32) {
    if (*v as f64) < (1.0f64 - JACOBIAN_EPSILON as f64) {
        *v += JACOBIAN_EPSILON;
    } else {
        *v -= JACOBIAN_EPSILON;
    }
}

/// C: static `EuclideanDistance` (f32 accumulation, `sqrtf`).
fn euclidean_distance(a: &[f32], b: &[f32], n: usize) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..n {
        let dif = b[i] - a[i];
        sum += dif * dif;
    }
    sqrtf(sum)
}

impl Pipeline {
    /// C: `cmsPipelineEvalReverseFloat`. Newton search on a 3->3 or 4->3 pipeline.
    /// `target` has 3 (or 4 for 4-input pipelines) values; `result` receives the input channels.
    /// The hint is copied before `result` is written, so the caller may pass the same values for both.
    pub fn eval_reverse_f32(&self, target: &[f32], result: &mut [f32], hint: Option<&[f32]>) -> bool {
        let n_in = self.input_channels() as usize;
        if n_in != 3 && n_in != 4 {
            return false;
        }
        if self.output_channels() != 3 {
            return false;
        }

        let mut x = [0.0f32; 4];
        match hint {
            None => {
                x[0] = 0.3;
                x[1] = 0.3;
                x[2] = 0.3;
            }
            Some(h) => x[..3].copy_from_slice(&h[..3]),
        }
        if n_in == 4 {
            x[3] = target[3];
        }

        let mut last_error = 1e20f64;
        let mut fx = [0.0f32; 4];
        let mut fxd = [0.0f32; 4];

        for _ in 0..INVERSION_MAX_ITERATIONS {
            self.eval_f32(&x[..n_in], &mut fx[..3]);

            let error = euclidean_distance(&fx, target, 3) as f64;
            if error >= last_error {
                break;
            }
            last_error = error;
            result[..n_in].copy_from_slice(&x[..n_in]);

            if error <= 0.0 {
                break;
            }

            let mut jac = Mat3([Vec3([0.0; 3]); 3]);
            for j in 0..3 {
                let mut xd = x;
                inc_delta(&mut xd[j]);
                self.eval_f32(&xd[..n_in], &mut fxd[..3]);
                for r in 0..3 {
                    jac.0[r].0[j] = ((fxd[r] - fx[r]) / JACOBIAN_EPSILON) as f64;
                }
            }

            let tmp2 = Vec3([
                (fx[0] - target[0]) as f64,
                (fx[1] - target[1]) as f64,
                (fx[2] - target[2]) as f64,
            ]);
            let tmp = match Mat3::solve(&jac, &tmp2) {
                Some(t) => t,
                None => return false,
            };

            for j in 0..3 {
                x[j] -= tmp.0[j] as f32;
            }
            for v in x.iter_mut().take(3) {
                if *v < 0.0 {
                    *v = 0.0;
                } else if *v > 1.0 {
                    *v = 1.0;
                }
            }
        }
        true
    }
}
