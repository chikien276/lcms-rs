# io1-lut-readers

Files: lcms-core/src/iccio/luts.rs (new), lcms-diff/c/shim_io1_info.c (appended ref_ReadFloat{Input,Output,Devicelink}Tag, ref_ChangeInterpolationToTrilinear), lcms-diff/tests/io1_lut_readers.rs.

Ported (C): _cmsReadFloatInputTag, _cmsReadFloatOutputTag, _cmsReadFloatDevicelinkTag, ChangeInterpolationToTrilinear, _cmsReadInputLUT, _cmsReadOutputLUT, _cmsReadDevicelinkLUT
-> read_float_input_tag / read_float_output_tag / read_float_devicelink_tag, change_interpolation_to_trilinear(ctx, &mut Pipeline), read_input_lut / read_output_lut / read_devicelink_lut (all `fn(&Profile, ..) -> Option<Pipeline>`).

Tests: proptest 2500 cases (version 2.1/4.3, class display/output/link/abstract/named, cs RGB/CMYK/Lab/XYZ/Gray, Lab/XYZ PCS, random subsets of the 14 LUT tags incl. float DToB/BToD, matrix-shaper fallback, intents 0..4 and 0xffffffff) plus 4 directed tests (Lut16 Lab adjustments, float/devicelink DToB0 fallback, matrix-shaper fallback + named color, trilinear). Compares NULL-ness, stage types/channels, matrix/curve bits, eval16 and eval_f32 bit-exact. All pass (release, ~3 s).

C inconsistencies kept: devicelink DToB0 fallback has no normalisation; Intent > 3 is NULL for devicelink and forces matrix shaper for input/output; the three float readers share one helper.
FIDELITY/DIVERGENCE: none. STUBs: resolved the module stub line; none created. Open issues: none.

## Review
Reviewed line by line against src/cmsio1.c: all 7 functions match (branch order, tag fallbacks, normalisation roles, intent>3 handling). Tests rebuilt and pass (5/5 release), workspace and wasm32 builds OK. No changes needed.
